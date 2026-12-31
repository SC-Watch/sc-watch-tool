//! What the mining HUD's RESULTS panel says of the rock ([`scw_ocr::panel`]),
//! read for another program: SC Watch MFD works out from it whether the
//! player's lasers break the rock. SC-Watch Mining Overlay has the same module.
//! It is read only while that program asks,
//! with a small file beside the one this program writes ([`crate::share`]):
//!
//!   {"format":1,"program":"SC Watch MFD","wants":["rock"],"at":1798400000000}
//!
//! written again every few seconds, `at` in Unix milliseconds. Without it,
//! or once it is old, nothing here runs, and the reader is not even loaded.
//!
//! The reader has a thread of its own, so the label over the rock does not
//! wait for it. What it reads counts once it has read the same twice.
//!
//! When it wants the "laser" too, it also reads what the HUD says is fitted
//! ([`scw_ocr::gear`]): once a rock is on the panel, and again only a minute later, or with the
//! next rock after the panel was gone, as in another seat.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::time::{SystemTime, UNIX_EPOCH};

use scw_ocr::Ocr;
use scw_ocr::gear::{Fitted, Gear};
use scw_ocr::panel::{Found, Look, PanelReader, Rock};
use scw_vision::{Image, Rect};

/// How old the other program's file may be.
const LATE_MS: i64 = 12_000;
/// Far more than such a file has.
const MOST_BYTES: u64 = 4096;

/// Seconds between looks at that file.
const ASK_S: f64 = 1.0;
/// Between two searches for the panel, one after the other of [`SEARCHES`].
const SEARCH_S: f64 = 2.0;
/// Between two reads until they say the same, and after that.
const READ_S: f64 = 0.4;
const AGAIN_S: f64 = 1.5;
/// And once it has said the same this many times.
const STEADY: u32 = 5;
const STEADY_S: f64 = 3.0;
/// Between two looks at what is fitted at first, and after.
const GEAR_S: f64 = 1.0;
const GEAR_AGAIN_S: f64 = 60.0;
/// So many looks, one after the other, before it is only looked at now and
/// then: one alone may miss a module.
const GEAR_LOOKS: u32 = 4;
/// Without a line that names a laser, or where the HUD says it has none to
/// name: the search goes on slowly after so many.
const GEAR_MISSES: u32 = 4;
const GEAR_LATER_S: f64 = 20.0;
/// Reads without the panel before it is searched for again, and before the
/// rock is gone.
const MISSES: u32 = 3;

/// Whether a search is left of the screen's middle, and how it looks. Most
/// panels are on the right.
const SEARCHES: [(bool, Look); 4] = [
    (false, Look::Quick),
    (false, Look::Thorough),
    (true, Look::Quick),
    (true, Look::Thorough),
];

/// What is read off a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    Rock(Look),
    Gear(Look),
}

/// A picture to read, from `region` of a screen that is `lines` tall.
struct Job {
    img: Image<u8>,
    region: Rect,
    lines: usize,
    read: Read,
}

/// What was found, the panel in the screen's pixels.
#[derive(Debug, PartialEq)]
enum Seen {
    Rock(Option<Found>),
    Gear(Option<Fitted>),
}

type Answer = Result<Seen, String>;

struct Reader {
    jobs: SyncSender<Job>,
    answers: Receiver<Answer>,
}

