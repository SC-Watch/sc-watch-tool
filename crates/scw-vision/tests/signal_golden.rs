//! IRIS 2.4's mining signal reader against IRIS's own C#, to the bit.
//!
//! The inputs (tests/fixtures/signal) are synthetic scanner frames
//! (make_signal_frames.py, cut by make_signal_fixtures.py) and a made-up
//! clip (make_signal_sequence.py); the outputs (signal/out) are what IRIS
//! 2.4's own classes made of them, run by the reference bench
//! iris24_bench:
//!
//! - looks.jsonl, looks_low.jsonl: MiningFinder's symbols and number ends
//!   (at tau 0.05), MiningSignalReader's search (as many reads as the area
//!   allows, until one locks) and tracked looks, at IRIS's finder tau and
//!   at 0.05, and the last number crop read, as a SHA-1;
//! - crops.jsonl: NumberCrop's plan and cut for a given symbol and end, the
//!   reader's network on the cut (its logits as a SHA-1), its tokens and
//!   number, and MiningBoxReader.Colours;
//! - ink.jsonl: BoxInk.Refine runs;
//! - units.json: BoxPoseFilter, LabelPlace, HudFov, IndexModel.MiningBoxAt
//!   and MiningPlaceAt, HudView, NumberCrop.Plan, NumberEnd, PinBox,
//!   MiningSignalReader.Choose and Pick, the reader's token rules,
//!   MiningLabelState, LabelFreeze, LabelColours, TrackingSchedule and
//!   MiningLabelWarp;
//! - track.jsonl: a clip (found, followed, its value changed, gone, found
//!   again) through ScanWorker's search and MiningWorker, against
//!   MiningTracker - per frame the area captured, the search's look, the
//!   worker's trace line and the lock.

mod pixel;
mod signal;

use std::path::{Path, PathBuf};

use pixel::{d, differences_within, fixture_tolerance, read_bgr};
use scw_vision::signal::boxread::{self, CAP_SHARE, SignalToken};
use scw_vision::signal::crop::{NumberCrop, number_end, pin_box, pin_digit_height};
use scw_vision::signal::finder::{MiningEndPeak, MiningFind, fits, halvings};
use scw_vision::signal::ink::BoxInk;
use scw_vision::signal::net::MiningReaderQuant;
use scw_vision::signal::place::LabelPlace;
use scw_vision::signal::pose::{
    BoxPoseFilter, HudFov, focal_from_fov, hud_box, rectify, row_direction, turn_slant,
};
use scw_vision::signal::reader::{Expected, area_share, choose, pick, search_pad, search_reads};
use scw_vision::signal::state::{LabelColours, LabelFreeze, MiningLabelState};
use scw_vision::signal::tracker::{MiningEvent, TrackLook, TrackingSchedule};
use scw_vision::signal::warp::{self, LabelSprite};
use scw_vision::signal::{
    Bgr, BoxCorners, MiningCandidate, MiningFinder, MiningPin, MiningSearch, MiningSettings,
    MiningSignalReader, MiningState, MiningTable, MiningTracker, PixelRect, Point2d, SignalKind,
    SignalRead, SignalState,
};
use scw_vision::{Image, Rect};
use serde_json::{Value, json};

/// IRIS's own table, without the rocks of Nyx I that it doesn't have.
fn iris_table() -> MiningTable {
    MiningTable::parse(scw_vision::mining::table::IRIS_TEXT)
}

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signal")
}

