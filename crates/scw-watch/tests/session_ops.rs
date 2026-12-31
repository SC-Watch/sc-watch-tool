//! The session against watch.Session itself
//! (tests/fixtures/make_session_ops.py): the same frames, the same scripted
//! reads and key presses on the same fake clock give the same lines, status
//! changes, alerts, log events, lookups, detector calls, sightings.csv,
//! database rows, audit pictures, summary and exit code - and the clock ends
//! at the same moment to the last bit, so every wait loop turned the same
//! number of times. Chat reads play the lines scripted for each frame
//! (chat.read_located faked on both sides).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use chrono::{DateTime, NaiveDateTime};
use rusqlite::Connection;
use scw_input::{Device, InputState};
use scw_ocr::chat::{ChatLine, Place};
use scw_rsi::Clock;
use scw_store::board::Board;
use scw_store::housekeeping::{Policy, run_now};
use scw_store::reputation::Database;
use scw_vision::names::NameKind;
use scw_vision::pipeline::Contact;
use scw_vision::{Image, Rect};
use scw_watch::enricher::Pending;
use scw_watch::session::{ChatReader, Detector, FlagFile, Frames, Keys, LookupQueue, Tracking};
use scw_watch::sinks::{AlertSink, AudioHealth, Console, EventLog, Spoken};
use scw_watch::{Mode, Parts, Session, SessionOptions, SightingsLog, Stop};
use serde_json::{Map, Value, json};

struct FakeClock(Mutex<(f64, f64)>);

impl Clock for FakeClock {
    fn time(&self) -> f64 {
        self.0.lock().unwrap().0
    }
    fn monotonic(&self) -> f64 {
        self.0.lock().unwrap().1
    }
    fn sleep(&self, s: f64) {
        let mut c = self.0.lock().unwrap();
        if s > 0.0 {
            c.0 += s;
            c.1 += s;
        }
        assert!(c.1 <= 1000.0 + 600.0, "runaway scenario: ten fake minutes");
    }
    fn uniform(&self, a: f64, b: f64) -> f64 {
        (a + b) / 2.0
    }
}

#[derive(Default)]
struct Rec {
    said: Vec<String>,
    status: Vec<String>,
    printed: String,
    alerts: Vec<Value>,
    events: Vec<Value>,
    submits: Vec<Value>,
    detects: Vec<Value>,
    grabs: usize,
    released: usize,
    summary: Option<Value>,
    stop_polls: usize,
    chats: Vec<Value>,
    key_polls: usize,
}

type R = Arc<Mutex<Rec>>;

struct Con(R);

impl Console for Con {
    fn say(&self, text: &str) {
        self.0.lock().unwrap().said.push(text.into());
    }
    fn status(&self, text: &str) {
        let mut r = self.0.lock().unwrap();
        if r.status.last().map(String::as_str) != Some(text) {
            r.status.push(text.into());
        }
    }
    fn print(&self, text: &str) {
        let mut r = self.0.lock().unwrap();
        r.printed.push_str(text);
        r.printed.push('\n');
    }
    fn eprint(&self, text: &str) {
        self.print(text);
    }
}

struct Alerts(R, AudioHealth);

impl AlertSink for Alerts {
    fn event(&self, kind: &str, handle: Option<&str>, flags: &[String], range_km: Option<f64>) {
        let mut kw = Map::new();
        if let Some(h) = handle {
            kw.insert("handle".into(), json!(h));
        }
        if !flags.is_empty() {
            kw.insert("flags".into(), json!(flags));
        }
        if let Some(k) = range_km {
            kw.insert("range_km".into(), json!(k));
        }
        self.0.lock().unwrap().alerts.push(json!([kind, kw]));
    }
    fn burst_result(&self, contacts: &[Spoken]) {
        let p: Vec<Value> = contacts
            .iter()
            .map(|s| {
                json!({"handle": s.handle, "range_km": s.range_km, "flags": s.flags,
                       "reason": s.reason, "said": s.said})
            })
            .collect();
        self.0.lock().unwrap().alerts.push(json!(["burst", p]));
    }
    fn say(&self, text: &str) {
        self.0.lock().unwrap().alerts.push(json!(["say", text]));
    }
    fn close(&self) {
        self.0.lock().unwrap().alerts.push(json!(["close"]));
    }
    fn health(&self) -> AudioHealth {
        self.1.clone()
    }
}

struct Log(R);

impl EventLog for Log {
    fn event(&self, kind: &str, fields: &[(&str, Value)]) {
        let m: Map<String, Value> = fields
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        self.0.lock().unwrap().events.push(json!([kind, m]));
    }
    fn close(&self, summary: &[(&str, Value)]) {
        let m: Map<String, Value> = summary
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        self.0.lock().unwrap().summary = Some(Value::Object(m));
    }
}

/// The lookup queue: records what is submitted; at shutdown, `queued`
/// lookups are waiting, one fewer every `every` seconds after the first look.
struct Queue {
    rec: R,
    queued: Option<usize>,
    every: f64,
    t0: Mutex<Option<f64>>,
    clock: Arc<FakeClock>,
}

impl LookupQueue for Queue {
    fn submit(&self, handle: &str, p: Option<Pending>) {
        let (crops, km, votes, total, variants) = match &p {
            Some(p) => {
                // each crop as [key, height, width, sum of its bytes]
                let held: Vec<Value> =
                    [("crop_name", &p.crops.name), ("crop_range", &p.crops.range)]
                        .into_iter()
                        .filter_map(|(k, img)| {
                            img.as_ref().map(|i| {
                                let sum: u64 = i.data.iter().map(|&b| b as u64).sum();
                                json!([k, i.height, i.width, sum])
                            })
                        })
                        .collect();
                let crops = if held.is_empty() {
                    Value::Null
                } else {
                    Value::Array(held)
                };
                let v: Vec<Value> = p.variants.iter().map(|(n, c)| json!([n, c])).collect();
                (crops, json!(p.range_km), p.votes, p.total, v)
            }
            None => (Value::Null, Value::Null, 0, 0, vec![]),
        };
        self.rec
            .lock()
            .unwrap()
            .submits
            .push(json!([handle, crops, km, votes, total, variants]));
    }
    fn waiting(&self) -> Option<usize> {
        let n0 = self.queued?;
        let now = self.clock.monotonic();
        let t0 = *self.t0.lock().unwrap().get_or_insert(now);
        Some(n0.saturating_sub(((now - t0) / self.every) as usize))
    }
    fn stop(&mut self) {}
}

