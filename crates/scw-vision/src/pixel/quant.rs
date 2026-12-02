//! IRIS 2.2's 8-bit convolutions (Core/Detection/Quant8.cs).
//!
//! Activations are bytes with a per-layer scale (and the first layer a zero
//! point), weights are signed bytes with a per-output scale, and the sums
//! are exact 32-bit integers - so the order of the additions cannot change
//! a result. IRIS sums with AVX2's `vpmaddubsw` (u8 x i8 pairs into int16)
//! and `vpmaddwd`; it refuses a network whose weights could saturate the
//! int16 pair sum, so its sums are the plain integer sums, and the scalar
//! kernel here gives the same bytes. [`row_sums`] takes the AVX2 kernel
//! where the processor has it, as IRIS does (IRIS 2.2 requires AVX2).
//!
//! What follows a sum - times the scale, plus the folded bias, ReLU, the
//! residual, rounded half to even into 0..=127 - is IRIS's vector
//! epilogue's arithmetic in the same order, in single precision.

pub(crate) const ACT_MAX: i32 = 127;
pub(crate) const WEIGHT_MAX: i32 = 127;
pub(crate) const FIRST_WEIGHT_MAX: i32 = 64;

/// A layer's input: pixels of `c` bytes (channels padded to a multiple of
/// 4), inside a border of `py` rows and `px` columns, in rows of `wb`
/// pixels; `hb` rows in all. Bytes outside the picture hold `zp`.
#[derive(Clone, Debug, Default)]
pub(crate) struct Buf {
    pub c: usize,
    pub py: usize,
    pub px: usize,
    pub hb: usize,
    pub wb: usize,
    pub zp: u8,
    pub scale: f32,
    pub a: Vec<u8>,
}

impl Buf {
    #[inline]
    pub fn row_stride(&self) -> usize {
        self.wb * self.c
    }

    #[inline]
    pub fn off(&self, y: usize, x: usize) -> usize {
        (y + self.py) * self.row_stride() + (x + self.px) * self.c
    }

    /// The bytes, all `zp`, with IRIS's 64 spare at the end.
    pub fn alloc(&mut self) {
        self.a = vec![self.zp; self.hb * self.wb * self.c + 64];
    }
}

/// One quantised convolution: its shape and its byte weights.
#[derive(Clone, Debug, Default)]
pub(crate) struct Layer {
    pub o: usize,
    /// `o` rounded up to 8: the vector kernel's output block.
    pub op: usize,
    pub i: usize,
    /// `i` rounded up to 4: one `vpmaddubsw` group.
    pub ip: usize,
    pub kh: usize,
    pub kw: usize,
    pub sy: usize,
    pub sx: usize,
    pub py: usize,
    pub px: usize,
    pub dy: usize,
    pub dx: usize,
    pub relu: bool,
    pub residual: bool,
    /// O x I x Kh x Kw, as the float weights.
    pub wq: Vec<i8>,
    /// Tap, input group, output, 4 inputs: the vector kernel's order.
    pub w8: Vec<i8>,
    /// Per output: input scale x weight scale.
    pub m: Vec<f32>,
    /// Per output: the bias with the input's zero point folded in.
    pub cb: Vec<f32>,
}

impl Layer {
    /// The shape of one convolution, before its weights.
    #[allow(clippy::too_many_arguments)]
    pub fn shape(
        o: usize,
        i: usize,
        kh: usize,
        kw: usize,
        (sy, sx): (usize, usize),
        (py, px): (usize, usize),
        (dy, dx): (usize, usize),
        relu: bool,
        residual: bool,
    ) -> Self {
        Layer {
            o,
            op: o.div_ceil(8) * 8,
            i,
            ip: i.div_ceil(4) * 4,
            kh,
            kw,
            sy,
            sx,
            py,
            px,
            dy,
            dx,
            relu,
            residual,
            ..Default::default()
        }
    }

    /// Output rows from `h` input rows (negative when it does not fit).
    pub fn out_h(&self, h: usize) -> i64 {
        // C#'s division, toward zero.
        (h as i64 + 2 * self.py as i64 - (self.dy * (self.kh - 1)) as i64 - 1) / self.sy as i64 + 1
    }

    pub fn out_w(&self, w: usize) -> i64 {
        (w as i64 + 2 * self.px as i64 - (self.dx * (self.kw - 1)) as i64 - 1) / self.sx as i64 + 1
    }

