//! One run of the watcher - watch.Session: wait for a trigger (a key, or a
//! new contact on screen), capture a burst, read it frame by frame and
//! announce as it goes, then settle the burst's vote into the sightings log,
//! the database, the audits and the lookup queue, and finish with a summary.
//!
//! Everything it works with is handed to it ([`Parts`]): where frames come
//! from, the reader, the keys, the console, the alert player, the session
//! log, the database, the lookup queue, the clock, the restart flag and the
//! housekeeping sweep. Nothing is global, so a test can run a whole session
//! on a script and a fake clock.
//!
//! Ctrl+C is [`Stop`]: the keys report it (and the auto loop checks the
//! stop flag); it unwinds to [`Session::run`], which shuts down and prints
//! the summary as an interrupt does in the Python.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::NaiveDateTime;
use serde_json::{Map, Value, json};

use scw_ocr::chat::{ChatLine, Place};
use scw_rsi::Clock;
use scw_store::json::{py_repr, py_repr_str};
use scw_store::reputation::Database;
use scw_vision::names::vote::Resolved;
use scw_vision::pipeline::{Burst, Contact};
use scw_vision::{Image, Rect};

use crate::audit::{crops_from, save_audit_images, write_png};
use crate::enricher::Pending;
use crate::recent::{Completed, RecentNames};
use crate::sightings::SightingsLog;
use crate::sinks::{AlertSink, AudioHealth, Console, EventLog, Spoken};
use crate::tracker::{Announcer, Tracker};

/// What a trigger asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Full,
    Focus,
    Dual,
    Chat,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Full => "full",
            Mode::Focus => "focus",
            Mode::Dual => "dual",
            Mode::Chat => "chat",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [Mode::Full, Mode::Focus, Mode::Dual, Mode::Chat]
            .into_iter()
            .find(|m| m.as_str() == s)
    }
}

/// Ctrl+C.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stop;

/// Where frames come from: the screen, or a replay.
pub trait Frames {
    /// The next frame; None when there is nothing new.
    fn grab(&mut self) -> Option<Image<u8>>;
    /// True once a replay has given its last frame.
    fn exhausted(&self) -> bool {
        false
    }
    /// Hands the capture device back.
    fn release(&mut self) {}
    /// Only a part (x, y, width, height) of the next frame - the mining
    /// overlay's band; None when there is nothing new or it is not inside.
    fn grab_region(&mut self, r: Rect) -> Option<Image<u8>> {
        let f = self.grab()?;
        scw_capture::crop(&f, r.x as usize, r.y as usize, r.w as usize, r.h as usize)
    }
    /// The frames' size, when known without grabbing one.
    fn size(&self) -> Option<(usize, usize)> {
        None
    }
    /// Where the captured screen sits on the desktop.
    fn origin(&self) -> (i32, i32) {
        (0, 0)
    }
}

/// What the reader made of the last frame it read, for --debug.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReadStats {
    /// Distance lines the scan kept.
    pub lines: usize,
    /// Plates read as a name.
    pub named: usize,
    /// Plates it would not read, by its reason, in the order first met.
    pub refused: Vec<(String, usize)>,
}

/// What the OCR reader's stages found in a frame, for --debug (the
/// Python's _debug_frame): boxes in the bright mask, their pairs, the pairs
/// the monitor pass keeps, the near misses, and the pairs the km gate would
/// reject - (the name box as WxH@X,Y, the range box's width, the score).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OcrStages {
    pub boxes: usize,
    pub pairs: usize,
    pub passed_gate: usize,
    pub near_misses: Vec<String>,
    pub gate_rejects: Vec<(String, i32, f64)>,
}

/// The chat window's reader (chat.read_located): the handles it shows and
/// where they were read, or why it could not.
pub trait ChatReader {
    fn read(&mut self, frame: &Image<u8>) -> Result<(Vec<ChatLine>, Place), String>;
}

/// The reader.
pub trait Detector {
    /// Every plate in the frame, read; `mode` is what the trigger asked for.
    fn detect(&mut self, frame: &Image<u8>, mode: Mode) -> Vec<Contact>;
    /// The always-on scan: where the distance lines are, without reading.
    fn scan(&mut self, frame: &Image<u8>) -> Vec<Rect>;
    /// What the last `detect` found, stage by stage, when the reader can
    /// say.
    fn last_read(&self) -> Option<ReadStats> {
        None
    }
    /// --debug, before a frame is read: the OCR reader's stages (the IRIS
    /// reader reports through `last_read` instead).
    fn debug_stages(&mut self, _frame: &Image<u8>) -> Option<OcrStages> {
        None
    }
}

/// The trigger bindings, in the order they are polled.
pub trait Keys {
    fn modes(&self) -> Vec<Mode>;
    /// Was binding `i` pressed since it was last asked? Err on Ctrl+C.
    fn pressed(&mut self, i: usize) -> Result<bool, Stop>;
    /// Forgets presses made before the session started.
    fn drain(&mut self);
    /// (held, of how many, the names of the keys not held) for binding `i`.
    fn partial(&mut self, i: usize) -> (usize, usize, Vec<String>);
    /// "waiting for ..." in the idle line.
    fn waiting_label(&self) -> String;
    /// Did the mining overlay's key switch it since it was last asked?
    fn mining_switched(&mut self) -> bool {
        false
    }
    /// Did the always-on key switch the reading since it was last asked?
    fn tracking_switched(&mut self) -> bool {
        false
    }
}

/// The lookup queue (watch.RsiEnricher, as the session uses it).
pub trait LookupQueue {
    fn submit(&self, handle: &str, pending: Option<Pending>);
    /// Lookups still queued; None when lookups are off.
    fn waiting(&self) -> Option<usize>;
    fn stop(&mut self);
}

/// Lookups off.
pub struct NoLookups;

impl LookupQueue for NoLookups {
    fn submit(&self, _: &str, _: Option<Pending>) {}
    fn waiting(&self) -> Option<usize> {
        None
    }
    fn stop(&mut self) {}
}

/// A restart asked for from the UI.
pub trait Restart {
    /// True once per request: the request is used up by asking.
    fn requested(&self) -> bool;
    /// Starts the watcher over. Some(why) when that failed; None when the
    /// session only has to end and the program starts the next one (in
    /// one process: no new process, nothing to fail).
    fn relaunch(&self) -> Option<String>;
}

/// A restart inside one process: the page sets the word, the session
/// ends at its next idle moment, and the program starts a new one.
#[derive(Clone, Default)]
pub struct InProcess(pub Arc<AtomicBool>);

impl Restart for InProcess {
    fn requested(&self) -> bool {
        self.0.swap(false, Ordering::Relaxed)
    }

    fn relaunch(&self) -> Option<String> {
        None
    }
}

/// The UI's request is a file in the data folder (watch._restart_requested):
/// deleted before saying yes, so a failed restart cannot loop.
pub struct FlagFile {
    pub path: PathBuf,
    pub relaunch: Box<dyn Fn() -> String>,
}

impl Restart for FlagFile {
    fn requested(&self) -> bool {
        if !self.path.exists() {
            return false;
        }
        std::fs::remove_file(&self.path).is_ok() || !self.path.exists()
    }

    fn relaunch(&self) -> Option<String> {
        Some((self.relaunch)())
    }
}

