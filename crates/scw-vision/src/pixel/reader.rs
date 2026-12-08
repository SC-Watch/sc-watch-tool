//! IRIS 2.2's row reader (Core/Detection/PixelReader.cs, ReaderQuant.cs,
//! PixelNet.cs's log-softmax): one text row cut from the picture around its
//! letters, sized to 24 rows, read by an 8-bit network into a letter (or
//! CTC's blank) per column, and the letters taken greedily.
//!
//! One network reads names and distance lines alike: its alphabet is
//! A-Z, 0-9, `_-.kms[]/ ()"`.

use std::sync::Arc;

use super::files::{Calibration, ModelError, ReaderFile};
use super::quant::{self, Buf, Layer};
use crate::Image;
use crate::cv::{resize_area_to, resize_linear_to};

/// The line unit at 1440 lines: a row's height in IRIS's measures.
pub const LINE_UNIT_AT_1440: f64 = 12.0;

/// The widest a row may be, sized (PixelReader's MaxBaseWidth).
const MAX_BASE_WIDTH: usize = 1024;

/// What IRIS 2.3's mining reader reads.
pub const MINING_CHARSET: &str = "0123456789,";

/// The line unit for a game window this many lines tall.
pub fn line_unit(window_height: usize) -> f64 {
    LINE_UNIT_AT_1440 * window_height as f64 / 1440.0
}

/// A row read: its letters, each one's margin (its log-probability over the
/// next best letter's, in nats), and for each O or 0 how likely it is an O.
#[derive(Clone, Debug, PartialEq)]
pub struct PixelLetters {
    pub text: String,
    pub margins: Vec<f64>,
    /// (letter index, probability of O) for each O or 0.
    pub o0: Vec<(usize, f64)>,
}

impl PixelLetters {
    /// The least margin; NaN with no letters.
    pub fn min_margin(&self) -> f64 {
        if self.margins.is_empty() {
            return f64::NAN;
        }
        // LINQ's Min: NaN if any is.
        let mut m = f64::INFINITY;
        for &v in &self.margins {
            if v.is_nan() {
                return f64::NAN;
            }
            m = m.min(v);
        }
        m
    }
}

/// The reader file with its layers quantised.
pub struct ReaderModel {
    pub file: ReaderFile,
    layers: Vec<Layer>,
    scales: Vec<f32>,
}

impl ReaderModel {
    /// ReaderQuant's checks and quantisation, and ShippedModels.LoadReader's:
    /// the reader must read names and distances.
    pub fn new(file: ReaderFile, calibration: &Calibration) -> Result<Self, ModelError> {
        let model = Self::quantised(file, calibration)?;
        if !model.reads_names() || !model.reads_distances() {
            return Err(ModelError(
                "the shipped reader does not read names and distances in 8-bit".into(),
            ));
        }
        Ok(model)
    }

    /// IRIS 2.3's mining reader (ShippedModels.LoadMiningReader): digits
    /// and commas, nothing else.
    pub fn mining(file: ReaderFile, calibration: &Calibration) -> Result<Self, ModelError> {
        if file.charset.iter().collect::<String>() != MINING_CHARSET {
            return Err(ModelError(
                "the shipped mining reader does not read digits and commas".into(),
            ));
        }
        Self::quantised(file, calibration)
    }