/// SCW_PARITY_DATA/iris24, when it holds `file`.
fn parity(file: &str) -> Option<PathBuf> {
    let Some(data) = std::env::var_os("SCW_PARITY_DATA").map(PathBuf::from) else {
        eprintln!("SCW_PARITY_DATA not set: the real frames are not checked");
        return None;
    };
    let dir = data.join("iris24");
    if !dir.join(file).is_file() {
        eprintln!("no iris24/{file} in SCW_PARITY_DATA: skipped");
        return None;
    }
    Some(dir)
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

fn jsonl(path: &Path) -> Vec<Value> {
    lines(path)
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// A number from a list (".NET's "nan" too).
fn f(s: &str) -> f64 {
    s.parse().unwrap()
}

fn i(s: &str) -> i32 {
    s.parse().unwrap()
}

fn pt(p: Point2d) -> Value {
    json!([d(p.x), d(p.y)])
}

fn quad(c: &BoxCorners) -> Value {
    json!([
        pt(c.top_left),
        pt(c.top_right),
        pt(c.bottom_right),
        pt(c.bottom_left)
    ])
}

fn rect(r: PixelRect) -> Value {
    json!([d(r.x), d(r.y), d(r.w), d(r.h)])
}

fn colour(c: Bgr) -> Value {
    json!([c.b, c.g, c.r])
}

fn pin(p: &MiningPin) -> Value {
    json!([d(p.centre.x), d(p.centre.y), d(p.width), d(p.height)])
}

fn read(r: &SignalRead) -> Value {
    json!({
        "state": r.state.as_str(),
        "text": r.text,
        "value": r.value,
        "corners": quad(&r.corners),
        "box": rect(r.signal_box),
        "digit": d(r.digit_height),
        "textColour": colour(r.text_colour),
        "backColour": colour(r.back_colour),
        "score": d(r.score),
        "margin": d(r.min_margin),
        "read": r.read,
        "pin": pin(&r.pin),
        "hasNumber": d(r.has_number),
        "end": r.end,
        "readArea": rect(r.read_area),
    })
}

fn search(s: &MiningSearch) -> Value {
    json!({
        "read": read(&s.read),
        "locked": s.locked,
        "rank": s.rank,
        "candidates": s.candidates,
        "others": s.others.iter().map(|(rank, r)| json!({"rank": rank, "read": read(r)})).collect::<Vec<_>>(),
    })
}

fn candidate(c: &MiningCandidate) -> Value {
    json!({
        "score": d(c.score),
        "cy": c.cell_y,
        "cx": c.cell_x,
        "pin": pin(&c.pin),
        "kind": c.kind.as_str(),
        "hasNumber": d(c.has_number),
        "end": pt(c.end),
    })
}

fn end_peak(e: &MiningEndPeak) -> Value {
    json!({"score": d(e.score), "cy": e.cell_y, "cx": e.cell_x, "at": pt(e.at)})
}

fn find(f: &MiningFind) -> Value {
    json!({
        "count": f.candidates.len(),
        "candidates": f.candidates.iter().take(25).map(candidate).collect::<Vec<_>>(),
        "endCount": f.ends.len(),
        "ends": f.ends.iter().take(25).map(end_peak).collect::<Vec<_>>(),
    })
}

fn plan(p: &NumberCrop, width: usize, height: usize) -> Value {
    json!({
        "straightened": p.straightened,
        "turn": d(p.turn),
        "slant": d(p.slant),
        "start": d(p.start),
        "end": d(p.end),
        "line": d(p.line),
        "digit": d(p.digit),
        "edges": [p.left, p.top, p.right, p.bottom],
        "size": [p.width, p.height],
        "startX": d(p.start_x()),
        "lineY": d(p.line_y()),
        "digitHeight": d(p.digit_height()),
        "band": p.band().iter().map(|&q| pt(q)).collect::<Vec<_>>(),
        "inside": p.band_inside(width, height),
        "inPicture": pt(p.in_picture(p.start + 3.0, p.line - 2.0)),
        "toPicture": p.to_picture.map(|m| m.iter().map(|&x| d(x)).collect::<Vec<_>>()),
    })
}

fn tokens(t: &[SignalToken]) -> Value {
    t.iter().map(|t| json!([t.class, d(t.margin)])).collect()
}

fn number(n: &Option<(String, f64)>) -> Value {
    n.as_ref().map_or(Value::Null, |(t, m)| json!([t, d(*m)]))
}

/// The image's size and the SHA-1 of its bytes, as the bench writes them.
fn sha(m: &Image<u8>) -> Value {
    json!({"size": [m.width, m.height, m.channels], "sha": sha1_upper(&m.data)})
}

fn sha1_upper(bytes: &[u8]) -> String {
    sha1_smol::Sha1::from(bytes)
        .digest()
        .to_string()
        .to_uppercase()
}

fn corners_at(a: &[&str], at: usize) -> BoxCorners {
    let p = |k: usize| Point2d::new(f(a[at + 2 * k]), f(a[at + 2 * k + 1]));
    BoxCorners::new(p(0), p(1), p(2), p(3))
}

fn json_point(v: &Value) -> Point2d {
    Point2d::new(
        v[0].as_f64().unwrap_or(f64::NAN),
        v[1].as_f64().unwrap_or(f64::NAN),
    )
}

fn json_quad(v: &Value) -> BoxCorners {
    BoxCorners::new(
        json_point(&v[0]),
        json_point(&v[1]),
        json_point(&v[2]),
        json_point(&v[3]),
    )
}

fn json_colour(v: &Value) -> Bgr {
    let c = |k: usize| v[k].as_u64().unwrap() as u8;
    Bgr {
        b: c(0),
        g: c(1),
        r: c(2),
    }
}

fn json_f64(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn json_pin(v: &Value) -> MiningPin {
    MiningPin::new(json_point(v), json_f64(&v[2]), json_f64(&v[3]))
}

fn json_kind(v: &Value) -> SignalKind {
    match v.as_str().unwrap() {
        "Pin" => SignalKind::Pin,
        "Em" => SignalKind::Em,
        "Ir" => SignalKind::Ir,
        "Cs" => SignalKind::Cs,
        k => panic!("kind {k}"),
    }
}

fn json_candidate(v: &Value) -> MiningCandidate {
    MiningCandidate {
        score: json_f64(&v["score"]),
        cell_y: v["cy"].as_u64().unwrap() as usize,
        cell_x: v["cx"].as_u64().unwrap() as usize,
        pin: json_pin(&v["pin"]),
        kind: json_kind(&v["kind"]),
        has_number: json_f64(&v["hasNumber"]),
        end: json_point(&v["end"]),
    }
}

fn json_tokens(v: &Value) -> Vec<SignalToken> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|t| SignalToken {
            class: t[0].as_u64().unwrap() as usize,
            margin: json_f64(&t[1]),
        })
        .collect()
}

/// Compares IRIS's document with the port's, printing the first few
/// differences under `what`; true when they agree.
fn same(what: &str, want: &Value, got: &Value) -> bool {
    let diffs = differences_within(want, got, fixture_tolerance());
    for x in diffs.iter().take(8) {
        eprintln!("  {what}{x}");
    }
    diffs.is_empty()
}

/// The window crop a list line names: the png (in `root`) with its top left
/// at (ox, oy) in the window, cut to the capture (x, y, w, h).
fn crop(root: &Path, a: &[&str]) -> (Image<u8>, Rect) {
    let img = read_bgr(&root.join(a[0]));
    let (ox, oy) = (i(a[1]), i(a[2]));
    let r = Rect::new(i(a[3]), i(a[4]), i(a[5]), i(a[6]));
    let c = img.crop(
        (r.x - ox) as usize,
        (r.y - oy) as usize,
        r.w as usize,
        r.h as usize,
    );
    (c, r)
}

fn check_looks(name: &str, tau: f64) {
    let root = fixtures();
    let (boxes, reads) = check_looks_in(
        name,
        &root,
        &root.join("looks.txt"),
        &root.join("out").join(name),
        tau,
    );
    assert!(
        boxes > 50 && reads > 50,
        "the fixture no longer finds and reads boxes"
    );
}

/// The looks of `list` (pictures in `root`) against IRIS's in `want` (the
/// bench's looks mode): how many found a box, and how many read one.
fn check_looks_in(name: &str, root: &Path, list: &Path, want: &Path, tau: f64) -> (usize, usize) {
    let m = signal::models();
    let table = iris_table();
    let want = jsonl(want);
    let list = lines(list);
    assert_eq!(want.len(), list.len());
    let settings = MiningSettings {
        finder_tau: tau,
        ..MiningSettings::default()
    };
    let mut reader = MiningSignalReader::new(settings.clone(), m.finder.clone(), m.reader.clone());
    let (mut bad, mut reads, mut boxes, mut locks) = (0, 0, 0, 0);
    for (line, w) in list.iter().zip(&want) {
        let a: Vec<&str> = line.split_whitespace().collect();
        let (image, region) = crop(root, &a);
        let (ww, wh, fov) = (i(a[7]), i(a[8]), f(a[9]));
        let mode = a[10];
        let expected = (a.len() > 11).then(|| Expected {
            centre: Point2d::new(f(a[11]), f(a[12])),
            digit_height: f(a[13]),
            reach: f(a[14]),
        });
        reader.game_fov_degrees = fov;
        let halved = halvings(wh, settings.halve_from_height);
        let pad = if mode == "search" {
            search_pad(image.height, wh, &settings)
        } else {
            0
        };
        let found = if fits(image.width, image.height, halved) {
            let mut alone =
                MiningFinder::new(m.finder.clone(), image.width, image.height, halved, pad)
                    .unwrap();
            find(&alone.find(&image, 0.05, 0.05))
        } else {
            Value::Null
        };
        let (look, last) = if mode == "search" {
            let top = search_reads(area_share(region, ww, wh), &settings);
            let s = reader.search(&image, region, ww, wh, top, |r| {
                MiningLabelState::is_number(r, &table)
            });
            let last = if s.locked || s.others.is_empty() {
                s.read.clone()
            } else {
                s.others.last().unwrap().1.clone()
            };
            locks += usize::from(s.locked);
            (search(&s), last)
        } else {
            let r = reader.track(&image, region, ww, wh, mode == "track", expected);
            (read(&r), r)
        };
        let crop = match reader.crop() {
            Some(c) if last.read => sha(c),
            _ => Value::Null,
        };
        let got = json!({"line": line, "find": found, "look": look, "crop": crop});
        if !same(&format!("{line}: "), w, &got) {
            bad += 1;
        }
        reads += usize::from(last.read);
        boxes += usize::from(last.found());
    }
    eprintln!(
        "{name}: {} looks, {boxes} boxes, {reads} read, {locks} locked",
        list.len()
    );
    assert_eq!(bad, 0, "{bad} of {} looks differ from IRIS's", list.len());
    (boxes, reads)
}

#[test]
fn looks_as_iris_looks() {
    check_looks("looks.jsonl", MiningSettings::default().finder_tau);
}

/// At a low tau the finder keeps far more symbols, so more of the search's
/// choices are made.
#[test]
fn low_tau_looks_as_iris_looks() {
    check_looks("looks_low.jsonl", 0.05);
}

/// IRIS 2.4's search on real game frames, when SCW_PARITY_DATA has them:
/// iris24/looks.txt lists mining/frames' frames (from the list's folder, as
/// the bench reads them) with IRIS's default tracking boundary and
/// looks_wide.txt the middle half of the window, and the .jsonl files are
/// the bench's looks mode on them (PORT.md). The frames are the user's
/// screen: they never go public.
#[test]
fn real_frames_searched_as_iris_searches() {
    let Some(dir) = parity("looks.jsonl") else {
        return;
    };
    let tau = MiningSettings::default().finder_tau;
    for name in ["looks", "looks_wide"] {
        let (list, want) = (
            dir.join(format!("{name}.txt")),
            dir.join(format!("{name}.jsonl")),
        );
        if list.is_file() && want.is_file() {
            check_looks_in(&format!("real {name}"), &dir, &list, &want, tau);
        }
    }
}

fn check_crops(name: &str, root: &Path, list: &Path, want: &Path) -> usize {
    let m = signal::models();
    let s = MiningSettings::default();
    let want = jsonl(want);
    let list = lines(list);
    assert_eq!(want.len(), list.len());
    let mut net = MiningReaderQuant::new(m.reader.clone());
    let (mut bad, mut values) = (0, 0);
    for (line, w) in list.iter().zip(&want) {
        let a: Vec<&str> = line.split_whitespace().collect();
        let (image, region) = crop(root, &a);
        let (ww, wh, fov) = (i(a[7]), i(a[8]), f(a[9]));
        let symbol = MiningPin::new(Point2d::new(f(a[10]), f(a[11])), f(a[12]), f(a[13]));
        let end = Point2d::new(f(a[14]), f(a[15]));
        let mut got = serde_json::Map::new();
        got.insert("line".into(), json!(line));
        let (text, back) = boxread::colours(&image, &symbol, end, &pin_box(&symbol, &s));
        got.insert("colours".into(), json!([colour(text), colour(back)]));
        let p = NumberCrop::plan(
            &symbol,
            end,
            Point2d::new(region.x as f64, region.y as f64),
            ww,
            wh,
            if fov.is_nan() {
                s.default_fov_degrees
            } else {
                fov
            },
            s.hud_elevation_degrees,
        );
        'one: {
            let Some(p) = p else {
                got.insert("plan".into(), Value::Null);
                break 'one;
            };
            got.insert("plan".into(), plan(&p, image.width, image.height));
            let Some(cut) = p.cut(&image) else {
                got.insert("cut".into(), Value::Null);
                break 'one;
            };
            got.insert("cut".into(), sha(&cut));
            let Some(logits) = net.run(
                &cut.data,
                cut.channels,
                cut.width,
                cut.height,
                p.start_x(),
                p.line_y(),
                p.digit_height(),
            ) else {
                got.insert("logits".into(), Value::Null);
                break 'one;
            };
            let mut raw = Vec::with_capacity(logits.classes * logits.steps * 4);
            for k in 0..logits.classes {
                for t in 0..logits.steps {
                    raw.extend(logits.at(k, t).to_le_bytes());
                }
            }
            let t = boxread::tokens(&logits);
            let n = boxread::number(&t);
            let value = n.as_ref().and_then(|(text, margin)| {
                boxread::value(text, *margin, s.pixel_min_margin_nats, s.max_digits)
            });
            values += usize::from(value.is_some());
            got.insert("steps".into(), json!(logits.steps));
            got.insert("classes".into(), json!(logits.classes));
            got.insert("logitsSha".into(), json!(sha1_upper(&raw)));
            got.insert("tokens".into(), tokens(&t));
            got.insert("text".into(), json!(boxread::token_text(&t)));
            got.insert("number".into(), number(&n));
            got.insert("value".into(), json!(value));
        }
        if !same(&format!("{line}: "), w, &Value::Object(got)) {
            bad += 1;
        }
    }
    eprintln!("{name}: {} crops, {values} values", list.len());
    assert_eq!(bad, 0, "{bad} of {} crops differ from IRIS's", list.len());
    values
}

