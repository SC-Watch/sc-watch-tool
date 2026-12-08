//! The OpenCV functions sc-watch's readers use, reimplemented to give the
//! same bytes as OpenCV 5.0.0 (tests/opencv_parity.rs) - the warps as
//! OpenCV 4.11 to 4.13, IRIS's (see warp.rs). 8-bit images unless
//! a name says otherwise; morphology, blur and labelling take one channel.

mod basic;
mod blur;
mod components;
mod morph;
mod resize;
mod warp;

pub use basic::{
    bgr_to_gray, bounding_rect, count_nonzero, gray_to_bgr, lut, otsu_threshold, subtract,
    threshold_binary,
};
pub use blur::blur;
pub use components::{Stats, connected_components};
pub use morph::{dilate, erode, open, tophat};
pub use resize::{
    resize_area_f32_to, resize_area_to, resize_cubic_by, resize_cubic_f32_by, resize_cubic_to,
    resize_linear_f32_to, resize_linear_to, scaled_size,
};
pub use warp::{
    Point2f, invert3, perspective_transform, to_gray, warp_affine_inverse, warp_perspective,
    warp_perspective_inverse,
};
