//! Where the mining reader looks: the number's crop (NumberCrop - a band
//! from the symbol's right edge to the number's end, three digits' margin
//! round it, scaled to sixteen-pixel digits and straightened where the HUD
//! turns or slants), the number's end (NumberEnd - the farthest end
//! keypoint along the row before the next symbol), and the box the label
//! covers (PinBox).

use crate::cv::{resize_linear_to, warp_perspective_inverse};
use crate::image::Image;

use super::corners::{BoxCorners, Point2d};
use super::finder::{MiningCandidate, MiningFind, MiningPin};
use super::pose::{focal_from_fov, rectify, turn_slant};
use super::{MiningSettings, clamp, round_even};

/// The digits' height as a share of the symbol's.
pub const DIGIT_SHARE: f64 = 0.518;
/// How far the digits' middle sits below the symbol's, as a share of its
/// height.
pub const DROP_SHARE: f64 = 0.059;
/// The margin round the number, in digit heights.
pub const MARGIN_DIGITS: f64 = 3.0;
/// How much a position byte moves a digit height.
pub const POSITION_STEP: f64 = 8.0;
/// The digit height the crop is scaled to, at most this many times.
pub const AIM_DIGIT_PX: f64 = 16.0;
pub const MAX_FACTOR: f64 = 3.0;
/// The crop is straightened when the HUD turns or slants this much.
pub const STRAIGHTEN_DEGREES: f64 = 5.0;
pub const LEAST_DIGIT_PX: f64 = 1.5;

/// The crop rule a mining reader file names, in its order.
pub const RULE: [f64; 7] = [
    DIGIT_SHARE,
    DROP_SHARE,
    MARGIN_DIGITS,
    POSITION_STEP,
    AIM_DIGIT_PX,
    MAX_FACTOR,
    STRAIGHTEN_DEGREES,
];

/// NumberCrop: the number's band and the crop round it, in the picture's
/// pixels (or the straightened panel's, when `straightened`).
#[derive(Clone, Debug, PartialEq)]
pub struct NumberCrop {
    pub straightened: bool,
    pub turn: f64,
    pub slant: f64,
    pub start: f64,
    pub end: f64,
    pub line: f64,
    pub digit: f64,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub width: i32,
    pub height: i32,
    /// The straightened panel to the picture, row by row.
    pub to_picture: Option<[f64; 9]>,
}

impl NumberCrop {
    pub fn factor_x(&self) -> f64 {
        self.width as f64 / (self.right - self.left) as f64
    }

    pub fn factor_y(&self) -> f64 {
        self.height as f64 / (self.bottom - self.top) as f64
    }

    /// The number's start in the crop's pixels.
    pub fn start_x(&self) -> f64 {
        (self.start - self.left as f64 + 0.5) * self.factor_x() - 0.5
    }

    /// The digits' middle line in the crop's pixels.
    pub fn line_y(&self) -> f64 {
        (self.line - self.top as f64 + 0.5) * self.factor_y() - 0.5
    }

    pub fn digit_height(&self) -> f64 {
        self.digit * self.factor_y()
    }

