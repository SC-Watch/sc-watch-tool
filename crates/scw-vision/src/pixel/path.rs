//! IRIS 2.2's read of one plate (Core/Pipeline/PixelReadPath.cs): the finder
//! run again on a window around where the plate was found, the distance line
//! read and checked, then the name - its rows read lowest first, a wrapped
//! name's upper rows joined on while their tint matches - checked as a
//! handle (NameRules.cs) and its colour taken (RowColour.cs).

use super::colour::{self, IRect, PlateColour};
use super::finder::{FinderCandidate, FinderPass, FinderRow};
use super::reader::{PixelReader, line_unit};
use crate::Image;

/// Every letter a distance line uses (DistanceFormat.Alphabet).
pub const DISTANCE_ALPHABET: &str = "0123456789.kms[]/- ";

/// The letters of a handle (NameShape.NameAlphabet).
pub const NAME_ALPHABET: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-";

/// A box in fractional pixels (IRIS's PixelRect).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BoxF {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl BoxF {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        BoxF { x, y, w, h }
    }
}

/// The read path's tunables, PipelineSettings' defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct PathSettings {
    pub name_min_margin: f64,
    pub distance_min_margin: f64,
    pub window_width_lines: f64,
    pub window_above_lines: f64,
    pub window_below_lines: f64,
    pub match_centre_lines: f64,
    pub match_top_lines: f64,
    pub match_height_share: f64,
    pub min_name_length: usize,
    pub max_name_length: usize,
    pub stack_tint_tolerance: f64,
    /// The margin added around a plate's crop, at 1440 lines.
    pub read_margin_px: f64,
}

impl Default for PathSettings {
    fn default() -> Self {
        PathSettings {
            name_min_margin: 5.0,
            distance_min_margin: 5.0,
            window_width_lines: 27.0,
            window_above_lines: 7.5,
            window_below_lines: 3.0,
            match_centre_lines: 1.5,
            match_top_lines: 1.0,
            match_height_share: 0.4,
            min_name_length: 4,
            max_name_length: 64,
            stack_tint_tolerance: 0.10,
            read_margin_px: 8.0,
        }
    }
}

/// What reading a plate concluded (IRIS's ObservationClass).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadClass {
    Name,
    /// Not a name, and never will be (two words, a letter no handle has).
    Stop,
    /// Not readable this time.
    Unclear,
}

impl ReadClass {
    pub fn as_str(self) -> &'static str {
        match self {
            ReadClass::Name => "Name",
            ReadClass::Stop => "Stop",
            ReadClass::Unclear => "Unclear",
        }
    }
}

/// A plate read (IRIS's ReadResult).
#[derive(Clone, Debug, PartialEq)]
pub struct PlateRead {
    pub class: ReadClass,
    /// Why not a name; empty for a name.
    pub reason: &'static str,
    pub name: Option<String>,
    /// (letter index, probability of O) for each O or 0 in the name.
    pub o0: Vec<(usize, f64)>,
    /// The distance line's box.
    pub anchor: Option<BoxF>,
    /// The name's rows, top first, ending with the row just over the line.
    pub rows: Vec<BoxF>,
    pub colour: Option<PlateColour>,
    pub min_margin: f64,
    pub margins: Vec<f64>,
}

impl PlateRead {
    fn refused(class: ReadClass, reason: &'static str, anchor: Option<BoxF>) -> Self {
        PlateRead {
            class,
            reason,
            name: None,
            o0: Vec::new(),
            anchor,
            rows: Vec::new(),
            colour: None,
            min_margin: f64::NAN,
            margins: Vec::new(),
        }
    }
}

/// The distance line's check (PixelDistance).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DistanceCheck {
    pub ran: bool,
    pub pass: bool,
    pub text: Option<String>,
    pub margin: f64,
    pub format: bool,
}

impl DistanceCheck {
    /// The distance in km when the check passed: "1.2km" or "345.6m".
    pub fn km(&self) -> Option<f64> {
        if !self.pass {
            return None;
        }
        let text = self.text.as_deref()?;
        let part = &text[..distance_part_length(text)];
        if let Some(v) = part.strip_suffix("km") {
            v.parse::<f64>().ok()
        } else {
            part.strip_suffix('m')?
                .parse::<f64>()
                .ok()
                .map(|m| m / 1000.0)
        }
    }
}

