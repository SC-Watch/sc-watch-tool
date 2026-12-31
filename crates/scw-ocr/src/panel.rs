//! The RESULTS panel of the mining HUD: how heavy a rock is, how much of the
//! laser it keeps out, how unstable it is, and the game's own verdict.
//!
//!   RESULTS
//!   FEYNMALINE
//!   MASS:                19
//!   RES:                 0%
//!   INST:      +35%  581.46
//!   [         EASY        ]
//!
//! Every ship has the panel somewhere else, and it moves with the head, so it
//! is found by its words: three short words one under the other, evenly
//! apart, that say MASS, RES and INST. Their numbers are on the same lines to
//! the right: last the one that holds, and before it what the laser and its
//! modules change ("+35%"). The change is only there while the laser reaches
//! the rock, and is in the number after it already: a rock that says 121.57
//! from afar says "+34% 164.12" up close (its percents are cut, not rounded).

use scw_vision::cv::{resize_cubic_to, resize_linear_to};
use scw_vision::{Image, Rect};

use crate::{DetSettings, Limit, Ocr, Quad, crop};

/// What the panel says of a rock. A change is in percent, None where the
/// panel has none, and is in the value already.
#[derive(Clone, Debug, PartialEq)]
pub struct Rock {
    pub name: String,
    pub mass: f64,
    /// In percent.
    pub resistance: f64,
    pub resistance_change: Option<f64>,
    pub instability: Option<f64>,
    pub instability_change: Option<f64>,
    /// The game's word for it: "EASY".
    pub verdict: String,
}

/// A panel read, and where in the image it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub rock: Rock,
    pub at: Rect,
}

/// How the panel is looked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The image is little more than the panel.
    Close,
    /// The image is a large part of the screen, looked over quickly.
    Quick,
    /// The same with more care: where the ground is bright, the quick look
    /// misses words.
    Thorough,
}

impl Look {
    /// How large the image is made for it, as lines of a whole screen: the
    /// panel's letters are 13 pixels tall on one of 1440.
    fn lines(self) -> f64 {
        match self {
            Look::Close => 2160.0,
            Look::Quick => 1200.0,
            Look::Thorough => 1440.0,
        }
    }
}

/// Half of what is read of a line, in lines: its numbers and a little room.
const HALF_LINE: f64 = 0.45;

/// Words read at most to find the three among them.
const MOST_WORDS: usize = 30;

/// A number read with less certainty than this is none.
const LEAST_SCORE: f64 = 0.45;

/// How much surer the reader must be of an eight than of what it says in its
/// place. On screenshots a real one was 0.8 and more ahead, and
/// a zero or a six taken for one 0.6 at most.
const EIGHT_LEAD: f64 = 0.72;

const NUMBERS: &str = "0123456789.,+-%kK";

/// A box the detector found, along its middle line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Span {
    pub(crate) quad: Quad,
    pub(crate) left: (f64, f64),
    pub(crate) right: (f64, f64),
    pub(crate) height: f64,
}

impl Span {
    pub(crate) fn new(quad: Quad) -> Self {
        let p = |i: usize| (f64::from(quad[i][0]), f64::from(quad[i][1]));
        let half = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let (a, b, c, d) = (p(0), p(1), p(2), p(3));
        Self {
            quad,
            left: half(a, d),
            right: half(b, c),
            height: (d.0 - a.0).hypot(d.1 - a.1),
        }
    }

    pub(crate) fn width(&self) -> f64 {
        (self.right.0 - self.left.0).hypot(self.right.1 - self.left.1)
    }

    fn middle(&self) -> (f64, f64) {
        (
            (self.left.0 + self.right.0) / 2.0,
            (self.left.1 + self.right.1) / 2.0,
        )
    }
}

/// Three boxes one under the other, evenly apart.
type Column = [usize; 3];

/// Reads the panel.
pub struct PanelReader {
    pub(crate) ocr: Ocr,
    numbers: Vec<bool>,
    no_eight: Vec<bool>,
}

impl PanelReader {
    pub fn new(ocr: Ocr) -> Self {
        let numbers = ocr.classes_of(NUMBERS);
        let no_eight = ocr.classes_of(&NUMBERS.replace('8', ""));
        Self {
            ocr,
            numbers,
            no_eight,
        }
    }

