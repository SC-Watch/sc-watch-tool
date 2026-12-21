//! IRIS 2.4's mining signal reader (Core/Mining of github.com/Niteb1rd/IRIS,
//! GPL-3.0, at v2.4.0): the scanner's symbols found by a network
//! (finder-MS1: the map pin before a signal's number and the EM, IR and CS
//! badges, whether a number follows the pin and where it ends), the number
//! cut out along the HUD's row and read by a second network (reader-MN1:
//! digits, commas and the symbols), and the label kept under the signal as
//! the player's head turns.
//!
//! It takes the place of the digit-template reader of IRIS 2.1 and 2.2
//! ([`crate::mining`], whose table and shared types it keeps). Held to
//! IRIS's own C# by tests/signal_golden.rs.
//!
//! - [`finder`]: the symbol finder, on the 2.2 finder's 8-bit network code.
//! - [`net`]: the number reader's file and 8-bit network.
//! - [`crop`]: where the number is cut from (NumberCrop, NumberEnd) and
//!   the box the label covers (PinBox).
//! - [`boxread`]: the number read, and the HUD's colours.
//! - [`reader`]: searching a screen area, or tracking a locked signal.
//! - [`state`]: the label's value, its colours, the freeze, the lock.
//! - [`pose`], [`place`], [`ink`]: where the box is drawn from frame to
//!   frame - steadied, sized, led and nudged onto the digits' ink.
//! - [`warp`]: the label's picture warped under the box, as IRIS draws it.
//! - [`tracker`]: all of it fed one capture at a time (ScanWorker's search
//!   and MiningWorker).
//!
//! Comparisons are written as IRIS writes them, NaN failing them.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod boxread;
pub mod corners;
pub mod crop;
pub mod finder;
pub mod ink;
pub mod net;
pub mod place;
pub mod pose;
pub mod reader;
pub mod state;
pub mod tracker;
pub mod warp;

pub use crate::mining::table::MiningTable;
pub use crate::mining::{Bgr, PixelRect};
pub use corners::{BoxCorners, Point2d};
pub use finder::{MiningCandidate, MiningFinder, MiningModels, MiningPin, SignalKind};
pub use reader::{MiningSearch, MiningSignalReader, SignalRead, SignalState};
pub use state::MiningState;
pub use tracker::{MiningLabel, MiningTracker};

/// IRIS's shipped mining models, as it names them.
pub const FINDER_NAME: &str = "finder-MS1.bin";
pub const READER_NAME: &str = "reader-MN1.bin";

