//! How a watcher run is put together (watch.py's main), shared by the
//! watcher on its own and the one-process program.
//!
//! Everything that can be wrong with the configuration is checked before
//! anything is opened; then the capture, the alert player, the lookup
//! client, the session log, the database, the lookup worker and
//! sightings.csv are opened and handed to the session. What differs
//! between the two programs - the console, the alert player, the lookup
//! client, how a restart happens, who hears about commits - comes in as
//! [`Shared`].
//!
//! The name plates are read by IRIS (`iris`, the default) or by the legacy
//! OCR reader (`ocr`, for players who keep the game's own HDR on); chat is
//! read by OCR with either. There is no `iris+ocr`: OCR never stands in for
//! a plate IRIS refused, and a saved `iris+ocr` reads as `iris`. The OCR's
//! models are loaded only when something needs them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use chrono::Local;
use serde_json::{Map, Value, json};

use crate::cli::{self, Args};
use crate::enricher::{EnricherThread, Owned};
use crate::live::{
    AudioSink, BoundKeys, CaptureFrames, IrisDetector, NoInput, OcrChat, OcrDetector,
    PixelDetector, Switches, WorkerQueue, input_state, ocr_engine, pixel_models, row_reader,
};
use crate::session::{
    ChatReader, Detector, LookupQueue, NoLookups, Parts, Restart, Session, SessionOptions,
};
use crate::sinks::{AlertSink, Console, EventLog, Lookups};
use crate::{DebugLog, Scrub, SightingsLog, config};
use scw_capture::{HdrCapture, ReplaySource, Source};
use scw_rsi::{Cache, Client, Clock, Https, Options, Provider, RequestLog, SystemClock};
use scw_store::db::Changes;
use scw_store::flags::Flags;
use scw_store::housekeeping::{Policy, run_now};
use scw_store::paths::Roots;
use scw_store::reputation::Database;
use scw_store::watchlist;
use scw_vision::pipeline::ScanArea;

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok()
}

/// What the HDR check found for the captured display, for the banner.
pub struct HdrState {
    pub device: String,
    pub on: bool,
    pub sdr_white_nits: f64,
    /// The float capture was asked for and Windows HDR is on.
    pub capturing: bool,
    /// Who converts the HDR screen to SDR before sc-watch sees it, when it
    /// is not sc-watch: on Linux, KDE ("KDE").
    pub converted_by: Option<String>,
}

/// The frame source, its banner line and what the HDR check found.
pub type Opened = (Box<dyn Source>, String, Option<HdrState>);

pub fn open_source(args: &Args, roots: &Roots) -> Result<Opened, String> {
    if let Some(pattern) = &args.replay {
        let paths = scw_capture::replay::expand(pattern)?;
        if paths.is_empty() {
            return Err(format!("no frames match {pattern}"));
        }
        println!("replaying {} frames from {pattern}", paths.len());
        let src = ReplaySource::new(paths);
        let what = src.describe();
        return Ok((Box::new(src), what, None));
    }
    let hdr = HdrCapture::parse(&args.hdr_capture).unwrap_or(HdrCapture::Auto);
    open_screen(args.monitor, hdr, roots)
}

#[cfg(windows)]
fn open_screen(monitor: i64, hdr: HdrCapture, _roots: &Roots) -> Result<Opened, String> {
    use scw_capture::windows::{DesktopSource, state_of};
    let src = DesktopSource::open(monitor.max(0) as usize, hdr).map_err(|e| e.to_string())?;
    let device = src.info().device.clone();
    let state = state_of(&device).map(|s| HdrState {
        device: s.device.clone(),
        on: s.on,
        sdr_white_nits: s.sdr_white_nits,
        capturing: hdr.wanted(Some(s.on)),
        converted_by: None,
    });
    let what = src.describe();
    Ok((Box::new(src), what, state))
}

/// Linux: on a Wayland desktop, the screen it shares through its
/// screen-cast portal (asked once, then remembered); on an X11 desktop, the
/// game's window, else the monitor. `SCW_CAPTURE` (x11 or portal) chooses
/// outright. No HDR conversion here: KDE converts an HDR screen itself, and
/// what it reports is said (`kde_hdr`).
#[cfg(target_os = "linux")]
fn open_screen(monitor: i64, _hdr: HdrCapture, roots: &Roots) -> Result<Opened, String> {
    use scw_capture::LinuxCapture;
    match LinuxCapture::choose(&env) {
        LinuxCapture::Portal => {
            use scw_capture::screencast::ScreenCastSource;
            let token = roots.data(&[scw_store::paths::SCREENCAST_TOKEN]);
            let src = ScreenCastSource::open(Some(token), &|s: &str| println!("{s}"))
                .map_err(|e| format!("screen capture: {e}"))?;
            let what = src.describe();
            let hdr = kde_hdr(src.desktop_position(), src.desktop_size());
            Ok((Box::new(src), what, hdr))
        }
        LinuxCapture::X11 => {
            use scw_capture::x11::{GAME_WINDOW, X11Source};
            let src = X11Source::open(monitor.max(0) as usize, &GAME_WINDOW)
                .map_err(|e| e.to_string())?;
            let what = src.describe();
            Ok((Box::new(src), what, None))
        }
    }
}

