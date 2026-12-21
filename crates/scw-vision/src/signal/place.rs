//! LabelPlace: where the label goes as the box moves - held still inside a
//! dead band, following the box (a line fitted to the last looks) after it
//! jumps, and easing onto the median of the last looks when it drifts.

use super::MiningSettings;
use super::corners::{Point2d, distance};

/// How the label moves (IRIS's `LabelStage`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LabelStage {
    /// Still: the box has stayed within the dead band.
    #[default]
    Held,
    /// Easing onto the median of the last looks.
    Slow,
    /// Following the box, led by its speed.
    Fast,
}

impl LabelStage {
    pub fn as_str(self) -> &'static str {
        match self {
            LabelStage::Held => "Held",
            LabelStage::Slow => "Slow",
            LabelStage::Fast => "Fast",
        }
    }
}

#[derive(Clone, Debug)]
pub struct LabelPlace {
    settings: MiningSettings,
    looks: Vec<(Point2d, f64)>,
    moving_ms: f64,
    /// Where the label's box centre goes.
    pub place: Point2d,
    /// How fast it moves (px per ms).
    pub velocity: (f64, f64),
    pub stage: LabelStage,
}

impl LabelPlace {
    pub fn new(settings: &MiningSettings) -> Self {
        Self {
            settings: settings.clone(),
            looks: Vec::new(),
            moving_ms: f64::NEG_INFINITY,
            place: Point2d::NAN,
            velocity: (0.0, 0.0),
            stage: LabelStage::Held,
        }
    }

    pub fn fast(&self) -> bool {
        self.stage == LabelStage::Fast
    }

    pub fn reset(&mut self) {
        self.looks.clear();
        self.place = Point2d::NAN;
        self.velocity = (0.0, 0.0);
        self.stage = LabelStage::Held;
        self.moving_ms = f64::NEG_INFINITY;
    }

    /// LabelPlace.Stop: the label stays at `at` (the box went, or its number
    /// did).
    pub fn stop(&mut self, at: Point2d) {
        if !at.x.is_finite() || !at.y.is_finite() || self.looks.is_empty() {
            return;
        }
        self.place = at;
        self.velocity = (0.0, 0.0);
        if self.stage == LabelStage::Fast {
            self.stage = LabelStage::Slow;
        }
    }

    /// LabelPlace.Add: the box's centre seen at `ms`.
    pub fn add(&mut self, centre: Point2d, ms: f64, window_height: i32, digit_height: f64) {
        if !centre.x.is_finite() || !centre.y.is_finite() || !ms.is_finite() {
            return;
        }
        if let Some(last) = self.looks.last()
            && ms <= last.1
        {
            return;
        }
        let previous_ms = self.looks.last().map_or(f64::NAN, |l| l.1);
        if !self.looks.is_empty() && ms - previous_ms > self.settings.pose_reset_ms {
            self.reset();
        }
        self.looks.push((centre, ms));
        let s = self.settings.clone();
        let keep = 3
            .max(s.label_slow_looks)
            .max(s.label_fast_looks)
            .max(s.label_median_looks);
        while self.looks.len() > keep {
            self.looks.remove(0);
        }
        if self.looks.len() == 1 {
            self.place = centre;
            self.velocity = (0.0, 0.0);
            self.stage = LabelStage::Held;
            return;
        }
        let scale = if window_height > 0 {
            window_height as f64 / 1440.0
        } else {
            1.0
        };
        let band = s.label_dead_band_px * scale;
        let fast_px = s.label_fast_px * scale;
        let max_off = s.label_fit_max_lines
            * if digit_height.is_finite() {
                super::max(1.0, digit_height)
            } else {
                1.0
            };
        let jump = distance(centre, self.place);

        if self.stage != LabelStage::Fast && jump > fast_px {
            self.stage = LabelStage::Fast;
            self.moving_ms = ms;
            self.place = centre;
            self.velocity = self.speed(2);
            return;
        }

        if self.stage == LabelStage::Fast {
            let first = self.looks.len().saturating_sub(s.label_fast_looks.max(2));
            let (place, velocity) = self
                .fit(first, max_off)
                .unwrap_or_else(|| (centre, self.speed(3)));
            if jump > fast_px
                || (velocity.0 * velocity.0 + velocity.1 * velocity.1).sqrt()
                    >= s.label_fast_min_speed * scale
            {
                self.moving_ms = ms;
            }
            if ms - self.moving_ms <= s.label_fast_hold_ms {
                self.place = place;
                self.velocity = velocity;
                return;
            }
            self.stage = LabelStage::Slow;
        }

        if self.stage == LabelStage::Held
            && distance(self.median(s.label_median_looks), self.place) > band
        {
            self.stage = LabelStage::Slow;
        }
        self.velocity = (0.0, 0.0);
        if self.stage != LabelStage::Slow {
            return;
        }
        let target = self.median(s.label_slow_looks);
        let share = 1.0 - (-(ms - previous_ms) / super::max(1e-6, s.label_slow_ms)).exp();
        self.place = Point2d::new(
            self.place.x + share * (target.x - self.place.x),
            self.place.y + share * (target.y - self.place.y),
        );
        if distance(self.place, target) <= s.label_arrive_px * scale {
            self.stage = LabelStage::Held;
        }
    }

