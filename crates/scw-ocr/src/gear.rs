//! What the mining HUD says is fitted: the laser of the seat the player is
//! in, and its modules.
//!
//!   MINING MODULES
//!   FOCUS III MODULE
//!   PASSIVE
//!   Laser Power (-5%)
//!   Optimal Charge Window (+40%)
//!   ...
//!   PITMAN MINING LASER
//!
//! Each is a line of its own that ends in LASER or MODULE, on the left of the
//! HUD and somewhere else in each ship. Where the seat has no laser of its
//! own to show, as the pilot's of a MOLE, the line is only "MINING LASER",
//! and there are no modules under theirs. What a module changes is read too:
//! a stroke of a "III" is easily missed, and the numbers tell which it is.

use scw_vision::{Image, Rect};

use crate::panel::{Look, PanelReader, Span};
use crate::{Quad, crop};

/// The laser and the modules by the names the HUD has for them, without the
/// words they all end in: "PITMAN", "FOCUS III". A letter or two may be read
/// wrong ("FDCUS AII"): whoever knows all the names can tell which it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gear {
    /// Empty where the HUD has only a stand-in.
    pub laser: String,
    pub modules: Vec<Module>,
}

/// A module, and what the HUD says it changes, in percent, where that was
/// read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    pub name: String,
    /// "Laser Power (-5%)".
    pub power: Option<f64>,
    /// "Optimal Charge Window (+40%)".
    pub window: Option<f64>,
}

impl Gear {
    /// What two reads of the same lines say together, None when they say
    /// different things. A letter or two may be read otherwise. A stroke of
    /// a "III", a number or a whole module may be missed in one of them, but
    /// none is ever made up, so the read with more of it is right.
    pub fn joined(&self, other: &Gear) -> Option<Gear> {
        let (more, less) = if self.modules.len() < other.modules.len() {
            (other, self)
        } else {
            (self, other)
        };
        let laser = same_name(&more.laser, &less.laser)?;
        let mut left = less.modules.iter().peekable();
        let modules = more
            .modules
            .iter()
            .map(|m| {
                let both = left.peek().and_then(|l| m.joined(l));
                if both.is_some() {
                    left.next();
                }
                both.unwrap_or_else(|| m.clone())
            })
            .collect();
        left.next().is_none().then_some(Gear { laser, modules })
    }
}

impl Module {
    fn joined(&self, other: &Module) -> Option<Module> {
        let one = |a: Option<f64>, b: Option<f64>| match (a, b) {
            (Some(a), Some(b)) => (a == b).then_some(Some(a)),
            _ => Some(a.or(b)),
        };
        Some(Module {
            name: same_name(&self.name, &other.name)?,
            power: one(self.power, other.power)?,
            window: one(self.window, other.window)?,
        })
    }
}

/// Two reads of one name: the one with more strokes, else the first.
fn same_name(a: &str, b: &str) -> Option<String> {
    let near = |a: &str, b: &str| {
        let wrong = a.chars().zip(b.chars()).filter(|(a, b)| a != b).count();
        a.len() == b.len() && wrong <= 2
    };
    let one_stroke = |text: &str| text.replace("III", "I").replace("II", "I");
    let (x, y) = (plain(a), plain(b));
    (near(&x, &y) || near(&one_stroke(&x), &one_stroke(&y)))
        .then(|| if y.len() > x.len() { b } else { a }.to_string())
}

/// The lines read, and where in the image they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Fitted {
    pub gear: Gear,
    pub at: Rect,
}

/// How far to the left of its last word a line may begin, in its own heights:
/// the longest is "HOFSTEDE-S1 MINING LASER".
const LONGEST: f64 = 17.0;

/// Between two words of a line, in heights, at most.
const GAP: f64 = 1.3;

/// How much of a box's end is read to tell what its line is, in heights.
const LAST_WORD: f64 = 6.0;

/// Lines read closely at most. A laser has three modules at most.
const MOST: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Laser,
    Module,
}

