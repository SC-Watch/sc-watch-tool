//! MiningBoxReader: the box straightened onto a canvas twelve pixels a
//! digit high, its number read by the mining reader, and the HUD's text
//! and background colours taken from it.

use std::sync::Arc;

use crate::cv::{perspective_transform, warp_perspective};
use crate::image::Image;
use crate::pixel::reader::{PixelReader, ReaderModel, greedy};

use super::Bgr;
use super::corners::BoxCorners;

/// The digits' capital height as a share of the box's height.
pub const CAP_SHARE: f64 = 0.518;
/// The digits' top below the box's top, as a share of its height.
pub const CAP_TOP_SHARE: f64 = 0.300;
/// Where the digits start (after the icon) and end, in box heights from
/// the box's left and right edges.
pub const INK_LEFT_SHARE: f64 = 1.574;
pub const INK_RIGHT_SHARE: f64 = 0.224;
/// The canvas's digit height and its margin round the box.
pub const LINE_UNIT: f64 = 12.0;
pub const CANVAS_MARGIN: f64 = 4.0;

const CANVAS_BOX_HEIGHT: f64 = LINE_UNIT / CAP_SHARE;

/// A box read: the reader's text, its least margin (nats), and the
/// colours.
#[derive(Clone, Debug, PartialEq)]
pub struct BoxRead {
    pub text: String,
    pub min_margin: f64,
    pub text_colour: Bgr,
    pub back_colour: Bgr,
}

/// The reader with its canvas.
#[derive(Clone)]
pub struct MiningBoxReader {
    reader: PixelReader,
    /// The last straightened box (for tests and the bench).
    pub canvas: Image<u8>,
}

impl MiningBoxReader {
    pub fn new(model: Arc<ReaderModel>) -> Self {
        Self {
            reader: PixelReader::new(model),
            canvas: Image::new(0, 0, 3),
        }
    }

    /// MiningBoxReader.Read: None for a box too small or too narrow, or a
    /// canvas the reader cannot take.
    pub fn read(&mut self, image: &Image<u8>, corners: &BoxCorners) -> Option<BoxRead> {
        let height = corners.height();
        let length = corners.length();
        if !(height >= 1.0) || !(length >= height) {
            return None;
        }
        let box_length = CANVAS_BOX_HEIGHT * length / height;
        let m = CANVAS_MARGIN;
        let target = [
            (m as f32, m as f32),
            ((m + box_length) as f32, m as f32),
            ((m + box_length) as f32, (m + CANVAS_BOX_HEIGHT) as f32),
            (m as f32, (m + CANVAS_BOX_HEIGHT) as f32),
        ];
        let warp = perspective_transform(&corners.to_f32(), &target)?;
        let size_w = (box_length + 2.0 * m).ceil() as usize;
        let size_h = (CANVAS_BOX_HEIGHT + 2.0 * m).ceil() as usize;
        self.canvas = warp_perspective(image, &warp, size_w, size_h)?;

        let ink_left = m + INK_LEFT_SHARE * CANVAS_BOX_HEIGHT;
        let ink_right = ink_left.max(m + box_length - INK_RIGHT_SHARE * CANVAS_BOX_HEIGHT - 1.0);
        let cap_top = m + CAP_TOP_SHARE * CANVAS_BOX_HEIGHT;
        let file = &self.reader.model.file;
        let base = self.reader.base(
            &self.canvas,
            ink_left,
            ink_right,
            cap_top,
            LINE_UNIT,
            file.side,
        )?;
        let (lp, steps) = self.reader.forward(&base)?;
        let (text, min_margin) = greedy(&lp, steps, self.reader.model.classes(), &file.charset);
        let r = |v: f64| v.round_ties_even() as i64;
        let (text_colour, back_colour) = colours(
            &self.canvas,
            r(ink_left),
            r(ink_right),
            r(cap_top),
            LINE_UNIT as i64,
            r(m),
            r(m + box_length),
            r(m),
            r(m + CANVAS_BOX_HEIGHT),
        );
        Some(BoxRead {
            text,
            min_margin,
            text_colour,
            back_colour,
        })
    }
}