/// The run options a session uses (watch.py's arguments and settings).
#[derive(Clone, Debug, PartialEq)]
pub struct SessionOptions {
    /// Triggered by keys (else by new contacts on screen) - to start with,
    /// when an always-on key ([`Tracking`]) switches between the two.
    pub key_mode: bool,
    /// Frames come from saved files: no waiting, and a virtual clock.
    pub replay: bool,
    pub burst: usize,
    pub burst_spacing: f64,
    pub ping_delay: f64,
    pub queue_max: usize,
    pub min_votes: usize,
    pub rsi_min_votes: usize,
    pub verbose: bool,
    pub debug: bool,
    pub audit: bool,
    pub dual_on_read: bool,
    pub focus_always: bool,
    pub hz: f64,
    pub auto_read_delay: f64,
    /// Stop after this long; 0 = until Ctrl+C.
    pub seconds: f64,
    pub radius: f64,
    pub expire: f64,
    pub cooldown: f64,
    pub audit_keep_frame: bool,
    pub audit_frame_quality: u8,
    pub housekeeping_enabled: bool,
    pub housekeeping_every_min: f64,
    /// The chat window as x, y, w, h fractions; None works it out.
    pub chat_region: Option<[f64; 4]>,
    /// A burst's name that is the start of one confirmed this many seconds
    /// ago or less becomes that name (this port only; 0: off, as watch.py).
    pub complete_short_reads: f64,
}

/// One housekeeping sweep, as a line; given the session's database and the
/// time.
pub type Housekeeper = Box<dyn FnMut(Option<&Database>, f64) -> String>;

/// What a session is given.
pub struct Parts {
    pub frames: Box<dyn Frames>,
    pub detector: Box<dyn Detector>,
    /// None when no chat key is bound (or the OCR would not load).
    pub chat: Option<Box<dyn ChatReader>>,
    pub keys: Box<dyn Keys>,
    pub console: Arc<dyn Console>,
    pub alerts: Option<Arc<dyn AlertSink>>,
    pub log: Arc<dyn EventLog>,
    pub db: Option<Database>,
    pub lookups: Box<dyn LookupQueue>,
    pub sightings: SightingsLog,
    pub clock: Arc<dyn Clock>,
    /// Local time, for stamps and the audit pictures' names.
    pub local_now: Box<dyn Fn() -> NaiveDateTime>,
    pub data_root: PathBuf,
    pub restart: Box<dyn Restart>,
    /// One housekeeping sweep, as a line (housekeeping.run_now); given the
    /// session's database and the time.
    pub housekeeper: Housekeeper,
    /// Set by Ctrl+C.
    pub stop: Arc<AtomicBool>,
}

/// Labels the readers read a part of, each with the label.
type Labels = Vec<(Resolved, String)>;

/// One burst's working state, from the first frame to the final tally.
struct BurstState {
    now: f64,
    tally: Burst,
    /// (name, frame index, name box, range box) behind each reading.
    evidence: Vec<(String, usize, Rect, Rect)>,
    /// Contacts already mentioned this burst.
    mentioned: HashSet<String>,
    /// Short reads completed to a name seen lately, at the final tally.
    completed: Vec<Completed>,
}

impl BurstState {
    /// The reading behind a contact's name: one of the name itself, else
    /// one of a short read completed to it.
    fn evidence_for(&self, name: &str) -> Option<&(String, usize, Rect, Rect)> {
        self.evidence.iter().find(|e| e.0 == name).or_else(|| {
            self.evidence.iter().find(|e| {
                self.completed
                    .iter()
                    .any(|c| c.name == name && c.read == e.0)
            })
        })
    }
}

const RULE: &str = "==============================================================";

/// --debug lines of a kind the session log takes per frame.
const DEBUG_DETAIL_MAX: usize = 12;

/// The key that starts and stops the always-on reading while the session
/// runs (this port only).
#[derive(Default)]
pub struct Tracking {
    /// The key; None when the one set cannot be used.
    pub key: Option<String>,
    /// Why it cannot.
    pub problem: Option<String>,
    /// Where the page in the same process reads which it is.
    pub board: Option<Arc<scw_store::board::Board>>,
}

impl Tracking {
    /// Shown on the page as `stats.tracking` (None: no longer running).
    fn show(&self, on: Option<bool>) {
        if let Some(b) = &self.board {
            b.set_tracking(
                on.map(|on| json!({"on": on, "key": self.key, "problem": self.problem})),
            );
        }
    }
}

/// How a loop ended.
enum Next {
    /// The session is over, with this exit code.
    End(i32),
    /// The always-on key was pressed: the other loop's turn.
    Switch,
}

/// How often the auto loop looks at the chat key while it waits (s).
const CHAT_POLL: f64 = 0.02;

pub struct Session {
    pub opts: SessionOptions,
    pub p: Parts,
    pub tracker: Tracker,
    pub announcer: Announcer,
    pub pending: Vec<Mode>,
    pub frames: usize,
    pub triggers: usize,
    pub announced: usize,
    pub started: f64,
    hk_last: f64,
    debug_warned: bool,
    /// Ended to be started over in the same process.
    pub restarted: bool,
    /// Settings changed while running (one process): taken at idle
    /// moments, the fields that need no restart.
    pub live: Option<std::sync::mpsc::Receiver<SessionOptions>>,
    /// The mining overlay, when its setting is on.
    pub mining: Option<crate::mining::MiningRun>,
    /// The always-on key, when one is set.
    pub tracking: Option<Tracking>,
    /// It was pressed, and the loop has yet to take it.
    switch: bool,
    /// Names bursts confirmed lately, to complete short reads with.
    pub recent: RecentNames,
}

fn pad(s: &str, width: usize) -> String {
    format!("{s:<width$}")
}

impl Session {
    pub fn new(opts: SessionOptions, p: Parts) -> Self {
        let started = p.clock.time();
        Session {
            tracker: Tracker::new(opts.radius, opts.expire),
            announcer: Announcer::new(opts.cooldown),
            recent: RecentNames::new(opts.complete_short_reads),
            opts,
            p,
            pending: Vec::new(),
            frames: 0,
            triggers: 0,
            announced: 0,
            started,
            hk_last: 0.0,
            debug_warned: false,
            restarted: false,
            live: None,
            mining: None,
            tracking: None,
            switch: false,
        }
    }

    /// The burst's contacts so far, without the labels read in part (never
    /// a name on the user's lists, one a burst confirmed, nor the start of
    /// one seen lately); short reads of names seen lately completed - never
    /// a read that is somebody's own name. And the labels, for the log.
    fn resolved(&self, b: &BurstState) -> (Vec<Resolved>, Vec<Completed>, Labels) {
        let (people, labels) = b.tally.people(self.opts.min_votes, &|name| {
            self.recent.confirmed(name) > 0
                || self.recent.lookup(name, b.now).is_some()
                || self.listed(name)
        });
        let (people, completed) = self
            .recent
            .complete_all(people, b.now, &|name| self.somebody(name));
        (people, completed, labels)
    }