/// What KDE Plasma reports for the shared screen (at `position`, of `size`
/// on the desktop): whether HDR is on, at what SDR brightness. None off
/// KDE, or when it cannot be told - said once, with the reason.
#[cfg(target_os = "linux")]
fn kde_hdr(position: Option<(i32, i32)>, size: Option<(i32, i32)>) -> Option<HdrState> {
    let desktop = env("XDG_CURRENT_DESKTOP").unwrap_or_default();
    if !desktop.split(':').any(|d| d.eq_ignore_ascii_case("kde")) {
        return None;
    }
    let outputs = match scw_capture::kde::query() {
        Ok(o) => o,
        Err(e) => {
            println!("  screen: KDE's HDR setting is not known - {e}");
            return None;
        }
    };
    let Some(o) = scw_capture::kde::matching(&outputs, position, size) else {
        println!(
            "  screen: KDE's HDR setting is not known - which of its {} screens is shared \
             could not be told",
            outputs.len()
        );
        return None;
    };
    Some(HdrState {
        device: o.name.clone(),
        on: o.hdr_on(),
        sdr_white_nits: o.sdr_brightness.unwrap_or(0.0),
        capturing: false,
        converted_by: Some("KDE".into()),
    })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn open_screen(_monitor: i64, _hdr: HdrCapture, _roots: &Roots) -> Result<Opened, String> {
    Err("live capture is not built for this system yet - use --replay".into())
}

pub fn key_help(roots: &Roots) -> String {
    format!(
        "    1. register at https://starcitizen-api.com (the free tier is enough) and copy your key\n    \
         2. paste it into the UI: Settings > RSI lookups - or save it, alone on one line, as\n       \
         {}\n    3. restart the watcher",
        roots.data.join("sc_api_key.txt").display()
    )
}

/// The profile client, shared by the database (to verify identities before
/// merging look-alike handles) and the lookup worker.
pub fn profile_client(args: &Args, cur: &Map<String, Value>, roots: &Roots) -> Option<Arc<Client>> {
    if args.no_rsi {
        return None;
    }
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    let cache = match Cache::open(&roots.data(&["rsi_cache.db"]), clock.clone()) {
        Ok(c) => Arc::new(c),
        Err(e) => {
            eprintln!("! profile lookup disabled: {e}");
            return None;
        }
    };
    let text = |k: &str, d: &str| cur.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
    let key = scw_rsi::find_api_key(
        env("SC_API_KEY").as_deref(),
        &roots.data.join("sc_api_key.txt"),
    );
    let sentry = text("rsi_source", "sentry") != "sci";
    let has_key = key.is_some();
    let enriches = has_key || sentry;
    if let Some(notice) = lookup_notice(cur, has_key, roots) {
        eprintln!("{notice}");
    }
    let (a, b) = scw_rsi::SENTRY_LOG;
    let opts = Options {
        api_key: key,
        mode: text("rsi_mode", "auto"),
        provider: if enriches {
            Provider::Api
        } else {
            Provider::Link
        },
        sentry,
        log: Some(Arc::new(RequestLog {
            path: roots.data(&[a, b]),
            process: "watcher".into(),
            utc: false,
        })),
        ..Options::default()
    };
    Some(Arc::new(Client::new(
        cache,
        Arc::new(Https::new()),
        clock,
        opts,
    )))
}

/// What is said at the start about lookups without a key, if anything.
pub fn lookup_notice(cur: &Map<String, Value>, has_key: bool, roots: &Roots) -> Option<String> {
    let sentry = cur
        .get("rsi_source")
        .and_then(Value::as_str)
        .unwrap_or("sentry")
        != "sci";
    if !has_key && !sentry {
        // Link mode rather than lookups off: a handle with a URL beside it
        // is still useful.
        return Some(format!(
            "! no starcitizen-api.com key, and Lookup source is set to starcitizen-api.com \
             only - so nobody is looked up; handles come with a lookup link instead of a \
             profile.\n  Set Settings > RSI lookups > Lookup source to 'sentry' to look \
             players up without a key, or add one:\n{}",
            key_help(roots)
        ));
    }
    if !has_key {
        return Some(format!(
            "! no starcitizen-api.com key - players are looked up through SENTRY only. \
             Without a key:\n    - nothing else is asked while SENTRY is down or busy, so \
             lookups wait for it\n    - an org's type is known only if it is already \
             cached, so a new org gets no 'Syndicate' mark\n  Orgs, their Piracy / \
             Smuggling focus, account age, flagged-org alerts and 'no RSI account' audits \
             all still work. To add a key:\n{}",
            key_help(roots)
        ));
    }
    None
}

/// sc-watch.db, with the report flags, the verifier and the shared
/// watchlist; None with --no-db or when it cannot be opened.
pub fn open_database(
    roots: &Roots,
    cur: &Map<String, Value>,
    client: Option<&Arc<Client>>,
    changes: Option<&Arc<Changes>>,
) -> Result<Database, String> {
    let mut db = Database::open(&roots.data(&["sc-watch.db"])).map_err(|e| e.to_string())?;
    if let Some(ch) = changes {
        scw_store::db::watch(&mut db.conn, ch.clone());
    }
    db.flags = Flags::load(&roots.data.join("flags.json"));
    if let Some(c) = client.filter(|c| c.enriches()) {
        db.verify = Some(Box::new(scw_rsi::upkeep::Verifier(c.clone())));
    }
    if cur
        .get("watchlist_enabled")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        // Tried once: a third-party list must never be why the tool will
        // not run.
        let path = roots.data.join("watchlist.db");
        let starter = roots.program.join("starter_list.json");
        if (path.exists() || starter.exists())
            && let Ok(mut wl) = watchlist::Watchlist::open(&roots.data(&["watchlist.db"]))
        {
            wl.starter_name = watchlist::starter_name(&starter);
            let _ = watchlist::seed_starter(&starter, &wl);
            db.watchlist = Some(Box::new(wl));
        }
    }
    Ok(db)
}

