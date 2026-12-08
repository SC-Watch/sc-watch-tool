//! IRIS 2.3's mining signal reader (Core/Mining of github.com/Niteb1rd/IRIS,
//! GPL-3.0, at v2.3.0): the scanner's signal box found by a network
//! (finder-MF1, its four corners and whether the box is "off"), the box
//! straightened and its number read by a second network (reader-MB3-mining,
//! digits and commas), and the label kept under the box as the player's
//! head turns.
//!
//! It takes the place of the digit-template reader of IRIS 2.1 and 2.2
//! ([`crate::mining`], whose table and shared types it keeps). Held to
//! IRIS's own C# by tests/signal_golden.rs.
//!
//! - [`finder`]: the box finder, on the 2.2 finder's 8-bit network code.
//! - [`boxread`]: the box straightened (OpenCV's perspective warp) and read.
//! - [`reader`]: searching a screen area, or tracking a locked box.
//! - [`state`]: the label's value, its colours, the lock.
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
pub mod finder;
pub mod ink;
pub mod place;
pub mod pose;
pub mod reader;
pub mod state;
pub mod tracker;
pub mod warp;

pub use crate::mining::table::MiningTable;
pub use crate::mining::{Bgr, PixelRect};
pub use corners::{BoxCorners, Point2d};
pub use finder::{MiningCandidate, MiningFinder, MiningModels};
pub use reader::{MiningSignalReader, SignalRead, SignalState};
pub use state::MiningState;
pub use tracker::{MiningLabel, MiningTracker};

/// IRIS's shipped mining models, as it names them.
pub const FINDER_NAME: &str = "finder-MF1.bin";
pub const READER_NAME: &str = "MB3-mining.bin";

/// `MiningSettings` at IRIS 2.3's defaults. Pixel values are for a
/// 1440-line window and scale with it.
#[derive(Clone, Debug, PartialEq)]
pub struct MiningSettings {
    pub lock_hz: f64,
    pub hold_ms: f64,
    pub off_table_reads: u32,
    pub change_reads: u32,
    pub pixel_min_margin_nats: f64,
    pub max_digits: usize,
    pub finder_tau: f64,
    pub search_left: f64,
    pub search_right: f64,
    pub search_top: f64,
    pub search_bottom: f64,
    pub track_width: f64,
    pub track_height: f64,
    pub read_hz: f64,
    pub read_due_share: f64,
    pub read_pad_left_lines: f64,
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
    pub label_drift_ms: f64,
    pub label_slow_fit_ms: f64,
    pub label_fast_looks: usize,
    pub label_fast_min_speed: f64,
    pub label_fast_hold_ms: f64,
    pub label_lead_max_ms: f64,
    pub label_lead_max_lines: f64,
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
            pixel_min_margin_nats: 3.0,
            max_digits: 7,
            finder_tau: 0.5,
            search_left: 0.0,
            search_right: 1.0,
            search_top: 0.0,
            search_bottom: 1.0,
            track_width: 640.0,
            track_height: 320.0,
            read_hz: 30.0,
            read_due_share: 0.8,
            read_pad_left_lines: 0.0,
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
            label_size_hold_share: 0.20,
            label_size_settle_looks: 10,
            label_size_median_looks: 3,
            label_size_beyond_looks: 2,
            label_glide_ms: 150.0,
            label_snap_hold_px: 0.75,
            hud_elevation_degrees: 18.25,
            fov_glide_ms: 1000.0,
            default_fov_degrees: 70.0,
            label_dead_band_px: 3.0,
            label_median_looks: 3,
            label_drift_ms: 300.0,
            label_slow_fit_ms: 150.0,
            label_fast_looks: 4,
            label_fast_min_speed: 0.1,
            label_fast_hold_ms: 30.0,
            label_lead_max_ms: 100.0,
            label_lead_max_lines: 8.0,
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
    /// IRIS 2.3's settings.txt.
    fn default() -> Self {
        Self {
            top_px: 400,
            bottom_px: 600,
            width_px: 300,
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
