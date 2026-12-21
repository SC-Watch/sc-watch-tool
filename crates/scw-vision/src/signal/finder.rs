//! MiningFinder: IRIS 2.4's signal finder (finder-MS1). An 8-bit network
//! over the capture - halved while the game window is 4320 lines or more,
//! padded with its own edges when searching - whose four heat maps are the
//! scanner's symbols (the map pin before a signal's number, and the EM, IR
//! and CS badges), each with its size and centre, how likely a number
//! follows it and where that number ends; a fifth heat map marks the
//! numbers' ends on their own.

use std::sync::Arc;

use crate::image::Image;
use crate::pixel::finder::sigmoid;
use crate::pixel::quant::{self, Buf};
use crate::pixel::{Calibration, FinderFile, FinderModel, ModelError};

use super::corners::{Point2d, distance};
use super::net::{MiningReaderFile, MiningReaderModel};
use super::{FINDER_NAME, READER_NAME};

/// MiningFinder.MergeShare: a symbol within this share of a stronger one's
/// height is the same symbol.
pub const MERGE_SHARE: f64 = 0.5;

/// MiningFinder.IsMiningFile: exactly the signal heads, at the work scale
/// of the picture.
pub fn is_mining_file(file: &FinderFile) -> bool {
    file.heads
        .iter()
        .map(|h| h.trim())
        .eq(crate::pixel::files::SIGNAL_HEADS)
        && file.work_scale == 1.0
}

/// MiningFinder.Halvings: how often the picture is halved for a window
/// `window_height` lines tall (while it is `halve_from` or more).
pub fn halvings(window_height: i32, halve_from: i32) -> u32 {
    let mut halvings = 0;
    let mut height = window_height as f64;
    while halve_from >= 1 && height >= halve_from as f64 {
        height /= 2.0;
        halvings += 1;
    }
    halvings
}

/// MiningFinder.Fits.
pub fn fits(width: usize, height: usize, halvings: u32) -> bool {
    width >= 1
        && height >= 1
        && halvings < 30
        && (width >> halvings) >= 1
        && (height >> halvings) >= 1
}

/// Both mining networks, loaded and quantised once.
pub struct MiningModels {
    pub finder: Arc<FinderModel>,
    pub reader: Arc<MiningReaderModel>,
}

impl MiningModels {
    /// From the four files IRIS ships (ShippedModels.LoadMiningFinder and
    /// LoadMiningReaderParts): each calibration must name its file.
    pub fn load(
        finder: &[u8],
        finder_calibration: &str,
        reader: &[u8],
        reader_calibration: &str,
    ) -> Result<Self, ModelError> {
        let ff = FinderFile::load(finder)?;
        if !is_mining_file(&ff) {
            return Err(ModelError(
                "the shipped mining finder is not a signal finder".into(),
            ));
        }
        if Calibration::named_file(finder_calibration).as_deref() != Some(FINDER_NAME) {
            return Err(ModelError(
                "the shipped mining finder's calibration names another file".into(),
            ));
        }
        let names: Vec<&str> = ff.layers.iter().map(|l| l.name.as_str()).collect();
        let fc = Calibration::parse(finder_calibration, &names)?;
        let finder = FinderModel::new(ff, &fc)?;
        let rf = MiningReaderFile::load(reader)?;
        if Calibration::named_file(reader_calibration).as_deref() != Some(READER_NAME) {
            return Err(ModelError(
                "the shipped mining reader's calibration names another file".into(),
            ));
        }
        let names: Vec<&str> = rf.layers.iter().map(|l| l.name.as_str()).collect();
        let rc = Calibration::parse(reader_calibration, &names)?;
        let reader = MiningReaderModel::new(rf, &rc.clips)?;
        Ok(MiningModels {
            finder: Arc::new(finder),
            reader: Arc::new(reader),
        })
    }
}

/// The symbol the finder saw: its centre, width and height in picture
/// pixels (IRIS's `MiningPin`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MiningPin {
    pub centre: Point2d,
    pub width: f64,
    pub height: f64,
}

