//! MiningSignalReader: the box looked for in a capture (the search area
//! while nothing is locked, a window round the box once it is) and, when
//! asked, read.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use crate::image::{Image, Rect};
use crate::pixel::{FinderModel, ReaderModel};

use super::boxread::{self, CAP_SHARE, MiningBoxReader, with_commas};
use super::corners::{BoxCorners, Point2d};
use super::finder::{MiningCandidate, MiningFinder};
use super::{Bgr, MiningSettings, PixelRect, clamp, round_even};

/// What a look found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalState {
    /// No box.
    None,
    /// A box, its number not read (or not sure).
    Unreadable,
    /// A box and its number.
    Signal,
}

impl SignalState {
    pub fn as_str(self) -> &'static str {
        match self {
            SignalState::None => "None",
            SignalState::Unreadable => "Unreadable",
            SignalState::Signal => "Signal",
        }
    }
}

/// One look (IRIS's `SignalRead`): the box in window pixels and, if it was
/// read, its text ("12,345" for a sure number, else the reader's own),
/// value and colours.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalRead {
    pub state: SignalState,
    pub text: String,
    pub value: Option<i32>,
    pub corners: BoxCorners,
    pub signal_box: PixelRect,
    pub digit_height: f64,
    pub text_colour: Bgr,
    pub back_colour: Bgr,
    pub score: f64,
    pub min_margin: f64,
    /// The reader ran.
    pub read: bool,
}

impl SignalRead {
    pub fn nothing() -> Self {
        Self {
            state: SignalState::None,
            text: String::new(),
            value: None,
            corners: BoxCorners::default(),
            signal_box: PixelRect::default(),
            digit_height: 0.0,
            text_colour: Bgr::default(),
            back_colour: Bgr::default(),
            score: f64::NAN,
            min_margin: f64::NAN,
            read: false,
        }
    }

    pub fn found(&self) -> bool {
        matches!(self.state, SignalState::Signal | SignalState::Unreadable)
    }
}

/// Where a tracked look expects the box: its centre in window pixels, its
/// digits' height, and how far from the centre it may be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expected {
    pub centre: Point2d,
    pub digit_height: f64,
    pub reach: f64,
}

/// MiningSignalReader.SearchArea: the settings' share of the window.
pub fn search_area(window_width: i32, window_height: i32, s: &MiningSettings) -> PixelRect {
    let (w, h) = (window_width as f64, window_height as f64);
    let left = round_even(s.search_left * w);
    let top = round_even(s.search_top * h);
    PixelRect::new(
        left,
        top,
        round_even(s.search_right * w) - left,
        round_even(s.search_bottom * h) - top,
    )
}

/// MiningSignalReader.BoundaryArea: the tracking boundary in this window.
pub fn boundary_area(
    window_width: i32,
    window_height: i32,
    top_px: i32,
    bottom_px: i32,
    width_px: i32,
) -> PixelRect {
    let (ww, wh) = (window_width as f64, window_height as f64);
    let scale = wh / 1440.0;
    let half = width_px as f64 * scale / 2.0;
    let left = round_even(ww / 2.0 - half).max(0.0);
    let right = round_even(ww / 2.0 + half).min(ww);
    let top = clamp(round_even(top_px as f64 * scale), 0.0, wh);
    let bottom = clamp(round_even(bottom_px as f64 * scale), top, wh);
    PixelRect::new(left, top, (right - left).max(0.0), bottom - top)
}

/// MiningSignalReader.TrackWindow: the settings' track size round
/// `centre`, kept inside the window.
pub fn track_window(
    centre: Point2d,
    window_width: i32,
    window_height: i32,
    s: &MiningSettings,
) -> PixelRect {
    let (ww, wh) = (window_width as f64, window_height as f64);
    let scale = wh / 1440.0;
    let width = ww.min(round_even(s.track_width * scale));
    let height = wh.min(round_even(s.track_height * scale));
    let left = clamp(round_even(centre.x - width / 2.0), 0.0, ww - width);
    let top = clamp(round_even(centre.y - height / 2.0), 0.0, wh - height);
    PixelRect::new(left, top, width, height)
}

