//! A whole frame read with IRIS 2.2, as sc-watch reads one: the finder over
//! the scan area (ScanWorker.ScanByFinder), the plates IRIS would start
//! tracking - a name row above, a score of 0.5 or more, the centre inside
//! the scan region - in IRIS's order, each read from the crop IRIS reads a
//! new plate from (RegionPlanner.CropAt, PixelReadPath.Read).
//!
//! What IRIS does next - following plates from frame to frame, voting the
//! reads of one plate - sc-watch does its own way (bursts and votes), so it
//! stops here. And IRIS starts at most three plates a pass; sc-watch reads
//! every plate of the frame it was asked to read.

use std::collections::HashMap;
use std::sync::Arc;

use super::PixelModels;
use super::colour::IRect;
use super::finder::{FinderCandidate, FinderPass};
use super::path::{BoxF, Crop, PlateRead, ReadPath, ReadTrace, crop_at};
use super::reader::PixelReader;
use crate::iris::{DetectorSettings, ScanGeometry};
use crate::{Image, Rect};

/// The least score a plate is read at (LiveSettings.FinderBirthScoreMin),
/// and the bands scores are ordered in (FinderBirthScoreBand).
pub const BIRTH_SCORE_MIN: f64 = 0.5;
pub const BIRTH_SCORE_BAND: f64 = 0.1;

/// A plate the scan found, in frame pixels; `skip` says why it is not read
/// ("outside", "norows", "low"), empty when it is.
#[derive(Clone, Debug, PartialEq)]
pub struct FramePlate {
    pub candidate: FinderCandidate,
    pub line: BoxF,
    pub skip: &'static str,
}

/// What the scan of one frame found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrameScan {
    /// The part of the frame scanned, and the finder's area of it.
    pub capture: Rect,
    pub area: Rect,
    /// The scan region (left, top, right, bottom), frame pixels.
    pub region: (f64, f64, f64, f64),
    pub centre: (f64, f64),
    pub fits: bool,
    pub plates: Vec<FramePlate>,
}

impl FrameScan {
    /// The plates to read, in IRIS's order: by score band, then nearest the
    /// scan's centre, then as found.
    pub fn order(&self) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.plates.len())
            .filter(|&i| self.plates[i].skip.is_empty())
            .collect();
        let band =
            |i: usize| (self.plates[i].candidate.score as f64 / BIRTH_SCORE_BAND + 1e-6).floor();
        let dist = |i: usize| {
            let b = self.plates[i].line;
            let dx = b.x + b.w / 2.0 - self.centre.0;
            let dy = b.y + b.h / 2.0 - self.centre.1;
            (dx * dx + dy * dy).sqrt()
        };
        idx.sort_by(|&a, &b| {
            band(b)
                .partial_cmp(&band(a))
                .unwrap()
                .then(dist(a).partial_cmp(&dist(b)).unwrap())
                .then(a.cmp(&b))
        });
        idx
    }
}

/// One plate's read.
#[derive(Clone, Debug, PartialEq)]
pub struct PlateOutcome {
    /// Its place in [`FrameScan::plates`].
    pub index: usize,
    pub line: BoxF,
    pub crop: Option<IRect>,
    pub read: PlateRead,
    pub trace: ReadTrace,
}

/// Reads frames with IRIS 2.2 over one scan area.
pub struct PixelFrame {
    boundary: (f64, f64, f64, f64),
    scan: FinderPass,
    path: ReadPath,
    geometry: HashMap<(usize, usize), Option<ScanGeometry>>,
}

impl PixelFrame {
    /// `boundary`: (left, top, right, bottom) fractions of the frame, as
    /// [`crate::iris::boundary_from_percents`] gives.
    pub fn new(models: &PixelModels, boundary: (f64, f64, f64, f64)) -> Self {
        PixelFrame {
            boundary,
            scan: FinderPass::new(models.finder.clone()),
            path: ReadPath::new(
                FinderPass::new(models.finder.clone()),
                PixelReader::new(models.reader.clone()),
            ),
            geometry: HashMap::new(),
        }
    }

