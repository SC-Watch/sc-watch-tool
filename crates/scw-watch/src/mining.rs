//! The mining overlay in the watcher (PORT.md, "The mining overlay"):
//! IRIS 2.4's mining tracker (scw_vision::signal - ScanWorker's search and
//! MiningWorker) given a turn when the session is idle or has a frame,
//! reading only the part of the screen it asks for - its tracking boundary
//! a few times a second while nothing is locked, a window round the box at
//! the tracking rate once it is (IRIS's CPU usage: how often the box is
//! followed, and how often its number is read) - and its label drawn under
//! the box, tilted
//! as the HUD tilts it (OverlayPainter.MiningSprite and
//! BracketRenderer.PresentLabel), in a click-through window (scw_overlay);
//! or, where there is no window yet, said in the console.
//!
//! Off unless the setting `mining` is on; `mining_key` pauses and resumes
//! it. The table is IRIS's and the rocks of Nyx I, written to the data folder
//! as mining.txt the first time so it can be edited, and read again when it
//! changes. While SC Watch MFD asks, the mining HUD's results are read for it
//! too ([`crate::rock`]). The
//! game's field of view, which tilts the HUD, is read from its
//! attributes.xml as IRIS reads it ([`crate::gamefov`]).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use scw_store::board::Board;
use scw_vision::mining::table::{EMBEDDED_TEXT, IRIS_TEXT, MiningTable};
use scw_vision::signal::tracker::MiningEvent;
use scw_vision::signal::warp::{self, LabelSnap, LabelSprite};
use scw_vision::signal::{
    BoxCorners, CpuUsage, MiningBoundary, MiningLabel, MiningModels, MiningSettings, MiningTracker,
};
use scw_vision::{Image, Rect};

use crate::gamefov::GameFov;
use crate::rock::{Read, RockWatch};
use crate::share::{Scan, Share};
use crate::sinks::Console;

/// A table file larger than this is not read (IRIS's limit).
const TABLE_MAX_BYTES: u64 = 1024 * 1024;

/// IRIS 2.4's mining networks (models/iris-2.4, GPL-3.0), built in: MS1
/// finds the signals' map pins and where their numbers end, MN1 reads the
/// numbers.
const FINDER: &[u8] = include_bytes!("../../../models/iris-2.4/finder-MS1.bin");
const FINDER_CALIBRATION: &str = include_str!("../../../models/iris-2.4/finder-MS1-calib.json");
const READER: &[u8] = include_bytes!("../../../models/iris-2.4/reader-MN1.bin");
const READER_CALIBRATION: &str = include_str!("../../../models/iris-2.4/reader-MN1-calib.json");

/// The networks built in.
pub fn models() -> Result<MiningModels, String> {
    MiningModels::load(FINDER, FINDER_CALIBRATION, READER, READER_CALIBRATION)
        .map_err(|e| format!("the mining networks would not load: {e:?}"))
}

/// How often the tracking boundary is searched while nothing is locked
/// (IRIS's ScanWorker looks 6 to 8 times a second).
pub const SEARCH_HZ: f64 = 8.0;

/// After a grab with no new frame, the next try this soon (seconds).
const RETRY_S: f64 = 0.003;

/// Where the label is shown.
pub trait MiningView: Send {
    /// Shows the label under the box, or nothing.
    fn show(&mut self, shown: Option<(&MiningLabel, &BoxCorners)>);
    /// The captured screen's size, once known (which monitor to draw on,
    /// and the label's bounds).
    fn screen(&mut self, _w: i32, _h: i32) {}
    /// Where the label is drawn on the screen, when the screen capture sees
    /// it (to be left out of what is read).
    fn seen_rect(&self) -> Option<Rect> {
        None
    }
    /// For the banner.
    fn describe(&self) -> String;
}

/// What the window is to do with a frame's label.
#[derive(Debug, PartialEq)]
pub enum Present {
    /// Keep what it shows.
    Same,
    Hide,
    Show(scw_overlay::Drawn),
}

