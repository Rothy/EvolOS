//! Makes a photo ready for a question. Only the picture is left of it: where and
//! when it was taken, and with what, stays on this PC.

use alloc::{vec, vec::Vec};
use evolos_protocol::MAX_PHOTO;
use jpeg_encoder::{ColorType, Encoder};
use zune_core::{
    bytestream::ZCursor,
    colorspace::ColorSpace,
    options::{DecoderOptions, JpegScale},
};
use zune_jpeg::JpegDecoder;

/// The letters on a chip can still be read, and no model wants more.
const LONGEST_EDGE: usize = 2048;
const PREVIEW_EDGE: usize = 176;
/// No phone takes wider ones. More would only fill the memory.
const WIDEST: usize = 16_384;
/// Of the picture after it was made smaller, and of one that has to be kept as
/// a whole while it is read.
const MOST_PIXELS: usize = LONGEST_EDGE * LONGEST_EDGE;
const QUALITIES: [u8; 4] = [82, 70, 55, 35];
/// The largest first.
const SCALES: [Option<JpegScale>; 8] = [
    None,
    Some(JpegScale::SevenEighths),
    Some(JpegScale::ThreeQuarters),
    Some(JpegScale::FiveEighths),
    Some(JpegScale::Half),
    Some(JpegScale::ThreeEighths),
    Some(JpegScale::Quarter),
    Some(JpegScale::Eighth),
];

#[derive(Debug, PartialEq, Eq)]
pub struct Photo {
    pub jpeg: Vec<u8>,
    pub preview: Pixels,
}

/// Red, green and blue of each pixel, row by row.
#[derive(Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

/// It is no photo that EvolOS can read.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

pub fn prepare(file: &[u8]) -> Result<Photo, Unreadable> {
    let picture = read(file)?;
    let jpeg = QUALITIES
        .iter()
        .filter_map(|&quality| write(&picture, quality))
        .find(|jpeg| jpeg.len() <= MAX_PHOTO)
        .ok_or(Unreadable)?;
    let preview = picture.smaller(PREVIEW_EDGE);
    Ok(Photo { jpeg, preview })
}

fn read(file: &[u8]) -> Result<Pixels, Unreadable> {
    let options = DecoderOptions::new_safe()
        .set_max_width(WIDEST)
        .set_max_height(WIDEST)
        .jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(file), options);
    decoder.decode_headers().map_err(|_| Unreadable)?;
    let (width, height) = decoder.dimensions().ok_or(Unreadable)?;
    let is_kept_whole = decoder.buffers_all_coefficients() != Some(false);
    if is_kept_whole && width * height > MOST_PIXELS {
        return Err(Unreadable);
    }
    let turn = decoder.exif().map_or(1, |exif| orientation(exif));
    let fits = |scale: &Option<JpegScale>| {
        let edge = width.max(height);
        let edge = scale.map_or(edge, |it| {
            (edge * it.numerator()).div_ceil(it.denominator())
        });
        edge <= LONGEST_EDGE
    };
    let scale = SCALES.into_iter().find(fits).ok_or(Unreadable)?;
    decoder.set_options(options.jpeg_set_scale(scale));
    let (width, height) = decoder.output_dimensions().ok_or(Unreadable)?;
    let data = decoder.decode().map_err(|_| Unreadable)?;
    if data.len() != width * height * 3 || data.is_empty() {
        return Err(Unreadable);
    }
    let pixels = Pixels {
        width,
        height,
        data,
    };
    Ok(pixels.turned(turn))
}

fn write(picture: &Pixels, quality: u8) -> Option<Vec<u8>> {
    let mut jpeg = Vec::new();
    let (width, height) = (picture.width as u16, picture.height as u16);
    let encoder = Encoder::new(&mut jpeg, quality);
    encoder
        .encode(&picture.data, width, height, ColorType::Rgb)
        .ok()?;
    Some(jpeg)
}