impl MiningPin {
    pub const fn new(centre: Point2d, width: f64, height: f64) -> Self {
        Self {
            centre,
            width,
            height,
        }
    }

    pub fn left(&self) -> f64 {
        self.centre.x - self.width / 2.0
    }

    pub fn right(&self) -> f64 {
        self.centre.x + self.width / 2.0
    }

    pub fn offset(&self, dx: f64, dy: f64) -> Self {
        Self {
            centre: Point2d::new(self.centre.x + dx, self.centre.y + dy),
            ..*self
        }
    }
}

/// Which symbol: the pin before a signal's number, or a badge.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignalKind {
    #[default]
    Pin,
    Em,
    Ir,
    Cs,
}

impl SignalKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SignalKind::Pin => "Pin",
            SignalKind::Em => "Em",
            SignalKind::Ir => "Ir",
            SignalKind::Cs => "Cs",
        }
    }

    fn from_index(k: u8) -> Self {
        match k {
            0 => SignalKind::Pin,
            1 => SignalKind::Em,
            2 => SignalKind::Ir,
            _ => SignalKind::Cs,
        }
    }
}

/// One symbol the finder saw: its heat, cell, size and place, kind, how
/// likely a number follows it and where the finder guesses it ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiningCandidate {
    pub score: f64,
    pub cell_y: usize,
    pub cell_x: usize,
    pub pin: MiningPin,
    pub kind: SignalKind,
    pub has_number: f64,
    pub end: Point2d,
}

/// A number's end the end heat map marks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiningEndPeak {
    pub score: f64,
    pub cell_y: usize,
    pub cell_x: usize,
    pub at: Point2d,
}

/// What one picture holds: the symbols, strongest first, and the ends.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MiningFind {
    pub candidates: Vec<MiningCandidate>,
    pub ends: Vec<MiningEndPeak>,
}

const CLASSES: usize = 4;
/// FinderQuant.InputChannels: the first layer's bytes a pixel.
const INPUT_CHANNELS: usize = 4;

/// The finder for one picture size, window height and padding: its
/// buffers, kept between pictures.
pub struct MiningFinder {
    model: Arc<FinderModel>,
    pub width: usize,
    pub height: usize,
    pub halved: u32,
    pub pad: usize,
    work_w: usize,
    work_h: usize,
    padded_w: usize,
    padded_h: usize,
    line_work: f64,
    stride: usize,
    reach: usize,
    shapes: Vec<(usize, usize)>,
    bufs: Vec<Buf>,
    acc: Vec<i32>,
    head: Vec<f32>,
    half_a: Image<u8>,
    half_b: Image<u8>,
    score: Vec<f32>,
    kind: Vec<u8>,
    heads: Heads,
}

#[derive(Clone, Copy)]
struct Heads {
    log_w: usize,
    log_h: usize,
    dx: usize,
    dy: usize,
    has_number: usize,
    end_dx: usize,
    end_dy: usize,
    end_heat: usize,
    end_ox: usize,
    end_oy: usize,
}

