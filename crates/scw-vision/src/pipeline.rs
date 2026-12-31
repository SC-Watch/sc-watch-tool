//! From frames to contacts with the IRIS reader - what sc-watch's watcher
//! does per frame and per burst with `--reader iris` (iris_read.IrisReader
//! with no OCR fallback, then watch.Session._tally and consensus.resolve).
//! [`FrameReader`] reads with IRIS 2.1's letter reader, as the Python does;
//! [`PixelFrameReader`] with IRIS 2.2's ([`crate::pixel`]).
//!
//! Pure: frames in, typed results out. Lists the user keeps (which make a
//! world label count as a player) come in as a function, not a database.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::iris::ops::boundary_from_percents;
use crate::iris::{DetectorSettings, ImageOps, ReadClass, RowReader, ScanGeometry};
use crate::names::vote::{Reading, Resolved, range_tolerance, resolve, resolve_groups};
use crate::names::{NameKind, classify_name, classify_name_as_python, cut_label, part_of_label};
use crate::pixel::{BoxF, PixelFrame, PixelModels, ReadClass as PixelClass};
use crate::{Image, Rect};

/// How much of the screen the scan looks at: (top, bottom, left, right)
/// margins in percent, IRIS's TrackingBoundary order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScanArea {
    Whole,
    Narrow,
    /// IRIS's own default.
    Iris,
    Centre,
}

impl ScanArea {
    pub const ALL: [ScanArea; 4] = [
        ScanArea::Whole,
        ScanArea::Narrow,
        ScanArea::Iris,
        ScanArea::Centre,
    ];

    pub fn margins(self) -> (i32, i32, i32, i32) {
        match self {
            ScanArea::Whole => (0, 0, 0, 0),
            ScanArea::Narrow => (5, 5, 3, 3),
            ScanArea::Iris => (15, 15, 8, 8),
            ScanArea::Centre => (25, 25, 20, 20),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ScanArea::Whole => "whole",
            ScanArea::Narrow => "narrow",
            ScanArea::Iris => "iris",
            ScanArea::Centre => "centre",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.name() == s)
    }
}

/// One plate read off one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Contact {
    /// The cleaned name; None when the read was unusable.
    pub name: Option<String>,
    pub kind: NameKind,
    /// The distance line's range, when it read as one.
    pub range_km: Option<f64>,
    /// Around all the plate's name rows.
    pub name_box: Rect,
    /// The distance line.
    pub range_box: Rect,
}

/// What one frame gave.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameRead {
    /// Distance lines the scan kept.
    pub lines: usize,
    /// Plates IRIS read as a name, nearest first.
    pub contacts: Vec<Contact>,
    /// Plates it would not read, by its reason, in the order first met.
    pub refused: Vec<(&'static str, usize)>,
}

/// Reads frames with IRIS's finder and reader; one set of plate operations
/// per frame size, all sharing one letter model.
pub struct FrameReader {
    rows: Arc<RowReader>,
    area: ScanArea,
    settings: DetectorSettings,
    ops: HashMap<(usize, usize), ImageOps>,
    as_python: bool,
}

impl FrameReader {
    pub fn new(
        rows: impl Into<Arc<RowReader>>,
        area: ScanArea,
        settings: DetectorSettings,
    ) -> Self {
        Self {
            rows: rows.into(),
            area,
            settings,
            ops: HashMap::new(),
            as_python: false,
        }
    }

    /// Reads exactly as sc-watch's Python does: without the port's
    /// deliberate improvements (PORT.md) - IRIS 2.1's line join, the
    /// damaged-serial rule and IRIS 2.2's non-player words. For checking the
    /// port against the Python.
    pub fn as_python(mut self) -> Self {
        self.settings.band_join = false;
        self.ops.clear();
        self.as_python = true;
        self
    }

    pub fn area(&self) -> ScanArea {
        self.area
    }

