use super::*;
use crate::picture::tests::empty;
use evolos_protocol::PictureFormat;

/// What a camera with a protocol of its own needs: it begins each picture with
/// a packet that says so.
struct Own;

impl Model for Own {
    fn modes(&self) -> Vec<CameraMode> {
        let mode = |width| CameraMode {
            width,
            height: 2,
            format: PictureFormat::Yuy2,
            rate: 15,
        };
        vec![mode(2), mode(4)]
    }

    fn start(&mut self, device: &mut dyn Device, mode: usize) -> Result<Source, UsbProblem> {
        device.tell(0x40, 0xB0, mode as u16, 0, &[1])?;
        Ok(Source {
            interface: 0,
            setting: 0,
            endpoint: 0x82,
            payload: (mode == 1).then_some(20),
        })
    }

    fn read(&mut self, piece: Piece, picture: &mut Picture) {
        match piece.bytes {
            b"new" => picture.finish(),
            bytes => picture.add(bytes),
        }
    }

    fn stop(&mut self, device: &mut dyn Device) {
        let _ = device.tell(0x40, 0xB1, 0, 0, &[]);
    }
}

/// What was asked of the camera, in short.
#[derive(Default)]
struct Fake {
    log: Vec<String>,
    is_crowded: bool,
}

impl Device for Fake {
    fn ask(&mut self, _: u8, _: u8, _: u16, _: u16, _: u16) -> Result<Vec<u8>, UsbProblem> {
        Err(UsbProblem::Refused)
    }

    fn tell(&mut self, _: u8, request: u8, value: u16, _: u16, _: &[u8]) -> Result<(), UsbProblem> {
        self.log.push(format!("{request:X} {value}"));
        Ok(())
    }
}

impl Bus for Fake {
    fn stream(&mut self, source: &Source) -> Result<(), UsbProblem> {
        if self.is_crowded {
            return Err(UsbProblem::Crowded);
        }
        self.log.push(format!("stream {:X}", source.endpoint));
        Ok(())
    }

    fn quiet(&mut self, source: &Source) {
        self.log.push(format!("quiet {:X}", source.endpoint));
    }
}

struct Test {
    camera: Camera,
    bus: Fake,
    now: Duration,
}

impl Test {
    fn new() -> Test {
        Test {
            camera: Camera::new(Box::new(Own), empty()),
            bus: Fake::default(),
            now: Duration::from_secs(100),
        }
    }

    fn started() -> Test {
        let mut test = Test::new();
        assert_eq!(test.request(CameraRequest::Start { mode: 0 }), None);
        test
    }

    fn request(&mut self, request: CameraRequest) -> Option<CameraEvent> {
        self.camera.request(request, self.now, &mut self.bus)
    }

    fn picture(&mut self, byte: u8) {
        self.camera.packet(Some(&[byte; 8]), self.now);
        self.camera.packet(Some(b"new"), self.now);
    }

    fn next(&mut self) -> Option<(CameraEvent, Vec<u8>)> {
        let mut all = Vec::new();
        let show = |bytes: &[u8]| all = bytes.into();
        let event = self.camera.next(self.now, &mut self.bus, show)?;
        Some((event, all))
    }

    /// The byte of the picture that the program gets.
    fn seen(&mut self) -> Option<u8> {
        let (event, all) = self.next()?;
        let right = CameraEvent::Picture { mode: 0, length: 8 };
        assert_eq!(event, right);
        assert!(all.iter().all(|it| *it == all[0]));
        Some(all[0])
    }
}

#[test]
fn a_camera_of_its_own_needs_only_a_few_lines() {
    let mut test = Test::new();
    assert_eq!(test.camera.modes().len(), 2);
    assert_eq!(test.camera.rest(test.now), None, "it is off");
    test.picture(1);
    assert_eq!(test.next(), None);
    assert_eq!(test.request(CameraRequest::Start { mode: 0 }), None);
    assert_eq!(test.seen(), None);
    test.picture(2);
    assert_eq!(test.seen(), Some(2));
    assert_eq!(test.request(CameraRequest::Stop), None);
    assert_eq!(test.request(CameraRequest::Stop), None);
    assert_eq!(test.bus.log, ["B0 0", "stream 82", "quiet 82", "B1 0"]);
}

#[test]
fn a_picture_waits_until_the_program_wants_it() {
    let mut test = Test::started();
    for byte in 1..4 {
        test.picture(byte);
    }
    assert_eq!(test.seen(), Some(3), "only the newest one");
    test.picture(4);
    assert_eq!(test.seen(), None);
    test.request(CameraRequest::Next);
    test.request(CameraRequest::Next);
    assert_eq!(test.seen(), Some(4));
    test.picture(5);
    assert_eq!(test.seen(), None);
}

