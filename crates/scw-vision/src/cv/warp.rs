//! OpenCV's warps as IRIS 2.3's mining reader calls them, to the byte:
//! `getPerspectiveTransform` (an 8 x 8 LU solve), `warpPerspective` and
//! `warpAffine` with linear interpolation and the edge repeated, and
//! `cvtColor(BGR2GRAY)`.
//!
//! OpenCV 4.11 (IRIS's) and 4.13 (the bench's) run the same code for these:
//! imgwarp.cpp's block lines and fixed-point remap (IPP's warps are off in
//! OpenCV, "different results"), lapack.cpp's LU and 3 x 3 inverse, and
//! color_rgb's 15-bit grey. The SSE4 and AVX2 versions OpenCV picks on x86
//! do the same arithmetic as the plain C kept here.

use crate::image::Image;

const INTER_BITS: i32 = 5;
const INTER_TAB_SIZE: i32 = 1 << INTER_BITS;
const COEF_BITS: i32 = 15;

/// A point as OpenCV's `Point2f`.
pub type Point2f = (f32, f32);

/// `cv::getPerspectiveTransform(src, dst, DECOMP_LU)`: the 3 x 3 matrix,
/// row by row, that takes each `src` corner to its `dst` corner. None when
/// the corners make the system singular (OpenCV would then fall back to an
/// SVD; a box the finder gives never does).
pub fn perspective_transform(src: &[Point2f; 4], dst: &[Point2f; 4]) -> Option<[f64; 9]> {
    let mut a = [[0f64; 8]; 8];
    let mut b = [0f64; 8];
    for i in 0..4 {
        let (sx, sy) = src[i];
        let (dx, dy) = dst[i];
        a[i][0] = sx as f64;
        a[i + 4][3] = sx as f64;
        a[i][1] = sy as f64;
        a[i + 4][4] = sy as f64;
        a[i][2] = 1.0;
        a[i + 4][5] = 1.0;
        // single precision products, as OpenCV's Point2f arithmetic
        a[i][6] = (-sx * dx) as f64;
        a[i][7] = (-sy * dx) as f64;
        a[i + 4][6] = (-sx * dy) as f64;
        a[i + 4][7] = (-sy * dy) as f64;
        b[i] = dx as f64;
        b[i + 4] = dy as f64;
    }
    if !lu64(&mut a, &mut b) {
        return None;
    }
    let mut m = [0f64; 9];
    m[..8].copy_from_slice(&b);
    m[8] = 1.0;
    Some(m)
}

/// hal::LU64f with one right-hand side (matrix_decomp.cpp's LUImpl): the
/// solution in `b`; false when a pivot is under DBL_EPSILON * 100.
fn lu64(a: &mut [[f64; 8]; 8], b: &mut [f64; 8]) -> bool {
    let m = 8;
    let eps = f64::EPSILON * 100.0;
    for i in 0..m {
        let mut k = i;
        for j in i + 1..m {
            if a[j][i].abs() > a[k][i].abs() {
                k = j;
            }
        }
        if a[k][i].abs() < eps {
            return false;
        }
        if k != i {
            for j in i..m {
                let t = a[i][j];
                a[i][j] = a[k][j];
                a[k][j] = t;
            }
            b.swap(i, k);
        }
        let d = -1.0 / a[i][i];
        for j in i + 1..m {
            let alpha = a[j][i] * d;
            for k in i + 1..m {
                a[j][k] += alpha * a[i][k];
            }
            b[j] += alpha * b[i];
        }
    }
    for i in (0..m).rev() {
        let mut s = b[i];
        for k in i + 1..m {
            s -= a[i][k] * b[k];
        }
        b[i] = s / a[i][i];
    }
    true
}

/// `cv::invert(m, m, DECOMP_LU)` of a 3 x 3 double matrix (lapack.cpp's
/// closed form); None when the determinant is zero.
pub fn invert3(s: &[f64; 9]) -> Option<[f64; 9]> {
    let m = |y: usize, x: usize| s[y * 3 + x];
    let d = m(0, 0) * (m(1, 1) * m(2, 2) - m(1, 2) * m(2, 1))
        - m(0, 1) * (m(1, 0) * m(2, 2) - m(1, 2) * m(2, 0))
        + m(0, 2) * (m(1, 0) * m(2, 1) - m(1, 1) * m(2, 0));
    if d == 0.0 {
        return None;
    }
    let d = 1.0 / d;
    Some([
        (m(1, 1) * m(2, 2) - m(1, 2) * m(2, 1)) * d,
        (m(0, 2) * m(2, 1) - m(0, 1) * m(2, 2)) * d,
        (m(0, 1) * m(1, 2) - m(0, 2) * m(1, 1)) * d,
        (m(1, 2) * m(2, 0) - m(1, 0) * m(2, 2)) * d,
        (m(0, 0) * m(2, 2) - m(0, 2) * m(2, 0)) * d,
        (m(0, 2) * m(1, 0) - m(0, 0) * m(1, 2)) * d,
        (m(1, 0) * m(2, 1) - m(1, 1) * m(2, 0)) * d,
        (m(0, 1) * m(2, 0) - m(0, 0) * m(2, 1)) * d,
        (m(0, 0) * m(1, 1) - m(0, 1) * m(1, 0)) * d,
    ])
}