#[test]
fn numbers_cut_and_read_as_iris_reads_them() {
    let root = fixtures();
    let values = check_crops(
        "crops",
        &root,
        &root.join("crops.txt"),
        &root.join("out/crops.jsonl"),
    );
    assert!(values > 50, "the fixture no longer reads numbers");
}

/// NumberCrop and the reader on real frames' symbols (iris24/crops.txt,
/// when SCW_PARITY_DATA has it).
#[test]
fn real_numbers_cut_and_read_as_iris_reads_them() {
    let Some(dir) = parity("crops.jsonl") else {
        return;
    };
    check_crops(
        "real crops",
        &dir,
        &dir.join("crops.txt"),
        &dir.join("crops.jsonl"),
    );
}

#[test]
fn ink_as_iris_finds_it() {
    let want = jsonl(&fixtures().join("out/ink.jsonl"));
    let list = lines(&fixtures().join("ink.txt"));
    assert_eq!(want.len(), list.len());
    let mut ink = BoxInk::new(&MiningSettings::default());
    let (mut bad, mut found) = (0, 0);
    for (n, (line, w)) in list.iter().zip(&want).enumerate() {
        let got = if line.trim() == "reset" {
            ink.reset();
            json!({"reset": true})
        } else {
            let a: Vec<&str> = line.split_whitespace().collect();
            let (image, region) = crop(&fixtures(), &a);
            let value = i(a[7]);
            let at = ink.refine(
                &image,
                region,
                &corners_at(&a, 8),
                (value >= 0).then_some(value),
            );
            found += usize::from(at.is_some());
            json!({"at": at.map(pt)})
        };
        if !same(&format!("ink line {}: ", n + 1), w, &got) {
            bad += 1;
        }
    }
    assert!(
        found > 100,
        "only {found} refinements: the fixture no longer exercises BoxInk"
    );
    assert_eq!(
        bad,
        0,
        "{bad} of {} ink looks differ from IRIS's",
        list.len()
    );
}

