//! MiningFinder: the signal box found by IRIS 2.3's finder-MF1 - the 2.2
//! plate finder's 8-bit network (shared, [`PlateFinder`]) with its own
//! heads: heat, the box's size and centre, its four corners in text lines
//! from the centre, and whether the box is "off" (the scanner showing no
//! number to read).

use std::sync::Arc;

use crate::image::Image;
use crate::pixel::finder::sigmoid;
use crate::pixel::reader::ReaderModel;
use crate::pixel::{Calibration, FinderFile, FinderModel, ModelError, PlateFinder, ReaderFile};

use super::corners::{BoxCorners, Point2d};
use super::{FINDER_NAME, READER_NAME};

/// MiningFinder.HeadList.
pub const HEAD_LIST: &str = "heat,log_w,log_h,dx,dy,c0x,c0y,c1x,c1y,c2x,c2y,c3x,c3y,off";

/// MiningFinder.IsMiningFile: exactly the mining heads.
pub fn is_mining_file(file: &FinderFile) -> bool {
    file.heads.iter().map(|h| h.trim()).eq(HEAD_LIST.split(','))
}

/// Both mining networks, loaded and quantised once.
pub struct MiningModels {
    pub finder: Arc<FinderModel>,
    pub reader: Arc<ReaderModel>,
}

impl MiningModels {
    /// From the four files IRIS ships (ShippedModels.LoadMiningFinder and
    /// LoadMiningReader): each calibration must name its file.
    pub fn load(
        finder: &[u8],
        finder_calibration: &str,
        reader: &[u8],
        reader_calibration: &str,
    ) -> Result<Self, ModelError> {
        let ff = FinderFile::load(finder)?;
        if !is_mining_file(&ff) {
            return Err(ModelError(
                "the shipped mining finder does not have the mining heads".into(),
            ));
        }
        if Calibration::named_file(finder_calibration).as_deref() != Some(FINDER_NAME) {
            return Err(ModelError(
                "the shipped mining finder's calibration names another file".into(),
            ));
        }
        let names: Vec<&str> = ff.layers.iter().map(|l| l.name.as_str()).collect();
        let fc = Calibration::parse(finder_calibration, &names)?;
        let finder = FinderModel::new(ff, &fc)?;
        let rf = ReaderFile::load(reader)?;
        if Calibration::named_file(reader_calibration).as_deref() != Some(READER_NAME) {
            return Err(ModelError(
                "the shipped mining reader's calibration names another file".into(),
            ));
        }
        let names: Vec<&str> = rf.layers.iter().map(|l| l.name.as_str()).collect();
        let rc = Calibration::parse(reader_calibration, &names)?;
        let reader = ReaderModel::mining(rf, &rc)?;
        Ok(MiningModels {
            finder: Arc::new(finder),
            reader: Arc::new(reader),
        })
    }
}

/// One box the finder saw: its heat, cell, corners in the picture's pixels,
/// and whether it is "off".
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MiningCandidate {
    pub score: f64,
    pub cell_y: usize,
    pub cell_x: usize,
    pub corners: BoxCorners,
    pub off: bool,
}

/// The finder for one picture size (and game window height).
pub struct MiningFinder {
    net: PlateFinder,
    stride: usize,
    reach: usize,
    score: Vec<f32>,
}

impl MiningFinder {
    /// None when the picture does not fit the finder (PlateFinder.Fits) or
    /// the model is not a mining finder.
    pub fn new(
        model: Arc<FinderModel>,
        width: usize,
        height: usize,
        window_height: usize,
    ) -> Option<Self> {
        if !is_mining_file(&model.file) {
            return None;
        }
        let (stride, reach) = (model.file.stride, model.file.peak_kernel / 2);
        Some(MiningFinder {
            net: PlateFinder::new(model, width, height, window_height)?,
            stride,
            reach,
            score: Vec::new(),
        })
    }

    pub fn width(&self) -> usize {
        self.net.width
    }

    pub fn height(&self) -> usize {
        self.net.height
    }

    /// MiningFinder.Find: the boxes in a BGR (or BGRA) picture of this
    /// size, strongest first.
    pub fn find(&mut self, image: &Image<u8>, tau: f64) -> Vec<MiningCandidate> {
        self.net.run_net(image);
        self.decode(tau)
    }

    /// The network's last output (values, channels, rows, columns).
    pub fn head(&self) -> (&[f32], usize, usize, usize) {
        self.net.head()
    }

    fn decode(&mut self, tau: f64) -> Vec<MiningCandidate> {
        let (_, _, rows, cols) = self.net.head();
        let net = &self.net;
        self.score.clear();
        self.score.reserve(rows * cols);
        for y in 0..rows {
            for x in 0..cols {
                self.score.push(sigmoid(net.at(0, y, x)));
            }
        }
        let threshold = tau as f32;
        let reach = self.reach;
        let mut peaks: Vec<(f32, usize, usize)> = Vec::new();
        for y in 0..rows {
            for x in 0..cols {
                let s = self.score[y * cols + x];
                if !(s >= threshold) {
                    continue;
                }
                let mut peak = true;
                'look: for yy in y.saturating_sub(reach)..=(y + reach).min(rows - 1) {
                    for xx in x.saturating_sub(reach)..=(x + reach).min(cols - 1) {
                        if self.score[yy * cols + xx] > s {
                            peak = false;
                            break 'look;
                        }
                    }
                }
                if peak {
                    peaks.push((s, y, x));
                }
            }
        }
        peaks.sort_by(|a, b| {
            b.0.partial_cmp(&a.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.1.cmp(&b.1))
                .then(a.2.cmp(&b.2))
        });
        let (scale_x, scale_y) = net.scale();
        let line_work = net.line_work();
        let stride = self.stride as f64;
        peaks
            .into_iter()
            .map(|(s, cy, cx)| {
                let x = (cx as f64 + 0.5 + net.at(3, cy, cx) as f64) * stride;
                let y = (cy as f64 + 0.5 + net.at(4, cy, cx) as f64) * stride;
                let corner = |k: usize| {
                    Point2d::new(
                        (x + net.at(5 + 2 * k, cy, cx) as f64 * line_work + 0.5) * scale_x - 0.5,
                        (y + net.at(6 + 2 * k, cy, cx) as f64 * line_work + 0.5) * scale_y - 0.5,
                    )
                };
                let off = 1.0 / (1.0 + (-(net.at(13, cy, cx) as f64)).exp()) >= 0.5;
                MiningCandidate {
                    score: s as f64,
                    cell_y: cy,
                    cell_x: cx,
                    corners: BoxCorners::new(corner(0), corner(1), corner(2), corner(3)),
                    off,
                }
            })
            .collect()
    }
}
