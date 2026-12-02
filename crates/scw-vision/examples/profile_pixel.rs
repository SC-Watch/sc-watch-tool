//! Where IRIS 2.2's finder spends a frame: the halving resize alone, the
//! finder, and the scan, on a made-up frame of the given size.
//!
//!   cargo run --release -p scw-vision --example profile_pixel -- 2560 1440
use std::path::PathBuf;
use std::time::Instant;

use scw_vision::Image;
use scw_vision::cv::resize_area_to;
use scw_vision::iris::boundary_from_percents;
use scw_vision::pixel::{PixelFrame, PixelModels, PlateFinder};

fn main() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../models/iris-2.2");
    let read = |n: &str| std::fs::read(dir.join(n)).unwrap();
    let text = |n: &str| std::fs::read_to_string(dir.join(n)).unwrap();
    let m = PixelModels::load(
        &read("finder-R9f.bin"),
        &text("finder-R9f-calib.json"),
        &read("reader-B2-x1.bin"),
        &text("reader-B2-x1-calib.json"),
    )
    .unwrap();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (w, h): (usize, usize) = (a[0].parse().unwrap(), a[1].parse().unwrap());
    let mut img = Image::new(w, h, 3);
    let mut s = 1u32;
    for v in img.data.iter_mut() {
        s = s.wrapping_mul(1664525).wrapping_add(1013904223);
        *v = (s >> 24) as u8;
    }
    let n = 5;
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(resize_area_to(&img, w / 2, h / 2));
    }
    println!(
        "resize {:.1} ms",
        t.elapsed().as_secs_f64() * 1e3 / n as f64
    );
    let mut f = PlateFinder::new(m.finder.clone(), w, h, h).unwrap();
    f.run(&img, 0.41);
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(f.run(&img, 0.41));
    }
    println!(
        "finder {:.1} ms",
        t.elapsed().as_secs_f64() * 1e3 / n as f64
    );
    let mut pf = PixelFrame::new(&m, boundary_from_percents(0, 0, 0, 0));
    pf.scan(&img);
    let t = Instant::now();
    for _ in 0..n {
        std::hint::black_box(pf.scan(&img));
    }
    println!(
        "scan {:.1} ms ({})",
        t.elapsed().as_secs_f64() * 1e3 / n as f64,
        PixelModels::arithmetic()
    );
}