/// The alert player as the watcher's alerts.
pub fn make_alerts(
    args: &Args,
    cur: &Map<String, Value>,
    roots: &Roots,
) -> Option<Arc<dyn AlertSink>> {
    Some(Arc::new(AudioSink::new(make_player(
        args.audio.as_deref(),
        cur,
        roots,
    ))))
}

/// The alert player: audio.json, with the settings page's knobs over it.
pub fn make_player(
    mode: Option<&str>,
    cur: &Map<String, Value>,
    roots: &Roots,
) -> scw_audio::Alerts {
    let path = roots.data(&["audio.json"]);
    let mut cfg = scw_audio::AudioConfig::load(&path);
    if let Some(v) = cur.get("volume").and_then(Value::as_f64) {
        cfg.volume = v;
    }
    if let Some(v) = cur.get("rate").and_then(Value::as_i64) {
        cfg.rate = v;
    }
    if let Some(v) = cur.get("speak_handles").and_then(Value::as_bool) {
        cfg.speak_handles = v;
    }
    if let Some(v) = cur.get("max_spoken_per_burst").and_then(Value::as_i64) {
        cfg.max_spoken_per_burst = v;
    }
    if let Some(v) = cur.get("summarise_above").and_then(Value::as_i64) {
        cfg.summarise_above = v;
    }
    if let Some(m) = mode {
        cfg.mode = m.to_string();
    }
    let tones = roots.data_dir(&["tones"]);
    #[cfg(windows)]
    let alerts = scw_audio::Alerts::new(
        cfg,
        &path,
        &tones,
        Some(Box::new(scw_audio::windows::WinTones)),
        Some(scw_audio::windows::SapiVoice::maker()),
    );
    #[cfg(target_os = "linux")]
    let alerts = scw_audio::Alerts::new(
        cfg,
        &path,
        &tones,
        scw_audio::linux::CmdTones::find()
            .map(|t| Box::new(t) as Box<dyn scw_audio::TonePlayer + Send>),
        Some(scw_audio::linux::SpdVoice::maker()),
    );
    #[cfg(not(any(windows, target_os = "linux")))]
    let alerts = scw_audio::Alerts::new(cfg, &path, &tones, None, None);
    alerts
}

pub fn api_key_state(roots: &Roots) -> String {
    let e = env("SC_API_KEY").unwrap_or_default();
    let e = e.trim();
    if !e.is_empty() {
        return format!("set via SC_API_KEY ({} chars)", e.chars().count());
    }
    if let Ok(t) = std::fs::read_to_string(roots.data.join("sc_api_key.txt")) {
        return format!(
            "set via sc_api_key.txt ({} chars)",
            t.trim_start_matches('\u{feff}').trim().chars().count()
        );
    }
    "not set".into()
}

/// Starts this program over with the same arguments; returns only if that
/// failed. (Windows has no exec: a new process, and this one leaves.)
pub fn relaunch() -> String {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return format!("{e}"),
    };
    match std::process::Command::new(exe).args(argv).spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => format!("{e}"),
    }
}

pub fn scan_area(s: &str) -> ScanArea {
    ScanArea::parse(s).unwrap_or(ScanArea::Whole)
}

/// What the run is given rather than making: in one process these are
/// shared across sessions, and with the page.
pub struct Shared {
    pub console: Arc<dyn Console>,
    pub alerts: Option<Arc<dyn AlertSink>>,
    /// None: lookups off.
    pub client: Option<Arc<Client>>,
    pub restart: Box<dyn Restart>,
    /// Set by Ctrl+C.
    pub stop: Arc<AtomicBool>,
    /// Told about every commit (the page in the same process).
    pub changes: Option<Arc<Changes>>,
    /// Where the mining overlay says what it is doing, for the page in the
    /// same process.
    pub board: Option<Arc<scw_store::board::Board>>,
}

/// The parsed arguments, and argparse's namespace they came from.
pub type Parsed = (Args, Map<String, Value>);

/// The command line over the saved settings; Err is the exit code, the
/// help or the error already printed.
pub fn parse(argv: &[String], roots: &Roots, cur: &Map<String, Value>) -> Result<Parsed, i32> {
    match cli::parse_map(argv, cli::defaults(&roots.data, cur)) {
        Ok(m) => Ok((Args::from_map(&m), m)),
        Err(e) if e.code == 0 => {
            print!("{}", cli::help());
            Err(0)
        }
        Err(e) => {
            eprintln!("usage: sc-watch [options]\nsc-watch: error: {}", e.message);
            Err(e.code)
        }
    }
}