fn frame(i: usize, w: usize, h: usize) -> Image<u8> {
    let mut f = Image::new(w, h, 3);
    for y in 0..h {
        for x in 0..w {
            for c in 0..3 {
                f.data[(y * w + x) * 3 + c] = ((i * 40 + y * 3 + x + c * 7) % 256) as u8;
            }
        }
    }
    f.data[0] = i as u8;
    f
}

struct Src {
    ids: Vec<usize>,
    looping: bool,
    i: usize,
    done: bool,
    rec: R,
    restart_at: Option<usize>,
    flag: PathBuf,
    size: (usize, usize),
}

impl Frames for Src {
    fn grab(&mut self) -> Option<Image<u8>> {
        if self.i >= self.ids.len() && !self.looping {
            self.done = true;
            return None;
        }
        let n = self.ids[self.i % self.ids.len()];
        self.i += 1;
        let grabs = {
            let mut r = self.rec.lock().unwrap();
            r.grabs += 1;
            r.grabs
        };
        if self.restart_at == Some(grabs) {
            std::fs::write(&self.flag, b"").unwrap();
        }
        Some(frame(n, self.size.0, self.size.1))
    }
    fn exhausted(&self) -> bool {
        self.done
    }
    fn release(&mut self) {
        self.rec.lock().unwrap().released += 1;
    }
}

fn kind(s: &str) -> NameKind {
    match s {
        "player" => NameKind::Player,
        "ship_serial" => NameKind::ShipSerial,
        "npc_crew" => NameKind::NpcCrew,
        "unknown_contact" => NameKind::UnknownContact,
        "world_label" => NameKind::WorldLabel,
        "unreadable" => NameKind::Unreadable,
        other => panic!("{other}"),
    }
}

fn rect(v: &Value) -> Rect {
    let n = |i: usize| v[i].as_i64().unwrap() as i32;
    Rect::new(n(0), n(1), n(2), n(3))
}

struct Script {
    contacts: Value,
    scan: Value,
    rec: R,
}

/// chat.read_located, scripted: the frame's lines and place, or a failure.
struct ChatScript {
    chat: Value,
    region: Option<[f64; 4]>,
    rec: R,
}

impl ChatReader for ChatScript {
    fn read(&mut self, frame: &Image<u8>) -> Result<(Vec<ChatLine>, Place), String> {
        let i = frame.data[0] as usize;
        self.rec
            .lock()
            .unwrap()
            .chats
            .push(json!([i, self.region.map(|r| r.to_vec())]));
        match &self.chat[i.to_string()] {
            Value::String(s) if s == "error" => Err("RuntimeError: the OCR fell over".into()),
            Value::Array(a) => {
                let lines = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| ChatLine {
                        handle: l[0].as_str().unwrap().into(),
                        text: l[1].as_str().unwrap().into(),
                        conf: l[2].as_f64().unwrap(),
                    })
                    .collect();
                let place = match a[1].as_str().unwrap() {
                    "helmet on" => Place::HelmetOn,
                    "helmet off" => Place::HelmetOff,
                    "your region" => Place::Set,
                    _ => Place::Both,
                };
                Ok((lines, place))
            }
            _ => Ok((
                Vec::new(),
                if self.region.is_some() {
                    Place::Set
                } else {
                    Place::Both
                },
            )),
        }
    }
}

impl Detector for Script {
    fn detect(&mut self, frame: &Image<u8>, mode: Mode) -> Vec<Contact> {
        let i = frame.data[0] as usize;
        self.rec
            .lock()
            .unwrap()
            .detects
            .push(json!([i, mode.as_str()]));
        let list = self.contacts[i.to_string()]
            .as_array()
            .cloned()
            .unwrap_or_default();
        list.iter()
            .map(|c| Contact {
                name: c["name"].as_str().map(String::from),
                kind: kind(c["kind"].as_str().unwrap()),
                range_km: c["km"].as_f64(),
                name_box: rect(&c["nb"]),
                range_box: rect(&c["rb"]),
            })
            .collect()
    }
    fn scan(&mut self, frame: &Image<u8>) -> Vec<Rect> {
        let i = frame.data[0] as usize;
        self.scan[i.to_string()]
            .as_array()
            .map(|l| l.iter().map(rect).collect())
            .unwrap_or_default()
    }
}

struct ScriptKeys {
    modes: Vec<Mode>,
    specs: Vec<String>,
    tokens: Vec<usize>,
    press: Value,
    fired: HashSet<(String, u64)>,
    stop_at: Option<usize>,
    linger: usize,
    label: String,
    rec: R,
    /// When the always-on key is pressed (this port only).
    track_at: Vec<f64>,
    clock: Arc<FakeClock>,
}

impl Keys for ScriptKeys {
    fn modes(&self) -> Vec<Mode> {
        self.modes.clone()
    }
    fn pressed(&mut self, i: usize) -> Result<bool, Stop> {
        let n = {
            let mut r = self.rec.lock().unwrap();
            r.key_polls += 1;
            if let Some(at) = self.stop_at
                && r.grabs >= at
            {
                r.stop_polls += 1;
                if r.stop_polls > self.linger {
                    return Err(Stop);
                }
            }
            r.grabs
        };
        let spec = &self.specs[i];
        for at in self.press[spec].as_array().cloned().unwrap_or_default() {
            let at = at.as_u64().unwrap();
            if at == n as u64 && self.fired.insert((spec.clone(), at)) {
                return Ok(true);
            }
        }
        Ok(false)
    }
    fn drain(&mut self) {}
    fn partial(&mut self, i: usize) -> (usize, usize, Vec<String>) {
        (0, self.tokens[i], vec![])
    }
    fn waiting_label(&self) -> String {
        self.label.clone()
    }
    fn tracking_switched(&mut self) -> bool {
        let now = self.clock.time();
        let n = self.track_at.len();
        self.track_at.retain(|t| *t > now);
        (n - self.track_at.len()) % 2 == 1
    }
}

