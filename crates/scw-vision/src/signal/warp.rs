//! MiningLabelWarp: the label's picture (a sprite, drawn flat) warped into
//! a quad under the box, in the box's own perspective, as IRIS's overlay
//! draws it - and the overlay's half-pixel grid that keeps it from
//! shimmering (BracketRenderer.Snapped).

use super::MiningSettings;
use super::boxread::CAP_SHARE;
use super::corners::{BoxCorners, Point2d};

/// The label drawn flat: premultiplied blue, green, red, alpha bytes, row
/// by row, and the digit height it was drawn for.
#[derive(Clone, Debug, PartialEq)]
pub struct LabelSprite {
    pub bgra: Vec<u8>,
    pub width: usize,
    pub height: usize,
    /// The letters' cap height in sprite pixels.
    pub digit_px: f64,
    /// The label's zoom over the HUD's digits.
    pub zoom: f64,
}

/// A homography from the unit square to a quad (and back, inverted).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Homography {
    m: [f64; 9],
}

impl Homography {
    /// Homography.ToQuad: (0, 0), (1, 0), (1, 1), (0, 1) onto the quad's
    /// corners.
    pub fn to_quad(q: &BoxCorners) -> Option<Homography> {
        let (x0, y0) = (q.top_left.x, q.top_left.y);
        let (x1, y1) = (q.top_right.x, q.top_right.y);
        let (x2, y2) = (q.bottom_right.x, q.bottom_right.y);
        let (x3, y3) = (q.bottom_left.x, q.bottom_left.y);
        let (dx1, dx2, dx3) = (x1 - x2, x3 - x2, x0 - x1 + x2 - x3);
        let (dy1, dy2, dy3) = (y1 - y2, y3 - y2, y0 - y1 + y2 - y3);
        let det = dx1 * dy2 - dx2 * dy1;
        if !(det.abs() > 1e-9) {
            return None;
        }
        let g = (dx3 * dy2 - dx2 * dy3) / det;
        let h = (dx1 * dy3 - dx3 * dy1) / det;
        Some(Homography {
            m: [
                x1 - x0 + g * x1,
                x3 - x0 + h * x3,
                x0,
                y1 - y0 + g * y1,
                y3 - y0 + h * y3,
                y0,
                g,
                h,
                1.0,
            ],
        })
    }

    pub fn map(&self, u: f64, v: f64) -> Point2d {
        let (x, y) = self.map_xy(u, v);
        Point2d::new(x, y)
    }

    pub fn map_xy(&self, u: f64, v: f64) -> (f64, f64) {
        let [a, b, c, d, e, f, g, h, i] = self.m;
        let w = g * u + h * v + i;
        ((a * u + b * v + c) / w, (d * u + e * v + f) / w)
    }

    pub fn inverse(&self) -> Option<Homography> {
        let [a0, b0, c0, d0, e0, f0, g0, h0, i0] = self.m;
        let a = e0 * i0 - f0 * h0;
        let b = c0 * h0 - b0 * i0;
        let c = b0 * f0 - c0 * e0;
        let d = f0 * g0 - d0 * i0;
        let e = a0 * i0 - c0 * g0;
        let f = c0 * d0 - a0 * f0;
        let g = d0 * h0 - e0 * g0;
        let h = b0 * g0 - a0 * h0;
        let i = a0 * e0 - b0 * d0;
        let det = a0 * a + b0 * d + c0 * g;
        if !(det.abs() > 1e-12) {
            return None;
        }
        Some(Homography {
            m: [a, b, c, d, e, f, g, h, i],
        })
    }
}

/// A sprite this close to the box's own scale is drawn at its own.
const NATIVE_SCALE_SNAP: f64 = 0.02;

/// MiningLabelWarp.Place: the sprite's quad under the box - centred,
/// LabelGapLines digit heights below it, sized so its letters are the
/// zoom times the box's digits.
pub fn place(
    b: &BoxCorners,
    sprite: &LabelSprite,
    s: &MiningSettings,
    snap: bool,
) -> Option<BoxCorners> {
    let length = b.length();
    let height = b.height();
    if !(length > 1.0)
        || !(height > 1.0)
        || sprite.width == 0
        || sprite.height == 0
        || !(sprite.digit_px > 0.0)
    {
        return None;
    }
    let to_box = Homography::to_quad(b)?;
    let digit = sprite.zoom * CAP_SHARE * height;
    let mut k = digit / sprite.digit_px;
    if (k - 1.0).abs() < NATIVE_SCALE_SNAP {
        k = 1.0;
    }
    let w = sprite.width as f64 * k / length;
    let h = sprite.height as f64 * k / height;
    let left = 0.5 - w / 2.0;
    let top = 1.0 + s.label_gap_lines * digit / height;
    let quad = BoxCorners::new(
        to_box.map(left, top),
        to_box.map(left + w, top),
        to_box.map(left + w, top + h),
        to_box.map(left, top + h),
    );
    if !snap {
        return Some(quad);
    }
    let sx = (quad.top_left.x - 0.5).round_ties_even() + 0.5 - quad.top_left.x;
    let sy = (quad.top_left.y - 0.5).round_ties_even() + 0.5 - quad.top_left.y;
    Some(quad.offset(sx, sy))
}

