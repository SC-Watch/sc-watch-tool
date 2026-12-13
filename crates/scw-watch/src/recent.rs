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
//! Never a name that is somebody's own (the caller says which: on the
//! user's lists, or an account RSI confirmed): a player whose whole handle
//! is the start of another's - STAR beside STARWEAVER - stays STAR.

use scw_vision::names::vote::{MIN_PREFIX, Resolved};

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
}

impl RecentNames {
    pub fn new(window: f64) -> Self {
        Self {
            window: window.max(0.0),
            names: Vec::new(),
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

    /// A burst's contact with its name completed when it is the start of a
    /// name confirmed lately: the readings that fit the whole name (it, and
    /// its starts) count as its votes, the rest stay variants.
    pub fn complete(&self, r: &Resolved, now: f64) -> Option<(Resolved, Completed)> {
        let full = self.lookup(&r.name, now)?;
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
