//! IRIS 2.3's mining signal reader against IRIS's own C#, to the bit.
//!
//! The inputs (tests/fixtures/signal) are track-window crops of synthetic
//! scanner frames (make_signal_frames.py, cut by make_signal_fixtures.py)
//! and made-up sequences; the outputs (signal/out) are what IRIS 2.3's own
//! classes made of them, run by the reference bench iris23_bench:
//!
//! - looks.jsonl, looks_low.jsonl: MiningFinder's candidates, and
//!   MiningSignalReader's search and tracked looks (at IRIS's finder tau,
//!   and at 0.1 so the synthetic boxes are read), the straightened box's
//!   bytes as a SHA-1;
//! - boxes.jsonl: MiningBoxReader on given corners;
//! - ink.jsonl: BoxInk.Refine runs;
//! - units.json: BoxPoseFilter, LabelPlace, HudFov, IndexModel.MiningBoxAt,
//!   HudView.Box, LabelColours, MiningLabelState and MiningLabelWarp;
//! - track.jsonl: a clip (make_signal_sequence.py: found, followed, its
//!   value changed, gone, found again) through ScanWorker's search and
//!   MiningWorker, against MiningTracker - per frame the area captured, the
//!   search's look and the lock.

mod pixel;
mod signal;

use std::path::{Path, PathBuf};

use pixel::{d, differences_within, fixture_tolerance, read_bgr};
use scw_vision::signal::boxread::{CAP_SHARE, MiningBoxReader};
use scw_vision::signal::ink::BoxInk;
use scw_vision::signal::place::LabelPlace;
use scw_vision::signal::pose::{BoxPoseFilter, HudFov, focal_from_fov, hud_box};
use scw_vision::signal::reader::Expected;
use scw_vision::signal::state::{LabelColours, MiningLabelState};
use scw_vision::signal::tracker::MiningEvent;
use scw_vision::signal::warp::{self, LabelSprite};
use scw_vision::signal::{
    Bgr, BoxCorners, MiningFinder, MiningSettings, MiningSignalReader, MiningState, MiningTable,
    MiningTracker, PixelRect, Point2d, SignalRead, SignalState,
};
use scw_vision::{Image, Rect};
use serde_json::{Value, json};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signal")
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
    })
}

/// The image's size and the SHA-1 of its bytes, as the bench writes them.
fn sha(m: &Image<u8>) -> Value {
    let hex = sha1_smol::Sha1::from(&m.data)
        .digest()
        .to_string()
        .to_uppercase();
    json!({"size": [m.width, m.height, m.channels], "sha": hex})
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
    check_looks_in(
        name,
        &root,
        &root.join("looks.txt"),
        &root.join("out").join(name),
        tau,
    );
}

/// The looks of `list` (pictures in `root`) against IRIS's in `want` (the
/// bench's looks mode).
fn check_looks_in(name: &str, root: &Path, list: &Path, want: &Path, tau: f64) {
    let m = signal::models();
    let want = jsonl(want);
    let list = lines(list);
    assert_eq!(want.len(), list.len());
    let settings = MiningSettings {
        finder_tau: tau,
        ..MiningSettings::default()
    };
    let mut reader = MiningSignalReader::new(settings, m.finder.clone(), m.reader.clone());
    let (mut bad, mut reads, mut boxes) = (0, 0, 0);
    for (line, w) in list.iter().zip(&want) {
        let a: Vec<&str> = line.split_whitespace().collect();
        let (image, region) = crop(root, &a);
        let wh = a[7].parse::<usize>().unwrap();
        let expected = (a.len() > 9).then(|| Expected {
            centre: Point2d::new(f(a[9]), f(a[10])),
            digit_height: f(a[11]),
            reach: f(a[12]),
        });
        let mut alone = MiningFinder::new(m.finder.clone(), image.width, image.height, wh).unwrap();
        let candidates = alone.find(&image, 0.05);
        let r = match a[8] {
            "search" => reader.search(&image, region, wh),
            "track" => reader.track(&image, region, wh, true, expected),
            _ => reader.track(&image, region, wh, false, expected),
        };
        let canvas = if r.read {
            sha(reader.canvas().unwrap())
        } else {
            Value::Null
        };
        let got = json!({
            "line": line,
            "count": candidates.len(),
            "candidates": candidates.iter().take(25).map(|c| json!({
                "score": d(c.score),
                "cy": c.cell_y,
                "cx": c.cell_x,
                "corners": quad(&c.corners),
                "off": c.off,
            })).collect::<Vec<_>>(),
            "read": read(&r),
            "canvas": canvas,
        });
        if !same(&format!("{line}: "), w, &got) {
            bad += 1;
        }
        reads += usize::from(r.read);
        boxes += usize::from(r.state != SignalState::None);
    }
    eprintln!("{name}: {} looks, {boxes} boxes, {reads} read", list.len());
    assert_eq!(bad, 0, "{bad} of {} looks differ from IRIS's", list.len());
}

