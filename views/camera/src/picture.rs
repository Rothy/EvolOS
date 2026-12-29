//! Turns what the camera sent into points for the screen.

use alloc::vec::Vec;
use evolos_protocol::{CameraMode, PictureFormat};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// Cameras round a size up to whole blocks.
const BLOCK: usize = 16;

/// The colors are blue, green, red and nothing, line after line.
#[derive(Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub points: Vec<[u8; 4]>,
}

impl Picture {
    pub fn line(&self, index: usize) -> &[[u8; 4]] {
        &self.points[index * self.width..][..self.width]
    }

    /// Reads the next picture. After `false`, nothing of it may be shown.
    pub fn read(&mut self, mode: &CameraMode, bytes: &[u8]) -> bool {
        let (width, height) = (usize::from(mode.width), usize::from(mode.height));
        if mode.format == PictureFormat::Jpeg {
            let most = (width + BLOCK, height + BLOCK);
            return self.read_jpeg(bytes, most).is_some();
        }
        if mode.format.bytes(mode.width, mode.height) != Some(bytes.len()) {
            return false;
        }
        (self.width, self.height) = (width, height);
        self.points.clear();
        if mode.format == PictureFormat::Yuy2 {
            for [first, blue, second, red] in bytes.as_chunks().0 {
                let shade = Shade::new(*blue, *red);
                self.points.extend([shade.at(*first), shade.at(*second)]);
            }
            return true;
        }
        let (light, colors) = bytes.split_at(width * height);
        for (row, line) in light.chunks_exact(width).enumerate() {
            let colors = &colors[row / 2 * width..][..width];
            let pairs = line.as_chunks().0.iter().zip(colors.as_chunks().0);
            for ([first, second], [blue, red]) in pairs {
                let shade = Shade::new(*blue, *red);
                self.points.extend([shade.at(*first), shade.at(*second)]);
            }
        }
        true
    }

    fn read_jpeg(&mut self, bytes: &[u8], most: (usize, usize)) -> Option<()> {
        let options = DecoderOptions::new_safe()
            .set_max_width(most.0)
            .set_max_height(most.1)
            .set_strict_mode(false)
            .jpeg_set_out_colorspace(ColorSpace::BGRA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        decoder.decode_headers().ok()?;
        let info = decoder.info()?;
        let (width, height) = (usize::from(info.width), usize::from(info.height));
        if width == 0 || height == 0 || width > most.0 || height > most.1 {
            return None;
        }
        self.points.resize(width * height, [0; 4]);
        (self.width, self.height) = (width, height);
        decoder.decode_into(self.points.as_flattened_mut()).ok()
    }
}

/// The color of two points that differ only in their brightness, as in
/// ITU-R BT.601 with 16 for black and 235 for white.
struct Shade {
    red: i32,
    green: i32,
    blue: i32,
}

impl Shade {
    fn new(blue: u8, red: u8) -> Shade {
        let (blue, red) = (i32::from(blue) - 128, i32::from(red) - 128);
        Shade {
            red: 409 * red,
            green: -100 * blue - 208 * red,
            blue: 516 * blue,
        }
    }

    fn at(&self, light: u8) -> [u8; 4] {
        let light = 298 * (i32::from(light) - 16) + 128;
        let byte = |color: i32| ((light + color) >> 8).clamp(0, 255) as u8;
        [byte(self.blue), byte(self.green), byte(self.red), 0]
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// 48 x 32 points: the left half red, the right half blue.
    pub const JPEG: &[u8] = include_bytes!("picture/halves.jpg");

    const WHITE: [u8; 4] = [255, 255, 255, 0];
    const BLACK: [u8; 4] = [0; 4];
    const RED: [u8; 4] = [0, 0, 255, 0];
    const BLUE: [u8; 4] = [255, 0, 0, 0];

    pub fn mode(width: u16, height: u16, format: PictureFormat) -> CameraMode {
        CameraMode {
            width,
            height,
            format,
            rate: 30,
        }
    }

    fn is_near(point: [u8; 4], right: [u8; 4]) -> bool {
        (0..3).all(|part| point[part].abs_diff(right[part]) <= 4)
    }

    #[test]
    fn pictures_without_compression_have_the_right_colors() {
        let mut picture = Picture::default();
        let yuy2 = [235, 128, 16, 128, 81, 90, 81, 240];
        assert!(picture.read(&mode(2, 2, PictureFormat::Yuy2), &yuy2));
        assert_eq!(picture.line(0), [WHITE, BLACK]);
        assert!(picture.line(1).iter().all(|it| is_near(*it, RED)));
        let nv12 = [235, 16, 81, 81, 16, 235, 81, 81, 128, 128, 90, 240];
        assert!(picture.read(&mode(4, 2, PictureFormat::Nv12), &nv12));
        assert_eq!(picture.line(0)[..2], [WHITE, BLACK]);
        assert_eq!(picture.line(1)[..2], [BLACK, WHITE]);
        assert!(is_near(picture.line(1)[3], RED));
        assert!(!picture.read(&mode(4, 2, PictureFormat::Nv12), &nv12[1..]));
        assert!(!picture.read(&mode(4, 2, PictureFormat::Yuy2), &nv12));
    }

    fn check_jpeg(bytes: &[u8]) {
        let mut picture = Picture::default();
        assert!(picture.read(&mode(48, 32, PictureFormat::Jpeg), bytes));
        assert_eq!((picture.width, picture.height), (48, 32));
        for line in 0..32 {
            assert!(is_near(picture.line(line)[2], RED));
            assert!(is_near(picture.line(line)[45], BLUE));
        }
    }

    /// Leaves out the tables, as cameras do.
    fn without_tables(file: &[u8]) -> Vec<u8> {
        const TABLES: u8 = 0xC4;
        const DATA: u8 = 0xDA;
        let mut all = file[..2].to_vec();
        let mut at = 2;
        while file[at + 1] != DATA {
            let length = u16::from_be_bytes([file[at + 2], file[at + 3]]);
            let end = at + 2 + usize::from(length);
            if file[at + 1] != TABLES {
                all.extend(&file[at..end]);
            }
            at = end;
        }
        all.extend(&file[at..]);
        all
    }

    #[test]
    fn a_jpeg_can_lack_the_usual_tables() {
        check_jpeg(JPEG);
        let short = without_tables(JPEG);
        assert!(short.len() + 400 < JPEG.len());
        check_jpeg(&short);
        check_jpeg(&[JPEG, &[0; 99]].concat());
    }

    #[test]
    fn broken_files_do_no_harm() {
        let mut picture = Picture::default();
        let small = mode(8, 8, PictureFormat::Jpeg);
        assert!(!picture.read(&small, JPEG), "it is larger than agreed");
        let right = mode(48, 32, PictureFormat::Jpeg);
        assert!(!picture.read(&right, &JPEG[..200]));
        for end in 0..JPEG.len() {
            picture.read(&right, &JPEG[..end]);
        }
        for place in 0..JPEG.len() {
            let mut bytes = JPEG.to_vec();
            for value in [0, 0xFF, JPEG[place] ^ 1, JPEG[place] ^ 0x80] {
                bytes[place] = value;
                if picture.read(&right, &bytes) {
                    assert_eq!(picture.points.len(), picture.width * picture.height);
                }
            }
        }
    }
}
