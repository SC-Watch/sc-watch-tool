//! How long IRIS 2.4's mining tracker takes a look: the clip of
//! tests/fixtures/signal/track run through MiningTracker many times, the
//! searches, the tracked looks and the reads timed apart.
//!
//!   cargo run --release -p scw-vision --example profile_signal [rounds]

use std::path::PathBuf;
use std::time::Instant;

use scw_vision::Image;
use scw_vision::signal::tracker::MiningEvent;
use scw_vision::signal::{MiningModels, MiningSettings, MiningTable, MiningTracker};

fn read_bgr(path: &std::path::Path) -> Image<u8> {
    let mut dec = png::Decoder::new(std::fs::File::open(path).unwrap());
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).unwrap();
    let n = info.color_type.samples();
    let mut data = Vec::new();
    for px in buf[..info.buffer_size()].chunks_exact(n) {
        data.extend([px[2], px[1], px[0]]);
    }
    Image::from_vec(info.width as usize, info.height as usize, 3, data)
}

fn main() {
    let rounds: usize = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(20);
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let models_dir = root.join("../../models/iris-2.4");
    let file = |n: &str| std::fs::read(models_dir.join(n)).unwrap();
    let text = |n: &str| std::fs::read_to_string(models_dir.join(n)).unwrap();
    let m = MiningModels::load(
        &file("finder-MS1.bin"),
        &text("finder-MS1-calib.json"),
        &file("reader-MN1.bin"),
        &text("reader-MN1-calib.json"),
    )
    .unwrap();
    let dir = root.join("tests/fixtures/signal/track");
    let seq = std::fs::read_to_string(dir.join("sequence.txt")).unwrap();
    let mut lines = seq.lines();
    let head: Vec<f64> = lines
        .next()
        .unwrap()
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    let (ww, wh, interval) = (head[0] as i32, head[1] as i32, head[2]);
    let ms: Vec<f64> = lines
        .map(|l| l.split_whitespace().nth(1).unwrap().parse().unwrap())
        .collect();
    let crops: Vec<Image<u8>> = (0..ms.len())
        .map(|n| read_bgr(&dir.join(format!("track_{n:03}.png"))))
        .collect();
    let settings = MiningSettings::default();
    let (mut search, mut track, mut read) = (Vec::new(), Vec::new(), Vec::new());
    let mut skipped = 0;
    for _ in 0..rounds {
        let mut t = MiningTracker::new(settings.clone(), &m, MiningTable::embedded());
        let mut latest = f64::NEG_INFINITY;
        for (n, crop) in crops.iter().enumerate() {
            let area = t.wanted(ww, wh, latest, interval);
            let started = Instant::now();
            let event = t.feed(crop, area, ww, wh, ms[n], ms[n] + 5.0);
            let took = started.elapsed().as_secs_f64() * 1000.0;
            latest = ms[n];
            match event {
                MiningEvent::Searching(_) | MiningEvent::Locked(..) => search.push(took),
                MiningEvent::Tracked { read: r, .. } | MiningEvent::Ended(r) => {
                    if r.read {
                        read.push(took)
                    } else {
                        track.push(took)
                    }
                }
                MiningEvent::Skipped => skipped += 1,
            }
        }
    }
    let say = |what: &str, v: &mut Vec<f64>| {
        v.sort_by(f64::total_cmp);
        if v.is_empty() {
            return;
        }
        let mean = v.iter().sum::<f64>() / v.len() as f64;
        println!(
            "{what:<28} {:>5} looks  mean {mean:6.2} ms  median {:6.2}  p95 {:6.2}",
            v.len(),
            v[v.len() / 2],
            v[v.len() * 95 / 100]
        );
    };
    println!(
        "{}x{} window, crops {:?}",
        ww,
        wh,
        (crops[1].width, crops[1].height)
    );
    say("search (boundary area)", &mut search);
    say("tracked look, no read", &mut track);
    say("tracked look and read", &mut read);
    println!("{skipped} frames skipped by the tracking rate");
}