    /// `name` was just confirmed: what one frame alone read of it shortly
    /// before - its start, recorded as a contact and put to the user as a
    /// doubtful read - becomes a sighting of it, and the question is
    /// answered. Only a contact seen that once, never looked up and nobody
    /// the user or RSI knows.
    fn fold_short_reads(&mut self, name: &str, now: f64) {
        for (short, before) in self.recent.short_reads_of(name, now) {
            if self.somebody(&short) {
                continue;
            }
            let Some(db) = self.p.db.as_ref() else {
                continue;
            };
            if db.fold_short_read(&short, name).unwrap_or(false) {
                self.p.log.event(
                    "completed_later",
                    &[
                        ("read", json!(short)),
                        ("name", json!(name)),
                        ("before_s", json!((before * 10.0).round() / 10.0)),
                    ],
                );
            }
        }
    }

    /// Is `name` somebody's own: on the user's lists (a report, a watchlist
    /// entry, an org membership recorded by hand or on a flagged org's
    /// roster), or an account the lookup cache holds a real RSI profile for?
    fn somebody(&self, name: &str) -> bool {
        if let Some(db) = self.p.db.as_ref()
            && let Ok(a) = db.assess(name, None, false)
            && (!a.reports.is_empty()
                || !a.watchlist.is_empty()
                || !a.manual_orgs.is_empty()
                || !a.flagged_orgs.is_empty())
        {
            return true;
        }
        scw_rsi::cache::confirmed_account(&self.p.data_root.join("rsi_cache.db"), name)
    }

    /// The mining overlay's turn: its key, then - when a grab is due - the
    /// part of the screen it wants, read. `frame` is a whole frame the
    /// session already has (the always-on loop's); without one, only the
    /// part is captured. And, while SC Watch MFD asks for it, the part with
    /// the rock's values, for a reader of its own.
    fn mining_tick(&mut self, frame: Option<&Image<u8>>) {
        let Some(mut m) = self.mining.take() else {
            return;
        };
        if self.p.keys.mining_switched() {
            let on = m.toggle();
            let word = if on { "mining on" } else { "mining off" };
            if let Some(a) = self.p.alerts.as_ref() {
                a.say(word);
            }
            self.con().say(&format!("  {word}"));
            self.p.log.event(
                "mining",
                &[("event", json!(if on { "resumed" } else { "paused" }))],
            );
        }
        let now = self.p.clock.monotonic();
        if let Some(msg) = m.poll_fov(now) {
            self.con().say(&format!("  {msg}"));
            self.p
                .log
                .event("mining", &[("event", json!("fov")), ("text", json!(msg))]);
        }
        if let Some(msg) = m.poll_rock(now) {
            self.con().say(&format!("  {msg}"));
            self.p
                .log
                .event("mining", &[("event", json!("mfd")), ("text", json!(msg))]);
        }
        let size = match frame {
            Some(f) => Some((f.width as i32, f.height as i32)),
            None => m.size,
        };
        if let Some((w, h)) = size
            && let Some((read, r)) = m.wanted_rock(now, w, h)
        {
            let part = match frame {
                Some(f) => {
                    scw_capture::crop(f, r.x as usize, r.y as usize, r.w as usize, r.h as usize)
                }
                None => self.p.frames.grab_region(r),
            };
            if let Some(part) = part {
                m.feed_rock(read, part, r, h);
            }
        }
        if m.due(now) {
            if let Some(msg) = m.reload_table(now) {
                self.con().say(&format!("  {msg}"));
                self.p
                    .log
                    .event("mining", &[("event", json!("table")), ("text", json!(msg))]);
            }
            let got = match frame {
                Some(f) => {
                    let (w, h) = (f.width as i32, f.height as i32);
                    let r = m.wanted(w, h, now * 1000.0);
                    scw_capture::crop(f, r.x as usize, r.y as usize, r.w as usize, r.h as usize)
                        .map(|c| (c, r, w, h))
                }
                None => {
                    let size = m
                        .size
                        .or_else(|| self.p.frames.size().map(|(w, h)| (w as i32, h as i32)));
                    match size {
                        Some((w, h)) => {
                            m.size = Some((w, h));
                            let r = m.wanted(w, h, now * 1000.0);
                            self.p.frames.grab_region(r).map(|c| (c, r, w, h))
                        }
                        // the size from one whole frame
                        None => self.grab().and_then(|f| {
                            let (w, h) = (f.width as i32, f.height as i32);
                            m.size = Some((w, h));
                            let r = m.wanted(w, h, now * 1000.0);
                            scw_capture::crop(
                                &f,
                                r.x as usize,
                                r.y as usize,
                                r.w as usize,
                                r.h as usize,
                            )
                            .map(|c| (c, r, w, h))
                        }),
                    }
                }
            };
            match got {
                Some((mut crop, region, w, h)) => {
                    m.schedule(now);
                    let (event, label) = m.feed(&mut crop, region, w, h, now * 1000.0);
                    self.mining_report(&event, label);
                }
                // Nothing new on the screen yet.
                None => m.retry(now),
            }
        }
        self.mining = Some(m);
    }

    /// What a mining read did, for the log: locks, endings, and each new
    /// label text.
    fn mining_report(
        &mut self,
        event: &scw_vision::signal::tracker::MiningEvent,
        label: Option<Option<String>>,
    ) {
        use scw_vision::signal::tracker::MiningEvent;
        match event {
            MiningEvent::Locked(search, _) => self.p.log.event(
                "mining",
                &[
                    ("event", json!("locked")),
                    ("signal", json!(search.read.text)),
                    ("value", json!(search.read.value)),
                    ("rank", json!(search.rank)),
                ],
            ),
            MiningEvent::Ended(_) => self.p.log.event("mining", &[("event", json!("ended"))]),
            _ => {}
        }
        if let Some(text) = label {
            self.p.log.event(
                "mining",
                &[("event", json!("label")), ("label", json!(text))],
            );
        }
    }

    fn con(&self) -> &dyn Console {
        &*self.p.console
    }

    fn now_text(&self) -> String {
        (self.p.local_now)().format("%H:%M:%S").to_string()
    }

    fn check_stop(&self) -> Result<(), Stop> {
        if self.p.stop.load(Ordering::Relaxed) {
            Err(Stop)
        } else {
            Ok(())
        }
    }

    fn grab(&mut self) -> Option<Image<u8>> {
        self.p.frames.grab()
    }

    /// Takes settings changed while running: the ones a session can change
    /// in place (the rest restart it).
    pub fn apply_live(&mut self) {
        let Some(rx) = self.live.as_ref() else {
            return;
        };
        let mut newest = None;
        while let Ok(o) = rx.try_recv() {
            newest = Some(o);
        }
        if let Some(o) = newest {
            self.opts.audit = o.audit;
            self.opts.audit_keep_frame = o.audit_keep_frame;
            self.opts.audit_frame_quality = o.audit_frame_quality;
            self.opts.debug = o.debug;
            self.opts.housekeeping_enabled = o.housekeeping_enabled;
            self.opts.complete_short_reads = o.complete_short_reads;
            self.recent.window = o.complete_short_reads.max(0.0);
        }
    }

    // -- housekeeping and the database-facing rules -------------------------

    /// Retention, rate-limited: calling it every idle tick costs a clock read.
    pub fn housekeep(&mut self, force: bool) {
        let every = self.opts.housekeeping_every_min * 60.0;
        if !self.opts.housekeeping_enabled {
            return;
        }
        if !force && (every <= 0.0 || self.p.clock.time() - self.hk_last < every) {
            return;
        }
        self.hk_last = self.p.clock.time();
        let now = self.p.clock.time();
        let line = (self.p.housekeeper)(self.p.db.as_ref(), now);
        if self.opts.verbose || line.contains("freed") {
            self.con().print(&format!("  {line}"));
        }
    }