    pub fn models_reader(&self) -> Arc<super::ReaderModel> {
        self.path.reader.model.clone()
    }

    /// The plates in a frame (the game window), without reading them.
    pub fn scan(&mut self, frame: &Image<u8>) -> FrameScan {
        let (w, h) = (frame.width, frame.height);
        let boundary = self.boundary;
        let geo = self
            .geometry
            .entry((w, h))
            .or_insert_with(|| {
                ScanGeometry::create(
                    w as i32,
                    h as i32,
                    &DetectorSettings::default(),
                    Some(boundary),
                )
            })
            .clone();
        let Some(geo) = geo else {
            return FrameScan::default();
        };
        let cap = geo.capture;
        let (aw, ah) = (cap.w & !1, cap.h & !1);
        let s = &geo.settings;
        let region = (
            cap.x as f64 + s.region_left * cap.w as f64,
            cap.y as f64 + s.region_top * cap.h as f64,
            cap.x as f64 + s.region_right * cap.w as f64,
            cap.y as f64 + s.region_bottom * cap.h as f64,
        );
        let (l, t, r, b) = boundary;
        let mut out = FrameScan {
            capture: cap,
            area: Rect::new(0, 0, aw, ah),
            region,
            centre: ((l + r) / 2.0 * w as f64, (t + b) / 2.0 * h as f64),
            fits: false,
            plates: Vec::new(),
        };
        if aw < 2 || ah < 2 || !self.scan.fits(aw as usize, ah as usize, h) {
            return out;
        }
        out.fits = true;
        let part = frame.crop(cap.x as usize, cap.y as usize, aw as usize, ah as usize);
        for c in self.scan.run(&part, h) {
            let c = c.offset(cap.x as f64, cap.y as f64);
            let line = BoxF::new(c.x, c.y, c.w, c.h);
            let (cx, cy) = (line.x + line.w / 2.0, line.y + line.h / 2.0);
            let skip = if cx < region.0 || cx > region.2 || cy < region.1 || cy > region.3 {
                "outside"
            } else if c.rows < 1 {
                "norows"
            } else if (c.score as f64) < BIRTH_SCORE_MIN {
                "low"
            } else {
                ""
            };
            out.plates.push(FramePlate {
                candidate: c,
                line,
                skip,
            });
        }
        out
    }

    /// Every plate in the frame, read.
    pub fn read(&mut self, frame: &Image<u8>) -> (FrameScan, Vec<PlateOutcome>) {
        let scan = self.scan(frame);
        let (w, h) = (frame.width, frame.height);
        let scale = h as f64 / 1440.0;
        let margin = self.path.settings.read_margin_px * scale;
        let mut reads = Vec::new();
        for i in scan.order() {
            let line = scan.plates[i].line;
            let Some(crop) = crop_at(line, margin, w, h) else {
                reads.push(PlateOutcome {
                    index: i,
                    line,
                    crop: None,
                    read: PlateRead {
                        class: super::ReadClass::Unclear,
                        reason: super::path::NO_FIT,
                        name: None,
                        o0: Vec::new(),
                        anchor: None,
                        rows: Vec::new(),
                        colour: None,
                        min_margin: f64::NAN,
                        margins: Vec::new(),
                    },
                    trace: ReadTrace::default(),
                });
                continue;
            };
            let image = frame.crop(
                crop.x as usize,
                crop.y as usize,
                crop.w as usize,
                crop.h as usize,
            );
            let (read, trace) = self.path.read(
                &Crop {
                    image: &image,
                    origin: crop,
                },
                line,
                line.h,
                h,
            );
            reads.push(PlateOutcome {
                index: i,
                line,
                crop: Some(crop),
                read,
                trace,
            });
        }
        (scan, reads)
    }
}