    /// The plate operations for a frame size; None when the scan area
    /// leaves nothing of it.
    pub fn ops_for(&mut self, width: usize, height: usize) -> Option<&ImageOps> {
        if !self.ops.contains_key(&(width, height)) {
            let (t, b, l, r) = self.area.margins();
            let geo = ScanGeometry::create(
                width as i32,
                height as i32,
                &self.settings,
                Some(boundary_from_percents(t, b, l, r)),
            )?;
            self.ops
                .insert((width, height), ImageOps::new(self.rows.clone(), geo));
        }
        self.ops.get(&(width, height))
    }

    /// Where the frame's distance lines are, without reading them (the
    /// always-on scan, iris_read.IrisReader.scan).
    pub fn scan(&mut self, frame: &Image<u8>) -> Vec<Rect> {
        self.ops_for(frame.width, frame.height)
            .map(|ops| ops.scan(frame))
            .unwrap_or_default()
    }

    /// Every distance line in the frame, read (iris_read.IrisReader.detect
    /// without the OCR fallback).
    pub fn read(&mut self, frame: &Image<u8>) -> FrameRead {
        let rows = self.rows.clone();
        let classify = if self.as_python {
            classify_name_as_python
        } else {
            classify_name
        };
        let Some(ops) = self.ops_for(frame.width, frame.height) else {
            return FrameRead::default();
        };
        let mut out = FrameRead::default();
        for line in ops.scan(frame) {
            out.lines += 1;
            let km = rows.read_distance(frame, line).map(|d| d.km());
            let r = ops.read_line(frame, line);
            match (&r.class, &r.name, &r.rows) {
                (ReadClass::Name, Some(name), Some(plate)) if !name.is_empty() => {
                    let (kind, cleaned) = classify(name);
                    let x0 = plate.iter().map(|b| b.x).min().unwrap_or(line.x);
                    let y0 = plate.iter().map(|b| b.y).min().unwrap_or(line.y);
                    let x1 = plate.iter().map(|b| b.x + b.w).max().unwrap_or(line.x);
                    let y1 = plate.iter().map(|b| b.y + b.h).max().unwrap_or(line.y);
                    out.contacts.push(Contact {
                        name: cleaned,
                        kind,
                        range_km: km,
                        name_box: Rect::new(x0, y0, x1 - x0, y1 - y0),
                        range_box: line,
                    });
                }
                _ => match out.refused.iter_mut().find(|e| e.0 == r.reason) {
                    Some(e) => e.1 += 1,
                    None => out.refused.push((r.reason, 1)),
                },
            }
        }
        // Nearest first; a plate with no range last (stable, as sorted()).
        out.contacts.sort_by(|a, b| {
            let k = |c: &Contact| c.range_km.unwrap_or(1e9);
            k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal)
        });
        out
    }
}

