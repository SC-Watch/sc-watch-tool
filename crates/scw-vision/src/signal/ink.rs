//! BoxInk: the box's centre nudged onto its digits' ink. The finder's
//! corners wander by a pixel or two from frame to frame; the weighted
//! centre of the bright digits, against where it sat over the first looks
//! at this value, says where the box really moved.

use crate::cv::{to_gray, warp_affine_inverse};
use crate::image::{Image, Rect};

use super::MiningSettings;
use super::boxread::{CANVAS_MARGIN, CAP_SHARE, CAP_TOP_SHARE, INK_LEFT_SHARE, LINE_UNIT};
use super::corners::{BoxCorners, Point2d};

#[derive(Clone, Debug)]
pub struct BoxInk {
    settings: MiningSettings,
    levels: [i64; 256],
    ref_looks: u32,
    ref_u: f64,
    ref_v: f64,
    ref_weight: f64,
    ref_length: f64,
    ref_value: Option<i32>,
}

impl BoxInk {
    pub fn new(settings: &MiningSettings) -> Self {
        Self {
            settings: settings.clone(),
            levels: [0; 256],
            ref_looks: 0,
            ref_u: 0.0,
            ref_v: 0.0,
            ref_weight: 0.0,
            ref_length: 0.0,
            ref_value: None,
        }
    }

    pub fn reset(&mut self) {
        self.relearn();
        self.ref_value = None;
    }

    fn relearn(&mut self) {
        self.ref_looks = 0;
        self.ref_u = 0.0;
        self.ref_v = 0.0;
        self.ref_weight = 0.0;
        self.ref_length = 0.0;
    }

    /// BoxInk.Refine: where the box's centre really is (window pixels), or
    /// None while it learns, or when the ink does not look like the
    /// digits it learnt. `image` is the capture of `region`.
    pub fn refine(
        &mut self,
        image: &Image<u8>,
        region: Rect,
        corners: &BoxCorners,
        value: Option<i32>,
    ) -> Option<Point2d> {
        if let Some(v) = value
            && Some(v) != self.ref_value
        {
            if self.ref_value.is_some() {
                self.relearn();
            }
            self.ref_value = Some(v);
        }
        let b = corners.offset(-region.x as f64, -region.y as f64);
        let height = b.height();
        let length = b.length();
        if image.is_empty()
            || !(height >= 4.0)
            || !(length >= height)
            || !b.inside(image.width, image.height)
        {
            return None;
        }
        let unit = LINE_UNIT;
        let margin = CANVAS_MARGIN;
        let box_height = unit / CAP_SHARE;
        let box_length = box_height * length / height;
        if self.ref_looks > 0
            && (length / self.ref_length - 1.0).abs() > self.settings.ink_length_change_share
        {
            self.relearn();
        }
        let centre0 = b.centre();
        let lv = Point2d::new(
            (b.top_right.x + b.bottom_right.x - b.top_left.x - b.bottom_left.x) / 2.0,
            (b.top_right.y + b.bottom_right.y - b.top_left.y - b.bottom_left.y) / 2.0,
        );
        let hv = Point2d::new(
            (b.bottom_left.x + b.bottom_right.x - b.top_left.x - b.top_right.x) / 2.0,
            (b.bottom_left.y + b.bottom_right.y - b.top_left.y - b.top_right.y) / 2.0,
        );
        let (cx, cy) = (margin + box_length / 2.0, margin + box_height / 2.0);
        let (ax, ay) = (lv.x / box_length, lv.y / box_length);
        let (bx, by) = (hv.x / box_height, hv.y / box_height);
        let to_image = |x: f64, y: f64| {
            Point2d::new(
                centre0.x + (x - cx) * ax + (y - cy) * bx,
                centre0.y + (x - cx) * ay + (y - cy) * by,
            )
        };
        let m = [
            ax,
            bx,
            centre0.x - cx * ax - cy * bx,
            ay,
            by,
            centre0.y - cx * ay - cy * by,
        ];
        let canvas = warp_affine_inverse(
            image,
            &m,
            (box_length + 2.0 * margin).ceil() as usize,
            (box_height + 2.0 * margin).ceil() as usize,
        );
        let grey = to_gray(&canvas);

        let cap_top = margin + CAP_TOP_SHARE * box_height;
        let x0 = ((margin + INK_LEFT_SHARE * box_height - 0.5 * unit).floor() as i64).max(0);
        let x1 = ((margin + box_length).ceil() as i64).min(grey.width as i64);
        let y0 = ((cap_top - 0.5 * unit).floor() as i64).max(0);
        let y1 = ((cap_top + 1.5 * unit).ceil() as i64).min(grey.height as i64);
        if x1 - x0 < 2 || y1 - y0 < 2 {
            return None;
        }
        let (x0, x1, y0, y1) = (x0 as usize, x1 as usize, y0 as usize, y1 as usize);
        self.levels = [0; 256];
        for y in y0..y1 {
            for &v in &grey.row(y)[x0..x1] {
                self.levels[v as usize] += 1;
            }
        }
        let count = ((x1 - x0) * (y1 - y0)) as i64;
        let back = self.level(count / 2) as f64;
        let text = self.level((count - 1).min((count as f64 * 0.95) as i64)) as f64;
        if text - back < self.settings.ink_min_contrast {
            return None;
        }
        let cut = (text + back) / 2.0;
        let (mut sum, mut su, mut sv) = (0.0, 0.0, 0.0);
        for y in y0..y1 {
            for (x, &v) in grey.row(y).iter().enumerate().take(x1).skip(x0) {
                let w = super::clamp((v as f64 - cut) / (text - cut), 0.0, 1.0);
                if w <= 0.0 {
                    continue;
                }
                sum += w;
                su += w * x as f64;
                sv += w * y as f64;
            }
        }
        if !(sum > 0.0) {
            return None;
        }
        let u = su / sum;
        let v2 = sv / sum;
        let share_u = (u - margin) / box_length;
        let share_v = (v2 - margin) / box_height;
        if self.ref_looks < self.settings.ink_ref_looks.max(1) {
            self.ref_looks += 1;
            let n = self.ref_looks as f64;
            self.ref_u += (share_u - self.ref_u) / n;
            self.ref_v += (share_v - self.ref_v) / n;
            self.ref_weight += (sum - self.ref_weight) / n;
            self.ref_length += (length - self.ref_length) / n;
            return None;
        }
        let share = sum / self.ref_weight;
        let limit = self.settings.ink_max_shift_lines * unit;
        let expected_u = margin + self.ref_u * box_length;
        let expected_v = margin + self.ref_v * box_height;
        if share < self.settings.ink_weight_min_share
            || share > self.settings.ink_weight_max_share
            || (u - expected_u).abs() > limit
            || (v2 - expected_v).abs() > limit
        {
            return None;
        }
        let found = to_image(u, v2);
        let expected = to_image(expected_u, expected_v);
        let centre = corners.centre();
        Some(Point2d::new(
            centre.x + found.x - expected.x,
            centre.y + found.y - expected.y,
        ))
    }

    fn level(&self, rank: i64) -> usize {
        let mut seen = 0;
        for (level, &n) in self.levels.iter().enumerate() {
            seen += n;
            if seen > rank {
                return level;
            }
        }
        255
    }
}