/// A column and a row.
type Place = (usize, usize);

impl Pixels {
    /// As a person held the camera. The numbers are those of EXIF.
    fn turned(self, orientation: u16) -> Pixels {
        let (width, height) = (self.width, self.height);
        let (right, bottom) = (width - 1, height - 1);
        // Where the pixel at this place comes from.
        let from: fn(Place, Place) -> Place = match orientation {
            2 => |(x, y), (right, _)| (right - x, y),
            3 => |(x, y), (right, bottom)| (right - x, bottom - y),
            4 => |(x, y), (_, bottom)| (x, bottom - y),
            5 => |(x, y), _| (y, x),
            6 => |(x, y), (_, bottom)| (y, bottom - x),
            7 => |(x, y), (right, bottom)| (right - y, bottom - x),
            8 => |(x, y), (right, _)| (right - y, x),
            _ => return self,
        };
        let (new_width, new_height) = match orientation {
            5.. => (height, width),
            _ => (width, height),
        };
        let mut data = Vec::with_capacity(self.data.len());
        for y in 0..new_height {
            for x in 0..new_width {
                let (x, y) = from((x, y), (right, bottom));
                let start = (y * width + x) * 3;
                data.extend_from_slice(&self.data[start..start + 3]);
            }
        }
        Pixels {
            width: new_width,
            height: new_height,
            data,
        }
    }

    /// Each new pixel is the average of a square.
    fn smaller(&self, edge: usize) -> Pixels {
        let square = self.width.max(self.height).div_ceil(edge);
        let (width, height) = ((self.width / square).max(1), (self.height / square).max(1));
        let mut data = Vec::with_capacity(width * height * 3);
        for y in 0..height {
            let mut sums = vec![[0_u32; 3]; width];
            let mut rows = 0;
            for row in (y * square..(y + 1) * square).take_while(|row| *row < self.height) {
                rows += 1;
                let start = row * self.width * 3;
                let row = &self.data[start..start + self.width * 3];
                for (sum, pixels) in sums.iter_mut().zip(row.chunks(square * 3)) {
                    for pixel in pixels.as_chunks::<3>().0 {
                        for (sum, value) in sum.iter_mut().zip(pixel) {
                            *sum += u32::from(*value);
                        }
                    }
                }
            }
            let columns = square.min(self.width) as u32;
            let count = columns * rows;
            data.extend(sums.iter().flatten().map(|sum| (sum / count) as u8));
        }
        Pixels {
            width,
            height,
            data,
        }
    }
}

/// How the camera was held, from the block of EXIF. 1 if it does not say.
fn orientation(exif: &[u8]) -> u16 {
    const TAG: u16 = 0x0112;
    find_orientation(exif, TAG).unwrap_or(1)
}