/// MiningLabelWarp.Draw: the sprite warped into `quad` on a `width` x
/// `height` BGRA surface whose top left is (`origin_x`, `origin_y`) in the
/// quad's pixels (bilinear, premultiplied; pixels outside the quad are
/// left as they are).
#[allow(clippy::too_many_arguments)]
pub fn draw(
    pixels: &mut [u8],
    stride: usize,
    width: usize,
    height: usize,
    origin_x: f64,
    origin_y: f64,
    sprite: &LabelSprite,
    quad: &BoxCorners,
) {
    if width == 0
        || height == 0
        || stride < width * 4
        || pixels.len() < stride * (height - 1) + width * 4
    {
        return;
    }
    let Some(from_quad) = Homography::to_quad(quad).and_then(|h| h.inverse()) else {
        return;
    };
    let bounds = quad.bounds();
    let x0 = ((bounds.x - origin_x).floor() as i64).max(0);
    let y0 = ((bounds.y - origin_y).floor() as i64).max(0);
    let x1 = ((bounds.x + bounds.w - origin_x).ceil() as i64).min(width as i64 - 1);
    let y1 = ((bounds.y + bounds.h - origin_y).ceil() as i64).min(height as i64 - 1);
    let (sw, sh) = (sprite.width as i64, sprite.height as i64);
    let src = &sprite.bgra;
    for y in y0..=y1 {
        let row = y as usize * stride;
        let gy = y as f64 + origin_y;
        for x in x0..=x1 {
            let (u, v) = from_quad.map_xy(x as f64 + origin_x, gy);
            if u < -0.01 || v < -0.01 || u > 1.01 || v > 1.01 {
                continue;
            }
            let sx = u * sw as f64 - 0.5;
            let sy = v * sh as f64 - 0.5;
            let (ix, iy) = (sx.floor() as i64, sy.floor() as i64);
            let (fx, fy) = (sx - ix as f64, sy - iy as f64);
            let mut acc = [0f64; 4];
            for (px, py, weight) in [
                (ix, iy, (1.0 - fx) * (1.0 - fy)),
                (ix + 1, iy, fx * (1.0 - fy)),
                (ix, iy + 1, (1.0 - fx) * fy),
                (ix + 1, iy + 1, fx * fy),
            ] {
                if weight <= 0.0 || px < 0 || py < 0 || px >= sw || py >= sh {
                    continue;
                }
                let s = ((py * sw + px) * 4) as usize;
                for k in 0..4 {
                    acc[k] += src[s + k] as f64 * weight;
                }
            }
            if acc[3] <= 0.0 {
                continue;
            }
            let at = row + x as usize * 4;
            for k in 0..4 {
                pixels[at + k] = (acc[k] + 0.5).min(255.0) as u8;
            }
        }
    }
}

/// BracketRenderer.Snapped: the quad moved so its top left sits on a pixel
/// centre, the grid kept until the quad has moved LabelSnapHoldPx from it.
#[derive(Clone, Debug)]
pub struct LabelSnap {
    hold: f64,
    grid_x: f64,
    grid_y: f64,
}

impl LabelSnap {
    pub fn new(settings: &MiningSettings) -> Self {
        Self {
            hold: settings.label_snap_hold_px,
            grid_x: f64::NAN,
            grid_y: f64::NAN,
        }
    }

    pub fn reset(&mut self) {
        self.grid_x = f64::NAN;
        self.grid_y = f64::NAN;
    }

    pub fn snapped(&mut self, quad: &BoxCorners) -> BoxCorners {
        let (x, y) = (quad.top_left.x, quad.top_left.y);
        if !((x - self.grid_x).abs() <= self.hold) {
            self.grid_x = (x - 0.5).round_ties_even() + 0.5;
        }
        if !((y - self.grid_y).abs() <= self.hold) {
            self.grid_y = (y - 0.5).round_ties_even() + 0.5;
        }
        quad.offset(self.grid_x - x, self.grid_y - y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quad_maps_from_the_unit_square_and_back() {
        let q = BoxCorners::new(
            Point2d::new(10.0, 10.0),
            Point2d::new(60.0, 14.0),
            Point2d::new(58.0, 30.0),
            Point2d::new(12.0, 27.0),
        );
        let h = Homography::to_quad(&q).unwrap();
        for (p, (u, v)) in q
            .points()
            .iter()
            .zip([(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)])
        {
            let m = h.map(u, v);
            assert!((m.x - p.x).abs() < 1e-9 && (m.y - p.y).abs() < 1e-9);
        }
        let inv = h.inverse().unwrap();
        let (u, v) = inv.map_xy(q.bottom_right.x, q.bottom_right.y);
        assert!((u - 1.0).abs() < 1e-9 && (v - 1.0).abs() < 1e-9);
    }

    #[test]
    fn the_label_sits_centred_under_a_flat_box() {
        let b = BoxCorners::new(
            Point2d::new(100.0, 100.0),
            Point2d::new(200.0, 100.0),
            Point2d::new(200.0, 120.0),
            Point2d::new(100.0, 120.0),
        );
        let sprite = LabelSprite {
            bgra: vec![255; 40 * 20 * 4],
            width: 40,
            height: 20,
            digit_px: 20.0 * CAP_SHARE * 1.5,
            zoom: 1.5,
        };
        let q = place(&b, &sprite, &MiningSettings::default(), false).unwrap();
        assert!((q.centre().x - 150.0).abs() < 1e-9);
        assert!((q.top_left.y - (120.0 + 1.2 * 1.5 * CAP_SHARE * 20.0)).abs() < 1e-9);
        assert!((q.length() - 40.0).abs() < 1e-9 && (q.height() - 20.0).abs() < 1e-9);
    }
}
