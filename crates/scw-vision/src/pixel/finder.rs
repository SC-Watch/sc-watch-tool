//! IRIS 2.2's nameplate finder (Core/Detection/PlateFinder.cs, FinderQuant.cs
//! and Pipeline/FinderBirths.cs's FinderPass): a small 8-bit network over the
//! picture at half its 1440-line size, whose heat peaks are plates' distance
//! lines, each with its box, its speed group, how many name rows sit above it
//! and where each row's letters start, end and stand.

use std::sync::Arc;

use super::files::{Calibration, FinderFile, ModelError};
use super::quant::{self, Buf, Layer};
use crate::Image;
use crate::cv::resize_area_to;

/// One row of a plate's name, in picture pixels: where its letters start
/// and end, and the top of its capitals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinderRow {
    pub left: f64,
    pub right: f64,
    pub cap: f64,
    pub left_found: bool,
    pub right_found: bool,
}

/// One plate the finder found: its distance line's box and what it says of
/// the rows above.
#[derive(Clone, Debug, PartialEq)]
pub struct FinderCandidate {
    pub score: f32,
    pub cell_y: usize,
    pub cell_x: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub speed_group: bool,
    /// Name rows above the line (0 to 3).
    pub rows: usize,
    pub name_top: f64,
    /// Where the distance itself ends (a speed group follows it).
    pub dist_right: f64,
    /// The name rows, lowest first.
    pub row_edges: Option<Vec<FinderRow>>,
}

impl FinderCandidate {
    /// The same candidate moved by (dx, dy).
    pub fn offset(&self, dx: f64, dy: f64) -> Self {
        let mut c = self.clone();
        c.x += dx;
        c.y += dy;
        c.name_top += dy;
        c.dist_right += dx;
        if let Some(rows) = &mut c.row_edges {
            for r in rows {
                r.left += dx;
                r.right += dx;
                r.cap += dy;
            }
        }
        c
    }
}

/// The finder file with its layers quantised: built once, shared by every
/// picture size.
pub struct FinderModel {
    pub file: FinderFile,
    layers: Vec<Layer>,
    zero_point: u8,
    scales: Vec<f32>,
}

impl FinderModel {
    /// FinderQuant's checks and quantisation (IRIS's are size-independent).
    pub fn new(file: FinderFile, calibration: &Calibration) -> Result<Self, ModelError> {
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
                "the calibration does not match the finder's layers".into(),
            ));
        }
        if file.channels != ["B", "G", "R"] {
            return Err(ModelError(
                "the 8-bit finder reads the channels B, G, R only".into(),
            ));
        }
        let zp = -file.in_offset / file.in_scale;
        if (zp - zp.round()).abs() > 1e-9 || !(0.0..=255.0).contains(&zp) {
            return Err(ModelError(
                "the finder's input offset is not a whole byte".into(),
            ));
        }
        let zero_point = zp.round_ties_even() as u8;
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
                (l.stride_y, l.stride_x),
                (l.pad_y, l.pad_x),
                (l.dil_y, l.dil_x),
                l.relu,
                l.residual,
            );
            let first = i == 0;
            q.quantise(
                &l.w,
                &l.b,
                scales[i],
                if first { zero_point } else { 0 },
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
        Ok(FinderModel {
            file,
            layers,
            zero_point,
            scales,
        })
    }

    /// The size the network sees a `width` x `height` picture at, for a game
    /// window `window_height` lines tall (half its 1440-line size).
    pub fn work_size(&self, width: usize, height: usize, window_height: usize) -> (i64, i64) {
        let factor = self.file.work_scale * 1440.0 / window_height as f64;
        (
            (width as f64 * factor).round_ties_even() as i64,
            (height as f64 * factor).round_ties_even() as i64,
        )
    }

    /// PlateFinder.Fits.
    pub fn fits(&self, width: usize, height: usize, window_height: usize) -> bool {
        if width < 1 || height < 1 || window_height < 1 {
            return false;
        }
        let (w, h) = self.work_size(width, height, window_height);
        w >= 1 && h >= 1 && w <= width as i64 && h <= height as i64
    }
}

pub(crate) fn sigmoid(logit: f32) -> f32 {
    1.0f32 / (1.0f32 + (-logit).exp())
}