impl Reader {
    fn start() -> std::io::Result<Self> {
        let (jobs, to_do) = sync_channel::<Job>(1);
        let (done, answers) = sync_channel::<Answer>(1);
        std::thread::Builder::new()
            .name("rock".into())
            .spawn(move || {
                let reader = Ocr::embedded().map(|ocr| PanelReader::new(ocr.with_threads(1)));
                while let Ok(job) = to_do.recv() {
                    let answer = match (&reader, job.read) {
                        (Ok(r), Read::Rock(look)) => {
                            r.read(&job.img, job.lines, look).map(|found| {
                                Seen::Rock(found.map(|mut f| {
                                    f.at.x += job.region.x;
                                    f.at.y += job.region.y;
                                    f
                                }))
                            })
                        }
                        (Ok(r), Read::Gear(look)) => {
                            r.gear(&job.img, job.lines, look).map(Seen::Gear)
                        }
                        (Err(e), _) => Err(e.clone()),
                    };
                    if done.send(answer).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self { jobs, answers })
    }
}

/// The panel's reader while the program runs.
pub struct RockWatch {
    ask: Option<PathBuf>,
    asked: bool,
    /// What is fitted is asked for too.
    asked_gear: bool,
    ask_at: f64,
    reader: Option<Reader>,
    /// A picture is being read.
    busy: bool,
    next_at: f64,
    /// Where the panel is.
    at: Option<Rect>,
    /// Where it was last: with the next rock it is mostly there again.
    last: Option<Rect>,
    /// Searches since it was there.
    searches: usize,
    misses: u32,
    /// Reads in a row that said the same as the one before.
    steady: u32,
    /// The last read, until the next one says the same.
    before: Option<Rock>,
    rock: Option<Rock>,
    /// The same for what is fitted, and how often in a row it wasn't there.
    /// Each with the time of its picture, in Unix milliseconds.
    gear_before: Option<(Gear, i64)>,
    gear: Option<(Gear, i64)>,
    /// Looks in a row that said the same since the panel is there.
    gear_looks: u32,
    /// When the picture was taken that is read now.
    gear_fed: i64,
    gear_misses: u32,
    gear_at: f64,
    /// Said once.
    problem: Option<String>,
}

impl RockWatch {
    /// Watching for `ask`; never asked without a file.
    pub fn new(ask: Option<PathBuf>) -> Self {
        Self {
            ask,
            asked: false,
            asked_gear: false,
            ask_at: f64::NEG_INFINITY,
            reader: None,
            busy: false,
            next_at: f64::NEG_INFINITY,
            at: None,
            last: None,
            searches: 0,
            misses: 0,
            steady: 0,
            before: None,
            rock: None,
            gear_before: None,
            gear: None,
            gear_looks: 0,
            gear_fed: 0,
            gear_misses: 0,
            gear_at: f64::NEG_INFINITY,
            problem: None,
        }
    }

    /// Whether another program wants the rock.
    pub fn asked(&self) -> bool {
        self.asked
    }

    /// The rock on the panel, once it was read twice.
    pub fn rock(&self) -> Option<&Rock> {
        self.rock.as_ref()
    }

    /// What the HUD says is fitted, once it was read twice, and when it said
    /// so first of the two: the player may sit somewhere else since.
    pub fn gear(&self) -> Option<&(Gear, i64)> {
        self.gear.as_ref()
    }

    /// Looks whether it is asked, and takes what was read. Called at every
    /// turn; a line to say when there is one.
    pub fn poll(&mut self, now: f64) -> Option<String> {
        let mut say = None;
        if now - self.ask_at >= ASK_S {
            self.ask_at = now;
            let (asked, gear) = self
                .ask
                .as_deref()
                .map_or((false, false), |f| wanted_by(f, unix_ms()));
            if gear != self.asked_gear {
                self.asked_gear = gear;
                self.forget_gear();
            }
            if asked != self.asked {
                self.asked = asked;
                self.forget();
                say = Some(
                    if asked {
                        "SC Watch MFD runs: reading the rock's mass, resistance and instability \
                         for it"
                    } else {
                        "SC Watch MFD no longer asks: only the label"
                    }
                    .to_string(),
                );
            }
        }
        let answer = match &self.reader {
            Some(reader) if self.busy => match reader.answers.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return say,
                Err(TryRecvError::Disconnected) => Err("the reader has stopped".to_string()),
            },
            _ => return say,
        };
        self.busy = false;
        match answer {
            Ok(Seen::Rock(found)) if self.asked => self.take(found, now),
            Ok(Seen::Gear(found)) if self.asked_gear => self.take_gear(found.map(|f| f.gear), now),
            Ok(_) => {}
            Err(e) => {
                self.next_at = now + 10.0 * SEARCH_S;
                if self.problem.as_ref() != Some(&e) {
                    say = Some(format!("! the rock's values: {e}"));
                    self.problem = Some(e);
                }
            }
        }
        say
    }

    fn take(&mut self, found: Option<Found>, now: f64) {
        let Some(found) = found else {
            self.misses += 1;
            self.next_at = now + if self.at.is_some() { READ_S } else { SEARCH_S };
            if self.misses >= MISSES {
                self.before = None;
                self.rock = None;
                // The player may sit somewhere else when it is back.
                self.gear_before = None;
                (self.gear_looks, self.gear_misses) = (0, 0);
                self.gear_at = f64::NEG_INFINITY;
            }
            if self.at.is_none() {
                self.searches += 1;
            } else if self.misses >= MISSES {
                self.at = None;
            }
            return;
        };
        (self.misses, self.searches) = (0, 0);
        (self.at, self.last) = (Some(found.at), Some(found.at));
        let same = self.before.as_ref().is_some_and(|b| alike(b, &found.rock));
        self.steady = if same { self.steady + 1 } else { 0 };
        self.next_at = now
            + match self.steady {
                0 => READ_S,
                1..STEADY => AGAIN_S,
                _ => STEADY_S,
            };
        if same && !self.rock.as_ref().is_some_and(|r| alike(r, &found.rock)) {
            self.rock = Some(found.rock.clone());
        }
        self.before = Some(found.rock);
    }

    /// It counts once two reads agree, and grows with what later ones add.
    fn take_gear(&mut self, found: Option<Gear>, now: f64) {
        let Some(found) = found else {
            self.gear_misses += 1;
            let given_up = self.gear_misses >= GEAR_MISSES;
            if given_up {
                (self.gear_before, self.gear) = (None, None);
                self.gear_looks = 0;
            }
            self.gear_at = now + if given_up { GEAR_LATER_S } else { GEAR_S };
            return;
        };
        self.gear_misses = 0;
        let before = self.gear_before.take();
        let both = before.and_then(|(before, at)| Some((before.joined(&found)?, at)));
        if let Some((both, at)) = both {
            self.gear_looks += 1;
            self.gear = Some((both.clone(), at));
            self.gear_before = Some((both, self.gear_fed));
        } else {
            self.gear_looks = 1;
            self.gear_before = Some((found, self.gear_fed));
        }
        let again = if self.gear_looks < GEAR_LOOKS {
            GEAR_S
        } else {
            GEAR_AGAIN_S
        };
        self.gear_at = now + again;
    }

    /// What to read next.
    fn read(&self, now: f64) -> Option<Read> {
        if !self.asked || self.busy {
            None
        } else if self.asked_gear && self.at.is_some() && self.rock.is_some() && now >= self.gear_at
        {
            // Each look sees what the other may miss.
            let quick = (self.gear_misses + self.gear_looks).is_multiple_of(2);
            Some(Read::Gear(if quick { Look::Quick } else { Look::Thorough }))
        } else if now >= self.next_at {
            let look = self.next().map_or_else(|(_, look)| look, |_| Look::Close);
            Some(Read::Rock(look))
        } else {
            None
        }
    }

    /// The next place to look at, close where the panel is or was, else in one
    /// half of the HUD.
    fn next(&self) -> Result<Rect, (bool, Look)> {
        let turn = match (self.at, self.last) {
            (Some(at), _) => return Ok(at),
            (None, Some(last)) if self.searches.is_multiple_of(2) => return Ok(last),
            (None, Some(_)) => self.searches / 2,
            (None, None) => self.searches,
        };
        Err(SEARCHES[turn % SEARCHES.len()])
    }

    /// What to read now, when it is time to, and in which part of a `width` x
    /// `height` screen.
    pub fn wanted(&self, now: f64, width: i32, height: i32) -> Option<(Read, Rect)> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let read = self.read(now)?;
        let (middle, tenth) = (width / 2, height / 10);
        // One half of the HUD, and a little more: in the turrets of a MOLE
        // the panel begins left of the middle.
        let half = |left: bool| {
            let from = middle - if left { 9 * tenth } else { 2 * tenth };
            (from, tenth, from + 10 * tenth, tenth + 17 * height / 20)
        };
        let part = match (read, self.next()) {
            (Read::Gear(_), _) => half(true),
            // The panel moves as the head turns.
            (Read::Rock(_), Ok(at)) => {
                let room = height / 40;
                (
                    at.x - room,
                    at.y - room,
                    at.x + at.w + room,
                    at.y + at.h + room,
                )
            }
            (Read::Rock(_), Err((left, _))) => half(left),
        };
        let (x0, y0) = (part.0.max(0), part.1.max(0));
        let (x1, y1) = (part.2.min(width), part.3.min(height));
        (x1 - x0 >= 32 && y1 - y0 >= 32).then(|| (read, Rect::new(x0, y0, x1 - x0, y1 - y0)))
    }

