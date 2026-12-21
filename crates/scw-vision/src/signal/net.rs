//! IRIS 2.4's mining number reader (reader-MN1): its file (MiningReaderFile,
//! `IRISMR01`) and its 8-bit network (MiningReaderQuant).
//!
//! The network reads a crop of the number - its colours and, for each
//! pixel, a byte for how far it lies below the digits' line and right of
//! the number's start - through convolutions (some pooled), then an
//! attention layer that weighs each column's rows and folds them into one,
//! then 1-row convolutions to a column of 16 token scores per step: blank,
//! the digits, the comma, and the four symbols.
//!
//! The arithmetic is IRIS's to the bit: the byte sums of [`crate::pixel`]'s
//! 8-bit layers (the first with its zero point taken off the sums, the raw
//! bias added after), byte maxima for the pooling, and the attention's
//! softmax in single precision as IRIS's MathF does it.

use crate::pixel::ModelError;
use crate::pixel::files::Bytes;
use crate::pixel::quant::{self, Buf, Layer};

use super::crop;

/// One layer as the file has it (MiningReaderFile.Layer).
#[derive(Clone, Debug, PartialEq)]
pub struct ReaderLayer {
    pub name: String,
    pub o: usize,
    pub i: usize,
    pub kh: usize,
    pub kw: usize,
    pub pad_y: usize,
    pub pad_x: usize,
    pub dil_x: usize,
    pub relu: bool,
    pub residual: bool,
    pub pool_h: usize,
    pub pool_w: usize,
    /// O x I x Kh x Kw, as written.
    pub w: Vec<f32>,
    pub b: Vec<f32>,
}

/// A mining reader file, checked as IRIS checks it.
#[derive(Clone, Debug, PartialEq)]
pub struct MiningReaderFile {
    pub design: String,
    pub info: String,
    pub in_scale: f64,
    pub zero_point: u8,
    pub layers: Vec<ReaderLayer>,
    /// The attention layer's index.
    pub attention: usize,
}

impl MiningReaderFile {
    pub const MAGIC: &'static [u8; 8] = b"IRISMR01";
    pub const CHANNEL_LIST: &'static str = "B,G,R,py,px";
    pub const TOKEN_LIST: &'static str = "0 1 2 3 4 5 6 7 8 9 , PIN IR EM CS";
    pub const ATTENTION_NAME: &'static str = "att";
    pub const CLASSES: usize = 16;
    pub const COMMA_CLASS: usize = 11;
    pub const PIN_CLASS: usize = 12;
    const MAX_LAYERS: usize = 64;

    pub fn load(bytes: &[u8]) -> Result<Self, ModelError> {
        let bad = |why: &str| Err(ModelError(why.to_string()));
        let mut r = Bytes::new(bytes, "mining reader");
        if bytes.len() < 8 || &bytes[..8] != Self::MAGIC {
            return bad("not a mining reader file");
        }
        r.take(8)?;
        if r.u32()? != 1 {
            return bad("unknown mining reader file version");
        }
        let design = r.text()?;
        let info = r.text()?;
        let in_scale = r.f64()?;
        let zero_point = r.size()?;
        if !(in_scale > 0.0) || !in_scale.is_finite() || zero_point > 255 {
            return bad("mining reader input out of range");
        }
        if r.text()? != Self::CHANNEL_LIST || r.text()? != Self::TOKEN_LIST {
            return bad("the mining reader's channels or tokens are not the ones IRIS reads");
        }
        for value in crop::RULE {
            if r.f64()? != value {
                return bad("the mining reader was trained on another crop rule");
            }
        }
        let n = r.size()?;
        if !(4..=Self::MAX_LAYERS).contains(&n) {
            return bad("mining reader layers out of range");
        }
        let mut attention: Option<usize> = None;
        let mut layers = Vec::with_capacity(n);
        for k in 0..n {
            let name = r.text()?;
            let (o, i, kh, kw) = (r.size()?, r.size()?, r.size()?, r.size()?);
            let (py, px, dil) = (r.size()?, r.size()?, r.size()?);
            let (relu, res) = (r.u32()?, r.u32()?);
            let (ph, pw) = (r.size()?, r.size()?);
            if o < 1
                || i < 1
                || kh < 1
                || kw < 1
                || kh % 2 != 1
                || kw % 2 != 1
                || dil < 1
                || relu > 1
                || res > 1
                || py != kh / 2
                || px != kw / 2 * dil
                || !((ph == 1 && pw == 1) || (ph == 2 && (pw == 1 || pw == 2)))
            {
                return bad("mining reader layer out of range");
            }
            let count = o
                .checked_mul(i)
                .and_then(|v| v.checked_mul(kh))
                .and_then(|v| v.checked_mul(kw))
                .filter(|&v| v <= i32::MAX as usize)
                .ok_or_else(|| {
                    ModelError("the mining reader file is cut short or damaged".into())
                })?;
            let w = r.floats(count)?;
            let b = r.floats(o)?;
            if name == Self::ATTENTION_NAME {
                if attention.is_some() {
                    return bad("the mining reader has two attention layers");
                }
                attention = Some(k);
            }
            layers.push(ReaderLayer {
                name,
                o,
                i,
                kh,
                kw,
                pad_y: py,
                pad_x: px,
                dil_x: dil,
                relu: relu == 1,
                residual: res == 1,
                pool_h: ph,
                pool_w: pw,
                w,
                b,
            });
        }
        if !r.at_end() {
            return bad("extra bytes after the mining reader's layers");
        }
        let f = MiningReaderFile {
            design,
            info,
            in_scale,
            zero_point: zero_point as u8,
            layers,
            attention: attention.unwrap_or(usize::MAX),
        };
        f.check()?;
        Ok(f)
    }