/// The one-shot commands, answered before anything is opened; None to go
/// on and watch.
pub fn utilities(args: &Args, roots: &Roots) -> Option<i32> {
    if args.where_ {
        println!("{}", roots.describe(&env));
        return Some(0);
    }
    if args.list_inputs {
        let devs = input_state().devices();
        println!("{} joystick(s):", devs.len());
        for d in &devs {
            println!("  {}", d.describe());
        }
        if devs.is_empty() {
            println!("  none. Only keyboard bindings are available.");
        }
        return Some(0);
    }
    if args.support_bundle {
        use scw_store::bundle::{self, Options};
        let settings = scw_store::settings::load(&roots.data.join("settings.json"));
        let flags = Flags::load(&roots.data.join("flags.json"));
        let opts = Options {
            with_frames: args.bundle_frames,
            ..Options::default()
        };
        let info = bundle::build(
            &roots.data,
            &settings,
            &flags,
            Local::now().naive_local(),
            &opts,
        );
        let (text, ok) = bundle::report(&info, opts.budget_mb);
        println!("{text}");
        return Some(if ok { 0 } else { 1 });
    }
    if args.check_resolution.is_some() {
        eprintln!("--check-resolution is not in this version yet: the Python build has it");
        return Some(1);
    }
    None
}

/// Which IRIS reader `iris` is (this port's `iris_reader`): "2.2", IRIS
/// 2.2's networks, unless the settings say "2.1", its letter reader.
pub fn iris_version(cur: &Map<String, Value>) -> &'static str {
    match cur.get("iris_reader").and_then(Value::as_str) {
        Some("2.1") => "2.1",
        _ => "2.2",
    }
}

/// A saved `iris+ocr` reads as `iris`, and says so: in this version OCR
/// never stands in for a plate IRIS refused.
pub fn check_reader(args: &mut Args) {
    // Once a run: the one-process program checks again at each restart.
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if args.reader != "iris" && args.reader != "ocr" {
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!(
                "! reader '{}' is not in this version - OCR never reads a plate IRIS refused. \
             Reading with IRIS ('ocr' is the legacy reader, for the game's own HDR)",
                args.reader
            );
        }
        args.reader = "iris".into();
    }
}

/// The run's options, from the arguments and the settings.
pub fn session_options(args: &Args, cur: &Map<String, Value>, key_mode: bool) -> SessionOptions {
    let b = |k: &str, d: bool| cur.get(k).and_then(Value::as_bool).unwrap_or(d);
    let n = |k: &str, d: f64| cur.get(k).and_then(Value::as_f64).unwrap_or(d);
    SessionOptions {
        key_mode,
        replay: args.replay.is_some(),
        burst: args.burst.max(0) as usize,
        burst_spacing: args.burst_spacing,
        ping_delay: args.ping_delay,
        queue_max: args.queue_max.max(0) as usize,
        min_votes: args.min_votes.max(0) as usize,
        rsi_min_votes: args.rsi_min_votes.max(0) as usize,
        verbose: args.verbose,
        debug: args.debug,
        audit: args.audit,
        dual_on_read: args.dual_on_read,
        focus_always: args.focus_always,
        hz: args.hz,
        auto_read_delay: args.auto_read_delay,
        seconds: args.seconds,
        radius: args.radius,
        expire: args.expire,
        cooldown: args.cooldown,
        audit_keep_frame: b("audit_keep_frame", true),
        audit_frame_quality: n("audit_frame_quality", 90.0).clamp(1.0, 100.0) as u8,
        housekeeping_enabled: b("housekeeping_enabled", true),
        housekeeping_every_min: n("housekeeping_every_min", 30.0),
        chat_region: config::parse_chat_region(&args.chat_region).ok().flatten(),
        complete_short_reads: n("complete_short_reads", 300.0).max(0.0),
    }
}

