//! LabelPlace: where the label goes as the box moves - held still inside a
//! dead band, following a line fitted to the last looks while the box is
//! moving fast, and drifting towards the median when it slows.

use super::MiningSettings;
use super::corners::{Point2d, distance};

const MAX_LOOKS: usize = 64;

#[derive(Clone, Debug)]
pub struct LabelPlace {
    settings: MiningSettings,
    looks: Vec<(Point2d, f64)>,
    moving_ms: f64,
    slow_since_ms: f64,
    /// Where the label's box centre goes.
    pub place: Point2d,
    /// How fast it moves (px per ms).
    pub velocity: (f64, f64),
    pub fast: bool,
}

impl LabelPlace {
    pub fn new(settings: &MiningSettings) -> Self {
        Self {
            settings: settings.clone(),
            looks: Vec::new(),
            moving_ms: f64::NEG_INFINITY,
            slow_since_ms: f64::NEG_INFINITY,
            place: Point2d::NAN,
            velocity: (0.0, 0.0),
            fast: false,
        }
    }

    pub fn reset(&mut self) {
        self.looks.clear();
        self.place = Point2d::NAN;
        self.velocity = (0.0, 0.0);
        self.fast = false;
        self.moving_ms = f64::NEG_INFINITY;
        self.slow_since_ms = f64::NEG_INFINITY;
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
        let keep = s.label_median_looks.max(1).max(s.label_fast_looks.max(2));
        while self.looks.len() > MAX_LOOKS
            || (self.looks.len() > keep && ms - self.looks[0].1 > s.label_slow_fit_ms)
        {
            self.looks.remove(0);
        }
        if self.looks.len() == 1 {
            self.place = centre;
            self.velocity = (0.0, 0.0);
            self.fast = false;
            self.slow_since_ms = ms;
            return;
        }
        let scale = if window_height > 0 {
            window_height as f64 / 1440.0
        } else {
            1.0
        };
        let band = s.label_dead_band_px * scale;
        let max_off = s.label_fit_max_lines
            * if digit_height.is_finite() {
                digit_height.max(1.0)
            } else {
                1.0
            };
        let median = self.median(s.label_median_looks);
        if !self.fast && distance(median, self.place) > band {
            self.fast = true;
            self.moving_ms = ms;
        }
        if self.fast {
            let first = self.looks.len().saturating_sub(s.label_fast_looks.max(2));
            (self.place, self.velocity) = match self.fit(first, max_off) {
                Some((end, v)) => (end, v),
                None => (median, (0.0, 0.0)),
            };
            let speed =
                (self.velocity.0 * self.velocity.0 + self.velocity.1 * self.velocity.1).sqrt();
            if speed >= s.label_fast_min_speed * scale || distance(median, self.place) > band {
                self.moving_ms = ms;
            }
            if ms - self.moving_ms <= s.label_fast_hold_ms {
                return;
            }
            self.fast = false;
            self.slow_since_ms = ms;
        }
        let velocity = self.slow_velocity(max_off);
        let target = Point2d::new(
            median.x + velocity.0 * s.label_drift_ms,
            median.y + velocity.1 * s.label_drift_ms,
        );
        let share = 1.0 - (-(ms - previous_ms) / s.label_drift_ms.max(1e-6)).exp();
        self.place = Point2d::new(
            self.place.x + share * (target.x - self.place.x),
            self.place.y + share * (target.y - self.place.y),
        );
        self.velocity = velocity;
    }

    fn slow_velocity(&self, max_off: f64) -> (f64, f64) {
        let newest = self.looks[self.looks.len() - 1].1;
        let mut first = self.looks.len();
        while first > 0
            && self.looks[first - 1].1 >= self.slow_since_ms
            && newest - self.looks[first - 1].1 <= self.settings.label_slow_fit_ms
        {
            first -= 1;
        }
        if self.looks.len() - first < self.settings.label_fast_looks.max(2) {
            return (0.0, 0.0);
        }
        self.fit(first, max_off).map_or((0.0, 0.0), |(_, v)| v)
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