    /// The ignore rule a label matches, if any.
    pub fn ignored(&self, name: &str) -> Option<String> {
        self.p.db.as_ref()?.is_ignored(name).ok().flatten()
    }

    /// Is this handle on one of the user's own lists?
    pub fn listed(&self, name: &str) -> bool {
        self.p
            .db
            .as_ref()
            .is_some_and(|db| db.is_listed(name).unwrap_or(false))
    }

    /// Saves the picture behind a read the tool is not sure of: fewer than
    /// two votes, or a burst that disagreed with itself - unless earlier
    /// pings have already seen the handle twice.
    fn maybe_audit(&self, r: &Resolved, b: &BurstState, captured: &[Image<u8>], seen: i64) {
        if r.votes >= 2 && r.votes >= r.total {
            return;
        }
        if seen >= 2 {
            return;
        }
        let Some((_, fi, nb, rb)) = b.evidence_for(&r.name) else {
            return;
        };
        let Some(db) = self.p.db.as_ref() else {
            return;
        };
        self.p.log.event(
            "audit",
            &[
                ("handle", json!(r.name)),
                ("reason", json!("weak_read")),
                ("votes", json!(r.votes)),
                ("total", json!(r.total)),
                ("seen", json!(seen)),
            ],
        );
        let frame = &captured[*fi];
        let paths = save_audit_images(
            &self.p.data_root,
            &r.name,
            &crops_from(frame, Some(*nb), Some(*rb)),
            self.opts.audit_keep_frame.then_some(frame),
            self.opts.audit_frame_quality,
            (self.p.local_now)(),
        );
        let variants: Vec<Value> = r.variants.iter().map(|(n, c)| json!([n, c])).collect();
        let _ = db.add_audit(
            &r.name,
            Some(r.range_km),
            r.votes as i64,
            r.total as i64,
            &Value::Array(variants),
            &paths.frame_path,
            &paths.crop_name,
            &paths.crop_range,
            "weak_read",
        );
    }

    // -- chat --------------------------------------------------------------

    /// Lists everyone the chat window shows (watch.Session.read_chat).
    /// Better evidence than a HUD read - crisp UI text with its owner's own
    /// capitals - so each handle is a full-confidence sighting, looked up at
    /// once; with no range: chat says who is talking, not where.
    fn read_chat(&mut self, frame: Option<Image<u8>>) {
        let Some(frame) = frame else {
            self.con().say("  chat: no frame captured");
            return;
        };
        let got = match self.p.chat.as_mut() {
            Some(c) => c.read(&frame),
            None => Err("the OCR models would not load".into()),
        };
        let (lines, place) = match got {
            Ok(v) => v,
            Err(e) => {
                self.con().say(&format!("  chat: read failed ({e})"));
                self.p.log.event("chat", &[("error", json!(e))]);
                return;
            }
        };
        // str() of the Python's tuple
        let region = self.opts.chat_region.map_or_else(
            || "auto".to_string(),
            |r| {
                let v: Vec<String> = r.iter().map(|x| py_repr(&json!(x))).collect();
                format!("({})", v.join(", "))
            },
        );
        let place_text = place.as_str();
        if lines.is_empty() {
            // Logged too: a chat key that "did nothing" otherwise looks like
            // a key never pressed.
            self.p.log.event(
                "chat",
                &[
                    ("handles", json!([])),
                    ("region", json!(region)),
                    ("place", json!(place_text)),
                ],
            );
            let why = if place == Place::Both {
                "(looked where chat sits with the helmet on and off - is the chat window showing?)"
            } else {
                "(check 'chat region' in Settings)"
            };
            self.con().say(&format!(
                "  chat: nothing readable in the chat region {why}"
            ));
            if let Some(a) = self.p.alerts.as_ref() {
                a.event("nothing", None, &[], None);
            }
            return;
        }
        let lines: Vec<ChatLine> = lines
            .into_iter()
            .filter(|c| self.ignored(&c.key()).is_none())
            .collect();
        if lines.is_empty() {
            self.p.log.event(
                "chat",
                &[
                    ("handles", json!([])),
                    ("region", json!(region)),
                    ("place", json!(place_text)),
                    ("ignored", json!(true)),
                ],
            );
            self.con()
                .say("  chat: everything readable is on the ignore list");
            return;
        }
        self.con()
            .say(&format!("  chat: {} handle(s)", lines.len()));
        let handles: Vec<&str> = lines.iter().map(|c| c.handle.as_str()).collect();
        self.p.log.event(
            "chat",
            &[
                ("handles", json!(handles)),
                ("region", json!(region)),
                ("place", json!(place_text)),
            ],
        );
        // Known contacts in chat are spoken, as from a read - with no
        // range, which the phrase leaves out.
        let mut spoken = Vec::new();
        for c in &lines {
            let key = c.key();
            let mut note = String::new();
            if let Some(db) = self.p.db.as_ref()
                && db.record_sighting(&key, None, 1, 1).is_ok()
                && let Ok(a) = db.assess(&key, None, false)
            {
                let now = db.now();
                if a.alert(now, &db.flags) {
                    let said = a.lines(now, &db.flags, db.utc_dates);
                    note = format!(
                        "   {}",
                        said.iter().take(2).cloned().collect::<Vec<_>>().join("; ")
                    );
                    spoken.push(Spoken {
                        handle: key.clone(),
                        range_km: None,
                        flags: Vec::new(),
                        reason: said.first().cloned().unwrap_or_default(),
                        said: Some(Value::Array(a.spoken_all(&db.flags))),
                    });
                }
            }
            self.con().say(&format!("    {}{note}", pad(&c.handle, 24)));
            self.announced += 1;
            // Always looked up: a chat handle is stronger evidence than the
            // vote threshold exists to protect against.
            self.p.lookups.submit(&key, None);
        }
        if let Some(a) = self.p.alerts.as_ref() {
            a.event("contact", None, &[], None);
            if !spoken.is_empty() {
                a.burst_result(&spoken);
            }
        }
    }

    // -- bursts ------------------------------------------------------------

