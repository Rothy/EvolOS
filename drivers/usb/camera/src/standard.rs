//! Cameras of the standard class for video, versions 1.0, 1.1 and 1.5.

use alloc::{vec, vec::Vec};
use evolos_protocol::{CameraMode, UsbProblem};

use crate::{
    descriptor::Pictures,
    model::{Device, Model, Piece, Source},
    picture::Picture,
};

// Requests of the class to an interface
const TELL: u8 = 0x21;
const ASK: u8 = 0xA1;
const SET_CURRENT: u8 = 0x01;
const GET_CURRENT: u8 = 0x81;
// What they are about
const PROBE: u16 = 0x0100;
const COMMIT: u16 = 0x0200;

/// In the head of a payload: changes with each picture.
const TURN: u8 = 1 << 0;
/// The last payload of its picture.
const END: u8 = 1 << 1;
/// The camera could not send everything.
const ERROR: u8 = 1 << 6;

pub struct Standard {
    pictures: Pictures,
    /// Of the last payload.
    turn: Option<u8>,
    is_end: bool,
}

impl Standard {
    pub fn read(configuration: &[u8]) -> Option<Standard> {
        Some(Standard {
            pictures: Pictures::read(configuration)?,
            turn: None,
            is_end: false,
        })
    }

    /// Bytes of a proposal. Each version has added some.
    fn length(&self) -> usize {
        match self.pictures.version {
            ..0x0110 => 26,
            0x0110..0x0150 => 34,
            _ => 48,
        }
    }
}

impl Model for Standard {
    fn modes(&self) -> Vec<CameraMode> {
        self.pictures.choices.iter().map(|it| it.mode).collect()
    }

    /// Proposes a mode, reads what the camera makes of it and agrees.
    fn start(&mut self, device: &mut dyn Device, mode: usize) -> Result<Source, UsbProblem> {
        /// The camera should keep the interval and may choose the rest.
        const KEEP_INTERVAL: u8 = 1;
        let choice = self.pictures.choices.get(mode).ok_or(UsbProblem::Wrong)?;
        let interface = self.pictures.interface;
        let mut proposal = vec![0; self.length()];
        proposal[0] = KEEP_INTERVAL;
        proposal[2] = choice.format;
        proposal[3] = choice.frame;
        proposal[4..8].copy_from_slice(&choice.interval.to_le_bytes());
        device.tell(TELL, SET_CURRENT, PROBE, interface.into(), &proposal)?;

        let length = proposal.len() as u16;
        let agreed = device.ask(ASK, GET_CURRENT, PROBE, interface.into(), length)?;
        let is_same = agreed.get(2..4) == Some(&[choice.format, choice.frame]);
        let payload = agreed.get(22..).and_then(|rest| rest.first_chunk());
        let payload = u32::from_le_bytes(*payload.filter(|_| is_same).ok_or(UsbProblem::Refused)?);
        device.tell(TELL, SET_CURRENT, COMMIT, interface.into(), &agreed)?;

        let setting = self.pictures.setting_for(payload);
        let setting = setting.ok_or(UsbProblem::Refused)?;
        (self.turn, self.is_end) = (None, false);
        Ok(Source {
            interface,
            setting: setting.number,
            endpoint: self.pictures.endpoint,
            payload: (!setting.is_isochronous).then_some(payload),
        })
    }

