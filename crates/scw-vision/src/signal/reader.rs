//! MiningSignalReader: the scanner's symbols found in a capture (the
//! search area while nothing is locked, a window round the signal once it
//! is), a signal's number cut out and read, and the box the label covers.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use crate::image::{Image, Rect};
use crate::pixel::FinderModel;

use super::boxread::{self, MiningBoxReader, with_commas};
use super::corners::{BoxCorners, Point2d};
use super::crop::{NumberCrop, number_end, pin_box, pin_digit_height};
use super::finder::{
    self as finding, MiningCandidate, MiningFind, MiningFinder, MiningPin, SignalKind,
};
use super::net::MiningReaderModel;
use super::pose::{focal_from_fov, row_direction};
use super::{Bgr, MiningSettings, PixelRect, clamp, round_even};

/// What a look found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignalState {
    /// No signal.
    None,
    /// A signal, its number not read (or not sure).
    Unreadable,
    /// A signal and its number.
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

/// One look (IRIS's `SignalRead`): the box the label covers in window
/// pixels and, if the number was read, its text ("12,345" for a sure
/// number, else the reader's tokens), value and colours.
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
    /// The symbol, in window pixels.
    pub pin: MiningPin,
    /// How likely the finder thought a number follows it (NaN: no look).
    pub has_number: f64,
    /// Where the number's end came from ("" when not looked for).
    pub end: &'static str,
    /// The number's band in window pixels (empty when not planned).
    pub read_area: PixelRect,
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
            pin: MiningPin::default(),
            has_number: f64::NAN,
            end: "",
            read_area: PixelRect::default(),
        }
    }

    pub fn found(&self) -> bool {
        matches!(self.state, SignalState::Signal | SignalState::Unreadable)
    }
}

/// A search (IRIS's `MiningSearch`): the look that locked, or the best
/// look when none did; its rank among the symbols that could hold a
/// number, how many there were, and the other looks read.
#[derive(Clone, Debug, PartialEq)]
pub struct MiningSearch {
    pub read: SignalRead,
    pub locked: bool,
    pub rank: usize,
    pub candidates: usize,
    pub others: Vec<(usize, SignalRead)>,
}

impl MiningSearch {
    pub fn nothing() -> Self {
        Self {
            read: SignalRead::nothing(),
            locked: false,
            rank: 0,
            candidates: 0,
            others: Vec::new(),
        }
    }

    /// How many looks were read.
    pub fn reads(&self) -> usize {
        usize::from(self.read.read) + self.others.iter().filter(|o| o.1.read).count()
    }
}

/// Where a tracked look expects the signal: its box's centre in window
/// pixels, its digits' height, and how far from the centre it may be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Expected {
    pub centre: Point2d,
    pub digit_height: f64,
    pub reach: f64,
}

/// MiningSignalReader.AreaShare: how much of the window `area` covers.
pub fn area_share(area: Rect, window_width: i32, window_height: i32) -> f64 {
    if window_width > 0 && window_height > 0 {
        clamp(
            area.w as f64 * area.h as f64 / (window_width as f64 * window_height as f64),
            0.0,
            1.0,
        )
    } else {
        0.0
    }
}

/// MiningSettings.SearchReads: how many symbols a search reads before it
/// gives up on a lock - more for a bigger share of the window.
pub fn search_reads(share: f64, s: &MiningSettings) -> usize {
    if share >= s.three_reads_share {
        3
    } else if share >= s.two_reads_share {
        2
    } else {
        1
    }
}