    /// Reads a burst progressively: announces after each frame, then
    /// settles the burst's vote. `poll` watches the keys between captures.
    pub fn read_burst(
        &mut self,
        first: Option<Image<u8>>,
        now: f64,
        label: &str,
        poll: bool,
        mode: Mode,
    ) -> Result<(), Stop> {
        // Dual is the more informative of the two promotions, so it wins.
        let mode = if self.opts.dual_on_read && mode == Mode::Full {
            Mode::Dual
        } else if self.opts.focus_always && mode == Mode::Full {
            Mode::Focus
        } else {
            mode
        };
        let mut b = BurstState {
            now,
            tally: Burst::default(),
            evidence: Vec::new(),
            mentioned: HashSet::new(),
            completed: Vec::new(),
        };
        let captured = self.capture(first, poll)?;
        let n = captured.len();
        self.con()
            .status(&format!("  {label} - captured {n}, reading..."));

        for (idx, frame) in captured.iter().enumerate() {
            self.con()
                .status(&format!("  {label} - reading frame {}/{n}...", idx + 1));
            let frame_file = if self.opts.debug {
                self.debug_frame(frame, idx)
            } else {
                String::new()
            };
            let found = self.p.detector.detect(frame, mode);
            let n_named = self.tally(&mut b, idx, &found);
            let got: Vec<Value> = found.iter().map(|c| json!([c.name, c.range_km])).collect();
            if self.opts.debug {
                let parts: Vec<String> = found
                    .iter()
                    .map(|c| {
                        format!(
                            "({}, {})",
                            c.name.as_deref().map_or("None".into(), py_repr_str),
                            c.range_km.map_or("None".into(), |k| py_repr(&json!(k)))
                        )
                    })
                    .collect();
                self.con().say(&format!(
                    "  [debug] frame {idx}: detect returned [{}]",
                    parts.join(", ")
                ));
                if let Some(st) = self.p.detector.last_read() {
                    self.debug_read(&st, &frame_file, idx);
                }
            }
            let discarded = if b.tally.discarded.is_empty() {
                Value::Null
            } else {
                Value::Object(
                    b.tally
                        .discarded
                        .iter()
                        .map(|(k, n)| (k.as_str().to_string(), json!(n)))
                        .collect::<Map<_, _>>(),
                )
            };
            self.p.log.event(
                "read",
                &[
                    ("file", json!(frame_file)),
                    ("idx", json!(idx)),
                    ("mode", json!(mode.as_str())),
                    ("named", json!(n_named)),
                    ("unreadable", json!(b.tally.unreadable)),
                    ("discarded", discarded),
                    ("got", Value::Array(got)),
                ],
            );
            self.announce_so_far(&mut b);
        }

        // Settled once at the end, on the burst's final vote counts.
        let (final_, completed, labels) = self.resolved(&b);
        for (r, label) in &labels {
            self.p.log.event(
                "label",
                &[
                    ("read", json!(r.name)),
                    ("label", json!(label)),
                    ("votes", json!(r.votes)),
                    ("range_km", json!(r.range_km)),
                ],
            );
        }
        for c in &completed {
            self.p.log.event(
                "completed",
                &[
                    ("read", json!(c.read)),
                    ("name", json!(c.name)),
                    ("seen_s", json!((c.seen_s * 10.0).round() / 10.0)),
                    ("seen_range_km", json!(c.seen_range_km)),
                ],
            );
        }
        b.completed = completed;
        let result: Vec<Value> = final_
            .iter()
            .map(|r| json!([r.name, r.votes, r.total, r.range_km]))
            .collect();
        self.p.log.event(
            "burst",
            &[
                ("label", json!(label)),
                ("mode", json!(mode.as_str())),
                ("frames", json!(n)),
                ("per_frame", json!(b.tally.per_frame)),
                ("result", Value::Array(result)),
            ],
        );
        self.settle(&final_, &b, &captured);
        for r in &final_ {
            let completed = b.completed.iter().any(|c| c.name == r.name);
            self.recent.remember(r, completed, b.now);
            if r.votes >= 2 && !completed {
                self.fold_short_reads(&r.name, b.now);
            } else if r.votes == 1 && !completed && self.opts.rsi_min_votes > 1 {
                self.recent.read_once(&r.name, b.now);
            }
        }
        let _ = self.p.sightings.flush();
        self.burst_audio(&final_);
        self.burst_report(&final_, &b);
        Ok(())
    }

    /// Captures the whole burst first, then it is read: frames land where
    /// they were configured to be, instead of each waiting for the last
    /// one's reading.
    fn capture(&mut self, first: Option<Image<u8>>, poll: bool) -> Result<Vec<Image<u8>>, Stop> {
        let mut captured: Vec<Image<u8>> = first.into_iter().collect();
        let mut tries = 0;
        while captured.len() < self.opts.burst && tries < self.opts.burst * 8 {
            tries += 1;
            if !self.opts.replay {
                // Presses while waiting queue: rapid pings show different
                // contacts.
                let end = self.p.clock.monotonic() + self.opts.burst_spacing;
                while self.p.clock.monotonic() < end {
                    if poll {
                        self.poll_keys()?;
                    }
                    self.check_stop()?;
                    self.p.clock.sleep(0.02);
                }
            }
            match self.grab() {
                Some(f) => captured.push(f),
                None if self.p.frames.exhausted() => break,
                None => {}
            }
        }
        Ok(captured)
    }

    /// --debug: what IRIS made of the frame - the distance lines its scan
    /// kept, the plates it read as names, and the ones it refused, by its
    /// reason. (The Python's --debug reports the OCR pipeline's stages
    /// instead: boxes, pairs, the km gate.)
    fn debug_read(&mut self, st: &ReadStats, frame_file: &str, idx: usize) {
        let refused: usize = st.refused.iter().map(|(_, n)| n).sum();
        let why = if st.refused.is_empty() {
            String::new()
        } else {
            let parts: Vec<String> = st
                .refused
                .iter()
                .map(|(r, n)| format!("{r} x{n}"))
                .collect();
            format!(" ({})", parts.join(", "))
        };
        self.con().say(&format!(
            "  [debug] frame {idx}: iris lines={} read={} refused={refused}{why}",
            st.lines, st.named
        ));
        let by_reason: Map<String, Value> = st
            .refused
            .iter()
            .map(|(r, n)| (r.clone(), json!(n)))
            .collect();
        self.p.log.event(
            "iris",
            &[
                ("file", json!(frame_file)),
                ("idx", json!(idx)),
                ("lines", json!(st.lines)),
                ("read", json!(st.named)),
                ("refused", Value::Object(by_reason)),
            ],
        );
    }

    /// --debug: the frame saved, and its size; with the OCR reader what each
    /// of its stages found (the Python's _debug_frame); with IRIS, what it
    /// made of the frame follows (debug_read).
    fn debug_frame(&mut self, frame: &Image<u8>, idx: usize) -> String {
        let dir = self.p.data_root.join("debug_bursts");
        let _ = std::fs::create_dir_all(&dir);
        let name = format!("burst_{}_{idx}.png", (self.p.local_now)().format("%H%M%S"));
        if !write_png(&dir.join(&name), frame) && !self.debug_warned {
            self.debug_warned = true;
            self.con().say(&format!(
                "  [debug] could not save {name} in {}",
                dir.display()
            ));
        }
        let size = format!("{}x{}", frame.width, frame.height);
        let Some(st) = self.p.detector.debug_stages(frame) else {
            self.con().say(&format!("  [debug] frame {idx}: -> {name}"));
            self.p.log.event(
                "frame",
                &[
                    ("file", json!(name)),
                    ("idx", json!(idx)),
                    ("size", json!(size)),
                ],
            );
            return name;
        };
        self.con().say(&format!(
            "  [debug] frame {idx}: boxes={} pairs={} passed_gate={} -> {name}",
            st.boxes, st.pairs, st.passed_gate
        ));
        self.p.log.event(
            "frame",
            &[
                ("file", json!(name)),
                ("idx", json!(idx)),
                ("boxes", json!(st.boxes)),
                ("pairs", json!(st.pairs)),
                ("passed_gate", json!(st.passed_gate)),
                ("size", json!(size)),
            ],
        );
        // Capped in the log: the first few show the pattern.
        for why in &st.near_misses {
            self.con().say(&format!("  [debug]   near-miss {why}"));
        }
        for why in st.near_misses.iter().take(DEBUG_DETAIL_MAX) {
            self.p
                .log
                .event("near_miss", &[("file", json!(name)), ("why", json!(why))]);
        }
        if st.near_misses.len() > DEBUG_DETAIL_MAX {
            self.p.log.event(
                "near_miss",
                &[
                    ("file", json!(name)),
                    ("more", json!(st.near_misses.len() - DEBUG_DETAIL_MAX)),
                ],
            );
        }
        let need = scw_ocr::legacy::KM_GATE_THRESHOLD;
        for (i, (b, range_w, s)) in st.gate_rejects.iter().enumerate() {
            self.con().say(&format!(
                "  [debug]   gate rejected {b} range {range_w}px score={s:.3} (need {})",
                py_repr(&json!(need))
            ));
            if i < DEBUG_DETAIL_MAX {
                let rounded: f64 = format!("{s:.3}").parse().unwrap_or(*s);
                self.p.log.event(
                    "gate_reject",
                    &[
                        ("file", json!(name)),
                        ("box", json!(b)),
                        ("score", json!(rounded)),
                        ("need", json!(need)),
                    ],
                );
            }
        }
        if st.gate_rejects.len() > DEBUG_DETAIL_MAX {
            self.p.log.event(
                "gate_reject",
                &[
                    ("file", json!(name)),
                    ("more", json!(st.gate_rejects.len() - DEBUG_DETAIL_MAX)),
                ],
            );
        }
        name
    }

