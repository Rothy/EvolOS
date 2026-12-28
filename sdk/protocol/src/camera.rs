//! A camera and the one program that shows its pictures. Nothing in here
//! depends on how the camera is connected.

use alloc::vec::Vec;
use serde::{Deserialize, Serialize};

/// Bytes of the memory for the picture. Enough for 1920 x 1080 points without
/// compression.
pub const MAX_PICTURE: usize = 4 << 20;
/// Most modes of one camera.
pub const MAX_MODES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureFormat {
    /// Two points share four bytes: brightness, blue, brightness, red.
    Yuy2,
    /// The brightness of all points, then blue and red for each four of them.
    Nv12,
    /// A whole JPEG file. It may lack the standard tables, as is usual for
    /// cameras.
    Jpeg,
}

impl PictureFormat {
    /// Bytes of a whole picture, `None` if they differ from one to the next.
    pub fn bytes(self, width: u16, height: u16) -> Option<usize> {
        let points = usize::from(width) * usize::from(height);
        match self {
            PictureFormat::Yuy2 => Some(points * 2),
            PictureFormat::Nv12 => Some(points / 2 * 3),
            PictureFormat::Jpeg => None,
        }
    }
}

/// One way in which the camera can send.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CameraMode {
    pub width: u16,
    pub height: u16,
    pub format: PictureFormat,
    /// Pictures per second.
    pub rate: u8,
}

impl CameraMode {
    /// Whether whole pictures of this mode fit into the memory.
    pub fn is_usable(&self) -> bool {
        let is_even = |side: u16| side != 0 && side.is_multiple_of(2);
        let bytes = self.format.bytes(self.width, self.height);
        let is_whole = bytes.is_none() || is_even(self.width) && is_even(self.height);
        is_whole
            && self.width != 0
            && self.height != 0
            && bytes.is_none_or(|bytes| bytes <= MAX_PICTURE)
    }
}

/// The camera is off until [`CameraRequest::Start`] and goes off again when the
/// program is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraRequest {
    /// Switches it on with this mode of the list. The first picture comes by
    /// itself.
    Start { mode: u8 },
    /// The program has read the picture and waits for a new one.
    Next,
    /// Switches it off.
    Stop,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraEvent {
    /// The first message. Comes with the memory for the pictures, which can
    /// only be read.
    Camera { modes: Vec<CameraMode> },
    /// A picture is in the memory. It does not change until
    /// [`CameraRequest::Next`].
    Picture { mode: u8, length: u32 },
    /// The camera is off again.
    Failed { mode: u8, problem: CameraProblem },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraProblem {
    /// It does not take this mode.
    Refused,
    /// Its connection has no room for this mode. A smaller one may fit.
    Crowded,
    /// It is on, but no whole picture came.
    Silent,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::encode;
    use evolos_cell::api::MAX_MESSAGE;

    fn mode(width: u16, height: u16, format: PictureFormat) -> CameraMode {
        CameraMode {
            width,
            height,
            format,
            rate: u8::MAX,
        }
    }

    #[test]
    fn all_modes_fit_into_a_message() {
        let modes = vec![mode(u16::MAX, u16::MAX, PictureFormat::Jpeg); MAX_MODES];
        assert!(encode(&CameraEvent::Camera { modes }).len() <= MAX_MESSAGE);
    }

    #[test]
    fn only_whole_pictures_that_fit_are_usable() {
        use PictureFormat::{Jpeg, Nv12, Yuy2};
        for (width, height, format, is_usable) in [
            (1920, 1080, Yuy2, true),
            (1920, 1200, Yuy2, false),
            (1920, 1200, Nv12, true),
            (641, 480, Yuy2, false),
            (640, 481, Nv12, false),
            (0, 480, Yuy2, false),
            (641, 481, Jpeg, true),
            (3840, 2160, Jpeg, true),
            (640, 0, Jpeg, false),
        ] {
            let mode = mode(width, height, format);
            assert_eq!(mode.is_usable(), is_usable, "{mode:?}");
        }
        assert_eq!(Yuy2.bytes(4, 2), Some(16));
        assert_eq!(Nv12.bytes(4, 2), Some(12));
        assert_eq!(Yuy2.bytes(u16::MAX, u16::MAX), Some(8_589_672_450));
    }
}