    /// NumberCrop.Plan: the crop for `symbol` and its number's `end` (both
    /// in the picture, whose top left is at `origin` in a window
    /// `window_width` x `window_height`). None when the symbol is too
    /// small or the numbers are out of reach.
    #[allow(clippy::too_many_arguments)]
    pub fn plan(
        symbol: &MiningPin,
        end: Point2d,
        origin: Point2d,
        window_width: i32,
        window_height: i32,
        fov_degrees: f64,
        elevation_degrees: f64,
    ) -> Option<NumberCrop> {
        let (cx, cy) = (symbol.centre.x, symbol.centre.y);
        let (mut end_x, mut end_y) = (end.x, end.y);
        let place = Point2d::new(origin.x + cx, origin.y + cy);
        let focal = focal_from_fov(fov_degrees, window_height);
        let (turn, slant) =
            turn_slant(place, window_width, window_height, focal, elevation_degrees)
                .unwrap_or((0.0, 0.0));
        let mut to_picture = None;
        if (turn.abs() >= STRAIGHTEN_DEGREES || slant.abs() >= STRAIGHTEN_DEGREES)
            && let Some(r) = rectify(place, window_width, window_height, focal, elevation_degrees)
        {
            let m = shifted(&r, -origin.x, -origin.y, -cx, -cy);
            let inverse = inverse(&m)?;
            let unit = inverse[6] * cx + inverse[7] * cy + inverse[8];
            if !(unit.abs() > 0.0) || !unit.is_finite() {
                return None;
            }
            let framed = front(&inverse.map(|v| v / unit), end_x, end_y)?;
            (end_x, end_y) = (framed.x, framed.y);
            to_picture = Some(m);
        }
        let digit = DIGIT_SHARE * symbol.height;
        if !digit.is_finite()
            || !symbol.width.is_finite()
            || !end_x.is_finite()
            || !end_y.is_finite()
            || !cx.is_finite()
            || !cy.is_finite()
            || !(digit >= LEAST_DIGIT_PX)
        {
            return None;
        }
        let start = cx + symbol.width / 2.0;
        let band_end = super::max(end_x, start);
        let line = cy + DROP_SHARE * symbol.height;
        let left = round_even(start - MARGIN_DIGITS * digit + 0.5);
        let top = round_even(line - (MARGIN_DIGITS + 0.5) * digit + 0.5);
        let right = round_even(band_end + MARGIN_DIGITS * digit + 0.5);
        let bottom = round_even(line + (MARGIN_DIGITS + 0.5) * digit + 0.5);
        if !(left.abs() < 1e6)
            || !(top.abs() < 1e6)
            || !(right > left)
            || !(bottom > top)
            || !(right - left < 1e5)
            || !(bottom - top < 1e5)
        {
            return None;
        }
        let factor = clamp(AIM_DIGIT_PX / digit, 1.0, MAX_FACTOR);
        Some(NumberCrop {
            straightened: to_picture.is_some(),
            turn,
            slant,
            start,
            end: band_end,
            line,
            digit,
            left: left as i32,
            top: top as i32,
            right: right as i32,
            bottom: bottom as i32,
            width: ((right - left) * factor + 0.5).floor() as i32,
            height: ((bottom - top) * factor + 0.5).floor() as i32,
            to_picture,
        })
    }

    /// NumberCrop.InPicture: a point of the (straightened) crop's frame in
    /// the picture.
    pub fn in_picture(&self, x: f64, y: f64) -> Point2d {
        self.to_picture
            .as_ref()
            .and_then(|m| apply(m, x, y))
            .unwrap_or(Point2d::new(x, y))
    }

    /// NumberCrop.Band: the number's band's corners in the picture.
    pub fn band(&self) -> [Point2d; 4] {
        let (up, down) = (self.line - self.digit / 2.0, self.line + self.digit / 2.0);
        [
            self.in_picture(self.start, up),
            self.in_picture(self.end, up),
            self.in_picture(self.end, down),
            self.in_picture(self.start, down),
        ]
    }

    /// NumberCrop.BandInside: the band within a `width` x `height`
    /// picture's pixel centres.
    pub fn band_inside(&self, width: usize, height: usize) -> bool {
        let (w, h) = ((width as i32 - 1) as f64, (height as i32 - 1) as f64);
        self.band()
            .iter()
            .all(|p| p.x >= 0.0 && p.x <= w && p.y >= 0.0 && p.y <= h)
    }

    /// NumberCrop.Cut: the crop from the picture, `width` x `height` -
    /// warped when straightened, else cut (the picture's edge repeated
    /// past it) and scaled. None when it misses the picture.
    pub fn cut(&self, image: &Image<u8>) -> Option<Image<u8>> {
        if image.is_empty() || self.width < 1 || self.height < 1 {
            return None;
        }
        let (width, height) = (self.width as usize, self.height as usize);
        if let Some(m) = &self.to_picture {
            let (fx, fy) = (self.factor_x(), self.factor_y());
            let shift_x = self.left as f64 + 0.5 / fx - 0.5;
            let shift_y = self.top as f64 + 0.5 / fy - 0.5;
            let mut map = [0f64; 9];
            for r in 0..3 {
                map[3 * r] = m[3 * r] / fx;
                map[3 * r + 1] = m[3 * r + 1] / fy;
                map[3 * r + 2] = m[3 * r] * shift_x + m[3 * r + 1] * shift_y + m[3 * r + 2];
            }
            return Some(warp_perspective_inverse(image, &map, width, height));
        }
        let (cols, rows) = (image.width as i32, image.height as i32);
        let (x0, y0) = (self.left.max(0), self.top.max(0));
        let (x1, y1) = (cols.min(self.right), rows.min(self.bottom));
        if x1 <= x0 || y1 <= y0 {
            return None;
        }
        let part = image.crop(
            x0 as usize,
            y0 as usize,
            (x1 - x0) as usize,
            (y1 - y0) as usize,
        );
        let whole = x0 == self.left && y0 == self.top && x1 == self.right && y1 == self.bottom;
        let same = self.width == self.right - self.left && self.height == self.bottom - self.top;
        if whole && same {
            return Some(part);
        }
        let source = if whole {
            part
        } else {
            let bordered = replicate_border(
                &part,
                (y0 - self.top) as usize,
                (self.bottom - y1) as usize,
                (x0 - self.left) as usize,
                (self.right - x1) as usize,
            );
            if same {
                return Some(bordered);
            }
            bordered
        };
        Some(resize_linear_to(&source, width, height))
    }
}