    /// Sorts one frame's contacts into the burst; returns the players read.
    fn tally(&self, b: &mut BurstState, idx: usize, found: &[Contact]) -> usize {
        let listed = |n: &str| self.listed(n);
        let evidence = &mut b.evidence;
        b.tally.tally_with(found, &listed, |c| {
            evidence.push((
                c.name.clone().unwrap_or_default(),
                idx,
                c.name_box,
                c.range_box,
            ))
        })
    }

    /// Announces what the burst knows so far; anything already said stays
    /// quiet.
    fn announce_so_far(&mut self, b: &mut BurstState) {
        let (so_far, ..) = self.resolved(b);
        for r in so_far {
            if self.ignored(&r.name).is_some() {
                continue;
            }
            let (ok, corrected_from) = self.announcer.should(&r.name, b.now);
            if ok {
                self.announced += 1;
                let note = corrected_from
                    .map(|c| format!("  (was {c})"))
                    .unwrap_or_default();
                self.con().say(&format!(
                    "[{}]  {} {:>5.1} km   {}/{} votes{note}",
                    self.now_text(),
                    pad(&r.name, 22),
                    r.range_km,
                    r.votes,
                    r.total
                ));
                // Anything already known fires at once.
                if let Some(db) = self.p.db.as_ref()
                    && let Ok(a) = db.assess(&r.name, None, false)
                {
                    let now = db.now();
                    if a.alert(now, &db.flags) {
                        self.con().say(&format!(
                            "          ***  KNOWN: {} (score {:+.1})",
                            r.name,
                            a.score(now, &db.flags)
                        ));
                        for detail in a.lines(now, &db.flags, db.utc_dates) {
                            self.con().say(&format!("          ***    {detail}"));
                        }
                    }
                }
            } else if self.opts.verbose && !b.mentioned.contains(&r.name) {
                self.con().say(&format!(
                    "[{}]  (repeat) {} {:.1} km",
                    self.now_text(),
                    r.name,
                    r.range_km
                ));
            }
            b.mentioned.insert(r.name.clone());
        }
    }

    /// Records the burst's final readings: log, database, audit, lookup.
    fn settle(&mut self, final_: &[Resolved], b: &BurstState, captured: &[Image<u8>]) {
        for r in final_ {
            if let Some(rule) = self.ignored(&r.name) {
                if self.opts.verbose {
                    self.con()
                        .say(&format!("  ignored {} (matches '{rule}')", r.name));
                }
                continue;
            }
            let at = (self.p.local_now)();
            let _ = self.p.sightings.write(r, at);
            // A sighting accuses nobody; a lookup attaches a real person to
            // the string, so it needs corroboration - across frames or
            // across pings.
            let mut seen = 0;
            if let Some(db) = self.p.db.as_ref()
                && let Ok(s) =
                    db.record_sighting(&r.name, Some(r.range_km), r.votes as i64, r.total as i64)
            {
                seen = s;
                if self.opts.audit {
                    self.maybe_audit(r, b, captured, seen);
                }
            }
            if (r.votes as i64).max(seen) >= self.opts.rsi_min_votes as i64 {
                // The crops travel with the handle: a "no such account"
                // answer raises an audit long after this frame is gone.
                let pending = b.evidence_for(&r.name).map(|(_, fi, nb, rb)| Pending {
                    crops: crops_from(&captured[*fi], Some(*nb), Some(*rb)),
                    range_km: Some(r.range_km),
                    votes: r.votes,
                    total: r.total,
                    variants: r.variants.clone(),
                });
                self.p.lookups.submit(&r.name, pending);
            }
        }
    }

    /// The burst's alert, with whatever the database already knows; flags
    /// from a lookup raise their own alert later.
    fn burst_audio(&self, final_: &[Resolved]) {
        let Some(alerts) = self.p.alerts.as_ref() else {
            return;
        };
        let payload: Vec<Spoken> = final_
            .iter()
            .map(|r| {
                let (mut reason, mut said) = (String::new(), None);
                if let Some(db) = self.p.db.as_ref()
                    && let Ok(a) = db.assess(&r.name, None, false)
                {
                    let now = db.now();
                    if a.alert(now, &db.flags) {
                        reason = a
                            .lines(now, &db.flags, db.utc_dates)
                            .into_iter()
                            .next()
                            .unwrap_or_default();
                        said = Some(Value::Array(a.spoken_all(&db.flags)));
                    }
                }
                Spoken {
                    handle: r.name.clone(),
                    range_km: Some(r.range_km),
                    flags: Vec::new(),
                    reason,
                    said,
                }
            })
            .collect();
        alerts.burst_result(&payload);
    }

    fn burst_report(&self, final_: &[Resolved], b: &BurstState) {
        // The closing tally: announcements are made on partial counts.
        if !final_.is_empty() && !b.mentioned.is_empty() {
            let tally: Vec<String> = final_
                .iter()
                .filter(|r| b.mentioned.contains(&r.name))
                .map(|r| {
                    // a short read completed to a name seen lately
                    let read: Vec<&str> = b
                        .completed
                        .iter()
                        .filter(|c| c.name == r.name)
                        .map(|c| c.read.as_str())
                        .collect();
                    let note = if read.is_empty() {
                        String::new()
                    } else {
                        format!(" (read {})", read.join(", "))
                    };
                    format!("{} {}/{}{note}", r.name, r.votes, r.total)
                })
                .collect();
            if !tally.is_empty() {
                self.con()
                    .say(&format!("          final: {}", tally.join(", ")));
            }
        }
        if self.opts.verbose {
            let mut d: Vec<(&str, usize)> = b
                .tally
                .discarded
                .iter()
                .map(|(k, n)| (k.as_str(), *n))
                .collect();
            d.sort();
            let junk: Vec<String> = d.iter().map(|(k, n)| format!("{n} {k}")).collect();
            let unread = if b.tally.unreadable > 0 {
                format!(", {} unreadable", b.tally.unreadable)
            } else {
                String::new()
            };
            let disc = if junk.is_empty() {
                String::new()
            } else {
                format!(", discarded {}", junk.join(", "))
            };
            self.con().say(&format!(
                "  [burst] named reads per frame: {:?}{unread}{disc} -> {} contact(s)",
                b.tally.per_frame,
                final_.len()
            ));
        }
    }