impl MiningFinder {
    /// None when the model is not a signal finder or the picture does not
    /// fit it (IRIS throws; its reader asks [`fits`] first).
    pub fn new(
        model: Arc<FinderModel>,
        width: usize,
        height: usize,
        halvings: u32,
        pad: usize,
    ) -> Option<Self> {
        let file = &model.file;
        if !is_mining_file(file) || !fits(width, height, halvings) {
            return None;
        }
        let h = |name: &str| file.head(name);
        let heads = Heads {
            log_w: h("log_w")?,
            log_h: h("log_h")?,
            dx: h("dx")?,
            dy: h("dy")?,
            has_number: h("has_num")?,
            end_dx: h("end_dx")?,
            end_dy: h("end_dy")?,
            end_heat: h("heat_end")?,
            end_ox: h("end_ox")?,
            end_oy: h("end_oy")?,
        };
        let (work_w, work_h) = (width >> halvings, height >> halvings);
        let pm = file.pad_multiple;
        let padded_w = (work_w + 2 * pad).div_ceil(pm) * pm;
        let padded_h = (work_h + 2 * pad).div_ceil(pm) * pm;
        let mut shapes = Vec::with_capacity(model.layers.len());
        let (mut hh, mut ww) = (padded_h, padded_w);
        for q in &model.layers {
            let (ho, wo) = (q.out_h(hh), q.out_w(ww));
            if ho < 1 || wo < 1 {
                return None;
            }
            shapes.push((ho as usize, wo as usize));
            (hh, ww) = (ho as usize, wo as usize);
        }
        let mut bufs = Vec::with_capacity(model.layers.len());
        let mut acc_len = 0;
        for (i, q) in model.layers.iter().enumerate() {
            let (ih, iw) = if i == 0 {
                (padded_h, padded_w)
            } else {
                shapes[i - 1]
            };
            let mut b = Buf {
                c: q.ip,
                py: q.py,
                px: q.px,
                hb: ih + 2 * q.py + 1,
                wb: iw + 2 * q.px + 8 * q.sx + q.dx * q.kw,
                zp: if i == 0 { model.zero_point } else { 0 },
                scale: model.scales[i],
                a: Vec::new(),
            };
            b.alloc();
            bufs.push(b);
            acc_len = acc_len.max(shapes[i].1.div_ceil(8) * 8 * q.op + 64);
        }
        let last = model.layers.last()?;
        let (ho, wo) = *shapes.last()?;
        Some(MiningFinder {
            width,
            height,
            halved: halvings,
            pad,
            work_w,
            work_h,
            padded_w,
            padded_h,
            line_work: file.line_at_1440 * file.work_scale,
            stride: file.stride,
            reach: file.peak_kernel / 2,
            shapes,
            bufs,
            acc: vec![0; acc_len],
            head: vec![0.0; last.o * ho * wo],
            half_a: Image::new(0, 0, 3),
            half_b: Image::new(0, 0, 3),
            score: Vec::new(),
            kind: Vec::new(),
            heads,
            model,
        })
    }

    /// MiningFinder.Find: the symbols (at `tau`) and the numbers' ends (at
    /// `end_tau`) in a BGR (or BGRA) picture of this size.
    pub fn find(&mut self, image: &Image<u8>, tau: f64, end_tau: f64) -> MiningFind {
        assert!(
            image.width == self.width
                && image.height == self.height
                && matches!(image.channels, 3 | 4),
            "the picture does not match the mining finder"
        );
        let mut a = std::mem::replace(&mut self.half_a, Image::new(0, 0, 3));
        let mut b = std::mem::replace(&mut self.half_b, Image::new(0, 0, 3));
        // halved into a, then b, then a again...
        for i in 0..self.halved {
            match i {
                0 => halve(image, &mut a),
                _ if i % 2 == 1 => halve(&a, &mut b),
                _ => halve(&b, &mut a),
            }
        }
        let work = match self.halved {
            0 => image,
            n if n % 2 == 1 => &a,
            _ => &b,
        };
        self.fill_input(work);
        self.half_a = a;
        self.half_b = b;
        self.forward();
        MiningFind {
            candidates: self.symbols(tau),
            ends: self.ends(end_tau),
        }
    }

    /// The network's last output: (values, channels, rows, columns).
    pub fn head(&self) -> (&[f32], usize, usize, usize) {
        let (ho, wo) = *self.shapes.last().unwrap();
        (&self.head, self.model.layers.last().unwrap().o, ho, wo)
    }

