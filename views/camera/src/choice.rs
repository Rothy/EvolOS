//! Which mode of the camera fits best, and which one comes next.

use alloc::vec::Vec;
use core::cmp::Reverse;
use evolos_protocol::{CameraMode, PictureFormat};

/// Larger pictures cost time and show no more in a window.
const WANTED: u32 = 1280 * 720;
/// The memory of this cell is for no more.
const LARGEST: u32 = 1920 * 1088;
/// Slower looks like single pictures.
const SMOOTH: u8 = 20;

/// The numbers of all modes that can be shown, the best one last.
pub fn in_order(modes: &[CameraMode]) -> Vec<u8> {
    let points = |mode: &CameraMode| u32::from(mode.width) * u32::from(mode.height);
    let is_right = |mode: &CameraMode| mode.is_usable() && points(mode) <= LARGEST;
    let numbered = (0..=u8::MAX).zip(modes);
    let mut all: Vec<_> = numbered.filter(|(_, mode)| is_right(mode)).collect();
    all.sort_by_key(|(number, mode)| {
        let distance = points(mode).abs_diff(WANTED);
        let is_jpeg = mode.format == PictureFormat::Jpeg;
        (mode.rate.min(SMOOTH), Reverse((distance, is_jpeg, *number)))
    });
    all.into_iter().map(|(number, _)| number).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use PictureFormat::{Jpeg, Nv12, Yuy2};

    #[test]
    fn a_smooth_picture_of_a_good_size_comes_first() {
        let modes = [
            (640, 480, Yuy2, 30),
            (1280, 720, Yuy2, 10),
            (1280, 720, Jpeg, 30),
            (3840, 2160, Jpeg, 30),
            (1920, 1080, Jpeg, 30),
            (1280, 720, Nv12, 24),
            (0, 0, Jpeg, 30),
            (641, 480, Yuy2, 30),
            (160, 120, Yuy2, 30),
        ];
        let modes = modes.map(|(width, height, format, rate)| CameraMode {
            width,
            height,
            format,
            rate,
        });
        assert_eq!(in_order(&modes), [1, 4, 8, 0, 2, 5]);
        assert_eq!(in_order(&[]), []);
    }
}