/// `MiningSettings` at IRIS 2.4's defaults. Pixel values are for a
/// 1440-line window and scale with it. (IRIS's settings for keeping crops
/// to train on are left out: sc-watch keeps none.)
#[derive(Clone, Debug, PartialEq)]
pub struct MiningSettings {
    pub lock_hz: f64,
    pub hold_ms: f64,
    pub off_table_reads: u32,
    pub change_reads: u32,
    pub pixel_min_margin_nats: f64,
    pub max_digits: usize,
    pub finder_tau: f64,
    pub has_number_tau: f64,
    pub end_tau: f64,
    pub end_second_tau: f64,
    pub halve_from_height: i32,
    pub finder_pad_max_px: usize,
    pub pin_box_share: f64,
    pub pin_box_left_pins: f64,
    pub pin_box_right_pins: f64,
    pub read_max_pixels: usize,
    pub two_reads_share: f64,
    pub three_reads_share: f64,
    pub search_left: f64,
    pub search_right: f64,
    pub search_top: f64,
    pub search_bottom: f64,
    pub track_width: f64,
    pub track_height: f64,
    pub track_normal_hz: f64,
    pub track_high_hz: f64,
    pub track_ultra_hz: f64,
    pub read_normal_hz: f64,
    pub read_high_hz: f64,
    pub read_ultra_hz: f64,
    pub lock_rate_step_hz: f64,
    pub pose_min_cutoff_hz: f64,
    pub pose_beta: f64,
    pub pose_size_min_cutoff_hz: f64,
    pub pose_size_beta: f64,
    pub pose_reset_ms: f64,
    pub ink_ref_looks: u32,
    pub ink_length_change_share: f64,
    pub ink_min_contrast: f64,
    pub ink_weight_min_share: f64,
    pub ink_weight_max_share: f64,
    pub ink_max_shift_lines: f64,
    pub label_size_hold_share: f64,
    pub label_size_settle_looks: usize,
    pub label_size_median_looks: usize,
    pub label_size_beyond_looks: u32,
    pub label_glide_ms: f64,
    pub label_snap_hold_px: f64,
    pub hud_elevation_degrees: f64,
    pub fov_glide_ms: f64,
    pub default_fov_degrees: f64,
    pub label_dead_band_px: f64,
    pub label_median_looks: usize,
    pub label_slow_looks: usize,
    pub label_slow_ms: f64,
    pub label_arrive_px: f64,
    pub label_fast_px: f64,
    pub label_fast_looks: usize,
    pub label_fast_min_speed: f64,
    pub label_fast_hold_ms: f64,
    pub label_lead_max_ms: f64,
    pub label_lead_max_lines: f64,
    pub label_number_lost_ms: f64,
    pub label_box_lost_ms: f64,
    pub track_min_score: f64,
    pub min_digit_px: f64,
    pub track_gate_lines: f64,
    pub track_gate_grow_px_per_ms: f64,
    pub label_fit_max_lines: f64,
    pub track_size_ratio: f64,
    pub track_request_ms: f64,
    pub label_gap_lines: f64,
    pub label_pad_x_lines: f64,
    pub label_pad_y_lines: f64,
    pub label_back_alpha: u8,
    pub colour_blend: f64,
    pub colour_step: i32,
    pub colour_update_ms: f64,
    pub min_contrast: f64,
}

impl Default for MiningSettings {
    fn default() -> Self {
        Self {
            lock_hz: 12.0,
            hold_ms: 1000.0,
            off_table_reads: 2,
            change_reads: 2,
            pixel_min_margin_nats: 1.5,
            max_digits: 7,
            finder_tau: 0.15,
            has_number_tau: 0.1,
            end_tau: 0.2,
            end_second_tau: 0.1,
            halve_from_height: 4320,
            finder_pad_max_px: 128,
            pin_box_share: 1.0,
            pin_box_left_pins: 0.44,
            pin_box_right_pins: 2.6,
            read_max_pixels: 400_000,
            two_reads_share: 0.20,
            three_reads_share: 0.50,
            search_left: 0.0,
            search_right: 1.0,
            search_top: 0.0,
            search_bottom: 1.0,
            track_width: 640.0,
            track_height: 320.0,
            track_normal_hz: 40.0,
            track_high_hz: 60.0,
            track_ultra_hz: 90.0,
            read_normal_hz: 20.0,
            read_high_hz: 30.0,
            read_ultra_hz: 40.0,
            lock_rate_step_hz: 5.0,
            pose_min_cutoff_hz: 1.0,
            pose_beta: 0.01,
            pose_size_min_cutoff_hz: 0.5,
            pose_size_beta: 0.02,
            pose_reset_ms: 300.0,
            ink_ref_looks: 10,
            ink_length_change_share: 0.08,
            ink_min_contrast: 40.0,
            ink_weight_min_share: 0.6,
            ink_weight_max_share: 1.6,
            ink_max_shift_lines: 0.5,
            label_size_hold_share: 0.25,
            label_size_settle_looks: 10,
            label_size_median_looks: 9,
            label_size_beyond_looks: 4,
            label_glide_ms: 150.0,
            label_snap_hold_px: 0.75,
            hud_elevation_degrees: 18.25,
            fov_glide_ms: 1000.0,
            default_fov_degrees: 70.0,
            label_dead_band_px: 3.0,
            label_median_looks: 3,
            label_slow_looks: 5,
            label_slow_ms: 100.0,
            label_arrive_px: 0.5,
            label_fast_px: 8.0,
            label_fast_looks: 4,
            label_fast_min_speed: 0.1,
            label_fast_hold_ms: 30.0,
            label_lead_max_ms: 100.0,
            label_lead_max_lines: 8.0,
            label_number_lost_ms: 200.0,
            label_box_lost_ms: 100.0,
            track_min_score: 0.4,
            min_digit_px: 4.0,
            track_gate_lines: 8.0,
            track_gate_grow_px_per_ms: 3.0,
            label_fit_max_lines: 1.0,
            track_size_ratio: 1.6,
            track_request_ms: 250.0,
            label_gap_lines: 1.2,
            label_pad_x_lines: 0.5,
            label_pad_y_lines: 0.25,
            label_back_alpha: 0x80,
            colour_blend: 0.3,
            colour_step: 12,
            colour_update_ms: 250.0,
            min_contrast: 3.0,
        }
    }
}

