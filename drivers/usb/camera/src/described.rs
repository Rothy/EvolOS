//! Puts pictures together after a description, for cameras that do not follow
//! the standard. It also remembers what arrived, to say what does not fit.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{CameraMode, PictureFormat};

use crate::{
    model::Piece,
    picture::{JPEG, Picture},
};

/// How many bytes are in front of the content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    Bytes(usize),
    /// The byte at this place says it.
    SaidAt(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sign {
    /// One of these bits is set.
    Bits(u8),
    Bytes(Vec<u8>),
}

/// What marks a packet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub place: usize,
    pub sign: Sign,
    /// If only marked packets have this head.
    pub head: Option<Head>,
}

/// What the packets of a camera look like. For an endpoint of the kind bulk, a
/// packet is all that the camera sends in one go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub head: Head,
    /// The packet begins a picture.
    pub first: Option<Mark>,
    /// The packet ends a picture.
    pub last: Option<Mark>,
    /// The bits of the byte at this place that change with each picture.
    pub turn: Option<(usize, u8)>,
    /// Something of the picture is missing.
    pub error: Option<Mark>,
    /// Bytes that belong in front of each picture, but do not come from the camera.
    pub before: Vec<u8>,
}

/// How the end of a picture shows without marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unmarked {
    No,
    /// The next one begins like a JPEG file.
    Jpeg,
    /// Each packet is one picture.
    Packet,
}

/// How many beginnings of packets the report shows.
const SAMPLES: usize = 5;
const SAMPLE: usize = 16;

pub struct Described {
    layout: Layout,
    mode: CameraMode,
    unmarked: Unmarked,
    turn: Option<u8>,
    is_last: bool,
    /// Nothing of the next picture has arrived.
    is_new: bool,
    /// Nobody knows where the first picture began.
    is_begun: bool,
    packets: u32,
    bytes: u64,
    samples: Vec<Vec<u8>>,
    ends: u32,
    /// Bytes of the picture that arrives and of the last one.
    now: usize,
    last: usize,
}

impl Mark {
    fn is_in(&self, bytes: &[u8]) -> bool {
        let rest = bytes.get(self.place..).unwrap_or_default();
        match &self.sign {
            Sign::Bits(bits) => rest.first().is_some_and(|byte| byte & bits != 0),
            Sign::Bytes(sign) => rest.starts_with(sign),
        }
    }
}

impl Head {
    fn bytes(self, packet: &[u8]) -> Option<usize> {
        match self {
            Head::Bytes(bytes) => Some(bytes),
            Head::SaidAt(place) => packet.get(place).map(|&bytes| bytes.into()),
        }
    }
}

impl Described {
    /// `is_split` if packets arrive that are smaller than a picture. `None` if
    /// nothing says where a picture ends.
    pub fn new(layout: Layout, mode: CameraMode, is_split: bool) -> Option<Described> {
        let has_mark = layout.first.is_some() || layout.last.is_some() || layout.turn.is_some();
        let is_jpeg = mode.format == PictureFormat::Jpeg && layout.before.is_empty();
        let unmarked = match (has_mark, is_jpeg) {
            (true, _) => Unmarked::No,
            (false, true) => Unmarked::Jpeg,
            (false, false) if is_split => return None,
            (false, false) => Unmarked::Packet,
        };
        Some(Described {
            layout,
            mode,
            unmarked,
            turn: None,
            is_last: false,
            is_new: true,
            is_begun: false,
            packets: 0,
            bytes: 0,
            samples: Vec::new(),
            ends: 0,
            now: 0,
            last: 0,
        })
    }

    pub fn read(&mut self, piece: Piece, picture: &mut Picture) {
        let mut bytes = piece.bytes;
        self.bytes += bytes.len() as u64;
        if piece.is_first {
            if bytes.is_empty() {
                return;
            }
            self.packets = self.packets.saturating_add(1);
            self.remember(bytes);
            let Some(content) = self.open(bytes, picture) else {
                self.is_last = false;
                return picture.spoil();
            };
            bytes = content;
        }
        if !bytes.is_empty() && core::mem::take(&mut self.is_new) {
            picture.add(&self.layout.before);
        }
        picture.add(bytes);
        self.now += bytes.len();
        let is_end = self.is_last || self.unmarked == Unmarked::Packet;
        if piece.is_last && is_end {
            self.is_last = false;
            self.finish(picture);
        }
    }

