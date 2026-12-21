//! Where the box is drawn: steadied (BoxPoseFilter, a One Euro filter on
//! its centre and length), its height held until it really changes
//! (LabelSizeHold over HeldValue), and seen as the HUD draws it - a flat
//! panel tilted towards the player (HudView), the game's field of view
//! taken from its settings (HudFov).

use super::corners::{BoxCorners, Point2d};
use super::{MiningSettings, clamp};

/// HeldValue: a number that glides to each new target over `glide_ms`
/// (smoothstep).
#[derive(Clone, Debug)]
pub struct HeldValue {
    glide_ms: f64,
    from: f64,
    start_ms: f64,
    pub target: f64,
}

impl HeldValue {
    pub fn new(glide_ms: f64) -> Self {
        Self {
            glide_ms,
            from: 0.0,
            start_ms: f64::NAN,
            target: f64::NAN,
        }
    }

    pub fn has_value(&self) -> bool {
        self.target.is_finite()
    }

    pub fn reset(&mut self) {
        self.target = f64::NAN;
        self.start_ms = f64::NAN;
    }

    pub fn set(&mut self, value: f64) {
        self.target = value;
        self.from = value;
        self.start_ms = f64::NAN;
    }

    pub fn retarget(&mut self, value: f64, ms: f64) {
        if !self.has_value() {
            self.set(value);
            return;
        }
        self.from = self.shown(ms);
        self.target = value;
        self.start_ms = ms;
    }

    pub fn shown(&self, ms: f64) -> f64 {
        if !self.start_ms.is_finite() || !(self.glide_ms > 0.0) {
            return self.target;
        }
        let t = clamp((ms - self.start_ms) / self.glide_ms, 0.0, 1.0);
        let eased = t * t * (3.0 - 2.0 * t);
        self.from + (self.target - self.from) * eased
    }
}

/// LabelSizeHold: the box's height, held while the median of the last
/// looks stays within LabelSizeHoldShare of it; past that for
/// LabelSizeBeyondLooks looks it settles on the median of the next looks.
#[derive(Clone, Debug)]
pub struct LabelSizeHold {
    settings: MiningSettings,
    held: HeldValue,
    recent: Vec<f64>,
    settle: Vec<f64>,
    beyond: u32,
}

