//! Reads what a camera of the standard class says about its pictures.

use alloc::vec::Vec;
use evolos_protocol::{CameraMode, MAX_MODES, PictureFormat};

/// Time is counted in steps of 100 ns.
const SECOND: u32 = 10_000_000;
/// More pictures than this only cost time.
const BEST_RATE: u32 = 30;

// Descriptors of USB
const INTERFACE: u8 = 4;
const ENDPOINT: u8 = 5;
/// Follows each endpoint of a USB 3 device.
const COMPANION: u8 = 0x30;
/// In the address of an endpoint.
const FROM_DEVICE: u8 = 0x80;

/// How to ask for one mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub mode: CameraMode,
    /// The numbers of the format and of the size.
    pub format: u8,
    pub frame: u8,
    /// Time from one picture to the next.
    pub interval: u32,
}

/// A setting of the interface, in which its endpoint has this much room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub number: u8,
    pub is_isochronous: bool,
    /// Most bytes at once.
    pub bytes: u32,
}

/// The first interface of a camera that has a mode for us.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pictures {
    /// The version of the standard, such as 0x0110.
    pub version: u16,
    pub interface: u8,
    pub endpoint: u8,
    pub choices: Vec<Choice>,
    pub settings: Vec<Setting>,
}

/// Splits a configuration into its descriptors, as long as they are whole.
fn descriptors(mut data: &[u8]) -> impl Iterator<Item = &[u8]> {
    core::iter::from_fn(move || {
        let length = usize::from(*data.first()?);
        let (first, rest) = data.split_at_checked(length)?;
        data = rest;
        (length > 2).then_some(first)
    })
}

/// An endpoint that can send pictures without an end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    pub interface: u8,
    pub setting: u8,
    pub endpoint: u8,
    pub is_isochronous: bool,
    /// Most bytes at once.
    pub bytes: u32,
}

/// Of a device of any class. Bulk works only in the setting that is on from the
/// beginning.
pub fn ways(configuration: &[u8]) -> Vec<Way> {
    let mut all: Vec<Way> = Vec::new();
    let mut place = (0, 0);
    let mut is_way = false;
    for descriptor in descriptors(configuration) {
        let was_way = core::mem::take(&mut is_way);
        match *descriptor {
            [_, INTERFACE, number, setting, ..] => place = (number, setting),
            [_, ENDPOINT, address, kind, low, high, ..] => {
                let is_isochronous = kind & 3 == 1;
                let is_bulk = kind & 3 == 2 && place.1 == 0;
                is_way = address & FROM_DEVICE != 0 && (is_isochronous || is_bulk);
                if is_way {
                    all.push(Way {
                        interface: place.0,
                        setting: place.1,
                        endpoint: address,
                        is_isochronous,
                        bytes: room([low, high]),
                    });
                }
            }
            [_, COMPANION, _, _, low, high, ..] if was_way => {
                let bytes = u32::from(u16::from_le_bytes([low, high]));
                let last = all.last_mut();
                if let Some(way) = last.filter(|it| it.is_isochronous && bytes != 0) {
                    way.bytes = bytes;
                }
            }
            _ => {}
        }
    }
    all.retain(|it| it.bytes != 0);
    all
}

/// At high speed, up to three packets at once.
fn room(size: [u8; 2]) -> u32 {
    let size = u32::from(u16::from_le_bytes(size));
    (size & 0x7FF) * ((size >> 11 & 3).min(2) + 1)
}

fn word(data: &[u8], place: usize) -> Option<u16> {
    data.get(place..)?
        .first_chunk()
        .copied()
        .map(u16::from_le_bytes)
}

fn long(data: &[u8], place: usize) -> Option<u32> {
    data.get(place..)?
        .first_chunk()
        .copied()
        .map(u32::from_le_bytes)
}

/// Four letters, and an end that all formats without compression share.
fn uncompressed(name: &[u8]) -> Option<PictureFormat> {
    const END: [u8; 12] = [0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71];
    match name.split_first_chunk()? {
        (b"YUY2", end) if end == END => Some(PictureFormat::Yuy2),
        (b"NV12", end) if end == END => Some(PictureFormat::Nv12),
        _ => None,
    }
}

/// The shortest interval that is not faster than the best rate, otherwise the
/// longest one.
fn interval(frame: &[u8]) -> Option<u32> {
    const BEST: u32 = SECOND / BEST_RATE;
    /// Some cameras round.
    const ALMOST: u32 = BEST - BEST / 100;
    let count = usize::from(*frame.get(25)?);
    if count == 0 {
        let (least, most) = (long(frame, 26)?, long(frame, 30)?);
        return (least != 0 && least <= most).then(|| BEST.clamp(least, most));
    }
    let all = || (0..count).filter_map(|index| long(frame, 26 + index * 4).filter(|&it| it != 0));
    all().filter(|&it| it >= ALMOST).min().or(all().max())
}