    // -- the loops ---------------------------------------------------------

    /// Runs until Ctrl+C, the deadline, the end of a replay or a restart;
    /// the exit code.
    pub fn run(&mut self) -> i32 {
        self.started = self.p.clock.time();
        let deadline = (self.opts.seconds != 0.0).then_some(self.started + self.opts.seconds);
        let mut always_on = !self.opts.key_mode;
        if let Some(t) = &self.tracking {
            t.show(Some(always_on));
        }
        let rc = loop {
            let next = if always_on {
                self.run_auto(deadline)
            } else {
                self.run_keys(deadline)
            };
            match next {
                Ok(Next::End(rc)) => break rc,
                Err(Stop) => break 0,
                Ok(Next::Switch) => {
                    always_on = !always_on;
                    self.switched(always_on);
                }
            }
        };
        if let Some(t) = &self.tracking {
            t.show(None);
        }
        self.shutdown();
        self.summary();
        rc
    }

    /// Has the always-on key asked for the other loop?
    fn switch_asked(&mut self) -> bool {
        if self.tracking.is_some() && self.p.keys.tracking_switched() {
            self.switch = !self.switch;
        }
        self.switch
    }

    /// The always-on key was pressed: says which it is now. Started again,
    /// everyone on the screen is new, and is read; who was announced not
    /// long ago is not announced again.
    fn switched(&mut self, always_on: bool) {
        self.switch = false;
        if always_on {
            self.tracker = Tracker::new(self.opts.radius, self.opts.expire);
        }
        let word = if always_on {
            "tracking on"
        } else {
            "tracking off"
        };
        if let Some(a) = self.p.alerts.as_ref() {
            a.say(word);
        }
        self.con().say(&format!("  {word}"));
        self.p.log.event(
            "always_on",
            &[(
                "event",
                json!(if always_on { "started" } else { "stopped" }),
            )],
        );
        if let Some(t) = &self.tracking {
            t.show(Some(always_on));
        }
    }

    /// The idle and watching lines' part about the always-on key.
    fn switch_hint(&self, does: &str) -> String {
        self.tracking
            .as_ref()
            .and_then(|t| t.key.as_ref())
            .map_or_else(String::new, |k| format!(" | {k} {does}"))
    }

    /// Counts presses instead of discarding them, up to the queue's limit.
    pub fn poll_keys(&mut self) -> Result<(), Stop> {
        for (i, mode) in self.p.keys.modes().into_iter().enumerate() {
            if self.p.keys.pressed(i)? && self.pending.len() < self.opts.queue_max {
                self.pending.push(mode);
            }
        }
        Ok(())
    }

    fn queued(&self) -> String {
        if self.pending.is_empty() {
            String::new()
        } else {
            format!("  [{} queued]", self.pending.len())
        }
    }

    /// Idle until a binding is pressed: frames are grabbed only when asked
    /// for, so no backlog can build. The always-on key ends it: the always-on
    /// loop's turn.
    fn run_keys(&mut self, deadline: Option<f64>) -> Result<Next, Stop> {
        self.p.keys.drain();
        self.pending.clear();
        while deadline.is_none_or(|d| self.p.clock.time() < d) {
            self.poll_keys()?;
            if self.pending.is_empty() {
                if self.switch_asked() {
                    return Ok(Next::Switch);
                }
                self.apply_live();
                let idle = self.idle_status();
                self.con().status(&idle);
                // Idle is the only safe moment to delete files.
                self.housekeep(false);
                if self.p.restart.requested() {
                    return Ok(Next::End(self.restart()));
                }
                self.mining_tick(None);
                // A locked signal is followed at its own rate, faster than
                // the idle loop's.
                let wait = self.mining.as_ref().filter(|m| m.active).map_or(0.03, |m| {
                    (m.next_at() - self.p.clock.monotonic()).clamp(0.001, 0.03)
                });
                self.p.clock.sleep(wait);
                continue;
            }
            let mode = self.pending.remove(0);
            self.triggers += 1;
            if let Some(a) = self.p.alerts.as_ref() {
                a.event("trigger", None, &[], None);
            }
            if self.opts.ping_delay > 0.0 {
                let end = self.p.clock.time() + self.opts.ping_delay;
                while self.p.clock.time() < end {
                    self.poll_keys()?;
                    let text = format!(
                        "  {} ping - waiting {:.1}s for labels...{}",
                        mode.as_str(),
                        end - self.p.clock.time(),
                        self.queued()
                    );
                    self.con().status(&text);
                    self.p.clock.sleep(0.03);
                }
            }
            let queued = self.queued();
            if mode == Mode::Chat {
                self.con().status(&format!("  reading chat...{queued}"));
                let frame = self.grab();
                self.read_chat(frame);
            } else {
                let label = match mode {
                    Mode::Focus => "reading centre",
                    Mode::Dual => "reading wide + centre",
                    _ => "reading",
                };
                let first = self.grab();
                let now = self.p.clock.time();
                self.read_burst(first, now, &format!("{label}{queued}"), true, mode)?;
            }
        }
        Ok(Next::End(0))
    }

    /// The idle line; names the keys not held when a binding is partly
    /// down, since a combination that never completes otherwise looks like
    /// a tool that is broken.
    fn idle_status(&mut self) -> String {
        let mut part = String::new();
        for (i, mode) in self.p.keys.modes().into_iter().enumerate() {
            let (held, total, missing) = self.p.keys.partial(i);
            if held > 0 && held < total {
                part = format!(
                    "  |  {}: {held}/{total} held, waiting on {}",
                    mode.as_str(),
                    missing.join(", ")
                );
                break;
            }
        }
        let mining = self
            .mining
            .as_ref()
            .map_or_else(String::new, |m| format!(" | {}", m.status()));
        format!(
            "  idle | {} pings | {} announced{part} | waiting for {}{}{mining}",
            self.triggers,
            self.announced,
            self.p.keys.waiting_label(),
            self.switch_hint("starts tracking")
        )
    }