    fn read(&mut self, piece: Piece, picture: &mut Picture) {
        let mut bytes = piece.bytes;
        if piece.is_first {
            // Nothing was ready in time.
            if bytes.is_empty() {
                return;
            }
            let head = bytes.get(1).zip(bytes.split_at_checked(bytes[0].into()));
            let Some((&flags, (_, content))) = head.filter(|_| bytes[0] >= 2) else {
                self.is_end = false;
                return picture.spoil();
            };
            let turn = flags & TURN;
            if self.turn.replace(turn).is_some_and(|last| last != turn) {
                picture.finish();
            }
            if flags & ERROR != 0 {
                picture.spoil();
            }
            self.is_end = flags & END != 0;
            bytes = content;
        }
        picture.add(bytes);
        if piece.is_last && core::mem::take(&mut self.is_end) {
            picture.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{descriptor::tests::usual, picture::tests::empty};
    use evolos_protocol::PictureFormat;

    /// Answers like a camera, and remembers what it was told.
    #[derive(Default)]
    struct Fake {
        told: Vec<(u16, Vec<u8>)>,
        payload: u32,
        /// It takes another size instead.
        frame: Option<u8>,
    }

    impl Device for Fake {
        fn ask(
            &mut self,
            kind: u8,
            request: u8,
            value: u16,
            index: u16,
            length: u16,
        ) -> Result<Vec<u8>, UsbProblem> {
            assert_eq!((kind, request, value, index), (0xA1, 0x81, 0x0100, 1));
            let (_, mut agreed) = self.told.last().unwrap().clone();
            assert_eq!(usize::from(length), agreed.len());
            agreed[3] = self.frame.unwrap_or(agreed[3]);
            agreed[22..26].copy_from_slice(&self.payload.to_le_bytes());
            Ok(agreed)
        }

        fn tell(
            &mut self,
            kind: u8,
            request: u8,
            value: u16,
            index: u16,
            data: &[u8],
        ) -> Result<(), UsbProblem> {
            assert_eq!((kind, request, index), (0x21, 0x01, 1));
            self.told.push((value, data.into()));
            Ok(())
        }
    }

    #[test]
    fn camera_and_driver_agree_on_a_mode() {
        for (version, length) in [(0x0100, 26), (0x0110, 34), (0x0150, 48)] {
            let mut camera = Standard::read(&usual(version)).unwrap();
            let mut device = Fake {
                payload: 800,
                ..Fake::default()
            };
            let source = camera.start(&mut device, 1).unwrap();
            let right = Source {
                interface: 1,
                setting: 2,
                endpoint: 0x81,
                payload: None,
            };
            assert_eq!(source, right);
            let [(0x0100, proposal), (0x0200, agreed)] = device.told.as_slice() else {
                panic!("{:?}", device.told);
            };
            assert_eq!((proposal.len(), agreed.len()), (length, length));
            assert_eq!(proposal[..8], [1, 0, 1, 3, 0x40, 0x42, 0x0F, 0]);
            assert!(proposal[8..].iter().all(|&it| it == 0));
            assert_eq!(agreed[22..26], [0x20, 3, 0, 0]);
        }
    }

    #[test]
    fn another_mode_than_the_chosen_one_is_refused() {
        let mut camera = Standard::read(&usual(0x0100)).unwrap();
        let mut device = Fake {
            frame: Some(2),
            ..Fake::default()
        };
        let result = camera.start(&mut device, 0);
        assert_eq!(result, Err(UsbProblem::Refused));
        assert_eq!(device.told.len(), 1, "nothing was agreed");
        let result = camera.start(&mut device, 9);
        assert_eq!(result, Err(UsbProblem::Wrong));
    }

    struct Test {
        camera: Standard,
        picture: Picture,
    }

    impl Test {
        fn new() -> Test {
            let mut picture = empty();
            picture.begin(&CameraMode {
                width: 2,
                height: 2,
                format: PictureFormat::Yuy2,
                rate: 30,
            });
            let camera = Standard::read(&usual(0x0100)).unwrap();
            Test { camera, picture }
        }

        fn packet(&mut self, bytes: &[u8]) {
            self.piece(bytes, true, true);
        }

        fn piece(&mut self, bytes: &[u8], is_first: bool, is_last: bool) {
            let piece = Piece {
                bytes,
                is_first,
                is_last,
            };
            self.camera.read(piece, &mut self.picture);
        }

        fn taken(&mut self) -> Vec<u8> {
            let mut all = Vec::new();
            self.picture.take(|bytes| all = bytes.into());
            all
        }
    }

    #[test]
    fn a_picture_ends_with_its_mark() {
        let mut test = Test::new();
        test.packet(&[2, 0, 1, 2, 3]);
        test.packet(&[]);
        test.packet(&[4, 0, 9, 9]);
        test.packet(&[4, 0, 9, 9, 4, 5, 6, 7]);
        assert_eq!(test.taken(), []);
        test.packet(&[2, END, 8]);
        assert_eq!(test.taken(), [1, 2, 3, 4, 5, 6, 7, 8]);
        test.packet(&[2, TURN, 1, 1, 1, 1, 1, 1, 1, 1]);
        test.packet(&[2, TURN | END]);
        assert_eq!(test.taken(), [1; 8]);
    }

    #[test]
    fn without_a_mark_the_next_picture_ends_it() {
        let mut test = Test::new();
        test.packet(&[2, TURN, 1, 1, 1, 1, 1, 1, 1, 1]);
        assert_eq!(test.taken(), []);
        test.packet(&[2, 0, 2]);
        assert_eq!(test.taken(), [1; 8]);
        test.packet(&[2, 0, 2, 2, 2, 2, 2, 2, 2]);
        test.packet(&[2, TURN]);
        assert_eq!(test.taken(), [2; 8]);
    }

    #[test]
    fn broken_payloads_spoil_only_their_picture() {
        for broken in [
            &[2, ERROR, 1, 1, 1, 1][..],
            &[1, 0, 1, 1, 1, 1],
            &[7, 0, 1, 1, 1, 1],
            &[2],
        ] {
            let mut test = Test::new();
            test.packet(&[2, 0, 1, 1, 1, 1]);
            test.packet(broken);
            test.packet(&[2, END, 1, 1, 1, 1]);
            assert_eq!(test.taken(), [], "{broken:?}");
            test.packet(&[2, TURN | END, 2, 2, 2, 2, 2, 2, 2, 2]);
            assert_eq!(test.taken(), [2; 8]);
        }
    }

    #[test]
    fn a_payload_can_come_in_pieces() {
        let mut test = Test::new();
        test.piece(&[2, END, 1, 2], true, false);
        test.piece(&[3, 4, 5, 6], false, false);
        assert_eq!(test.taken(), []);
        test.piece(&[7, 8], false, true);
        assert_eq!(test.taken(), [1, 2, 3, 4, 5, 6, 7, 8]);
        test.piece(&[2, TURN, 1, 2, 3, 4, 5, 6, 7], true, true);
        test.piece(&[2, TURN | END, 8], true, false);
        test.piece(&[], false, true);
        assert_eq!(test.taken(), [1, 2, 3, 4, 5, 6, 7, 8]);
    }
}