    /// MiningReaderFile.Check: the attention layer in its place, each
    /// layer fitting the one before, the last giving the tokens.
    fn check(&self) -> Result<(), ModelError> {
        let count = self.layers.len();
        let at = self.attention;
        if at == usize::MAX || at < 1 || at + 3 > count {
            return Err(ModelError(
                "the mining reader's attention layer is missing or misplaced".into(),
            ));
        }
        let mut channels = Self::CHANNEL_LIST.split(',').count();
        for (k, l) in self.layers.iter().enumerate() {
            let attention = k == at;
            let last = k == count - 1;
            let unpooled = l.pool_h == 1 && l.pool_w == 1;
            let fits = l.i == channels
                && (!l.residual || (l.o == l.i && unpooled && k > 0))
                && if k < at {
                    l.dil_x == 1 && l.relu
                } else if attention {
                    l.o == 1 && l.kh == 1 && l.kw == 1 && !l.relu && !l.residual && unpooled
                } else {
                    l.kh == 1
                        && unpooled
                        && if last {
                            !l.relu && !l.residual && l.o == Self::CLASSES
                        } else {
                            l.relu
                        }
                };
            if !fits || l.w.iter().chain(&l.b).any(|v| !v.is_finite()) {
                return Err(ModelError(format!(
                    "the mining reader's layer {} does not fit",
                    l.name
                )));
            }
            if !attention {
                channels = l.o;
            }
        }
        Ok(())
    }
}

/// MiningReaderQuant.InputChannels: the first layer's bytes a pixel (B, G,
/// R, the two positions, then the zero point).
pub const INPUT_CHANNELS: usize = 8;

/// The reader's layers quantised: built once, shared by every reader.
pub struct MiningReaderModel {
    pub file: MiningReaderFile,
    layers: Vec<Layer>,
    pools: Vec<(usize, usize)>,
    scales: Vec<f32>,
    /// The zero point times each first-layer output's byte weights, taken
    /// off its sums.
    first_shift: Vec<i32>,
}