    /// The panel in a part of a screen that is `lines` tall.
    pub fn read(&self, img: &Image<u8>, lines: usize, look: Look) -> Result<Option<Found>, String> {
        if look == Look::Close {
            return self.read_close(img, lines);
        }
        // The search finds the labels, but not every short number.
        let spans = self.spans(img, lines, look)?;
        let Some(layout) = self.layout(img, &spans)? else {
            return Ok(None);
        };
        let at = layout.area(img);
        let mut found = self.read_close(&part(img, at), lines)?;
        if let Some(found) = &mut found {
            found.at.x += at.x;
            found.at.y += at.y;
        }
        Ok(found)
    }

    fn read_close(&self, img: &Image<u8>, lines: usize) -> Result<Option<Found>, String> {
        let spans = self.spans(img, lines, Look::Close)?;
        let Some(layout) = self.layout(img, &spans)? else {
            return Ok(None);
        };
        let rows = [0, 1, 2].map(|row| layout.numbers(row, &spans));
        let edge = layout.edge(&rows);
        let rows: [Vec<Quad>; 3] = [0, 1, 2].map(|row| layout.places(row, &rows[row], edge));
        let texts = self.numbers(rows.iter().flatten().map(|q| crop(img, q)).collect())?;
        let mut texts = texts.into_iter();
        let [mass, resistance, instability] = rows.map(|row| {
            let line: Vec<_> = texts.by_ref().take(row.len()).collect();
            numbers_in(&line.join(" "))
        });

        let (Some(mass), Some((resistance, resistance_change)), Some(instability_change)) =
            (whole(&mass), percent(&resistance), change(&instability))
        else {
            return Ok(None);
        };
        let beside = [layout.name(&spans), layout.verdict(&spans)];
        let crops: Vec<_> = beside
            .iter()
            .flatten()
            .map(|s| crop(img, &s.quad))
            .collect();
        let mut read = self
            .ocr
            .recognize(&crops)?
            .into_iter()
            .map(|(text, _)| text);
        let [name, verdict] = beside.map(|s| s.and_then(|_| read.next()).unwrap_or_default());
        Ok(Some(Found {
            rock: Rock {
                name: tidy(&name),
                mass,
                resistance,
                resistance_change,
                instability: decimals(&instability),
                instability_change,
                verdict: known(tidy(&verdict)),
            },
            at: layout.area(img),
        }))
    }

    /// The numbers in the crops, each read twice, as it is and made larger:
    /// the HUD's zero has a mark inside and is easily an eight, and so is a
    /// six. What isn't the same twice is none, nor is one with an eight in
    /// doubt.
    fn numbers(&self, crops: Vec<Image<u8>>) -> Result<Vec<String>, String> {
        let larger: Vec<_> = crops
            .iter()
            .map(|c| resize_cubic_to(c, 2 * c.width, 2 * c.height))
            .collect();
        let read = self.ocr.recognize_classes(&crops, Some(&self.numbers))?;
        let again = self.ocr.recognize_classes(&larger, Some(&self.numbers))?;
        let mut out: Vec<String> = read
            .iter()
            .zip(&again)
            .map(|((a, sure), (b, _))| {
                if a == b && *sure >= LEAST_SCORE {
                    a.clone()
                } else {
                    String::new()
                }
            })
            .collect();
        let eights: Vec<usize> = (0..out.len()).filter(|i| out[*i].contains('8')).collect();
        if eights.is_empty() {
            return Ok(out);
        }
        for (crops, read) in [(&crops, &read), (&larger, &again)] {
            let crops: Vec<_> = eights.iter().map(|i| crops[*i].clone()).collect();
            let other = self.ocr.recognize_classes(&crops, Some(&self.no_eight))?;
            for (i, other) in eights.iter().zip(other) {
                if doubtful(&read[*i], &other) {
                    out[*i].clear();
                }
            }
        }
        Ok(out)
    }