fn units(kind: &str) -> Vec<Value> {
    let path = fixtures().join("out/units.json");
    let cases: Vec<Value> = serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap())
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["kind"] == kind)
        .cloned()
        .collect();
    assert!(!cases.is_empty(), "no {kind} cases");
    cases
}

fn steps(case: &Value) -> &[Value] {
    case["steps"].as_array().unwrap()
}

fn check_steps(kind: &str, case: usize, want: &[Value], got: &[Value]) -> bool {
    assert_eq!(want.len(), got.len());
    for (n, (w, g)) in want.iter().zip(got).enumerate() {
        if !same(&format!("{kind} {case} step {n}"), w, g) {
            return false;
        }
    }
    true
}

/// Runs each case of `kind` through `run` (its steps' inputs to the port's
/// document) and compares.
fn check_units(kind: &str, mut run: impl FnMut(&Value) -> Vec<Value>) {
    let cases = units(kind);
    let mut bad = 0;
    for (k, case) in cases.iter().enumerate() {
        let got = run(case);
        if !check_steps(kind, k, steps(case), &got) {
            bad += 1;
        }
    }
    assert_eq!(
        bad,
        0,
        "{bad} of {} {kind} runs differ from IRIS's",
        cases.len()
    );
}

/// A box that drifts, jumps, shrinks and stops, through the pose filter,
/// the label's place (stopped now and then), the HUD view, MiningBoxAt and
/// MiningPlaceAt.
#[test]
fn pose_and_place_as_iris_keeps_them() {
    let s = MiningSettings::default();
    check_units("pose", |case| {
        let (ww, wh) = (
            case["window"][0].as_i64().unwrap() as i32,
            case["window"][1].as_i64().unwrap() as i32,
        );
        let mut pose = BoxPoseFilter::new(&s);
        let mut place = LabelPlace::new(&s);
        let mut fov = HudFov::new(&s);
        steps(case)
            .iter()
            .map(|w| {
                let ms = json_f64(&w["ms"]);
                let set_fov = json_f64(&w["setFov"]);
                if !set_fov.is_nan() {
                    fov.set_game_fov(set_fov, ms);
                }
                let b = json_quad(&w["box"]);
                let stop = (!w["stop"].is_null()).then(|| json_point(&w["stop"]));
                match stop {
                    Some(at) => place.stop(at),
                    None => {
                        pose.add(&b, ms);
                        place.add(b.centre(), ms, wh, b.height() * CAP_SHARE);
                    }
                }
                let shown = fov.shown(ms);
                let corners = pose.corners(ww, wh, shown, ms);
                let state = MiningState {
                    locked_ms: 0.0,
                    corners,
                    signal_box: corners.bounds(),
                    digit_height: pose.held_height() * CAP_SHARE,
                    text_colour: Bgr::default(),
                    back_colour: Bgr::default(),
                    value: Some(1),
                    label: Some("x".into()),
                    corners_ms: ms,
                    velocity_x: place.velocity.0,
                    velocity_y: place.velocity.1,
                    place_x: place.place.x,
                    place_y: place.place.y,
                };
                let now = json_f64(&w["now"]);
                let at = state.box_at(now, &s);
                let (px, py) = state.place_at(now, &s);
                json!({
                    "ms": d(ms),
                    "box": quad(&b),
                    "stop": stop.map(pt),
                    "setFov": d(set_fov),
                    "fov": d(shown),
                    "corners": quad(&corners),
                    "turn": d(corners.turn_degrees()),
                    "held": d(pose.held_height()),
                    "settling": pose.size_settling(),
                    "place": pt(place.place),
                    "velocity": [d(place.velocity.0), d(place.velocity.1)],
                    "stage": place.stage.as_str(),
                    "now": d(now),
                    "at": quad(&at),
                    "placeAt": [d(px), d(py)],
                })
            })
            .collect()
    });
}