/// The whole pixels around a fractional box.
fn rect_around(b: BoxF) -> Rect {
    let (x0, y0) = (b.x.floor() as i32, b.y.floor() as i32);
    let (x1, y1) = ((b.x + b.w).ceil() as i32, (b.y + b.h).ceil() as i32);
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Reads frames with IRIS 2.2's finder and reader ([`crate::pixel`]): the
/// same [`FrameRead`] as [`FrameReader`], so the watcher takes either.
///
/// A plate is a contact when IRIS reads it as a name - its distance line
/// checked, its letters sure, a wrapped name's rows joined; the name is then
/// sorted as any read is ([`classify_name`]). `lines` counts the plates the
/// finder gave to be read; a plate not read is counted by IRIS's reason
/// ("nodist", "nopxdist", "lowmargin", ...).
pub struct PixelFrameReader {
    frame: PixelFrame,
    area: ScanArea,
}

impl PixelFrameReader {
    pub fn new(models: &PixelModels, area: ScanArea) -> Self {
        let (t, b, l, r) = area.margins();
        Self {
            frame: PixelFrame::new(models, boundary_from_percents(t, b, l, r)),
            area,
        }
    }

    pub fn area(&self) -> ScanArea {
        self.area
    }

    /// Where the frame's plates are (each one's distance line), without
    /// reading them: the plates IRIS would read.
    pub fn scan(&mut self, frame: &Image<u8>) -> Vec<Rect> {
        self.frame
            .scan(frame)
            .plates
            .iter()
            .filter(|p| p.skip.is_empty())
            .map(|p| rect_around(p.line))
            .collect()
    }

    /// Every plate in the frame, read.
    pub fn read(&mut self, frame: &Image<u8>) -> FrameRead {
        let (_, reads) = self.frame.read(frame);
        let mut out = FrameRead {
            lines: reads.len(),
            ..FrameRead::default()
        };
        for o in &reads {
            match (&o.read.class, &o.read.name) {
                (PixelClass::Name, Some(name)) if !name.is_empty() => {
                    let (kind, cleaned) = classify_name(name);
                    let rows = &o.read.rows;
                    let x0 = rows.iter().map(|b| b.x).fold(f64::INFINITY, f64::min);
                    let y0 = rows.iter().map(|b| b.y).fold(f64::INFINITY, f64::min);
                    let x1 = rows
                        .iter()
                        .map(|b| b.x + b.w)
                        .fold(f64::NEG_INFINITY, f64::max);
                    let y1 = rows
                        .iter()
                        .map(|b| b.y + b.h)
                        .fold(f64::NEG_INFINITY, f64::max);
                    let line = o.read.anchor.unwrap_or(o.line);
                    let name_box = if rows.is_empty() {
                        rect_around(line)
                    } else {
                        rect_around(BoxF::new(x0, y0, x1 - x0, y1 - y0))
                    };
                    out.contacts.push(Contact {
                        name: cleaned,
                        kind,
                        range_km: o.trace.distance.km(),
                        name_box,
                        range_box: rect_around(line),
                    });
                }
                _ => match out.refused.iter_mut().find(|e| e.0 == o.read.reason) {
                    Some(e) => e.1 += 1,
                    None => out.refused.push((o.read.reason, 1)),
                },
            }
        }
        out.contacts.sort_by(|a, b| {
            let k = |c: &Contact| c.range_km.unwrap_or(1e9);
            k(a).partial_cmp(&k(b)).unwrap_or(std::cmp::Ordering::Equal)
        });
        out
    }
}

/// A burst's reads, gathered frame by frame (watch.Session._tally).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Burst {
    /// The players' readings, in the order read.
    pub accumulated: Vec<Reading>,
    /// Plates read as nothing usable.
    pub unreadable: usize,
    /// Contacts that are not people, by kind, in the order first met.
    pub discarded: Vec<(NameKind, usize)>,
    /// The world labels among them, as read.
    pub labels: Vec<Reading>,
    /// Players read in each frame.
    pub per_frame: Vec<usize>,
}

impl Burst {
    /// Sorts one frame's contacts into the burst; returns the players read.
    /// A world label, or a serial by the port's own rules alone, counts as
    /// a player when `listed` says the handle is on one of the user's lists.
    /// Plates with no range are left out.
    pub fn tally(&mut self, contacts: &[Contact], listed: &dyn Fn(&str) -> bool) -> usize {
        self.tally_with(contacts, listed, |_| {})
    }

    /// [`Burst::tally`], telling `player` about each contact taken as a
    /// player (the watcher keeps the boxes behind each reading).
    pub fn tally_with(
        &mut self,
        contacts: &[Contact],
        listed: &dyn Fn(&str) -> bool,
        mut player: impl FnMut(&Contact),
    ) -> usize {
        let mut named = 0;
        let frame = self.per_frame.len();
        for c in contacts {
            let Some(km) = c.range_km else {
                continue;
            };
            let reading = || Reading {
                name: c.name.clone().unwrap_or_default(),
                range_km: km,
                cx: c.name_box.x as f64 + c.name_box.w as f64 / 2.0,
                cy: c.name_box.y as f64,
                frame,
            };
            let mut kind = c.kind;
            let name = c.name.as_deref().unwrap_or_default();
            let could_be_a_name = match kind {
                NameKind::WorldLabel => true,
                NameKind::ShipSerial => classify_name_as_python(name).0 == NameKind::Player,
                _ => false,
            };
            if could_be_a_name && listed(name) {
                kind = NameKind::Player;
            }
            if kind == NameKind::WorldLabel {
                self.labels.push(reading());
            }
            match kind {
                NameKind::Player => {
                    self.accumulated.push(reading());
                    player(c);
                    named += 1;
                }
                NameKind::Unreadable => self.unreadable += 1,
                other => match self.discarded.iter_mut().find(|e| e.0 == other) {
                    Some(e) => e.1 += 1,
                    None => self.discarded.push((other, 1)),
                },
            }
        }
        self.per_frame.push(named);
        named
    }

