//! BoxCorners: the signal box as four corners, clockwise from the top left.

use super::PixelRect;

/// OpenCV's `Point2d`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point2d {
    pub x: f64,
    pub y: f64,
}

impl Point2d {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    pub const NAN: Point2d = Point2d::new(f64::NAN, f64::NAN);

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

fn unit(x: f64, y: f64) -> (f64, f64) {
    let length = (x * x + y * y).sqrt();
    if length > 0.0 {
        (x / length, y / length)
    } else {
        (0.0, 0.0)
    }
}

pub(crate) fn distance(a: Point2d, b: Point2d) -> f64 {
    ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).sqrt()
}

/// The box's corners: top left, top right, bottom right, bottom left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxCorners {
    pub top_left: Point2d,
    pub top_right: Point2d,
    pub bottom_right: Point2d,
    pub bottom_left: Point2d,
}

impl BoxCorners {
    pub const fn new(tl: Point2d, tr: Point2d, br: Point2d, bl: Point2d) -> Self {
        Self {
            top_left: tl,
            top_right: tr,
            bottom_right: br,
            bottom_left: bl,
        }
    }

    pub fn points(&self) -> [Point2d; 4] {
        [
            self.top_left,
            self.top_right,
            self.bottom_right,
            self.bottom_left,
        ]
    }

    pub fn centre(&self) -> Point2d {
        Point2d::new(
            (self.top_left.x + self.top_right.x + self.bottom_right.x + self.bottom_left.x) / 4.0,
            (self.top_left.y + self.top_right.y + self.bottom_right.y + self.bottom_left.y) / 4.0,
        )
    }

    /// The mean of the top and bottom edges.
    pub fn length(&self) -> f64 {
        (distance(self.top_left, self.top_right) + distance(self.bottom_left, self.bottom_right))
            / 2.0
    }

    /// The mean of the left and right edges.
    pub fn height(&self) -> f64 {
        (distance(self.top_left, self.bottom_left) + distance(self.top_right, self.bottom_right))
            / 2.0
    }

    /// BoxCorners.TurnDegrees: the mean of the top and bottom edges'
    /// directions, in degrees (NaN when they cancel).
    pub fn turn_degrees(&self) -> f64 {
        let (tx, ty) = unit(
            self.top_right.x - self.top_left.x,
            self.top_right.y - self.top_left.y,
        );
        let (bx, by) = unit(
            self.bottom_right.x - self.bottom_left.x,
            self.bottom_right.y - self.bottom_left.y,
        );
        let (x, y) = (tx + bx, ty + by);
        if x == 0.0 && y == 0.0 {
            f64::NAN
        } else {
            y.atan2(x) * 180.0 / std::f64::consts::PI
        }
    }

    /// BoxCorners.Coordinates: x and y of each corner in turn.
    pub fn coordinates(&self) -> [f64; 8] {
        [
            self.top_left.x,
            self.top_left.y,
            self.top_right.x,
            self.top_right.y,
            self.bottom_right.x,
            self.bottom_right.y,
            self.bottom_left.x,
            self.bottom_left.y,
        ]
    }

    pub fn offset(&self, dx: f64, dy: f64) -> Self {
        let s = |p: Point2d| Point2d::new(p.x + dx, p.y + dy);
        Self::new(
            s(self.top_left),
            s(self.top_right),
            s(self.bottom_right),
            s(self.bottom_left),
        )
    }

    /// The whole pixels the corners lie in.
    pub fn bounds(&self) -> PixelRect {
        let p = self.points();
        let left = p[0].x.min(p[1].x).min(p[2].x.min(p[3].x)).floor();
        let top = p[0].y.min(p[1].y).min(p[2].y.min(p[3].y)).floor();
        let right = p[0].x.max(p[1].x).max(p[2].x.max(p[3].x)).ceil();
        let bottom = p[0].y.max(p[1].y).max(p[2].y.max(p[3].y)).ceil();
        PixelRect::new(left, top, right - left, bottom - top)
    }

    /// Every corner within a `width` x `height` picture (pixel centres from
    /// 0 to size - 1, half a pixel's slack).
    pub fn inside(&self, width: usize, height: usize) -> bool {
        let (w, h) = (width as f64, height as f64);
        self.points()
            .iter()
            .all(|p| p.x >= -0.5 && p.y >= -0.5 && p.x <= w - 0.5 && p.y <= h - 0.5)
    }

    /// The farthest any corner is from its fellow in `other`.
    pub fn max_distance(&self, other: &BoxCorners) -> f64 {
        let (a, b) = (self.points(), other.points());
        distance(a[0], b[0])
            .max(distance(a[1], b[1]))
            .max(distance(a[2], b[2]).max(distance(a[3], b[3])))
    }

    /// As OpenCV's Point2f, for getPerspectiveTransform.
    pub fn to_f32(&self) -> [(f32, f32); 4] {
        self.points().map(|p| (p.x as f32, p.y as f32))
    }
}