/// The finder for one picture size: its buffers, kept between pictures.
pub struct PlateFinder {
    model: Arc<FinderModel>,
    pub width: usize,
    pub height: usize,
    work_w: usize,
    work_h: usize,
    padded_w: usize,
    padded_h: usize,
    scale_x: f64,
    scale_y: f64,
    line_work: f64,
    shapes: Vec<(usize, usize)>,
    bufs: Vec<Buf>,
    acc: Vec<i32>,
    head: Vec<f32>,
    /// Peaks above tau before the merge, from the last run.
    pub last_peaks: usize,
}

impl PlateFinder {
    /// None when the picture does not fit the finder (too small, or a game
    /// window under 720 lines).
    pub fn new(
        model: Arc<FinderModel>,
        width: usize,
        height: usize,
        window_height: usize,
    ) -> Option<Self> {
        if !model.fits(width, height, window_height) {
            return None;
        }
        let file = &model.file;
        let (ww, wh) = model.work_size(width, height, window_height);
        let (work_w, work_h) = (ww as usize, wh as usize);
        let pm = file.pad_multiple;
        let padded_w = work_w.div_ceil(pm) * pm;
        let padded_h = work_h.div_ceil(pm) * pm;
        let mut shapes = Vec::with_capacity(model.layers.len());
        let (mut h, mut w) = (padded_h, padded_w);
        for q in &model.layers {
            let (ho, wo) = (q.out_h(h), q.out_w(w));
            if ho < 1 || wo < 1 {
                return None;
            }
            shapes.push((ho as usize, wo as usize));
            (h, w) = (ho as usize, wo as usize);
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
        let last = model.layers.last().unwrap();
        let (ho, wo) = *shapes.last().unwrap();
        Some(PlateFinder {
            width,
            height,
            work_w,
            work_h,
            padded_w,
            padded_h,
            scale_x: width as f64 / work_w as f64,
            scale_y: height as f64 / work_h as f64,
            line_work: file.line_at_1440 * file.work_scale,
            shapes,
            bufs,
            acc: vec![0; acc_len],
            head: vec![0.0; last.o * ho * wo],
            last_peaks: 0,
            model,
        })
    }

    /// The network's last output: (values, channels, rows, columns).
    pub fn head(&self) -> (&[f32], usize, usize, usize) {
        let (ho, wo) = *self.shapes.last().unwrap();
        (&self.head, self.model.layers.last().unwrap().o, ho, wo)
    }

    /// PlateFinder.Run: the plates in a BGR (or BGRA) picture of this size.
    pub fn run(&mut self, image: &Image<u8>, tau: f64) -> Vec<FinderCandidate> {
        self.run_net(image);
        self.read_out(tau)
    }

    /// The network on a picture of this size, its heads left in [`Self::head`]
    /// for whoever reads them (the plates here, IRIS 2.3's mining finder the
    /// signal's box).
    pub fn run_net(&mut self, image: &Image<u8>) {
        assert!(
            image.width == self.width
                && image.height == self.height
                && matches!(image.channels, 3 | 4),
            "the picture does not match the finder's size"
        );
        let small;
        let work = if self.work_w != self.width || self.work_h != self.height {
            small = resize_area_to(image, self.work_w, self.work_h);
            &small
        } else {
            image
        };
        self.fill_input(work);
        self.forward();
    }

    /// The model this finder runs.
    pub fn model(&self) -> &FinderModel {
        &self.model
    }

    /// The picture's pixels per work pixel, across and down.
    pub fn scale(&self) -> (f64, f64) {
        (self.scale_x, self.scale_y)
    }

    /// The text line's height at the work size.
    pub fn line_work(&self) -> f64 {
        self.line_work
    }

    /// PlateFinder.FillQuantInput: the picture's bytes into the first
    /// layer's 4-byte pixels, the right and bottom edges repeated out to the
    /// padded size.
    fn fill_input(&mut self, work: &Image<u8>) {
        const CH: usize = 4;
        let step = work.channels;
        let b = &mut self.bufs[0];
        for y in 0..self.padded_h {
            let at = b.off(y, 0);
            if y < self.work_h {
                let src = work.row(y);
                if step == CH {
                    b.a[at..at + self.work_w * CH].copy_from_slice(src);
                } else {
                    for x in 0..self.work_w {
                        b.a[at + x * CH..at + x * CH + 3]
                            .copy_from_slice(&src[x * step..x * step + 3]);
                    }
                }
                let last = at + (self.work_w - 1) * CH;
                for x in self.work_w..self.padded_w {
                    b.a.copy_within(last..last + CH, at + x * CH);
                }
            } else {
                let from = b.off(self.work_h - 1, 0);
                b.a.copy_within(from..from + self.padded_w * CH, at);
            }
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

    /// PlateFinder.ReadOut: heat peaks at or over tau, the weaker of two on
    /// the same line dropped, then the other heads read at each.
    fn read_out(&mut self, tau: f64) -> Vec<FinderCandidate> {
        let model = self.model.clone();
        let file = &model.file;
        let (rows_n, cols_n) = *self.shapes.last().unwrap();
        let reach = file.peak_kernel / 2;
        let threshold = tau as f32;
        let stride = file.stride as f64;
        let mut peaks = Vec::new();
        for y in 0..rows_n {
            for x in 0..cols_n {
                let score = sigmoid(self.at(0, y, x));
                if !(score >= threshold) {
                    continue;
                }
                let mut peak = true;
                'n: for yy in y.saturating_sub(reach)..=(y + reach).min(rows_n - 1) {
                    for xx in x.saturating_sub(reach)..=(x + reach).min(cols_n - 1) {
                        if sigmoid(self.at(0, yy, xx)) > score {
                            peak = false;
                            break 'n;
                        }
                    }
                }
                if !peak {
                    continue;
                }
                let w = (self.at(1, y, x) as f64).exp() * self.line_work;
                let h = (self.at(2, y, x) as f64).exp() * self.line_work;
                let cx = (x as f64 + 0.5 + self.at(3, y, x) as f64) * stride;
                let cy = (y as f64 + 0.5 + self.at(4, y, x) as f64) * stride;
                peaks.push(FinderCandidate {
                    score,
                    cell_y: y,
                    cell_x: x,
                    x: (cx - w / 2.0) * self.scale_x,
                    y: (cy - h / 2.0) * self.scale_y,
                    w: w * self.scale_x,
                    h: h * self.scale_y,
                    speed_group: false,
                    rows: 0,
                    name_top: f64::NAN,
                    dist_right: f64::NAN,
                    row_edges: None,
                });
            }
        }
        self.last_peaks = peaks.len();
        peaks.sort_by(|p, q| {
            q.score
                .partial_cmp(&p.score)
                .unwrap()
                .then(p.cell_y.cmp(&q.cell_y))
                .then(p.cell_x.cmp(&q.cell_x))
        });
        let mut kept: Vec<FinderCandidate> = Vec::new();
        for c in peaks {
            let drop = kept.iter().any(|k| {
                if ((c.y + c.h / 2.0) - (k.y + k.h / 2.0)).abs()
                    - file.merge_dy_lines * c.h.min(k.h)
                    > 0.0
                {
                    return false;
                }
                let overlap = (c.x + c.w).min(k.x + k.w) - c.x.max(k.x);
                overlap >= file.merge_overlap * c.w.min(k.w)
            });
            if !drop {
                kept.push(c);
            }
        }
        let (h_sg, h_rows, h_top, h_right) = (
            file.head("sg"),
            file.head("rows0"),
            file.head("ntop"),
            file.head("dright"),
        );
        for c in &mut kept {
            let (Some(sg), Some(rows0), Some(top), Some(right)) = (h_sg, h_rows, h_top, h_right)
            else {
                c.speed_group = c.w / c.h >= file.sg_aspect;
                continue;
            };
            let (cy, cx) = (c.cell_y, c.cell_x);
            let mut rows = 0;
            for k in 1..4 {
                if self.at(rows0 + k, cy, cx) > self.at(rows0 + rows, cy, cx) {
                    rows = k;
                }
            }
            c.rows = rows;
            c.name_top = if rows > 0 {
                c.y - self.at(top, cy, cx) as f64 * self.line_work * self.scale_y
            } else {
                f64::NAN
            };
            c.dist_right =
                c.x + c.w - self.at(right, cy, cx).max(0.0) as f64 * self.line_work * self.scale_x;
            c.speed_group = sigmoid(self.at(sg, cy, cx)) >= file.sg_threshold as f32;
        }
        if file.version == 3
            && let (Some(edge), Some(end)) = (file.head("r1l"), file.head("endl"))
        {
            for c in &mut kept {
                c.row_edges = Some(self.row_edges(c, edge, end));
            }
        }
        kept
    }

    /// PlateFinder.RowEdges: each row's ends from the edge heads at the peak,
    /// then each end looked for again near there (EndSearch).
    fn row_edges(&self, c: &FinderCandidate, edge: usize, end: usize) -> Vec<FinderRow> {
        let (cy, cx) = (c.cell_y, c.cell_x);
        let line = self.line_work;
        let stride = self.model.file.stride as f64;
        let height = (self.at(2, cy, cx) as f64).exp() * line;
        let centre = (cx as f64 + 0.5 + self.at(3, cy, cx) as f64) * stride;
        let top = (cy as f64 + 0.5 + self.at(4, cy, cx) as f64) * stride - height / 2.0;
        (0..c.rows)
            .map(|k| {
                let h0 = edge + 3 * k;
                let left = centre - self.at(h0, cy, cx) as f64 * line;
                let right = centre + self.at(h0 + 1, cy, cx) as f64 * line;
                let cap = top - self.at(h0 + 2, cy, cx) as f64 * line;
                let (lx, lf, lc) = self.end_search(end, end + 2, end, left, cap);
                let (rx, rf, rc) = self.end_search(end + 1, end + 3, end, right, cap);
                let cap_top = if lf && rf {
                    (lc + rc) / 2.0
                } else if lf {
                    lc
                } else if rf {
                    rc
                } else {
                    cap
                };
                FinderRow {
                    left: lx * self.scale_x,
                    right: rx * self.scale_x,
                    cap: cap_top * self.scale_y,
                    left_found: lf,
                    right_found: rf,
                }
            })
            .collect()
    }

    /// PlateFinder.EndSearch: the best end score in a window around (x,
    /// cap); its offset and cap when it clears the file's EndTau.
    fn end_search(
        &self,
        head_score: usize,
        head_dx: usize,
        head_end: usize,
        x: f64,
        cap: f64,
    ) -> (f64, bool, f64) {
        let file = &self.model.file;
        let (rows_n, cols_n) = *self.shapes.last().unwrap();
        let line = self.line_work;
        let stride = file.stride as f64;
        let reach_x = file.end_win_x * line;
        let reach_y = file.end_win_y * line;
        let middle = cap + file.end_mid * line;
        let fl = |v: f64| v.floor() as i64;
        let y0 = fl((middle - reach_y) / stride).max(0);
        let y1 = fl((middle + reach_y) / stride).min(rows_n as i64 - 1);
        let x0 = fl((x - reach_x) / stride).max(0);
        let x1 = fl((x + reach_x) / stride).min(cols_n as i64 - 1);
        let mut best = f32::NAN;
        let (mut by, mut bx) = (-1i64, -1i64);
        for yy in y0..=y1 {
            if ((yy as f64 + 0.5) * stride - middle).abs() > reach_y {
                continue;
            }
            for xx in x0..=x1 {
                if ((xx as f64 + 0.5) * stride - x).abs() > reach_x {
                    continue;
                }
                let score = sigmoid(self.at(head_score, yy as usize, xx as usize));
                if by < 0 || score > best {
                    best = score;
                    by = yy;
                    bx = xx;
                }
            }
        }
        if by < 0 || !(best as f64 >= file.end_tau) {
            return (x, false, f64::NAN);
        }
        let (by, bx) = (by as usize, bx as usize);
        (
            (bx as f64 + 0.5) * stride + self.at(head_dx, by, bx) as f64 * line,
            true,
            (by as f64 + 0.5) * stride - self.at(head_end + 4, by, bx) as f64 * line,
        )
    }
}

/// FinderPass: a finder per picture size (the last two kept), all for one
/// game window height; at the file's own tau.
pub struct FinderPass {
    pub model: Arc<FinderModel>,
    window_height: usize,
    finders: Vec<PlateFinder>,
}

impl FinderPass {
    pub fn new(model: Arc<FinderModel>) -> Self {
        FinderPass {
            model,
            window_height: 0,
            finders: Vec::new(),
        }
    }

    pub fn fits(&self, width: usize, height: usize, window_height: usize) -> bool {
        self.model.fits(width, height, window_height)
    }

    pub fn run(&mut self, image: &Image<u8>, window_height: usize) -> Vec<FinderCandidate> {
        if self.window_height != window_height {
            self.finders.clear();
            self.window_height = window_height;
        }
        let tau = self.model.file.tau;
        let at = self
            .finders
            .iter()
            .position(|f| f.width == image.width && f.height == image.height);
        let at = match at {
            Some(i) => i,
            None => {
                let Some(f) =
                    PlateFinder::new(self.model.clone(), image.width, image.height, window_height)
                else {
                    return Vec::new();
                };
                self.finders.push(f);
                if self.finders.len() > 2 {
                    self.finders.remove(0);
                }
                self.finders.len() - 1
            }
        };
        self.finders[at].run(image, tau)
    }
}
