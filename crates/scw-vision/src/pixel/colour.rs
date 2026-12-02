//! IRIS 2.2's row colours (Core/Detection/RowColour.cs, PlateColor.cs): a
//! row's tint, to tell a wrapped name's rows from a label stacked over it,
//! and a plate's colour (white, green or red) from its text against the
//! ring of background around it.

use crate::Image;

/// A plate's colour as IRIS names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlateColour {
    White,
    Blue,
    Green,
    Red,
}

impl PlateColour {
    pub fn as_str(self) -> &'static str {
        match self {
            PlateColour::White => "White",
            PlateColour::Blue => "Blue",
            PlateColour::Green => "Green",
            PlateColour::Red => "Red",
        }
    }
}

/// A box in pixels (OpenCV's Rect: left, top, width, height).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IRect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl IRect {
    fn contains(&self, x: i64, y: i64) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// How far the ring starts from the text, and how deep it is, in lines.
const RING_GAP_LINES: f64 = 2.0 / 12.0;
const RING_LINES: f64 = 0.5;
/// The share of the text's pixels furthest from the ring taken as its ink.
const TEXT_SHARE: f64 = 0.2;
const MIN_RING_PIXELS: usize = 10;
/// The share of the brightest pixels a tint is measured on.
const TINT_SHARE: f64 = 0.5;

/// RowColour's thresholds over PlateColorSettings' defaults.
struct Thresholds {
    white_saturation: f64,
    green_saturation: f64,
    green_hue_from: f64,
    green_hue_to: f64,
    red_hue_from: f64,
    red_hue_to: f64,
    blue_hue_from: f64,
    blue_hue_to: f64,
    blue_saturation: f64,
}

const THRESHOLDS: Thresholds = Thresholds {
    white_saturation: 0.15,
    green_saturation: 0.25,
    green_hue_from: 80.0,
    green_hue_to: 165.0,
    red_hue_from: 330.0,
    red_hue_to: 20.0,
    blue_hue_from: 195.0,
    blue_hue_to: 270.0,
    blue_saturation: 0.25,
};

/// PlateColors.Classify.
fn classify_hue(hue: f64, saturation: f64, p: &Thresholds) -> PlateColour {
    if saturation < p.white_saturation {
        return PlateColour::White;
    }
    if saturation >= p.green_saturation {
        if p.green_hue_from <= hue && hue < p.green_hue_to {
            return PlateColour::Green;
        }
        if hue >= p.red_hue_from || hue < p.red_hue_to {
            return PlateColour::Red;
        }
    }
    if p.blue_hue_from <= hue && hue < p.blue_hue_to && saturation >= p.blue_saturation {
        return PlateColour::Blue;
    }
    PlateColour::White
}

/// PlateColors.SameTint.
pub fn same_tint(a: (f64, f64, f64), b: (f64, f64, f64), tolerance: f64) -> bool {
    (a.0 - b.0).abs() <= tolerance
        && (a.1 - b.1).abs() <= tolerance
        && (a.2 - b.2).abs() <= tolerance
}

fn clip(image: &Image<u8>, b: IRect) -> IRect {
    let (x0, y0) = (b.x.max(0), b.y.max(0));
    let x1 = (image.width as i64).min(b.x + b.w);
    let y1 = (image.height as i64).min(b.y + b.h);
    IRect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0),
        h: (y1 - y0).max(0),
    }
}

/// The box's pixels as (B, G, R), row by row; None for an empty box or one
/// past the picture.
fn pixels(image: &Image<u8>, b: IRect) -> Option<Vec<[u8; 3]>> {
    if b.w <= 0
        || b.h <= 0
        || b.x < 0
        || b.y < 0
        || b.x + b.w > image.width as i64
        || b.y + b.h > image.height as i64
        || !matches!(image.channels, 3 | 4)
    {
        return None;
    }
    let cn = image.channels;
    let mut out = Vec::with_capacity((b.w * b.h) as usize);
    for y in b.y..b.y + b.h {
        let row = image.row(y as usize);
        for x in b.x..b.x + b.w {
            let p = x as usize * cn;
            out.push([row[p], row[p + 1], row[p + 2]]);
        }
    }
    Some(out)
}

fn largest(p: &[u8; 3]) -> usize {
    p[0].max(p[1]).max(p[2]) as usize
}

/// The value at a sorted position of a histogram.
fn at(hist: &[usize], index: usize) -> usize {
    let mut seen = 0;
    for (v, &n) in hist.iter().enumerate() {
        seen += n;
        if index < seen {
            return v;
        }
    }
    hist.len() - 1
}

fn median_twice(hist: &[usize], count: usize) -> usize {
    if count == 0 {
        0
    } else if count % 2 == 1 {
        2 * at(hist, count / 2)
    } else {
        at(hist, count / 2 - 1) + at(hist, count / 2)
    }
}

fn median(hist: &[usize], count: usize) -> f64 {
    median_twice(hist, count) as f64 / 2.0
}

/// RowColour.Tint: the median colour of the brighter half of the box's
/// pixels, each channel over the largest.
pub fn tint(image: &Image<u8>, b: IRect) -> Option<(f64, f64, f64)> {
    let px = pixels(image, clip(image, b))?;
    if px.is_empty() {
        return None;
    }
    let mut lg = [0usize; 256];
    for p in &px {
        lg[largest(p)] += 1;
    }
    let cut = at(
        &lg,
        (px.len() - 1).min((px.len() as f64 * (1.0 - TINT_SHARE)) as usize),
    );
    let (mut hb, mut hg, mut hr) = ([0usize; 256], [0usize; 256], [0usize; 256]);
    let mut count = 0;
    for p in &px {
        if largest(p) < cut {
            continue;
        }
        hb[p[0] as usize] += 1;
        hg[p[1] as usize] += 1;
        hr[p[2] as usize] += 1;
        count += 1;
    }
    let (b, g, r) = (median(&hb, count), median(&hg, count), median(&hr, count));
    let mx = b.max(g.max(r));
    if mx <= 0.0 {
        return None;
    }
    Some((b / mx, g / mx, r / mx))
}