fn choice(format: (u8, PictureFormat), frame: &[u8]) -> Option<Choice> {
    let interval = interval(frame)?;
    let mode = CameraMode {
        width: word(frame, 5)?,
        height: word(frame, 7)?,
        format: format.1,
        rate: (SECOND.saturating_add(interval / 2) / interval).clamp(1, 255) as u8,
    };
    mode.is_usable().then_some(Choice {
        mode,
        format: format.0,
        frame: frame[3],
        interval,
    })
}

impl Pictures {
    pub fn read(configuration: &[u8]) -> Option<Pictures> {
        // The class for cameras and the two parts of a camera
        const VIDEO: u8 = 0x0E;
        const CONTROL: u8 = 1;
        const STREAMING: u8 = 2;
        // Descriptors of the class
        const OF_CLASS: u8 = 0x24;
        const HEADER: u8 = 1;
        const FORMAT_UNCOMPRESSED: u8 = 4;
        const FRAME_UNCOMPRESSED: u8 = 5;
        const FORMAT_MJPEG: u8 = 6;
        const FRAME_MJPEG: u8 = 7;
        const OLDEST: u16 = 0x0100;

        let mut version = OLDEST;
        let mut all: Vec<Pictures> = Vec::new();
        // What the next descriptors are about.
        let (mut part, mut setting, mut format) = (0, 0, None);
        let mut is_endpoint = false;
        for descriptor in descriptors(configuration) {
            let was_endpoint = core::mem::take(&mut is_endpoint);
            if let &[_, INTERFACE, number, new, _, class, subclass, ..] = descriptor {
                part = if class == VIDEO { subclass } else { 0 };
                (setting, format) = (new, None);
                if part == STREAMING && all.last().is_none_or(|it| it.interface != number) {
                    all.push(Pictures {
                        version,
                        interface: number,
                        endpoint: 0,
                        choices: Vec::new(),
                        settings: Vec::new(),
                    });
                }
                continue;
            }
            if let (CONTROL, [_, OF_CLASS, HEADER, ..]) = (part, descriptor) {
                version = word(descriptor, 3).unwrap_or(OLDEST).max(OLDEST);
            }
            let Some(pictures) = all.last_mut().filter(|_| part == STREAMING) else {
                continue;
            };
            match *descriptor {
                [_, OF_CLASS, HEADER, _, _, _, endpoint, ..] => pictures.endpoint = endpoint,
                [_, OF_CLASS, FORMAT_UNCOMPRESSED, number, _, ref about @ ..] => {
                    let known = about.get(..16).and_then(uncompressed);
                    format = known.map(|it| (number, it));
                }
                [_, OF_CLASS, FORMAT_MJPEG, number, ..] => {
                    format = Some((number, PictureFormat::Jpeg));
                }
                [_, OF_CLASS, FRAME_UNCOMPRESSED | FRAME_MJPEG, ..] => {
                    let choice = format.and_then(|format| choice(format, descriptor));
                    let has_room = pictures.choices.len() < MAX_MODES;
                    pictures.choices.extend(choice.filter(|_| has_room));
                }
                [_, ENDPOINT, address, kind, low, high, ..] if address == pictures.endpoint => {
                    pictures.settings.push(Setting {
                        number: setting,
                        is_isochronous: kind & 3 == 1,
                        bytes: room([low, high]),
                    });
                    is_endpoint = true;
                }
                [_, COMPANION, _, _, low, high, ..] if was_endpoint => {
                    let bytes = u32::from(u16::from_le_bytes([low, high]));
                    let last = pictures.settings.last_mut();
                    if let Some(setting) = last.filter(|it| it.is_isochronous && bytes != 0) {
                        setting.bytes = bytes;
                    }
                }
                _ => {}
            }
        }
        all.into_iter()
            .find(|it| !it.choices.is_empty() && it.settings.iter().any(|it| it.bytes != 0))
    }