impl MiningReaderModel {
    /// MiningReaderQuant's constructor: `clips` from the calibration.
    pub fn new(file: MiningReaderFile, clips: &[f64]) -> Result<Self, ModelError> {
        let count = file.layers.len();
        if clips.len() != count - 1 || clips.iter().any(|&c| !(c >= 1e-3) || !c.is_finite()) {
            return Err(ModelError(
                "the calibration does not match the mining reader's layers".into(),
            ));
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
        let mut pools = Vec::with_capacity(count);
        for (i, l) in file.layers.iter().enumerate() {
            let mut q = Layer::shape(
                l.o,
                l.i,
                l.kh,
                l.kw,
                (1, 1),
                (l.pad_y, l.pad_x),
                (1, l.dil_x),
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
            pools.push((l.pool_h, l.pool_w));
        }
        let first = &mut layers[0];
        let taps = first.i * first.kh * first.kw;
        let mut first_shift = vec![0; first.o];
        for (o, shift) in first_shift.iter_mut().enumerate() {
            let sum: i32 = first.wq[o * taps..(o + 1) * taps]
                .iter()
                .map(|&w| w as i32)
                .sum();
            *shift = file.zero_point as i32 * sum;
            first.cb[o] = file.layers[0].b[o];
        }
        Ok(MiningReaderModel {
            file,
            layers,
            pools,
            scales,
            first_shift,
        })
    }
}

/// The network's token scores for one crop: `classes` rows of `steps`
/// (IRIS's PixelTensor `logits`, C x 1 x W).
#[derive(Clone, Debug, PartialEq)]
pub struct Logits {
    pub classes: usize,
    pub steps: usize,
    /// `[class * steps + step]`.
    pub data: Vec<f32>,
}

impl Logits {
    pub fn at(&self, class: usize, step: usize) -> f32 {
        self.data[class * self.steps + step]
    }
}

/// MiningReaderQuant: the network with its buffers, grown to the largest
/// crop seen and kept.
pub struct MiningReaderQuant {
    model: std::sync::Arc<MiningReaderModel>,
    bufs: Vec<Buf>,
    pre: Vec<Option<Buf>>,
    acc: Vec<Vec<i32>>,
    rows: Vec<usize>,
    widths: Vec<usize>,
    head: Vec<f32>,
    head_stride: usize,
    row_max: Vec<u8>,
    scores: Vec<f32>,
    weights: Vec<f32>,
    sum: Vec<f32>,
    across: Vec<u8>,
    capacity_rows: usize,
    capacity_width: usize,
}

impl MiningReaderQuant {
    pub fn new(model: std::sync::Arc<MiningReaderModel>) -> Self {
        let count = model.layers.len();
        let bufs = model
            .layers
            .iter()
            .enumerate()
            .map(|(i, q)| Buf {
                c: q.ip,
                py: q.py,
                px: q.px,
                hb: 0,
                wb: 0,
                zp: if i == 0 { model.file.zero_point } else { 0 },
                scale: model.scales[i],
                a: Vec::new(),
            })
            .collect();
        MiningReaderQuant {
            bufs,
            pre: vec![None; count],
            acc: vec![Vec::new(); count],
            rows: vec![0; count + 1],
            widths: vec![0; count + 1],
            head: Vec::new(),
            head_stride: 0,
            row_max: Vec::new(),
            scores: Vec::new(),
            weights: Vec::new(),
            sum: Vec::new(),
            across: Vec::new(),
            capacity_rows: 0,
            capacity_width: 0,
            model,
        }
    }

    pub fn model(&self) -> &MiningReaderModel {
        &self.model
    }

    /// MiningReaderQuant.Run: the token scores for a `width` x `height` crop
    /// of `channels`-byte pixels (BGR first), the number starting at column
    /// `start_x`, its line at row `line_y`, its digits `digit_height` tall.
    /// None when the crop is too small for the pooling.
    #[allow(clippy::too_many_arguments)]
    pub fn run(
        &mut self,
        pixels: &[u8],
        channels: usize,
        width: usize,
        height: usize,
        start_x: f64,
        line_y: f64,
        digit_height: f64,
    ) -> Option<Logits> {
        assert!(
            channels >= 3
                && width >= 1
                && height >= 1
                && pixels.len() >= width * height * channels
                && digit_height > 0.0,
            "the crop is smaller than its rows and width"
        );
        let model = self.model.clone();
        let count = model.layers.len();
        let att = model.file.attention;
        self.rows[0] = height;
        self.widths[0] = width;
        for i in 0..count {
            let q = &model.layers[i];
            let (ph, pw) = model.pools[i];
            let ho = self.rows[i] as i64 + 2 * q.py as i64 - q.kh as i64 + 1;
            let wo = self.widths[i] as i64 + 2 * q.px as i64 - (q.dx * (q.kw - 1)) as i64;
            if ho < ph as i64 || wo < pw as i64 {
                return None;
            }
            self.rows[i + 1] = if i == att { 1 } else { ho as usize / ph };
            self.widths[i + 1] = wo as usize / pw;
        }
        if height > self.capacity_rows || width > self.capacity_width {
            self.grow(
                self.capacity_rows.max(height.div_ceil(16) * 16),
                self.capacity_width.max(width.div_ceil(64) * 64),
            );
        }
        self.fill(
            pixels,
            channels,
            width,
            height,
            start_x,
            line_y,
            digit_height,
        );
        let mut steps = 0;
        for i in 0..count {
            let q = &model.layers[i];
            let ho = self.rows[i] + 2 * q.py - q.kh + 1;
            let wo = self.widths[i] + 2 * q.px - q.dx * (q.kw - 1);
            let (before, after) = self.bufs.split_at_mut(i + 1);
            let inb = &before[i];
            let acc = &mut self.acc[i];
            if i == att {
                for y in 0..ho {
                    quant::row_sums(q, inb, y, wo, acc);
                    for x in 0..wo {
                        self.scores[y * wo + x] = acc[x * q.op] as f32 * q.m[0] + q.cb[0];
                    }
                }
                collapse(
                    inb,
                    &mut after[0],
                    q.i,
                    ho,
                    wo,
                    &self.scores,
                    &mut self.weights,
                    &mut self.sum,
                );
                continue;
            }
            let last = i == count - 1;
            if !last && self.pre[i].is_none() {
                clear_halo(&mut after[0], self.rows[i + 1], self.widths[i + 1]);
            }
            for y in 0..ho {
                quant::row_sums(q, inb, y, wo, acc);
                if i == 0 {
                    for x in 0..wo {
                        for o in 0..q.o {
                            acc[x * q.op + o] -= model.first_shift[o];
                        }
                    }
                }
                if last {
                    head_row(q, y, wo, acc, &mut self.head, self.head_stride);
                } else {
                    let outb = match self.pre[i].as_mut() {
                        Some(pre) => pre,
                        None => &mut after[0],
                    };
                    quant::epilogue(q, inb, outb, y, wo, acc);
                }
            }
            if last {
                steps = wo;
            }
            if let Some(pre) = self.pre[i].as_ref() {
                let next = &mut after[0];
                clear_halo(next, self.rows[i + 1], self.widths[i + 1]);
                pool(
                    pre,
                    wo,
                    next,
                    model.pools[i],
                    self.rows[i + 1],
                    self.widths[i + 1],
                    &mut self.row_max,
                );
            }
        }
        let classes = model.layers[count - 1].o;
        let mut data = Vec::with_capacity(classes * steps);
        for o in 0..classes {
            data.extend_from_slice(&self.head[o * self.head_stride..o * self.head_stride + steps]);
        }
        Some(Logits {
            classes,
            steps,
            data,
        })
    }

    /// MiningReaderQuant.Grow: every buffer sized for a `rows` x `width`
    /// crop (and filled with its zero point).
    fn grow(&mut self, rows: usize, width: usize) {
        self.capacity_rows = rows;
        self.capacity_width = width;
        let model = self.model.clone();
        let count = model.layers.len();
        let (mut rows, mut width) = (rows, width);
        let (mut row_max, mut cells, mut channels) = (0, 0, 0);
        for i in 0..count {
            let q = &model.layers[i];
            let b = &mut self.bufs[i];
            b.hb = rows + 2 * q.py + 1;
            b.wb = width + 2 * q.px + 8 + q.dx * q.kw;
            b.alloc();
            let ho = rows + 2 * q.py - q.kh + 1;
            let wo = width + 2 * q.px - q.dx * (q.kw - 1);
            self.acc[i] = vec![0; wo.div_ceil(8) * 8 * q.op + 64];
            self.pre[i] = None;
            if i == model.file.attention {
                cells = ho * wo;
                channels = q.i;
                rows = 1;
                width = wo;
                continue;
            }
            let (ph, pw) = model.pools[i];
            if i + 1 < count && (ph, pw) != (1, 1) {
                let next = &self.bufs[i + 1];
                let mut pre = Buf {
                    c: next.c,
                    py: 0,
                    px: 0,
                    hb: ho,
                    wb: wo,
                    zp: 0,
                    scale: next.scale,
                    a: Vec::new(),
                };
                pre.a = vec![0; ho * wo * next.c + 64];
                self.pre[i] = Some(pre);
                row_max = row_max.max(wo * next.c);
            }
            rows = ho / ph;
            width = wo / pw;
        }
        let last = &model.layers[count - 1];
        self.head = vec![0.0; last.o * width];
        self.head_stride = width;
        self.row_max = vec![0; row_max + 64];
        self.scores = vec![0.0; cells];
        self.weights = vec![0.0; self.capacity_rows];
        self.sum = vec![0.0; channels];
        self.across = vec![0; self.capacity_width];
    }

    /// MiningReaderQuant.Fill: each pixel's colours, its two positions and
    /// the zero point.
    #[allow(clippy::too_many_arguments)]
    fn fill(
        &mut self,
        pixels: &[u8],
        channels: usize,
        width: usize,
        height: usize,
        start_x: f64,
        line_y: f64,
        digit_height: f64,
    ) {
        for (x, across) in self.across[..width].iter_mut().enumerate() {
            *across = crop::position_byte(x as i64, start_x, digit_height);
        }
        let b = &mut self.bufs[0];
        let zp = b.zp;
        for y in 0..height {
            let down = crop::position_byte(y as i64, line_y, digit_height);
            let mut src = y * width * channels;
            let mut dst = b.off(y, 0);
            for &across in &self.across[..width] {
                b.a[dst] = pixels[src];
                b.a[dst + 1] = pixels[src + 1];
                b.a[dst + 2] = pixels[src + 2];
                b.a[dst + 3] = down;
                b.a[dst + 4] = across;
                b.a[dst + 5] = zp;
                b.a[dst + 6] = zp;
                b.a[dst + 7] = zp;
                src += channels;
                dst += INPUT_CHANNELS;
            }
        }
        clear_halo(b, height, width);
    }
}

/// MiningReaderQuant.ClearHalo: the border right of and below a `rows` x
/// `width` picture back to the zero point (what a bigger picture left
/// there).
fn clear_halo(b: &mut Buf, rows: usize, width: usize) {
    let zp = b.zp;
    if b.px > 0 {
        for y in 0..rows {
            let at = b.off(y, width);
            b.a[at..at + b.px * b.c].fill(zp);
        }
    }
    for y in rows..rows + b.py {
        let at = (y + b.py) * b.row_stride();
        b.a[at..at + (width + 2 * b.px) * b.c].fill(zp);
    }
}

/// MiningReaderQuant.Pool: 2 x 1 or 2 x 2 maxima of the bytes the layer
/// wrote to `pre` (`pre_width` pixels a row) into the next layer's input.
#[allow(clippy::needless_range_loop)]
fn pool(
    pre: &Buf,
    pre_width: usize,
    next: &mut Buf,
    (_, pool_w): (usize, usize),
    out_rows: usize,
    out_width: usize,
    row_max: &mut [u8],
) {
    let c = pre.c;
    let span = pre_width * c;
    for y in 0..out_rows {
        let dst = next.off(y, 0);
        let (a, b) = (pre.off(2 * y, 0), pre.off(2 * y + 1, 0));
        if pool_w == 1 {
            for k in 0..out_width * c {
                next.a[dst + k] = pre.a[a + k].max(pre.a[b + k]);
            }
            continue;
        }
        for k in 0..span {
            row_max[k] = pre.a[a + k].max(pre.a[b + k]);
        }
        for x in 0..out_width {
            for k in 0..c {
                next.a[dst + x * c + k] = row_max[2 * x * c + k].max(row_max[(2 * x + 1) * c + k]);
            }
        }
    }
}

/// MiningReaderQuant.Collapse: each column's rows weighed by the softmax
/// of their attention scores and summed into one row of bytes.
#[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
fn collapse(
    inb: &Buf,
    outb: &mut Buf,
    channels: usize,
    rows: usize,
    width: usize,
    scores: &[f32],
    weights: &mut [f32],
    sum: &mut [f32],
) {
    clear_halo(outb, 1, width);
    let scale = inb.scale;
    let inverse = 1.0f32 / outb.scale;
    for x in 0..width {
        let mut most = f32::NEG_INFINITY;
        for y in 0..rows {
            most = max_f(most, scores[y * width + x]);
        }
        let mut total = 0f32;
        for y in 0..rows {
            let e = (scores[y * width + x] - most).exp();
            weights[y] = e;
            total += e;
        }
        sum[..channels].fill(0.0);
        for y in 0..rows {
            let weight = weights[y] / total;
            let at = inb.off(y, x);
            for c in 0..channels {
                sum[c] += inb.a[at + c] as f32 * scale * weight;
            }
        }
        let to = outb.off(0, x);
        for c in 0..channels {
            outb.a[to + c] = (round_f(sum[c] * inverse) as i32).clamp(0, quant::ACT_MAX) as u8;
        }
    }
}

/// MathF.Max: NaN if either is.
fn max_f(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else {
        a.max(b)
    }
}

/// MathF.Round: half to even.
fn round_f(v: f32) -> f32 {
    v.round_ties_even()
}

/// MiningReaderQuant.Head: the last layer's row as real values, at
/// `[o * stride + x]`.
fn head_row(q: &Layer, y: usize, wo: usize, acc: &[i32], out: &mut [f32], stride: usize) {
    debug_assert_eq!(y, 0);
    for o in 0..q.o {
        let (m, cb) = (q.m[o], q.cb[o]);
        let row = o * stride;
        for x in 0..wo {
            out[row + x] = acc[x * q.op + o] as f32 * m + cb;
        }
    }
}

/// PixelOps.LogSoftmaxT over the token scores: `[step * classes + class]`.
pub fn log_softmax(logits: &Logits) -> Vec<f32> {
    crate::pixel::reader::log_softmax(&logits.data, logits.classes, logits.steps)
}