/// LabelSizeHold.Median: the middle look (the mean of the middle two).
fn median(v: &[f64]) -> f64 {
    let mut sorted = v.to_vec();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

impl LabelSizeHold {
    pub fn new(settings: &MiningSettings) -> Self {
        Self {
            settings: settings.clone(),
            held: HeldValue::new(settings.label_glide_ms),
            recent: Vec::new(),
            settle: Vec::new(),
            beyond: 0,
        }
    }

    pub fn has_value(&self) -> bool {
        self.held.has_value()
    }

    pub fn target(&self) -> f64 {
        self.held.target
    }

    pub fn shown(&self, ms: f64) -> f64 {
        self.held.shown(ms)
    }

    pub fn settling(&self) -> bool {
        !self.settle.is_empty()
    }

    pub fn reset(&mut self) {
        self.held.reset();
        self.recent.clear();
        self.settle.clear();
        self.beyond = 0;
    }

    pub fn add(&mut self, height: f64, ms: f64) {
        if !(height > 0.0) || !height.is_finite() {
            return;
        }
        let s = &self.settings;
        self.recent.push(height);
        let looks = s.label_size_median_looks.max(1);
        while self.recent.len() > looks {
            self.recent.remove(0);
        }
        if !self.held.has_value() {
            self.settle.clear();
            self.settle.push(height);
            self.held.set(height);
            return;
        }
        if !self.settle.is_empty() && self.settle.len() < s.label_size_settle_looks {
            self.settle.push(height);
            self.held.retarget(median(&self.settle), ms);
            if self.settle.len() >= s.label_size_settle_looks {
                self.settle.clear();
            }
            return;
        }
        if self.recent.len() < looks {
            return;
        }
        if (median(&self.recent) / self.held.target - 1.0).abs() < s.label_size_hold_share {
            self.beyond = 0;
            return;
        }
        self.beyond += 1;
        if self.beyond < s.label_size_beyond_looks.max(1) {
            return;
        }
        self.beyond = 0;
        self.settle.clear();
        self.settle.extend_from_slice(&self.recent);
        self.held.retarget(median(&self.settle), ms);
    }
}

/// The One Euro filter: smoothing that loosens as the value moves faster.
#[derive(Clone, Debug)]
struct OneEuro {
    min_cutoff_hz: f64,
    beta: f64,
    raw: f64,
    value: f64,
    speed: f64,
}

impl OneEuro {
    const SPEED_CUTOFF_HZ: f64 = 1.0;

    fn new(min_cutoff_hz: f64, beta: f64) -> Self {
        Self {
            min_cutoff_hz,
            beta,
            raw: 0.0,
            value: 0.0,
            speed: 0.0,
        }
    }

    fn start(&mut self, value: f64) {
        self.value = value;
        self.raw = value;
        self.speed = 0.0;
    }

    fn add(&mut self, value: f64, dt: f64) {
        let rate = (value - self.raw) / dt;
        self.raw = value;
        self.speed += alpha(Self::SPEED_CUTOFF_HZ, dt) * (rate - self.speed);
        let cutoff = self.min_cutoff_hz + self.beta * self.speed.abs();
        self.value += alpha(cutoff, dt) * (value - self.value);
    }
}

fn alpha(cutoff_hz: f64, dt: f64) -> f64 {
    let tau = 1.0 / (2.0 * std::f64::consts::PI * cutoff_hz);
    1.0 / (1.0 + tau / dt)
}

/// BoxPoseFilter: the box's centre and length steadied, its height held;
/// the box rebuilt from them as the HUD would draw it there.
#[derive(Clone, Debug)]
pub struct BoxPoseFilter {
    settings: MiningSettings,
    x: OneEuro,
    y: OneEuro,
    length: OneEuro,
    size: LabelSizeHold,
    last_ms: f64,
}

impl BoxPoseFilter {
    pub fn new(settings: &MiningSettings) -> Self {
        Self {
            settings: settings.clone(),
            x: OneEuro::new(settings.pose_min_cutoff_hz, settings.pose_beta),
            y: OneEuro::new(settings.pose_min_cutoff_hz, settings.pose_beta),
            length: OneEuro::new(settings.pose_size_min_cutoff_hz, settings.pose_size_beta),
            size: LabelSizeHold::new(settings),
            last_ms: f64::NAN,
        }
    }

    pub fn has_pose(&self) -> bool {
        self.last_ms.is_finite()
    }

    pub fn reset(&mut self) {
        self.last_ms = f64::NAN;
        self.size.reset();
    }

    pub fn held_height(&self) -> f64 {
        self.size.target()
    }

    pub fn size_settling(&self) -> bool {
        self.size.settling()
    }

    pub fn add(&mut self, b: &BoxCorners, frame_ms: f64) {
        let top = (b.top_right.x - b.top_left.x, b.top_right.y - b.top_left.y);
        let bottom = (
            b.bottom_right.x - b.bottom_left.x,
            b.bottom_right.y - b.bottom_left.y,
        );
        let length = ((top.0 * top.0 + top.1 * top.1).sqrt()
            + (bottom.0 * bottom.0 + bottom.1 * bottom.1).sqrt())
            / 2.0;
        let centre = b.centre();
        let height = b.height();
        if self.has_pose() && frame_ms <= self.last_ms {
            return;
        }
        if !self.has_pose() || frame_ms - self.last_ms > self.settings.pose_reset_ms {
            self.x.start(centre.x);
            self.y.start(centre.y);
            self.length.start(length);
            self.last_ms = frame_ms;
            self.size.reset();
            self.size.add(height, frame_ms);
            return;
        }
        let dt = (frame_ms - self.last_ms) / 1000.0;
        self.x.add(centre.x, dt);
        self.y.add(centre.y, dt);
        self.length.add(length, dt);
        self.last_ms = frame_ms;
        self.size.add(height, frame_ms);
    }

    /// BoxPoseFilter.Corners: the steadied box in a window this size, for
    /// a vertical field of view of `fov_degrees`, at `ms`.
    pub fn corners(
        &self,
        window_width: i32,
        window_height: i32,
        fov_degrees: f64,
        ms: f64,
    ) -> BoxCorners {
        let centre = Point2d::new(self.x.value, self.y.value);
        let length = self.length.value;
        let height = if self.size.has_value() {
            self.size.shown(ms)
        } else {
            0.0
        };
        if height > 0.0
            && length > 0.0
            && window_height > 0
            && let Some(seen) = hud_box(
                centre,
                length,
                height,
                window_width,
                window_height,
                focal_from_fov(fov_degrees, window_height),
                self.settings.hud_elevation_degrees,
            )
        {
            return seen;
        }
        let (hl, hh) = (length / 2.0, height / 2.0);
        BoxCorners::new(
            Point2d::new(centre.x - hl, centre.y - hh),
            Point2d::new(centre.x + hl, centre.y - hh),
            Point2d::new(centre.x + hl, centre.y + hh),
            Point2d::new(centre.x - hl, centre.y + hh),
        )
    }
}

/// The least and greatest field of view Star Citizen takes
/// (StarCitizenDisplaySettings).
pub const MIN_FOV_DEGREES: f64 = 20.0;
pub const MAX_FOV_DEGREES: f64 = 150.0;

/// HudFov: the game's field of view, gliding when it changes; the
/// default until the game's settings give one.
#[derive(Clone, Debug)]
pub struct HudFov {
    default_degrees: f64,
    held: HeldValue,
}

impl HudFov {
    pub fn new(settings: &MiningSettings) -> Self {
        Self {
            default_degrees: settings.default_fov_degrees,
            held: HeldValue::new(settings.fov_glide_ms),
        }
    }

    pub fn shown(&self, ms: f64) -> f64 {
        if self.held.has_value() {
            self.held.shown(ms)
        } else {
            self.default_degrees
        }
    }

    pub fn set_game_fov(&mut self, degrees: f64, ms: f64) {
        if !(MIN_FOV_DEGREES..=MAX_FOV_DEGREES).contains(&degrees) {
            return;
        }
        if !self.held.has_value() {
            self.held.set(degrees);
        } else if degrees != self.held.target {
            self.held.retarget(degrees, ms);
        }
    }
}

/// HudView.FocalFromFov: the focal length in pixels for a vertical field
/// of view.
pub fn focal_from_fov(vertical_fov_degrees: f64, window_height: i32) -> f64 {
    window_height as f64 / 2.0 / (vertical_fov_degrees * std::f64::consts::PI / 360.0).tan()
}

/// .NET's Math.IEEERemainder.
fn ieee_remainder(x: f64, y: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if y.is_nan() {
        return y;
    }
    let regular = x % y;
    if regular.is_nan() {
        return f64::NAN;
    }
    if regular == 0.0 && x.is_sign_negative() {
        return -0.0;
    }
    let sign = if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    };
    let alternative = regular - y.abs() * sign;
    if alternative.abs() == regular.abs() {
        let division = x / y;
        let rounded = division.round_ties_even();
        return if rounded.abs() > division.abs() {
            alternative
        } else {
            regular
        };
    }
    if alternative.abs() < regular.abs() {
        alternative
    } else {
        regular
    }
}