/// HudView over the screen: the box, the row's direction, its turn and
/// slant, and the straightening transform.
#[test]
fn hud_views_as_iris_draws_them() {
    check_units("hud", |case| {
        steps(case)
            .iter()
            .map(|w| {
                let centre = json_point(&w["centre"]);
                let (length, height) = (json_f64(&w["length"]), json_f64(&w["height"]));
                let (ww, wh) = (
                    w["window"][0].as_i64().unwrap() as i32,
                    w["window"][1].as_i64().unwrap() as i32,
                );
                let (fov, elevation) = (json_f64(&w["fov"]), json_f64(&w["elevation"]));
                let focal = focal_from_fov(fov, wh);
                let b = hud_box(centre, length, height, ww, wh, focal, elevation);
                let row = row_direction(centre, ww, wh, focal, elevation);
                let ts = turn_slant(centre, ww, wh, focal, elevation);
                let m = rectify(centre, ww, wh, focal, elevation);
                json!({
                    "centre": pt(centre),
                    "length": d(length),
                    "height": d(height),
                    "window": [ww, wh],
                    "fov": d(fov),
                    "elevation": d(elevation),
                    "box": b.map(|x| quad(&x)),
                    "row": pt(row),
                    "turnSlant": ts.map(|(t, s)| json!([d(t), d(s)])),
                    "rectify": m.map(|m| m.iter().map(|&x| d(x)).collect::<Vec<_>>()),
                })
            })
            .collect()
    });
}

/// NumberCrop.Plan on made-up symbols and ends across the screen.
#[test]
fn number_crops_planned_as_iris_plans_them() {
    let s = MiningSettings::default();
    let mut straightened = 0;
    check_units("plans", |case| {
        steps(case)
            .iter()
            .map(|w| {
                let symbol = json_pin(&w["pin"]);
                let end = json_point(&w["end"]);
                let origin = json_point(&w["origin"]);
                let (ww, wh) = (
                    w["window"][0].as_i64().unwrap() as i32,
                    w["window"][1].as_i64().unwrap() as i32,
                );
                let fov = json_f64(&w["fov"]);
                let (aw, ah) = (
                    w["area"][0].as_u64().unwrap() as usize,
                    w["area"][1].as_u64().unwrap() as usize,
                );
                let p = NumberCrop::plan(
                    &symbol,
                    end,
                    origin,
                    ww,
                    wh,
                    if fov.is_nan() {
                        s.default_fov_degrees
                    } else {
                        fov
                    },
                    s.hud_elevation_degrees,
                );
                straightened += usize::from(p.as_ref().is_some_and(|p| p.straightened));
                json!({
                    "pin": pin(&symbol),
                    "end": pt(end),
                    "origin": pt(origin),
                    "window": [ww, wh],
                    "fov": d(fov),
                    "area": [aw, ah],
                    "plan": p.map(|p| plan(&p, aw, ah)),
                })
            })
            .collect()
    });
    assert!(straightened > 10, "few plans straighten the HUD");
}