    /// ReaderQuant's checks and quantisation, whatever the reader reads.
    fn quantised(file: ReaderFile, calibration: &Calibration) -> Result<Self, ModelError> {
        if !file.raw {
            return Err(ModelError(
                "the reader standardises its input; only raw-input readers are read now".into(),
            ));
        }
        let count = file.layers.len();
        let clips = &calibration.clips;
        if count < 2
            || clips.len() != count - 1
            || clips
                .iter()
                .any(|&c| !(c >= Calibration::MIN_CLIP) || !c.is_finite())
            || file
                .layers
                .iter()
                .any(|l| l.w.iter().chain(&l.b).any(|v| !v.is_finite()))
        {
            return Err(ModelError(
                "the calibration does not match the reader's layers".into(),
            ));
        }
        for (i, l) in file.layers.iter().enumerate() {
            let last = i == count - 1;
            let bad = if last {
                l.relu || l.residual || l.pool_h != 1 || l.pool_w != 1
            } else {
                !l.relu || (i == 0 && l.residual)
            };
            if bad {
                return Err(ModelError(format!(
                    "the reader's layer {} does not fit 7-bit unsigned activations",
                    l.name
                )));
            }
        }
        let scales: Vec<f32> = (0..count)
            .map(|i| {
                if i == 0 {
                    file.in_scale as f32
                } else {
                    (clips[i - 1] / quant::ACT_MAX as f64) as f32
                }
            })
            .collect();
        let mut layers = Vec::with_capacity(count);
        for (i, l) in file.layers.iter().enumerate() {
            let mut q = Layer::shape(
                l.o,
                l.i,
                l.kh,
                l.kw,
                (1, 1),
                (l.pad_y, l.pad_x),
                (1, 1),
                l.relu,
                l.residual,
            );
            let first = i == 0;
            q.quantise(
                &l.w,
                &l.b,
                scales[i],
                if first { file.zero_point } else { 0 },
                if first {
                    quant::FIRST_WEIGHT_MAX
                } else {
                    quant::WEIGHT_MAX
                },
                if first { 255 } else { quant::ACT_MAX },
            )
            .map_err(ModelError)?;
            layers.push(q);
        }
        Ok(ReaderModel {
            file,
            layers,
            scales,
        })
    }

    /// It has every letter a distance line uses.
    pub fn reads_distances(&self) -> bool {
        super::path::DISTANCE_ALPHABET
            .chars()
            .all(|c| self.file.charset.contains(&c))
    }

    /// It has capital letters.
    pub fn reads_names(&self) -> bool {
        self.file.charset.iter().any(|c| c.is_ascii_uppercase())
    }

    pub fn classes(&self) -> usize {
        self.file.charset.len() + 1
    }
}

/// Reads rows with one reader model (thread-safe: each read has its own
/// buffers).
#[derive(Clone)]
pub struct PixelReader {
    pub model: Arc<ReaderModel>,
}

/// A row cut and sized for the network: 24 rows of BGR bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct RowBase {
    pub width: usize,
    pub bytes: Vec<u8>,
}

impl PixelReader {
    pub fn new(model: Arc<ReaderModel>) -> Self {
        PixelReader { model }
    }

    /// PixelReader.Base: the row's box - its letters plus `side` line units
    /// each side, `above` and `below` its capitals' top - cut (the picture's
    /// edge repeated past it), sized to the network's rows, and widened by
    /// repeating its last column to a multiple of the network's.
    #[allow(clippy::too_many_arguments)]
    pub fn base(
        &self,
        image: &Image<u8>,
        ink_left: f64,
        ink_right: f64,
        cap_top: f64,
        line_unit: f64,
        side: f64,
    ) -> Option<RowBase> {
        if image.is_empty() || !(line_unit > 0.0) || !matches!(image.channels, 3 | 4) {
            return None;
        }
        let file = &self.model.file;
        let r = |v: f64| v.round_ties_even() as i64;
        let x0 = r(ink_left - side * line_unit);
        let y0 = r(cap_top - file.above * line_unit);
        let x1 = r(ink_right + 1.0 + side * line_unit);
        let y1 = r(cap_top + file.below * line_unit);
        let (w, h) = (image.width as i64, image.height as i64);
        if x1 - x0 > MAX_BASE_WIDTH as i64 * 4
            || y1 - y0 > MAX_BASE_WIDTH as i64
            || x1 <= x0
            || y1 <= y0
        {
            return None;
        }
        let (left, top, right, bottom) = (x0.max(0), y0.max(0), x1.min(w), y1.min(h));
        if right <= left || bottom <= top {
            return None;
        }
        let cut = cut_bgr(image, x0, y0, x1, y1);
        let rows = file.base_height;
        let base_w = ((cut.width as f64 * rows as f64 / cut.height as f64).round_ties_even()
            as usize)
            .max(8);
        if base_w > MAX_BASE_WIDTH {
            return None;
        }
        let sized = if cut.height != rows || cut.width != base_w {
            if rows < cut.height {
                resize_area_to(&cut, base_w, rows)
            } else {
                resize_linear_to(&cut, base_w, rows)
            }
        } else {
            cut
        };
        let multiple = file.width_multiple / file.scale;
        let padded = base_w.div_ceil(multiple) * multiple;
        let mut bytes = Vec::with_capacity(rows * padded * 3);
        for y in 0..rows {
            let row = sized.row(y);
            bytes.extend_from_slice(row);
            let last = &row[(base_w - 1) * 3..base_w * 3];
            for _ in base_w..padded {
                bytes.extend_from_slice(last);
            }
        }
        Some(RowBase {
            width: padded,
            bytes,
        })
    }