    /// Quant8.Quantise: weights to bytes per output, the scales and the
    /// folded bias, the vector layout, and the check that no int16 pair sum
    /// can saturate (`input_max` is the largest input byte).
    pub fn quantise(
        &mut self,
        w: &[f32],
        b: &[f32],
        in_scale: f32,
        in_zp: u8,
        weight_max: i32,
        input_max: i32,
    ) -> Result<(), String> {
        let taps = self.kh * self.kw;
        let per = self.i * taps;
        self.wq = vec![0; self.o * per];
        self.m = vec![0.0; self.op];
        self.cb = vec![0.0; self.op];
        for o in 0..self.o {
            let mut max = 0f64;
            for k in 0..per {
                max = max.max(w[o * per + k].abs() as f64);
            }
            let scale = if max > 0.0 {
                max / weight_max as f64
            } else {
                1.0
            };
            let mut sum: i64 = 0;
            for k in 0..per {
                let v = (w[o * per + k] as f64 / scale)
                    .round_ties_even()
                    .clamp(-(weight_max as f64), weight_max as f64) as i32;
                self.wq[o * per + k] = v as i8;
                sum += v as i64;
            }
            self.m[o] = (in_scale as f64 * scale) as f32;
            self.cb[o] = (b[o] as f64 - in_scale as f64 * scale * in_zp as f64 * sum as f64) as f32;
        }
        let groups = self.ip / 4;
        self.w8 = vec![0; taps * groups * self.op * 4 + 64];
        for a in 0..self.kh {
            for c in 0..self.kw {
                for i in 0..self.i {
                    for o in 0..self.o {
                        self.w8
                            [(((a * self.kw + c) * groups + i / 4) * self.op + o) * 4 + (i & 3)] =
                            self.wq[((o * self.i + i) * self.kh + a) * self.kw + c];
                    }
                }
            }
        }
        for t in 0..taps * groups {
            for o in 0..self.o {
                for pair in 0..2 {
                    let w0 = self.w8[(t * self.op + o) * 4 + 2 * pair] as i32;
                    let w1 = self.w8[(t * self.op + o) * 4 + 2 * pair + 1] as i32;
                    let pos = input_max * (w0.max(0) + w1.max(0));
                    let neg = input_max * ((-w0).max(0) + (-w1).max(0));
                    if pos > i16::MAX as i32 || neg > 32768 {
                        return Err("the network's 8-bit weights could saturate".into());
                    }
                }
            }
        }
        Ok(())
    }
}

/// The integer sums of output row `y`: `acc[x * op + o]` for `x < wor`
/// (`wo` rounded up to 8; the sums past `wo` are never used).
pub(crate) fn row_sums(q: &Layer, b: &Buf, y: usize, wo: usize, acc: &mut [i32]) {
    let wor = wo.div_ceil(8) * 8;
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 is present; the bounds are checked inside.
        unsafe { row_avx2(q, b, y, wor, acc) };
        return;
    }
    row_scalar(q, b, y, wo, acc);
}

#[cfg(target_arch = "x86_64")]
fn avx2() -> bool {
    use std::sync::OnceLock;
    static HAS: OnceLock<bool> = OnceLock::new();
    *HAS.get_or_init(|| {
        std::env::var_os("SCW_NO_AVX2").is_none() && std::arch::is_x86_feature_detected!("avx2")
    })
}

/// Quant8.RowScalar.
pub(crate) fn row_scalar(q: &Layer, b: &Buf, y: usize, wo: usize, acc: &mut [i32]) {
    let rs = b.row_stride();
    for x in 0..wo {
        for o in 0..q.op {
            let mut sum = 0i32;
            if o < q.o {
                for a in 0..q.kh {
                    for c in 0..q.kw {
                        let p = (y * q.sy + a * q.dy) * rs + (x * q.sx + c * q.dx) * b.c;
                        let wrow = ((o * q.i) * q.kh + a) * q.kw + c;
                        for i in 0..q.i {
                            sum += q.wq[wrow + i * q.kh * q.kw] as i32 * b.a[p + i] as i32;
                        }
                    }
                }
            }
            acc[x * q.op + o] = sum;
        }
    }
}