impl PanelReader {
    /// The laser and its modules, in a part of a screen that is `lines` tall.
    /// None where no line says MINING LASER.
    pub fn gear(
        &self,
        img: &Image<u8>,
        lines: usize,
        look: Look,
    ) -> Result<Option<Fitted>, String> {
        let one = lines as f64 / 1440.0;
        let all = self.spans(img, lines, look)?;
        let mut spans = all.clone();
        // The HUD's lines are 22 pixels tall on a screen of 1440.
        spans
            .retain(|s| (12.0 * one..36.0 * one).contains(&s.height) && s.width() > 2.2 * s.height);
        let ends: Vec<_> = spans
            .iter()
            .map(|s| {
                crop(
                    img,
                    &Line::new(s).piece(LAST_WORD.min(s.width() / s.height), 0.0, 0.5),
                )
            })
            .collect();
        let said = self.ocr.recognize(&ends)?;
        let mut ends: Vec<(Kind, Span)> = spans
            .into_iter()
            .zip(&said)
            .filter_map(|(s, (text, _))| Some((kind(text)?, s)))
            .collect();
        ends.sort_by(|a, b| a.1.left.1.total_cmp(&b.1.left.1));
        ends.truncate(MOST);

        let mut gear = Gear::default();
        let mut titled = false;
        let mut corners = Vec::new();
        for (kind, end) in ends {
            let (quad, text) = self.line(img, lines, &end)?;
            match (kind, name(&text, kind)) {
                (Kind::Laser, Some(name)) => {
                    titled = true;
                    if !name.is_empty() {
                        gear.laser = name;
                    }
                }
                (Kind::Module, Some(name)) if !name.is_empty() => {
                    let (power, window) = self.changes(img, &quad, &all)?;
                    gear.modules.push(Module {
                        name,
                        power,
                        window,
                    });
                }
                _ => continue,
            }
            corners.extend(quad);
        }
        Ok(titled.then(|| Fitted {
            gear,
            at: round(&corners, img),
        }))
    }

    /// What the small lines under a module's name say it changes.
    fn changes(
        &self,
        img: &Image<u8>,
        name: &Quad,
        spans: &[Span],
    ) -> Result<(Option<f64>, Option<f64>), String> {
        let name = Span::new(*name);
        // The name's own height: its piece of the image has room around it.
        let tall = name.height / 1.24;
        let under: Vec<_> = spans
            .iter()
            .filter(|s| {
                let right = (s.left.0 - name.left.0) / tall;
                let down = (s.left.1 - name.left.1) / tall;
                (-1.5..3.0).contains(&right) && (1.4..4.0).contains(&down) && s.height < tall
            })
            .map(|s| crop(img, &s.quad))
            .collect();
        let mut of = (None, None);
        for (text, _) in self.ocr.recognize(&under)? {
            match change(&text) {
                Some((Change::Power, n)) => of.0 = Some(n),
                Some((Change::Window, n)) => of.1 = Some(n),
                None => {}
            }
        }
        Ok(of)
    }

    /// The whole line that ends in the box `end`: where it is, and what it
    /// says.
    fn line(&self, img: &Image<u8>, lines: usize, end: &Span) -> Result<(Quad, String), String> {
        let line = Line::new(end);
        // Its words, from the last one back to where a gap is too wide.
        const HALF: f64 = 0.9;
        let strip = crop(img, &line.piece(LONGEST, -0.4, HALF));
        let (tall, middle) = (line.tall, HALF * line.tall);
        let mut words = self.spans(&strip, lines, Look::Close)?;
        words.retain(|s| (s.left.1 - middle).abs() < 0.6 * tall && s.height > 0.4 * tall);
        words.sort_by(|a, b| b.right.0.total_cmp(&a.right.0));
        let mut start = LONGEST * tall - end.width();
        for word in words {
            if word.right.0 < start - GAP * tall {
                break;
            }
            start = start.min(word.left.0);
        }
        let quad = line.piece(LONGEST - start / tall + 0.25, -0.25, 0.62);
        let read = self.ocr.recognize(&[crop(img, &quad)])?;
        let text = read.into_iter().next().map_or(String::new(), |r| r.0);
        Ok((quad, text))
    }
}

/// A line of text, measured from its end back, in its own heights.
struct Line {
    end: (f64, f64),
    along: (f64, f64),
    tall: f64,
}

impl Line {
    fn new(s: &Span) -> Self {
        let wide = s.width().max(1.0);
        Self {
            end: s.right,
            along: ((s.right.0 - s.left.0) / wide, (s.right.1 - s.left.1) / wide),
            tall: s.height,
        }
    }

    /// The part between two distances from the end, `half` a line up and down.
    fn piece(&self, from: f64, to: f64, half: f64) -> Quad {
        let at = |back: f64, down: f64| {
            let (back, down) = (back * self.tall, down * self.tall);
            [
                (self.end.0 - self.along.0 * back - self.along.1 * down) as f32,
                (self.end.1 - self.along.1 * back + self.along.0 * down) as f32,
            ]
        };
        [at(from, -half), at(to, -half), at(to, half), at(from, half)]
    }
}

/// The least part of an image with all the corners in it.
fn round(corners: &[[f32; 2]], img: &Image<u8>) -> Rect {
    let (mut least, mut most) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for corner in corners {
        for k in 0..2 {
            least[k] = least[k].min(corner[k]);
            most[k] = most[k].max(corner[k]);
        }
    }
    let size = [img.width as f32, img.height as f32];
    let from = [0, 1].map(|k| least[k].clamp(0.0, size[k]).floor() as i32);
    let to = [0, 1].map(|k| most[k].clamp(0.0, size[k]).ceil() as i32);
    Rect::new(from[0], from[1], to[0] - from[0], to[1] - from[1])
}

