//! IRIS 2.2's pixel path as JSON, in the shapes the C# reference bench
//! (tests/fixtures/iris22_bench) writes, and an exact comparison of two such
//! documents. Shared by tests/pixel_golden.rs and examples/pixel_bench.rs.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use scw_vision::Image;
use scw_vision::pixel::colour::{self, IRect};
use scw_vision::pixel::{BoxF, FinderCandidate, FrameScan, PixelModels, PlateOutcome, ReadClass};
use serde_json::{Map, Value, json};

/// The models IRIS 2.2 ships, from the repository's models/iris-2.2.
pub fn models() -> PixelModels {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/iris-2.2");
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    let text = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    PixelModels::load(
        &read("finder-R9f.bin"),
        &text("finder-R9f-calib.json"),
        &read("reader-B2-x1.bin"),
        &text("reader-B2-x1-calib.json"),
    )
    .expect("models/iris-2.2")
}

/// A PNG as BGR, as OpenCV's imread gives it.
pub fn read_bgr(path: &Path) -> Image<u8> {
    let mut dec = png::Decoder::new(std::fs::File::open(path).unwrap());
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).unwrap();
    let n = info.color_type.samples();
    let mut data = Vec::with_capacity(info.width as usize * info.height as usize * 3);
    for px in buf[..info.buffer_size()].chunks_exact(n) {
        if n < 3 {
            data.extend([px[0]; 3]);
        } else {
            data.extend([px[2], px[1], px[0]]);
        }
    }
    Image::from_vec(info.width as usize, info.height as usize, 3, data)
}

/// A double as the bench writes it: NaN as null, infinities as strings.
pub fn d(v: f64) -> Value {
    if v.is_nan() {
        Value::Null
    } else if v.is_infinite() {
        json!(if v > 0.0 { "inf" } else { "-inf" })
    } else {
        json!(v)
    }
}

fn bx(b: BoxF) -> Value {
    json!([d(b.x), d(b.y), d(b.w), d(b.h)])
}

pub fn candidate(c: &FinderCandidate) -> Value {
    let edges = c.row_edges.as_ref().map_or(Value::Null, |rows| {
        rows.iter()
            .map(|r| {
                json!({"l": d(r.left), "r": d(r.right), "cap": d(r.cap),
                       "lf": r.left_found, "rf": r.right_found})
            })
            .collect()
    });
    json!({
        "score": d(c.score as f64), "cy": c.cell_y, "cx": c.cell_x,
        "x": d(c.x), "y": d(c.y), "w": d(c.w), "h": d(c.h),
        "sg": c.speed_group, "rows": c.rows, "top": d(c.name_top),
        "right": d(c.dist_right), "edges": edges,
    })
}

/// The finder's candidates, as the bench's `finder` mode.
pub fn finder(cands: &[FinderCandidate], c: usize, h: usize, w: usize, peaks: usize) -> Value {
    json!({
        "quant": "8-bit", "c": c, "h": h, "w": w, "ws": w, "peaks": peaks,
        "cands": cands.iter().map(candidate).collect::<Vec<_>>(),
    })
}

/// A whole frame's scan and reads, as the bench's `frame` mode.
pub fn frame(scan: &FrameScan, reads: &[PlateOutcome]) -> Value {
    let c = scan.capture;
    let a = scan.area;
    let mut out = Map::new();
    out.insert("capture".into(), json!([c.x, c.y, c.w, c.h]));
    out.insert("area".into(), json!([a.x, a.y, a.w, a.h]));
    if !scan.fits {
        out.insert("fits".into(), json!(false));
        return Value::Object(out);
    }
    let r = scan.region;
    out.insert("region".into(), json!([d(r.0), d(r.1), d(r.2), d(r.3)]));
    out.insert("centre".into(), json!([d(scan.centre.0), d(scan.centre.1)]));
    out.insert(
        "cands".into(),
        scan.plates
            .iter()
            .map(|p| json!({"c": candidate(&p.candidate), "skip": p.skip}))
            .collect(),
    );
    out.insert("reads".into(), reads.iter().map(read).collect());
    Value::Object(out)
}