/// Quant8.RowVector: eight output columns by eight outputs at a time.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn row_avx2(q: &Layer, b: &Buf, y: usize, wor: usize, acc: &mut [i32]) {
    use std::arch::x86_64::*;
    let groups = q.ip / 4;
    let rs = b.row_stride();
    let px = q.sx * b.c;
    let op4 = q.op * 4;
    // Every load below stays inside these (IRIS's buffers are sized so).
    let last_in = (y * q.sy + (q.kh - 1) * q.dy) * rs
        + ((wor - 1) * q.sx + (q.kw - 1) * q.dx) * b.c
        + (groups - 1) * 4
        + 4;
    assert!(last_in <= b.a.len(), "8-bit input buffer too small");
    assert!(q.kh * q.kw * groups * op4 <= q.w8.len());
    assert!(wor * q.op <= acc.len());
    assert!(b.c >= q.ip);
    let input = b.a.as_ptr();
    let weights = q.w8.as_ptr();
    let sums = acc.as_mut_ptr();
    unsafe {
        let ones = _mm256_set1_epi16(1);
        let mut t8 = 0;
        while t8 < q.op {
            let mut x0 = 0;
            while x0 < wor {
                let mut s0 = _mm256_setzero_si256();
                let mut s1 = s0;
                let mut s2 = s0;
                let mut s3 = s0;
                let mut s4 = s0;
                let mut s5 = s0;
                let mut s6 = s0;
                let mut s7 = s0;
                for a in 0..q.kh {
                    let row = (y * q.sy + a * q.dy) * rs;
                    for c in 0..q.kw {
                        let mut p = row + (x0 * q.sx + c * q.dx) * b.c;
                        let mut wp = ((a * q.kw + c) * groups * q.op + t8) * 4;
                        for _ in 0..groups {
                            let wv = _mm256_loadu_si256(weights.add(wp) as *const __m256i);
                            macro_rules! step {
                                ($s:ident, $j:expr) => {
                                    let v = _mm256_set1_epi32(
                                        (input.add(p + $j * px) as *const i32).read_unaligned(),
                                    );
                                    $s = _mm256_add_epi32(
                                        $s,
                                        _mm256_madd_epi16(_mm256_maddubs_epi16(v, wv), ones),
                                    );
                                };
                            }
                            step!(s0, 0);
                            step!(s1, 1);
                            step!(s2, 2);
                            step!(s3, 3);
                            step!(s4, 4);
                            step!(s5, 5);
                            step!(s6, 6);
                            step!(s7, 7);
                            p += 4;
                            wp += op4;
                        }
                    }
                }
                let at = x0 * q.op + t8;
                let st = q.op;
                _mm256_storeu_si256(sums.add(at) as *mut __m256i, s0);
                _mm256_storeu_si256(sums.add(at + st) as *mut __m256i, s1);
                _mm256_storeu_si256(sums.add(at + 2 * st) as *mut __m256i, s2);
                _mm256_storeu_si256(sums.add(at + 3 * st) as *mut __m256i, s3);
                _mm256_storeu_si256(sums.add(at + 4 * st) as *mut __m256i, s4);
                _mm256_storeu_si256(sums.add(at + 5 * st) as *mut __m256i, s5);
                _mm256_storeu_si256(sums.add(at + 6 * st) as *mut __m256i, s6);
                _mm256_storeu_si256(sums.add(at + 7 * st) as *mut __m256i, s7);
                x0 += 8;
            }
            t8 += 8;
        }
    }
}

/// A float to int32 as `vcvtps2dq` does it: rounded half to even, and a
/// value past int32 becomes int32's minimum. (On x86 the same instruction,
/// scalar; elsewhere the same rule spelt out.)
#[inline]
fn cvt_i32(x: f32) -> i32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{_mm_cvtss_si32, _mm_set_ss};
        // SAFETY: SSE is part of x86-64; the rounding mode is the default.
        unsafe { _mm_cvtss_si32(_mm_set_ss(x)) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let r = x.round_ties_even();
        if (-2147483648.0..2147483648.0).contains(&r) {
            r as i32
        } else {
            i32::MIN
        }
    }
}

/// One output byte, as IRIS's vector epilogue makes it.
#[inline]
fn to_byte(v: f32, inv_out: f32) -> u8 {
    cvt_i32(v * inv_out).clamp(0, ACT_MAX) as u8
}

/// Quant8.EpilogueVector for row `y`: sums to the next layer's bytes.
pub(crate) fn epilogue(q: &Layer, inb: &Buf, outb: &mut Buf, y: usize, wo: usize, acc: &[i32]) {
    #[cfg(target_arch = "x86_64")]
    if avx2() {
        // SAFETY: AVX2 is present; the bounds are checked inside.
        unsafe { epilogue_avx2(q, inb, outb, y, wo, acc) };
        return;
    }
    epilogue_scalar(q, inb, outb, y, wo, acc);
}