#[test]
fn looks_as_iris_looks() {
    check_looks("looks.jsonl", MiningSettings::default().finder_tau);
}

/// At a low tau the finder takes the synthetic boxes, so the search, the
/// tracked gate and the read all run.
#[test]
fn low_tau_looks_as_iris_looks() {
    check_looks("looks_low.jsonl", 0.1);
}

/// IRIS 2.3's search on real game frames, when SCW_PARITY_DATA has them:
/// iris23/looks.txt lists mining/frames' frames (from the list's folder, as
/// the bench reads them) with IRIS's default tracking boundary, and
/// iris23/looks.jsonl and looks_low.jsonl are the bench's looks mode on them
/// at IRIS's tau and at 0.1 (PORT.md). The frames are the user's screen:
/// they never go public.
#[test]
fn real_frames_searched_as_iris_searches() {
    let Some(data) = std::env::var_os("SCW_PARITY_DATA").map(PathBuf::from) else {
        eprintln!("SCW_PARITY_DATA not set: the real frames are not checked");
        return;
    };
    let (root, list) = (data.join("iris23"), data.join("iris23/looks.txt"));
    if !list.is_file() || !data.join("iris23/looks.jsonl").is_file() {
        eprintln!("no iris23/looks.txt or looks.jsonl in SCW_PARITY_DATA: skipped");
        return;
    }
    let tau = MiningSettings::default().finder_tau;
    check_looks_in(
        "real looks",
        &root,
        &list,
        &data.join("iris23/looks.jsonl"),
        tau,
    );
    let low = data.join("iris23/looks_low.jsonl");
    if low.is_file() {
        check_looks_in("real looks at 0.1", &root, &list, &low, 0.1);
    }
}