/// The capitals and digits of a text, without its gaps.
fn plain(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Change {
    Power,
    Window,
}

/// "Laser Power (-5%)": the number between the brackets, with its sign. A
/// line without one, or with something else in it, says nothing.
fn change(text: &str) -> Option<(Change, f64)> {
    let (word, rest) = text.rsplit_once('(')?;
    let number = rest
        .trim_end_matches([')', '.', ',', ' '])
        .strip_suffix('%')?;
    let signed = number.starts_with(['+', '-']);
    let number: f64 = number.trim().parse().ok().filter(|_| signed)?;
    let word = plain(word);
    let ends = |end: &str| wrong(&word, end).is_some_and(|n| n <= 1);
    if ends("POWER") {
        Some((Change::Power, number))
    } else if ends("WINDOW") {
        Some((Change::Window, number))
    } else {
        None
    }
}

/// How many of the last letters of `text` are not those of `end`; None where
/// it is shorter.
fn wrong(text: &str, end: &str) -> Option<usize> {
    let last = &text[text.len().checked_sub(end.len())?..];
    Some(
        last.chars()
            .zip(end.chars())
            .filter(|(a, b)| a != b)
            .count(),
    )
}

/// Whether a box is the end of a line that names a laser or a module.
fn kind(text: &str) -> Option<Kind> {
    let text = plain(text);
    let is = |end: &str, most: usize| wrong(&text, end).is_some_and(|n| n <= most);
    if is("LASER", 1) {
        Some(Kind::Laser)
    } else if is("MODULE", 2) {
        Some(Kind::Module)
    } else {
        None
    }
}

/// What the line names, without the words they all end in. None for another
/// line that ends in nearly the same: chat is on the HUD too.
fn name(text: &str, kind: Kind) -> Option<String> {
    let end = match kind {
        Kind::Laser => "MININGLASER",
        Kind::Module => "MODULE",
    };
    let small = text.chars().filter(char::is_ascii_lowercase).count();
    if wrong(&plain(text), end)? > 2 || 3 * small > 2 * text.len() {
        return None;
    }
    // Back over the end's letters, whatever is between them.
    let mut left = end.len();
    let mut cut = text.len();
    for (i, c) in text.char_indices().rev() {
        if left == 0 {
            break;
        }
        if c.is_ascii_alphanumeric() {
            left -= 1;
            cut = i;
        }
    }
    let kept = |c: char| {
        if c.is_ascii_alphanumeric() || c == '-' {
            c.to_ascii_uppercase()
        } else {
            ' '
        }
    };
    let name: String = text[..cut].chars().map(kept).collect();
    let mut words: Vec<&str> = name.split_whitespace().collect();
    // The sign before a module's name, read as a letter.
    if words.len() > 1 && words[0].len() == 1 {
        words.remove(0);
    }
    // The title over the modules, its last letter missed.
    if kind == Kind::Module && words == ["MINING"] {
        return None;
    }
    Some(words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ocr;

    fn module(name: &str, power: Option<f64>) -> Module {
        Module {
            name: name.into(),
            power,
            window: None,
        }
    }

    #[test]
    fn a_small_line_says_what_a_module_changes() {
        for (text, is) in [
            ("Laser Power (-5%)", Some((Change::Power, -5.0))),
            ("LaserPower(+25%)", Some((Change::Power, 25.0))),
            ("Laser Power (+25%),", Some((Change::Power, 25.0))),
            ("LaserPowor(-5%)", Some((Change::Power, -5.0))),
            ("Optimal Charge Window (+40%)", Some((Change::Window, 40.0))),
            ("Laser Power (5%)", None),
            ("Laser Power (-S%)", None),
            ("Laser Power (-5)", None),
            ("Extraction Laser (+5%)", None),
            ("PASSIVE", None),
            ("", None),
        ] {
            assert_eq!(change(text), is, "{text}");
        }
    }

    #[test]
    fn a_line_is_told_by_its_end() {
        for text in [
            "PITMAN MINING LASER",
            "LASER",
            "MININGLASER",
            "MINING:LA5ER",
        ] {
            assert!(kind(text) == Some(Kind::Laser), "{text}");
        }
        for text in ["MODULE", "S RIEGER-C3 MODULE", "FOCUS.III NODULE", "MObULE"] {
            assert!(kind(text) == Some(Kind::Module), "{text}");
        }
        for text in [
            "MINING MODULES",
            "LASER RANGE",
            "LASER POWER",
            "Head",
            "",
            "LA",
        ] {
            assert!(kind(text).is_none(), "{text}");
        }
    }

    #[test]
    fn the_name_is_what_is_before_it() {
        for (text, is) in [
            ("PITMAN MINING LASER", "PITMAN"),
            (" PITHAN NININGLASER", "PITHAN"),
            ("HOFSTEDE-S1 MINING LASER", "HOFSTEDE-S1"),
            (" MINING LASER", ""),
            ("MINING.LASER", ""),
        ] {
            assert_eq!(name(text, Kind::Laser).as_deref(), Some(is), "{text}");
        }
        for (text, is) in [
            ("FOCUS. III MeDULE", "FOCUS III"),
            ("S RIEGER-C3 MODULE", "RIEGER-C3"),
            (" RIeger-c3 MoDule", "RIEGER-C3"),
            ("XTR-XL MODULE", "XTR-XL"),
            ("MODULE", ""),
        ] {
            assert_eq!(name(text, Kind::Module).as_deref(), Some(is), "{text}");
        }
        for text in [
            " am waiting for the minelayer!",
            "selling a pitman mining laser",
            "FIRE LASER",
            "LASER",
            "",
        ] {
            assert_eq!(name(text, Kind::Laser), None, "{text}");
        }
        assert_eq!(name("MINING MODULE", Kind::Module), None);
    }

    #[test]
    fn two_reads_say_more_than_one() {
        let gear = |laser: &str, modules: &[&str]| Gear {
            laser: laser.into(),
            modules: modules.iter().map(|m| module(m, None)).collect(),
        };
        let one = gear("PITMAN", &["FOCUS III", "RIEGER-C3"]);
        let near = gear("PITHAN", &["FDCUS AII", "RTEGER-C3"]);
        assert_eq!(one.joined(&near).as_ref(), Some(&one), "a letter or two");
        assert_eq!(
            gear("HELIX I", &["FOCUS II"]).joined(&gear("HELIX II", &["FOCUS III"])),
            Some(gear("HELIX II", &["FOCUS III"])),
            "a stroke"
        );
        for other in [
            gear("PITMAN", &["TORRENT III", "RIEGER-C3"]),
            gear("PITMAN", &["VAUX"]),
            gear("", &[]),
        ] {
            assert_eq!(one.joined(&other), None);
            assert_eq!(other.joined(&one), None);
        }
        assert_eq!(
            gear("", &[]).joined(&Gear::default()),
            Some(Gear::default())
        );

        // A module that one of them missed, wherever it is.
        let three = gear("HELIX II", &["RIEGER-C3", "RIEGER-C3", "FOCUS III"]);
        for less in [
            &["RIEGER-C3", "FOCUS III"][..],
            &["RIEGER-C3", "RIEGER-C3"],
            &["FOCUS III"],
            &[],
        ] {
            let less = gear("HELIX II", less);
            assert_eq!(less.joined(&three).as_ref(), Some(&three));
            assert_eq!(three.joined(&less).as_ref(), Some(&three));
        }
        assert_eq!(
            three.joined(&gear("HELIX II", &["FOCUS III", "RIEGER-C3"])),
            None,
            "another order"
        );

        // The number tells whether it is another module, once it was read.
        let mut a = one.clone();
        a.modules[0].power = Some(-5.0);
        let mut b = one.clone();
        b.modules[0].window = Some(37.0);
        let both = a.joined(&b).expect("the same");
        assert_eq!(
            (both.modules[0].power, both.modules[0].window),
            (Some(-5.0), Some(37.0))
        );
        b.modules[0].power = Some(-10.0);
        assert_eq!(a.joined(&b), None);
    }

    #[test]
    fn a_line_is_measured_from_its_end() {
        // A line that falls by a tenth.
        let line = Line {
            end: (300.0, 60.0),
            along: (1.0, 0.1),
            tall: 20.0,
        };
        let quad = line.piece(5.0, 0.0, 0.5);
        assert_eq!(
            quad,
            [[201.0, 40.0], [301.0, 50.0], [299.0, 70.0], [199.0, 60.0]]
        );
        let img = Image::new(300, 65, 3);
        assert_eq!(round(&quad, &img), Rect::new(199, 40, 101, 25));
    }

    #[test]
    fn a_picture_without_the_lines_has_none() {
        let reader = PanelReader::new(Ocr::embedded().expect("the models").with_threads(2));
        for look in [Look::Close, Look::Quick] {
            assert_eq!(reader.gear(&Image::new(300, 200, 3), 1440, look), Ok(None));
            assert_eq!(reader.gear(&Image::new(8, 8, 3), 1440, look), Ok(None));
        }
    }
}
