//! MiningBoxReader: the number's crop cut and read by the mining reader
//! (its tokens, then the digits after the map pin), and the HUD's text and
//! background colours taken from the box.

use std::sync::Arc;

use crate::image::Image;
use crate::pixel::reader::greedy_letters;

use super::Bgr;
use super::corners::{BoxCorners, Point2d};
use super::crop::{DIGIT_SHARE, DROP_SHARE, NumberCrop};
use super::finder::MiningPin;
use super::net::{Logits, MiningReaderFile, MiningReaderModel, MiningReaderQuant, log_softmax};

/// The digits' capital height as a share of the box's height.
pub const CAP_SHARE: f64 = 0.518;
/// The digits' top below the box's top, as a share of its height.
pub const CAP_TOP_SHARE: f64 = 0.300;
/// Where the digits start (after the icon), in box heights from the box's
/// left edge.
pub const INK_LEFT_SHARE: f64 = 1.574;
/// The canvas's digit height and its margin round the box (BoxInk's).
pub const LINE_UNIT: f64 = 12.0;
pub const CANVAS_MARGIN: f64 = 4.0;

/// One token the reader read: its class (1 to 10 the digits, 11 the
/// comma, 12 the map pin, 13 to 15 the badges) and its margin over the
/// next best (nats).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignalToken {
    pub class: usize,
    pub margin: f64,
}

/// The reader's network with its buffers.
pub struct MiningBoxReader {
    net: MiningReaderQuant,
    /// The last crop cut (for tests and the bench).
    pub crop: Image<u8>,
}

impl MiningBoxReader {
    pub fn new(model: Arc<MiningReaderModel>) -> Self {
        Self {
            net: MiningReaderQuant::new(model),
            crop: Image::new(0, 0, 3),
        }
    }

    /// MiningBoxReader.Read: the crop cut from `image` and its tokens; None
    /// when it cannot be cut or is too small for the network.
    pub fn read(&mut self, image: &Image<u8>, crop: &NumberCrop) -> Option<Vec<SignalToken>> {
        self.crop = crop.cut(image)?;
        let (width, height, channels) = (self.crop.width, self.crop.height, self.crop.channels);
        if width as i32 != crop.width || height as i32 != crop.height || channels < 3 {
            return None;
        }
        let logits = self.net.run(
            &self.crop.data,
            channels,
            width,
            height,
            crop.start_x(),
            crop.line_y(),
            crop.digit_height(),
        )?;
        Some(tokens(&logits))
    }

    /// The network's token scores for a crop (for tests and the bench).
    pub fn logits(&mut self, crop: &Image<u8>, plan: &NumberCrop) -> Option<Logits> {
        self.net.run(
            &crop.data,
            crop.channels,
            crop.width,
            crop.height,
            plan.start_x(),
            plan.line_y(),
            plan.digit_height(),
        )
    }
}

/// The tokens' names, class 1 first.
const TOKEN_NAMES: [&str; 15] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", ",", "PIN", "IR", "EM", "CS",
];

/// MiningBoxReader.Tokens: the greedy reading of the token scores.
pub fn tokens(logits: &Logits) -> Vec<SignalToken> {
    let lp = log_softmax(logits);
    greedy_letters(&lp, logits.steps, logits.classes)
        .into_iter()
        .map(|(class, _, margin)| SignalToken { class, margin })
        .collect()
}

/// MiningBoxReader.TokenText: the tokens as text, the symbols in brackets
/// ("[PIN]12,345").
pub fn token_text(tokens: &[SignalToken]) -> String {
    let mut text = String::new();
    for t in tokens {
        let name = if t.class >= 1 && t.class <= TOKEN_NAMES.len() {
            TOKEN_NAMES[t.class - 1]
        } else {
            "?"
        };
        if t.class > MiningReaderFile::COMMA_CLASS {
            text.push('[');
            text.push_str(name);
            text.push(']');
        } else {
            text.push_str(name);
        }
    }
    text
}