    /// LabelPlace.Speed: from the `n`th look back to the last.
    fn speed(&self, n: usize) -> (f64, f64) {
        let (first, first_ms) = self.looks[self.looks.len().saturating_sub(n.max(2))];
        let (last, last_ms) = self.looks[self.looks.len() - 1];
        let span = last_ms - first_ms;
        if span > 0.0 {
            ((last.x - first.x) / span, (last.y - first.y) / span)
        } else {
            (0.0, 0.0)
        }
    }

    fn median(&self, n: usize) -> Point2d {
        let count = n.clamp(1, self.looks.len());
        let tail = &self.looks[self.looks.len() - count..];
        let mut xs: Vec<f64> = tail.iter().map(|l| l.0.x).collect();
        let mut ys: Vec<f64> = tail.iter().map(|l| l.0.y).collect();
        xs.sort_by(|a, b| a.total_cmp(b));
        ys.sort_by(|a, b| a.total_cmp(b));
        let middle = |v: &[f64]| {
            if v.len() % 2 == 1 {
                v[v.len() / 2]
            } else {
                (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0
            }
        };
        Point2d::new(middle(&xs), middle(&ys))
    }

    /// A least-squares line through the looks from `first`: its end and
    /// velocity, or None when a look is more than `max_off_px` off it.
    fn fit(&self, first: usize, max_off_px: f64) -> Option<(Point2d, (f64, f64))> {
        let looks = &self.looks[first..];
        let count = looks.len();
        if count < 2 {
            return None;
        }
        let (mut mt, mut mx, mut my) = (0.0, 0.0, 0.0);
        for l in looks {
            mt += l.1;
            mx += l.0.x;
            my += l.0.y;
        }
        let n = count as f64;
        mt /= n;
        mx /= n;
        my /= n;
        let (mut stt, mut stx, mut sty) = (0.0, 0.0, 0.0);
        for l in looks {
            let d = l.1 - mt;
            stt += d * d;
            stx += d * (l.0.x - mx);
            sty += d * (l.0.y - my);
        }
        if !(stt > 0.0) {
            return None;
        }
        let (vx, vy) = (stx / stt, sty / stt);
        for l in looks {
            let d = l.1 - mt;
            if distance(l.0, Point2d::new(mx + vx * d, my + vy * d)) > max_off_px {
                return None;
            }
        }
        let end = looks[count - 1].1 - mt;
        Some((Point2d::new(mx + vx * end, my + vy * end), (vx, vy)))
    }
}