#[test]
fn boxes_read_as_iris_reads_them() {
    let m = signal::models();
    let want = jsonl(&fixtures().join("out/boxes.jsonl"));
    let list = lines(&fixtures().join("boxes.txt"));
    assert_eq!(want.len(), list.len());
    let mut reader = MiningBoxReader::new(m.reader.clone());
    let mut bad = 0;
    for (line, w) in list.iter().zip(&want) {
        let a: Vec<&str> = line.split_whitespace().collect();
        let image = read_bgr(&fixtures().join(a[0]));
        let r = reader.read(&image, &corners_at(&a, 1));
        let got = json!({
            "line": line,
            "read": r.map(|x| json!({
                "text": x.text,
                "margin": d(x.min_margin),
                "textColour": colour(x.text_colour),
                "backColour": colour(x.back_colour),
                "canvas": sha(&reader.canvas),
            })),
        });
        if !same(&format!("{line}: "), w, &got) {
            bad += 1;
        }
    }
    assert_eq!(bad, 0, "{bad} of {} boxes differ from IRIS's", list.len());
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

fn units() -> Vec<Value> {
    let path = fixtures().join("out/units.json");
    serde_json::from_str::<Value>(&std::fs::read_to_string(path).unwrap())
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn check_steps(kind: &str, case: usize, want: &[Value], got: &[Value]) -> bool {
    assert_eq!(want.len(), got.len());
    let mut ok = true;
    for (n, (w, g)) in want.iter().zip(got).enumerate() {
        if !same(&format!("{kind} {case} step {n}"), w, g) {
            ok = false;
            break;
        }
    }
    ok
}

/// A box that drifts, jumps, shrinks and stops, through the pose filter,
/// the label's place, the HUD view and MiningBoxAt.
#[test]
fn pose_and_place_as_iris_keeps_them() {
    let s = MiningSettings::default();
    let mut bad = 0;
    let cases: Vec<Value> = units()
        .into_iter()
        .filter(|c| c["kind"] == "pose")
        .collect();
    assert!(!cases.is_empty());
    for (k, case) in cases.iter().enumerate() {
        let (ww, wh) = (
            case["window"][0].as_i64().unwrap() as i32,
            case["window"][1].as_i64().unwrap() as i32,
        );
        let mut pose = BoxPoseFilter::new(&s);
        let mut place = LabelPlace::new(&s);
        let mut fov = HudFov::new(&s);
        let want = case["steps"].as_array().unwrap();
        let mut got = Vec::new();
        for w in want {
            let ms = json_f64(&w["ms"]);
            let set_fov = json_f64(&w["setFov"]);
            if !set_fov.is_nan() {
                fov.set_game_fov(set_fov, ms);
            }
            let b = json_quad(&w["box"]);
            pose.add(&b, ms);
            place.add(b.centre(), ms, wh, b.height() * CAP_SHARE);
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
            got.push(json!({
                "ms": d(ms),
                "box": quad(&b),
                "setFov": d(set_fov),
                "fov": d(shown),
                "corners": quad(&corners),
                "held": d(pose.held_height()),
                "settling": pose.size_settling(),
                "place": pt(place.place),
                "velocity": [d(place.velocity.0), d(place.velocity.1)],
                "fast": place.fast,
                "now": d(now),
                "at": quad(&at),
            }));
        }
        if !check_steps("pose", k, want, &got) {
            bad += 1;
        }
    }
    assert_eq!(
        bad,
        0,
        "{bad} of {} pose runs differ from IRIS's",
        cases.len()
    );
}

#[test]
fn hud_boxes_as_iris_draws_them() {
    let case = units().into_iter().find(|c| c["kind"] == "hud").unwrap();
    let want = case["steps"].as_array().unwrap();
    let got: Vec<Value> = want
        .iter()
        .map(|w| {
            let centre = json_point(&w["centre"]);
            let (length, height) = (json_f64(&w["length"]), json_f64(&w["height"]));
            let (ww, wh) = (
                w["window"][0].as_i64().unwrap() as i32,
                w["window"][1].as_i64().unwrap() as i32,
            );
            let (fov, elevation) = (json_f64(&w["fov"]), json_f64(&w["elevation"]));
            let b = hud_box(
                centre,
                length,
                height,
                ww,
                wh,
                focal_from_fov(fov, wh),
                elevation,
            );
            json!({
                "centre": pt(centre),
                "length": d(length),
                "height": d(height),
                "window": [ww, wh],
                "fov": d(fov),
                "elevation": d(elevation),
                "box": b.map(|x| quad(&x)),
            })
        })
        .collect();
    assert!(
        check_steps("hud", 0, want, &got),
        "HUD boxes differ from IRIS's"
    );
}

#[test]
fn colours_as_iris_blends_them() {
    let s = MiningSettings::default();
    let cases: Vec<Value> = units()
        .into_iter()
        .filter(|c| c["kind"] == "colours")
        .collect();
    assert!(!cases.is_empty());
    let mut bad = 0;
    for (k, case) in cases.iter().enumerate() {
        let mut colours =
            LabelColours::new(&s, json_colour(&case["text"]), json_colour(&case["back"]));
        let want = case["steps"].as_array().unwrap();
        let got: Vec<Value> = want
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
            .collect();
        if !check_steps("colours", k, want, &got) {
            bad += 1;
        }
    }
    assert_eq!(
        bad,
        0,
        "{bad} of {} colour runs differ from IRIS's",
        cases.len()
    );
}

#[test]
fn label_values_as_iris_shows_them() {
    let s = MiningSettings::default();
    let table = MiningTable::embedded();
    let cases: Vec<Value> = units()
        .into_iter()
        .filter(|c| c["kind"] == "label")
        .collect();
    assert!(!cases.is_empty());
    let mut bad = 0;
    for (k, case) in cases.iter().enumerate() {
        let start = case["value"].as_i64().map(|v| v as i32);
        let mut state = MiningLabelState::new(
            &s,
            0.0,
            start,
            start.and_then(|v| table.lookup(v).map(str::to_string)),
        );
        let want = case["steps"].as_array().unwrap();
        let got: Vec<Value> = want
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
                json!({
                    "state": st.as_str(),
                    "value": value,
                    "ms": d(ms),
                    "changed": changed,
                    "shown": state.value,
                    "label": state.label,
                    "ended": state.ended,
                })
            })
            .collect();
        if !check_steps("label", k, want, &got) {
            bad += 1;
        }
    }
    assert_eq!(
        bad,
        0,
        "{bad} of {} label runs differ from IRIS's",
        cases.len()
    );
}