    /// Where the three labels are among the boxes.
    fn layout(&self, img: &Image<u8>, spans: &[Span]) -> Result<Option<Layout>, String> {
        let columns = columns(spans);
        let mut words: Vec<usize> = columns.iter().flatten().copied().collect();
        words.sort_unstable();
        words.dedup();
        words.truncate(MOST_WORDS);
        let crops: Vec<_> = words.iter().map(|i| crop(img, &spans[*i].quad)).collect();
        let said = self.ocr.recognize(&crops)?;
        let word = |i: usize| {
            let k = words.iter().position(|w| *w == i);
            k.map_or("", |k| said[k].0.as_str())
        };
        Ok(columns
            .into_iter()
            .map(|c| (hits([word(c[0]), word(c[1]), word(c[2])]), c))
            .filter(|(hits, _)| *hits >= 2)
            .max_by_key(|(hits, _)| *hits)
            .map(|(_, c)| Layout::new(c.map(|i| spans[i]), spans)))
    }

    /// The boxes with text in them, in the image's own pixels.
    pub(crate) fn spans(
        &self,
        img: &Image<u8>,
        lines: usize,
        look: Look,
    ) -> Result<Vec<Span>, String> {
        let scale = look.lines() / lines.max(1) as f64;
        let size = |n: usize| (n as f64 * scale).round() as usize;
        let (w, h) = (size(img.width), size(img.height));
        if w < 32 || h < 32 {
            return Ok(Vec::new());
        }
        let settings = DetSettings {
            limit: Limit::Max(w.max(h) as u32),
            ..DetSettings::default()
        };
        let quads = if (w, h) == (img.width, img.height) {
            self.ocr.detect_with(img, &settings)?
        } else {
            let mut quads = self
                .ocr
                .detect_with(&resize_linear_to(img, w, h), &settings)?;
            for point in quads.iter_mut().flatten() {
                point[0] = (point[0] as f64 / scale) as f32;
                point[1] = (point[1] as f64 / scale) as f32;
            }
            quads
        };
        Ok(quads.into_iter().map(Span::new).collect())
    }
}

/// Whether the eight in a number may be another digit, from the number and
/// what is read, and how surely, when none may be an eight. A score is the
/// mean of the letters' own.
fn doubtful(read: &(String, f64), other: &(String, f64)) -> bool {
    let letters = read.0.chars().count();
    // Without the eight there is nothing in its place: it is one.
    letters == other.0.chars().count() && (read.1 - other.1) * (letters as f64) < EIGHT_LEAD
}

/// The part `at` of an image, which is inside it.
fn part(img: &Image<u8>, at: Rect) -> Image<u8> {
    let (x, w) = (at.x as usize * img.channels, at.w as usize * img.channels);
    let mut out = Image::new(at.w as usize, at.h as usize, img.channels);
    for row in 0..out.height {
        out.row_mut(row)
            .copy_from_slice(&img.row(at.y as usize + row)[x..x + w]);
    }
    out
}

/// The columns of three that could be the panel's labels.
fn columns(spans: &[Span]) -> Vec<Column> {
    let short = |s: &Span| s.height > 0.0 && (1.2..=5.5).contains(&(s.width() / s.height));
    let mut found = Vec::new();
    for (i, a) in spans.iter().enumerate().filter(|(_, s)| short(s)) {
        for (j, b) in spans.iter().enumerate().filter(|(_, s)| short(s)) {
            let step = (b.left.0 - a.left.0, b.left.1 - a.left.1);
            if step.1 < 0.9 * a.height || step.1 > 2.8 * a.height || step.0.abs() > 0.5 * step.1 {
                continue;
            }
            let next = (b.left.0 + step.0, b.left.1 + step.1);
            let near = |s: &Span| (s.left.0 - next.0).hypot(s.left.1 - next.1) / step.1;
            let third = (0..spans.len())
                .filter(|k| short(&spans[*k]) && near(&spans[*k]) < 0.35)
                .min_by(|x, y| near(&spans[*x]).total_cmp(&near(&spans[*y])));
            if let Some(k) = third {
                found.push([i, j, k]);
            }
        }
    }
    found
}

/// How many of the three words are the panel's.
fn hits(said: [&str; 3]) -> usize {
    let labels = ["MASS", "RES", "INST"];
    said.iter().zip(labels).filter(|(t, l)| is(t, l)).count()
}

/// Whether a word that was read is `label`, one letter wrong at most, and a
/// colon after it that may have been read as anything.
fn is(text: &str, label: &str) -> bool {
    let text: Vec<char> = text
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let same = text.iter().zip(label.chars()).filter(|(a, b)| **a == *b);
    text.len() >= label.len() && text.len() <= label.len() + 1 && same.count() + 1 >= label.len()
}