/// NumberCrop.PositionByte: how far `at` is from `from`, eight a digit
/// height about 128.
pub fn position_byte(at: i64, from: f64, digit_height: f64) -> u8 {
    clamp(
        round_even(128.0 + POSITION_STEP * (at as f64 - from) / digit_height),
        0.0,
        255.0,
    ) as u8
}

/// `cv::copyMakeBorder(src, top, bottom, left, right, BORDER_REPLICATE |
/// BORDER_ISOLATED)`: the picture's edge pixels repeated outwards.
pub fn replicate_border(
    src: &Image<u8>,
    top: usize,
    bottom: usize,
    left: usize,
    right: usize,
) -> Image<u8> {
    let cn = src.channels;
    let (w, h) = (src.width + left + right, src.height + top + bottom);
    let mut out = Image::new(w, h, cn);
    for y in 0..h {
        let sy = y.saturating_sub(top).min(src.height - 1);
        let from = src.row(sy);
        let row = out.row_mut(y);
        for x in 0..w {
            let sx = x.saturating_sub(left).min(src.width - 1);
            row[x * cn..x * cn + cn].copy_from_slice(&from[sx * cn..sx * cn + cn]);
        }
    }
    out
}

/// NumberCrop.Shifted: `m` with the picture moved by (`ax`, `ay`) and the
/// panel's frame by (`bx`, `by`).
fn shifted(m: &[f64; 9], ax: f64, ay: f64, bx: f64, by: f64) -> [f64; 9] {
    let mut r = [0f64; 9];
    for c in 0..3 {
        r[c] = m[c] + ax * m[6 + c];
        r[3 + c] = m[3 + c] + ay * m[6 + c];
        r[6 + c] = m[6 + c];
    }
    for row in 0..3 {
        r[3 * row + 2] += r[3 * row] * bx + r[3 * row + 1] * by;
    }
    r
}

/// NumberCrop.Inverse: by cofactors (None when singular).
fn inverse(m: &[f64; 9]) -> Option<[f64; 9]> {
    let c0 = m[4] * m[8] - m[5] * m[7];
    let c1 = m[5] * m[6] - m[3] * m[8];
    let c2 = m[3] * m[7] - m[4] * m[6];
    let det = m[0] * c0 + m[1] * c1 + m[2] * c2;
    if !det.is_finite() || det == 0.0 {
        return None;
    }
    Some([
        c0 / det,
        (m[2] * m[7] - m[1] * m[8]) / det,
        (m[1] * m[5] - m[2] * m[4]) / det,
        c1 / det,
        (m[0] * m[8] - m[2] * m[6]) / det,
        (m[2] * m[3] - m[0] * m[5]) / det,
        c2 / det,
        (m[1] * m[6] - m[0] * m[7]) / det,
        (m[0] * m[4] - m[1] * m[3]) / det,
    ])
}

fn apply(m: &[f64; 9], x: f64, y: f64) -> Option<Point2d> {
    let w = m[6] * x + m[7] * y + m[8];
    if w != 0.0 {
        Some(Point2d::new(
            (m[0] * x + m[1] * y + m[2]) / w,
            (m[3] * x + m[4] * y + m[5]) / w,
        ))
    } else {
        None
    }
}

/// NumberCrop.Front: as `apply`, for points in front of the camera only.
fn front(m: &[f64; 9], x: f64, y: f64) -> Option<Point2d> {
    let w = m[6] * x + m[7] * y + m[8];
    if w > 1e-6 {
        Some(Point2d::new(
            (m[0] * x + m[1] * y + m[2]) / w,
            (m[3] * x + m[4] * y + m[5]) / w,
        ))
    } else {
        None
    }
}

/// Where a number's end came from (IRIS's `EndSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndSource {
    /// An end keypoint at the finder's end threshold.
    Keypoint,
    /// One at the lower second threshold.
    SecondChance,
    /// The symbol's own guess.
    Guess,
}

impl EndSource {
    pub fn as_str(self) -> &'static str {
        match self {
            EndSource::Keypoint => "Keypoint",
            EndSource::SecondChance => "SecondChance",
            EndSource::Guess => "Guess",
        }
    }
}

/// NumberEnd: the end may be this many symbol heights along the row...
pub const NEAR_SYMBOLS: f64 = 0.5;
pub const FAR_SYMBOLS: f64 = 8.0;
/// ...and this many across it.
pub const ACROSS_SYMBOLS: f64 = 0.5;

