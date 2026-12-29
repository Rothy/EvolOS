//! What one camera can do differently from another. Everything else is the same
//! for all of them and in the rest of this driver.

use alloc::{boxed::Box, vec::Vec};
use evolos_protocol::{CameraMode, UsbProblem};

use crate::{picture::Picture, standard::Standard};

/// The requests to a device, with the fields of the USB specification.
pub trait Device {
    /// Returns what the device answers, at most this many bytes.
    fn ask(
        &mut self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        length: u16,
    ) -> Result<Vec<u8>, UsbProblem>;

    fn tell(
        &mut self,
        kind: u8,
        request: u8,
        value: u16,
        index: u16,
        data: &[u8],
    ) -> Result<(), UsbProblem>;
}

/// Where the pictures of a mode come out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub interface: u8,
    pub setting: u8,
    pub endpoint: u8,
    /// Most bytes that the camera sends in one go. `None` if each packet stands
    /// for itself, as those of an isochronous endpoint do.
    pub payload: Option<u32>,
}

/// Part of what the camera sent in one go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    pub bytes: &'a [u8],
    pub is_first: bool,
    pub is_last: bool,
}

pub trait Model {
    /// At most [`evolos_protocol::MAX_MODES`]. The modes keep their numbers.
    fn modes(&self) -> Vec<CameraMode>;

    /// Prepares the camera for a mode. Its stream begins afterwards.
    fn start(&mut self, device: &mut dyn Device, mode: usize) -> Result<Source, UsbProblem>;

    /// The stream runs. Some cameras want to be started only now.
    fn started(&mut self, _device: &mut dyn Device, _mode: usize) {}

    /// Adds what the camera sent to the picture, and finishes the picture where
    /// it ends.
    fn read(&mut self, piece: Piece, picture: &mut Picture);

    /// After the end of the stream.
    fn stop(&mut self, _device: &mut dyn Device) {}
}

/// Which camera it is.
pub struct About<'a> {
    pub vendor: u16,
    pub product: u16,
    /// Its descriptors.
    pub configuration: &'a [u8],
}

/// The way to talk to this camera, `None` if there is none yet. A camera that
/// does not follow the standard gets its line here, and its numbers go to
/// [`evolos_protocol::UsbDevice::is_camera`], or a person builds a driver for it.
pub fn model_for(about: &About) -> Option<Box<dyn Model>> {
    #[expect(clippy::match_single_binding, reason = "for the first exception")]
    match (about.vendor, about.product) {
        _ => Some(Box::new(Standard::read(about.configuration)?)),
    }
}