/// `saturate_cast<int>(double)`: rounded half to even (cvRound), NaN to
/// INT_MIN as the SSE conversion gives it.
fn round_int(v: f64) -> i32 {
    if v.is_nan() {
        return i32::MIN;
    }
    let r = v.round_ties_even();
    if r >= i32::MAX as f64 {
        i32::MAX
    } else if r <= i32::MIN as f64 {
        i32::MIN
    } else {
        r as i32
    }
}

fn short(v: i32) -> i16 {
    v.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// One output pixel of the fixed-point bilinear remap (remapBilinear with
/// BilinearTab_i, BORDER_REPLICATE): source cell (`sx`, `sy`) and fraction
/// index `alpha` = fy * 32 + fx.
#[inline]
fn remap_pixel(src: &Image<u8>, sx: i32, sy: i32, alpha: i32, out: &mut [u8]) {
    let (w, h) = (src.width as i32, src.height as i32);
    let clip = |v: i32, n: i32| -> usize {
        if v >= 0 {
            if v < n { v as usize } else { (n - 1) as usize }
        } else {
            0
        }
    };
    let (fx, fy) = (alpha & (INTER_TAB_SIZE - 1), alpha >> INTER_BITS);
    // BilinearTab_i: (1 - fy)(1 - fx), (1 - fy)fx, fy(1 - fx), fy fx in
    // 1/32768ths - exact, so no entry is ever adjusted
    let w0 = (INTER_TAB_SIZE - fy) * (INTER_TAB_SIZE - fx) * INTER_TAB_SIZE;
    let w1 = (INTER_TAB_SIZE - fy) * fx * INTER_TAB_SIZE;
    let w2 = fy * (INTER_TAB_SIZE - fx) * INTER_TAB_SIZE;
    let w3 = fy * fx * INTER_TAB_SIZE;
    let (x0, x1) = (clip(sx, w), clip(sx + 1, w));
    let (y0, y1) = (clip(sy, h), clip(sy + 1, h));
    let cn = src.channels;
    let (r0, r1) = (src.row(y0), src.row(y1));
    for (k, o) in out.iter_mut().enumerate().take(cn) {
        let v = r0[x0 * cn + k] as i32 * w0
            + r0[x1 * cn + k] as i32 * w1
            + r1[x0 * cn + k] as i32 * w2
            + r1[x1 * cn + k] as i32 * w3;
        *o = ((v + (1 << (COEF_BITS - 1))) >> COEF_BITS).clamp(0, 255) as u8;
    }
}

/// `cv::warpPerspective(src, dst, m, size, INTER_LINEAR, BORDER_REPLICATE)`:
/// `m` takes source points to output points (OpenCV inverts it, as here).
pub fn warp_perspective(
    src: &Image<u8>,
    m: &[f64; 9],
    width: usize,
    height: usize,
) -> Option<Image<u8>> {
    let inv = invert3(m)?;
    Some(warp_perspective_inverse(src, &inv, width, height))
}

/// warpPerspective with WARP_INVERSE_MAP: `m` takes output points to source
/// points. Laid out in OpenCV's blocks, as the block's first column is
/// where each row's sums start from.
pub fn warp_perspective_inverse(
    src: &Image<u8>,
    m: &[f64; 9],
    width: usize,
    height: usize,
) -> Image<u8> {
    let cn = src.channels;
    let mut dst = Image::new(width, height, cn);
    if width == 0 || height == 0 || src.width == 0 || src.height == 0 {
        return dst;
    }
    const BLOCK: usize = 32;
    let mut bh0 = (BLOCK / 2).min(height);
    let bw0 = (BLOCK * BLOCK / bh0).min(width);
    bh0 = (BLOCK * BLOCK / bw0).min(height);
    let its = INTER_TAB_SIZE as f64;
    let mut y = 0;
    while y < height {
        let mut x = 0;
        while x < width {
            let bw = bw0.min(width - x);
            let bh = bh0.min(height - y);
            for y1 in 0..bh {
                let yy = (y + y1) as f64;
                let xs = x as f64;
                let x0 = m[0] * xs + m[1] * yy + m[2];
                let y0 = m[3] * xs + m[4] * yy + m[5];
                let w0 = m[6] * xs + m[7] * yy + m[8];
                let row = dst.row_mut(y + y1);
                for x1 in 0..bw {
                    let xf = x1 as f64;
                    let mut wv = w0 + m[6] * xf;
                    wv = if wv != 0.0 { its / wv } else { 0.0 };
                    let fx = ((x0 + m[0] * xf) * wv).clamp(i32::MIN as f64, i32::MAX as f64);
                    let fy = ((y0 + m[3] * xf) * wv).clamp(i32::MIN as f64, i32::MAX as f64);
                    let (xi, yi) = (round_int(fx), round_int(fy));
                    let sx = short(xi >> INTER_BITS) as i32;
                    let sy = short(yi >> INTER_BITS) as i32;
                    let alpha =
                        (yi & (INTER_TAB_SIZE - 1)) * INTER_TAB_SIZE + (xi & (INTER_TAB_SIZE - 1));
                    let at = (x + x1) * cn;
                    remap_pixel(src, sx, sy, alpha, &mut row[at..at + cn]);
                }
            }
            x += bw0;
        }
        y += bh0;
    }
    dst
}

/// `cv::warpAffine(src, dst, m, size, INTER_LINEAR | WARP_INVERSE_MAP,
/// BORDER_REPLICATE)`: `m` (2 x 3, row by row) takes output points to
/// source points, in OpenCV's 10-bit fixed point.
pub fn warp_affine_inverse(
    src: &Image<u8>,
    m: &[f64; 6],
    width: usize,
    height: usize,
) -> Image<u8> {
    let cn = src.channels;
    let mut dst = Image::new(width, height, cn);
    if width == 0 || height == 0 || src.width == 0 || src.height == 0 {
        return dst;
    }
    const AB_BITS: i32 = 10;
    const AB_SCALE: f64 = (1 << AB_BITS) as f64;
    let round_delta = (1 << AB_BITS) / INTER_TAB_SIZE / 2;
    let adelta: Vec<i32> = (0..width)
        .map(|x| round_int(m[0] * x as f64 * AB_SCALE))
        .collect();
    let bdelta: Vec<i32> = (0..width)
        .map(|x| round_int(m[3] * x as f64 * AB_SCALE))
        .collect();
    for y in 0..height {
        let yy = y as f64;
        let x0 = round_int((m[1] * yy + m[2]) * AB_SCALE).wrapping_add(round_delta);
        let y0 = round_int((m[4] * yy + m[5]) * AB_SCALE).wrapping_add(round_delta);
        let row = dst.row_mut(y);
        for x in 0..width {
            let xi = x0.wrapping_add(adelta[x]) >> (AB_BITS - INTER_BITS);
            let yi = y0.wrapping_add(bdelta[x]) >> (AB_BITS - INTER_BITS);
            let sx = short(xi >> INTER_BITS) as i32;
            let sy = short(yi >> INTER_BITS) as i32;
            let alpha = ((yi & (INTER_TAB_SIZE - 1)) << INTER_BITS) | (xi & (INTER_TAB_SIZE - 1));
            remap_pixel(src, sx, sy, alpha, &mut row[x * cn..x * cn + cn]);
        }
    }
    dst
}

/// `cv::cvtColor(BGR2GRAY)` or `(BGRA2GRAY)` by the picture's channels
/// (15-bit weights, rounded, as [`super::bgr_to_gray`]); a one-channel
/// picture is copied.
pub fn to_gray(src: &Image<u8>) -> Image<u8> {
    let cn = src.channels;
    if cn == 1 {
        return src.clone();
    }
    let mut out = Image::new(src.width, src.height, 1);
    for (o, p) in out.data.iter_mut().zip(src.data.chunks_exact(cn)) {
        let v = p[0] as i32 * 3735 + p[1] as i32 * 19235 + p[2] as i32 * 9798;
        *o = ((v + (1 << 14)) >> 15) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_identity_warp_copies() {
        let mut src = Image::new(7, 5, 3);
        for (i, v) in src.data.iter_mut().enumerate() {
            *v = (i * 37 % 251) as u8;
        }
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(warp_perspective(&src, &id, 7, 5).unwrap(), src);
        assert_eq!(
            warp_affine_inverse(&src, &[1.0, 0.0, 0.0, 0.0, 1.0, 0.0], 7, 5),
            src
        );
    }

    #[test]
    fn a_square_maps_onto_its_corners() {
        let src = [(10.0, 20.0), (50.0, 22.0), (48.0, 40.0), (12.0, 38.0)];
        let dst = [(0.0, 0.0), (40.0, 0.0), (40.0, 20.0), (0.0, 20.0)];
        let m = perspective_transform(&src, &dst).unwrap();
        for (s, d) in src.iter().zip(&dst) {
            let (x, y) = (s.0 as f64, s.1 as f64);
            let w = m[6] * x + m[7] * y + m[8];
            assert!(((m[0] * x + m[1] * y + m[2]) / w - d.0 as f64).abs() < 1e-9);
            assert!(((m[3] * x + m[4] * y + m[5]) / w - d.1 as f64).abs() < 1e-9);
        }
    }

    #[test]
    fn grey_weights_sum_to_one() {
        let src = Image::from_vec(2, 1, 3, vec![255, 255, 255, 0, 0, 255]);
        assert_eq!(to_gray(&src).data, vec![255, 76]);
    }
}
