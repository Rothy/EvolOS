//! Puts a picture together from the pieces that a camera sends.

use evolos_protocol::{CameraMode, MAX_PICTURE};

/// Every JPEG file begins with it.
pub const JPEG: [u8; 2] = [0xFF, 0xD8];

struct Room {
    memory: &'static mut [u8],
    used: usize,
}

/// The picture that arrives, and the last whole one.
pub struct Picture {
    now: Room,
    ready: Room,
    /// Bytes of a whole picture, unless they differ.
    needed: Option<usize>,
    /// Something of this picture is missing.
    is_spoiled: bool,
}

impl Room {
    fn bytes(&self) -> &[u8] {
        &self.memory[..self.used]
    }
}

impl Picture {
    /// Takes memory for two pictures, each with room for [`MAX_PICTURE`], so that
    /// it cannot run out later.
    pub fn new(memory: [&'static mut [u8]; 2]) -> Picture {
        let [now, ready] = memory.map(|memory| Room { memory, used: 0 });
        Picture {
            now,
            ready,
            needed: None,
            is_spoiled: false,
        }
    }

    /// The camera begins to send in this mode.
    pub fn begin(&mut self, mode: &CameraMode) {
        self.needed = mode.format.bytes(mode.width, mode.height);
        self.now.used = 0;
        self.ready.used = 0;
        self.is_spoiled = false;
    }

    /// The next bytes. More than a picture has spoils it.
    pub fn add(&mut self, bytes: &[u8]) {
        let most = self.needed.unwrap_or(MAX_PICTURE).min(MAX_PICTURE);
        let end = self.now.used + bytes.len();
        if end > most {
            self.spoil();
        }
        if !self.is_spoiled {
            self.now.memory[self.now.used..end].copy_from_slice(bytes);
            self.now.used = end;
        }
    }

    /// Something got lost, so this picture will not be shown.
    pub fn spoil(&mut self) {
        self.is_spoiled = true;
    }

    /// The picture ends here, and the next one begins.
    pub fn finish(&mut self) {
        let is_whole = match self.needed {
            Some(needed) => self.now.used == needed,
            None => self.now.bytes().starts_with(&JPEG),
        };
        if is_whole && !self.is_spoiled {
            core::mem::swap(&mut self.now, &mut self.ready);
        }
        self.now.used = 0;
        self.is_spoiled = false;
    }

    /// The last whole picture, only once.
    pub fn take(&mut self, use_it: impl FnOnce(&[u8])) {
        if self.is_ready() {
            use_it(self.ready.bytes());
            self.ready.used = 0;
        }
    }

    pub fn is_ready(&self) -> bool {
        self.ready.used != 0
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use evolos_protocol::PictureFormat::{self, Jpeg, Yuy2};

    pub fn empty() -> Picture {
        Picture::new([(); 2].map(|()| vec![0; MAX_PICTURE].leak()))
    }

    fn picture(format: PictureFormat) -> Picture {
        let mut picture = empty();
        picture.begin(&CameraMode {
            width: 2,
            height: 2,
            format,
            rate: 30,
        });
        picture
    }

    fn taken(picture: &mut Picture) -> Option<Vec<u8>> {
        let mut all = None;
        picture.take(|bytes| all = Some(bytes.into()));
        all
    }

    #[test]
    fn a_picture_without_compression_has_an_exact_size() {
        let mut picture = picture(Yuy2);
        assert_eq!(taken(&mut picture), None);
        picture.add(&[1, 2, 3]);
        picture.add(&[4, 5, 6, 7, 8]);
        assert_eq!(taken(&mut picture), None);
        picture.finish();
        assert_eq!(taken(&mut picture), Some(vec![1, 2, 3, 4, 5, 6, 7, 8]));
        assert_eq!(taken(&mut picture), None, "each picture counts once");
        for length in [0, 7, 9] {
            picture.add(&vec![1; length]);
            picture.finish();
            assert_eq!(taken(&mut picture), None, "{length}");
        }
        picture.add(&[2; 8]);
        picture.finish();
        assert_eq!(taken(&mut picture), Some(vec![2; 8]));
    }

    #[test]
    fn a_jpeg_has_its_beginning() {
        let mut picture = picture(Jpeg);
        picture.add(&[0xFF, 0xD8, 1]);
        picture.finish();
        assert_eq!(taken(&mut picture), Some(vec![0xFF, 0xD8, 1]));
        picture.add(&[0xD8, 1]);
        picture.finish();
        assert_eq!(taken(&mut picture), None);
        picture.add(&[0xFF, 0xD8]);
        let much = vec![0; MAX_PICTURE - 2];
        picture.add(&much);
        picture.finish();
        assert_eq!(taken(&mut picture).unwrap().len(), MAX_PICTURE);
        picture.add(&[0xFF, 0xD8, 1]);
        picture.add(&much);
        picture.finish();
        assert_eq!(taken(&mut picture), None);
    }

    #[test]
    fn only_the_newest_whole_picture_counts() {
        let mut picture = picture(Yuy2);
        for byte in 1..4 {
            picture.add(&[byte; 8]);
            picture.finish();
        }
        picture.add(&[4; 4]);
        picture.spoil();
        picture.add(&[4; 4]);
        picture.finish();
        assert_eq!(taken(&mut picture), Some(vec![3; 8]));
    }
}