/// MiningSignalReader.SearchPad: the edge padding a search's finder gets
/// (half the halved picture's rows, at most FinderPadMaxPx).
pub fn search_pad(rows: usize, window_height: i32, s: &MiningSettings) -> usize {
    let halvings = finding::halvings(window_height, s.halve_from_height).min(30);
    ((rows >> halvings) / 2).min(s.finder_pad_max_px)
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

/// MiningSignalReader.Choose: the strongest map pin sure and big enough,
/// and (when the signal is `expected`) near enough to where it should be
/// and of about its size; `origin` is the picture's top left in the
/// window.
pub fn choose<'a>(
    candidates: &'a [MiningCandidate],
    s: &MiningSettings,
    min_digit: f64,
    origin: Point2d,
    expected: Option<Expected>,
) -> Option<&'a MiningCandidate> {
    candidates.iter().find(|c| {
        let digit = pin_digit_height(&c.pin, s);
        if c.kind != SignalKind::Pin || c.score < s.track_min_score || digit < min_digit {
            return false;
        }
        if let Some(e) = expected
            && e.digit_height > 0.0
        {
            let centre = pin_box(&c.pin, s).centre();
            let dx = centre.x + origin.x - e.centre.x;
            let dy = centre.y + origin.y - e.centre.y;
            let ratio = digit / e.digit_height;
            if (dx * dx + dy * dy).sqrt() > e.reach
                || ratio > s.track_size_ratio
                || ratio < 1.0 / s.track_size_ratio
            {
                return false;
            }
        }
        true
    })
}

/// MiningSignalReader.Pick: the map pins likely to hold a number and big
/// enough, looked at strongest first - at most `top` of them - until one
/// `locks`; else the first look.
pub fn pick(
    candidates: &[MiningCandidate],
    s: &MiningSettings,
    min_digit: f64,
    top: usize,
    mut look: impl FnMut(&MiningCandidate) -> SignalRead,
    locks: impl Fn(&SignalRead) -> bool,
) -> MiningSearch {
    let sized: Vec<&MiningCandidate> = candidates
        .iter()
        .filter(|c| {
            c.kind == SignalKind::Pin
                && c.has_number >= s.has_number_tau
                && pin_digit_height(&c.pin, s) >= min_digit
        })
        .collect();
    if sized.is_empty() {
        return MiningSearch::nothing();
    }
    let mut looked: Vec<(usize, SignalRead)> = Vec::new();
    for (i, c) in sized.iter().enumerate().take(top.max(1)) {
        let read = look(c);
        if locks(&read) {
            return MiningSearch {
                read,
                locked: true,
                rank: i + 1,
                candidates: sized.len(),
                others: looked,
            };
        }
        looked.push((i + 1, read));
    }
    let first = looked.remove(0).1;
    MiningSearch {
        read: first,
        locked: false,
        rank: 1,
        candidates: sized.len(),
        others: looked,
    }
}

const MAX_FINDERS: usize = 4;

/// The finder and the reader, with a finder kept for each capture size,
/// window and padding.
pub struct MiningSignalReader {
    pub settings: MiningSettings,
    model: Option<Arc<FinderModel>>,
    finders: HashMap<(usize, usize, u32, usize), MiningFinder>,
    reader: Option<MiningBoxReader>,
    /// The game's vertical field of view (degrees; NaN for the settings'
    /// default).
    pub game_fov_degrees: f64,
    /// The finder's and reader's time on the last look (ms; NaN for what
    /// did not run).
    pub last_ms: (f64, f64),
}

impl MiningSignalReader {
    pub fn new(
        settings: MiningSettings,
        finder: Arc<FinderModel>,
        reader: Arc<MiningReaderModel>,
    ) -> Self {
        Self {
            settings,
            model: Some(finder),
            finders: HashMap::new(),
            reader: Some(MiningBoxReader::new(reader)),
            game_fov_degrees: f64::NAN,
            last_ms: (f64::NAN, f64::NAN),
        }
    }

    /// The last number crop the reader cut.
    pub fn crop(&self) -> Option<&Image<u8>> {
        self.reader.as_ref().map(|r| &r.crop)
    }

