//! IRIS 2.2's name reader - the "pixel path" - ported from IRIS
//! (github.com/Niteb1rd/IRIS, GPL-3.0) at v2.2.0 (commit 49491d3).
//!
//! IRIS 2.2 replaced the letter model, the masks and the line pairing that
//! [`crate::iris`] ports with two small 8-bit networks: a finder that marks
//! each plate's distance line and where its name rows are, and a reader
//! that reads a row of text whole. Names read over bright ground, red
//! names and wrapped names now read where 2.1 often failed, and IRIS no
//! longer needs chromatic aberration off.
//!
//! - [`files`]: the model files and their calibrations, checked as IRIS does.
//! - [`quant`]: the 8-bit convolutions, IRIS's integer sums exactly.
//! - [`finder`]: PlateFinder - plates, their rows and the rows' ends.
//! - [`reader`]: PixelReader - a row cut, sized and read into letters.
//! - [`colour`]: RowColour - a row's tint and a plate's colour.
//! - [`path`]: PixelReadPath - one plate read: distance, name, rows, colour.
//! - [`frame`]: a frame as sc-watch reads it with all of the above.
//!
//! Everything is held to IRIS's own C# (run under .NET on the same pictures)
//! to the bit: the networks' outputs, the candidates, the letters and their
//! margins, and the plate reads.

// IRIS checks values as `!(x > 0)`, so that NaN fails a check; the port
// keeps each check exactly so.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

pub mod colour;
pub mod files;
pub mod finder;
pub mod frame;
pub mod path;
pub(crate) mod quant;
pub mod reader;

use std::sync::Arc;

pub use files::{Calibration, FinderFile, ModelError, ReaderFile};
pub use finder::{FinderCandidate, FinderModel, FinderPass, FinderRow, PlateFinder};
pub use frame::{FramePlate, FrameScan, PixelFrame, PlateOutcome};
pub use path::{BoxF, DistanceCheck, PlateRead, ReadClass, ReadPath, ReadTrace};
pub use reader::{PixelLetters, PixelReader, ReaderModel};

/// The names IRIS ships its models under; each calibration names its file.
pub const FINDER_NAME: &str = "finder-R9f.bin";
pub const READER_NAME: &str = "reader-B2-x1.bin";

/// The finder and the reader, loaded and quantised once, shared by every
/// frame reader and thread.
pub struct PixelModels {
    pub finder: Arc<FinderModel>,
    pub reader: Arc<ReaderModel>,
}

impl PixelModels {
    /// From the four files IRIS ships (ShippedModels.cs): each calibration
    /// must name its file.
    pub fn load(
        finder: &[u8],
        finder_calibration: &str,
        reader: &[u8],
        reader_calibration: &str,
    ) -> Result<Self, ModelError> {
        let ff = FinderFile::load(finder)?;
        if Calibration::named_file(finder_calibration).as_deref() != Some(FINDER_NAME) {
            return Err(ModelError(
                "the shipped finder's calibration names another file".into(),
            ));
        }
        let names: Vec<&str> = ff.layers.iter().map(|l| l.name.as_str()).collect();
        let fc = Calibration::parse(finder_calibration, &names)?;
        let finder = FinderModel::new(ff, &fc)?;
        let rf = ReaderFile::load(reader)?;
        if Calibration::named_file(reader_calibration).as_deref() != Some(READER_NAME) {
            return Err(ModelError(
                "the shipped reader's calibration names another file".into(),
            ));
        }
        let names: Vec<&str> = rf.layers.iter().map(|l| l.name.as_str()).collect();
        let rc = Calibration::parse(reader_calibration, &names)?;
        let reader = ReaderModel::new(rf, &rc)?;
        Ok(PixelModels {
            finder: Arc::new(finder),
            reader: Arc::new(reader),
        })
    }

    /// "8-bit" with the AVX2 kernels (as IRIS always runs), or the plain
    /// kernels' "8-bit (no AVX2)" - the same results, slower.
    pub fn arithmetic() -> &'static str {
        if quant_has_avx2() {
            "8-bit"
        } else {
            "8-bit (no AVX2)"
        }
    }
}

fn quant_has_avx2() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::env::var_os("SCW_NO_AVX2").is_none() && std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}
