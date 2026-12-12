//! Short reads completed from names seen lately (this port only, not
//! watch.py).
//!
//! The readers now and then stop early in a name: about one read in twenty
//! comes out as the start of the name and nothing more (STARWE for
//! STARWEAVER_9), at every range, one letter short or a dozen. A burst
//! votes them down when it also reads the whole name, but a burst whose
//! short read wins would announce, record, audit and look up a handle
//! nobody has - or worse, somebody else's. Here a burst's name that is the start of a name
//! a burst confirmed (two votes or more) in the last few minutes, at a
//! range it could have flown to since, becomes that name.

use scw_vision::names::vote::{MIN_PREFIX, Resolved, range_tolerance};

/// How fast a contact's range may change between two bursts, km/s: a ship
/// on afterburner, and some slack for the range's own reading.
const MAX_CLOSING_KM_S: f64 = 1.5;

/// A name a burst confirmed.
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub name: String,
    upper: String,
    /// When it was last confirmed or completed to (session seconds).
    pub at: f64,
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

    /// The name `name` is the start of, read at `range_km` at `now`: the
    /// one confirmed name it begins, within the window and in reach of its
    /// range. None when it begins none, or more than one.
    pub fn lookup(&self, name: &str, range_km: f64, now: f64) -> Option<&Recent> {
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
            let reach = range_tolerance(range_km.max(r.range_km)) + MAX_CLOSING_KM_S * dt.max(0.0);
            let near = (range_km - r.range_km).abs() <= reach;
            if !near {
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
        let full = self.lookup(&r.name, r.range_km, now)?;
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
    /// `resolve` orders them.
    pub fn complete_all(&self, rs: Vec<Resolved>, now: f64) -> (Vec<Resolved>, Vec<Completed>) {
        let mut done = Vec::new();
        let completed: Vec<Resolved> = rs
            .iter()
            .map(|r| match self.complete(r, now) {
                Some((c, how)) => {
                    done.push(how);
                    c
                }
                None => r.clone(),
            })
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
    fn the_range_must_be_one_it_could_have_flown_to() {
        let mut m = RecentNames::new(300.0);
        m.remember(&res("QUILLBACK57", 2, 2, 851.6, &[]), false, 0.0);
        assert!(m.complete(&res("QUILL", 1, 1, 39.5, &[]), 10.0).is_none());
        assert!(m.complete(&res("QUILL", 1, 1, 840.0, &[]), 10.0).is_some());
        // ...and further the longer since: 1.5 km a second.
        assert!(m.complete(&res("QUILL", 1, 1, 700.0, &[]), 100.0).is_some());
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
        assert!(
            RecentNames::new(0.0).lookup("OKAPI", 1.0, 0.0).is_none(),
            "off"
        );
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
        let (out, done) = m.complete_all(as_read.clone(), 2.0);
        assert!(done.is_empty());
        assert_eq!(out, as_read);
    }
}