/// Where the panel's lines run, from its three labels.
struct Layout {
    labels: [Span; 3],
    /// From one line to the next.
    step: (f64, f64),
    /// How far a line falls for each pixel to the right.
    fall: f64,
}

impl Layout {
    fn new(labels: [Span; 3], spans: &[Span]) -> Self {
        let step = (
            (labels[2].left.0 - labels[0].left.0) / 2.0,
            (labels[2].left.1 - labels[0].left.1) / 2.0,
        );
        let mut layout = Self {
            labels,
            step,
            fall: 0.0,
        };
        // The wider a box, the better it says how its line runs.
        let (mut falls, mut widths) = (0.0, 0.0);
        for s in spans {
            let (along, down) = layout.steps(&labels[1], s.middle());
            if s.width() > 2.5 * s.height && (-1.0..12.0).contains(&along) && down.abs() < 5.0 {
                falls += s.right.1 - s.left.1;
                widths += s.right.0 - s.left.0;
            }
        }
        if widths > 0.0 {
            layout.fall = falls / widths;
        }
        layout
    }

    /// How far a point is to the right of a label's left end and below its
    /// line, in lines.
    fn steps(&self, label: &Span, at: (f64, f64)) -> (f64, f64) {
        let along = at.0 - label.left.0;
        let down = at.1 - label.left.1 - self.fall * along;
        (along / self.step.1, down / self.step.1)
    }

    /// The boxes on a label's line, from left to right.
    fn numbers(&self, row: usize, spans: &[Span]) -> Vec<Span> {
        let label = &self.labels[row];
        let end = self.steps(label, label.right).0;
        let mut on: Vec<Span> = spans
            .iter()
            .filter(|s| {
                let (along, down) = self.steps(label, s.middle());
                along > end && along < 12.0 && down.abs() < 0.42 && s.quad != label.quad
            })
            .copied()
            .collect();
        on.sort_by(|a, b| a.left.0.total_cmp(&b.left.0));
        on
    }

    /// Where the numbers end on the right, in lines from the labels' left:
    /// they all end there.
    fn edge(&self, rows: &[Vec<Span>; 3]) -> Option<f64> {
        let ends = rows.iter().zip(&self.labels);
        ends.filter_map(|(row, label)| Some(self.steps(label, row.last()?.right).0))
            .max_by(f64::total_cmp)
    }

    /// What is read for a line's numbers: the detector's boxes, each made as
    /// tall as the line, or where it saw none, the place they would be in.
    fn places(&self, row: usize, seen: &[Span], edge: Option<f64>) -> Vec<Quad> {
        let label = &self.labels[row];
        let place = |from: f64, to: f64| -> Quad {
            let at = |along: f64, down: f64| {
                let x = label.left.0 + along * self.step.1;
                let y = label.left.1 + self.fall * along * self.step.1 + down * self.step.1;
                [x as f32, y as f32]
            };
            let (up, down) = (-HALF_LINE, HALF_LINE);
            [at(from, up), at(to, up), at(to, down), at(from, down)]
        };
        if seen.is_empty() {
            // The least a line has: "0%", "19".
            return edge.map(|e| place(e - 3.0, e + 0.15)).into_iter().collect();
        }
        let last = seen.len() - 1;
        let boxes = seen.iter().enumerate();
        boxes
            .map(|(i, s)| {
                let (from, to) = (self.steps(label, s.left).0, self.steps(label, s.right).0);
                // The detector may leave out a change's sign. The value has
                // none, and is never this wide by itself.
                let room = if i < last || to - from > 3.0 {
                    0.25
                } else {
                    0.1
                };
                place(from - room, to + 0.1)
            })
            .collect()
    }

    /// The box over MASS: what the rock is.
    fn name(&self, spans: &[Span]) -> Option<Span> {
        let mass = &self.labels[0];
        let at = (mass.left.0 - self.step.0, mass.left.1 - self.step.1);
        let near = |s: &Span| (s.left.0 - at.0).hypot(s.left.1 - at.1) / self.step.1;
        let near = spans.iter().filter(|s| near(s) < 0.5);
        near.min_by(|a, b| a.left.1.total_cmp(&b.left.1)).copied()
    }

    /// The box under INST, in the middle: the game's verdict.
    fn verdict(&self, spans: &[Span]) -> Option<Span> {
        let inst = &self.labels[2];
        let inside = |s: &&Span| {
            let (along, down) = self.steps(inst, s.middle());
            (2.0..8.0).contains(&along) && (0.55..1.6).contains(&down)
        };
        spans.iter().find(inside).copied()
    }