/// RegionPlanner.ToWindowRect: an area as the capture takes it, its edges
/// rounded and kept inside the window.
pub fn to_window_rect(r: PixelRect, window_width: i32, window_height: i32) -> Rect {
    let edge = |v: f64, hi: i32| (round_even(v) as i32).clamp(0, hi);
    let (x0, y0) = (edge(r.x, window_width), edge(r.y, window_height));
    let (x1, y1) = (
        edge(r.x + r.w, window_width),
        edge(r.y + r.h, window_height),
    );
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

const MAX_FINDERS: usize = 4;

/// The finder and the reader, with a finder kept for each capture size.
pub struct MiningSignalReader {
    pub settings: MiningSettings,
    model: Option<Arc<FinderModel>>,
    finders: HashMap<(usize, usize, usize), MiningFinder>,
    reader: Option<MiningBoxReader>,
    /// The finder's and reader's time on the last look (ms; NaN for what
    /// did not run).
    pub last_ms: (f64, f64),
    /// The last candidates the finder gave (window pixels).
    pub last_candidates: Vec<MiningCandidate>,
}

impl MiningSignalReader {
    pub fn new(
        settings: MiningSettings,
        finder: Arc<FinderModel>,
        reader: Arc<ReaderModel>,
    ) -> Self {
        Self {
            settings,
            model: Some(finder),
            finders: HashMap::new(),
            reader: Some(MiningBoxReader::new(reader)),
            last_ms: (f64::NAN, f64::NAN),
            last_candidates: Vec::new(),
        }
    }

    /// The last box the reader straightened.
    pub fn canvas(&self) -> Option<&Image<u8>> {
        self.reader.as_ref().map(|r| &r.canvas)
    }

    /// MiningSignalReader.Search: the strongest box in `image` (the capture
    /// of `region` of a window `window_height` lines tall), read.
    pub fn search(&mut self, image: &Image<u8>, region: Rect, window_height: usize) -> SignalRead {
        self.look(image, region, window_height, true, None)
    }

    /// MiningSignalReader.Track: the strongest box near where it is
    /// `expected`, read when `read`.
    pub fn track(
        &mut self,
        image: &Image<u8>,
        region: Rect,
        window_height: usize,
        read: bool,
        expected: Option<Expected>,
    ) -> SignalRead {
        self.look(image, region, window_height, read, expected)
    }

    fn look(
        &mut self,
        image: &Image<u8>,
        region: Rect,
        window_height: usize,
        read: bool,
        expected: Option<Expected>,
    ) -> SignalRead {
        self.last_ms = (f64::NAN, f64::NAN);
        self.last_candidates.clear();
        if image.is_empty() {
            return SignalRead::nothing();
        }
        let started = Instant::now();
        let s = self.settings.clone();
        let Some(finder) = self.finder(image.width, image.height, window_height) else {
            return SignalRead::nothing();
        };
        let candidates = finder.find(image, s.finder_tau);
        let finder_ms = ms(started);
        self.last_candidates = candidates
            .iter()
            .map(|c| MiningCandidate {
                corners: c.corners.offset(region.x as f64, region.y as f64),
                ..*c
            })
            .collect();
        if candidates.is_empty() {
            self.last_ms = (finder_ms, f64::NAN);
            return SignalRead::nothing();
        }
        let min_digit = s.min_digit_px * window_height as f64 / 1440.0;
        let chosen = candidates.iter().find(|c| {
            let digit = c.corners.height() * CAP_SHARE;
            if digit < min_digit {
                return false;
            }
            if let Some(e) = expected
                && e.digit_height > 0.0
            {
                let centre = c.corners.centre();
                let dx = centre.x + region.x as f64 - e.centre.x;
                let dy = centre.y + region.y as f64 - e.centre.y;
                let ratio = digit / e.digit_height;
                if (dx * dx + dy * dy).sqrt() > e.reach
                    || ratio > s.track_size_ratio
                    || ratio < 1.0 / s.track_size_ratio
                {
                    return false;
                }
            }
            true
        });
        let Some(best) = chosen.copied() else {
            self.last_ms = (finder_ms, f64::NAN);
            return SignalRead::nothing();
        };
        let corners = best.corners.offset(region.x as f64, region.y as f64);
        let height = best.corners.height();
        let found = SignalRead {
            state: SignalState::Unreadable,
            corners,
            signal_box: corners.bounds(),
            digit_height: height * CAP_SHARE,
            score: best.score,
            ..SignalRead::nothing()
        };
        let Some(reader) = self.reader.as_mut() else {
            self.last_ms = (finder_ms, f64::NAN);
            return found;
        };
        if !read || best.off || !best.corners.inside(image.width, image.height) {
            self.last_ms = (finder_ms, f64::NAN);
            return found;
        }
        let started = Instant::now();
        let padded = padded(&best.corners, height * CAP_SHARE, s.read_pad_left_lines);
        let result = reader.read(image, &padded);
        self.last_ms = (finder_ms, ms(started));
        let Some(r) = result else {
            return found;
        };
        let value = boxread::value(&r.text, r.min_margin, s.pixel_min_margin_nats, s.max_digits);
        SignalRead {
            state: if value.is_some() {
                SignalState::Signal
            } else {
                SignalState::Unreadable
            },
            text: value.map(with_commas).unwrap_or(r.text),
            value,
            text_colour: r.text_colour,
            back_colour: r.back_colour,
            min_margin: r.min_margin,
            read: true,
            ..found
        }
    }

    fn finder(
        &mut self,
        width: usize,
        height: usize,
        window_height: usize,
    ) -> Option<&mut MiningFinder> {
        let model = self.model.as_ref()?;
        let key = (width, height, window_height);
        if !self.finders.contains_key(&key) {
            if !model.fits(width, height, window_height) {
                return None;
            }
            if self.finders.len() >= MAX_FINDERS {
                self.finders.clear();
            }
            let finder = MiningFinder::new(model.clone(), width, height, window_height)?;
            self.finders.insert(key, finder);
        }
        self.finders.get_mut(&key)
    }
}

/// MiningSignalReader.Padded: the box's left edge moved out by `lines`
/// digit heights.
fn padded(b: &BoxCorners, digit_height: f64, lines: f64) -> BoxCorners {
    let pad = lines * digit_height;
    if pad <= 0.0 {
        return *b;
    }
    let back = |right: Point2d, left: Point2d| {
        let (dx, dy) = (left.x - right.x, left.y - right.y);
        let length = (dx * dx + dy * dy).sqrt();
        if length < 1e-6 {
            left
        } else {
            Point2d::new(left.x + dx / length * pad, left.y + dy / length * pad)
        }
    };
    BoxCorners {
        top_left: back(b.top_right, b.top_left),
        bottom_left: back(b.bottom_right, b.bottom_left),
        ..*b
    }
}

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boundary_sits_about_the_middle() {
        let a = boundary_area(2560, 1440, 400, 600, 300);
        assert_eq!(a, PixelRect::new(1130.0, 400.0, 300.0, 200.0));
        let b = boundary_area(1920, 1080, 400, 600, 300);
        assert_eq!(b, PixelRect::new(848.0, 300.0, 224.0, 150.0));
    }

    #[test]
    fn the_track_window_stays_in_the_window() {
        let s = MiningSettings::default();
        let a = track_window(Point2d::new(10.0, 10.0), 2560, 1440, &s);
        assert_eq!(a, PixelRect::new(0.0, 0.0, 640.0, 320.0));
        let b = track_window(Point2d::new(2550.0, 1430.0), 2560, 1440, &s);
        assert_eq!(b, PixelRect::new(1920.0, 1120.0, 640.0, 320.0));
    }
}
