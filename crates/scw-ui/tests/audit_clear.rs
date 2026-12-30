//! Not in the Python: the audit queue cleared many reads at a time. A cleared
//! read is a dismissed one - the player's record stays, the pictures go - and
//! "clear all" stops at the newest one the page had counted. And the page is
//! told where the always-on reading stands.

use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};

use scw_input::{Device, InputState};
use scw_rsi::{Clock, FetchError, Reply as Fetched, Transport};
use scw_store::paths::{Mode, Roots};
use scw_store::reputation::Database;
use scw_ui::routes::{Reply, Request};
use scw_ui::{Hooks, Ui};

struct Quiet;

impl Transport for Quiet {
    fn get(&self, url: &str, _: &str, _: f64) -> Result<Fetched, FetchError> {
        panic!("no network: {url}")
    }
}

impl Clock for Quiet {
    fn time(&self) -> f64 {
        1_790_000_000.0
    }
    fn monotonic(&self) -> f64 {
        1000.0
    }
    fn sleep(&self, _: f64) {}
    fn uniform(&self, a: f64, b: f64) -> f64 {
        (a + b) / 2.0
    }
}

impl InputState for Quiet {
    fn key_down(&self, _: u32) -> bool {
        false
    }
    fn devices(&self) -> Vec<Device> {
        Vec::new()
    }
    fn buttons_down(&self, _: u32) -> u32 {
        0
    }
}

/// A read to audit, with its two pictures; its id.
fn raise(db: &Database, data: &Path, handle: &str) -> i64 {
    let n = db.open_audits().unwrap().len();
    let (frame, crop) = (format!("audit/{n}_f.jpg"), format!("audit/{n}_n.png"));
    for f in [&frame, &crop] {
        std::fs::write(data.join(f), b"x").unwrap();
    }
    db.add_audit(
        handle,
        Some(1.0),
        1,
        3,
        &json!([]),
        &frame,
        &crop,
        "",
        "weak_read",
    )
    .unwrap()
}

fn clear(ui: &Arc<Ui>, what: Value) -> Value {
    let body = serde_json::to_vec(&what).unwrap();
    let req = Request {
        method: "POST".into(),
        target: "/api/audit/clear".into(),
        headers: vec![
            ("Host".into(), "127.0.0.1:8731".into()),
            ("Content-Type".into(), "application/json".into()),
            ("Content-Length".into(), body.len().to_string()),
        ],
        body,
    };
    match ui.handle(&req) {
        Reply::Ok { body, .. } => serde_json::from_slice(&body).unwrap(),
        _ => panic!("not a JSON answer"),
    }
}

#[test]
fn many_audits_are_cleared_at_once() {
    let base = std::env::temp_dir().join(format!("scw-ui-auditclear-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let data = base.join("data");
    std::fs::create_dir_all(data.join("audit")).unwrap();
    let db = Database::open(&data.join("sc-watch.db")).unwrap();
    for h in ["EXMPLONE", "EXMPLTWO", "EXMPLTHREE", "EXMPLFOUR"] {
        db.record_sighting(h, Some(1.0), 1, 3).unwrap();
    }
    let ids: Vec<i64> = [
        "EXMPLONE",
        "EXMPLTWO",
        "EXMPLTWO",
        "EXMPLTHREE",
        "EXMPLFOUR",
    ]
    .iter()
    .map(|h| raise(&db, &data, h))
    .collect();
    let left = || -> Vec<i64> {
        let mut v: Vec<i64> = db
            .open_audits()
            .unwrap()
            .iter()
            .map(|a| a["id"].as_i64().unwrap())
            .collect();
        v.sort();
        v
    };
    let pictures = || std::fs::read_dir(data.join("audit")).unwrap().count();
    assert_eq!((left().len(), pictures()), (5, 10));

    let ui = Arc::new(Ui::new(
        Roots {
            mode: Mode::Chosen,
            program: base.join("program"),
            data: data.clone(),
        },
        Arc::new(Quiet),
        Arc::new(Quiet),
        Hooks {
            spawn: Box::new(|job| job()),
            reveal: Box::new(|_| Ok(())),
            speak: Box::new(|_| Ok(())),
            input: Box::new(|| Box::new(Quiet)),
            env: Arc::new(|_| None),
            today: Box::new(|| chrono::NaiveDate::from_ymd_opt(2026, 11, 28).unwrap()),
            utc: true,
        },
    ));

    // The selected ones; one already gone is not counted.
    let j = clear(&ui, json!({"ids": [ids[1], ids[2], 999]}));
    assert_eq!((&j["ok"], &j["cleared"]), (&json!(true), &json!(2)), "{j}");
    assert_eq!(left(), [ids[0], ids[3], ids[4]]);
    assert_eq!(pictures(), 6, "their pictures went too");

    // All the page had counted; one raised since stays.
    let j = clear(&ui, json!({"newest": ids[3]}));
    assert_eq!(j["cleared"], json!(2), "{j}");
    assert_eq!(left(), [ids[4]]);
    assert_eq!(pictures(), 2);

    // Nothing is cleared by an ask that is not clear.
    for bad in [
        json!({}),
        json!({"ids": ["all"]}),
        json!({"newest": "all"}),
        json!({"ids": [ids[4]], "newest": ids[4]}),
    ] {
        let j = clear(&ui, bad.clone());
        assert_eq!(j["ok"], json!(false), "{bad}: {j}");
    }
    assert_eq!(left(), [ids[4]]);

    // The players' records are as they were.
    let seen = ui.collect(None, "").unwrap()["contacts"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(seen, 4);
    let _ = std::fs::remove_dir_all(&base);
}