    /// The burst's contacts, voted.
    pub fn resolve(&self, min_votes: usize) -> Vec<Resolved> {
        resolve(&self.accumulated, min_votes)
    }

    /// The burst's contacts, voted, without those that are a label the
    /// readers read a part of - and those, each with its label. This port
    /// only: the Python drops a label read whole and forgets it, so the one
    /// frame of three that read WRECKA of WRECKAGE made a contact. `keep`
    /// names the reads that stay whatever they look like.
    pub fn people(
        &self,
        min_votes: usize,
        keep: &dyn Fn(&str) -> bool,
    ) -> (Vec<Resolved>, Vec<(Resolved, String)>) {
        let (mut people, mut labels) = (Vec::new(), Vec::new());
        for (r, group) in resolve_groups(&self.accumulated, min_votes) {
            match self.label_of(&r, &group).filter(|_| !keep(&r.name)) {
                Some(label) => labels.push((r, label)),
                None => people.push(r),
            }
        }
        (people, labels)
    }

    /// The label a contact is a part of: what one frame alone read is so by
    /// its letters ([`cut_label`]); else the burst's other frames - as many
    /// as read the contact, or more - read the label itself there, and no
    /// frame read both. Two plates are both read in one frame sooner or
    /// later; one plate never is.
    fn label_of(&self, r: &Resolved, group: &[Reading]) -> Option<String> {
        if r.votes == 1
            && let Some(l) = cut_label(&r.name)
        {
            return Some(l.to_string());
        }
        let there: Vec<&Reading> = self
            .labels
            .iter()
            .filter(|l| {
                let far = range_tolerance(l.range_km.max(r.range_km));
                part_of_label(&r.name, &l.name) && (l.range_km - r.range_km).abs() <= far
            })
            .collect();
        let label: BTreeSet<usize> = there.iter().map(|l| l.frame).collect();
        let name: BTreeSet<usize> = group.iter().map(|g| g.frame).collect();
        (!label.is_empty() && label.len() >= name.len() && label.is_disjoint(&name))
            .then(|| there[0].name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contact(name: &str, km: Option<f64>) -> Contact {
        let (kind, cleaned) = classify_name(name);
        Contact {
            name: cleaned,
            kind,
            range_km: km,
            name_box: Rect::new(10, 20, 30, 8),
            range_box: Rect::new(12, 30, 26, 8),
        }
    }

    /// A burst of frames, each its plates' (name, km).
    fn burst(frames: &[&[(&str, f64)]], listed: &dyn Fn(&str) -> bool) -> Burst {
        let mut b = Burst::default();
        for f in frames {
            let plates: Vec<Contact> = f.iter().map(|&(n, km)| contact(n, Some(km))).collect();
            b.tally(&plates, listed);
        }
        b
    }

    fn names(b: &Burst, keep: &dyn Fn(&str) -> bool) -> Vec<String> {
        b.people(1, keep).0.into_iter().map(|r| r.name).collect()
    }

    #[test]
    fn a_label_the_other_frames_read_is_no_contact() {
        let nobody = |_: &str| false;
        // One plate over three frames, read short in one of them.
        let b = burst(
            &[
                &[("LORVILLE", 50.0)],
                &[("LORV", 50.1)],
                &[("LORVILLE", 50.1)],
            ],
            &nobody,
        );
        assert_eq!(b.resolve(1).len(), 1, "the Python's vote takes it");
        let (people, labels) = b.people(1, &nobody);
        assert!(people.is_empty(), "{people:?}");
        assert_eq!(
            (labels[0].0.name.as_str(), &*labels[0].1),
            ("LORV", "LORVILLE")
        );
        assert_eq!(names(&b, &|n| n == "LORV"), ["LORV"], "kept when told to");
        // Both in one frame: two plates.
        let two = burst(
            &[&[("LORVILLE", 50.0), ("LORV", 50.1)], &[("LORVILLE", 50.0)]],
            &nobody,
        );
        assert_eq!(names(&two, &nobody), ["LORV"]);
        // Read by more frames than the label, or somewhere else.
        let more = burst(
            &[&[("LORV", 50.0)], &[("LORV", 50.1)], &[("LORVILLE", 50.0)]],
            &nobody,
        );
        assert_eq!(names(&more, &nobody), ["LORV"]);
        let far = burst(&[&[("LORVILLE", 50.0)], &[("LORV", 3.0)]], &nobody);
        assert_eq!(names(&far, &nobody), ["LORV"]);
        // A name whose start is a label: read short twice, whole once.
        let short = burst(
            &[
                &[("DIAMOND", 2.0)],
                &[("DIAMONDBACK", 2.0)],
                &[("DIAMOND", 2.0)],
            ],
            &nobody,
        );
        assert_eq!(names(&short, &nobody), ["DIAMONDBACK"]);
    }

    #[test]
    fn a_word_a_player_could_choose_needs_two_frames() {
        let nobody = |_: &str| false;
        for one in ["ANVIL", "ORIGI", "BEXALI", "_WRECKAGE"] {
            let b = burst(&[&[(one, 0.7)], &[], &[]], &nobody);
            assert!(names(&b, &nobody).is_empty(), "{one}");
            assert_eq!(names(&b, &|n| n == one), [one], "on a list");
            let b = burst(&[&[(one, 0.7)], &[(one, 0.7)], &[]], &nobody);
            assert_eq!(names(&b, &nobody), [one], "two frames read it alike");
        }
        // Any other name needs one frame, as ever.
        let b = burst(&[&[("OTTERLY", 0.7)], &[], &[]], &nobody);
        assert_eq!(names(&b, &nobody), ["OTTERLY"]);
        // A handle on a list that is shaped like a damaged serial counts.
        let b = burst(&[&[("P-9695-PW", 0.7)]], &|n| n == "P-9695-PW");
        assert_eq!(names(&b, &nobody), ["P-9695-PW"]);
        assert!(b.discarded.is_empty());
    }

    #[test]
    fn tally_sorts_reads_as_the_watcher_does() {
        let mut b = Burst::default();
        let frame = [
            contact("EXMPL0NAME", Some(1.5)),
            contact("EXMPL0NAME", None),
            contact("GOLD", Some(2.0)),
            contact("DIAMOND", Some(2.5)),
            contact("XY-1234-AB", Some(3.0)),
            contact("UNKNOWN", Some(4.0)),
            contact("!!", Some(5.0)),
        ];
        let named = b.tally(&frame, &|n| n == "GOLD");
        assert_eq!(named, 2, "the player and the listed world label");
        assert_eq!(b.accumulated[0].name, "EXMPL0NAME");
        assert_eq!((b.accumulated[0].cx, b.accumulated[0].cy), (25.0, 20.0));
        assert_eq!(b.accumulated[1].name, "GOLD");
        assert_eq!(b.unreadable, 1);
        assert_eq!(
            b.discarded,
            vec![
                (NameKind::WorldLabel, 1),
                (NameKind::ShipSerial, 1),
                (NameKind::UnknownContact, 1)
            ]
        );
        b.tally(&frame[..1], &|_| false);
        let r = b.resolve(1);
        assert_eq!(
            (r[0].name.as_str(), r[0].votes, r[0].total),
            ("EXMPL0NAME", 2, 2)
        );
        assert_eq!(b.per_frame, vec![2, 1]);
    }

    #[test]
    fn scan_areas_round_trip() {
        for a in ScanArea::ALL {
            assert_eq!(ScanArea::parse(a.name()), Some(a));
        }
        assert_eq!(ScanArea::parse("everything"), None);
    }
}