/// NumberEnd.Of: a symbol, the finder's other symbols and the end
/// keypoints round it, along a row.
#[test]
fn number_ends_as_iris_finds_them() {
    let s = MiningSettings::default();
    check_units("ends", |case| {
        steps(case)
            .iter()
            .map(|w| {
                let symbol = json_candidate(&w["symbol"]);
                let row = json_point(&w["row"]);
                let found = MiningFind {
                    candidates: w["others"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(json_candidate)
                        .collect(),
                    ends: w["ends"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|e| MiningEndPeak {
                            score: json_f64(&e["score"]),
                            cell_y: e["cy"].as_u64().unwrap() as usize,
                            cell_x: e["cx"].as_u64().unwrap() as usize,
                            at: json_point(&e["at"]),
                        })
                        .collect(),
                };
                let (at, source) = number_end(
                    &symbol,
                    &found,
                    row,
                    s.finder_tau,
                    s.end_tau,
                    s.end_second_tau,
                );
                json!({
                    "symbol": candidate(&symbol),
                    "row": pt(row),
                    "others": found.candidates.iter().map(candidate).collect::<Vec<_>>(),
                    "ends": found.ends.iter().map(end_peak).collect::<Vec<_>>(),
                    "at": pt(at),
                    "source": source.as_str(),
                })
            })
            .collect()
    });
}

/// PinBox, Choose and Pick on made-up candidates, each look made up from
/// its candidate, with IRIS's lock rule.
#[test]
fn symbols_picked_as_iris_picks_them() {
    let s = MiningSettings::default();
    let table = iris_table();
    check_units("pick", |case| {
        steps(case)
            .iter()
            .map(|w| {
                let wh = w["windowHeight"].as_i64().unwrap() as i32;
                let top = w["top"].as_u64().unwrap() as usize;
                let cands: Vec<MiningCandidate> = w["candidates"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(json_candidate)
                    .collect();
                let values: Vec<Option<i32>> = w["values"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_i64().map(|v| v as i32))
                    .collect();
                let min_digit = s.min_digit_px * wh as f64 / 1440.0;
                let index = |c: &MiningCandidate| {
                    cands
                        .iter()
                        .position(|x| std::ptr::eq(x, c))
                        .expect("a candidate of the list")
                };
                let look = |c: &MiningCandidate| {
                    let b = pin_box(&c.pin, &s);
                    let v = values[index(c)];
                    SignalRead {
                        state: if v.is_some() {
                            SignalState::Signal
                        } else {
                            SignalState::Unreadable
                        },
                        value: v,
                        text: v.map(|v| v.to_string()).unwrap_or_default(),
                        corners: b,
                        signal_box: b.bounds(),
                        digit_height: pin_digit_height(&c.pin, &s),
                        score: c.score,
                        pin: c.pin,
                        has_number: c.has_number,
                        read: true,
                        ..SignalRead::nothing()
                    }
                };
                let picked = pick(&cands, &s, min_digit, top, look, |r| {
                    MiningLabelState::is_number(r, &table)
                });
                let expected = (!w["expected"].is_null()).then(|| Expected {
                    centre: json_point(&w["expected"]),
                    digit_height: json_f64(&w["expected"][2]),
                    reach: json_f64(&w["expected"][3]),
                });
                let origin = json_point(&w["origin"]);
                let chosen = choose(&cands, &s, min_digit, origin, expected).map(index);
                json!({
                    "windowHeight": wh,
                    "top": top,
                    "candidates": cands.iter().map(candidate).collect::<Vec<_>>(),
                    "values": values,
                    "boxes": cands.iter().map(|c| json!([quad(&pin_box(&c.pin, &s)), d(pin_digit_height(&c.pin, &s))])).collect::<Vec<_>>(),
                    "pick": search(&picked),
                    "origin": pt(origin),
                    "expected": expected.map(|e| json!([d(e.centre.x), d(e.centre.y), d(e.digit_height), d(e.reach)])),
                    "chosen": chosen,
                })
            })
            .collect()
    });
}

/// The reader's tokens made into text and a number.
#[test]
fn tokens_read_as_iris_reads_them() {
    let s = MiningSettings::default();
    check_units("tokens", |case| {
        steps(case)
            .iter()
            .map(|w| {
                let t = json_tokens(&w["tokens"]);
                let text = boxread::token_text(&t);
                let n = boxread::number(&t);
                let value = n.as_ref().and_then(|(text, margin)| {
                    boxread::value(text, *margin, s.pixel_min_margin_nats, s.max_digits)
                });
                json!({
                    "tokens": tokens(&t),
                    "text": text,
                    "number": number(&n),
                    "value": value,
                    "numberDigits": boxread::number_digits(&text),
                })
            })
            .collect()
    });
}

#[test]
fn colours_as_iris_blends_them() {
    let s = MiningSettings::default();
    check_units("colours", |case| {
        let mut colours =
            LabelColours::new(&s, json_colour(&case["text"]), json_colour(&case["back"]));
        steps(case)
            .iter()
            .map(|w| {
                let (t, b, now) = (
                    json_colour(&w["text"]),
                    json_colour(&w["back"]),
                    json_f64(&w["now"]),
                );
                let changed = colours.add(t, b, now);
                json!({
                    "text": colour(t),
                    "back": colour(b),
                    "now": d(now),
                    "changed": changed,
                    "shownText": colour(colours.text),
                    "shownBack": colour(colours.back),
                })
            })
            .collect()
    });
}

/// The label's value through reads, and the freeze beside it.
#[test]
fn label_values_as_iris_shows_them() {
    let s = MiningSettings::default();
    let table = iris_table();
    check_units("label", |case| {
        let start = case["value"].as_i64().map(|v| v as i32);
        let mut state = MiningLabelState::new(
            &s,
            0.0,
            start,
            start.and_then(|v| table.lookup(v).map(str::to_string)),
        );
        let mut freeze = LabelFreeze::new(&s);
        freeze.start(0.0);
        steps(case)
            .iter()
            .map(|w| {
                let st = match w["state"].as_str().unwrap() {
                    "None" => SignalState::None,
                    "Unreadable" => SignalState::Unreadable,
                    _ => SignalState::Signal,
                };
                let value = w["value"].as_i64().map(|v| v as i32);
                let r = SignalRead {
                    state: st,
                    value,
                    ..SignalRead::nothing()
                };
                let ms = json_f64(&w["ms"]);
                let changed = state.apply(&r, ms, &table);
                let is_number = MiningLabelState::is_number(&r, &table);
                let frozen = freeze.look(ms, r.found(), is_number, state.last_number_ms());
                json!({
                    "state": st.as_str(),
                    "value": value,
                    "ms": d(ms),
                    "changed": changed,
                    "shown": state.value,
                    "label": state.label,
                    "ended": state.ended,
                    "isNumber": is_number,
                    "lastNumberMs": d(state.last_number_ms()),
                    "frozen": frozen,
                })
            })
            .collect()
    });
}

/// TrackingSchedule: frames offered at a cap, and a read schedule taken
/// when the bench's read ran.
#[test]
fn schedules_as_iris_keeps_them() {
    check_units("schedule", |case| {
        let mut offer = TrackingSchedule::default();
        let mut reads = TrackingSchedule::default();
        steps(case)
            .iter()
            .map(|w| {
                let (ms, cap) = (json_f64(&w["ms"]), json_f64(&w["cap"]));
                let offered = offer.offer(ms, cap);
                let due = reads.due(ms, 20.0);
                let took = w["took"].as_bool().unwrap();
                if took {
                    reads.take(ms, 20.0);
                }
                let reset = w["reset"].as_bool().unwrap();
                if reset {
                    offer.reset();
                    reads.reset();
                }
                json!({
                    "ms": d(ms),
                    "cap": d(cap),
                    "offered": offered,
                    "due": due,
                    "took": took,
                    "reset": reset,
                })
            })
            .collect()
    });
}

/// The label's quad under a box, and the sprite warped onto a surface.
#[test]
fn labels_warped_as_iris_draws_them() {
    let s = MiningSettings::default();
    let mut drawn = 0;
    check_units("warp", |case| {
        steps(case)
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let b = json_quad(&w["box"]);
                let sp = &w["sprite"];
                let (sw, sh) = (
                    sp[0].as_u64().unwrap() as usize,
                    sp[1].as_u64().unwrap() as usize,
                );
                // the bench's made-up premultiplied pixels
                let mut bgra: Vec<u8> = (0..sw * sh * 4)
                    .map(|p| ((p * 131 + i * 17) % 251) as u8)
                    .collect();
                for px in bgra.as_chunks_mut::<4>().0 {
                    let a = px[3] as u32;
                    for c in px.iter_mut().take(3) {
                        *c = (*c as u32 * a / 255) as u8;
                    }
                }
                let sprite = LabelSprite {
                    bgra,
                    width: sw,
                    height: sh,
                    digit_px: json_f64(&sp[2]),
                    zoom: json_f64(&sp[3]),
                };
                let snap = w["snap"].as_bool().unwrap();
                let q = warp::place(&b, &sprite, &s, snap);
                let surface = q.map(|q| {
                    let bounds = q.bounds();
                    let (left, top) = (bounds.x.floor() - 2.0, bounds.y.floor() - 2.0);
                    let (sw, sh) = (bounds.w.ceil() as usize + 5, bounds.h.ceil() as usize + 5);
                    let mut px = vec![0u8; sw * 4 * sh];
                    warp::draw(&mut px, sw * 4, sw, sh, left, top, &sprite, &q);
                    drawn += 1;
                    json!({
                        "left": d(left),
                        "top": d(top),
                        "width": sw,
                        "height": sh,
                        "sha": sha1_upper(&px),
                    })
                });
                json!({
                    "box": quad(&b),
                    "sprite": [sw, sh, d(sprite.digit_px), d(sprite.zoom)],
                    "snap": snap,
                    "quad": q.map(|x| quad(&x)),
                    "drawn": surface,
                })
            })
            .collect()
    });
    assert!(drawn > 0);
}