    /// The smallest setting with room for so many bytes at once, otherwise the
    /// largest one.
    pub fn setting_for(&self, bytes: u32) -> Option<Setting> {
        let all = || self.settings.iter().copied().filter(|it| it.bytes != 0);
        all()
            .filter(|it| it.bytes >= bytes)
            .min_by_key(|it| it.bytes)
            .or(all().max_by_key(|it| it.bytes))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const YUY2: &[u8] = b"YUY2\0\0\x10\0\x80\0\0\xAA\0\x38\x9B\x71";
    const NV12: &[u8] = b"NV12\0\0\x10\0\x80\0\0\xAA\0\x38\x9B\x71";
    const H264: &[u8] = b"H264\0\0\x10\0\x80\0\0\xAA\0\x38\x9B\x71";

    /// Adds the length.
    fn descriptor(content: &[u8]) -> Vec<u8> {
        [&[content.len() as u8 + 1], content].concat()
    }

    fn interface(number: u8, setting: u8, subclass: u8) -> Vec<u8> {
        descriptor(&[4, number, setting, 1, 0x0E, subclass, 0, 0])
    }

    fn frame(kind: u8, number: u8, (width, height): (u16, u16), times: &[u32]) -> Vec<u8> {
        let mut all = vec![0x24, kind, number, 0];
        all.extend(width.to_le_bytes());
        all.extend(height.to_le_bytes());
        all.extend([0; 16]);
        all.push(if times.len() == 3 && times[2] == 1 {
            0
        } else {
            times.len() as u8
        });
        all.extend(times.iter().flat_map(|it| it.to_le_bytes()));
        descriptor(&all)
    }

    fn uncompressed(number: u8, name: &[u8]) -> Vec<u8> {
        let head = [0x24, 4, number, 2];
        descriptor(&[&head, name, &[16, 1, 0, 0, 0, 0]].concat())
    }

    fn endpoint(address: u8, kind: u8, size: u16) -> Vec<u8> {
        let [low, high] = size.to_le_bytes();
        descriptor(&[5, address, kind, low, high, 1])
    }

    /// A camera like many: a microphone, two formats and four settings.
    pub fn usual(version: u16) -> Vec<u8> {
        let [low, high] = version.to_le_bytes();
        [
            descriptor(&[2, 0, 0, 4, 1, 0, 0x80, 250]),
            interface(0, 0, 1),
            descriptor(&[0x24, 1, low, high, 80, 0, 0, 0, 0, 0, 1, 1]),
            endpoint(0x83, 3, 16),
            interface(1, 0, 2),
            descriptor(&[0x24, 1, 2, 200, 0, 0x81, 0, 3, 0, 0, 0, 1, 0, 0]),
            uncompressed(1, YUY2),
            frame(5, 1, (640, 480), &[333_333, 666_666]),
            frame(5, 2, (1920, 1200), &[2_000_000]),
            frame(5, 3, (1280, 720), &[1_000_000, 2_000_000]),
            descriptor(&[0x24, 0x0D, 1, 1, 4]),
            descriptor(&[0x24, 6, 2, 2, 1, 1, 0, 0, 0, 0]),
            frame(7, 1, (1280, 720), &[333_333, 166_666, 400_000]),
            frame(7, 2, (1920, 1080), &[333_330, 10_000_000, 1]),
            interface(1, 1, 2),
            endpoint(0x81, 5, 192),
            interface(1, 2, 2),
            endpoint(0x81, 5, 1024),
            interface(1, 3, 2),
            endpoint(0x81, 5, 1024 | 2 << 11),
            // Its microphone
            descriptor(&[4, 2, 0, 0, 1, 1, 0, 0]),
            descriptor(&[0x24, 1, 0, 1, 30, 0, 1, 3]),
            descriptor(&[4, 3, 1, 1, 1, 2, 0, 0]),
            endpoint(0x81, 5, 100),
        ]
        .concat()
    }

    fn mode(width: u16, height: u16, format: PictureFormat, rate: u8) -> CameraMode {
        CameraMode {
            width,
            height,
            format,
            rate,
        }
    }

    #[test]
    fn a_usual_camera_is_understood() {
        use PictureFormat::{Jpeg, Yuy2};
        let all = Pictures::read(&usual(0x0110)).unwrap();
        assert_eq!(
            (all.version, all.interface, all.endpoint),
            (0x0110, 1, 0x81)
        );
        let modes: Vec<_> = all.choices.iter().map(|it| it.mode).collect();
        let right = [
            mode(640, 480, Yuy2, 30),
            mode(1280, 720, Yuy2, 10),
            mode(1280, 720, Jpeg, 30),
            mode(1920, 1080, Jpeg, 30),
        ];
        assert_eq!(modes, right, "the larger one needs too much memory");
        let numbers = all.choices.iter().map(|it| (it.format, it.frame));
        assert!(numbers.eq([(1, 1), (1, 3), (2, 1), (2, 2)]));
        let intervals = all.choices.iter().map(|it| it.interval);
        assert!(intervals.eq([333_333, 1_000_000, 333_333, 333_333]));
        let settings = all.settings.iter().map(|it| (it.number, it.bytes));
        assert!(settings.eq([(1, 192), (2, 1024), (3, 3072)]));
        assert!(all.settings.iter().all(|it| it.is_isochronous));
    }

    #[test]
    fn the_smallest_setting_with_enough_room_is_chosen() {
        let all = Pictures::read(&usual(0x0100)).unwrap();
        let number = |bytes| all.setting_for(bytes).unwrap().number;
        assert_eq!([0, 192, 193, 1024, 3000].map(number), [1, 1, 2, 2, 3]);
        assert_eq!(number(9999), 3, "nothing has more");
    }

    #[test]
    fn a_camera_with_usb_3_says_more_about_its_endpoint() {
        let mut data = [
            interface(1, 0, 2),
            descriptor(&[0x24, 1, 1, 0, 0, 0x82, 0, 3, 0, 0, 0, 1, 0]),
            uncompressed(4, NV12),
            frame(5, 7, (640, 480), &[166_666]),
        ]
        .concat();
        let mut isochronous = data.clone();
        data.extend(endpoint(0x82, 2, 1024));
        data.extend(descriptor(&[0x30, 15, 0, 0, 0]));
        let bulk = Pictures::read(&data).unwrap();
        let right = Setting {
            number: 0,
            is_isochronous: false,
            bytes: 1024,
        };
        assert_eq!(bulk.settings, [right]);
        assert_eq!((bulk.choices[0].format, bulk.choices[0].frame), (4, 7));
        assert_eq!(
            bulk.choices[0].mode,
            mode(640, 480, PictureFormat::Nv12, 60),
            "it has nothing slower"
        );

        isochronous.extend(interface(1, 1, 2));
        isochronous.extend(endpoint(0x82, 5, 1024));
        isochronous.extend(descriptor(&[0x30, 3, 1, 0, 0x20]));
        let all = Pictures::read(&isochronous).unwrap();
        assert_eq!((all.settings[0].number, all.settings[0].bytes), (1, 0x2000));
    }

    #[test]
    fn every_way_for_pictures_is_found() {
        let own = |number, setting| descriptor(&[4, number, setting, 1, 0xFF, 0, 0, 0]);
        let all = [
            own(0, 0),
            endpoint(0x83, 3, 16),
            endpoint(0x02, 2, 512),
            endpoint(0x82, 2, 512),
            endpoint(0x81, 1, 0),
            own(0, 1),
            endpoint(0x82, 2, 512),
            endpoint(0x81, 1, 1023),
            own(2, 3),
            endpoint(0x84, 1, 1024 | 1 << 11),
            descriptor(&[0x30, 3, 0, 0, 0x20]),
        ];
        let ways = ways(&all.concat());
        let short = |it: &Way| (it.interface, it.setting, it.endpoint, it.bytes);
        let found: Vec<_> = ways.iter().map(short).collect();
        let right = [(0, 0, 0x82, 512), (0, 1, 0x81, 1023), (2, 3, 0x84, 0x2000)];
        assert_eq!(found, right);
        let kinds = ways.iter().map(|it| it.is_isochronous);
        assert!(kinds.eq([false, true, true]));
    }

    #[test]
    fn the_first_interface_with_a_known_format_counts() {
        let of = |number, name| {
            [
                interface(number, 0, 2),
                descriptor(&[0x24, 1, 1, 0, 0, 0x80 | number, 0, 3, 0, 0, 0, 1, 0]),
                uncompressed(1, name),
                frame(5, 1, (640, 480), &[333_333]),
                endpoint(0x80 | number, 2, 512),
            ]
            .concat()
        };
        assert_eq!(Pictures::read(&of(1, H264)), None);
        let all = Pictures::read(&[of(1, H264), of(2, NV12)].concat()).unwrap();
        assert_eq!((all.interface, all.endpoint), (2, 0x82));
    }

    #[test]
    fn broken_descriptions_do_no_harm() {
        let usual = usual(0x0150);
        for length in 0..usual.len() {
            let _ = Pictures::read(&usual[..length]);
        }
        // A simple random number for each place.
        let mut random = 1u32;
        for _ in 0..20_000 {
            let mut data = usual.clone();
            for _ in 0..3 {
                random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let place = random as usize / 7 % data.len();
                data[place] = (random >> 24) as u8;
            }
            if let Some(all) = Pictures::read(&data) {
                assert!(all.setting_for(random).is_some());
                assert!(all.choices.iter().all(|it| it.mode.is_usable()));
            }
        }
        assert_eq!(Pictures::read(&[0; 64]), None);
    }
}