    /// MiningSignalReader.Search: the map pins in `image` (the capture of
    /// `region` of a `window_width` x `window_height` window) read,
    /// strongest first, until one `locks` (at most `top` reads).
    #[allow(clippy::too_many_arguments)]
    pub fn search(
        &mut self,
        image: &Image<u8>,
        region: Rect,
        window_width: i32,
        window_height: i32,
        top: usize,
        locks: impl Fn(&SignalRead) -> bool,
    ) -> MiningSearch {
        self.last_ms = (f64::NAN, f64::NAN);
        if image.is_empty() {
            return MiningSearch::nothing();
        }
        let started = Instant::now();
        let pad = search_pad(image.height, window_height, &self.settings);
        let Some(find) = self.candidates(image, window_height, pad) else {
            return MiningSearch::nothing();
        };
        let finder_ms = ms(started);
        let mut read_ms = f64::NAN;
        let s = self.settings.clone();
        let min_digit = self.min_digit(window_height);
        let search = pick(
            &find.candidates,
            &s,
            min_digit,
            top,
            |c| {
                let (found, ms) =
                    self.read_box(image, region, window_width, window_height, &find, c, true);
                if !ms.is_nan() {
                    read_ms = if read_ms.is_nan() { ms } else { read_ms + ms };
                }
                found
            },
            locks,
        );
        self.last_ms = (finder_ms, read_ms);
        search
    }

    /// MiningSignalReader.Track: the strongest map pin near where the
    /// signal is `expected`, read when `read`.
    pub fn track(
        &mut self,
        image: &Image<u8>,
        region: Rect,
        window_width: i32,
        window_height: i32,
        read: bool,
        expected: Option<Expected>,
    ) -> SignalRead {
        self.last_ms = (f64::NAN, f64::NAN);
        if image.is_empty() {
            return SignalRead::nothing();
        }
        let started = Instant::now();
        let Some(find) = self.candidates(image, window_height, 0) else {
            return SignalRead::nothing();
        };
        let finder_ms = ms(started);
        let origin = Point2d::new(region.x as f64, region.y as f64);
        let min_digit = self.min_digit(window_height);
        let Some(best) = choose(
            &find.candidates,
            &self.settings,
            min_digit,
            origin,
            expected,
        )
        .copied() else {
            self.last_ms = (finder_ms, f64::NAN);
            return SignalRead::nothing();
        };
        let (found, read_ms) = self.read_box(
            image,
            region,
            window_width,
            window_height,
            &find,
            &best,
            read,
        );
        self.last_ms = (finder_ms, read_ms);
        found
    }

    /// MiningSignalReader.Candidates: the finder's symbols and ends.
    fn candidates(
        &mut self,
        image: &Image<u8>,
        window_height: i32,
        pad: usize,
    ) -> Option<MiningFind> {
        let (tau, end_tau) = (
            self.settings.finder_tau,
            super::min(self.settings.end_tau, self.settings.end_second_tau),
        );
        let finder = self.finder(image.width, image.height, window_height, pad)?;
        Some(finder.find(image, tau, end_tau))
    }

    fn min_digit(&self, window_height: i32) -> f64 {
        self.settings.min_digit_px * window_height as f64 / 1440.0
    }