    /// The picture of `region`, of a screen that is `lines` tall, for `read`.
    pub fn feed(&mut self, read: Read, img: Image<u8>, region: Rect, lines: i32) {
        if self.reader.is_none() {
            self.reader = Reader::start().ok();
        }
        if matches!(read, Read::Gear(_)) {
            self.gear_fed = unix_ms();
        }
        let job = Job {
            img,
            region,
            lines: lines.max(1) as usize,
            read,
        };
        self.busy = self
            .reader
            .as_ref()
            .is_some_and(|r| r.jobs.try_send(job).is_ok());
    }

    /// Paused, or no longer asked: what was read goes.
    pub fn forget(&mut self) {
        self.at = None;
        (self.misses, self.searches) = (0, 0);
        self.before = None;
        self.rock = None;
        self.next_at = f64::NEG_INFINITY;
        self.forget_gear();
    }

    fn forget_gear(&mut self) {
        (self.gear_before, self.gear) = (None, None);
        (self.gear_looks, self.gear_misses) = (0, 0);
        self.gear_at = f64::NEG_INFINITY;
    }
}

/// The numbers are the same: the name and the verdict may have a letter
/// read otherwise.
fn alike(a: &Rock, b: &Rock) -> bool {
    (a.mass, a.resistance, a.instability) == (b.mass, b.resistance, b.instability)
        && (a.resistance_change, a.instability_change)
            == (b.resistance_change, b.instability_change)
}

fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Whether the file asks for the rock, and for what is fitted beside it, and
/// was written just now.
fn wanted_by(file: &Path, now: i64) -> (bool, bool) {
    if !std::fs::metadata(file).is_ok_and(|m| m.len() <= MOST_BYTES) {
        return (false, false);
    }
    std::fs::read_to_string(file).map_or((false, false), |text| asks(&text, now))
}

/// The little of the file that matters, whatever its spaces.
fn asks(text: &str, now: i64) -> (bool, bool) {
    let text: String = text.split_whitespace().collect();
    let after = |key: &str| {
        let rest = text.split_once(key)?.1;
        let end = rest.find(|c: char| !c.is_ascii_digit());
        rest[..end.unwrap_or(rest.len())].parse::<i64>().ok()
    };
    let list = text
        .split_once("\"wants\":[")
        .and_then(|(_, rest)| rest.split_once(']'))
        .map_or("", |(list, _)| list);
    let wants = |what: &str| list.split(',').any(|w| w == what);
    let rock = after("\"format\":") == Some(1)
        && wants("\"rock\"")
        && after("\"at\":").is_some_and(|at| (now - at).abs() <= LATE_MS);
    (rock, rock && wants("\"laser\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn rock(mass: f64) -> Rock {
        Rock {
            name: "GOLD (ORE)".into(),
            mass,
            resistance: 42.0,
            resistance_change: None,
            instability: Some(121.57),
            instability_change: None,
            verdict: "IMPOSSIBLE".into(),
        }
    }

    fn found(mass: f64) -> Option<Found> {
        Some(Found {
            rock: rock(mass),
            at: Rect::new(3170, 440, 330, 190),
        })
    }

    fn asked() -> RockWatch {
        RockWatch {
            asked: true,
            asked_gear: true,
            ..RockWatch::new(None)
        }
    }

    #[test]
    fn it_reads_only_while_the_file_asks() {
        let file = |wants: &str, ago: i64| {
            format!(
                "{{\"format\":1,\"program\":\"SC Watch MFD\",\"wants\":[{wants}],\"at\":{}}}\n",
                NOW - ago
            )
        };
        let (rock, nothing) = ((true, false), (false, false));
        assert_eq!(asks(&file("\"rock\"", 100), NOW), rock);
        assert_eq!(asks(&file("\"cargo\", \"rock\"", 11_000), NOW), rock);
        assert_eq!(asks(&file("\"rock\", \"laser\"", 100), NOW), (true, true));
        let laser = file("\"laser\"", 100);
        assert_eq!(asks(&laser, NOW), nothing, "it is read beside a rock");
        let stopped = file("\"rock\", \"laser\"", 13_000);
        assert_eq!(asks(&stopped, NOW), nothing);
        let clock_set = file("\"rock\"", -13_000);
        assert_eq!(asks(&clock_set, NOW), nothing);
        assert_eq!(asks(&file("", 100), NOW), nothing);
        assert_eq!(asks(&file("\"rocket\"", 100), NOW), nothing);
        let other = file("\"rock\"", 100).replace("\"format\":1", "\"format\":12");
        assert_eq!(asks(&other, NOW), nothing);
        for bad in ["", "{}", "\"at\":", "\"wants\":[\"rock\""] {
            assert_eq!(asks(bad, NOW), nothing, "{bad}");
        }

        let dir = std::env::temp_dir().join(format!("scmo-ask-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ask = dir.join("ask.json");
        let mut w = RockWatch::new(Some(ask.clone()));
        assert_eq!(w.poll(0.0), None);
        assert_eq!(w.wanted(0.0, 5120, 1440), None, "nobody asks");
        let text = file("\"rock\"", NOW - unix_ms());
        std::fs::write(&ask, text).unwrap();
        assert_eq!(w.poll(0.5), None, "looked at once a second");
        assert!(w.poll(1.0).is_some() && w.asked() && !w.asked_gear);
        assert!(w.wanted(1.0, 5120, 1440).is_some());
        assert!(w.reader.is_none(), "not loaded before there is a picture");
        std::fs::remove_file(&ask).unwrap();
        assert!(w.poll(2.0).is_some() && !w.asked());
        assert_eq!(w.wanted(2.0, 5120, 1440), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rock_counts_once_it_was_read_twice() {
        let mut w = asked();
        w.take(found(3122.0), 0.0);
        assert_eq!(w.rock(), None);
        w.take(found(3122.0), 0.5);
        assert_eq!(w.rock(), Some(&rock(3122.0)));
        // It is read less often the longer it stays the same.
        assert!((w.next_at - 0.5 - AGAIN_S).abs() < 1e-9);
        for _ in 0..STEADY {
            w.take(found(3122.0), 1.0);
        }
        assert!((w.next_at - 1.0 - STEADY_S).abs() < 1e-9);
        // One misread changes nothing, another rock does.
        w.take(found(8122.0), 2.0);
        assert!((w.next_at - 2.0 - READ_S).abs() < 1e-9);
        w.take(found(3122.0), 2.5);
        assert_eq!(w.rock().map(|r| r.mass), Some(3122.0));
        w.take(found(19.0), 4.0);
        w.take(found(19.0), 4.5);
        assert_eq!(w.rock().map(|r| r.mass), Some(19.0));
        // It goes a little after the panel does.
        w.take(None, 6.0);
        w.take(None, 6.5);
        assert!(w.rock().is_some());
        w.take(None, 7.0);
        assert_eq!((w.rock(), w.at), (None, None));
    }

    #[test]
    fn it_searches_the_hud_and_then_stays_with_the_panel() {
        let mut w = asked();
        let part = |w: &RockWatch, now: f64| w.wanted(now, 5120, 1440).map(|(_, part)| part);
        let (right, left) = (
            Rect::new(2272, 144, 1440, 1224),
            Rect::new(1264, 144, 1440, 1224),
        );
        let mut now = 0.0;
        let mut seen = Vec::new();
        for _ in 0..5 {
            let (read, part) = w.wanted(now, 5120, 1440).unwrap();
            seen.push((part, read));
            w.take(None, now);
            assert_eq!(w.wanted(now + 1.0, 5120, 1440), None, "not again at once");
            now += SEARCH_S;
        }
        let (quick, thorough) = (Read::Rock(Look::Quick), Read::Rock(Look::Thorough));
        let all = [
            (right, quick),
            (right, thorough),
            (left, quick),
            (left, thorough),
        ];
        assert_eq!(seen[..4], all);
        assert_eq!(seen[4], all[0], "and again");
        w.take(found(19.0), now);
        now += READ_S;
        let close = Rect::new(3134, 404, 402, 262);
        assert_eq!(
            w.wanted(now, 5120, 1440),
            Some((Read::Rock(Look::Close), close))
        );
        // Never past the screen's edge.
        let narrow = w.wanted(now, 3200, 500).unwrap().1;
        assert_eq!((narrow.x + narrow.w, narrow.y + narrow.h), (3200, 500));
        assert_eq!(w.wanted(now, 10, 10), None);
        w.busy = true;
        assert_eq!(w.wanted(now, 5120, 1440), None, "one at a time");
        w.busy = false;

        // Once it is gone, every other look is where it was.
        for _ in 0..MISSES {
            w.take(None, now);
        }
        let mut seen = Vec::new();
        for _ in 0..4 {
            now += SEARCH_S;
            seen.push(part(&w, now).unwrap());
            w.take(None, now);
        }
        assert_eq!(seen, [close, right, close, right]);
    }

    #[test]
    fn what_is_fitted_is_read_with_a_rock_and_then_rarely() {
        let gear = |laser: &str, modules: &[&str]| {
            Some(Gear {
                laser: laser.into(),
                modules: modules
                    .iter()
                    .map(|m| scw_ocr::gear::Module {
                        name: (*m).to_string(),
                        ..Default::default()
                    })
                    .collect(),
            })
        };
        let laser = |w: &RockWatch| w.gear().map(|g| (g.0.laser.clone(), g.1));
        let is_gear =
            |w: &RockWatch, now: f64| matches!(w.wanted(now, 5120, 1440), Some((Read::Gear(_), _)));
        let mut w = asked();
        assert!(!is_gear(&w, 0.0), "no rock yet");
        w.take(found(3122.0), 0.0);
        w.take(found(3122.0), 0.5);
        assert!(is_gear(&w, 0.5));
        w.gear_fed = 1000;
        w.take_gear(gear("PITMAN", &["FOCUS III"]), 1.0);
        assert_eq!(w.gear(), None, "read once");
        assert!(!is_gear(&w, 1.5) && is_gear(&w, 2.0));
        // One look may miss a module, the next one sees it.
        w.gear_fed = 2000;
        w.take_gear(gear("PITHAN", &["FDCUS III", "RIEGER-C3"]), 2.0);
        assert_eq!(laser(&w), Some(("PITHAN".into(), 1000)), "the first time");
        w.take_gear(gear("PITMAN", &["FOCUS III"]), 3.0);
        assert_eq!(w.gear().map(|g| g.0.modules.len()), Some(2));
        assert!(!is_gear(&w, 3.5) && is_gear(&w, 4.0));
        w.take_gear(gear("PITMAN", &["RIEGER-C3"]), 4.0);
        assert_eq!(w.gear().map(|g| g.0.modules.len()), Some(2));
        assert!(!is_gear(&w, 3.0 + GEAR_AGAIN_S) && is_gear(&w, 4.0 + GEAR_AGAIN_S));
        // Another one counts once it was read twice.
        w.take_gear(gear("PITMAN", &["TORRENT"]), 64.0);
        assert_eq!(w.gear().map(|g| g.0.modules.len()), Some(2));
        assert!(is_gear(&w, 65.0));
        w.take_gear(gear("PITMAN", &["TORRENT"]), 65.0);
        assert_eq!(w.gear().map(|g| g.0.modules.len()), Some(1));

        // In another seat it is read anew, and stays until it is.
        for i in 0..MISSES {
            w.take(None, 70.0 + f64::from(i));
        }
        assert!(!is_gear(&w, 73.0) && w.gear().is_some());
        w.take(found(27024.0), 80.0);
        w.take(found(27024.0), 80.5);
        assert!(is_gear(&w, 80.5));
        w.gear_fed = 81_000;
        w.take_gear(gear("", &[]), 81.0);
        w.take_gear(gear("", &[]), 82.0);
        assert_eq!(laser(&w), Some((String::new(), 81_000)), "a pilot's seat");

        // A HUD without the line is searched a few times, then slowly.
        for i in 0..GEAR_MISSES {
            assert!(w.gear().is_some());
            w.take_gear(None, 150.0 + f64::from(i));
        }
        assert_eq!(w.gear(), None);
        assert!(!is_gear(&w, 160.0) && is_gear(&w, 153.0 + GEAR_LATER_S));
        w.forget();
        assert!(!is_gear(&w, 200.0));
    }

    #[test]
    fn its_thread_answers() {
        let mut w = asked();
        w.ask_at = 0.0;
        let part = Rect::new(0, 0, 200, 120);
        w.feed(Read::Rock(Look::Quick), Image::new(200, 120, 3), part, 1440);
        assert!(w.busy);
        for _ in 0..600 {
            assert_eq!(w.poll(0.5), None);
            if !w.busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!w.busy, "an answer");
        assert_eq!((w.misses, w.rock()), (1, None));
    }
}