/// The epilogue one value at a time: the same arithmetic in the same order.
pub(crate) fn epilogue_scalar(
    q: &Layer,
    inb: &Buf,
    outb: &mut Buf,
    y: usize,
    wo: usize,
    acc: &[i32],
) {
    let inv_out = 1.0f32 / outb.scale;
    for x in 0..wo {
        let oo = outb.off(y, x);
        let ii = inb.off(y, x);
        let sums = &acc[x * q.op..x * q.op + q.o];
        for (o, &s) in sums.iter().enumerate() {
            let mut v = s as f32 * q.m[o] + q.cb[o];
            if q.relu {
                // maxps(v, 0): +0 for either zero.
                v = if v > 0.0 { v } else { 0.0 };
            }
            if q.residual {
                v += inb.a[ii + o] as f32 * inb.scale;
            }
            outb.a[oo + o] = to_byte(v, inv_out);
        }
    }
}

/// Quant8.EpilogueVector itself: eight outputs at a time.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn epilogue_avx2(q: &Layer, inb: &Buf, outb: &mut Buf, y: usize, wo: usize, acc: &[i32]) {
    use std::arch::x86_64::*;
    if wo == 0 {
        return;
    }
    assert!((wo - 1) * q.op + q.o <= acc.len());
    assert!(outb.off(y, wo - 1) + q.o.div_ceil(8) * 8 <= outb.a.len());
    assert!(!q.residual || inb.off(y, wo - 1) + q.o.div_ceil(8) * 8 <= inb.a.len());
    assert!(q.m.len() >= q.o && q.cb.len() >= q.o);
    let inv_out = 1.0f32 / outb.scale;
    unsafe {
        let v_inv = _mm256_set1_ps(inv_out);
        let v_scale = _mm256_set1_ps(inb.scale);
        let zero = _mm256_setzero_ps();
        let zi = _mm256_setzero_si256();
        let v_max = _mm256_set1_epi32(ACT_MAX);
        let sums = acc.as_ptr();
        let m = q.m.as_ptr();
        let cb = q.cb.as_ptr();
        let input = inb.a.as_ptr();
        let output = outb.a.as_mut_ptr();
        for x in 0..wo {
            let oo = outb.off(y, x);
            let ii = inb.off(y, x);
            let row = x * q.op;
            let mut o = 0;
            while o + 8 <= q.o {
                let a = _mm256_loadu_si256(sums.add(row + o) as *const __m256i);
                let mut v = _mm256_add_ps(
                    _mm256_mul_ps(_mm256_cvtepi32_ps(a), _mm256_loadu_ps(m.add(o))),
                    _mm256_loadu_ps(cb.add(o)),
                );
                if q.relu {
                    v = _mm256_max_ps(v, zero);
                }
                if q.residual {
                    let xi =
                        _mm256_cvtepu8_epi32(_mm_loadl_epi64(input.add(ii + o) as *const __m128i));
                    v = _mm256_add_ps(v, _mm256_mul_ps(_mm256_cvtepi32_ps(xi), v_scale));
                }
                let r = _mm256_cvtps_epi32(_mm256_mul_ps(v, v_inv));
                let r = _mm256_min_epi32(_mm256_max_epi32(r, zi), v_max);
                let s16 = _mm256_packs_epi32(r, r);
                let b8 = _mm256_packus_epi16(s16, s16);
                let lo = _mm_cvtsi128_si32(_mm256_castsi256_si128(b8)) as u32 as u64;
                let hi = _mm_cvtsi128_si32(_mm256_extracti128_si256::<1>(b8)) as u32 as u64;
                (output.add(oo + o) as *mut u64).write_unaligned(lo | hi << 32);
                o += 8;
            }
            while o < q.o {
                let mut v = *sums.add(row + o) as f32 * q.m[o] + q.cb[o];
                if q.relu {
                    v = if v > 0.0 { v } else { 0.0 };
                }
                if q.residual {
                    v += *input.add(ii + o) as f32 * inb.scale;
                }
                *output.add(oo + o) = to_byte(v, inv_out);
                o += 1;
            }
        }
    }
}