/// IRIS's CPU use setting, which sets how often a locked signal is looked
/// at and read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CpuUsage {
    #[default]
    Normal,
    High,
    Ultra,
}

impl MiningSettings {
    /// MiningSettings.TrackMaxHz: locked looks a second at most.
    pub fn track_max_hz(&self, usage: CpuUsage) -> f64 {
        match usage {
            CpuUsage::High => self.track_high_hz,
            CpuUsage::Ultra => self.track_ultra_hz,
            CpuUsage::Normal => self.track_normal_hz,
        }
    }

    /// MiningSettings.ReadMaxHz: locked reads a second at most.
    pub fn read_max_hz(&self, usage: CpuUsage) -> f64 {
        match usage {
            CpuUsage::High => self.read_high_hz,
            CpuUsage::Ultra => self.read_ultra_hz,
            CpuUsage::Normal => self.read_normal_hz,
        }
    }
}

/// IRIS's mining tracking boundary (settings.txt: `mining_boundary_*_px`,
/// at 1440 lines): where the scanner's signal is looked for while nothing
/// is locked - a band `top_px` to `bottom_px` down, `width_px` wide about
/// the window's middle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MiningBoundary {
    pub top_px: i32,
    pub bottom_px: i32,
    pub width_px: i32,
}

impl MiningBoundary {
    pub const PX_MAX: i32 = 1440;
    pub const HEIGHT_PX_MIN: i32 = 40;
    pub const WIDTH_PX_MIN: i32 = 100;
    pub const WIDTH_PX_MAX: i32 = 10000;

    /// AppSettingsToml.FitMiningBoundary: inside the window, at least the
    /// least height and width.
    pub fn fit(self) -> Self {
        let top = self.top_px.clamp(0, Self::PX_MAX - Self::HEIGHT_PX_MIN);
        let bottom = self
            .bottom_px
            .clamp(top + Self::HEIGHT_PX_MIN, Self::PX_MAX);
        Self {
            top_px: top,
            bottom_px: bottom,
            width_px: self.width_px.clamp(Self::WIDTH_PX_MIN, Self::WIDTH_PX_MAX),
        }
    }
}

impl Default for MiningBoundary {
    /// IRIS 2.4's settings.txt.
    fn default() -> Self {
        Self {
            top_px: 400,
            bottom_px: 600,
            width_px: 440,
        }
    }
}

/// .NET's `Math.Round(v)`: half to even.
pub(crate) fn round_even(v: f64) -> f64 {
    v.round_ties_even()
}

/// Math.Clamp for doubles (min first, as .NET checks min <= max).
pub(crate) fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

/// .NET's Math.Max for doubles: NaN if either is, +0 over -0.
pub(crate) fn max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { b } else { a }
    } else if a > b {
        a
    } else {
        b
    }
}

/// .NET's Math.Min for doubles: NaN if either is, -0 under +0.
pub(crate) fn min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}
