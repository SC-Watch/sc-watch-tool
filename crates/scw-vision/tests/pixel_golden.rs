//! IRIS 2.2's pixel path against IRIS's own C#, to the bit.
//!
//! In CI: synthetic frames (tests/fixtures/pixel/images - not "frames/",
//! which .gitignore keeps out for the Python's frame dumps - made by
//! make_pixel_frames.py) and what IRIS's own classes made of them
//! (make_pixel_fixtures.py, running the reference bench iris22_bench): the
//! finder's network output and candidates, rows read by the reader (the
//! sized row, the log-probabilities, the letters), row tints and colours, and
//! whole frames read as sc-watch reads them.
//!
//! On the developer's PC, with `SCW_PARITY_DATA` set: the same for real game
//! frames - iris-detect/frames.txt, against iris22/out/ (the bench's
//! `frames` mode over that list).

mod pixel;

use std::path::{Path, PathBuf};

use scw_vision::iris::boundary_from_percents;
use scw_vision::pixel::colour::IRect;
use scw_vision::pixel::{PixelFrame, PixelModels, PixelReader, PlateFinder};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pixel")
}

fn load(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// `rel`: how far numbers may differ ([`pixel::fixture_tolerance`] for the
/// committed fixtures; 0 for the bench run on this same machine).
fn same(what: &str, want: &Value, got: &Value, rel: f64) -> bool {
    let diffs = pixel::differences_within(want, got, rel);
    for d in diffs.iter().take(10) {
        eprintln!("  {what}{d}");
    }
    diffs.is_empty()
}

/// Each listed frame read with the whole screen and IRIS's scan area, held
/// to `out/<n>.whole.json` and `<n>.iris.json`. Returns (frames, reads,
/// names, failures).
fn check_frames(
    m: &PixelModels,
    list: &Path,
    out: &Path,
    rel: f64,
) -> (usize, usize, usize, Vec<String>) {
    let root = list.parent().unwrap();
    let text = std::fs::read_to_string(list).unwrap();
    let mut whole = PixelFrame::new(m, boundary_from_percents(0, 0, 0, 0));
    let mut iris = PixelFrame::new(m, boundary_from_percents(15, 15, 8, 8));
    let (mut frames, mut reads, mut names) = (0, 0, 0);
    let mut bad = Vec::new();
    for (n, line) in text.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let img = pixel::read_bgr(&root.join(line.trim()));
        for (area, reader) in [("whole", &mut whole), ("iris", &mut iris)] {
            let (scan, rd) = reader.read(&img);
            reads += rd.len();
            names += rd.iter().filter(|o| o.read.name.is_some()).count();
            let want = load(&out.join(format!("{n}.{area}.json")));
            if !same(
                &format!("{} {area}", line.trim()),
                &want,
                &pixel::frame(&scan, &rd),
                rel,
            ) {
                bad.push(format!("{} ({area})", line.trim()));
            }
        }
        frames += 1;
    }
    (frames, reads, names, bad)
}

#[test]
fn frames_read_as_iris_reads_them() {
    let m = pixel::models();
    let dir = fixtures();
    let (frames, reads, names, bad) = check_frames(
        &m,
        &dir.join("images/frames.txt"),
        &dir.join("out"),
        pixel::fixture_tolerance(),
    );
    assert!(bad.is_empty(), "frames read differently from IRIS: {bad:?}");
    assert_eq!(frames, 4);
    assert!(reads >= 20 && names >= 3, "{reads} reads, {names} names");
}

#[test]
fn the_finder_as_iris_runs_it() {
    let m = pixel::models();
    let want = load(&fixtures().join("finder.json"));
    let img = pixel::read_bgr(
        &fixtures()
            .join("images")
            .join(want["png"].as_str().unwrap()),
    );
    let wh = want["window_height"].as_u64().unwrap() as usize;
    let mut f = PlateFinder::new(m.finder.clone(), img.width, img.height, wh).unwrap();
    let found = f.run(&img, want["tau"].as_f64().unwrap());
    let (head, c, h, w) = f.head();
    assert_eq!(
        pixel::sha1_floats(head),
        want["head_sha1"].as_str().unwrap(),
        "the network's output differs from IRIS's"
    );
    let got = pixel::finder(&found, c, h, w, f.last_peaks);
    assert!(same(
        "finder",
        &want["finder"],
        &got,
        pixel::fixture_tolerance()
    ));
    assert!(found.len() > 10, "a low tau finds many candidates");
}