    /// MiningFinder.FillQuantInput: the picture's bytes into the first
    /// layer's 4-byte pixels inside `pad` copies of its edges, the right and
    /// bottom edges repeated out to the padded size.
    fn fill_input(&mut self, work: &Image<u8>) {
        const CH: usize = INPUT_CHANNELS;
        let step = work.channels;
        let (pad, ww, wh, pw, ph) = (
            self.pad,
            self.work_w,
            self.work_h,
            self.padded_w,
            self.padded_h,
        );
        let b = &mut self.bufs[0];
        for y in 0..wh {
            let at = b.off(y + pad, 0);
            let first = at + pad * CH;
            let src = &work.row(y)[..ww * step];
            if step == CH {
                b.a[first..first + ww * CH].copy_from_slice(src);
            } else {
                for x in 0..ww {
                    b.a[first + x * CH..first + x * CH + 3]
                        .copy_from_slice(&src[x * step..x * step + 3]);
                }
            }
            for x in 0..pad {
                b.a.copy_within(first..first + CH, at + x * CH);
            }
            let last = first + (ww - 1) * CH;
            for x in pad + ww..pw {
                b.a.copy_within(last..last + CH, at + x * CH);
            }
        }
        let row_bytes = pw * CH;
        for y in 0..pad {
            let from = b.off(pad, 0);
            let to = b.off(y, 0);
            b.a.copy_within(from..from + row_bytes, to);
        }
        for y in pad + wh..ph {
            let from = b.off(pad + wh - 1, 0);
            let to = b.off(y, 0);
            b.a.copy_within(from..from + row_bytes, to);
        }
    }

    /// FinderQuant.Run: layer by layer, row by row.
    fn forward(&mut self) {
        let layers = &self.model.layers;
        let n = layers.len();
        for (i, q) in layers.iter().enumerate() {
            let (ho, wo) = self.shapes[i];
            let (before, after) = self.bufs.split_at_mut(i + 1);
            let inb = &before[i];
            for y in 0..ho {
                quant::row_sums(q, inb, y, wo, &mut self.acc);
                if i == n - 1 {
                    quant::head_row(q, inb, y, ho, wo, &self.acc, &mut self.head);
                } else {
                    quant::epilogue(q, inb, &mut after[0], y, wo, &self.acc);
                }
            }
        }
    }

    /// Head `c` at cell (`y`, `x`) of the last run.
    pub fn at(&self, c: usize, y: usize, x: usize) -> f32 {
        let (ho, wo) = *self.shapes.last().unwrap();
        self.head[(c * ho + y) * wo + x]
    }