    /// The panel with a little room round it, inside the image.
    fn area(&self, img: &Image<u8>) -> Rect {
        let (mass, inst, line) = (self.labels[0].left, self.labels[2].left, self.step.1);
        let fall = self.fall * 11.0 * line;
        let left = mass.0.min(inst.0) - line;
        let right = mass.0.max(inst.0) + 11.0 * line;
        let top = mass.1 - 2.5 * line + fall.min(0.0);
        let bottom = inst.1 + 2.0 * line + fall.max(0.0);
        let (w, h) = (img.width as f64, img.height as f64);
        let (x0, y0) = (left.clamp(0.0, w), top.clamp(0.0, h));
        let (x1, y1) = (right.clamp(0.0, w), bottom.clamp(0.0, h));
        Rect::new(
            x0 as i32,
            y0 as i32,
            (x1 - x0).ceil() as i32,
            (y1 - y0).ceil() as i32,
        )
    }
}

/// A number on a line.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Number {
    value: f64,
    signed: bool,
    percent: bool,
    /// It has two decimals.
    exact: bool,
}

fn numbers_in(text: &str) -> Vec<Number> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | ',')) {
            i += 1;
        }
        if start == i {
            i += 1;
            continue;
        }
        let sign = start.checked_sub(1).map(|k| chars[k]);
        let digits: String = chars[start..i].iter().collect();
        let Some(mut value) = value_of(&digits) else {
            continue;
        };
        let after = chars.get(i);
        if after.is_some_and(|c| c.eq_ignore_ascii_case(&'k')) {
            value *= 1000.0;
        }
        found.push(Number {
            value: if sign == Some('-') { -value } else { value },
            signed: matches!(sign, Some('+' | '-')),
            percent: after == Some(&'%'),
            exact: digits
                .split_once('.')
                .is_some_and(|(_, decimals)| decimals.len() >= 2),
        });
    }
    found
}

/// "1,234.5" and "581.46". A comma parts thousands where three digits follow.
/// The HUD has two decimals: more are the mark beside the number.
fn value_of(digits: &str) -> Option<f64> {
    let digits = digits.trim_matches(['.', ',']);
    let digits = match digits.split_once('.') {
        Some((_, decimals)) if decimals.len() > 2 => &digits[..digits.len() - decimals.len() + 2],
        _ => digits,
    };
    let mut plain = String::new();
    for (i, part) in digits.split(',').enumerate() {
        let whole = part.split('.').next().unwrap_or_default();
        if i > 0 && whole.len() != 3 {
            plain.push('.');
        }
        plain.push_str(part);
    }
    plain.parse().ok()
}

/// The last number, which is the one that holds. It has no sign: one that was
/// read is something behind the HUD.
fn whole(line: &[Number]) -> Option<f64> {
    let last = line.last().filter(|n| !n.percent)?;
    Some(last.value.abs())
}

/// The same for one that always has decimals: without them its point was lost.
fn decimals(line: &[Number]) -> Option<f64> {
    whole(line).filter(|_| line.last().is_some_and(|n| n.exact))
}

/// The change on a line, `Some(None)` where there is none. None where one was
/// read without its sign: then the value is not to be trusted either.
fn change(line: &[Number]) -> Option<Option<f64>> {
    let before = line.split_last().map_or(line, |(_, before)| before);
    match before.iter().find(|n| n.percent) {
        None => Some(None),
        Some(n) => n.signed.then_some(Some(n.value)),
    }
}

/// The resistance and its change.
fn percent(line: &[Number]) -> Option<(f64, Option<f64>)> {
    let last = line.last().filter(|n| !n.signed && n.percent)?;
    let change = change(line)?;
    (last.value <= 100.0).then_some((last.value, change))
}

/// A name or a word as the HUD writes it: capitals, and a gap before a
/// bracket, which isn't always read.
fn tidy(text: &str) -> String {
    let kept = |c: &char| c.is_ascii_alphanumeric() || " ()-".contains(*c);
    let text: String = text.chars().filter(kept).collect();
    let text = text.replace('(', " (").replace("  (", " (");
    text.trim().to_ascii_uppercase()
}