/// HudView's view of a flat panel at a point of the screen: the camera
/// turned to look along the ray through it, the panel tilted back by the
/// HUD's elevation.
#[derive(Clone, Copy, Debug)]
struct View {
    cx: f64,
    cy: f64,
    f: f64,
    t: f64,
    r00: f64,
    r02: f64,
    r10: f64,
    r11: f64,
    r12: f64,
    r20: f64,
    r21: f64,
    r22: f64,
}

impl View {
    fn at(
        at: Point2d,
        window_width: i32,
        window_height: i32,
        focal: f64,
        elevation_degrees: f64,
    ) -> Option<View> {
        if window_width <= 0
            || window_height <= 0
            || !(focal > 0.0)
            || !at.x.is_finite()
            || !at.y.is_finite()
        {
            return None;
        }
        let cx = window_width as f64 / 2.0;
        let cy = window_height as f64 / 2.0;
        let mut dx = (at.x - cx) / focal;
        let mut dy = (at.y - cy) / focal;
        let mut dz = 1.0;
        let n = (dx * dx + dy * dy + dz * dz).sqrt();
        dx /= n;
        dy /= n;
        dz /= n;
        let t = (elevation_degrees * std::f64::consts::PI / 180.0).tan();
        let py = -t / (t * t + 1.0).sqrt();
        let r = (dy * dy + dz * dz).sqrt();
        let phi = dz.atan2(dy);
        let a = clamp(py / r, -1.0, 1.0).acos();
        let mut pitch: Option<f64> = None;
        for candidate in [a - phi, -a - phi] {
            let p = ieee_remainder(candidate, 2.0 * std::f64::consts::PI);
            if p.sin() * dy + p.cos() * dz <= 0.0 {
                continue;
            }
            if pitch.is_none_or(|q| p.abs() < q.abs()) {
                pitch = Some(p);
            }
        }
        let pp = pitch?;
        let (sp, cp) = (pp.sin(), pp.cos());
        let yaw = -dx.atan2(sp * dy + cp * dz);
        let (sy, cyw) = (yaw.sin(), yaw.cos());
        Some(View {
            cx,
            cy,
            f: focal,
            t,
            r00: cyw,
            r02: -sy,
            r10: sy * sp,
            r11: cp,
            r12: cyw * sp,
            r20: sy * cp,
            r21: -sp,
            r22: cyw * cp,
        })
    }