/// The label drawn as IRIS's overlay draws it (OverlayPainter.MiningSprite
/// and BracketRenderer.PresentLabel), for a window over a screen.
pub struct Presenter {
    painter: scw_overlay::Painter,
    settings: MiningSettings,
    /// The label's letters over the HUD's digits (IRIS's label zoom).
    zoom: f64,
    screen: (i32, i32),
    snap: LabelSnap,
    /// The sprite and what it was drawn from.
    sprite: Option<(MiningLabel, LabelSprite)>,
    /// What the window shows.
    presented: Option<scw_overlay::Drawn>,
    /// Where on the screen.
    pub drawn: Option<Rect>,
}

impl Presenter {
    pub fn new(painter: scw_overlay::Painter, zoom: f64) -> Self {
        let settings = MiningSettings::default();
        Self {
            painter,
            snap: LabelSnap::new(&settings),
            settings,
            zoom,
            screen: (0, 0),
            sprite: None,
            presented: None,
            drawn: None,
        }
    }

    /// OverlayPainter.MiningSprite, drawn again only when the label is.
    fn sprite(&mut self, label: &MiningLabel) -> Option<LabelSprite> {
        if self.sprite.as_ref().map(|(l, _)| l) != Some(label) {
            let flat = scw_overlay::Label {
                text: label.text.clone(),
                digit_height: label.digit_height,
                text_bgr: [
                    label.text_colour.b,
                    label.text_colour.g,
                    label.text_colour.r,
                ],
                back_bgr: [
                    label.back_colour.b,
                    label.back_colour.g,
                    label.back_colour.r,
                ],
            };
            self.sprite = self.painter.sprite(&flat, self.zoom).map(|s| {
                (
                    label.clone(),
                    LabelSprite {
                        bgra: s.bgra,
                        width: s.width,
                        height: s.height,
                        digit_px: s.digit_px,
                        zoom: s.zoom,
                    },
                )
            });
        }
        self.sprite.as_ref().map(|(_, s)| s.clone())
    }

    fn hide(&mut self) -> Present {
        let was = self.presented.is_some() || self.drawn.is_some();
        self.presented = None;
        self.drawn = None;
        self.snap.reset();
        if was { Present::Hide } else { Present::Same }
    }

    /// The label under the box, or nothing.
    pub fn frame(&mut self, shown: Option<(&MiningLabel, &BoxCorners)>) -> Present {
        match shown {
            Some((label, b)) if self.screen.0 > 0 && self.screen.1 > 0 => self.present(label, b),
            _ => self.hide(),
        }
    }

    /// BracketRenderer.PresentLabel: the sprite's quad under the box, on
    /// IRIS's half-pixel grid; the pixels it covers, a pixel round, warped
    /// for the window - unless they are what it shows already (the quad
    /// moved less than the grid's hold).
    fn present(&mut self, label: &MiningLabel, b: &BoxCorners) -> Present {
        let (sw, sh) = self.screen;
        let Some(sprite) = self.sprite(label) else {
            return self.hide();
        };
        let Some(quad) = warp::place(b, &sprite, &self.settings, false) else {
            return self.hide();
        };
        let snapped = self.snap.snapped(&quad);
        let e = snapped.bounds();
        let left = (e.x - 1.0).max(0.0);
        let top = (e.y - 1.0).max(0.0);
        let right = (e.x + e.w + 1.0).min(sw as f64);
        let bottom = (e.y + e.h + 1.0).min(sh as f64);
        if !(right > left && bottom > top) {
            return self.hide();
        }
        let (w, h) = ((right - left) as usize, (bottom - top) as usize);
        let mut bgra = vec![0u8; w * h * 4];
        warp::draw(&mut bgra, w * 4, w, h, left, top, &sprite, &snapped);
        let (x, y) = (left.round() as i32, top.round() as i32);
        let drawn = scw_overlay::Drawn {
            x,
            y,
            width: w,
            height: h,
            bgra,
        };
        if self.presented.as_ref() == Some(&drawn) {
            return Present::Same;
        }
        self.presented = Some(drawn.clone());
        self.drawn = Some(Rect::new(x, y, w as i32, h as i32));
        Present::Show(drawn)
    }
}

/// The overlay window.
pub struct WindowView {
    presenter: Presenter,
    window: scw_overlay::OverlayWindow,
    /// The screen capture sees the window.
    seen: bool,
}