/// MiningBoxReader.Number: the digits and commas after the first map pin,
/// and the least of the digits' margins (NaN for none). None without a
/// pin.
pub fn number(tokens: &[SignalToken]) -> Option<(String, f64)> {
    let mut at = tokens
        .iter()
        .position(|t| t.class == MiningReaderFile::PIN_CLASS)?
        + 1;
    let mut text = String::new();
    let mut least = f64::NAN;
    while at < tokens.len()
        && tokens[at].class >= 1
        && tokens[at].class <= MiningReaderFile::COMMA_CLASS
    {
        text.push_str(TOKEN_NAMES[tokens[at].class - 1]);
        if tokens[at].class < MiningReaderFile::COMMA_CLASS {
            let margin = tokens[at].margin;
            least = if least.is_nan() {
                margin
            } else {
                super::min(least, margin)
            };
        }
        at += 1;
    }
    Some((text, least))
}

/// MiningBoxReader.Digits: the text's ASCII digits.
pub fn digits(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// MiningBoxReader.NumberDigits: the digits after "[PIN]" in a read's
/// text, up to the next symbol ("" for a text with symbols but no pin).
pub fn number_digits(text: &str) -> String {
    const PIN: &str = "[PIN]";
    let Some(at) = text.find(PIN) else {
        return if text.contains('[') {
            String::new()
        } else {
            digits(text)
        };
    };
    let rest = &text[at + PIN.len()..];
    digits(rest.find('[').map_or(rest, |to| &rest[..to]))
}

/// MiningBoxReader.Value: the number when the read is sure enough - one
/// to `max_digits` digits, no leading zero, every digit `min_margin_nats`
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
/// quarter of the number's pixels (right of `symbol` to its `end`, the
/// digits' rows); the background the median of the box's pixels darker
/// than those.
pub fn colours(image: &Image<u8>, symbol: &MiningPin, end: Point2d, b: &BoxCorners) -> (Bgr, Bgr) {
    let area = b.bounds();
    let digit = DIGIT_SHARE * symbol.height;
    let cap_top = symbol.centre.y + DROP_SHARE * symbol.height - digit / 2.0;
    // (int)Math.Round: half to even, then .NET's saturating cast
    let r = |v: f64| v.round_ties_even() as i32;
    colours_in(
        image,
        r(symbol.right()),
        r(super::min(end.x, area.right())),
        r(cap_top),
        r(cap_top + digit),
        r(area.x),
        r(area.right()),
        r(area.y),
        r(area.bottom()),
    )
}

#[allow(clippy::too_many_arguments)]
fn colours_in(
    image: &Image<u8>,
    ink_left: i32,
    ink_right: i32,
    cap_top: i32,
    cap_bottom: i32,
    box_left: i32,
    box_right: i32,
    box_top: i32,
    box_bottom: i32,
) -> (Bgr, Bgr) {
    let cn = image.channels;
    let (width, height) = (image.width as i32, image.height as i32);
    if cn < 3 || width <= 0 || height <= 0 {
        return (Bgr::default(), Bgr::default());
    }
    let (left, right) = (box_left.max(0), width.min(box_right));
    if right <= left {
        return (Bgr::default(), Bgr::default());
    }
    // (brightness, b, g, r, in the number), in row order
    let mut pixels: Vec<(i32, u8, u8, u8, bool)> = Vec::new();
    for y in box_top.max(0)..height.min(box_bottom) {
        let row = image.row(y as usize);
        for x in left..right {
            let p = &row[x as usize * cn..x as usize * cn + 3];
            let number = x >= ink_left && x < ink_right && y >= cap_top && y < cap_bottom;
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

    fn t(class: usize, margin: f64) -> SignalToken {
        SignalToken { class, margin }
    }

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

    #[test]
    fn the_number_follows_the_pin() {
        // [EM] 9 [PIN] 3 , 1 7 0 [IR]
        let read = [
            t(14, 1.0),
            t(10, 5.0),
            t(12, 2.0),
            t(4, 6.0),
            t(11, 0.1),
            t(2, 4.0),
            t(8, 3.5),
            t(1, 5.0),
            t(13, 1.0),
        ];
        assert_eq!(token_text(&read), "[EM]9[PIN]3,170[IR]");
        assert_eq!(number(&read), Some(("3,170".to_string(), 3.5)));
        assert_eq!(number_digits("[EM]9[PIN]3,170[IR]"), "3170");
        assert_eq!(number_digits("[EM]9"), "");
        assert_eq!(number_digits("3,170"), "3170");
        assert_eq!(number(&read[..2]), None);
    }
}