    fn project(&self, u: f64, v: f64) -> Option<Point2d> {
        let (x, y, z) = (u, v - self.t, 1.0);
        let vx = self.r00 * x + self.r02 * z;
        let vy = self.r10 * x + self.r11 * y + self.r12 * z;
        let vz = self.r20 * x + self.r21 * y + self.r22 * z;
        if !(vz > 1e-6) {
            return None;
        }
        Some(Point2d::new(
            self.cx + self.f * vx / vz,
            self.cy + self.f * vy / vz,
        ))
    }

    fn axes(&self) -> (Point2d, Point2d) {
        const E: f64 = 1e-4;
        match (
            self.project(0.0, 0.0),
            self.project(E, 0.0),
            self.project(0.0, E),
        ) {
            (Some(o), Some(a), Some(b)) => (
                Point2d::new((a.x - o.x) / E, (a.y - o.y) / E),
                Point2d::new((b.x - o.x) / E, (b.y - o.y) / E),
            ),
            _ => (Point2d::default(), Point2d::default()),
        }
    }
}

/// HudView.Box: a `length` x `height` box centred at `centre` as the HUD
/// draws it there.
pub fn hud_box(
    centre: Point2d,
    length: f64,
    height: f64,
    window_width: i32,
    window_height: i32,
    focal: f64,
    elevation_degrees: f64,
) -> Option<BoxCorners> {
    let view = View::at(
        centre,
        window_width,
        window_height,
        focal,
        elevation_degrees,
    )?;
    let (u, v) = view.axes();
    let lu = (u.x * u.x + u.y * u.y).sqrt();
    let lv = (v.x * v.x + v.y * v.y).sqrt();
    if !(lu > 0.0) || !(lv > 0.0) {
        return None;
    }
    let a = length / 2.0 / lu;
    let b = height / 2.0 / lv;
    let tl = view.project(-a, -b)?;
    let tr = view.project(a, -b)?;
    let br = view.project(a, b)?;
    let bl = view.project(-a, b)?;
    let boxed = BoxCorners::new(tl, tr, br, bl);
    let c = boxed.centre();
    Some(boxed.offset(centre.x - c.x, centre.y - c.y))
}