/// What the read saw on the way (PixelReadTrace).
#[derive(Clone, Debug, PartialEq)]
pub struct ReadTrace {
    pub score: f64,
    pub rows: i64,
    pub finder_row: Option<BoxF>,
    pub text: Option<String>,
    pub margin: f64,
    pub distance: DistanceCheck,
}

impl Default for ReadTrace {
    fn default() -> Self {
        ReadTrace {
            score: f64::NAN,
            rows: -1,
            finder_row: None,
            text: None,
            margin: f64::NAN,
            distance: DistanceCheck::default(),
        }
    }
}

/// Refusal reasons, IRIS's words.
pub const NO_DISTANCE_LINE: &str = "nodist";
pub const NO_ROWS: &str = "nothing";
pub const MULTI_ROW: &str = "multirow";
pub const LOW_MARGIN: &str = "lowmargin";
pub const NO_READ: &str = "noread";
pub const MULTI_WORD: &str = "multiword";
pub const NO_PIXEL_DISTANCE: &str = "nopxdist";
pub const NO_FIT: &str = "nofit";

/// The window the finder looks at around a plate: (width, height).
pub fn window_size(window_height: usize, s: &PathSettings) -> (usize, usize) {
    let unit = line_unit(window_height);
    let even = |v: f64| 2.max(2 * (v / 2.0).round_ties_even() as i64) as usize;
    (
        even(s.window_width_lines * unit),
        even((s.window_above_lines + s.window_below_lines) * unit),
    )
}