#[test]
fn rows_read_as_iris_reads_them() {
    let m = pixel::models();
    let reader = PixelReader::new(m.reader.clone());
    let dir = fixtures();
    let rows = std::fs::read_to_string(dir.join("rows.txt")).unwrap();
    let want: Vec<Value> = std::fs::read_to_string(dir.join("rows.jsonl"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mut images = std::collections::HashMap::new();
    let mut read = 0;
    for (k, line) in rows.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let f: Vec<&str> = line.split(' ').collect();
        let img = images
            .entry(f[0].to_string())
            .or_insert_with(|| pixel::read_bgr(&dir.join("images").join(f[0])));
        let v: Vec<f64> = f[1..5].iter().map(|x| x.parse().unwrap()).collect();
        let w = &want[k];
        let base = reader.base(img, v[0], v[1], v[2], v[3], reader.model.file.side);
        assert_eq!(
            base.as_ref().map(|b| json!(b.width)).unwrap_or(Value::Null),
            w["width"],
            "row {k}: its width"
        );
        if let Some(b) = &base {
            assert_eq!(
                Some(pixel::sha1_bytes(&b.bytes).as_str()),
                w["base_sha1"].as_str(),
                "row {k}: the sized row"
            );
            let (lp, steps) = reader.forward(b).unwrap_or_default();
            assert_eq!(json!(steps), w["steps"], "row {k}: its columns");
            // Log-softmax runs through the C runtime's exp and log (see
            // pixel::fixture_tolerance): to the bit on Linux, letters and
            // margins within the tolerance elsewhere.
            if steps > 0 && cfg!(target_os = "linux") {
                assert_eq!(
                    Some(pixel::sha1_floats(&lp).as_str()),
                    w["lp_sha1"].as_str(),
                    "row {k}: the log-probabilities"
                );
            }
        }
        let l = reader.read_letters(img, v[0], v[1], v[2], v[3]);
        read += l.is_some() as usize;
        assert!(same(
            &format!("row {k}"),
            &w["letters"],
            &pixel::letters(l.as_ref()),
            pixel::fixture_tolerance()
        ));
    }
    assert!(read > 80, "{read} rows read");
}

#[test]
fn tints_as_iris_takes_them() {
    let dir = fixtures();
    let boxes = std::fs::read_to_string(dir.join("tints.txt")).unwrap();
    let want: Vec<Value> = std::fs::read_to_string(dir.join("tints.jsonl"))
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let mut images = std::collections::HashMap::new();
    for (k, line) in boxes.lines().filter(|l| !l.trim().is_empty()).enumerate() {
        let f: Vec<&str> = line.split(' ').collect();
        let img = images
            .entry(f[0].to_string())
            .or_insert_with(|| pixel::read_bgr(&dir.join("images").join(f[0])));
        let n: Vec<i64> = f[1..5].iter().map(|x| x.parse().unwrap()).collect();
        let b = IRect {
            x: n[0],
            y: n[1],
            w: n[2],
            h: n[3],
        };
        let got = pixel::tint(img, b, f[5].parse().unwrap());
        assert!(same(&format!("box {k}"), &want[k], &got, 0.0), "box {k}");
    }
}

/// Real frames, when the parity data is on this machine: every frame of
/// iris-detect/frames.txt against the bench's `frames` output in
/// iris22/out/.
#[test]
fn real_frames_read_as_iris_reads_them() {
    let Some(data) = std::env::var_os("SCW_PARITY_DATA").map(PathBuf::from) else {
        eprintln!("SCW_PARITY_DATA not set: the real frames are not checked");
        return;
    };
    let list = data.join("iris-detect/frames.txt");
    let out = data.join("iris22/out");
    if !list.is_file() || !out.is_dir() {
        eprintln!("no iris-detect/frames.txt or iris22/out/ in SCW_PARITY_DATA: skipped");
        return;
    }
    let m = pixel::models();
    let started = std::time::Instant::now();
    // The bench ran on this machine, with its C runtime: exactly.
    let (frames, reads, names, bad) = check_frames(&m, &list, &out, 0.0);
    eprintln!(
        "{frames} real frames, {reads} plate reads ({names} names) in {:.1} s",
        started.elapsed().as_secs_f64()
    );
    assert!(
        bad.is_empty(),
        "{} frames read differently: {bad:?}",
        bad.len()
    );
}