/// Checks the configuration, opens everything and prints the banner; the
/// session, ready to run. `make` builds what is given, once the checks
/// have passed. Err is the exit code, the reason already printed.
#[allow(clippy::too_many_lines)]
pub fn build_session(
    args: &mut Args,
    arg_map: &Map<String, Value>,
    cur: &Map<String, Value>,
    roots: &Roots,
    make: impl FnOnce(&Args) -> Shared,
) -> Result<Session, i32> {
    let key_mode = args.trigger == "key" && args.replay.is_none();
    // The mining overlay (this port only): live capture only - a replay's
    // frames are the bursts'.
    let mining_on =
        cur.get("mining").and_then(Value::as_str) == Some("on") && args.replay.is_none();
    let mining_key = cur
        .get("mining_key")
        .and_then(Value::as_str)
        .unwrap_or("off")
        .trim()
        .to_string();
    let mining_key_on = mining_on && !mining_key.is_empty() && mining_key != "off";
    // The key that starts and stops the always-on reading (this port only),
    // live only: the session then goes from one trigger to the other.
    let auto_key = cur
        .get("auto_key")
        .and_then(Value::as_str)
        .unwrap_or("off")
        .trim()
        .to_string();
    let auto_key_on =
        args.replay.is_none() && !auto_key.is_empty() && auto_key.to_lowercase() != "off";
    // The chat key with the auto trigger (this port only), live capture only.
    let chat_key = scw_store::json::py_strip(&args.chat_key).to_lowercase();
    let auto_chat = !key_mode && args.replay.is_none() && !chat_key.is_empty() && chat_key != "off";
    let listens = key_mode || mining_key_on || auto_chat || auto_key_on;
    let state: Box<dyn scw_input::InputState> = if listens {
        input_state()
    } else {
        Box::new(NoInput)
    };
    // The focused and the wide + centre reads are the OCR reader's: with
    // IRIS their keys would do what the read key does, and are not bound.
    let (focus_key, dual_key) = if args.reader == "ocr" {
        (args.focus_key.as_str(), args.dual_key.as_str())
    } else {
        ("off", "off")
    };
    let checked = (|| -> Result<_, String> {
        let binds = config::parse_bindings(
            &args.key,
            focus_key,
            dual_key,
            &args.chat_key,
            key_mode,
            &*state,
        )
        .map_err(|e| e.0)?;
        let chat_region = config::parse_chat_region(&args.chat_region).map_err(|e| e.0)?;
        let focus = config::parse_focus_size(&args.focus_size).map_err(|e| e.0)?;
        let src = open_source(args, roots)?;
        Ok((binds, src, chat_region, focus))
    })();
    let (binds, (src, capture, hdr), chat_region, focus) = match checked {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return Err(1);
        }
    };
    let origin = src.origin();
    let mining_switch = if mining_key_on {
        match scw_input::Binding::new(&mining_key, &*state) {
            Ok(b) if !b.is_empty() => Some(b),
            Ok(_) => None,
            Err(e) => {
                eprintln!(
                    "! mining overlay key {mining_key:?}: {e} - the overlay runs without one"
                );
                None
            }
        }
    } else {
        None
    };
    let toggle_label = mining_switch.as_ref().map(|_| mining_key.clone());
    let auto_switch = auto_key_on.then(|| config::parse_switch(&auto_key, &binds, &*state));
    let mut tracking = auto_switch.as_ref().map(|b| crate::session::Tracking {
        key: b.as_ref().ok().map(|_| auto_key.clone()),
        problem: b.as_ref().err().cloned(),
        board: None,
    });
    if let Some(Err(e)) = &auto_switch {
        eprintln!("! always-on key {auto_key:?}: {e} - it does nothing");
    }
    let auto_switch = auto_switch.and_then(Result::ok);
    // Which stick each number means, for the keys that are on one. A number
    // can come to mean another stick when one is plugged in or out.
    let listened: Vec<(&str, &scw_input::Binding)> = binds
        .iter()
        .filter(|(m, _)| key_mode || (auto_chat && m == "chat"))
        .map(|(m, b)| (if m == "full" { "read" } else { m.as_str() }, b))
        .chain(mining_switch.iter().map(|b| ("mining overlay", b)))
        .chain(auto_switch.iter().map(|b| ("always-on", b)))
        .filter(|(_, b)| b.on_a_stick())
        .collect();
    let sticks = (!listened.is_empty()).then(|| {
        let there: Vec<String> = state.devices().iter().map(|d| d.describe()).collect();
        let there = if there.is_empty() {
            "none".to_string()
        } else {
            there.join(" | ")
        };
        for (what, b) in &listened {
            let absent = b.absent().join(", ");
            if !absent.is_empty() {
                eprintln!("! {what} key {}: not here now: {absent}", b.label());
                eprintln!("  joysticks here: {there}");
                eprintln!("  if the stick's number changed: Settings, the key's 'detect' button");
            }
        }
        there
    });
    // Keys need the input group on Linux: said before the session starts.
    #[cfg(target_os = "linux")]
    if listens {
        for p in scw_input::linux::LinuxInput::new().problems() {
            eprintln!("! {p}");
        }
    }
    // The reader, and the OCR - only when the `ocr` reader or a chat key
    // needs it: its models take time and memory.
    let ocr_reader = args.reader == "ocr";
    // With the always-on reading only the chat key is listened to, and only
    // live.
    let chat_bound = binds.iter().any(|(m, _)| m == "chat") && (key_mode || auto_chat);
    let ocr = if ocr_reader || chat_bound {
        match ocr_engine() {
            Ok(o) => Some(o),
            Err(e) => {
                eprintln!("! the OCR models will not load: {e}");
                if ocr_reader {
                    return Err(1);
                }
                None
            }
        }
    } else {
        None
    };
    let detector: Box<dyn Detector> = match &ocr {
        Some(o) if ocr_reader => {
            let opts = scw_ocr::legacy::Options {
                gate: args.gate,
                haze: args.haze,
                dim_range_retry: cur
                    .get("dim_range_retry")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                as_python: false,
            };
            let size = match focus {
                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as usize, h as usize)),
                _ => None,
            };
            Box::new(OcrDetector::new(o.clone(), opts, size, !args.focus_mask))
        }
        _ if iris_version(cur) == "2.1" => match row_reader() {
            Ok(rows) => Box::new(IrisDetector::new(
                rows,
                scan_area(&args.scan_area),
                scan_area(&args.auto_scan_area),
            )),
            Err(e) => {
                eprintln!("! the IRIS letter model will not load: {e}");
                return Err(1);
            }
        },
        _ => match pixel_models() {
            Ok(models) => Box::new(PixelDetector::new(
                &models,
                scan_area(&args.scan_area),
                scan_area(&args.auto_scan_area),
            )),
            Err(e) => {
                eprintln!("! IRIS 2.2's reader will not load: {e}");
                return Err(1);
            }
        },
    };
    let chat: Option<Box<dyn ChatReader>> = match &ocr {
        Some(o) if chat_bound => Some(Box::new(OcrChat {
            ocr: o.clone(),
            region: chat_region,
        })),
        _ => None,
    };

    let Shared {
        console: con,
        alerts,
        client,
        restart,
        stop,
        changes,
        board,
    } = make(args);
    let dbg = Arc::new(DebugLog::open(
        &roots.data,
        args.debug_log,
        "",
        Scrub::from_env(),
        Box::new(|| Local::now().naive_local()),
    ));
    let db = if args.no_db {
        None
    } else {
        match open_database(roots, cur, client.as_ref(), changes.as_ref()) {
            Ok(db) => Some(db),
            Err(e) => {
                eprintln!("! database disabled: {e}");
                None
            }
        }
    };
    let lookups: Box<dyn LookupQueue> = match client.clone() {
        Some(c) => {
            let (con2, log2, alerts2) = (con.clone(), dbg.clone(), alerts.clone());
            let (root2, cur2, no_db, ch2) =
                (roots.clone(), cur.clone(), args.no_db, changes.clone());
            Box::new(WorkerQueue(EnricherThread::start(
                args.audit,
                Box::new(move || Owned {
                    db: (!no_db)
                        .then(|| open_database(&root2, &cur2, Some(&c), ch2.as_ref()).ok())
                        .flatten(),
                    lookups: c.clone() as Arc<dyn Lookups>,
                    console: con2,
                    log: log2 as Arc<dyn EventLog>,
                    alerts: alerts2,
                    data_root: root2.data.clone(),
                    clock: Arc::new(SystemClock),
                }),
            )))
        }
        None => Box::new(NoLookups),
    };
    let sightings = match SightingsLog::open(Path::new(&args.log)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("! cannot write {}: {e}", args.log);
            return Err(1);
        }
    };
    if key_mode {
        for (mode, b) in &binds {
            let missing = b.missing();
            if !missing.is_empty() {
                eprintln!(
                    "! {mode} binding {} needs a device that is not plugged in ({})",
                    b.label(),
                    missing.join(", ")
                );
            }
        }
    }
    // --hz comes straight off the command line, and 0 divides.
    if args.hz <= 0.0 || args.hz.is_nan() {
        println!(
            "! --hz {} is not a rate; using 5 Hz",
            scw_store::json::py_repr(&json!(args.hz))
        );
        args.hz = 5.0;
    }

    banner(
        args,
        &binds,
        roots,
        &sightings.path,
        &dbg,
        cur,
        arg_map,
        &capture,
        hdr.as_ref(),
        key_mode,
        ocr.is_some(),
        sticks,
    );

    if let Some(t) = tracking.as_mut() {
        t.board = board.clone();
        if let Some(k) = &t.key {
            println!(
                "always-on reading  {k} starts and stops it; {} now",
                if key_mode { "off" } else { "on" }
            );
        }
    }

    let mining_models = if mining_on {
        crate::mining::models()
            .inspect_err(|e| println!("! mining overlay: {e} - it is off"))
            .ok()
    } else {
        None
    };
    let mining = if let Some(models) = mining_models {
        let number = |k: &str, default: f64| cur.get(k).and_then(Value::as_f64).unwrap_or(default);
        let text = |k: &str, default: &str| {
            cur.get(k)
                .and_then(Value::as_str)
                .unwrap_or(default)
                .to_string()
        };
        let zoom = number("mining_label_size", 150.0) / 100.0;
        let view: Box<dyn crate::mining::MiningView> =
            match crate::mining::window_view(origin, zoom) {
                Ok(v) => Box::new(v),
                Err(e) => {
                    println!("! mining overlay window: {e}");
                    Box::new(crate::mining::ConsoleView::new(con.clone()))
                }
            };
        let mut run =
            crate::mining::MiningRun::new(view, &models, roots.data(&["mining.txt"]), toggle_label);
        run.hold_ms = number("mining_label_hold", 10.0).max(0.0) * 1000.0;
        run.set_cpu(match text("mining_cpu", "normal").as_str() {
            "high" => scw_vision::signal::CpuUsage::High,
            "ultra" => scw_vision::signal::CpuUsage::Ultra,
            _ => scw_vision::signal::CpuUsage::Normal,
        });
        run.set_boundary(scw_vision::signal::MiningBoundary {
            top_px: number("mining_boundary_top", 400.0) as i32,
            bottom_px: number("mining_boundary_bottom", 600.0) as i32,
            width_px: number("mining_boundary_width", 440.0) as i32,
        });
        let fov = run.set_fov(&text("mining_fov", "auto"), &text("mining_game_folder", ""));
        run.set_board(board);
        run.set_share(crate::share::Share::usual());
        let b = run.tracker.boundary.unwrap_or_default();
        println!(
            "mining overlay     on - IRIS 2.4's reader ({}); labels in {}; {}",
            scw_vision::pixel::PixelModels::arithmetic(),
            run.describe(),
            match &run.key {
                Some(k) => format!("{k} pauses it"),
                None => "no pause key".to_string(),
            }
        );
        println!(
            "                   looks {}-{} px down, {} px wide (at 1440 lines); locked: \
             followed {:.0} and read {:.0} times a second at most; field of view {fov}",
            b.top_px, b.bottom_px, b.width_px, run.tracker.track_max_hz, run.tracker.read_hz
        );
        Some(run)
    } else {
        None
    };
    let chat_listener = binds
        .iter()
        .find(|(m, _)| m == "chat" && chat_bound)
        .and_then(|(_, b)| scw_input::Binding::new(&b.spec, &*state).ok());
    let keys = BoundKeys::new(binds, state, stop.clone()).with_switches(Switches::listen(
        mining_switch,
        auto_switch,
        chat_listener,
        input_state,
    ));

    let opts = session_options(args, cur, key_mode);
    let hk_roots = roots.clone();
    let parts = Parts {
        frames: Box::new(CaptureFrames::new(src, con.clone())),
        detector,
        chat,
        keys: Box::new(keys),
        console: con.clone(),
        alerts,
        log: dbg.clone(),
        db,
        lookups,
        sightings,
        clock: Arc::new(SystemClock),
        local_now: Box::new(|| Local::now().naive_local()),
        data_root: roots.data.clone(),
        restart,
        housekeeper: Box::new(move |db, now| {
            // Read at each sweep, as the Python's Policy.load() does: a
            // retention change on the page applies at the next one.
            let now_cfg = scw_store::settings::load(&hk_roots.data.join("settings.json"));
            let policy = Policy::load(&hk_roots.data.join("housekeeping.json"), Some(&now_cfg));
            // The audit rows are pruned even with --no-db, as the Python
            // does, when there is a database to prune.
            let own = if db.is_none() && hk_roots.data.join("sc-watch.db").exists() {
                Database::open(&hk_roots.data.join("sc-watch.db")).ok()
            } else {
                None
            };
            run_now(&policy, &hk_roots.data, db.or(own.as_ref()), now, true)
        }),
        stop,
    };
    let mut session = Session::new(opts, parts);
    session.mining = mining;
    session.tracking = tracking;
    // Startup is the right moment for retention: last session's frames
    // have had their chance to be looked at.
    if cur
        .get("housekeeping_on_start")
        .and_then(Value::as_bool)
        .unwrap_or(true)
    {
        session.housekeep(true);
    }
    Ok(session)
}