/// HudView.RowDirection: the unit direction of the HUD's rows at `at`
/// (straight right where the view cannot be made).
pub fn row_direction(
    at: Point2d,
    window_width: i32,
    window_height: i32,
    focal: f64,
    elevation_degrees: f64,
) -> Point2d {
    let Some(view) = View::at(at, window_width, window_height, focal, elevation_degrees) else {
        return Point2d::new(1.0, 0.0);
    };
    let (u, _) = view.axes();
    let length = (u.x * u.x + u.y * u.y).sqrt();
    if length > 0.0 {
        Point2d::new(u.x / length, u.y / length)
    } else {
        Point2d::new(1.0, 0.0)
    }
}

/// HudView.TurnSlant: how far the HUD's rows turn from level at `at`, and
/// how far its columns lean from square to them, in degrees.
pub fn turn_slant(
    at: Point2d,
    window_width: i32,
    window_height: i32,
    focal: f64,
    elevation_degrees: f64,
) -> Option<(f64, f64)> {
    let view = View::at(at, window_width, window_height, focal, elevation_degrees)?;
    let (u, v) = view.axes();
    if (u.x == 0.0 && u.y == 0.0) || (v.x == 0.0 && v.y == 0.0) {
        return None;
    }
    let pi = std::f64::consts::PI;
    let turn = u.y.atan2(u.x) * 180.0 / pi;
    let (px, py) = (-u.y, u.x);
    Some((
        turn,
        (px * v.y - py * v.x).atan2(px * v.x + py * v.y) * 180.0 / pi,
    ))
}

/// HudView.Rectify: the 3 x 3 transform (row by row) that takes the HUD's
/// flat panel at `at` - a pixel a pixel at its centre - to the screen.
pub fn rectify(
    at: Point2d,
    window_width: i32,
    window_height: i32,
    focal: f64,
    elevation_degrees: f64,
) -> Option<[f64; 9]> {
    let view = View::at(at, window_width, window_height, focal, elevation_degrees)?;
    let (u, v) = view.axes();
    let lu = (u.x * u.x + u.y * u.y).sqrt();
    let lv = (v.x * v.x + v.y * v.y).sqrt();
    if !(lu > 0.0) || !(lv > 0.0) {
        return None;
    }
    let w0 = view.r20 / lu;
    let w1 = view.r21 / lv;
    let w2 = view.r22 - view.t * view.r21;
    if !(w2 > 1e-6) {
        return None;
    }
    let x0 = view.f * view.r00 / lu + view.cx * w0;
    let x1 = view.cx * w1;
    let x2 = view.f * view.r02 + view.cx * w2;
    let y0 = view.f * view.r10 / lu + view.cy * w0;
    let y1 = view.f * view.r11 / lv + view.cy * w1;
    let y2 = view.f * (view.r12 - view.t * view.r11) + view.cy * w2;
    Some([
        x0 / w2,
        x1 / w2,
        x2 / w2,
        y0 / w2,
        y1 / w2,
        y2 / w2,
        w0 / w2,
        w1 / w2,
        1.0,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ieee_remainder_matches_dotnet() {
        assert_eq!(ieee_remainder(3.0, 2.0), -1.0);
        assert_eq!(ieee_remainder(5.0, 2.0), 1.0);
        assert_eq!(ieee_remainder(-7.5, 2.0), 0.5);
        assert_eq!(ieee_remainder(1.0, 4.0), 1.0);
    }

    #[test]
    fn the_box_at_the_screen_centre_keeps_its_size() {
        let b = hud_box(
            Point2d::new(1280.0, 720.0),
            100.0,
            20.0,
            2560,
            1440,
            focal_from_fov(70.0, 1440),
            18.25,
        )
        .unwrap();
        assert!((b.length() - 100.0).abs() < 0.05, "{}", b.length());
        assert!((b.height() - 20.0).abs() < 0.05, "{}", b.height());
        let c = b.centre();
        assert!((c.x - 1280.0).abs() < 1e-9 && (c.y - 720.0).abs() < 1e-9);
    }

    #[test]
    fn a_held_value_glides() {
        let mut h = HeldValue::new(100.0);
        h.set(10.0);
        h.retarget(20.0, 0.0);
        assert_eq!(h.shown(0.0), 10.0);
        assert_eq!(h.shown(50.0), 15.0);
        assert_eq!(h.shown(200.0), 20.0);
    }
}