    /// ReaderQuant.Run then PixelOps.LogSoftmaxT: per column, each class's
    /// log-probability (`steps` x classes). None when the row is too narrow.
    pub fn forward(&self, base: &RowBase) -> Option<(Vec<f32>, usize)> {
        let model = &*self.model;
        let file = &model.file;
        let layers = &model.layers;
        let n = layers.len();
        let k = file.scale;
        // Each layer's input width.
        let mut widths = vec![base.width * k];
        for (i, q) in layers.iter().enumerate() {
            let wo = widths[i] as i64 + 2 * q.px as i64 - q.kw as i64 + 1;
            let pw = file.layers[i].pool_w;
            if wo < pw as i64 {
                return None;
            }
            widths.push(wo as usize / pw);
        }
        // The first layer's bytes: each base pixel repeated k x k, with the
        // zero point as its fourth channel.
        let mut rows = file.height;
        let mut inb = self.buf(0, rows, widths[0]);
        let zp = file.zero_point;
        for y in 0..rows {
            let src = (y / k) * base.width * 3;
            let mut dst = inb.off(y, 0);
            for x in 0..widths[0] {
                let p = src + (x / k) * 3;
                inb.a[dst..dst + 3].copy_from_slice(&base.bytes[p..p + 3]);
                inb.a[dst + 3] = zp;
                dst += inb.c;
            }
        }
        let mut acc = Vec::new();
        let mut head = Vec::new();
        for (i, q) in layers.iter().enumerate() {
            let l = &file.layers[i];
            let ho = rows + 2 * q.py - q.kh + 1;
            let wo = widths[i] + 2 * q.px - q.kw + 1;
            acc.resize(wo.div_ceil(8) * 8 * q.op + 64, 0);
            if i == n - 1 {
                head = vec![0f32; q.o * ho * wo];
                for y in 0..ho {
                    quant::row_sums(q, &inb, y, wo, &mut acc);
                    quant::head_row(q, &inb, y, ho, wo, &acc, &mut head);
                }
                rows = ho;
                widths[i + 1] = wo;
                break;
            }
            let pooled = (l.pool_h, l.pool_w) != (1, 1);
            // The layer's output: straight into the next layer's input, or
            // first into a plain buffer that is then max-pooled into it.
            let mut next = self.buf(i + 1, ho / l.pool_h, widths[i + 1]);
            let mut pre = Buf {
                c: next.c,
                hb: ho,
                wb: wo,
                scale: next.scale,
                ..Default::default()
            };
            if pooled {
                pre.alloc();
            }
            {
                let out = if pooled { &mut pre } else { &mut next };
                for y in 0..ho {
                    quant::row_sums(q, &inb, y, wo, &mut acc);
                    quant::epilogue(q, &inb, out, y, wo, &acc);
                }
            }
            if pooled {
                pool(&pre, &mut next, (l.pool_h, l.pool_w), ho, widths[i + 1]);
            }
            rows = ho / l.pool_h;
            inb = next;
        }
        if rows != 1 {
            return None;
        }
        let steps = widths[n];
        let classes = model.classes();
        Some((log_softmax(&head, classes, steps), steps))
    }

