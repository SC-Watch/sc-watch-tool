//! The lock (MiningState), the label's value as reads come in
//! (MiningLabelState) and its colours (LabelColours).

use super::corners::BoxCorners;
use super::reader::{SignalRead, SignalState};
use super::{Bgr, MiningSettings, MiningTable, PixelRect};

/// The lock: what was found, what the label shows, and where the box is
/// drawn (IRIS's `MiningState`).
#[derive(Clone, Debug, PartialEq)]
pub struct MiningState {
    pub locked_ms: f64,
    pub corners: BoxCorners,
    pub signal_box: PixelRect,
    pub digit_height: f64,
    pub text_colour: Bgr,
    pub back_colour: Bgr,
    pub value: Option<i32>,
    pub label: Option<String>,
    /// When the corners were seen (ms), how fast the label's place moves
    /// (px per ms) and where it is.
    pub corners_ms: f64,
    pub velocity_x: f64,
    pub velocity_y: f64,
    pub place_x: f64,
    pub place_y: f64,
}

impl MiningState {
    /// MiningState.FromLock: the first read's box, value and label.
    pub fn from_lock(read: &SignalRead, frame_ms: f64, table: &MiningTable) -> Self {
        let label = read.value.and_then(|v| table.lookup(v).map(str::to_string));
        let back = LabelColours::readable(
            read.text_colour,
            read.back_colour,
            MiningSettings::default().min_contrast,
        );
        MiningState {
            locked_ms: frame_ms,
            corners: read.corners,
            signal_box: read.signal_box,
            digit_height: read.digit_height,
            text_colour: read.text_colour,
            back_colour: back,
            value: if label.is_some() { read.value } else { None },
            label,
            corners_ms: frame_ms,
            velocity_x: 0.0,
            velocity_y: 0.0,
            place_x: f64::NAN,
            place_y: f64::NAN,
        }
    }

    /// IndexModel.MiningBoxAt: the box at `now_ms`, moved to the label's
    /// place and led on by its speed (at most LabelLeadMaxMs ahead and
    /// LabelLeadMaxLines digit heights).
    pub fn box_at(&self, now_ms: f64, s: &MiningSettings) -> BoxCorners {
        let smoothed = self.corners.centre();
        if !self.place_x.is_finite() || !self.place_y.is_finite() || !self.corners_ms.is_finite() {
            return self.corners;
        }
        let ahead = super::clamp(now_ms - self.corners_ms, 0.0, s.label_lead_max_ms);
        let (mut lx, mut ly) = (self.velocity_x * ahead, self.velocity_y * ahead);
        let cap = s.label_lead_max_lines * self.digit_height.max(1.0);
        let length = (lx * lx + ly * ly).sqrt();
        if length > cap {
            lx *= cap / length;
            ly *= cap / length;
        }
        let dx = self.place_x + lx - smoothed.x;
        let dy = self.place_y + ly - smoothed.y;
        if !dx.is_finite() || !dy.is_finite() || (dx == 0.0 && dy == 0.0) {
            self.corners
        } else {
            self.corners.offset(dx, dy)
        }
    }
}

/// MiningLabelState: the value shown, changed only by reads sure enough,
/// cleared when the number goes, ended when the box goes.
#[derive(Clone, Debug)]
pub struct MiningLabelState {
    settings: MiningSettings,
    last_seen_ms: f64,
    last_value_ms: f64,
    pending: Option<i32>,
    pending_count: u32,
    pub value: Option<i32>,
    pub label: Option<String>,
    pub ended: bool,
}

impl MiningLabelState {
    pub fn new(
        settings: &MiningSettings,
        locked_ms: f64,
        value: Option<i32>,
        label: Option<String>,
    ) -> Self {
        Self {
            settings: settings.clone(),
            last_seen_ms: locked_ms,
            last_value_ms: locked_ms,
            pending: None,
            pending_count: 0,
            value,
            label,
            ended: false,
        }
    }

