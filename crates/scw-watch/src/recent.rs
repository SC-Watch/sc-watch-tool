//! Short reads completed from names seen lately (this port only, not
//! watch.py).
//!
//! The readers now and then stop early in a name: about one read in twenty
//! comes out as the start of the name and nothing more (STARWE for
//! STARWEAVER_9), at every range, one letter short or a dozen. A burst
//! votes them down when it also reads the whole name, but a burst whose
//! short read wins would announce, record, audit and look up a handle
//! nobody has - or worse, somebody else's. Here a burst's name that is
//! the start of a name a burst confirmed (two votes or more) in the last
//! few minutes becomes that name. The range is not asked: a quantum jump
//! moves a contact thousands of km between two pings.
//!
//! The other way round, a frame now and then puts a strange sign on a name's
//! end (_STARWEAVER_9, STARWEAVER_9_) or loses its first letters
//! (TARWEAVER_9). The vote's ties go to the longer read, so one such frame
//! on its own made a contact of nobody. A read one frame alone made becomes
//! the name of the session it differs from only so, when three bursts or
//! more confirmed that name ([`RecentNames::well_known`]).
//!
//! And a short read can come first, the whole name a few seconds later: what
//! one frame alone read is kept in mind ([`RecentNames::read_once`]) until a
//! burst confirms the one name it is the start of.
//!
//! Never a name that is somebody's own (the caller says which: on the
//! user's lists, or an account RSI confirmed): a player whose whole handle
//! is the start of another's - STAR beside STARWEAVER - stays STAR. Nor a
//! read with a number after the name: OTTER and OTTER2 are how two real
//! handles differ.

use scw_vision::names::vote::{MIN_PREFIX, Resolved};

/// Bursts that must have confirmed a name before a read that differs from it
/// at an end is taken for it.
pub const WELL_KNOWN: usize = 3;
/// Such a read has at most this many signs too many, all but one of them
/// underscores - more letters could be another player's name...
pub const END_SIGNS: usize = 3;
/// ...or has lost at most this many letters at its start.
pub const LOST_START: usize = 2;

/// A name a burst confirmed.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub name: String,
    upper: String,
    /// When it was last confirmed or completed to (session seconds).
    pub at: f64,
    /// Its range then, for the log.
    pub range_km: f64,
}

/// What [`RecentNames::complete`] made of a burst's name.
#[derive(Clone, Debug, PartialEq)]
pub struct Completed {
    pub read: String,
    pub name: String,
    /// How long ago the name was last confirmed.
    pub seen_s: f64,
    pub seen_range_km: f64,
}

/// Names confirmed in the last `window` seconds (0: off).
#[derive(Clone, Debug, Default)]
pub struct RecentNames {
    pub window: f64,
    pub names: Vec<Recent>,
    /// The bursts that confirmed each name as read, all session long.
    pub known: Vec<(String, usize)>,
    /// What one frame alone read, not completed, and when.
    once: Vec<(String, f64)>,
}

impl RecentNames {
    pub fn new(window: f64) -> Self {
        Self {
            window: window.max(0.0),
            ..Default::default()
        }
    }

    /// The name `name` is the start of, read at `now`: the one name
    /// confirmed within the window that it begins. None when it begins
    /// none, or more than one.
    pub fn lookup(&self, name: &str, now: f64) -> Option<&Recent> {
        if self.window <= 0.0 || name.chars().count() < MIN_PREFIX {
            return None;
        }
        let upper = name.to_uppercase();
        let mut found: Option<&Recent> = None;
        for r in &self.names {
            let dt = now - r.at;
            let fresh = dt <= self.window;
            if !fresh
                || r.upper.chars().count() <= upper.chars().count()
                || !r.upper.starts_with(&upper)
            {
                continue;
            }
            if found.is_some_and(|f| f.upper != r.upper) {
                return None;
            }
            found = Some(r);
        }
        found
    }

    /// How many bursts confirmed a name exactly as given this session.
    pub fn confirmed(&self, name: &str) -> usize {
        let upper = name.to_uppercase();
        let known = self.known.iter().find(|(n, _)| *n == upper);
        known.map_or(0, |(_, bursts)| *bursts)
    }