/// The game's words for how hard a rock is, from its own texts.
const VERDICTS: [&str; 5] = ["EASY", "MEDIUM", "HARD", "CHALLENGING", "IMPOSSIBLE"];

/// The one of them that was read, where a letter or two may be wrong. Another
/// word stays as it is.
fn known(word: String) -> String {
    let is = |v: &&str| {
        let wrong = v.chars().zip(word.chars()).filter(|(a, b)| a != b).count();
        v.len() == word.len() && wrong <= (v.len() / 4).max(1)
    };
    VERDICTS.into_iter().find(is).map_or(word, str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat box.
    fn span(x: f64, y: f64, w: f64, h: f64) -> Span {
        tilted(x, y, w, h, 0.0)
    }

    /// A box whose line falls by `fall` for each pixel to the right.
    fn tilted(x: f64, y: f64, w: f64, h: f64, fall: f64) -> Span {
        let p = |x: f64, y: f64| [x as f32, y as f32];
        Span::new([
            p(x, y),
            p(x + w, y + w * fall),
            p(x + w, y + w * fall + h),
            p(x, y + h),
        ])
    }

    /// The Golem's panel on a screen of 1440 lines, tilted by `fall`.
    fn panel(fall: f64) -> Vec<Span> {
        let boxes = [
            (706.0, 344.0, 96.0, 26.0),
            (699.0, 387.0, 96.0, 20.0),
            (699.0, 420.0, 50.0, 18.0),
            (930.0, 420.0, 18.0, 18.0),
            (698.0, 448.0, 36.0, 18.0),
            (922.0, 450.0, 26.0, 18.0),
            (698.0, 476.0, 42.0, 18.0),
            (849.0, 480.0, 38.0, 16.0),
            (894.0, 480.0, 54.0, 18.0),
            (800.0, 510.0, 42.0, 18.0),
            (706.0, 549.0, 60.0, 26.0),
            (849.0, 552.0, 100.0, 20.0),
        ];
        boxes
            .map(|(x, y, w, h)| tilted(x, y + (x - 700.0) * fall, w, h, fall))
            .to_vec()
    }

    #[test]
    fn the_labels_are_three_words_evenly_apart() {
        for fall in [0.0, 0.1, -0.1] {
            let spans = panel(fall);
            assert!(columns(&spans).contains(&[2, 4, 6]), "falling {fall}");
        }
        // Two lines, or three with a gap, are no panel.
        let two = [span(0.0, 0.0, 50.0, 18.0), span(0.0, 28.0, 40.0, 18.0)];
        assert_eq!(columns(&two), Vec::<Column>::new());
        let gap = [two[0], two[1], span(0.0, 90.0, 40.0, 18.0)];
        assert_eq!(columns(&gap), Vec::<Column>::new());
    }

    #[test]
    fn each_line_has_its_own_numbers_also_when_the_panel_is_tilted() {
        for fall in [0.0, 0.1, -0.1] {
            let spans = panel(fall);
            let layout = Layout::new([spans[2], spans[4], spans[6]], &spans);
            let quads = |found: Vec<Span>| found.iter().map(|s| s.quad).collect::<Vec<_>>();
            let of = |ids: &[usize]| ids.iter().map(|i| spans[*i].quad).collect::<Vec<_>>();
            assert_eq!(quads(layout.numbers(0, &spans)), of(&[3]), "mass, {fall}");
            assert_eq!(
                quads(layout.numbers(1, &spans)),
                of(&[5]),
                "resistance, {fall}"
            );
            assert_eq!(
                quads(layout.numbers(2, &spans)),
                of(&[7, 8]),
                "instability, {fall}"
            );
            assert_eq!(layout.name(&spans).map(|s| s.quad), Some(spans[1].quad));
            assert_eq!(layout.verdict(&spans).map(|s| s.quad), Some(spans[9].quad));
            let at = layout.area(&Image::new(1440, 1080, 3));
            assert!(at.x < 698 && at.x + at.w > 948, "{at:?}");
            assert!(at.y < 387 && at.y + at.h > 528, "{at:?}");
        }
    }

    #[test]
    fn a_label_may_have_one_letter_wrong() {
        for text in ["MASS:", "MASS", "MASS1", "MA5S:", "mass:"] {
            assert!(is(text, "MASS"), "{text}");
        }
        assert!(is("RES:", "RES") && is("RESI", "RES") && is("INST:", "INST"));
        for text in ["RESULTS", "RESISTANCE", "RE", "", "19"] {
            assert!(!is(text, "RES"), "{text}");
        }
        assert!(!is("INSTABILITY", "INST"));
        assert_eq!(hits(["MASS:", "OES:", "INST:"]), 3);
        assert_eq!(hits(["LOCK", "TARG", "AUTO"]), 0);
    }

    #[test]
    fn a_word_is_put_right() {
        assert_eq!(tidy(" Gold(Ore) "), "GOLD (ORE)");
        assert_eq!(tidy("GOLD (ORE)|"), "GOLD (ORE)");
        assert_eq!(tidy("(ORE)"), "(ORE)");
        for (read, is) in [
            ("IMPOSSIBLE", "IMPOSSIBLE"),
            ("IMPDSSIBLE", "IMPOSSIBLE"),
            ("1MPDSSIBLE", "IMPOSSIBLE"),
            ("EA5Y", "EASY"),
            ("CHALLENG1NG", "CHALLENGING"),
            ("HARD", "HARD"),
            // Too little is right, or it is a word not known here.
            ("1MPDSS1BLE", "1MPDSS1BLE"),
            ("TRICKY", "TRICKY"),
            ("", ""),
        ] {
            assert_eq!(known(read.to_string()), is, "{read}");
        }
    }

    #[test]
    fn an_eight_must_be_sure() {
        let is = |text: &str, sure: f64, other: &str, less: f64| {
            doubtful(&(text.into(), sure), &(other.into(), less))
        };
        // As the reader said them of "581.46", "67%" and "0%".
        assert!(!is("581.46", 0.69, "561.46", 0.55));
        assert!(!is("581.46", 0.84, "51.46", 0.81));
        assert!(is("87%", 0.63, "67%", 0.53));
        assert!(is("87%", 0.72, "67%", 0.49));
        assert!(is("8%", 0.61, "0%", 0.31));
    }

    #[test]
    fn a_line_says_the_value_last_and_the_change_before_it() {
        let line = |text: &str| numbers_in(text);
        assert_eq!(whole(&line("19")), Some(19.0));
        assert_eq!(whole(&line("3122")), Some(3122.0));
        assert_eq!(whole(&line("7,240")), Some(7240.0));
        assert_eq!(whole(&line("12.5k")), Some(12_500.0));
        assert_eq!(whole(&line("-3122")), Some(3122.0), "no rock weighs less");
        assert_eq!(whole(&line("")), None);
        assert_eq!(whole(&line("+-%.,")), None);

        assert_eq!(decimals(&line("+35% 581.46")), Some(581.46));
        assert_eq!(decimals(&line("+35%581.46")), Some(581.46), "run together");
        assert_eq!(decimals(&line("+34% 164.121")), Some(164.12));
        assert_eq!(decimals(&line("+35% 58146")), None, "its point was lost");
        assert_eq!(decimals(&line("+35%")), None);

        assert_eq!(change(&line("+35% 581.46")), Some(Some(35.0)));
        assert_eq!(change(&line("-15% 81.46")), Some(Some(-15.0)));
        assert_eq!(change(&line("581.46")), Some(None));
        assert_eq!(change(&line("35% 581.46")), None, "its sign was lost");

        assert_eq!(percent(&line("0%")), Some((0.0, None)));
        assert_eq!(percent(&line("+24% 53%")), Some((53.0, Some(24.0))));
        assert_eq!(percent(&line("24% 53%")), None, "its sign was lost");
        // The value itself was missed, or is none.
        assert_eq!(percent(&line("+25%")), None);
        assert_eq!(percent(&line("600%")), None);
        assert_eq!(percent(&line("60")), None);
        assert_eq!(value_of("1,234,567.5"), Some(1_234_567.5));
        assert_eq!(value_of("581,46"), Some(581.46));
    }

    #[test]
    fn a_picture_without_the_panel_has_none() {
        let reader = PanelReader::new(Ocr::embedded().expect("the models").with_threads(2));
        for look in [Look::Close, Look::Quick, Look::Thorough] {
            assert_eq!(reader.read(&Image::new(300, 200, 3), 1440, look), Ok(None));
            assert_eq!(reader.read(&Image::new(8, 8, 3), 1440, look), Ok(None));
        }
    }
}