/// The overlay window over a monitor at `origin` on the desktop, the
/// label's letters `zoom` times the signal's digit height.
pub fn window_view(origin: (i32, i32), zoom: f64) -> Result<WindowView, String> {
    let painter = scw_overlay::Painter::system()?;
    let window = scw_overlay::OverlayWindow::open(origin.0, origin.1)?;
    Ok(WindowView {
        seen: !window.left_out_of_capture(),
        presenter: Presenter::new(painter, zoom),
        window,
    })
}

impl MiningView for WindowView {
    fn show(&mut self, shown: Option<(&MiningLabel, &BoxCorners)>) {
        match self.presenter.frame(shown) {
            Present::Same => {}
            Present::Hide => self.window.show(None),
            Present::Show(d) => self.window.show(Some(d)),
        }
    }

    fn screen(&mut self, w: i32, h: i32) {
        self.presenter.screen = (w, h);
        self.window.set_screen(w.max(0) as u32, h.max(0) as u32);
    }

    fn seen_rect(&self) -> Option<Rect> {
        if self.seen {
            self.presenter.drawn
        } else {
            None
        }
    }

    fn describe(&self) -> String {
        format!(
            "a window over the game ({}), letters at {:.0}% of the signal's (font {})",
            self.window.kind(),
            self.presenter.zoom * 100.0,
            self.presenter.painter.font_path.display()
        )
    }
}

/// No window: each new label said in the console.
pub struct ConsoleView {
    console: Arc<dyn Console>,
    last: Option<String>,
}

impl ConsoleView {
    pub fn new(console: Arc<dyn Console>) -> Self {
        Self {
            console,
            last: None,
        }
    }
}

impl MiningView for ConsoleView {
    fn show(&mut self, shown: Option<(&MiningLabel, &BoxCorners)>) {
        let text = shown.map(|(l, _)| l.text.clone());
        if text != self.last
            && let Some(t) = &text
        {
            self.console.say(&format!("  mining: {t}"));
        }
        self.last = text;
    }

    fn describe(&self) -> String {
        "this console (no overlay window on this system yet)".into()
    }
}

/// The label up, and where.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    label: MiningLabel,
    at: BoxCorners,
}

/// The overlay while a session runs.
pub struct MiningRun {
    pub tracker: MiningTracker,
    view: Box<dyn MiningView>,
    /// Not paused by its key.
    pub active: bool,
    next_at: f64,
    /// When the grabs began to find no new frame.
    missed_since: Option<f64>,
    /// The captured screen's size, once known.
    pub size: Option<(i32, i32)>,
    table_path: PathBuf,
    /// The table file's time when last read; Some(None) when it was missing.
    table_stamp: Option<Option<SystemTime>>,
    table_checked: f64,
    shown: Option<Shown>,
    /// The screen size the view was told.
    told_screen: Option<(i32, i32)>,
    /// When the tracker last had a label (ms).
    label_seen_ms: f64,
    /// How long a label stays after the tracker lost it (ms).
    pub hold_ms: f64,
    /// Where the label was drawn for the last two frames (left out of the
    /// next crop when the capture sees the window).
    masks: [Option<Rect>; 2],
    /// The game's field of view, when it is looked for.
    fov: Option<GameFov>,
    /// The pause key, for the banner; None without one.
    pub key: Option<String>,
    /// Where the page in the same process reads what it is doing.
    board: Option<Arc<Board>>,
    /// Where other programs read the number (SC Watch MFD).
    share: Option<Share>,
    /// The rock itself and the laser on it, read when they ask for it.
    rock: RockWatch,
}