    /// The well-known name `name` is but for strange signs at its ends
    /// ([`END_SIGNS`]) or letters lost at its start ([`LOST_START`]). None
    /// when the name was ever confirmed as read, or when more than one fits.
    pub fn well_known(&self, name: &str) -> Option<&str> {
        let upper = name.to_uppercase();
        if self.window <= 0.0 || !upper.is_ascii() || self.confirmed(&upper) > 0 {
            return None;
        }
        let differs_at_an_end = |k: &str| {
            if k.len() < upper.len() {
                let Some((before, after)) = upper.split_once(k) else {
                    return false;
                };
                let signs = before.bytes().chain(after.bytes());
                k.len() >= MIN_PREFIX
                    && before.len() + after.len() <= END_SIGNS
                    && signs.filter(|&c| c != b'_').count() <= 1
                    && !after.bytes().any(|c| c.is_ascii_digit())
            } else {
                upper.len() >= MIN_PREFIX
                    && k.len() - upper.len() <= LOST_START
                    && k.ends_with(&upper)
            }
        };
        let mut fit = self
            .known
            .iter()
            .filter(|(k, bursts)| *bursts >= WELL_KNOWN && differs_at_an_end(k));
        let (found, _) = fit.next()?;
        fit.next().is_none().then_some(found.as_str())
    }

    /// A burst's contact with its name completed when it is the start of a
    /// name confirmed lately, or - read by one frame alone - a well-known
    /// name but for its ends: the readings that fit the whole name (it, and
    /// its starts) count as its votes, the rest stay variants. A name three
    /// bursts confirmed is whole as it is.
    pub fn complete(&self, r: &Resolved, now: f64) -> Option<(Resolved, Completed)> {
        if self.confirmed(&r.name) >= WELL_KNOWN {
            return None;
        }
        let known;
        let full = match self.lookup(&r.name, now) {
            Some(full) => full,
            None if r.votes == 1 => {
                let name = self.well_known(&r.name)?;
                let seen = self.names.iter().rev().find(|n| n.upper == name);
                known = seen.cloned().unwrap_or_else(|| Recent {
                    name: name.to_string(),
                    upper: name.to_string(),
                    at: now,
                    range_km: r.range_km,
                });
                &known
            }
            None => return None,
        };
        let fits = |n: &str| full.upper.starts_with(&n.to_uppercase());
        let mut votes = r.votes;
        let mut variants = Vec::new();
        for (n, c) in &r.variants {
            if fits(n) {
                votes += c;
            } else {
                variants.push((n.clone(), *c));
            }
        }
        Some((
            Resolved {
                name: full.name.clone(),
                range_km: r.range_km,
                votes,
                total: r.total,
                variants,
            },
            Completed {
                read: r.name.clone(),
                name: full.name.clone(),
                seen_s: now - full.at,
                seen_range_km: full.range_km,
            },
        ))
    }

    /// A burst's contacts, each completed where it can be; contacts that
    /// became one name are merged, most votes first then nearest, as
    /// `resolve` orders them. `somebody` says a read is a name in its own
    /// right, never to be completed; it is asked only of a read that would
    /// be.
    pub fn complete_all(
        &self,
        rs: Vec<Resolved>,
        now: f64,
        somebody: &dyn Fn(&str) -> bool,
    ) -> (Vec<Resolved>, Vec<Completed>) {
        let mut done = Vec::new();
        let completed: Vec<Resolved> = rs
            .iter()
            .map(
                |r| match self.complete(r, now).filter(|_| !somebody(&r.name)) {
                    Some((c, how)) => {
                        done.push(how);
                        c
                    }
                    None => r.clone(),
                },
            )
            .collect();
        if done.is_empty() {
            return (rs, done);
        }
        let mut out: Vec<Resolved> = Vec::new();
        for r in completed {
            match out
                .iter_mut()
                .find(|o| o.name.to_uppercase() == r.name.to_uppercase())
            {
                Some(o) => {
                    if r.votes > o.votes {
                        o.range_km = r.range_km;
                    }
                    o.votes += r.votes;
                    o.total += r.total;
                    o.variants.extend(r.variants);
                }
                None => out.push(r),
            }
        }
        out.sort_by(|a, b| {
            b.votes.cmp(&a.votes).then(
                a.range_km
                    .partial_cmp(&b.range_km)
                    .unwrap_or(std::cmp::Ordering::Equal),
            )
        });
        (out, done)
    }

    /// A name one frame alone read was recorded as read.
    pub fn read_once(&mut self, name: &str, now: f64) {
        if self.window > 0.0 && name.chars().count() >= MIN_PREFIX {
            self.once.push((name.to_uppercase(), now));
        }
    }