#[test]
fn a_new_mode_replaces_the_old_one() {
    let mut test = Test::started();
    test.picture(1);
    test.request(CameraRequest::Start { mode: 1 });
    assert_eq!(test.seen(), None, "it has another size");
    let right = ["B0 0", "stream 82", "quiet 82", "B1 0", "B0 1", "stream 82"];
    assert_eq!(test.bus.log, right);
}

#[test]
fn problems_have_a_reason_and_leave_the_camera_off() {
    use CameraProblem::{Crowded, Refused, Silent};
    let failed = |mode, problem| Some(CameraEvent::Failed { mode, problem });
    let mut test = Test::new();
    let wrong = test.request(CameraRequest::Start { mode: 2 });
    assert_eq!(wrong, failed(2, Refused));
    test.bus.is_crowded = true;
    let start = CameraRequest::Start { mode: 0 };
    assert_eq!(test.request(start), failed(0, Crowded));
    assert_eq!(test.bus.log, ["B0 0", "B1 0"]);
    assert_eq!(test.camera.rest(test.now), None);

    let mut test = Test::started();
    assert_eq!(test.camera.rest(test.now), Some(PATIENCE));
    test.now += PATIENCE / 2;
    test.camera.packet(Some(&[1; 8]), test.now);
    assert_eq!(test.next(), None);
    assert_eq!(test.camera.rest(test.now), Some(PATIENCE / 2));
    test.now += PATIENCE / 2;
    assert_eq!(test.next().unwrap().0, failed(0, Silent).unwrap());
    assert_eq!(test.bus.log[2..], ["quiet 82", "B1 0"]);
    assert_eq!(test.next(), None);

    let mut test = Test::started();
    assert_eq!(test.camera.broke(&mut test.bus), failed(0, Silent));
    assert_eq!(test.camera.broke(&mut test.bus), None);
    assert_eq!(test.bus.log[2..], ["B1 0"], "the stream is already over");
}

#[test]
fn pictures_keep_the_camera_on() {
    let mut test = Test::started();
    for _ in 0..9 {
        test.now += PATIENCE - Duration::from_millis(1);
        test.picture(1);
        assert!(test.next().is_none_or(|it| it.1 == [1; 8]));
    }
}

#[test]
fn a_lost_packet_costs_one_picture() {
    let mut test = Test::started();
    test.camera.packet(None, test.now);
    test.picture(1);
    assert_eq!(test.seen(), None);
    test.picture(2);
    assert_eq!(test.seen(), Some(2));
}

/// The pieces of what arrives in packets of these lengths.
fn split(payload: u32, packets: &[usize]) -> Vec<(usize, bool, bool)> {
    let mut running = Running {
        mode: 0,
        source: Source {
            interface: 0,
            setting: 0,
            endpoint: 0x81,
            payload: Some(payload),
        },
        used: 0,
        is_lost: false,
        is_wanted: false,
        last: Duration::ZERO,
    };
    let mut all = Vec::new();
    for &length in packets {
        running.split(&vec![0; length], payload, |piece| {
            all.push((piece.bytes.len(), piece.is_first, piece.is_last));
        });
    }
    all
}

#[test]
fn long_payloads_are_split_and_joined() {
    const WHOLE: usize = STREAM_PACKET;
    assert_eq!(
        split(100, &[60, 100]),
        [(60, true, true), (100, true, true)]
    );
    assert_eq!(
        split(40_000, &[WHOLE, 5, WHOLE, WHOLE, WHOLE]),
        [
            (WHOLE, true, false),
            (5, false, true),
            (WHOLE, true, false),
            (WHOLE, false, false),
            (40_000 - 2 * WHOLE, false, true),
            (3 * WHOLE - 40_000, true, false),
        ]
    );
    let full = WHOLE as u32;
    assert_eq!(split(full, &[WHOLE, 0, 0]), [(WHOLE, true, true)]);
    let long = [(WHOLE, true, false), (0, false, true)];
    assert_eq!(split(full * 2, &[WHOLE, 0, 0]), long);
    assert_eq!(split(0, &[WHOLE, 0, 0]), long, "the length is not known");
}

#[test]
fn after_a_gap_the_next_beginning_counts() {
    let mut test = Test::new();
    test.request(CameraRequest::Start { mode: 1 });
    test.camera.packet(None, test.now);
    let running = test.camera.running.as_mut().unwrap();
    let mut count = |length: usize| {
        let mut pieces = 0;
        running.split(&vec![0; length], u32::MAX, |_| pieces += 1);
        pieces
    };
    assert_eq!([STREAM_PACKET, 9, 9].map(&mut count), [0, 0, 1]);
}