    /// Layer `i`'s input buffer for `h` x `w` pixels, all its zero point.
    fn buf(&self, i: usize, h: usize, w: usize) -> Buf {
        let q = &self.model.layers[i];
        let mut b = Buf {
            c: q.ip,
            py: q.py,
            px: q.px,
            hb: h + 2 * q.py + 1,
            wb: w + 2 * q.px + 8 + q.kw,
            zp: if i == 0 {
                self.model.file.zero_point
            } else {
                0
            },
            scale: self.model.scales[i],
            a: Vec::new(),
        };
        b.alloc();
        b
    }

    /// PixelReader.ReadLetters.
    pub fn read_letters(
        &self,
        image: &Image<u8>,
        ink_left: f64,
        ink_right: f64,
        cap_top: f64,
        line_unit: f64,
    ) -> Option<PixelLetters> {
        let base = self.base(
            image,
            ink_left,
            ink_right,
            cap_top,
            line_unit,
            self.model.file.side,
        )?;
        let (lp, steps) = self.forward(&base)?;
        Some(self.letters(&lp, steps))
    }

    /// The letters of a row's log-probabilities, with their margins and the
    /// O/0 evidence.
    pub fn letters(&self, lp: &[f32], steps: usize) -> PixelLetters {
        let file = &self.model.file;
        let classes = self.model.classes();
        let (o_class, zero_class) = (file.class_of('O'), file.class_of('0'));
        let mut text = String::new();
        let mut margins = Vec::new();
        let mut o0 = Vec::new();
        for (i, (k, peak, margin)) in greedy_letters(lp, steps, classes).into_iter().enumerate() {
            let ch = file.charset[k - 1];
            text.push(ch);
            margins.push(margin);
            if (ch == 'O' || ch == '0')
                && let (Some(oc), Some(zc)) = (o_class, zero_class)
            {
                let lo = lp[peak * classes + oc] as f64;
                let l0 = lp[peak * classes + zc] as f64;
                o0.push((i, 1.0 / (1.0 + (l0 - lo).exp())));
            }
        }
        PixelLetters { text, margins, o0 }
    }
}

/// The row's box cut out of the picture as BGR, the edge repeated where the
/// box passes it (OpenCV's copyMakeBorder, BORDER_REPLICATE).
pub(crate) fn cut_bgr(image: &Image<u8>, x0: i64, y0: i64, x1: i64, y1: i64) -> Image<u8> {
    let (w, h) = (x1 - x0, y1 - y0);
    let cn = image.channels;
    let mut out = Image::new(w as usize, h as usize, 3);
    let (iw, ih) = (image.width as i64, image.height as i64);
    for y in 0..h {
        let sy = (y0 + y).clamp(0, ih - 1) as usize;
        let src = image.row(sy);
        let dst = out.row_mut(y as usize);
        for x in 0..w {
            let sx = (x0 + x).clamp(0, iw - 1) as usize;
            dst[x as usize * 3..x as usize * 3 + 3].copy_from_slice(&src[sx * cn..sx * cn + 3]);
        }
    }
    out
}

/// ReaderQuant.Pool: 2 x 1 or 2 x 2 max pooling of bytes.
fn pool(pre: &Buf, next: &mut Buf, (ph, pw): (usize, usize), rows: usize, out_w: usize) {
    let c = pre.c;
    let mut y = 0;
    while y + ph <= rows {
        let a = pre.off(y, 0);
        let b = pre.off(y + 1, 0);
        let dst = next.off(y / ph, 0);
        if pw == 1 {
            for k in 0..out_w * c {
                next.a[dst + k] = pre.a[a + k].max(pre.a[b + k]);
            }
        } else {
            for x in 0..out_w {
                for ch in 0..c {
                    let l = pre.a[a + 2 * x * c + ch].max(pre.a[b + 2 * x * c + ch]);
                    let r = pre.a[a + (2 * x + 1) * c + ch].max(pre.a[b + (2 * x + 1) * c + ch]);
                    next.a[dst + x * c + ch] = l.max(r);
                }
            }
        }
        y += ph;
    }
}