    /// The names read once within the window, and how long ago, that are the
    /// start of `name`, which a burst has just confirmed - and of no other
    /// name remembered. Each is told once.
    pub fn short_reads_of(&mut self, name: &str, now: f64) -> Vec<(String, f64)> {
        let window = self.window;
        self.once.retain(|(_, at)| now - at <= window);
        let upper = name.to_uppercase();
        let (short, rest) = std::mem::take(&mut self.once)
            .into_iter()
            .partition(|(n, _)| self.lookup(n, now).is_some_and(|r| r.upper == upper));
        self.once = rest;
        let mut short: Vec<(String, f64)> = short;
        for (_, at) in &mut short {
            *at = now - *at;
        }
        short
    }

    /// A burst's settled contact: remembered when it was confirmed (two
    /// votes or more) or completed to a remembered name. A name that
    /// begins with one remembered takes its place: the shorter was a short
    /// read that won a burst.
    pub fn remember(&mut self, r: &Resolved, completed: bool, now: f64) {
        if self.window <= 0.0 || (r.votes < 2 && !completed) {
            return;
        }
        let window = self.window;
        self.names.retain(|n| now - n.at <= window);
        let upper = r.name.to_uppercase();
        if !completed {
            match self.known.iter_mut().find(|(n, _)| *n == upper) {
                Some((_, bursts)) => *bursts += 1,
                None => self.known.push((upper.clone(), 1)),
            }
        }
        self.names.retain(|n| {
            !(upper.starts_with(&n.upper) && upper.chars().count() > n.upper.chars().count())
        });
        match self.names.iter_mut().find(|n| n.upper == upper) {
            Some(n) => {
                n.at = now;
                n.range_km = r.range_km;
            }
            None => self.names.push(Recent {
                name: r.name.clone(),
                upper,
                at: now,
                range_km: r.range_km,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn res(
        name: &str,
        votes: usize,
        total: usize,
        km: f64,
        variants: &[(&str, usize)],
    ) -> Resolved {
        Resolved {
            name: name.into(),
            range_km: km,
            votes,
            total,
            variants: variants.iter().map(|(n, c)| (n.to_string(), *c)).collect(),
        }
    }

    #[test]
    fn a_short_read_of_a_name_seen_lately_is_that_name() {
        let mut m = RecentNames::new(300.0);
        m.remember(&res("STARWEAVER_9", 3, 3, 0.7, &[]), false, 100.0);
        let (r, how) = m
            .complete(&res("STARWE", 2, 3, 0.93, &[("STARWEAVER_9", 1)]), 113.0)
            .unwrap();
        assert_eq!(
            r,
            res("STARWEAVER_9", 3, 3, 0.93, &[]),
            "both readings fit it"
        );
        assert_eq!(how.read, "STARWE");
        assert_eq!(how.seen_s, 13.0);
        assert!(
            m.complete(&res("starwe", 1, 1, 0.9, &[]), 113.0).is_some(),
            "any case"
        );
        assert!(
            m.complete(&res("STARWEAVER_9", 2, 2, 0.9, &[]), 113.0)
                .is_none(),
            "already whole"
        );
        assert!(
            m.complete(&res("STA", 1, 1, 0.9, &[]), 113.0).is_none(),
            "too short to trust"
        );
        assert!(
            m.complete(&res("STARWF", 1, 1, 0.9, &[]), 113.0).is_none(),
            "not its start"
        );
        assert!(
            m.complete(&res("STARWE", 1, 1, 0.9, &[]), 401.0).is_none(),
            "seen too long ago"
        );
    }

    /// A session in which three bursts confirmed each name.
    fn known(names: &[&str]) -> RecentNames {
        let mut m = RecentNames::new(300.0);
        for (i, n) in names.iter().flat_map(|n| [n; WELL_KNOWN]).enumerate() {
            m.remember(&res(n, 2, 3, 1.0, &[]), false, i as f64);
        }
        m
    }

    #[test]
    fn a_strange_sign_or_a_lost_letter_at_an_end_is_the_well_known_name() {
        let m = known(&["QUILLBACK57", "OTTER"]);
        for (read, name) in [
            ("_QUILLBACK57", "QUILLBACK57"),
            ("QUILLBACK57_", "QUILLBACK57"),
            ("__QUILLBACK57_", "QUILLBACK57"),
            ("UILLBACK57", "QUILLBACK57"),
            ("ILLBACK57", "QUILLBACK57"),
            ("OTTERC", "OTTER"),
            ("2OTTER", "OTTER"),
            ("_OTTERC", "OTTER"),
        ] {
            // an hour later: the session remembers
            let (r, how) = m.complete(&res(read, 1, 1, 7.0, &[]), 3600.0).unwrap();
            assert_eq!(r, res(name, 1, 1, 7.0, &[]), "{read}");
            assert_eq!((&*how.read, &*how.name), (read, name));
            assert!(
                m.complete(&res(read, 2, 3, 7.0, &[]), 3600.0).is_none(),
                "{read}: two frames read it so"
            );
        }
        for read in [
            "OTTER2", // how two handles differ
            "OTTER_2",
            "OTTERLY", // another word
            "MROTTER",
            "LLBACK57",        // three letters lost
            "____QUILLBACK57", // four signs
            "QUILLBOCK57",     // a letter in its middle
        ] {
            assert!(
                m.complete(&res(read, 1, 1, 7.0, &[]), 3600.0).is_none(),
                "{read}"
            );
        }
    }

    #[test]
    fn a_name_is_well_known_only_by_three_bursts_and_only_one_may_fit() {
        let mut m = RecentNames::new(300.0);
        for t in 0..2 {
            m.remember(&res("OTTER", 3, 3, 1.0, &[]), false, f64::from(t));
        }
        let odd = res("_OTTER", 1, 1, 1.0, &[]);
        assert!(m.complete(&odd, 5.0).is_none(), "two bursts");
        m.remember(&res("OTTER", 1, 2, 1.0, &[]), false, 3.0);
        assert!(m.complete(&odd, 5.0).is_none(), "one vote proves nothing");
        m.remember(&res("OTTER", 1, 1, 1.0, &[]), true, 4.0);
        assert!(m.complete(&odd, 5.0).is_none(), "nor does a completed read");
        m.remember(&res("OTTER", 2, 2, 1.0, &[]), false, 5.0);
        assert!(m.complete(&odd, 5.0).is_some());
        // Confirmed once itself, it is a name of its own.
        m.remember(&res("_OTTER", 2, 2, 1.0, &[]), false, 6.0);
        assert!(m.complete(&odd, 7.0).is_none());
        // TTER of which?
        let m = known(&["OTTER", "UTTER"]);
        assert!(m.complete(&res("TTER", 1, 1, 1.0, &[]), 9.0).is_none());
        // Off is off.
        let mut m = known(&["OTTER"]);
        m.window = 0.0;
        assert!(m.complete(&odd, 5.0).is_none());
    }

    #[test]
    fn a_short_read_just_before_the_whole_name_is_told() {
        let mut m = RecentNames::new(300.0);
        m.read_once("QUILL", 0.0);
        m.read_once("STARWE", 10.0);
        m.read_once("STARWEAV", 12.0);
        m.read_once("STA", 12.0);
        m.remember(&res("STARWEAVER_9", 1, 1, 1.0, &[]), false, 13.0);
        assert!(
            m.short_reads_of("STARWEAVER_9", 13.0).is_empty(),
            "one vote"
        );
        m.remember(&res("STARWEAVER_9", 2, 2, 1.0, &[]), false, 20.0);
        assert_eq!(
            m.short_reads_of("STARWEAVER_9", 20.0),
            [("STARWE".to_string(), 10.0), ("STARWEAV".to_string(), 8.0)]
        );
        assert!(m.short_reads_of("STARWEAVER_9", 20.0).is_empty(), "once");
        // Too long ago; the start of two names.
        m.remember(&res("QUILLBACK57", 2, 2, 1.0, &[]), false, 301.0);
        assert!(m.short_reads_of("QUILLBACK57", 301.0).is_empty());
        m.read_once("QUIL", 302.0);
        m.remember(&res("QUILTER", 2, 2, 1.0, &[]), false, 303.0);
        assert!(m.short_reads_of("QUILTER", 303.0).is_empty());
        // Off is off.
        let mut m = RecentNames::new(0.0);
        m.read_once("STARWE", 1.0);
        m.remember(&res("STARWEAVER_9", 2, 2, 1.0, &[]), false, 2.0);
        assert!(m.short_reads_of("STARWEAVER_9", 2.0).is_empty());
    }

    #[test]
    fn a_name_three_bursts_confirmed_is_whole() {
        let mut m = known(&["OTTER"]);
        m.remember(&res("OTTERS", 2, 2, 1.0, &[]), false, 10.0);
        assert!(m.complete(&res("OTTE", 1, 1, 1.0, &[]), 11.0).is_some());
        assert!(
            m.complete(&res("OTTER", 3, 3, 1.0, &[]), 11.0).is_none(),
            "not the start of the name just confirmed"
        );
    }

    #[test]
    fn the_range_does_not_matter() {
        // A quantum jump: 850 km away, then 40 km ten seconds on.
        let mut m = RecentNames::new(300.0);
        m.remember(&res("QUILLBACK57", 2, 2, 851.6, &[]), false, 0.0);
        let (r, how) = m.complete(&res("QUILL", 1, 1, 39.5, &[]), 10.0).unwrap();
        assert_eq!(
            r,
            res("QUILLBACK57", 1, 1, 39.5, &[]),
            "at the range read now"
        );
        assert_eq!(how.seen_range_km, 851.6);
    }

    #[test]
    fn only_confirmed_names_are_remembered_and_ambiguity_completes_nothing() {
        let mut m = RecentNames::new(300.0);
        m.remember(&res("STARWOOD", 1, 1, 1.0, &[]), false, 0.0);
        assert!(m.names.is_empty(), "one vote proves nothing");
        m.remember(&res("STARWOOD", 2, 2, 1.0, &[]), false, 0.0);
        m.remember(&res("STARWEAVER_9", 2, 2, 1.0, &[]), false, 0.0);
        assert!(
            m.complete(&res("STAR", 1, 1, 1.0, &[]), 1.0).is_none(),
            "which one?"
        );
        assert!(m.complete(&res("STARWE", 1, 1, 1.0, &[]), 1.0).is_some());
        // A short read that won a burst is replaced by the whole name.
        let mut m = RecentNames::new(300.0);
        m.remember(&res("OKAPIN", 2, 2, 1.0, &[]), false, 0.0);
        m.remember(&res("OKAPINDA", 2, 2, 1.0, &[]), false, 5.0);
        assert_eq!(m.names.len(), 1);
        assert_eq!(m.names[0].name, "OKAPINDA");
        assert!(RecentNames::new(0.0).lookup("OKAPI", 0.0).is_none(), "off");
    }

    #[test]
    fn somebodys_own_name_is_never_completed() {
        // STAR is a player in their own right (on the user's lists, or an
        // account RSI confirmed); STARWEAVER_9 was confirmed a moment ago.
        let mut m = RecentNames::new(300.0);
        m.remember(&res("STARWEAVER_9", 3, 3, 0.7, &[]), false, 100.0);
        let star = res("STAR", 2, 2, 0.8, &[]);
        let asked = std::cell::RefCell::new(Vec::new());
        let somebody = |n: &str| {
            asked.borrow_mut().push(n.to_string());
            n == "STAR"
        };
        let (out, done) = m.complete_all(
            vec![star.clone(), res("BLUE-FOX", 2, 2, 3.0, &[])],
            110.0,
            &somebody,
        );
        assert!(done.is_empty(), "{done:?}");
        assert_eq!(out[0], star, "left as read");
        // Asked only of the read that would have been completed.
        assert_eq!(*asked.borrow(), vec!["STAR".to_string()]);
        // Anybody else's short read still is.
        let (out, done) = m.complete_all(vec![res("STARWE", 1, 1, 0.9, &[])], 110.0, &somebody);
        assert_eq!(done.len(), 1);
        assert_eq!(out[0].name, "STARWEAVER_9");
    }

    #[test]
    fn contacts_that_become_one_name_are_merged() {
        let mut m = RecentNames::new(300.0);
        m.remember(&res("TELLURIDE7", 4, 4, 1.3, &[]), false, 0.0);
        let (out, done) = m.complete_all(
            vec![
                res("BLUE-FOX", 2, 2, 3.0, &[]),
                res("TELLURIDE7", 1, 1, 1.2, &[]),
                res("TELLURI", 1, 2, 1.4, &[("TELLU", 1)]),
            ],
            2.0,
            &|_| false,
        );
        assert_eq!(done.len(), 1);
        assert_eq!(
            out,
            vec![
                res("TELLURIDE7", 3, 3, 1.4, &[]),
                res("BLUE-FOX", 2, 2, 3.0, &[]),
            ]
        );
        // Nothing completed: the burst's contacts as they were.
        let as_read = vec![
            res("BLUE-FOX", 2, 2, 3.0, &[]),
            res("BLUE-FOX", 1, 1, 40.0, &[]),
        ];
        let (out, done) = m.complete_all(as_read.clone(), 2.0, &|_| false);
        assert!(done.is_empty());
        assert_eq!(out, as_read);
    }
}