    /// MiningLabelState.Apply: true when what the label shows changed.
    pub fn apply(&mut self, read: &SignalRead, frame_ms: f64, table: &MiningTable) -> bool {
        if self.ended {
            return false;
        }
        let mut changed = false;
        match (read.state, read.value) {
            (SignalState::Signal, Some(value)) => {
                self.last_seen_ms = self.last_seen_ms.max(frame_ms);
                if Some(value) == self.value {
                    self.last_value_ms = self.last_value_ms.max(frame_ms);
                    self.pending = None;
                } else {
                    let label = table.lookup(value);
                    let needed = if label.is_some() {
                        1
                    } else if self.value.is_some() {
                        self.settings.change_reads
                    } else {
                        self.settings.off_table_reads
                    };
                    if self.pending == Some(value) {
                        self.pending_count += 1;
                    } else {
                        self.pending = Some(value);
                        self.pending_count = 1;
                    }
                    if self.pending_count >= needed {
                        self.pending = None;
                        self.last_value_ms = frame_ms;
                        let label = label
                            .map(str::to_string)
                            .or_else(|| table.above_limit_label(value).map(str::to_string));
                        changed = self.show(Some(value), label);
                    }
                }
            }
            (SignalState::Unreadable, _) => {
                self.last_seen_ms = self.last_seen_ms.max(frame_ms);
            }
            _ => {
                self.pending = None;
                if frame_ms - self.last_seen_ms >= self.settings.hold_ms {
                    self.ended = true;
                    self.value = None;
                    self.label = None;
                    return true;
                }
            }
        }
        if self.value.is_some() && frame_ms - self.last_value_ms >= self.settings.hold_ms {
            changed |= self.show(None, None);
        }
        changed
    }

    fn show(&mut self, value: Option<i32>, label: Option<String>) -> bool {
        let changed = value != self.value || label != self.label;
        self.value = value;
        self.label = label;
        changed
    }
}

/// LabelColours: the HUD's colours, blended over reads and published at
/// most every ColourUpdateMs, the background darkened until the text reads
/// on it.
#[derive(Clone, Debug)]
pub struct LabelColours {
    settings: MiningSettings,
    t: [f64; 3],
    b: [f64; 3],
    published_ms: f64,
    pub text: Bgr,
    pub back: Bgr,
}

impl LabelColours {
    pub fn new(settings: &MiningSettings, text: Bgr, back: Bgr) -> Self {
        Self {
            settings: settings.clone(),
            t: [text.b as f64, text.g as f64, text.r as f64],
            b: [back.b as f64, back.g as f64, back.r as f64],
            published_ms: f64::NEG_INFINITY,
            text,
            back,
        }
    }

    /// LabelColours.Add: true when the colours shown changed.
    pub fn add(&mut self, text: Bgr, back: Bgr, now_ms: f64) -> bool {
        let a = self.settings.colour_blend;
        let tv = [text.b, text.g, text.r];
        let bv = [back.b, back.g, back.r];
        for k in 0..3 {
            self.t[k] += a * (tv[k] as f64 - self.t[k]);
        }
        for k in 0..3 {
            self.b[k] += a * (bv[k] as f64 - self.b[k]);
        }
        if now_ms - self.published_ms < self.settings.colour_update_ms {
            return false;
        }
        let new_text = Bgr::new(byte(self.t[0]), byte(self.t[1]), byte(self.t[2]));
        let new_back = Self::readable(
            new_text,
            Bgr::new(byte(self.b[0]), byte(self.b[1]), byte(self.b[2])),
            self.settings.min_contrast,
        );
        if colour_distance(new_text, self.text) < self.settings.colour_step
            && colour_distance(new_back, self.back) < self.settings.colour_step
        {
            return false;
        }
        self.text = new_text;
        self.back = new_back;
        self.published_ms = now_ms;
        true
    }

    /// LabelColours.Readable: `back` darkened a fifth at a time (at most 20
    /// times) until the text's contrast with it reaches `min_ratio`.
    pub fn readable(text: Bgr, mut back: Bgr, min_ratio: f64) -> Bgr {
        let lt = luminance(text);
        for _ in 0..20 {
            let lb = luminance(back);
            if (lt.max(lb) + 0.05) / (lt.min(lb) + 0.05) >= min_ratio {
                return back;
            }
            back = Bgr::new(
                (back.b as f64 * 0.8) as u8,
                (back.g as f64 * 0.8) as u8,
                (back.r as f64 * 0.8) as u8,
            );
        }
        back
    }
}

fn luminance(c: Bgr) -> f64 {
    let lin = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

fn colour_distance(a: Bgr, b: Bgr) -> i32 {
    let d = |x: u8, y: u8| (x as i32 - y as i32).abs();
    d(a.b, b.b).max(d(a.g, b.g).max(d(a.r, b.r)))
}

fn byte(v: f64) -> u8 {
    super::clamp(v.round_ties_even(), 0.0, 255.0) as u8
}