fn read(o: &PlateOutcome) -> Value {
    let mut x = Map::new();
    x.insert("i".into(), json!(o.index));
    x.insert("box".into(), bx(o.line));
    let Some(cr) = o.crop else {
        x.insert("crop".into(), Value::Null);
        return Value::Object(x);
    };
    let rd = &o.read;
    let tr = &o.trace;
    x.insert("crop".into(), json!([cr.x, cr.y, cr.w, cr.h]));
    x.insert("class".into(), json!(rd.class.as_str()));
    x.insert("reason".into(), json!(rd.reason));
    x.insert("name".into(), json!(rd.name));
    x.insert(
        "o0".into(),
        rd.o0.iter().map(|&(i, p)| json!([i, d(p)])).collect(),
    );
    x.insert("anchor".into(), rd.anchor.map_or(Value::Null, bx));
    x.insert("rows".into(), rd.rows.iter().map(|&b| bx(b)).collect());
    x.insert("colour".into(), json!(rd.colour.map(|c| c.as_str())));
    let named = rd.class == ReadClass::Name;
    x.insert(
        "margin".into(),
        d(if named { rd.min_margin } else { f64::NAN }),
    );
    x.insert("margins".into(), rd.margins.iter().map(|&m| d(m)).collect());
    let ds = &tr.distance;
    x.insert(
        "trace".into(),
        json!({
            "score": d(tr.score), "rows": tr.rows,
            "frow": tr.finder_row.map_or(Value::Null, bx),
            "text": tr.text, "margin": d(tr.margin),
            "dist": {"ran": ds.ran, "pass": ds.pass, "text": ds.text,
                     "margin": d(ds.margin), "format": ds.format},
        }),
    );
    Value::Object(x)
}

/// A row's letters, as the bench's `readerlist` mode writes them.
pub fn letters(l: Option<&scw_vision::pixel::PixelLetters>) -> Value {
    l.map_or(Value::Null, |l| {
        json!({
            "text": l.text,
            "margins": l.margins.iter().map(|&m| d(m)).collect::<Vec<_>>(),
            "o0": l.o0.iter().map(|&(i, p)| json!([i, d(p)])).collect::<Vec<_>>(),
        })
    })
}

/// RowColour's tint and colour of a box, as the bench's `tintlist` mode.
pub fn tint(img: &Image<u8>, b: IRect, line_height: f64) -> Value {
    let c = colour::classify(img, b, line_height).map(|c| c.as_str());
    match colour::tint(img, b) {
        Some(t) => json!({"tint": [d(t.0), d(t.1), d(t.2)], "colour": c}),
        None => json!({"tint": null, "colour": c}),
    }
}

/// Every difference between two documents; numbers must be equal, not
/// close.
pub fn differences(a: &Value, b: &Value) -> Vec<String> {
    differences_within(a, b, 0.0)
}

/// Every difference, numbers allowed to differ by `rel` of their size.
/// Everything else - names, reasons, counts, which plates - must be equal.
pub fn differences_within(a: &Value, b: &Value, rel: f64) -> Vec<String> {
    let mut out = Vec::new();
    walk(a, b, String::new(), rel, &mut out);
    out
}

/// How far numbers may differ from the committed fixtures here. They are
/// IRIS's C# run on Linux, where .NET's exp and log are glibc's; the port's
/// are too, so on Linux nothing may differ. Windows' C runtime rounds a
/// few exp results a last bit differently - for IRIS's own C# there as for
/// the port - so elsewhere numbers may differ by a few parts in 10^7 (a
/// single-precision step is 6e-8); every decision must still be the same.
pub fn fixture_tolerance() -> f64 {
    if cfg!(target_os = "linux") { 0.0 } else { 1e-6 }
}

fn walk(a: &Value, b: &Value, path: String, rel: f64, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => walk(p, q, format!("{path}.{k}"), rel, out),
                    _ => out.push(format!("{path}.{k}: only in one")),
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: length {} vs {}", x.len(), y.len()));
            }
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                walk(p, q, format!("{path}[{i}]"), rel, out);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            let (p, q) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            if p != q && (p - q).abs() > rel * p.abs().max(q.abs()) {
                out.push(format!("{path}: {x} vs {y}"));
            }
        }
        _ => {
            if a != b {
                out.push(format!("{path}: {a} vs {b}"));
            }
        }
    }
}

/// SHA-1 of little-endian floats, as the fixture maker hashes the bench's
/// raw tensors.
pub fn sha1_floats(v: &[f32]) -> String {
    let bytes: Vec<u8> = v.iter().flat_map(|f| f.to_le_bytes()).collect();
    sha1_smol::Sha1::from(&bytes).digest().to_string()
}

pub fn sha1_bytes(v: &[u8]) -> String {
    sha1_smol::Sha1::from(v).digest().to_string()
}