/// The label's quad under a box, and the sprite warped onto a surface.
#[test]
fn labels_warped_as_iris_draws_them() {
    let s = MiningSettings::default();
    let case = units().into_iter().find(|c| c["kind"] == "warp").unwrap();
    let want = case["steps"].as_array().unwrap();
    let mut drawn = 0;
    let got: Vec<Value> = want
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
                    "sha": sha1_smol::Sha1::from(&px).digest().to_string().to_uppercase(),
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
        .collect();
    assert!(drawn > 0);
    assert!(
        check_steps("warp", 0, want, &got),
        "label warps differ from IRIS's"
    );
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

/// The clip as IRIS's pipeline runs it: searched while nothing is locked,
/// then followed in a track window round where the box should be.
#[test]
fn tracker_follows_as_iris_does() {
    let m = signal::models();
    let dir = fixtures().join("track");
    let head = lines(&dir.join("sequence.txt"))[0].clone();
    let h: Vec<&str> = head.split_whitespace().collect();
    let (ww, wh, interval, fov) = (i(h[0]), i(h[1]), f(h[2]), f(h[3]));
    let want = jsonl(&fixtures().join("out/track.jsonl"));
    let settings = MiningSettings {
        finder_tau: 0.1,
        ..MiningSettings::default()
    };
    let mut tracker = MiningTracker::new(settings, &m, MiningTable::embedded());
    tracker.game_fov_degrees = fov;
    let mut latest = f64::NEG_INFINITY;
    let (mut labels, mut ended, mut locks) = (Vec::new(), 0, 0);
    for (n, w) in want.iter().enumerate() {
        let ms = json_f64(&w["ms"]);
        let searching = tracker.locked().is_none();
        let area = tracker.wanted(ww, wh, latest, interval);
        let crop = w["crop"].as_str().unwrap();
        let image = read_bgr(&dir.join(crop));
        assert_eq!(
            (image.width, image.height),
            (area.w as usize, area.h as usize),
            "frame {n}: the area asked for"
        );
        let event = tracker.feed(&image, area, ww, wh, ms, ms + 5.0);
        let look = match &event {
            MiningEvent::Searching(r) | MiningEvent::Locked(r, _) => read(r),
            _ => Value::Null,
        };
        locks += usize::from(matches!(event, MiningEvent::Locked(..)));
        ended += usize::from(matches!(event, MiningEvent::Ended(_)));
        if let Some(l) = tracker.label().map(|l| l.text)
            && labels.last() != Some(&l)
        {
            labels.push(l);
        }
        latest = ms;
        let got = json!({
            "frame": w["frame"],
            "ms": d(ms),
            "mode": if searching { "search" } else { "track" },
            "rect": [area.x, area.y, area.w, area.h],
            "crop": crop,
            "look": look,
            "mining": lock(tracker.locked()),
            "boxAt": tracker.box_at(ms + 8.0).map(|b| quad(&b)),
        });
        assert!(
            same(&format!("frame {n} "), w, &got),
            "frame {n} differs from IRIS's"
        );
    }
    eprintln!(
        "{} frames: {locks} locks, labels {labels:?}, {ended} ended",
        want.len()
    );
    assert!(
        locks >= 2 && ended >= 1 && labels.len() >= 2,
        "the clip no longer locks, reads, changes and ends"
    );
}