/// The last layer's row `y` as real values: `out[(o * ho + y) * wo + x]`.
pub(crate) fn head_row(
    q: &Layer,
    inb: &Buf,
    y: usize,
    ho: usize,
    wo: usize,
    acc: &[i32],
    out: &mut [f32],
) {
    for o in 0..q.o {
        let (m, cb) = (q.m[o], q.cb[o]);
        let row = (o * ho + y) * wo;
        for x in 0..wo {
            let mut v = acc[x * q.op + o] as f32 * m + cb;
            if q.relu {
                v = v.max(0.0);
            }
            if q.residual {
                v += inb.a[inb.off(y, x) + o] as f32 * inb.scale;
            }
            out[row + x] = v;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small random layer and input, its sums by both kernels.
    fn both(stride: usize, dil: usize, pad: usize, i: usize, o: usize) {
        let mut seed = 0x1234_5678u32 ^ (stride * 7 + dil * 13 + i * 31 + o) as u32;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        let mut q = Layer::shape(
            o,
            i,
            3,
            3,
            (stride, stride),
            (pad, pad),
            (dil, dil),
            true,
            false,
        );
        let w: Vec<f32> = (0..o * i * 9)
            .map(|_| (rnd() % 2001) as f32 / 1000.0 - 1.0)
            .collect();
        let b: Vec<f32> = (0..o).map(|_| (rnd() % 100) as f32 / 100.0).collect();
        q.quantise(&w, &b, 0.05, 0, WEIGHT_MAX, ACT_MAX).unwrap();
        let (h, wd) = (9, 21);
        let mut buf = Buf {
            c: q.ip,
            py: pad,
            px: pad,
            hb: h + 2 * pad + 1,
            wb: wd + 2 * pad + 8 * stride + dil * 3,
            zp: 0,
            scale: 0.05,
            a: Vec::new(),
        };
        buf.alloc();
        for y in 0..h {
            for x in 0..wd {
                let at = buf.off(y, x);
                for c in 0..i {
                    buf.a[at + c] = (rnd() % 128) as u8;
                }
            }
        }
        let ho = q.out_h(h) as usize;
        let wo = q.out_w(wd) as usize;
        let wor = wo.div_ceil(8) * 8;
        for y in 0..ho {
            let mut a = vec![0; wor * q.op + 64];
            let mut s = vec![0; wor * q.op + 64];
            row_sums(&q, &buf, y, wo, &mut a);
            row_scalar(&q, &buf, y, wo, &mut s);
            for x in 0..wo {
                assert_eq!(
                    &a[x * q.op..x * q.op + o],
                    &s[x * q.op..x * q.op + o],
                    "y {y} x {x}"
                );
            }
        }
    }

    #[test]
    fn the_kernels_agree() {
        both(1, 1, 1, 24, 24);
        both(2, 1, 1, 3, 8);
        both(1, 2, 2, 16, 24);
        both(1, 1, 1, 40, 80);
        both(1, 4, 4, 5, 13);
    }

    #[test]
    fn weights_that_could_saturate_are_refused() {
        let mut q = Layer::shape(1, 2, 1, 1, (1, 1), (0, 0), (1, 1), false, false);
        // Both weights at 127 against bytes up to 255: 64,770 > 32,767.
        assert!(q.quantise(&[1.0, 1.0], &[0.0], 1.0, 0, 127, 255).is_err());
        assert!(q.quantise(&[1.0, 1.0], &[0.0], 1.0, 0, 64, 255).is_ok());
    }

    #[test]
    fn the_epilogues_agree() {
        let mut q = Layer::shape(20, 20, 1, 1, (1, 1), (0, 0), (1, 1), true, true);
        let w: Vec<f32> = (0..400)
            .map(|k| ((k * 37 % 101) as f32 - 50.0) / 40.0)
            .collect();
        let b: Vec<f32> = (0..20).map(|k| k as f32 / 7.0 - 1.0).collect();
        q.quantise(&w, &b, 0.07, 0, WEIGHT_MAX, ACT_MAX).unwrap();
        let mk = |scale: f32| {
            let mut b = Buf {
                c: 20,
                py: 0,
                px: 0,
                hb: 2,
                wb: 9,
                zp: 0,
                scale,
                a: Vec::new(),
            };
            b.alloc();
            b
        };
        let mut inb = mk(0.07);
        for (k, v) in inb.a.iter_mut().enumerate() {
            *v = (k * 13 % 128) as u8;
        }
        let acc: Vec<i32> = (0..9 * q.op + 64)
            .map(|k| (k as i32 * 7919) % 20000 - 9000)
            .collect();
        let (mut a, mut s) = (mk(0.05), mk(0.05));
        epilogue(&q, &inb, &mut a, 0, 9, &acc);
        epilogue_scalar(&q, &inb, &mut s, 0, 9, &acc);
        assert_eq!(a.a, s.a);
    }

    #[test]
    fn bytes_round_half_to_even() {
        assert_eq!(to_byte(2.5, 1.0), 2);
        assert_eq!(to_byte(3.5, 1.0), 4);
        assert_eq!(to_byte(-1.0, 1.0), 0);
        assert_eq!(to_byte(500.0, 1.0), 127);
        assert_eq!(to_byte(1e12, 1.0), 0);
    }
}