    /// MiningSignalReader.ReadBox: the look at `best` - its box, and when
    /// `read` and the finder thinks a number follows it, the number cut
    /// out along the HUD's row to its end and read. Also the reader's time
    /// (NaN when it did not run).
    #[allow(clippy::too_many_arguments)]
    fn read_box(
        &mut self,
        image: &Image<u8>,
        region: Rect,
        window_width: i32,
        window_height: i32,
        find: &MiningFind,
        best: &MiningCandidate,
        read: bool,
    ) -> (SignalRead, f64) {
        let s = &self.settings;
        let b = pin_box(&best.pin, s);
        let (rx, ry) = (region.x as f64, region.y as f64);
        let corners = b.offset(rx, ry);
        let mut found = SignalRead {
            state: SignalState::Unreadable,
            corners,
            signal_box: corners.bounds(),
            digit_height: pin_digit_height(&best.pin, s),
            score: best.score,
            pin: best.pin.offset(rx, ry),
            has_number: best.has_number,
            ..SignalRead::nothing()
        };
        if !read || self.reader.is_none() || !(best.has_number >= s.has_number_tau) {
            return (found, f64::NAN);
        }
        let fov = if self.game_fov_degrees.is_finite() {
            self.game_fov_degrees
        } else {
            s.default_fov_degrees
        };
        let origin = Point2d::new(rx, ry);
        let place = Point2d::new(rx + best.pin.centre.x, ry + best.pin.centre.y);
        let row = row_direction(
            place,
            window_width,
            window_height,
            focal_from_fov(fov, window_height),
            s.hud_elevation_degrees,
        );
        let (end, source) = number_end(best, find, row, s.finder_tau, s.end_tau, s.end_second_tau);
        found.end = source.as_str();
        let Some(crop) = NumberCrop::plan(
            &best.pin,
            end,
            origin,
            window_width,
            window_height,
            fov,
            s.hud_elevation_degrees,
        )
        .filter(|c| c.width as i64 * c.height as i64 <= s.read_max_pixels as i64) else {
            return (found, f64::NAN);
        };
        found.read_area = bounds(&crop.band(), region);
        if !crop.band_inside(image.width, image.height) {
            return (found, f64::NAN);
        }
        let started = Instant::now();
        let reader = self.reader.as_mut().expect("the reader");
        let tokens = reader.read(image, &crop);
        let colours = tokens
            .as_ref()
            .map(|_| boxread::colours(image, &best.pin, end, &b))
            .unwrap_or_default();
        let ms = ms(started);
        let Some(tokens) = tokens else {
            return (found, ms);
        };
        let s = &self.settings;
        let number = boxread::number(&tokens);
        let value = number.as_ref().and_then(|(text, margin)| {
            boxread::value(text, *margin, s.pixel_min_margin_nats, s.max_digits)
        });
        (
            SignalRead {
                state: if value.is_some() {
                    SignalState::Signal
                } else {
                    SignalState::Unreadable
                },
                text: value
                    .map(with_commas)
                    .unwrap_or_else(|| boxread::token_text(&tokens)),
                value,
                text_colour: colours.0,
                back_colour: colours.1,
                min_margin: number.map_or(f64::NAN, |n| n.1),
                read: true,
                ..found
            },
            ms,
        )
    }

    /// MiningSignalReader.Finder: the finder for this picture size, window
    /// and padding (at most four kept).
    fn finder(
        &mut self,
        width: usize,
        height: usize,
        window_height: i32,
        pad: usize,
    ) -> Option<&mut MiningFinder> {
        let model = self.model.as_ref()?;
        let halvings = finding::halvings(window_height, self.settings.halve_from_height);
        let key = (width, height, halvings, pad);
        if !self.finders.contains_key(&key) {
            if !finding::fits(width, height, halvings) {
                return None;
            }
            if self.finders.len() >= MAX_FINDERS {
                self.finders.clear();
            }
            let finder = MiningFinder::new(model.clone(), width, height, halvings, pad)?;
            self.finders.insert(key, finder);
        }
        self.finders.get_mut(&key)
    }
}

/// MiningSignalReader.Bounds: the whole pixels round `points`, in window
/// pixels (empty when a point is not finite).
fn bounds(points: &[Point2d], region: Rect) -> PixelRect {
    let (mut left, mut top) = (f64::INFINITY, f64::INFINITY);
    let (mut right, mut bottom) = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for p in points {
        left = super::min(left, p.x);
        top = super::min(top, p.y);
        right = super::max(right, p.x);
        bottom = super::max(bottom, p.y);
    }
    if !left.is_finite() || !top.is_finite() || !right.is_finite() || !bottom.is_finite() {
        return PixelRect::default();
    }
    let (rx, ry) = (region.x as f64, region.y as f64);
    let (l, t) = (left.floor() + rx, top.floor() + ry);
    PixelRect::new(l, t, right.ceil() + rx - l, bottom.ceil() + ry - t)
}

fn ms(started: Instant) -> f64 {
    started.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boundary_sits_about_the_middle() {
        let a = boundary_area(2560, 1440, 400, 600, 440);
        assert_eq!(a, PixelRect::new(1060.0, 400.0, 440.0, 200.0));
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

    #[test]
    fn bigger_areas_read_more_symbols() {
        let s = MiningSettings::default();
        assert_eq!(search_reads(0.1, &s), 1);
        assert_eq!(search_reads(0.2, &s), 2);
        assert_eq!(search_reads(0.5, &s), 3);
        assert_eq!(search_pad(200, 1440, &s), 100);
        assert_eq!(search_pad(1440, 1440, &s), 128);
        assert_eq!(search_pad(400, 4320, &s), 100);
    }
}