/// RegionPlanner.CropAt with no name width: the part of the frame a plate
/// is read from. (x, y, w, h) in whole pixels.
pub fn crop_at(
    line: BoxF,
    margin: f64,
    window_width: usize,
    window_height: usize,
) -> Option<IRect> {
    // PipelineSettings: PatchMinWidthPx, CropHalfWidthPx, CropHalfWidthLines,
    // CropSlackPx, CropAboveLines, CropBelowLines.
    let scale = window_height as f64 / 1440.0;
    let lh = line.h;
    let cx = line.x + line.w.max(40.0 * scale) / 2.0;
    let half = (110.0 * scale + 3.0 * lh + 12.0 * scale + margin) as i64;
    let x0 = ((cx - half as f64) as i64).max(0);
    let x1 = (window_width as i64).min((cx + half as f64) as i64);
    let y0 = ((line.y - 7.0 * lh - margin) as i64).max(0);
    let y1 = (window_height as i64).min((line.y + lh + 2.0 * lh + margin) as i64);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some(IRect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// PixelReadPath.Cut: a `width` x `height` window at (left, top) of the
/// image, the image's edge repeated where the window passes it.
pub fn cut(image: &Image<u8>, left: i64, top: i64, width: usize, height: usize) -> Image<u8> {
    let (cols, rows) = (image.width as i64, image.height as i64);
    let (w, h) = (width as i64, height as i64);
    let x0 = left.clamp(0, cols - 1);
    let y0 = top.clamp(0, rows - 1);
    let x1 = (left + w).clamp(x0 + 1, cols).min(x0 + w);
    let y1 = (top + h).clamp(y0 + 1, rows).min(y0 + h);
    let pad_left = (x0 - left).clamp(0, w - (x1 - x0));
    let pad_top = (y0 - top).clamp(0, h - (y1 - y0));
    let cn = image.channels;
    let mut out = Image::new(width, height, cn);
    for y in 0..h {
        let sy = (y0 + (y - pad_top).clamp(0, y1 - y0 - 1)) as usize;
        let src = image.row(sy);
        let dst = out.row_mut(y as usize);
        for x in 0..w {
            let sx = (x0 + (x - pad_left).clamp(0, x1 - x0 - 1)) as usize;
            dst[x as usize * cn..(x as usize + 1) * cn]
                .copy_from_slice(&src[sx * cn..(sx + 1) * cn]);
        }
    }
    out
}

/// DistanceFormat.DistancePartLength: up to the first space, '(' or '['.
pub fn distance_part_length(text: &str) -> usize {
    text.find([' ', '(', '[']).unwrap_or(text.len())
}

/// DistanceFormat.IsDistancePart: `^\d{1,4}\.\d(k?m)$` before any speed.
pub fn is_distance_part(text: &str) -> bool {
    let part = &text.as_bytes()[..distance_part_length(text)];
    let digits = part.iter().take_while(|c| c.is_ascii_digit()).count();
    if !(1..=4).contains(&digits) {
        return false;
    }
    let rest = &part[digits..];
    matches!(rest, [b'.', d, b'k', b'm'] | [b'.', d, b'm'] if d.is_ascii_digit())
}

/// NameRules.Pixel: the shape a handle must have.
pub fn name_rules(text: &str, min: usize, max: usize) -> Option<(ReadClass, &'static str)> {
    if text.contains(' ') {
        return Some((ReadClass::Stop, "notoneword"));
    }
    if text.chars().any(|c| !NAME_ALPHABET.contains(c)) {
        return Some((ReadClass::Stop, "badchars"));
    }
    let n = text.chars().count();
    if n > max {
        return Some((ReadClass::Stop, "toolong"));
    }
    if n < min {
        return Some((ReadClass::Unclear, "short"));
    }
    if text.is_empty() || text.starts_with('-') || text.ends_with('-') {
        return Some((ReadClass::Unclear, "edgehyphen"));
    }
    None
}

/// Where a plate crop sits in the frame, and its pixels.
pub struct Crop<'a> {
    pub image: &'a Image<u8>,
    pub origin: IRect,
}

/// The read path: a finder for the plate windows and the row reader.
pub struct ReadPath {
    pub finder: FinderPass,
    pub reader: PixelReader,
    pub settings: PathSettings,
}

impl ReadPath {
    pub fn new(finder: FinderPass, reader: PixelReader) -> Self {
        ReadPath {
            finder,
            reader,
            settings: PathSettings::default(),
        }
    }

    /// PixelReadPath.Read: the plate whose distance line is `expected`.
    pub fn read(
        &mut self,
        crop: &Crop,
        expected: BoxF,
        line_height: f64,
        window_height: usize,
    ) -> (PlateRead, ReadTrace) {
        let s = self.settings.clone();
        let mut trace = ReadTrace::default();
        let image = crop.image;
        let (width, height) = window_size(window_height, &s);
        if image.is_empty() || !self.finder.fits(width, height, window_height) {
            return (PlateRead::refused(ReadClass::Unclear, NO_FIT, None), trace);
        }
        let unit = line_unit(window_height);
        let origin = crop.origin;
        let expected_centre = expected.x + expected.w / 2.0;
        let left =
            (expected_centre - origin.x as f64 - width as f64 / 2.0).round_ties_even() as i64;
        let top =
            (expected.y - origin.y as f64 - s.window_above_lines * unit).round_ties_even() as i64;
        let window = cut(image, left, top, width, height);
        let found = self.finder.run(&window, window_height);
        let (dx, dy) = ((left + origin.x) as f64, (top + origin.y) as f64);
        let Some(plate) = on_line(&found, dx, dy, expected, line_height, unit, &s) else {
            return (
                PlateRead::refused(ReadClass::Unclear, NO_DISTANCE_LINE, None),
                trace,
            );
        };
        trace.score = plate.score as f64;
        trace.rows = plate.rows as i64;
        let edges = plate.row_edges.clone().unwrap_or_default();
        if plate.rows < 1
            || edges.is_empty()
            || !(edges[0].right > edges[0].left)
            || !edges[0].cap.is_finite()
        {
            return (PlateRead::refused(ReadClass::Unclear, NO_ROWS, None), trace);
        }
        let lowest = edges[0];
        let finder_row = BoxF::new(
            lowest.left,
            lowest.cap,
            lowest.right - lowest.left + 1.0,
            unit,
        );
        let distance_right = if plate.dist_right.is_finite() && plate.dist_right > plate.x {
            plate.dist_right
        } else {
            plate.x + plate.w
        };
        trace.finder_row = Some(finder_row);
        let distance = self.distance_at(
            image,
            origin,
            BoxF::new(plate.x, plate.y, distance_right - plate.x, plate.h),
            unit,
        );
        trace.distance = distance.clone();
        if !distance.pass {
            return (
                PlateRead::refused(ReadClass::Unclear, NO_PIXEL_DISTANCE, None),
                trace,
            );
        }
        let anchor = Some(BoxF::new(plate.x, plate.y, plate.w, plate.h));
        let (ox, oy) = (origin.x as f64, origin.y as f64);
        let letters = self.reader.read_letters(
            image,
            lowest.left - ox,
            lowest.right - ox,
            lowest.cap - oy,
            unit,
        );
        let Some(letters) = letters.filter(|l| !l.text.is_empty()) else {
            return (
                PlateRead::refused(ReadClass::Unclear, NO_READ, anchor),
                trace,
            );
        };
        trace.text = Some(letters.text.clone());
        trace.margin = letters.min_margin();
        if !(letters.min_margin() >= s.name_min_margin) {
            return (
                PlateRead::refused(ReadClass::Unclear, LOW_MARGIN, anchor),
                trace,
            );
        }
        let mut upper: Vec<FinderRow> = Vec::new();
        if plate.rows > 1 {
            let name_tint = colour::tint(image, crop_box(&lowest, origin, unit));
            for k in 1..plate.rows {
                if k >= edges.len()
                    || !(edges[k].right > edges[k].left)
                    || !edges[k].cap.is_finite()
                {
                    return (
                        PlateRead::refused(ReadClass::Unclear, MULTI_ROW, anchor),
                        trace,
                    );
                }
                if let (Some(t), Some(rt)) = (
                    name_tint,
                    colour::tint(image, crop_box(&edges[k], origin, unit)),
                ) && !colour::same_tint(t, rt, s.stack_tint_tolerance)
                {
                    break;
                }
                upper.push(edges[k]);
            }
        }
        let mut text = letters.text.clone();
        let mut o0 = letters.o0.clone();
        let mut margins = letters.margins.clone();
        let mut rows = Vec::new();
        for edge in upper {
            let above = self.reader.read_letters(
                image,
                edge.left - ox,
                edge.right - ox,
                edge.cap - oy,
                unit,
            );
            let ok = above
                .as_ref()
                .filter(|a| !a.text.is_empty() && a.min_margin() >= s.name_min_margin);
            let Some(above) = ok else {
                let m = above.as_ref().map_or(f64::NAN, |a| a.min_margin());
                // Math.Min: NaN if either is.
                trace.margin = if trace.margin.is_nan() || m.is_nan() {
                    f64::NAN
                } else {
                    trace.margin.min(m)
                };
                return (
                    PlateRead::refused(ReadClass::Unclear, LOW_MARGIN, anchor),
                    trace,
                );
            };
            if above.text.contains(' ') {
                trace.text = Some(format!("{}/{}", above.text, text));
                return (
                    PlateRead::refused(ReadClass::Unclear, MULTI_WORD, anchor),
                    trace,
                );
            }
            let shift = above.text.chars().count();
            o0 = above
                .o0
                .iter()
                .copied()
                .chain(o0.iter().map(|&(i, p)| (i + shift, p)))
                .collect();
            margins.splice(0..0, above.margins.iter().copied());
            text = format!("{}{}", above.text, text);
            rows.insert(
                0,
                BoxF::new(edge.left, edge.cap, edge.right - edge.left + 1.0, unit),
            );
        }
        let least = margins.iter().copied().fold(f64::INFINITY, f64::min);
        trace.text = Some(text.clone());
        trace.margin = if margins.is_empty() { f64::NAN } else { least };
        if let Some((class, reason)) = name_rules(&text, s.min_name_length, s.max_name_length) {
            return (PlateRead::refused(class, reason, anchor), trace);
        }
        let colour = colour::classify(image, crop_box(&lowest, origin, unit), line_height)
            .unwrap_or(PlateColour::White);
        rows.push(finder_row);
        (
            PlateRead {
                class: ReadClass::Name,
                reason: "",
                name: Some(text),
                o0,
                anchor,
                rows,
                colour: Some(colour),
                min_margin: least,
                margins,
            },
            trace,
        )
    }

    /// PixelReadPath.DistanceAt: the distance line read and checked.
    pub fn distance_at(
        &self,
        image: &Image<u8>,
        origin: IRect,
        b: BoxF,
        unit: f64,
    ) -> DistanceCheck {
        let (ox, oy) = (origin.x as f64, origin.y as f64);
        let read = self
            .reader
            .read_letters(image, b.x - ox, b.x + b.w - 1.0 - ox, b.y - oy, unit);
        let read = match read {
            Some(r) if !r.text.is_empty() => r,
            other => {
                return DistanceCheck {
                    ran: true,
                    pass: false,
                    text: other.map(|r| r.text),
                    margin: f64::NAN,
                    format: false,
                };
            }
        };
        let length = distance_part_length(&read.text);
        let format = is_distance_part(&read.text);
        let margin = if length == 0 || read.margins.len() < length {
            f64::NAN
        } else {
            read.margins[..length]
                .iter()
                .copied()
                .fold(f64::INFINITY, f64::min)
        };
        DistanceCheck {
            ran: true,
            pass: format && margin >= self.settings.distance_min_margin,
            text: Some(read.text),
            margin,
            format,
        }
    }
}

/// PixelReadPath.CropBox: a row's box in the crop, whole pixels.
fn crop_box(row: &FinderRow, origin: IRect, unit: f64) -> IRect {
    let r = |v: f64| v.round_ties_even() as i64;
    IRect {
        x: r(row.left - origin.x as f64),
        y: r(row.cap - origin.y as f64),
        w: r(row.right - row.left + 1.0),
        h: 1.max(r(unit)),
    }
}

/// PixelReadPath.OnLine: of the window's plates, the one nearest the
/// expected line - within reach of its left or centre, its top, and its
/// height.
fn on_line(
    found: &[FinderCandidate],
    dx: f64,
    dy: f64,
    expected: BoxF,
    line_height: f64,
    unit: f64,
    s: &PathSettings,
) -> Option<FinderCandidate> {
    let expected_centre = expected.x + expected.w / 2.0;
    let mut taken = None;
    let mut best = f64::INFINITY;
    for raw in found {
        let c = raw.offset(dx, dy);
        let off = (c.x - expected.x)
            .abs()
            .min((c.x + c.w / 2.0 - expected_centre).abs());
        let rise = (c.y - expected.y).abs();
        if off > s.match_centre_lines * unit
            || rise > s.match_top_lines * unit
            || (c.h - line_height).abs() > s.match_height_share * line_height
        {
            continue;
        }
        if off + rise < best {
            best = off + rise;
            taken = Some(c);
        }
    }
    taken
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_formats() {
        for good in ["1.2km", "345.6m", "1234.5m", "0.4km [12m/s]", "12.0m (x)"] {
            assert!(is_distance_part(good), "{good}");
        }
        for bad in [
            "12345.6m", ".5m", "1.2", "1.2kmm", "1.23km", "1,2km", "", " 1.2m",
        ] {
            assert!(!is_distance_part(bad), "{bad}");
        }
        let d = DistanceCheck {
            ran: true,
            pass: true,
            text: Some("345.6m [-3m/s]".into()),
            margin: 9.0,
            format: true,
        };
        assert_eq!(d.km(), Some(0.3456));
    }

    #[test]
    fn handle_shapes() {
        assert_eq!(
            name_rules("AB CD", 4, 64),
            Some((ReadClass::Stop, "notoneword"))
        );
        assert_eq!(
            name_rules("ABC.D", 4, 64),
            Some((ReadClass::Stop, "badchars"))
        );
        assert_eq!(
            name_rules("ABC", 4, 64),
            Some((ReadClass::Unclear, "short"))
        );
        assert_eq!(
            name_rules("-ABCD", 4, 64),
            Some((ReadClass::Unclear, "edgehyphen"))
        );
        assert_eq!(name_rules("AB_C-D", 4, 64), None);
    }

    #[test]
    fn the_window_repeats_the_edge() {
        let mut img = Image::new(4, 3, 1);
        for (i, v) in img.data.iter_mut().enumerate() {
            *v = i as u8;
        }
        let w = cut(&img, -2, -1, 5, 3);
        assert_eq!(w.row(0), &[0, 0, 0, 1, 2]);
        assert_eq!(w.row(1), &[0, 0, 0, 1, 2]);
        assert_eq!(w.row(2), &[4, 4, 4, 5, 6]);
        let w = cut(&img, 3, 2, 3, 2);
        assert_eq!(w.row(0), &[11, 11, 11]);
        assert_eq!(w.row(1), &[11, 11, 11]);
    }

    #[test]
    fn windows_at_1440() {
        assert_eq!(window_size(1440, &PathSettings::default()), (324, 126));
        assert_eq!(window_size(1080, &PathSettings::default()), (244, 94));
    }
}