fn lock(m: Option<&MiningState>) -> Value {
    let Some(m) = m else { return Value::Null };
    json!({
        "lockedMs": d(m.locked_ms),
        "corners": quad(&m.corners),
        "box": rect(m.signal_box),
        "digit": d(m.digit_height),
        "textColour": colour(m.text_colour),
        "backColour": colour(m.back_colour),
        "value": m.value,
        "label": m.label,
        "cornersMs": d(m.corners_ms),
        "velocity": [d(m.velocity_x), d(m.velocity_y)],
        "place": [d(m.place_x), d(m.place_y)],
    })
}

/// .NET's Math.Round(v, decimals) as IRIS's trace writes it (NaN and
/// infinities as null).
fn rounded(v: f64, decimals: i32) -> Value {
    if !v.is_finite() {
        return Value::Null;
    }
    let p = 10f64.powi(decimals);
    json!((v * p).round_ties_even() / p)
}

/// MiningWorker's trace line for a look (without its timings), the frame
/// taken at `ms` and looked at 5 ms later.
fn trace(ms: f64, r: &SignalRead, look: &TrackLook) -> Value {
    let found = r.found();
    let at = |v: f64, decimals: i32| {
        if found {
            rounded(v, decimals)
        } else {
            Value::Null
        }
    };
    let centre = r.corners.centre();
    let mut t = json!({
        "t": rounded(ms + 5.0, 2),
        "thr": "mng",
        "ev": "read",
        "seq": 0,
        "fms": rounded(ms, 2),
        "state": r.state.as_str(),
        "text": r.text,
        "score": rounded(r.score, 3),
        "margin": rounded(r.min_margin, 2),
        "x": at(centre.x, 1),
        "y": at(centre.y, 1),
        "dh": rounded(r.digit_height, 1),
        "pw": at(r.pin.width, 1),
        "ph": at(r.pin.height, 1),
        "hn": rounded(r.has_number, 2),
        "end": r.end,
        "rx": look.ink_centre.map_or(Value::Null, |p| rounded(p.x, 1)),
        "ry": look.ink_centre.map_or(Value::Null, |p| rounded(p.y, 1)),
        "fov": rounded(look.fov, 2),
        "read": r.read,
        "moved": look.moved,
        "label": look.label,
        "ended": look.ended,
        "stage": look.stage.as_str(),
        "frozen": look.frozen,
        "stopped": look.stopped,
    });
    if found {
        t["corners"] = r
            .corners
            .coordinates()
            .iter()
            .map(|&v| rounded(v, 1))
            .collect();
    }
    t
}