/// NumberEnd.Of: where `symbol`'s number ends - the farthest end keypoint
/// along `row` (a unit direction) before the next symbol on it, at
/// `end_tau` and then at `second_tau`; else the symbol's own guess.
pub fn number_end(
    symbol: &MiningCandidate,
    find: &MiningFind,
    row: Point2d,
    symbol_tau: f64,
    end_tau: f64,
    second_tau: f64,
) -> (Point2d, EndSource) {
    let centre = symbol.pin.centre;
    let height = symbol.pin.height;
    let mut limit = f64::INFINITY;
    let mut nearest = f64::INFINITY;
    for other in &find.candidates {
        let (along, across) = frame(other.pin.centre, centre, row);
        if other.score >= symbol_tau
            && along > symbol.pin.width / 2.0
            && across.abs() <= ACROSS_SYMBOLS * height
            && along < nearest
        {
            nearest = along;
            limit = along - other.pin.width / 2.0;
        }
    }
    for (tau, source) in [
        (end_tau, EndSource::Keypoint),
        (second_tau, EndSource::SecondChance),
    ] {
        let mut farthest = None;
        let mut reach = f64::NEG_INFINITY;
        for peak in &find.ends {
            let (along, across) = frame(peak.at, centre, row);
            if peak.score >= tau
                && along >= NEAR_SYMBOLS * height
                && along <= FAR_SYMBOLS * height
                && across.abs() <= ACROSS_SYMBOLS * height
                && along <= limit
                && along > reach
            {
                reach = along;
                farthest = Some(peak.at);
            }
        }
        if let Some(at) = farthest {
            return (at, source);
        }
    }
    (symbol.end, EndSource::Guess)
}

fn frame(point: Point2d, centre: Point2d, row: Point2d) -> (f64, f64) {
    let dx = point.x - centre.x;
    let dy = point.y - centre.y;
    (dx * row.x + dy * row.y, dy * row.x - dx * row.y)
}

/// PinBox.Box: the box the label covers - the symbol's height (over
/// PinBoxShare), from PinBoxLeftPins symbol heights left of it to
/// PinBoxRightPins right of it, level.
pub fn pin_box(pin: &MiningPin, s: &MiningSettings) -> BoxCorners {
    let height = pin.height / s.pin_box_share;
    let top = pin.centre.y - height / 2.0;
    let (left, right, bottom) = (
        pin.left() - s.pin_box_left_pins * pin.height,
        pin.right() + s.pin_box_right_pins * pin.height,
        top + height,
    );
    BoxCorners::new(
        Point2d::new(left, top),
        Point2d::new(right, top),
        Point2d::new(right, bottom),
        Point2d::new(left, bottom),
    )
}

/// PinBox.DigitHeight: the digits' height in that box.
pub fn pin_digit_height(pin: &MiningPin, s: &MiningSettings) -> f64 {
    pin.height / s.pin_box_share * super::boxread::CAP_SHARE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_bytes_step_eight_a_digit() {
        assert_eq!(position_byte(10, 10.0, 16.0), 128);
        assert_eq!(position_byte(26, 10.0, 16.0), 136);
        assert_eq!(position_byte(0, 1000.0, 16.0), 0);
        assert_eq!(position_byte(1000, 0.0, 16.0), 255);
        // half to even: 128 + 8 * 1 / 16 = 128.5
        assert_eq!(position_byte(1, 0.0, 16.0), 128);
    }

    #[test]
    fn the_border_repeats_the_edges() {
        let src = Image::from_vec(2, 1, 1, vec![3u8, 7]);
        let out = replicate_border(&src, 1, 0, 2, 1);
        assert_eq!((out.width, out.height), (5, 2));
        assert_eq!(out.data, vec![3, 3, 3, 7, 7, 3, 3, 3, 7, 7]);
    }

    #[test]
    fn a_level_crop_scales_to_sixteen_pixel_digits() {
        let pin = MiningPin::new(Point2d::new(100.0, 50.0), 10.0, 10.0);
        let crop = NumberCrop::plan(
            &pin,
            Point2d::new(160.0, 50.0),
            Point2d::new(1180.0, 620.0),
            2560,
            1440,
            70.0,
            18.25,
        )
        .unwrap();
        assert!(!crop.straightened);
        assert_eq!(crop.digit, 5.18);
        assert_eq!(
            crop.factor_x(),
            crop.width as f64 / (crop.right - crop.left) as f64
        );
        assert!((crop.digit_height() - 15.54).abs() < 0.5);
    }
}