    /// MiningFinder.Peaks: the cells at or over `tau` that no cell within
    /// the peak kernel beats, strongest first (then top to bottom, left to
    /// right).
    fn peaks(&self, rows: usize, cols: usize, tau: f64) -> Vec<(f32, usize, usize)> {
        let threshold = tau as f32;
        let reach = self.reach;
        let mut peaks = Vec::new();
        for y in 0..rows {
            for x in 0..cols {
                let s = self.score[y * cols + x];
                if !(s >= threshold) {
                    continue;
                }
                let mut peak = true;
                'look: for yy in y.saturating_sub(reach)..=(y + reach).min(rows - 1) {
                    for xx in x.saturating_sub(reach)..=(x + reach).min(cols - 1) {
                        if self.score[yy * cols + xx] > s {
                            peak = false;
                            break 'look;
                        }
                    }
                }
                if peak {
                    peaks.push((s, y, x));
                }
            }
        }
        peaks.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
                .then(a.2.cmp(&b.2))
        });
        peaks
    }

    /// MiningFinder.ToPicture: a work pixel back in the picture's pixels.
    fn to_picture(&self, x: f64, y: f64) -> Point2d {
        let scale = (1u64 << self.halved) as f64;
        Point2d::new((x + 0.5) * scale - 0.5, (y + 0.5) * scale - 0.5)
    }

    /// MiningFinder.Symbols.
    fn symbols(&mut self, tau: f64) -> Vec<MiningCandidate> {
        let (rows, cols) = *self.shapes.last().unwrap();
        self.score.clear();
        self.kind.clear();
        for y in 0..rows {
            for x in 0..cols {
                let mut best = sigmoid(self.at(0, y, x));
                let mut kind = 0u8;
                for k in 1..CLASSES {
                    let s = sigmoid(self.at(k, y, x));
                    if s > best {
                        best = s;
                        kind = k as u8;
                    }
                }
                self.score.push(best);
                self.kind.push(kind);
            }
        }
        let scale = (1u64 << self.halved) as f64;
        let stride = self.stride as f64;
        let pad = self.pad as f64;
        let h = self.heads;
        let mut found: Vec<MiningCandidate> = Vec::new();
        for (s, cy, cx) in self.peaks(rows, cols, tau) {
            let x = (cx as f64 + 0.5 + self.at(h.dx, cy, cx) as f64) * stride - pad;
            let y = (cy as f64 + 0.5 + self.at(h.dy, cy, cx) as f64) * stride - pad;
            let height = (self.at(h.log_h, cy, cx) as f64).exp() * self.line_work;
            let pin = MiningPin::new(
                self.to_picture(x, y),
                (self.at(h.log_w, cy, cx) as f64).exp() * self.line_work * scale,
                height * scale,
            );
            if found
                .iter()
                .any(|kept| distance(kept.pin.centre, pin.centre) <= MERGE_SHARE * kept.pin.height)
            {
                continue;
            }
            let has_number = 1.0 / (1.0 + (-(self.at(h.has_number, cy, cx) as f64)).exp());
            let end = self.to_picture(
                x + self.at(h.end_dx, cy, cx) as f64 * height,
                y + self.at(h.end_dy, cy, cx) as f64 * height,
            );
            found.push(MiningCandidate {
                score: s as f64,
                cell_y: cy,
                cell_x: cx,
                pin,
                kind: SignalKind::from_index(self.kind[cy * cols + cx]),
                has_number,
                end,
            });
        }
        found
    }

    /// MiningFinder.Ends.
    fn ends(&mut self, tau: f64) -> Vec<MiningEndPeak> {
        let (rows, cols) = *self.shapes.last().unwrap();
        let h = self.heads;
        for y in 0..rows {
            for x in 0..cols {
                self.score[y * cols + x] = sigmoid(self.at(h.end_heat, y, x));
            }
        }
        let stride = self.stride as f64;
        let pad = self.pad as f64;
        self.peaks(rows, cols, tau)
            .into_iter()
            .map(|(s, cy, cx)| MiningEndPeak {
                score: s as f64,
                cell_y: cy,
                cell_x: cx,
                at: self.to_picture(
                    (cx as f64 + 0.5 + self.at(h.end_ox, cy, cx) as f64) * stride - pad,
                    (cy as f64 + 0.5 + self.at(h.end_oy, cy, cx) as f64) * stride - pad,
                ),
            })
            .collect()
    }
}

/// MiningFinder.Halve: each 2 x 2 block's mean, rounded, into 3 channels.
fn halve(source: &Image<u8>, into: &mut Image<u8>) {
    let (width, height, step) = (source.width / 2, source.height / 2, source.channels);
    if into.width != width || into.height != height || into.channels != 3 {
        *into = Image::new(width, height, 3);
    }
    for y in 0..height {
        let (r0, r1) = (source.row(2 * y), source.row(2 * y + 1));
        let out = into.row_mut(y);
        for x in 0..width {
            let (a, b) = (2 * x * step, 2 * x * step + step);
            for c in 0..3 {
                out[x * 3 + c] = ((r0[a + c] as u32
                    + r0[b + c] as u32
                    + r1[a + c] as u32
                    + r1[b + c] as u32
                    + 2)
                    >> 2) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halvings_count_from_4320_lines() {
        assert_eq!(halvings(1440, 4320), 0);
        assert_eq!(halvings(4319, 4320), 0);
        assert_eq!(halvings(4320, 4320), 1);
        assert_eq!(halvings(8640, 4320), 2);
        assert_eq!(halvings(8640, 0), 0);
    }

    #[test]
    fn halving_rounds_each_block() {
        let src = Image::from_vec(2, 2, 3, vec![0, 1, 2, 1, 1, 2, 1, 2, 2, 1, 2, 3]);
        let mut out = Image::new(0, 0, 3);
        halve(&src, &mut out);
        // (0+1+1+1+2)>>2 = 1, (1+1+2+2+2)>>2 = 2, (2+2+2+3+2)>>2 = 2
        assert_eq!(out.data, vec![1, 2, 2]);
    }
}