/// PixelOps.LogSoftmaxT: per column, in double precision, back to single.
fn log_softmax(z: &[f32], classes: usize, steps: usize) -> Vec<f32> {
    let mut r = vec![0f32; steps * classes];
    for t in 0..steps {
        let mut m = f64::NEG_INFINITY;
        for k in 0..classes {
            m = m.max(z[k * steps + t] as f64);
        }
        let mut s = 0f64;
        for k in 0..classes {
            s += (z[k * steps + t] as f64 - m).exp();
        }
        let ls = s.ln();
        for k in 0..classes {
            r[t * classes + k] = (z[k * steps + t] as f64 - m - ls) as f32;
        }
    }
    r
}

fn best(lp: &[f32], step: usize, classes: usize) -> usize {
    let mut best = 0;
    for c in 1..classes {
        if lp[step * classes + c] > lp[step * classes + best] {
            best = c;
        }
    }
    best
}

/// PixelReader.Greedy: the letters' text and the least margin (NaN with
/// no letters; a NaN margin is dropped by the next one, as Math.Min goes).
pub fn greedy(lp: &[f32], steps: usize, classes: usize, charset: &[char]) -> (String, f64) {
    let mut text = String::new();
    let mut least = f64::NAN;
    for (k, _, margin) in greedy_letters(lp, steps, classes) {
        least = if least.is_nan() {
            margin
        } else if margin.is_nan() {
            f64::NAN
        } else {
            least.min(margin)
        };
        text.push(charset[k - 1]);
    }
    (text, least)
}

/// PixelReader.GreedyLetters: each run of one best class (not the blank)
/// is a letter, at the run's strongest column, with its margin over the
/// next best letter there.
pub fn greedy_letters(lp: &[f32], steps: usize, classes: usize) -> Vec<(usize, usize, f64)> {
    let mut letters = Vec::new();
    let mut t = 0;
    while t < steps {
        let k = best(lp, t, classes);
        if k == 0 {
            t += 1;
            continue;
        }
        let mut last = t;
        while last + 1 < steps && best(lp, last + 1, classes) == k {
            last += 1;
        }
        let mut peak = t;
        for step in t + 1..=last {
            if lp[step * classes + k] > lp[peak * classes + k] {
                peak = step;
            }
        }
        let mut other = f32::NEG_INFINITY;
        for c in 1..classes {
            if c != k && lp[peak * classes + c] > other {
                other = lp[peak * classes + c];
            }
        }
        letters.push((k, peak, (lp[peak * classes + k] - other) as f64));
        t = last + 1;
    }
    letters
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greedy_takes_runs_and_skips_blanks() {
        // Three classes (blank, A, B) over five columns: A A blank A B.
        let c = 3;
        let rows: [[f32; 3]; 5] = [
            [-3.0, -0.1, -2.0],
            [-3.0, -0.05, -2.5],
            [-0.1, -3.0, -3.0],
            [-2.0, -0.2, -1.0],
            [-2.0, -1.5, -0.3],
        ];
        let lp: Vec<f32> = rows.iter().flatten().copied().collect();
        let got = greedy_letters(&lp, 5, c);
        assert_eq!(got.len(), 3);
        assert_eq!((got[0].0, got[0].1), (1, 1), "the run's strongest column");
        assert_eq!(got[0].2, (-0.05f32 - -2.5f32) as f64);
        assert_eq!((got[1].0, got[2].0), (1, 2));
    }

    #[test]
    fn log_softmax_sums_to_one() {
        let z = [1.0f32, 2.0, 3.0, -1.0, 0.5, 0.25];
        let lp = log_softmax(&z, 3, 2);
        for t in 0..2 {
            let s: f64 = (0..3).map(|k| (lp[t * 3 + k] as f64).exp()).sum();
            assert!((s - 1.0).abs() < 1e-6);
        }
    }
}