/// RowColour.HueSaturation: hue in degrees, saturation 0-1.
pub fn hue_saturation(b: f64, g: f64, r: f64) -> (f64, f64) {
    let mx = r.max(g.max(b));
    let mn = r.min(g.min(b));
    let saturation = if mx == 0.0 { 0.0 } else { (mx - mn) / mx };
    let hue = if mx == mn {
        0.0
    } else if mx == r {
        ((60.0 * ((g - b) / (mx - mn))) % 360.0 + 360.0) % 360.0
    } else if mx == g {
        60.0 * ((b - r) / (mx - mn)) + 120.0
    } else {
        60.0 * ((r - g) / (mx - mn)) + 240.0
    };
    (hue, saturation)
}

/// RowColour.TextBgr: the text's colour - the median of the box's pixels
/// furthest from the ring's median colour.
fn text_bgr(image: &Image<u8>, b: IRect, line_height: f64) -> Option<(f64, f64, f64)> {
    let inner = clip(image, b);
    if inner.w <= 0 || inner.h <= 0 {
        return None;
    }
    let gap = 1.max((RING_GAP_LINES * line_height).round_ties_even() as i64);
    let reach = gap + 1.max((RING_LINES * line_height).round_ties_even() as i64);
    let outer = clip(
        image,
        IRect {
            x: inner.x - reach,
            y: inner.y - reach,
            w: inner.w + 2 * reach,
            h: inner.h + 2 * reach,
        },
    );
    let hole = clip(
        image,
        IRect {
            x: inner.x - gap,
            y: inner.y - gap,
            w: inner.w + 2 * gap,
            h: inner.h + 2 * gap,
        },
    );
    let around = pixels(image, outer)?;
    let px = pixels(image, inner)?;
    if px.is_empty() {
        return None;
    }
    let (mut hb, mut hg, mut hr) = ([0usize; 256], [0usize; 256], [0usize; 256]);
    let mut ring = 0;
    for y in 0..outer.h {
        for x in 0..outer.w {
            if hole.contains(outer.x + x, outer.y + y) {
                continue;
            }
            let p = around[(y * outer.w + x) as usize];
            hb[p[0] as usize] += 1;
            hg[p[1] as usize] += 1;
            hr[p[2] as usize] += 1;
            ring += 1;
        }
    }
    if ring < MIN_RING_PIXELS {
        return None;
    }
    let (b2, g2, r2) = (
        median_twice(&hb, ring) as i64,
        median_twice(&hg, ring) as i64,
        median_twice(&hr, ring) as i64,
    );
    let far = |p: &[u8; 3]| {
        ((2 * p[0] as i64 - b2).abs())
            .max((2 * p[1] as i64 - g2).abs())
            .max((2 * p[2] as i64 - r2).abs()) as usize
    };
    let mut hist = [0usize; 511];
    for p in &px {
        hist[far(p)] += 1;
    }
    let cut = at(
        &hist,
        (px.len() - 1).min((px.len() as f64 * (1.0 - TEXT_SHARE)) as usize),
    );
    let (mut hb, mut hg, mut hr) = ([0usize; 256], [0usize; 256], [0usize; 256]);
    let mut count = 0;
    for p in &px {
        if far(p) < cut {
            continue;
        }
        hb[p[0] as usize] += 1;
        hg[p[1] as usize] += 1;
        hr[p[2] as usize] += 1;
        count += 1;
    }
    Some((median(&hb, count), median(&hg, count), median(&hr, count)))
}

/// RowColour.Classify: green, red, or white for anything else.
pub fn classify(image: &Image<u8>, b: IRect, line_height: f64) -> Option<PlateColour> {
    let (b, g, r) = text_bgr(image, b, line_height)?;
    let (hue, saturation) = hue_saturation(b, g, r);
    Some(match classify_hue(hue, saturation, &THRESHOLDS) {
        c @ (PlateColour::Green | PlateColour::Red) => c,
        _ => PlateColour::White,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hues_as_iris_names_them() {
        let (h, s) = hue_saturation(40.0, 200.0, 60.0);
        assert_eq!(classify_hue(h, s, &THRESHOLDS), PlateColour::Green);
        let (h, s) = hue_saturation(50.0, 40.0, 230.0);
        assert_eq!(classify_hue(h, s, &THRESHOLDS), PlateColour::Red);
        let (h, s) = hue_saturation(220.0, 220.0, 225.0);
        assert_eq!(classify_hue(h, s, &THRESHOLDS), PlateColour::White);
    }

    #[test]
    fn red_text_on_grey_reads_red() {
        let mut img = Image::filled(60, 30, 3, 90u8);
        for y in 10..20 {
            for x in 10..50 {
                if (x / 2) % 2 == 0 {
                    img.set(x, y, 0, 40);
                    img.set(x, y, 1, 40);
                    img.set(x, y, 2, 230);
                }
            }
        }
        let b = IRect {
            x: 10,
            y: 10,
            w: 40,
            h: 10,
        };
        assert_eq!(classify(&img, b, 12.0), Some(PlateColour::Red));
        let t = tint(&img, b).unwrap();
        assert!(t.2 == 1.0 && t.0 < 0.5);
    }
}