fn find_orientation(exif: &[u8], tag: u16) -> Option<u16> {
    let is_little = match exif.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let short = |place: usize| {
        let bytes = exif.get(place..place.checked_add(2)?)?.try_into().ok()?;
        Some(match is_little {
            true => u16::from_le_bytes(bytes),
            false => u16::from_be_bytes(bytes),
        })
    };
    let bytes = exif.get(4..8)?.try_into().ok()?;
    let list = match is_little {
        true => u32::from_le_bytes(bytes),
        false => u32::from_be_bytes(bytes),
    } as usize;
    let count = usize::from(short(list)?);
    let mut entries = (0..count).map_while(|index| list.checked_add(2 + index * 12));
    let entry = entries.find(|&entry| short(entry) == Some(tag))?;
    short(entry.checked_add(8)?)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const PLACE: &[u8] = b"48 degrees north";

    /// The upper left quarter is red, the rest is blue. With EXIF as a phone
    /// writes it, and with a secret in it.
    pub fn photo(width: usize, height: usize, orientation: u16) -> Vec<u8> {
        let mut data = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let is_red = x < width / 2 && y < height / 2;
                data.extend(if is_red { [250, 10, 10] } else { [10, 10, 250] });
            }
        }
        let mut exif = b"MM\0*\0\0\0\x08\0\x02".to_vec();
        exif.extend(*b"\x01\x0F\0\x02\0\0\0\x04abc\0");
        exif.extend(*b"\x01\x12\0\x03\0\0\0\x01");
        exif.extend(orientation.to_be_bytes());
        exif.extend([0; 6]);
        exif.extend(PLACE);
        let mut jpeg = Vec::new();
        let mut encoder = Encoder::new(&mut jpeg, 90);
        encoder.add_exif_metadata(&exif).unwrap();
        encoder
            .encode(&data, width as u16, height as u16, ColorType::Rgb)
            .unwrap();
        jpeg
    }

    fn contains(data: &[u8], part: &[u8]) -> bool {
        data.windows(part.len()).any(|window| window == part)
    }

    #[test]
    fn only_the_picture_leaves_the_pc() {
        let file = photo(640, 480, 1);
        assert!(contains(&file, PLACE) && contains(&file, b"Exif"));
        let jpeg = prepare(&file).unwrap().jpeg;
        assert!(!contains(&jpeg, PLACE) && !contains(&jpeg, b"Exif"));
        let picture = read(&jpeg).unwrap();
        assert_eq!((picture.width, picture.height), (640, 480));
    }

    #[test]
    fn a_large_photo_becomes_smaller() {
        let photo = prepare(&photo(4032, 3024, 1)).unwrap();
        assert!(photo.jpeg.len() <= MAX_PHOTO);
        let picture = read(&photo.jpeg).unwrap();
        assert_eq!((picture.width, picture.height), (2016, 1512));
        let preview = photo.preview;
        assert!(preview.width.max(preview.height) <= PREVIEW_EDGE);
        assert_eq!(preview.data.len(), preview.width * preview.height * 3);
    }

    /// Which corner is red after the photo was turned.
    #[test]
    fn a_photo_stands_as_it_was_taken() {
        for (orientation, is_right, is_down) in [
            (1, false, false),
            (2, true, false),
            (3, true, true),
            (4, false, true),
            (5, false, false),
            (6, true, false),
            (7, true, true),
            (8, false, true),
        ] {
            let picture = read(&photo(320, 160, orientation)).unwrap();
            let is_upright = orientation >= 5;
            let size = if is_upright { (160, 320) } else { (320, 160) };
            assert_eq!((picture.width, picture.height), size, "{orientation}");
            for (right, down) in [(false, false), (true, false), (false, true), (true, true)] {
                let x = if right { size.0 * 3 / 4 } else { size.0 / 4 };
                let y = if down { size.1 * 3 / 4 } else { size.1 / 4 };
                let is_red = picture.data[(y * size.0 + x) * 3] > 128;
                assert_eq!(
                    is_red,
                    (right, down) == (is_right, is_down),
                    "{orientation}"
                );
            }
        }
    }

    #[test]
    fn anything_else_is_refused() {
        let good = photo(64, 64, 1);
        for bad in [&b""[..], b"\xFF\xD8", b"%PDF-1.7", &[0; 5000]] {
            assert_eq!(prepare(bad), Err(Unreadable));
        }
        // Whatever comes from the stick, the cell goes on.
        for end in 0..good.len() {
            let _ = prepare(&good[..end]);
        }
        for place in 0..good.len() {
            let mut broken = good.clone();
            broken[place] ^= 0xFF;
            let _ = prepare(&broken);
        }
    }

    #[test]
    fn small_and_narrow_photos_have_a_preview() {
        for (width, height) in [(1, 1), (8, 900), (900, 8), (201, 201)] {
            let preview = prepare(&photo(width, height, 1)).unwrap().preview;
            assert!(preview.width >= 1 && preview.height >= 1);
            assert_eq!(preview.data.len(), preview.width * preview.height * 3);
        }
    }
}