impl MiningRun {
    /// With the table built in, written to `table_path` first when there is
    /// no file there to edit, or IRIS's that nobody edited.
    pub fn new(
        view: Box<dyn MiningView>,
        models: &MiningModels,
        table_path: PathBuf,
        key: Option<String>,
    ) -> Self {
        let untouched = || {
            std::fs::read_to_string(&table_path)
                .is_ok_and(|text| text.replace("\r\n", "\n") == IRIS_TEXT)
        };
        if !table_path.exists() || untouched() {
            if let Some(dir) = table_path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&table_path, EMBEDDED_TEXT);
        }
        Self {
            tracker: MiningTracker::new(MiningSettings::default(), models, MiningTable::embedded()),
            view,
            active: true,
            next_at: f64::NEG_INFINITY,
            missed_since: None,
            size: None,
            table_path,
            table_stamp: None,
            table_checked: f64::NEG_INFINITY,
            shown: None,
            told_screen: None,
            label_seen_ms: f64::NEG_INFINITY,
            hold_ms: 10_000.0,
            masks: [None, None],
            fov: None,
            key,
            board: None,
            share: None,
            rock: RockWatch::new(None),
        }
    }

    pub fn describe(&self) -> String {
        self.view.describe()
    }

    /// IRIS's CPU usage: how often a locked signal is looked at (and so
    /// grabbed) and read.
    pub fn set_cpu(&mut self, usage: CpuUsage) {
        let s = self.tracker.settings();
        let (track, read) = (s.track_max_hz(usage), s.read_max_hz(usage));
        self.tracker.track_max_hz = track;
        self.tracker.read_hz = read;
    }

    /// Tells other programs the number from now on ([`crate::share`]), and
    /// what the HUD says of the rock when they ask for it.
    pub fn set_share(&mut self, share: Option<Share>) {
        self.rock = RockWatch::new(share.as_ref().map(Share::ask));
        self.share = share;
    }

    /// Looks whether the rock is asked for, and takes what was read of it; a
    /// line to say when there is one.
    pub fn poll_rock(&mut self, now: f64) -> Option<String> {
        if !self.active {
            return None;
        }
        self.rock.poll(now).map(|m| format!("mining: {m}"))
    }

    /// The part of a `width` x `height` screen to read the rock in now, when
    /// it is asked for and time to.
    pub fn wanted_rock(&self, now: f64, width: i32, height: i32) -> Option<(Read, Rect)> {
        if !self.active {
            return None;
        }
        self.rock.wanted(now, width, height)
    }

    /// That part, of a screen `height` lines tall: read beside the rest, on a
    /// thread of its own.
    pub fn feed_rock(&mut self, read: Read, part: Image<u8>, region: Rect, height: i32) {
        self.rock.feed(read, part, region, height);
    }

    /// The number of the signal locked, once it is read for sure (one that
    /// is not in the table takes a few more reads).
    fn tell(&mut self) {
        if let Some(s) = &mut self.share {
            let asked = self.rock.asked();
            s.tell(&Scan {
                signal: self.tracker.locked().and_then(|l| l.value),
                asked,
                rock: self.rock.rock().filter(|_| asked).cloned(),
                gear: self.rock.gear().filter(|_| asked).cloned(),
            });
        }
    }

    /// The tracking boundary (IRIS's mining_boundary_*_px).
    pub fn set_boundary(&mut self, b: MiningBoundary) {
        self.tracker.boundary = Some(b.fit());
    }

    /// The game's field of view: `setting` "auto" (read from the game) or
    /// degrees, `folder` the game's folder or empty to find it. Its line
    /// for the banner.
    pub fn set_fov(&mut self, setting: &str, folder: &str) -> String {
        let fov = GameFov::new(setting, folder);
        let line = fov.describe();
        self.tracker.game_fov_degrees = fov.degrees.unwrap_or(f64::NAN);
        self.fov = Some(fov);
        line
    }

    /// The field of view read again when the game's file changed (it looks
    /// every few seconds); a line to say when it did.
    pub fn poll_fov(&mut self, now: f64) -> Option<String> {
        let fov = self.fov.as_mut()?;
        let msg = fov.poll(now);
        self.tracker.game_fov_degrees = fov.degrees.unwrap_or(f64::NAN);
        msg.map(|m| format!("mining: {m}"))
    }

    /// Says what it is doing on `board` from now on (the page in the same
    /// process); with the hold set first, as the page shows it.
    pub fn set_board(&mut self, board: Option<Arc<Board>>) {
        self.board = board;
        self.publish();
    }

    /// What the page shows (`stats.mining`): `state` is paused, looking (no
    /// signal locked), reading (a signal locked, nothing in the table for
    /// it - a mix of rocks, or not read for sure yet) or showing; `label`
    /// the text over the game; `held` when the game dropped its number and
    /// the label is kept for the hold.
    pub fn page_state(&self) -> serde_json::Value {
        let held = self.shown.is_some() && self.tracker.label().is_none();
        let state = if !self.active {
            "paused"
        } else if self.shown.is_some() {
            "showing"
        } else if self.tracker.locked().is_some() {
            "reading"
        } else {
            "looking"
        };
        serde_json::json!({
            "state": state,
            "label": self.shown.as_ref().map(|s| s.label.text.clone()),
            "held": held,
            "key": self.key,
            "hold_s": self.hold_ms / 1000.0,
        })
    }

    /// Tells the board; an unchanged state wakes no one.
    fn publish(&self) {
        if let Some(b) = &self.board {
            b.set(Some(self.page_state()));
        }
    }

    /// The idle line's part.
    pub fn status(&self) -> String {
        if !self.active {
            "mining paused".into()
        } else if let Some(s) = &self.shown {
            format!("mining: {}", s.label.text)
        } else if self.tracker.locked().is_some() {
            "mining: reading".into()
        } else {
            "mining: looking".into()
        }
    }

    /// Time for a grab (monotonic seconds)?
    pub fn due(&self, now: f64) -> bool {
        self.active && now >= self.next_at
    }

    /// When the next grab is due.
    pub fn next_at(&self) -> f64 {
        self.next_at
    }

    /// The time between grabs: the search's while nothing is locked, the
    /// tracking rate's once something is (IRIS's mining worker ticks at
    /// TrackMaxHz, at least LockHz; 0: every new frame).
    fn interval(&self) -> f64 {
        let track = self.tracker.track_max_hz;
        if self.tracker.locked().is_none() {
            1.0 / SEARCH_HZ
        } else if track > 0.0 {
            1.0 / track.max(self.tracker.settings().lock_hz)
        } else {
            0.0
        }
    }

    /// The next grab, after one at `now` that had a frame.
    pub fn schedule(&mut self, now: f64) {
        self.missed_since = None;
        self.next_at = now + self.interval();
    }

    /// The grab at `now` had no new frame: tried again soon for an
    /// interval, and after that - a screen that has stopped changing - at
    /// the usual rate.
    pub fn retry(&mut self, now: f64) {
        let since = *self.missed_since.get_or_insert(now);
        let interval = self.interval().max(RETRY_S);
        self.next_at = now
            + if now - since < interval {
                RETRY_S
            } else {
                interval
            };
        self.tell();
    }

    /// The key was pressed: paused or carrying on; true when now on. A
    /// pause forgets the lock and takes the label down.
    pub fn toggle(&mut self) -> bool {
        self.active = !self.active;
        if !self.active {
            self.tracker.reset();
            self.rock.forget();
            self.set_shown(None);
        }
        if !self.active
            && let Some(s) = &mut self.share
        {
            s.quiet();
        }
        self.publish();
        self.active
    }

    /// The table file read again when it changed (checked once a second,
    /// as IRIS's MiningTableSource); a line to say when it was.
    pub fn reload_table(&mut self, now: f64) -> Option<String> {
        if now - self.table_checked < 1.0 {
            return None;
        }
        self.table_checked = now;
        let meta = std::fs::metadata(&self.table_path).ok();
        let stamp = meta.as_ref().and_then(|m| m.modified().ok());
        if self.table_stamp == Some(stamp) {
            return None;
        }
        self.table_stamp = Some(stamp);
        let Some(meta) = meta else {
            self.tracker.set_table(MiningTable::embedded());
            return Some("mining: no mining.txt - using the table built in".into());
        };
        if meta.len() > TABLE_MAX_BYTES {
            return Some(format!(
                "mining: mining.txt is larger than {} MB and was not read; the table before it stays",
                TABLE_MAX_BYTES / (1024 * 1024)
            ));
        }
        match std::fs::read_to_string(&self.table_path) {
            Ok(text) => {
                let table = MiningTable::parse(&text);
                let n = table.resources.len();
                let msg = if table.errors.is_empty() {
                    format!("mining: using mining.txt ({n} resources)")
                } else {
                    format!(
                        "mining: using mining.txt ({n} resources); lines left out: {}",
                        table
                            .errors
                            .iter()
                            .take(5)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                };
                let outdated = MiningTable::is_outdated(Some(&text));
                self.tracker.set_table(table);
                Some(if outdated {
                    format!("{msg} - older than the table built in: delete it to get the new one")
                } else {
                    msg
                })
            }
            Err(e) => {
                self.table_stamp = None;
                Some(format!(
                    "mining: mining.txt could not be read ({e}); the table before it stays"
                ))
            }
        }
    }

    /// The part of a `width` x `height` screen to grab at `now_ms`: the
    /// tracking boundary, or once locked MiningWorker.Prepare's window
    /// round where the box is led on to now (the frame grabbed is the
    /// newest).
    pub fn wanted(&self, width: i32, height: i32, now_ms: f64) -> Rect {
        self.tracker.wanted(width, height, now_ms, 0.0)
    }

    /// One crop read, taken at `now_ms`. The event, and the label's new
    /// text when the text shown changed (Some(None): taken down).
    pub fn feed(
        &mut self,
        crop: &mut Image<u8>,
        region: Rect,
        width: i32,
        height: i32,
        now_ms: f64,
    ) -> (MiningEvent, Option<Option<String>>) {
        if self.told_screen != Some((width, height)) {
            self.view.screen(width, height);
            self.told_screen = Some((width, height));
        }
        for m in self.masks.iter().flatten() {
            mask(crop, region, *m);
        }
        let event = self
            .tracker
            .feed(crop, region, width, height, now_ms, now_ms);
        let text = self.present(now_ms);
        self.tell();
        self.publish();
        (event, text)
    }

    /// The label at `now_ms`: the tracker's, under where its box is drawn
    /// now; else the last one, for the hold (setting mining_label_hold; not
    /// IRIS, whose label goes with its number) - under the box while it is
    /// still followed, where it was once it has gone. Some(text) when the
    /// text shown changed.
    fn present(&mut self, now_ms: f64) -> Option<Option<String>> {
        let at = self.tracker.box_at(now_ms);
        let shown = match (self.tracker.label(), at) {
            (Some(label), Some(at)) => {
                self.label_seen_ms = now_ms;
                Some(Shown { label, at })
            }
            _ if now_ms - self.label_seen_ms < self.hold_ms => self.shown.clone().map(|s| Shown {
                at: at.unwrap_or(s.at),
                ..s
            }),
            _ => None,
        };
        let text_changed =
            shown.as_ref().map(|s| &s.label.text) != self.shown.as_ref().map(|s| &s.label.text);
        let text = text_changed.then(|| shown.as_ref().map(|s| s.label.text.clone()));
        self.set_shown(shown);
        text
    }

    fn set_shown(&mut self, shown: Option<Shown>) {
        self.view.show(shown.as_ref().map(|s| (&s.label, &s.at)));
        self.masks = [self.view.seen_rect(), self.masks[0]];
        self.shown = shown;
    }
}