    /// Continuous: the always-on scan notices new contacts, which are read.
    /// The chat key works here too (this port only: the Python's auto loop
    /// listens to no key), looked at every 20 ms while the loop waits for
    /// its next frame, as often as the key loop looks - a press caught then,
    /// or by the key's own listener during a read, reads the chat on the next
    /// frame; the other keys do nothing here. The always-on key ends it: the
    /// key loop's turn.
    fn run_auto(&mut self, deadline: Option<f64>) -> Result<Next, Stop> {
        let interval = 1.0 / self.opts.hz;
        let chat_key = self.p.keys.modes().iter().position(|m| *m == Mode::Chat);
        if chat_key.is_some() {
            self.p.keys.drain();
        }
        let mut chat_pending = false;
        while deadline.is_none_or(|d| self.p.clock.time() < d) {
            self.check_stop()?;
            if self.switch_asked() {
                return Ok(Next::Switch);
            }
            self.apply_live();
            let cycle = self.p.clock.monotonic();
            let Some(frame) = self.grab() else {
                if self.p.frames.exhausted() {
                    break;
                }
                self.p.clock.sleep(0.005);
                continue;
            };
            self.frames += 1;
            let positions: Vec<(f64, f64)> = self
                .p
                .detector
                .scan(&frame)
                .iter()
                .map(|r| (r.x as f64 + r.w as f64 / 2.0, r.y as f64))
                .collect();
            // A replay runs faster than real time; a virtual clock keeps
            // tracks and cooldowns as they would be live.
            let now = if self.opts.replay {
                self.started + self.frames as f64 / self.opts.hz
            } else {
                self.p.clock.time()
            };
            let n_new = self.tracker.update(&positions, now);
            if let Some(i) = chat_key
                && (std::mem::take(&mut chat_pending) || self.p.keys.pressed(i)?)
            {
                self.triggers += 1;
                if let Some(a) = self.p.alerts.as_ref() {
                    a.event("trigger", None, &[], None);
                }
                self.con().status("  reading chat...");
                self.read_chat(Some(frame.clone()));
            }
            self.mining_tick(Some(&frame));
            let mining = self
                .mining
                .as_ref()
                .map_or_else(String::new, |m| format!(" | {}", m.status()));
            let text = format!(
                "  watching | {} frames | {} contact(s) on screen | {} tracked | {} announced{}{mining}",
                self.frames,
                positions.len(),
                self.tracker.tracks.len(),
                self.announced,
                self.switch_hint("stops it")
            );
            self.con().status(&text);
            self.housekeep(false);
            if !self.opts.replay && self.p.restart.requested() {
                return Ok(Next::End(self.restart()));
            }
            if n_new > 0 {
                self.triggers += 1;
                let label = format!("reading {n_new} new contact(s)");
                let delay = self.opts.auto_read_delay;
                if self.opts.replay || delay <= 0.0 {
                    self.read_burst(Some(frame), now, &label, false, Mode::Full)?;
                } else {
                    // The HUD types a new name in letter by letter: wait,
                    // then read fresh frames instead of this one.
                    if self.tracking.is_some() {
                        // Stopped while waiting: this one is not read.
                        let end = self.p.clock.monotonic() + delay;
                        while self.p.clock.monotonic() < end && !self.switch_asked() {
                            self.p.clock.sleep(CHAT_POLL);
                        }
                        if self.switch {
                            continue;
                        }
                    } else {
                        self.p.clock.sleep(delay);
                    }
                    let t = self.p.clock.time();
                    self.read_burst(None, t, &label, false, Mode::Full)?;
                }
            }
            if !self.opts.replay {
                match (chat_key, &self.tracking) {
                    (None, None) => {
                        let slack = interval - (self.p.clock.monotonic() - cycle);
                        if slack > 0.0 {
                            self.p.clock.sleep(slack);
                        }
                    }
                    // The keys while waiting: a quick tap of a combination
                    // still counts; a press ends the wait.
                    _ => loop {
                        let left = interval - (self.p.clock.monotonic() - cycle);
                        if left <= 0.0 || self.switch_asked() {
                            break;
                        }
                        if let Some(i) = chat_key
                            && self.p.keys.pressed(i)?
                        {
                            chat_pending = true;
                            break;
                        }
                        self.p.clock.sleep(left.min(CHAT_POLL));
                    },
                }
            }
        }
        Ok(Next::End(0))
    }

    /// Hands everything back and starts over; returns only if that failed,
    /// and then the session ends.
    fn restart(&mut self) -> i32 {
        self.con().status("");
        self.con()
            .print("\n  restart requested from the UI - reloading settings and starting over");
        self.p.frames.release();
        if let Some(a) = self.p.alerts.as_ref() {
            a.close();
        }
        self.p.sightings.close();
        let Some(why) = self.p.restart.relaunch() else {
            // In one process: this session ends, the next one starts.
            self.restarted = true;
            self.p.log.event("restart", &[]);
            return 0;
        };
        self.con().eprint(&format!("! restart failed: {why}"));
        self.con().eprint(
            "  the watcher has to stop - its camera and log were already handed back. \
             Reopen it to pick up the new settings.",
        );
        self.p.log.event("restart_failed", &[]);
        1
    }

    // -- shutdown ----------------------------------------------------------

    fn shutdown(&mut self) {
        // In-flight lookups get a moment to land before the summary.
        if let Some(waiting) = self.p.lookups.waiting().filter(|n| *n > 0) {
            self.con()
                .status(&format!("  finishing {waiting} RSI lookup(s)..."));
            let deadline = self.p.clock.time() + 15.0f64.min(waiting as f64 * 4.0);
            while self.p.lookups.waiting().unwrap_or(0) > 0 && self.p.clock.time() < deadline {
                self.p.clock.sleep(0.2);
            }
        }
        self.p.lookups.stop();
        self.con().done();
        self.p.frames.release();
        self.p.sightings.close();
    }

    fn summary(&self) {
        let mins = (self.p.clock.time() - self.started) / 60.0;
        let h = self
            .p
            .alerts
            .as_ref()
            .map(|a| a.health())
            .unwrap_or_default();
        if self.p.alerts.is_some() && (h.failures > 0 || h.repairs > 0) {
            let last = if h.last_error.is_empty() {
                String::new()
            } else {
                format!(" - last: {}", h.last_error)
            };
            self.con().print(&format!(
                "\n  audio: {} failure(s), {} engine repair(s){last}",
                h.failures, h.repairs
            ));
        }
        if h.expired > 0 {
            self.con().print(&format!(
                "\n  audio: {} alert(s) dropped - still queued {:.0}s after the read, too late to be news",
                h.expired, h.max_alert_age
            ));
        }
        let counts = self.announcer.summary();
        let contacts: Map<String, Value> =
            counts.iter().map(|(n, c)| (n.clone(), json!(c))).collect();
        let minutes: f64 = format!("{mins:.1}").parse().unwrap_or(0.0);
        let last_error = if h.last_error.is_empty() {
            "-".to_string()
        } else {
            h.last_error.clone()
        };
        let AudioHealth {
            failures,
            repairs,
            available,
            expired,
            ..
        } = h;
        let mut summary: Vec<(&str, Value)> = vec![
            ("minutes", json!(minutes)),
            ("frames", json!(self.frames)),
            ("triggers", json!(self.triggers)),
            ("announced", json!(self.announced)),
            ("audio_failures", json!(failures)),
            ("audio_repairs", json!(repairs)),
            ("audio_last_error", json!(last_error)),
            ("audio_available", available),
        ];
        if expired > 0 {
            summary.push(("audio_expired", json!(expired)));
        }
        summary.push(("contacts", Value::Object(contacts)));
        self.p.log.close(&summary);
        self.con().print(&format!("\n{RULE}"));
        self.con().print(&format!(
            "  {mins:.1} min | {} frames | {} triggers | {} announced",
            self.frames, self.triggers, self.announced
        ));
        if !counts.is_empty() {
            self.con().print("\n  contacts seen:");
            for (name, n) in &counts {
                self.con()
                    .print(&format!("     {} {n} burst(s)", pad(name, 24)));
            }
        }
        self.con().print(RULE);
    }
}