struct NoDevices;

impl InputState for NoDevices {
    fn key_down(&self, _: u32) -> bool {
        false
    }
    fn devices(&self) -> Vec<Device> {
        vec![]
    }
    fn buttons_down(&self, _: u32) -> u32 {
        0
    }
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn rows(c: &Connection, sql: &str) -> Value {
    let mut s = c.prepare(sql).unwrap();
    let n = s.column_count();
    Value::Array(
        s.query_map([], |r| {
            Ok(Value::Array(
                (0..n)
                    .map(|i| match r.get_ref(i).unwrap() {
                        rusqlite::types::ValueRef::Null => Value::Null,
                        rusqlite::types::ValueRef::Integer(x) => json!(x),
                        rusqlite::types::ValueRef::Real(x) => json!(x),
                        rusqlite::types::ValueRef::Text(x) => {
                            json!(String::from_utf8_lossy(x))
                        }
                        rusqlite::types::ValueRef::Blob(_) => json!("<blob>"),
                    })
                    .collect(),
            ))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect(),
    )
}

fn tables(path: &Path) -> Value {
    if !path.exists() {
        return Value::Null;
    }
    let c = Connection::open(path).unwrap();
    json!({
        "players": rows(&c, "SELECT handle, sightings FROM players ORDER BY handle"),
        "sightings": rows(&c, "SELECT handle, range_km, votes, total FROM sightings ORDER BY id"),
        "audits": rows(&c, "SELECT handle, range_km, votes, total, variants, reason, crop_name, \
                            crop_range, frame_path FROM audits ORDER BY id"),
    })
}

/// A PNG as [[[b, g, r], ...], ...], as imgio.imread(...).tolist().
fn png_pixels(path: &Path) -> Value {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let (w, h) = (info.width as usize, info.height as usize);
    Value::Array(
        (0..h)
            .map(|y| {
                Value::Array(
                    (0..w)
                        .map(|x| {
                            let p = &buf[(y * w + x) * 3..(y * w + x) * 3 + 3];
                            json!([p[2], p[1], p[0]])
                        })
                        .collect(),
                )
            })
            .collect(),
    )
}

/// A JPEG's [height, width], from its start-of-frame marker.
fn jpeg_size(path: &Path) -> Value {
    let b = std::fs::read(path).unwrap();
    let mut i = 2;
    while i + 9 < b.len() {
        assert_eq!(b[i], 0xFF);
        let m = b[i + 1];
        let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
        if (0xC0..=0xC2).contains(&m) {
            let h = u16::from_be_bytes([b[i + 5], b[i + 6]]);
            let w = u16::from_be_bytes([b[i + 7], b[i + 8]]);
            return json!([h, w]);
        }
        i += 2 + len;
    }
    panic!("no frame header in {}", path.display());
}

fn options(a: &Value, cfg: &Value) -> SessionOptions {
    let f = |k: &str| a[k].as_f64().unwrap();
    let u = |k: &str| a[k].as_u64().unwrap() as usize;
    let b = |k: &str| a[k].as_bool().unwrap();
    SessionOptions {
        key_mode: a["trigger"] == "key" && a["replay"].is_null(),
        replay: !a["replay"].is_null(),
        burst: u("burst"),
        burst_spacing: f("burst_spacing"),
        ping_delay: f("ping_delay"),
        queue_max: u("queue_max"),
        min_votes: u("min_votes"),
        rsi_min_votes: u("rsi_min_votes"),
        verbose: b("verbose"),
        debug: b("debug"),
        audit: b("audit"),
        dual_on_read: b("dual_on_read"),
        focus_always: b("focus_always"),
        hz: f("hz"),
        auto_read_delay: f("auto_read_delay"),
        seconds: f("seconds"),
        radius: f("radius"),
        expire: f("expire"),
        cooldown: f("cooldown"),
        audit_keep_frame: cfg["audit_keep_frame"].as_bool().unwrap(),
        audit_frame_quality: cfg["audit_frame_quality"].as_u64().unwrap() as u8,
        housekeeping_enabled: cfg["housekeeping_enabled"].as_bool().unwrap(),
        housekeeping_every_min: cfg["housekeeping_every_min"].as_f64().unwrap(),
        chat_region: None,
        // watch.py has no completion of short reads
        complete_short_reads: 0.0,
    }
}

fn utc(wall: f64) -> NaiveDateTime {
    let secs = wall.floor();
    DateTime::from_timestamp(secs as i64, ((wall - secs) * 1e9) as u32)
        .unwrap()
        .naive_utc()
}

#[test]
fn session_matches_watch_py() {
    let fx: Value = serde_json::from_slice(
        &std::fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/session_ops.json"),
        )
        .unwrap(),
    )
    .unwrap();
    let size = (
        fx["w"].as_u64().unwrap() as usize,
        fx["h"].as_u64().unwrap() as usize,
    );
    let mut bad: Vec<String> = Vec::new();
    for (n, s) in fx["scenarios"].as_array().unwrap().iter().enumerate() {
        let name = s["name"].as_str().unwrap();
        let sc = &s["scenario"];
        let root =
            std::env::temp_dir().join(format!("scw-watch-session-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let clock = Arc::new(FakeClock(Mutex::new((1_790_000_000.0, 1000.0))));
        let rec: R = Arc::new(Mutex::new(Rec::default()));
        let mut opts = options(&s["args"], &s["cfg"]);
        opts.chat_region =
            scw_watch::parse_chat_region(s["chat_region"].as_str().unwrap_or("auto")).unwrap();

        let db_path = root.join("sc-watch.db");
        let db = (!sc["no_db"].as_bool().unwrap_or(false)).then(|| {
            let mut db = Database::open(&db_path).unwrap();
            let c = clock.clone();
            db.clock = Box::new(move || c.time());
            db.utc_dates = true;
            db.add_report(
                "EXMPLKNOWN",
                "unprovoked_attack",
                "rammed us",
                "",
                "self",
                false,
            )
            .unwrap();
            db.add_report("EXMPLKNOWN", "camping", "", "", "self", false)
                .unwrap();
            db.add_ignored("EXMPLIGNORE", "test").unwrap();
            if let Some(m) = sc["seen_before"].as_object() {
                for (h, k) in m {
                    for _ in 0..k.as_u64().unwrap() {
                        db.record_sighting(h, Some(1.0), 1, 1).unwrap();
                    }
                }
            }
            db
        });

        let (modes, specs, tokens, label) = if opts.key_mode {
            // the scenario's chat key: its last --chat-key
            let argv: Vec<&str> = s["argv"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let chat_key = argv
                .windows(2)
                .filter(|w| w[0] == "--chat-key")
                .map(|w| w[1])
                .next_back()
                .unwrap_or("off");
            let binds =
                scw_watch::parse_bindings("0", "9", "7", chat_key, true, &NoDevices).unwrap();
            (
                binds.iter().map(|(m, _)| Mode::parse(m).unwrap()).collect(),
                binds.iter().map(|(_, b)| b.spec.clone()).collect(),
                binds.iter().map(|(_, b)| b.tokens.len()).collect(),
                scw_watch::waiting_label(&binds),
            )
        } else {
            (vec![], vec![], vec![], String::new())
        };
        let health = sc.get("health").map(|h| AudioHealth {
            failures: h["failures"].as_u64().unwrap_or(0),
            repairs: h["repairs"].as_u64().unwrap_or(0),
            last_error: h["last_error"].as_str().unwrap_or("").into(),
            available: json!({"tones": true, "speech": h["speech"].as_bool().unwrap_or(true)}),
            expired: h["expired"].as_u64().unwrap_or(0),
            max_alert_age: 20.0,
        });
        let alerts: Option<Arc<dyn AlertSink>> = (!sc["no_alerts"].as_bool().unwrap_or(false))
            .then(|| {
                Arc::new(Alerts(
                    rec.clone(),
                    health.unwrap_or(AudioHealth {
                        available: json!({"tones": true, "speech": true}),
                        ..AudioHealth::default()
                    }),
                )) as Arc<dyn AlertSink>
            });
        let flag = root.join("restart.flag");
        let hk_root = root.clone();
        let c2 = clock.clone();
        let parts = Parts {
            frames: Box::new(Src {
                ids: sc["ids"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_u64().unwrap() as usize)
                    .collect(),
                looping: sc["loop"].as_bool().unwrap(),
                i: 0,
                done: false,
                rec: rec.clone(),
                restart_at: sc["restart_at"].as_u64().map(|v| v as usize),
                flag: flag.clone(),
                size,
            }),
            detector: Box::new(Script {
                contacts: fx["contacts"].clone(),
                scan: sc.get("scan").cloned().unwrap_or(json!({})),
                rec: rec.clone(),
            }),
            chat: Some(Box::new(ChatScript {
                chat: sc.get("chat").cloned().unwrap_or(json!({})),
                region: opts.chat_region,
                rec: rec.clone(),
            })),
            keys: Box::new(ScriptKeys {
                modes,
                specs,
                tokens,
                press: sc.get("press").cloned().unwrap_or(json!({})),
                fired: HashSet::new(),
                stop_at: sc["stop_at"].as_u64().map(|v| v as usize),
                linger: sc["linger"].as_u64().unwrap_or(0) as usize,
                label,
                rec: rec.clone(),
                track_at: Vec::new(),
                clock: clock.clone(),
            }),
            console: Arc::new(Con(rec.clone())),
            alerts,
            log: Arc::new(Log(rec.clone())),
            db,
            lookups: Box::new(Queue {
                rec: rec.clone(),
                queued: sc["queued"].as_u64().map(|v| v as usize),
                every: sc["drain_every"].as_f64().unwrap_or(0.5),
                t0: Mutex::new(None),
                clock: clock.clone(),
            }),
            sightings: SightingsLog::open(&root.join("sightings.csv")).unwrap(),
            clock: clock.clone(),
            local_now: Box::new(move || utc(c2.time())),
            data_root: root.clone(),
            restart: Box::new(FlagFile {
                path: flag.clone(),
                relaunch: Box::new(|| "OSError: simulated execv failure".into()),
            }),
            housekeeper: Box::new(move |db, now| {
                let policy = Policy::load(&hk_root.join("housekeeping.json"), None);
                run_now(&policy, &hk_root, db, now, true)
            }),
            stop: Arc::new(AtomicBool::new(false)),
        };
        let mut session = Session::new(opts, parts);
        let rc = session.run();
        let counters = json!([session.frames, session.triggers, session.announced]);
        drop(session);

        let t = tables(&db_path);
        let mut pictures = Map::new();
        if let Some(audits) = t["audits"].as_array() {
            for a in audits {
                for rel in a.as_array().unwrap()[6..9].iter().filter_map(Value::as_str) {
                    if rel.is_empty() {
                        continue;
                    }
                    let p = root.join(rel);
                    let v = if rel.ends_with(".png") {
                        png_pixels(&p)
                    } else {
                        jpeg_size(&p)
                    };
                    pictures.insert(rel.into(), v);
                }
            }
        }
        let r = rec.lock().unwrap();
        let (wall, mono) = (clock.time(), clock.monotonic());
        let csv = std::fs::read_to_string(root.join("sightings.csv"))
            .unwrap()
            .replace("\r\n", "\n");
        let printed: Vec<Value> = r.printed.lines().map(|l| json!(l)).collect();
        let got: HashMap<&str, Value> = HashMap::from([
            ("rc", json!(rc)),
            ("said", json!(r.said)),
            ("status", json!(r.status)),
            ("printed", Value::Array(printed)),
            ("alerts", Value::Array(r.alerts.clone())),
            ("events", Value::Array(r.events.clone())),
            ("submits", Value::Array(r.submits.clone())),
            ("detects", Value::Array(r.detects.clone())),
            ("grabs", json!(r.grabs)),
            ("chats", Value::Array(r.chats.clone())),
            ("released", json!(r.released)),
            ("summary", r.summary.clone().unwrap_or(Value::Null)),
            ("counters", counters),
            ("tables", t),
            ("pictures", Value::Object(pictures)),
            ("sightings", json!(csv)),
            ("restart_flag_left", json!(flag.exists())),
            ("end", json!([wall, mono])),
        ]);
        let mut keys: Vec<&str> = got.keys().copied().collect();
        keys.sort();
        for k in keys {
            let (want, have) = (&s[k], &got[k]);
            if !same(want, have) {
                let show = |v: &Value| {
                    let t = serde_json::to_string(v).unwrap();
                    t.chars().take(1500).collect::<String>()
                };
                bad.push(format!(
                    "{name}: {k}\n   want {}\n   got  {}",
                    show(want),
                    show(have)
                ));
            }
        }
        drop(r);
        let _ = std::fs::remove_dir_all(&root);
    }
    assert!(
        bad.is_empty(),
        "{} differences:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// An auto-trigger session with a chat key bound ("8", pressed when `press_at`
/// frames have been grabbed) and the chat scripted for frame 12.
fn auto_chat_session(
    root: &Path,
    rec: &R,
    replay: bool,
    seconds: f64,
    ids: Vec<usize>,
    press_at: usize,
) -> Session {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    let clock = Arc::new(FakeClock(Mutex::new((1_790_000_000.0, 1000.0))));
    let opts = SessionOptions {
        key_mode: false,
        replay,
        burst: 1,
        burst_spacing: 0.05,
        ping_delay: 0.0,
        queue_max: 2,
        min_votes: 1,
        rsi_min_votes: 2,
        verbose: false,
        debug: false,
        audit: false,
        dual_on_read: false,
        focus_always: false,
        hz: 5.0,
        auto_read_delay: 0.0,
        seconds,
        radius: 40.0,
        expire: 5.0,
        cooldown: 300.0,
        audit_keep_frame: true,
        audit_frame_quality: 90,
        housekeeping_enabled: false,
        housekeeping_every_min: 30.0,
        chat_region: None,
        complete_short_reads: 0.0,
    };
    let c2 = clock.clone();
    let parts = Parts {
        frames: Box::new(Src {
            looping: !replay,
            ids,
            i: 0,
            done: false,
            rec: rec.clone(),
            restart_at: None,
            flag: root.join("restart.flag"),
            size: (64, 40),
        }),
        detector: Box::new(Script {
            contacts: json!({}),
            scan: json!({}),
            rec: rec.clone(),
        }),
        chat: Some(Box::new(ChatScript {
            chat: json!({"12": [[["ExmplOne", "[GLOBAL] ExmplOne: o7", 0.9]], "helmet on"]}),
            region: None,
            rec: rec.clone(),
        })),
        keys: Box::new(ScriptKeys {
            modes: vec![Mode::Chat],
            specs: vec!["8".into()],
            tokens: vec![1],
            press: json!({"8": [press_at]}),
            fired: HashSet::new(),
            stop_at: None,
            linger: 0,
            label: "8".into(),
            rec: rec.clone(),
            track_at: Vec::new(),
            clock: clock.clone(),
        }),
        console: Arc::new(Con(rec.clone())),
        alerts: Some(Arc::new(Alerts(
            rec.clone(),
            AudioHealth {
                available: json!({"tones": true, "speech": true}),
                ..AudioHealth::default()
            },
        ))),
        log: Arc::new(Log(rec.clone())),
        db: None,
        lookups: Box::new(Queue {
            rec: rec.clone(),
            queued: None,
            every: 0.5,
            t0: Mutex::new(None),
            clock: clock.clone(),
        }),
        sightings: SightingsLog::open(&root.join("sightings.csv")).unwrap(),
        clock: clock.clone(),
        local_now: Box::new(move || utc(c2.time())),
        data_root: root.to_path_buf(),
        restart: Box::new(FlagFile {
            path: root.join("restart.flag"),
            relaunch: Box::new(|| "no relaunch here".into()),
        }),
        housekeeper: Box::new(|_, _| String::new()),
        stop: Arc::new(AtomicBool::new(false)),
    };
    Session::new(opts, parts)
}

/// A live session started always-on or not, whose always-on key is pressed
/// at these seconds; a contact stands still on every frame.
fn switched_session(
    root: &Path,
    rec: &R,
    always_on: bool,
    read_delay: f64,
    seconds: f64,
    track_at: &[f64],
) -> (Session, Arc<Board>) {
    let mut s = auto_chat_session(root, rec, false, seconds, vec![11], usize::MAX);
    let start = 1_790_000_000.0;
    s.opts.key_mode = !always_on;
    s.opts.auto_read_delay = read_delay;
    let clock = Arc::new(FakeClock(Mutex::new((start, 1000.0))));
    s.p.clock = clock.clone();
    s.p.detector = Box::new(Script {
        contacts: json!({"11": [{"name": "EXMPLSTILL", "kind": "player", "km": 2.0,
                                 "nb": [4, 4, 30, 6], "rb": [4, 12, 16, 6]}]}),
        scan: json!({"11": [[4, 4, 30, 6]]}),
        rec: rec.clone(),
    });
    s.p.keys = Box::new(ScriptKeys {
        modes: vec![Mode::Full],
        specs: vec!["0".into()],
        tokens: vec![1],
        press: json!({}),
        fired: HashSet::new(),
        stop_at: None,
        linger: 0,
        label: "0".into(),
        rec: rec.clone(),
        track_at: track_at.iter().map(|t| start + t).collect(),
        clock,
    });
    let board = Arc::new(Board::default());
    s.tracking = Some(Tracking {
        key: Some("F9".into()),
        problem: None,
        board: Some(board.clone()),
    });
    (s, board)
}

/// This port only: the always-on key stops the reading and starts it again,
/// says so, and notes it; off, nothing is grabbed or searched. Started
/// again it reads whoever is there, but does not announce them twice.
#[test]
fn the_always_on_key_stops_and_starts_the_reading() {
    let root = std::env::temp_dir().join(format!("scw-watch-switch-{}", std::process::id()));
    let rec: R = Arc::new(Mutex::new(Rec::default()));
    let (mut session, board) = switched_session(&root, &rec, true, 0.0, 6.0, &[1.05, 4.05]);
    assert_eq!(session.run(), 0);
    let (triggers, announced) = (session.triggers, session.announced);
    drop(session);
    let r = rec.lock().unwrap();
    let said: Vec<&str> = r
        .alerts
        .iter()
        .filter(|a| a[0] == "say")
        .filter_map(|a| a[1].as_str())
        .collect();
    assert_eq!(said, ["tracking off", "tracking on"]);
    let noted: Vec<&Value> = r.events.iter().filter(|e| e[0] == "always_on").collect();
    assert_eq!(
        noted,
        [
            &json!(["always_on", {"event": "stopped"}]),
            &json!(["always_on", {"event": "started"}])
        ]
    );
    // three of the six seconds at 5 Hz, not all of them
    assert!((14..=19).contains(&r.grabs), "{} frames", r.grabs);
    assert_eq!(triggers, 2, "read when it began and when it began again");
    assert_eq!(announced, 1, "announced once");
    assert!(
        r.status
            .iter()
            .any(|s| s.contains("watching") && s.contains("F9 stops it")),
        "{:?}",
        r.status
    );
    assert!(
        r.status.iter().any(|s| s.contains("F9 starts tracking")),
        "{:?}",
        r.status
    );
    assert!(board.tracking().is_none(), "nothing runs any more");
    drop(r);
    let _ = std::fs::remove_dir_all(&root);
}

/// Started with the read key, the always-on key starts the reading; and one
/// stopped while a new contact's name is still being typed in reads nothing.
#[test]
fn the_always_on_key_starts_it_from_the_read_key_and_stops_a_waiting_read() {
    let root = std::env::temp_dir().join(format!("scw-watch-switch2-{}", std::process::id()));
    let rec: R = Arc::new(Mutex::new(Rec::default()));
    let (mut session, _) = switched_session(&root, &rec, false, 0.8, 5.0, &[1.0, 1.5]);
    assert_eq!(session.run(), 0);
    drop(session);
    let r = rec.lock().unwrap();
    assert_eq!(r.grabs, 1, "one frame looked at, none read");
    assert!(r.detects.is_empty(), "{:?}", r.detects);
    let said: Vec<&Value> = r.alerts.iter().filter(|a| a[0] == "say").collect();
    assert_eq!(
        said,
        [
            &json!(["say", "tracking on"]),
            &json!(["say", "tracking off"])
        ]
    );
    drop(r);
    let _ = std::fs::remove_dir_all(&root);
}

/// This port only (the Python's auto loop listens to no key): with the auto
/// trigger the chat key still reads the chat, on the frame just grabbed,
/// counted as a trigger - and the always-on scan carries on.
#[test]
fn the_chat_key_reads_with_the_auto_trigger() {
    let root = std::env::temp_dir().join(format!("scw-watch-autochat-{}", std::process::id()));
    let rec: R = Arc::new(Mutex::new(Rec::default()));
    // pressed when the second frame has been grabbed
    let mut session = auto_chat_session(&root, &rec, true, 0.0, vec![11, 12, 13], 2);
    assert_eq!(session.run(), 0);
    let triggers = session.triggers;
    drop(session);
    let r = rec.lock().unwrap();
    assert_eq!(
        r.chats,
        vec![json!([12, null])],
        "one chat read, of the frame grabbed"
    );
    assert!(
        r.said.contains(&"  chat: 1 handle(s)".to_string()),
        "{:?}",
        r.said
    );
    assert_eq!(r.submits, vec![json!(["EXMPLONE", null, null, 0, 0, []])]);
    assert_eq!(triggers, 1);
    let kinds: Vec<&str> = r.alerts.iter().filter_map(|a| a[0].as_str()).collect();
    assert!(kinds.starts_with(&["trigger", "contact"]), "{kinds:?}");
    assert_eq!(r.grabs, 3, "the scan went on over every frame");
    drop(r);
    let _ = std::fs::remove_dir_all(&root);
}

/// Live (not a replay), the chat key is looked at every 20 ms while the
/// loop waits for its next frame - about ten times in each 0.2 s cycle at
/// 5 Hz - so a quick tap is not lost between frames; a press caught while
/// waiting reads the chat on the next frame.
#[test]
fn the_auto_loop_listens_for_the_chat_key_while_it_waits() {
    let root = std::env::temp_dir().join(format!("scw-watch-autopoll-{}", std::process::id()));
    let rec: R = Arc::new(Mutex::new(Rec::default()));
    // one second at 5 Hz; pressed once frame 12 (the second) is grabbed
    let mut session = auto_chat_session(&root, &rec, false, 1.0, vec![11, 12], 2);
    assert_eq!(session.run(), 0);
    let frames = session.frames;
    drop(session);
    let r = rec.lock().unwrap();
    assert!(
        (5..=6).contains(&frames),
        "{frames} frames in a second at 5 Hz"
    );
    assert!(
        r.key_polls >= 8 * frames,
        "{} looks at the chat key in {frames} cycles",
        r.key_polls
    );
    assert_eq!(r.chats, vec![json!([12, null])], "{:?}", r.chats);
    drop(r);
    let _ = std::fs::remove_dir_all(&root);
}

/// A key-triggered replay of two bursts of two frames: frames 1 and 2 read
/// a whole name, frame 3 the start of it and frame 4 nothing; short reads
/// completed from names seen in the last `window` seconds.
fn short_read_session(root: &Path, rec: &R, window: f64) -> Session {
    let frames = [
        &[("STARWEAVER_9", 2.0)][..],
        &[("STARWEAVER_9", 2.0)],
        &[("STARWE", 2.1)],
        &[],
    ];
    scripted_session(root, rec, window, &frames)
}

/// A key-triggered replay of bursts of two frames, each frame its plates'
/// (name, km).
fn scripted_session(root: &Path, rec: &R, window: f64, frames: &[&[(&str, f64)]]) -> Session {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    let clock = Arc::new(FakeClock(Mutex::new((1_790_000_000.0, 1000.0))));
    let opts = SessionOptions {
        key_mode: true,
        replay: true,
        burst: 2,
        burst_spacing: 0.05,
        ping_delay: 0.0,
        queue_max: 2,
        min_votes: 1,
        rsi_min_votes: 1,
        verbose: false,
        debug: false,
        audit: false,
        dual_on_read: false,
        focus_always: false,
        hz: 5.0,
        auto_read_delay: 0.0,
        seconds: 0.0,
        radius: 40.0,
        expire: 5.0,
        cooldown: 300.0,
        audit_keep_frame: true,
        audit_frame_quality: 90,
        housekeeping_enabled: false,
        housekeeping_every_min: 30.0,
        chat_region: None,
        complete_short_reads: window,
    };
    let plate = |name: &str, km: f64| {
        let kind = scw_vision::names::classify_name(name).0.as_str();
        json!({"name": name, "kind": kind, "km": km,
               "nb": [4, 4, 30, 6], "rb": [4, 12, 16, 6]})
    };
    let contacts: Map<String, Value> = frames
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let plates: Vec<Value> = f.iter().map(|&(n, km)| plate(n, km)).collect();
            ((i + 1).to_string(), json!(plates))
        })
        .collect();
    let n = frames.len();
    let c2 = clock.clone();
    let parts = Parts {
        frames: Box::new(Src {
            looping: false,
            ids: (1..=n).collect(),
            i: 0,
            done: false,
            rec: rec.clone(),
            restart_at: None,
            flag: root.join("restart.flag"),
            size: (64, 40),
        }),
        detector: Box::new(Script {
            contacts: Value::Object(contacts),
            scan: json!({}),
            rec: rec.clone(),
        }),
        chat: None,
        keys: Box::new(ScriptKeys {
            modes: vec![Mode::Full],
            specs: vec!["f".into()],
            tokens: vec![1],
            press: json!({"f": (0..n).step_by(2).collect::<Vec<_>>()}),
            fired: HashSet::new(),
            stop_at: Some(n),
            linger: 0,
            label: "f".into(),
            rec: rec.clone(),
            track_at: Vec::new(),
            clock: clock.clone(),
        }),
        console: Arc::new(Con(rec.clone())),
        alerts: None,
        log: Arc::new(Log(rec.clone())),
        db: None,
        lookups: Box::new(Queue {
            rec: rec.clone(),
            queued: None,
            every: 0.5,
            t0: Mutex::new(None),
            clock: clock.clone(),
        }),
        sightings: SightingsLog::open(&root.join("sightings.csv")).unwrap(),
        clock: clock.clone(),
        local_now: Box::new(move || utc(c2.time())),
        data_root: root.to_path_buf(),
        restart: Box::new(FlagFile {
            path: root.join("restart.flag"),
            relaunch: Box::new(|| "no relaunch here".into()),
        }),
        housekeeper: Box::new(|_, _| String::new()),
        stop: Arc::new(AtomicBool::new(false)),
    };
    Session::new(opts, parts)
}

/// This port only: a burst whose name is the start of one a burst just
/// confirmed is that name - announced, written, logged and looked up as
/// it, with the short read's crops - and with the setting at 0 it is left
/// as read, as watch.py leaves it.
#[test]
fn a_short_read_of_a_name_just_confirmed_is_completed() {
    let bursts = |r: &Rec| -> Vec<Value> {
        r.events
            .iter()
            .filter(|e| e[0] == "burst")
            .map(|e| e[1]["result"].clone())
            .collect()
    };
    let root = std::env::temp_dir().join(format!("scw-watch-short-{}", std::process::id()));
    let rec: R = Arc::new(Mutex::new(Rec::default()));
    let mut session = short_read_session(&root, &rec, 300.0);
    session.run();
    drop(session);
    let r = rec.lock().unwrap();
    assert_eq!(
        bursts(&r),
        vec![
            json!([["STARWEAVER_9", 2, 2, 2.0]]),
            json!([["STARWEAVER_9", 1, 1, 2.1]])
        ],
        "{:?}",
        r.events
    );
    let completed: Vec<&Value> = r.events.iter().filter(|e| e[0] == "completed").collect();
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0][1]["read"], "STARWE");
    assert_eq!(completed[0][1]["name"], "STARWEAVER_9");
    assert!(
        r.said
            .contains(&"          final: STARWEAVER_9 1/1 (read STARWE)".to_string()),
        "{:?}",
        r.said
    );
    let handles: Vec<&Value> = r.submits.iter().map(|s| &s[0]).collect();
    assert_eq!(handles, vec!["STARWEAVER_9", "STARWEAVER_9"]);
    assert!(
        !r.submits[1][1].is_null(),
        "the short read's crops go with it"
    );
    let csv = std::fs::read_to_string(root.join("sightings.csv")).unwrap();
    assert!(!csv.contains("STARWE,"), "{csv}");
    drop(r);

    let rec: R = Arc::new(Mutex::new(Rec::default()));
    let mut session = short_read_session(&root, &rec, 0.0);
    session.run();
    drop(session);
    let r = rec.lock().unwrap();
    assert_eq!(
        bursts(&r),
        vec![
            json!([["STARWEAVER_9", 2, 2, 2.0]]),
            json!([["STARWE", 1, 1, 2.1]])
        ]
    );
    assert!(!r.events.iter().any(|e| e[0] == "completed"));
    drop(r);

    // The short read is somebody's own name - the lookup cache holds a real
    // RSI profile for it - so it stays as read, whatever was confirmed.
    let rec: R = Arc::new(Mutex::new(Rec::default()));
    let mut session = short_read_session(&root, &rec, 300.0);
    let cache =
        scw_rsi::cache::Cache::open(&root.join("rsi_cache.db"), Arc::new(scw_rsi::SystemClock))
            .unwrap();
    cache
        .put_citizen(
            &scw_rsi::model::Citizen {
                handle: "STARWE".into(),
                enlisted: "Jan 1, 2020".into(),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    drop(cache);
    session.run();
    drop(session);
    let r = rec.lock().unwrap();
    assert_eq!(
        bursts(&r),
        vec![
            json!([["STARWEAVER_9", 2, 2, 2.0]]),
            json!([["STARWE", 1, 1, 2.1]])
        ],
        "{:?}",
        r.events
    );
    assert!(!r.events.iter().any(|e| e[0] == "completed"));
    drop(r);
    // A placeholder or a miss is nobody: completed as before.
    assert!(!scw_rsi::cache::confirmed_account(
        &root.join("rsi_cache.db"),
        "STARWEAVER_9"
    ));
    let _ = std::fs::remove_dir_all(&root);
}

/// This port only: a label the burst's other frame read whole, and a word a
/// player could choose read by one frame, make nobody a contact; one frame's
/// strange sign on a well-known name is that name. The log says what was
/// taken for what.
#[test]
fn a_label_read_in_part_is_nobody_and_a_strange_sign_is_the_known_name() {
    let root = std::env::temp_dir().join(format!("scw-watch-labels-{}", std::process::id()));
    let rec: R = Arc::new(Mutex::new(Rec::default()));
    let otter = &[("OTTERLY", 2.0)][..];
    let frames = [
        &[("OTTERLY", 2.0), ("LORVILLE", 40.0)][..],
        &[("OTTERLY", 2.0), ("LORV", 40.1)],
        otter,
        &[("OTTERLY", 2.0), ("ORIGI", 0.7)],
        otter,
        otter,
        &[("_OTTERLY", 2.0)],
        &[("STARWE", 9.0)],
    ];
    let mut session = scripted_session(&root, &rec, 300.0, &frames);
    session.run();
    drop(session);
    let r = rec.lock().unwrap();
    let events = |kind: &str| -> Vec<Value> {
        let of_kind = r.events.iter().filter(|e| e[0] == kind);
        of_kind.map(|e| e[1].clone()).collect()
    };
    let results: Vec<Value> = events("burst")
        .iter()
        .map(|b| b["result"].clone())
        .collect();
    assert_eq!(
        results,
        vec![
            json!([["OTTERLY", 2, 2, 2.0]]),
            json!([["OTTERLY", 2, 2, 2.0]]),
            json!([["OTTERLY", 2, 2, 2.0]]),
            json!([["OTTERLY", 1, 1, 2.0], ["STARWE", 1, 1, 9.0]]),
        ],
        "{:?}",
        r.events
    );
    assert_eq!(
        events("label"),
        vec![
            json!({"read": "LORV", "label": "LORVILLE", "votes": 1, "range_km": 40.1}),
            json!({"read": "ORIGI", "label": "ORIGIN", "votes": 1, "range_km": 0.7}),
        ]
    );
    let completed = events("completed");
    assert_eq!(completed.len(), 1, "{completed:?}");
    assert_eq!(completed[0]["read"], "_OTTERLY");
    assert_eq!(completed[0]["name"], "OTTERLY");
    let mut handles: Vec<&Value> = r.submits.iter().map(|s| &s[0]).collect();
    handles.dedup();
    assert_eq!(handles, vec!["OTTERLY", "STARWE"]);
    let csv = std::fs::read_to_string(root.join("sightings.csv")).unwrap();
    for junk in ["LORV", "ORIGI", "_OTTERLY"] {
        assert!(!csv.contains(junk), "{csv}");
    }
    drop(r);
    let _ = std::fs::remove_dir_all(&root);
}

/// This port only: the short read came first. Once a burst confirms the name
/// it is the start of, its contact becomes a sighting of that name and its
/// audit goes; a name read once that nothing explains keeps both.
#[test]
fn a_short_read_just_before_the_whole_name_becomes_that_name() {
    let run = |rsi_min_votes: usize| {
        // one folder each: a database is set up once per path and process
        let name = format!("scw-watch-before-{rsi_min_votes}-{}", std::process::id());
        let root = std::env::temp_dir().join(name);
        let rec: R = Arc::new(Mutex::new(Rec::default()));
        let frames = [
            &[("STARWE", 2.1), ("OTTERLY", 9.0)][..],
            &[],
            &[("STARWEAVER_9", 2.0)],
            &[("STARWEAVER_9", 2.0)],
        ];
        let mut session = scripted_session(&root, &rec, 300.0, &frames);
        session.opts.audit = true;
        session.opts.rsi_min_votes = rsi_min_votes;
        std::fs::create_dir_all(root.join("audit")).unwrap();
        let path = root.join("sc-watch.db");
        session.p.db = Some(Database::open(&path).unwrap());
        session.run();
        drop(session);
        let db = Database::open(&path).unwrap();
        let of = |table: &str| {
            db.strings_pub(&format!(
                "SELECT DISTINCT handle FROM {table} ORDER BY handle"
            ))
        };
        let later: Vec<Value> = rec.lock().unwrap().events.to_vec();
        let later = later.into_iter().filter(|e| e[0] == "completed_later");
        let later: Vec<Value> = later.map(|e| e[1]["read"].clone()).collect();
        let pictures = std::fs::read_dir(root.join("audit")).unwrap().count();
        let found = (of("players"), of("audits"), of("sightings"));
        drop(db);
        let _ = std::fs::remove_dir_all(&root);
        (found.0, found.1, found.2, later, pictures)
    };
    let (players, audits, sightings, later, pictures) = run(2);
    assert_eq!(players, ["OTTERLY", "STARWEAVER_9"]);
    assert_eq!(audits, ["OTTERLY"]);
    assert_eq!(sightings, ["OTTERLY", "STARWEAVER_9"]);
    assert_eq!(later, ["STARWE"]);
    // Looked up at one vote: RSI is being asked about it, so it stays.
    let (players, audits, _, later, more) = run(1);
    assert_eq!(players, ["OTTERLY", "STARWE", "STARWEAVER_9"]);
    assert_eq!(audits, ["OTTERLY", "STARWE"]);
    assert!(later.is_empty());
    assert!(pictures < more, "the answered read's pictures went with it");
}