#[allow(clippy::too_many_arguments)]
pub fn banner(
    args: &Args,
    binds: &[(String, scw_input::Binding)],
    roots: &Roots,
    log_path: &Path,
    dbg: &DebugLog,
    cur: &Map<String, Value>,
    arg_map: &Map<String, Value>,
    capture: &str,
    hdr: Option<&HdrState>,
    key_mode: bool,
    ocr_loaded: bool,
    sticks: Option<String>,
) {
    let rule = "=".repeat(62);
    let iris = args.reader != "ocr";
    let label = |m: &str| binds.iter().find(|(k, _)| k == m).map(|(_, b)| b.label());
    println!("{rule}");
    println!("  sc-watch");
    if key_mode {
        println!(
            "  trigger: {} pressed, then read after {:.1}s",
            label("full").unwrap_or_default(),
            args.ping_delay
        );
        if let Some(l) = label("focus") {
            println!("  focused: {l} reads the centre {} only", args.focus_size);
        }
        if let Some(l) = label("dual") {
            println!("  dual:    {l} reads the whole screen and the centre");
        }
        // Said to who chose such a key: it used to do a plain read.
        for (what, key, default) in [
            ("focused read", &args.focus_key, "9"),
            ("wide + centre", &args.dual_key, "off"),
        ] {
            if iris && key != default && key != "off" {
                println!(
                    "  {what} key {key}: not used with the IRIS reader - the read key reads \
                     everything"
                );
            }
        }
        if let Some(l) = label("chat") {
            if ocr_loaded {
                println!("  chat:    {l} lists who is talking");
            } else {
                println!("  chat:    {l} - the OCR models would not load, so chat cannot be read");
            }
        }
    } else {
        println!("  trigger: continuous, {:.0} Hz", args.hz);
        if let (Some(l), false) = (label("chat"), args.replay.is_some()) {
            if ocr_loaded {
                println!("  chat:    {l} lists who is talking (with the auto trigger too)");
            } else {
                println!("  chat:    {l} - the OCR models would not load, so chat cannot be read");
            }
        }
    }
    println!(
        "  {}-frame bursts, {:.0}s repeat cooldown",
        args.burst, args.cooldown
    );
    let shown = std::fs::canonicalize(log_path).unwrap_or_else(|_| log_path.to_path_buf());
    println!("  logging to {}", plain(&shown).display());
    println!("  your data {}", roots.data.display());
    if let Some(old) = roots.unused_old_data(&env) {
        println!("  ! an older sc-watch's data is at {}", old.display());
        println!("    and this copy is NOT using it. To bring it over: close both");
        println!(
            "    windows, copy what is in that folder into {},",
            roots.data.display()
        );
        println!("    and start again (README: Upgrading).");
    }
    if iris {
        println!(
            "  reading with {}{}",
            if iris_version(cur) == "2.1" {
                "IRIS 2.1's letter model".to_string()
            } else {
                format!(
                    "IRIS 2.2's finder and reader ({})",
                    scw_vision::pixel::PixelModels::arithmetic()
                )
            },
            if ocr_loaded {
                "; chat with ch_PP-OCRv3"
            } else {
                ""
            }
        );
        println!(
            "  full reads: IRIS's finder and reader (scan area {}), OCR never (reader iris)",
            args.scan_area
        );
    } else {
        println!("  reading with ch_PP-OCRv3 (bundled, 6625-class) - the legacy OCR reader");
    }
    if iris && !key_mode {
        println!(
            "  always on: IRIS's scan on every frame (scan area {}) notices new contacts",
            args.auto_scan_area
        );
    }
    if args.debug {
        println!("  DEBUG: saving every frame to debug_bursts/ (~4.7 MB each)");
    }
    if let Some(h) = hdr {
        if let Some(by) = &h.converted_by {
            if h.on {
                println!(
                    "  HDR: {by} has HDR on for {} (SDR brightness {:.0} nits) and converts the",
                    h.device, h.sdr_white_nits
                );
                println!(
                    "    shared screen to SDR itself before sc-watch sees it - nothing to set here."
                );
                println!("    Keep Star Citizen's own HDR option off: it makes HUD text bloom.");
            }
        } else if h.capturing {
            println!(
                "  HDR capture: Windows HDR is on for {} - reading the HDR picture and",
                h.device
            );
            println!(
                "    converting it (SDR white {:.0} nits), so nothing is blown out. Keep Star",
                h.sdr_white_nits
            );
            println!(
                "    Citizen's own HDR option off: it makes HUD text bloom (NVIDIA RTX HDR does not)."
            );
        } else if h.on {
            for line in [
                format!(
                    "  ! Windows HDR is ON for {} - the screen sc-watch captures.",
                    h.device
                ),
                "    With HDR on, the copy of the screen Windows hands to capture tools".into(),
                "    treats 80 nits as white, so most of the picture arrives blown out".into(),
                "    and labels on anything bright are missed. Turn HDR off for this".into(),
                "    display while sc-watch runs: Windows Settings > System > Display >".into(),
                "    Use HDR. Star Citizen's own HDR option should be off as well - it".into(),
                "    makes HUD text bloom.".into(),
            ] {
                println!("{line}");
            }
            if args.hdr_capture == "off" {
                println!("    Or set Settings > Capture > HDR capture to 'auto'.");
            }
        }
    }

    let mut environment: Vec<(String, String)> = vec![
        (
            "sc-watch".into(),
            format!("{} (Rust)", env!("CARGO_PKG_VERSION")),
        ),
        (
            "platform".into(),
            format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        ),
        ("api key".into(), api_key_state(roots)),
        ("mode".into(), roots.mode.as_str().into()),
        ("program".into(), roots.program.display().to_string()),
        ("your data".into(), roots.data.display().to_string()),
        (
            "ocr backend".into(),
            if ocr_loaded {
                "ch_PP-OCRv3 (bundled, 6625-class), rten".into()
            } else {
                "not loaded".into()
            },
        ),
        (
            "reader".into(),
            if iris {
                format!(
                    "iris {}, scan area {}, ocr fallback off, focused reads off",
                    iris_version(cur),
                    args.scan_area
                )
            } else {
                "ocr".into()
            },
        ),
        ("monitor".into(), args.monitor.to_string()),
        ("capture hz".into(), format!("{}", args.hz)),
        (
            "trigger".into(),
            if key_mode { "key" } else { "auto" }.into(),
        ),
        (
            "bindings".into(),
            if key_mode {
                config::waiting_label(binds)
            } else {
                match (label("chat"), args.replay.is_some()) {
                    (Some(l), false) => format!("chat {l} (auto trigger)"),
                    _ => "n/a".into(),
                }
            },
        ),
        (
            if cfg!(windows) {
                "windows hdr"
            } else {
                "desktop hdr"
            }
            .into(),
            match (args.replay.is_some(), hdr) {
                (true, _) => "n/a (replay)".into(),
                (false, None) => "unknown".into(),
                (false, Some(h)) => match (&h.converted_by, h.on) {
                    (None, true) => format!("ON, SDR white {:.0} nits", h.sdr_white_nits),
                    (None, false) => "off".into(),
                    (Some(by), true) => format!(
                        "ON in {by} for {}, SDR brightness {:.0} nits (converted by {by})",
                        h.device, h.sdr_white_nits
                    ),
                    (Some(by), false) => format!("off in {by} for {}", h.device),
                },
            },
        ),
        ("capture".into(), capture.to_string()),
    ];
    if let Some(old) = roots.unused_old_data(&env) {
        environment.push(("NOT USED".into(), old.display().to_string()));
    }
    if let Some(s) = sticks {
        environment.push(("joysticks".into(), s));
    }
    let overrides: Vec<(String, Value)> = arg_map
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    dbg.header(&environment, cur, &overrides);
    if let Some(h) = hdr.filter(|h| h.on) {
        match &h.converted_by {
            None => dbg.event(
                "windows_hdr_on",
                &[
                    ("display", json!(h.device)),
                    ("sdr_white_nits", json!(h.sdr_white_nits.round())),
                ],
            ),
            Some(by) => dbg.event(
                "desktop_hdr_on",
                &[
                    ("desktop", json!(by)),
                    ("output", json!(h.device)),
                    ("sdr_brightness_nits", json!(h.sdr_white_nits.round())),
                ],
            ),
        }
    }
    if let Some(p) = &dbg.path
        && let Some(name) = p.file_name()
    {
        println!("  log: {} in debug_bursts/", name.to_string_lossy());
    }
    println!("  Ctrl+C to stop");
    println!("{rule}");
}

/// A canonical Windows path without its \\?\ prefix.
pub fn plain(p: &Path) -> PathBuf {
    let s = p.display().to_string();
    PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
}