    /// Looks at the head of a packet. Returns what follows it.
    fn open<'a>(&mut self, packet: &'a [u8], picture: &mut Picture) -> Option<&'a [u8]> {
        let layout = &self.layout;
        let has = |mark: &Option<Mark>| mark.as_ref().is_some_and(|mark| mark.is_in(packet));
        let is_first = has(&layout.first);
        let is_last = has(&layout.last);
        let is_wrong = has(&layout.error);
        let turn = layout
            .turn
            .and_then(|(place, bits)| Some(packet.get(place)? & bits));
        let own = |is_there: bool, mark: &Option<Mark>| {
            let mark = mark.as_ref().filter(|_| is_there);
            mark.and_then(|mark| mark.head)
        };
        let own = own(is_first, &layout.first).or(own(is_last, &layout.last));
        let head = own.unwrap_or(layout.head).bytes(packet);
        let content = head.and_then(|head| packet.get(head..));

        let has_turned = turn.is_some() && self.turn.is_some() && turn != self.turn;
        self.turn = turn.or(self.turn);
        let begins = match self.unmarked {
            Unmarked::No => false,
            Unmarked::Jpeg => content.is_some_and(|content| content.starts_with(&JPEG)),
            // The end of the last one got lost.
            Unmarked::Packet => self.now != 0,
        };
        if is_first || has_turned || begins {
            self.finish(picture);
        } else if !self.is_begun && self.unmarked != Unmarked::Packet {
            picture.spoil();
        }
        self.is_begun = true;
        if is_wrong {
            picture.spoil();
        }
        self.is_last = is_last;
        content
    }

    fn finish(&mut self, picture: &mut Picture) {
        picture.finish();
        if self.now != 0 {
            self.ends = self.ends.saturating_add(1);
            self.last = self.now + self.layout.before.len();
        }
        self.now = 0;
        self.is_new = true;
    }

    fn remember(&mut self, packet: &[u8]) {
        const HEAD: usize = 4;
        let sample = &packet[..packet.len().min(SAMPLE)];
        let head = &sample[..sample.len().min(HEAD)];
        let is_known = self.samples.iter().any(|known| known.starts_with(head));
        if self.samples.len() < SAMPLES && !is_known {
            self.samples.push(sample.into());
        }
    }

    /// What arrived, in whole sentences.
    pub fn report(&self) -> String {
        if self.packets == 0 {
            return "The camera sent nothing.".into();
        }
        let (packets, bytes) = (self.packets, self.bytes);
        let mut text = format!("The camera sent {packets} packets with {bytes} bytes. ");
        let mode = &self.mode;
        let (ends, last) = (self.ends, self.last);
        text += &match mode.format.bytes(mode.width, mode.height) {
            _ if ends == 0 => "No picture ended.".into(),
            Some(needed) => {
                format!(
                    "{ends} pictures ended, the last one with {last} bytes instead of {needed}."
                )
            }
            None => format!("{ends} pictures ended, the last one with {last} bytes."),
        };
        text += " Packets begin with: ";
        let hex = |byte: &u8| format!("{byte:02X}");
        let sample = |all: &Vec<u8>| all.iter().map(hex).collect::<Vec<_>>().join(" ");
        text += &self
            .samples
            .iter()
            .map(sample)
            .collect::<Vec<_>>()
            .join(", ");
        text.push('.');
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::picture::tests::empty;

    const PLAIN: Layout = Layout {
        head: Head::Bytes(0),
        first: None,
        last: None,
        turn: None,
        error: None,
        before: Vec::new(),
    };

    fn bits(place: usize, bits: u8) -> Option<Mark> {
        let sign = Sign::Bits(bits);
        Some(Mark {
            place,
            sign,
            head: None,
        })
    }

    struct Test {
        camera: Described,
        picture: Picture,
    }

    impl Test {
        /// Pictures of 8 bytes, or of any size as JPEG.
        fn new(layout: Layout, format: PictureFormat) -> Test {
            let mode = CameraMode {
                width: 2,
                height: 2,
                format,
                rate: 30,
            };
            let mut picture = empty();
            picture.begin(&mode);
            let camera = Described::new(layout, mode, true).unwrap();
            Test { camera, picture }
        }

        fn packet(&mut self, bytes: &[u8]) -> Option<Vec<u8>> {
            self.piece(bytes, true, true)
        }

        fn piece(&mut self, bytes: &[u8], is_first: bool, is_last: bool) -> Option<Vec<u8>> {
            let piece = Piece {
                bytes,
                is_first,
                is_last,
            };
            self.camera.read(piece, &mut self.picture);
            let mut all = None;
            self.picture.take(|bytes| all = Some(bytes.into()));
            all
        }
    }

    #[test]
    fn the_last_packet_has_a_mark() {
        let head = Head::SaidAt(0);
        let layout = Layout {
            head,
            last: bits(1, 2),
            error: bits(1, 0x40),
            ..PLAIN
        };
        let mut test = Test::new(layout, PictureFormat::Yuy2);
        assert_eq!(test.packet(&[2, 2, 9, 9]), None, "it began before");
        assert_eq!(test.packet(&[2, 0, 1, 2, 3, 4]), None);
        assert_eq!(test.packet(&[]), None);
        assert_eq!(test.packet(&[3, 2, 0, 5, 6, 7, 8]), Some((1..9).collect()));
        assert_eq!(test.packet(&[2, 0x40, 1, 2, 3, 4]), None);
        assert_eq!(
            test.packet(&[2, 2, 1, 2, 3, 4]),
            None,
            "something is missing"
        );
        assert_eq!(test.packet(&[9, 0, 1, 2, 3, 4]), None);
        assert_eq!(
            test.packet(&[2, 2, 1, 2, 3, 4]),
            None,
            "the head is too long"
        );
        // One go in several pieces
        assert_eq!(test.piece(&[2, 2, 1, 2], true, false), None);
        assert_eq!(test.piece(&[2, 2, 1, 2], false, false), None);
        assert_eq!(
            test.piece(&[7, 8], false, true),
            Some(vec![1, 2, 2, 2, 1, 2, 7, 8])
        );
    }

    #[test]
    fn only_the_first_packet_has_a_head() {
        let sign = Sign::Bytes(vec![0xFF, 0xFF, 0x50]);
        let first = Some(Mark {
            place: 0,
            sign,
            head: Some(Head::Bytes(5)),
        });
        let mut test = Test::new(Layout { first, ..PLAIN }, PictureFormat::Yuy2);
        assert_eq!(test.packet(&[7; 6]), None);
        assert_eq!(
            test.packet(&[0xFF, 0xFF, 0x50, 0, 0, 1, 2]),
            None,
            "it began before"
        );
        assert_eq!(test.packet(&[0xFF, 0xFF, 3, 4, 5, 6]), None);
        let next = [0xFF, 0xFF, 0x50, 0, 0];
        assert_eq!(test.packet(&next), Some(vec![1, 2, 0xFF, 0xFF, 3, 4, 5, 6]));
        assert_eq!(test.packet(&[1, 2, 3]), None);
        assert_eq!(test.packet(&next), None, "it is too short");
    }

    #[test]
    fn a_number_changes_with_each_picture() {
        let layout = Layout {
            head: Head::Bytes(1),
            turn: Some((0, 0x0F)),
            ..PLAIN
        };
        let mut test = Test::new(layout, PictureFormat::Yuy2);
        let mut seen = 0;
        for number in 1..6 {
            for half in 0..2 {
                let packet = [number | half << 4, number, number, number, number];
                if let Some(picture) = test.packet(&packet) {
                    seen += 1;
                    assert_eq!(picture, [number - 1; 8]);
                }
            }
        }
        assert_eq!(seen, 3, "nobody knows whether the first one was whole");
    }

    #[test]
    fn a_jpeg_shows_where_it_begins() {
        let mut test = Test::new(PLAIN, PictureFormat::Jpeg);
        assert_eq!(test.packet(&[1, 2]), None);
        assert_eq!(test.packet(&[0xFF, 0xD8, 3]), None);
        assert_eq!(test.packet(&[4]), None);
        assert_eq!(test.packet(&[0xFF, 0xD8, 5]), Some(vec![0xFF, 0xD8, 3, 4]));
    }

    #[test]
    fn a_camera_can_leave_out_the_beginning_of_a_jpeg() {
        let before = vec![0xFF, 0xD8, 0xFF];
        let layout = Layout {
            last: bits(0, 1),
            head: Head::Bytes(1),
            before,
            ..PLAIN
        };
        let mut test = Test::new(layout, PictureFormat::Jpeg);
        assert_eq!(test.packet(&[1, 9]), None, "it began before");
        assert_eq!(test.packet(&[0, 7]), None);
        assert_eq!(test.packet(&[1, 8]), Some(vec![0xFF, 0xD8, 0xFF, 7, 8]));
        assert_eq!(test.packet(&[1, 9]), Some(vec![0xFF, 0xD8, 0xFF, 9]));
    }

    #[test]
    fn without_a_mark_each_go_is_a_picture() {
        let mode = CameraMode {
            width: 2,
            height: 2,
            format: PictureFormat::Yuy2,
            rate: 30,
        };
        assert!(Described::new(PLAIN, mode, true).is_none());
        let mut test = Test::new(PLAIN, PictureFormat::Jpeg);
        test.picture.begin(&mode);
        test.camera = Described::new(PLAIN, mode, false).unwrap();
        assert_eq!(test.piece(&[1; 4], true, false), None);
        assert_eq!(test.piece(&[1; 4], false, true), Some(vec![1; 8]));
        test.piece(&[2; 4], true, false);
        test.picture.spoil();
        assert_eq!(
            test.packet(&[3; 8]),
            Some(vec![3; 8]),
            "the last one is lost"
        );
    }

    #[test]
    fn what_arrived_is_said() {
        let layout = Layout {
            last: bits(1, 2),
            head: Head::Bytes(2),
            ..PLAIN
        };
        let mut test = Test::new(layout, PictureFormat::Yuy2);
        assert_eq!(test.camera.report(), "The camera sent nothing.");
        test.packet(&[2, 1, 0]);
        let text = test.camera.report();
        assert!(text.contains(" No picture ended. "), "{text}");
        test.packet(&[2, 2, 0, 0, 0]);
        test.packet(&[2, 1, 0, 0, 5]);
        assert_eq!(
            test.camera.report(),
            "The camera sent 3 packets with 13 bytes. 1 pictures ended, the last one with 4 \
             bytes instead of 8. Packets begin with: 02 01 00, 02 02 00 00 00, 02 01 00 00 05."
        );
    }
}