/// MiningBoxReader.Digits: the text's ASCII digits.
pub fn digits(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// MiningBoxReader.Value: the number when the read is sure enough - one
/// to `max_digits` digits, no leading zero, every letter `min_margin_nats`
/// over the next best.
pub fn value(text: &str, min_margin: f64, min_margin_nats: f64, max_digits: usize) -> Option<i32> {
    let d = digits(text);
    if d.is_empty()
        || d.len() > max_digits
        || d.starts_with('0')
        || !(min_margin >= min_margin_nats)
    {
        return None;
    }
    d.parse().ok()
}

/// .NET's `ToString("N0")` of a whole number: thousands with commas.
pub fn with_commas(v: i32) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    if v < 0 {
        out.push('-');
    }
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// MiningBoxReader.Colours: the text colour is the mean of the brightest
/// quarter of the number's pixels; the background the median of the box's
/// pixels darker than those.
#[allow(clippy::too_many_arguments)]
fn colours(
    canvas: &Image<u8>,
    ink_left: i64,
    ink_right: i64,
    cap_top: i64,
    cap_height: i64,
    box_left: i64,
    box_right: i64,
    box_top: i64,
    box_bottom: i64,
) -> (Bgr, Bgr) {
    let cn = canvas.channels;
    let (w, h) = (canvas.width as i64, canvas.height as i64);
    // (brightness, b, g, r, in the number), in row order
    let mut pixels: Vec<(i32, u8, u8, u8, bool)> = Vec::new();
    for y in box_top.max(0)..h.min(box_bottom) {
        let row = canvas.row(y as usize);
        for x in box_left.max(0)..w.min(box_right) {
            let p = &row[x as usize * cn..x as usize * cn + 3];
            let number =
                x >= ink_left && x <= ink_right && y >= cap_top && y < cap_top + cap_height;
            pixels.push((
                p[0] as i32 + p[1] as i32 + p[2] as i32,
                p[0],
                p[1],
                p[2],
                number,
            ));
        }
    }
    let mut number: Vec<_> = pixels.iter().copied().filter(|p| p.4).collect();
    // OrderByDescending: stable
    number.sort_by_key(|p| std::cmp::Reverse(p.0));
    if number.is_empty() || pixels.is_empty() {
        return (Bgr::default(), Bgr::default());
    }
    let bright = &number[..(number.len() / 4).max(1)];
    let mean = |f: fn(&(i32, u8, u8, u8, bool)) -> u8| -> u8 {
        let sum: i64 = bright.iter().map(|p| f(p) as i64).sum();
        (sum as f64 / bright.len() as f64) as u8
    };
    let text = Bgr::new(mean(|p| p.1), mean(|p| p.2), mean(|p| p.3));
    let cut = bright[bright.len() - 1].0;
    let mut rest: Vec<_> = pixels.iter().copied().filter(|p| p.0 < cut).collect();
    if rest.is_empty() {
        rest = pixels;
    }
    rest.sort_by_key(|p| p.0);
    let mid = rest[rest.len() / 2];
    (text, Bgr::new(mid.1, mid.2, mid.3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_need_sure_digits_without_a_leading_zero() {
        assert_eq!(value("12,345", 4.0, 3.0, 7), Some(12345));
        assert_eq!(value("12,345", 2.9, 3.0, 7), None);
        assert_eq!(value("012", 9.0, 3.0, 7), None);
        assert_eq!(value(",", 9.0, 3.0, 7), None);
        assert_eq!(value("12345678", 9.0, 3.0, 7), None);
        assert_eq!(value("7", f64::NAN, 3.0, 7), None);
    }

    #[test]
    fn numbers_take_thousands_commas() {
        assert_eq!(with_commas(7), "7");
        assert_eq!(with_commas(1234), "1,234");
        assert_eq!(with_commas(123456), "123,456");
        assert_eq!(with_commas(1234567), "1,234,567");
    }
}
