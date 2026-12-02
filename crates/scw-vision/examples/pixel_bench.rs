//! The Rust side of the IRIS 2.2 bench: the same modes and the same output
//! as the C# bench that runs IRIS's own classes
//! (tests/fixtures/iris22_bench), so the two can be compared number for
//! number - tests/fixtures/compare_pixel.py does that.
//!
//!   cargo run --release -p scw-vision --example pixel_bench -- finder f.png 1440 0.41 out/f
//!   ... readerlist rows.txt out/r      (lines: png inkLeft inkRight capTop lineUnit)
//!   ... tintlist boxes.txt out.jsonl   (lines: png x y w h lineHeight)
//!   ... frame f.png top bottom left right out.json
//!   ... frames frames.txt outdir       (each frame, whole and iris scan areas)

#[path = "../tests/pixel/mod.rs"]
mod pixel_json;

use std::collections::HashMap;
use std::path::Path;

use pixel_json::{models, read_bgr};
use scw_vision::Image;
use scw_vision::iris::boundary_from_percents;
use scw_vision::pixel::colour::IRect;
use scw_vision::pixel::{PixelFrame, PixelModels, PixelReader, PlateFinder};
use serde_json::{Value, json};

fn floats(path: &str, v: &[f32]) {
    let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    std::fs::write(path, bytes).unwrap();
}

fn frame(m: &PixelModels, png: &Path, margins: [i32; 4], out: &Path) {
    let img = read_bgr(png);
    let [t, b, l, r] = margins;
    let mut pf = PixelFrame::new(m, boundary_from_percents(t, b, l, r));
    let started = std::time::Instant::now();
    let (scan, reads) = pf.read(&img);
    eprintln!(
        "{}: {:.1} ms, {} plates, {} read",
        png.display(),
        started.elapsed().as_secs_f64() * 1e3,
        scan.plates.len(),
        reads.len()
    );
    std::fs::write(out, pixel_json::frame(&scan, &reads).to_string()).unwrap();
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let m = models();
    let num = |i: usize| a[i].parse::<f64>().unwrap();
    let mut cache: HashMap<String, Image<u8>> = HashMap::new();
    match a[0].as_str() {
        "finder" => {
            let img = read_bgr(Path::new(&a[1]));
            let wh: usize = a[2].parse().unwrap();
            let mut f = PlateFinder::new(m.finder.clone(), img.width, img.height, wh)
                .expect("the finder does not fit this picture");
            let started = std::time::Instant::now();
            let found = f.run(&img, num(3));
            eprintln!("finder {:.1} ms", started.elapsed().as_secs_f64() * 1e3);
            let (head, c, h, w) = f.head();
            floats(&format!("{}.head.bin", a[4]), head);
            let doc = pixel_json::finder(&found, c, h, w, f.last_peaks);
            std::fs::write(format!("{}.json", a[4]), doc.to_string()).unwrap();
        }
        "readerlist" => {
            let reader = PixelReader::new(m.reader.clone());
            let side = reader.model.file.side;
            let mut lines = Vec::new();
            let list = std::fs::read_to_string(&a[1]).unwrap();
            for (k, line) in list.lines().filter(|l| !l.trim().is_empty()).enumerate() {
                let f: Vec<&str> = line.split(' ').collect();
                let img = cache
                    .entry(f[0].to_string())
                    .or_insert_with(|| read_bgr(Path::new(f[0])));
                let v: Vec<f64> = f[1..5].iter().map(|x| x.parse().unwrap()).collect();
                let mut doc = json!({"k": k, "arith": "8-bit"});
                let base = reader.base(img, v[0], v[1], v[2], v[3], side);
                doc["width"] = base.as_ref().map_or(Value::Null, |b| json!(b.width));
                if let Some(b) = &base {
                    std::fs::write(format!("{}.{k}.base.bin", a[2]), &b.bytes).unwrap();
                    let (lp, steps) = reader.forward(b).unwrap_or_default();
                    doc["steps"] = json!(steps);
                    if steps > 0 {
                        floats(&format!("{}.{k}.lp.bin", a[2]), &lp);
                    }
                }
                let l = reader.read_letters(img, v[0], v[1], v[2], v[3]);
                doc["letters"] = pixel_json::letters(l.as_ref());
                lines.push(doc.to_string());
            }
            std::fs::write(format!("{}.jsonl", a[2]), lines.join("\n") + "\n").unwrap();
        }
        "tintlist" => {
            let mut lines = Vec::new();
            let list = std::fs::read_to_string(&a[1]).unwrap();
            for line in list.lines().filter(|l| !l.trim().is_empty()) {
                let f: Vec<&str> = line.split(' ').collect();
                let img = cache
                    .entry(f[0].to_string())
                    .or_insert_with(|| read_bgr(Path::new(f[0])));
                let n: Vec<i64> = f[1..5].iter().map(|x| x.parse().unwrap()).collect();
                let b = IRect {
                    x: n[0],
                    y: n[1],
                    w: n[2],
                    h: n[3],
                };
                lines.push(pixel_json::tint(img, b, f[5].parse().unwrap()).to_string());
            }
            std::fs::write(&a[2], lines.join("\n") + "\n").unwrap();
        }
        "frame" => {
            let n: Vec<i32> = a[2..6].iter().map(|x| x.parse().unwrap()).collect();
            frame(
                &m,
                Path::new(&a[1]),
                [n[0], n[1], n[2], n[3]],
                Path::new(&a[6]),
            );
        }
        "frames" => {
            let list = Path::new(&a[1]);
            let root = list.parent().unwrap_or(Path::new("."));
            let out = Path::new(&a[2]);
            std::fs::create_dir_all(out).unwrap();
            let text = std::fs::read_to_string(list).unwrap();
            for (n, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
                let png = root.join(line.trim());
                frame(&m, &png, [0, 0, 0, 0], &out.join(format!("{n}.whole.json")));
                frame(
                    &m,
                    &png,
                    [15, 15, 8, 8],
                    &out.join(format!("{n}.iris.json")),
                );
            }
        }
        other => panic!("unknown mode {other}"),
    }
}