impl Drop for MiningRun {
    fn drop(&mut self) {
        self.view.show(None);
        // Off, or the session ended: the page shows nothing for it.
        if let Some(b) = &self.board {
            b.set(None);
        }
    }
}

/// The part of `crop` (taken from `region` of the screen) under `drawn`,
/// filled down from the row just above it: the label, where the screen
/// capture sees it, left out of what is read.
fn mask(crop: &mut Image<u8>, region: Rect, drawn: Rect) {
    let x0 = (drawn.x - region.x).max(0);
    let y0 = (drawn.y - region.y).max(0);
    let x1 = (drawn.x + drawn.w - region.x).min(crop.width as i32);
    let y1 = (drawn.y + drawn.h - region.y).min(crop.height as i32);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let c = crop.channels;
    let stride = crop.width * c;
    let (from, to) = (x0 as usize * c, x1 as usize * c);
    let above = (y0 - 1).max(0) as usize;
    let fill = crop.data[above * stride + from..above * stride + to].to_vec();
    for y in (y0 as usize).max(above + 1)..y1 as usize {
        crop.data[y * stride + from..y * stride + to].copy_from_slice(&fill);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    /// Remembers what it was told to show.
    struct Seen(Arc<Mutex<Vec<Option<String>>>>);

    impl MiningView for Seen {
        fn show(&mut self, shown: Option<(&MiningLabel, &BoxCorners)>) {
            self.0
                .lock()
                .unwrap()
                .push(shown.map(|(l, _)| l.text.clone()));
        }
        fn describe(&self) -> String {
            "seen".into()
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("scw-mining-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn run(name: &str, seen: &Arc<Mutex<Vec<Option<String>>>>) -> (MiningRun, PathBuf) {
        let d = dir(name);
        let models = models().unwrap();
        let run = MiningRun::new(
            Box::new(Seen(seen.clone())),
            &models,
            d.join("mining.txt"),
            Some("f8".into()),
        );
        (run, d)
    }

    #[test]
    fn the_page_is_told_what_it_does() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (mut run, dir) = run("board", &seen);
        let board = Arc::new(Board::new(None));
        let state = || {
            board
                .get()
                .1
                .map(|v| (v["state"].clone(), v["key"].clone(), v["hold_s"].clone()))
        };
        run.hold_ms = 4_000.0;
        assert_eq!(
            board.get(),
            (0, None),
            "nothing before it is given the board"
        );
        run.set_board(Some(board.clone()));
        assert_eq!(state(), Some((json!("looking"), json!("f8"), json!(4.0))));
        assert!(!run.toggle());
        assert_eq!(state(), Some((json!("paused"), json!("f8"), json!(4.0))));
        assert!(run.toggle());
        assert_eq!(state(), Some((json!("looking"), json!("f8"), json!(4.0))));
        assert_eq!(board.get().1.unwrap()["label"], json!(null));
        drop(run);
        assert_eq!(board.get().1, None, "gone when the run ends");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_programs_are_told_what_it_reads_while_it_runs() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (mut run, dir) = run("share", &seen);
        let file = dir.join("scan.json");
        run.set_share(Some(Share::at(file.clone())));
        let r = run.wanted(2560, 1440, 0.0);
        let mut crop = Image::new(r.w as usize, r.h as usize, 3);
        run.feed(&mut crop, r, 2560, 1440, 0.0);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("\"signal\":null"), "{text}");
        run.toggle();
        assert!(!file.exists(), "paused");
        run.toggle();
        run.retry(1.0);
        assert!(file.exists(), "said also while the screen stands still");
        drop(run);
        assert!(!file.exists(), "stopped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rock_is_read_only_while_the_mfd_asks_for_it() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (mut run, dir) = run("rock", &seen);
        let file = dir.join("scan.json");
        run.set_share(Some(Share::at(file.clone())));
        let told = |run: &mut MiningRun, now: f64| {
            run.share.as_mut().unwrap().quiet();
            run.retry(now);
            std::fs::read_to_string(&file).unwrap()
        };
        assert_eq!(run.poll_rock(0.0), None);
        assert_eq!(run.wanted_rock(0.0, 2560, 1440), None);
        assert!(!told(&mut run, 0.0).contains("\"rock\""), "nobody asks");

        let at = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let ask = format!(
            "{{\"format\":1,\"program\":\"SC Watch MFD\",\"wants\":[\"rock\"],\"at\":{at}}}"
        );
        std::fs::write(dir.join("ask.json"), ask).unwrap();
        let said = run.poll_rock(1.0).unwrap();
        assert!(said.starts_with("mining: SC Watch MFD runs"), "{said}");
        assert!(told(&mut run, 1.0).contains("\"rock\":null"));
        // The right half of the HUD first; the reader has nothing to find.
        let (read, r) = run.wanted_rock(1.0, 2560, 1440).unwrap();
        assert!(r.x > 640 && r.w >= 1280, "{r:?}");
        run.feed_rock(read, Image::new(r.w as usize, r.h as usize, 3), r, 1440);
        assert_eq!(run.wanted_rock(1.0, 2560, 1440), None, "it is being read");

        run.toggle();
        assert_eq!(run.poll_rock(5.0), None, "paused");
        assert_eq!(run.wanted_rock(5.0, 2560, 1440), None);
        assert!(!file.exists());
        run.toggle();
        std::fs::remove_file(dir.join("ask.json")).unwrap();
        assert!(run.poll_rock(6.0).unwrap().ends_with("only the label"));
        assert!(!told(&mut run, 6.0).contains("\"rock\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_older_table_is_replaced_unless_someone_edited_it() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let d = dir("older");
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("mining.txt");
        let models = models().unwrap();
        let start = |text: &str| {
            std::fs::write(&path, text).unwrap();
            let view = Box::new(Seen(seen.clone()));
            let mut run = MiningRun::new(view, &models, path.clone(), None);
            let said = run.reload_table(0.0).unwrap();
            (std::fs::read_to_string(&path).unwrap(), said)
        };
        let (text, said) = start(IRIS_TEXT);
        assert_eq!(text, EMBEDDED_TEXT);
        assert_eq!(said, "mining: using mining.txt (43 resources)");
        let edited = format!("{IRIS_TEXT}1,234/Mine/1\n");
        let (text, said) = start(&edited);
        assert_eq!(text, edited);
        assert!(said.contains("older than the table built in"), "{said}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn it_searches_the_boundary_and_retries_for_a_new_frame() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (mut run, dir) = run("pace", &seen);
        assert!(run.due(0.0));
        assert!(!run.toggle());
        assert!(!run.due(100.0), "nothing is read while paused");
        assert_eq!(*seen.lock().unwrap(), vec![None], "taken down");
        assert!(run.toggle());
        run.schedule(1.0);
        assert!(
            !run.due(1.1) && run.due(1.125),
            "8 searches a second while nothing is locked"
        );
        run.retry(1.126);
        assert!(run.due(1.13), "no new frame: tried again soon");
        run.retry(1.26);
        assert!(!run.due(1.3), "a still screen: at the usual rate");
        // IRIS's boundary on a blank 1440p screen: nothing found, nothing
        // shown.
        let r = run.wanted(2560, 1440, 0.0);
        assert_eq!(r, Rect::new(1060, 400, 440, 200));
        let mut crop = Image::new(r.w as usize, r.h as usize, 3);
        let (event, label) = run.feed(&mut crop, r, 2560, 1440, 0.0);
        assert!(matches!(event, MiningEvent::Searching(_)), "{event:?}");
        assert_eq!(label, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_label_is_filled_over_from_the_row_above_it() {
        let mut crop = Image::new(6, 5, 3);
        for (i, v) in crop.data.iter_mut().enumerate() {
            *v = (i / 3) as u8;
        }
        mask(&mut crop, Rect::new(10, 20, 6, 5), Rect::new(12, 22, 2, 9));
        let px = |x: usize, y: usize| crop.data[(y * 6 + x) * 3];
        assert_eq!((px(2, 2), px(3, 4)), (8, 9), "row 1's pixels");
        assert_eq!((px(1, 3), px(4, 3)), (19, 22), "the rest kept");
        assert_eq!(px(2, 1), 8);
    }

    #[test]
    fn the_label_is_drawn_under_the_box_and_held_to_its_grid() {
        // A system font is wanted; without one there is no window either.
        let Ok(painter) = scw_overlay::Painter::system() else {
            return;
        };
        let mut p = Presenter::new(painter, 1.5);
        p.screen = (1920, 1080);
        let label = MiningLabel {
            text: "Quantainium 2x".into(),
            digit_height: 14.0,
            text_colour: scw_vision::signal::Bgr {
                b: 90,
                g: 220,
                r: 240,
            },
            back_colour: scw_vision::signal::Bgr {
                b: 20,
                g: 30,
                r: 40,
            },
        };
        let flat = |x: f64, y: f64| {
            use scw_vision::signal::Point2d;
            BoxCorners::new(
                Point2d::new(x, y),
                Point2d::new(x + 120.0, y),
                Point2d::new(x + 120.0, y + 22.0),
                Point2d::new(x, y + 22.0),
            )
        };
        let b = flat(900.3, 500.2);
        let Present::Show(d) = p.frame(Some((&label, &b))) else {
            panic!("nothing drawn");
        };
        let centre = d.x as f64 + d.width as f64 / 2.0;
        assert!(
            (centre - 960.3).abs() <= 1.0,
            "centred under the box: {centre}"
        );
        assert!(d.y as f64 > 522.2, "below it: {}", d.y);
        assert!(d.bgra.chunks(4).filter(|px| px[3] > 0).count() > d.width * d.height / 2);
        assert_eq!(p.frame(Some((&label, &b))), Present::Same, "unchanged");
        assert_eq!(
            p.frame(Some((&label, &b.offset(0.4, -0.3)))),
            Present::Same,
            "within IRIS's 0.75 px the grid holds"
        );
        assert!(matches!(
            p.frame(Some((&label, &b.offset(3.0, 0.0)))),
            Present::Show(_)
        ));
        assert_eq!(p.frame(None), Present::Hide);
        assert_eq!(p.frame(None), Present::Same, "hidden already");
        let off = flat(5000.0, 5000.0);
        assert_eq!(
            p.frame(Some((&label, &off))),
            Present::Same,
            "off the screen"
        );
    }
}