/// What a clip did, beside agreeing with IRIS.
struct Clip {
    locks: usize,
    ended: usize,
    labels: Vec<String>,
}

/// The clip `sequence` (its first line "windowWidth windowHeight interval
/// fov", then "png ms" a frame, "-" for an empty one) as IRIS's pipeline
/// runs it, against the bench's track mode in `want`: searched while
/// nothing is locked, then followed in a track window round where the box
/// should be. The captures are read from `crops` when given (the bench
/// saved them), else cut from the frames.
fn check_track(name: &str, sequence: &Path, want: &Path, crops: Option<&Path>) -> Clip {
    let m = signal::models();
    let dir = sequence.parent().unwrap();
    let head = lines(sequence)[0].clone();
    let h: Vec<&str> = head.split_whitespace().collect();
    assert_eq!(h.len(), 4, "a clip with its own tracking boundary");
    let (ww, wh, interval, fov) = (i(h[0]), i(h[1]), f(h[2]), f(h[3]));
    let want = jsonl(want);
    let mut tracker = MiningTracker::new(MiningSettings::default(), &m, iris_table());
    tracker.game_fov_degrees = fov;
    let empty = || {
        let p = dir.join("seq_empty.png");
        if p.is_file() {
            read_bgr(&p)
        } else {
            Image::new(ww as usize, wh as usize, 3)
        }
    };
    let mut latest = f64::NEG_INFINITY;
    let mut clip = Clip {
        locks: 0,
        ended: 0,
        labels: Vec::new(),
    };
    let mut traced = 0;
    for (n, w) in want.iter().enumerate() {
        let ms = json_f64(&w["ms"]);
        let searching = tracker.locked().is_none();
        let area = tracker.wanted(ww, wh, latest, interval);
        let image = match crops {
            Some(c) => read_bgr(&c.join(w["crop"].as_str().unwrap())),
            None => {
                let frame = w["frame"].as_str().unwrap();
                let full = if frame == "-" {
                    empty()
                } else {
                    read_bgr(&dir.join(frame))
                };
                full.crop(
                    area.x as usize,
                    area.y as usize,
                    area.w as usize,
                    area.h as usize,
                )
            }
        };
        assert_eq!(
            (image.width, image.height),
            (area.w as usize, area.h as usize),
            "{name} frame {n}: the area asked for"
        );
        let event = tracker.feed(&image, area, ww, wh, ms, ms + 5.0);
        let look = match &event {
            MiningEvent::Searching(s) | MiningEvent::Locked(s, _) => search(s),
            _ => Value::Null,
        };
        let line = match (&event, &tracker.look) {
            (MiningEvent::Tracked { read, .. } | MiningEvent::Ended(read), Some(l)) => {
                traced += 1;
                trace(ms, read, l)
            }
            _ => Value::Null,
        };
        clip.locks += usize::from(matches!(event, MiningEvent::Locked(..)));
        clip.ended += usize::from(matches!(event, MiningEvent::Ended(_)));
        if let Some(l) = tracker.label().map(|l| l.text)
            && clip.labels.last() != Some(&l)
        {
            clip.labels.push(l);
        }
        latest = ms;
        let got = json!({
            "frame": w["frame"],
            "ms": d(ms),
            "mode": if searching { "search" } else { "track" },
            "rect": [area.x, area.y, area.w, area.h],
            "crop": w["crop"],
            "look": look,
            "trace": line,
            "mining": lock(tracker.locked()),
            "boxAt": tracker.box_at(ms + 8.0).map(|b| quad(&b)),
        });
        assert!(
            same(&format!("{name} frame {n} "), w, &got),
            "{name} frame {n} differs from IRIS's"
        );
    }
    eprintln!(
        "{name}: {} frames, {traced} tracked looks, {} locks, labels {:?}, {} ended",
        want.len(),
        clip.locks,
        clip.labels,
        clip.ended
    );
    clip
}

#[test]
fn tracker_follows_as_iris_does() {
    let dir = fixtures().join("track");
    let clip = check_track(
        "clip",
        &dir.join("sequence.txt"),
        &fixtures().join("out/track.jsonl"),
        Some(&dir),
    );
    assert!(
        clip.locks >= 2 && clip.ended >= 1 && clip.labels.len() >= 2,
        "the clip no longer locks, reads, changes and ends"
    );
}

/// The tracker on real clips of game frames (iris24/track/*.txt and the
/// bench's answers in iris24/track/out, when SCW_PARITY_DATA has them).
#[test]
fn tracker_follows_real_clips_as_iris_does() {
    let Some(dir) = parity("track/out/steady.jsonl") else {
        return;
    };
    let mut names: Vec<PathBuf> = std::fs::read_dir(dir.join("track"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    names.sort();
    for sequence in names {
        let stem = sequence.file_stem().unwrap().to_string_lossy().into_owned();
        let want = dir.join("track/out").join(format!("{stem}.jsonl"));
        if want.is_file() {
            check_track(&format!("real {stem}"), &sequence, &want, None);
        }
    }
}
