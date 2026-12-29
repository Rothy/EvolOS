use super::*;
use evolos_camera::picture::Picture;
use evolos_protocol::{
    CameraEvent, CameraMode, CameraRequest, MAX_PICTURE, PictureFormat, UsbProblem, UsbRequest,
};

const HEAD: &str = "function start() {
    camera.modes([
        { width: 2, height: 2, format: 'yuy2', rate: 30 },
        { width: 320, height: 240, format: 'jpeg' },
    ]);
}
";
const ENDPOINT: u8 = 0x81;

fn rights() -> Rights {
    Rights {
        usb: Some(Vec::new()),
        ..Rights::default()
    }
}

/// An interface that sends only in its settings 1 and 2.
fn configuration() -> Vec<u8> {
    let mut all = vec![9, 2, 0, 0, 1, 1, 0, 0x80, 50];
    for (setting, size) in [(0, 0), (1, 128), (2, 512_u16)] {
        all.extend([9, 4, 0, setting, u8::from(size != 0), 0xFF, 0, 0, 0]);
        if size != 0 {
            let [low, high] = size.to_le_bytes();
            all.extend([7, 5, ENDPOINT, 5, low, high, 1]);
        }
    }
    all[2] = all.len() as u8;
    all
}

fn done(endpoint: u8, bytes: &[u8]) -> UsbEvent {
    UsbEvent::Done {
        endpoint,
        bytes: bytes.into(),
    }
}

/// What the camera answers until it is on.
fn answers() -> VecDeque<UsbEvent> {
    let all = configuration();
    let stream = UsbEvent::Stream { endpoint: ENDPOINT };
    [done(0, &all[..9]), done(0, &all), stream].into()
}

fn packets(part: u8, fake: &RefCell<Fake>, content: &[&[u8]]) {
    let fake = &mut *fake.borrow_mut();
    fake.stream.extend(content.iter().map(|it| it.to_vec()));
    fake.answers.push_back(UsbEvent::Packets {
        endpoint: ENDPOINT,
        part,
        lengths: content.iter().map(|it| it.len() as u16).collect(),
    });
}

fn room() -> Result<Picture, ()> {
    Ok(Picture::new(
        [(); 2].map(|()| vec![0_u8; MAX_PICTURE].leak()),
    ))
}

struct Test {
    driver: Driver,
    fake: Rc<RefCell<Fake>>,
}

impl Test {
    fn new(rest: &str) -> Test {
        let (driver, fake) = read(&format!("{HEAD}{rest}"), rights());
        let mut driver = driver.unwrap();
        assert_eq!(driver.start(), Ok(true));
        assert!(driver.has_camera());
        Test { driver, fake }
    }

    fn begins(body: &str) -> Test {
        let test = Test::new(&format!("function begin(mode) {{\n{body}\n}}"));
        test.fake.borrow_mut().answers = answers();
        test
    }

    fn request(&mut self, request: CameraRequest) -> Option<CameraEvent> {
        let now = self.fake.borrow().time;
        let (camera, mut loan) = self.driver.camera(room).unwrap();
        camera.request(request, now, &mut loan)
    }

    fn next(&mut self) -> Option<Vec<u8>> {
        let now = self.fake.borrow().time;
        let (camera, mut loan) = self.driver.camera(room).unwrap();
        let mut picture = None;
        camera.next(now, &mut loan, |bytes| picture = Some(bytes.into()));
        picture
    }

    /// Why the program ends when somebody looks.
    fn mistake(&mut self) -> String {
        let event = self.request(CameraRequest::Start { mode: 0 });
        assert!(
            matches!(event, Some(CameraEvent::Failed { .. })),
            "{event:?}"
        );
        self.driver.problem().unwrap_err()
    }
}

#[test]
fn a_short_program_shows_pictures() {
    let mut test = Test::new(
        "function begin(mode) {
            usb.control(0x40, 2, mode, 0, []);
            return { head: 2, last: { byte: 1, mask: 2 } };
        }
        function go(mode) { usb.control(0x40, 4, mode, 0, []); }
        function end() { usb.control(0x40, 3, 0, 0, []); }",
    );
    let (camera, _) = test.driver.camera(room).unwrap();
    let first = CameraMode {
        width: 2,
        height: 2,
        format: PictureFormat::Yuy2,
        rate: 30,
    };
    assert_eq!((camera.modes().len(), camera.modes()[0]), (2, first));
    assert_eq!(test.driver.round(), Ok(Duration::MAX), "it needs no rounds");
    let mut all = answers();
    all.insert(2, done(0, &[]));
    all.push_back(done(0, &[]));
    test.fake.borrow_mut().answers = all;
    assert_eq!(test.request(CameraRequest::Start { mode: 0 }), None);
    packets(3, &test.fake, &[&[2, 2], &[2, 0, 1, 2, 3, 4], &[]]);
    packets(4, &test.fake, &[&[2, 2, 5, 6, 7, 8]]);
    assert_eq!(test.driver.arrived(), Ok(None));
    assert_eq!(test.next(), Some((1..9).collect()));

    test.fake.borrow_mut().answers = [done(ENDPOINT, &[]), done(0, &[])].into();
    assert_eq!(test.driver.switch_off(), Ok(()));
    let fake = test.fake.borrow();
    let short: Vec<String> = fake.asked.iter().map(short).collect();
    let expected = [
        "ask 80 6 9",
        "ask 80 6 50",
        "ask 40 2 0",
        "stream 0 2",
        "ask 40 4 0",
        "free 3",
        "free 4",
        "quiet",
        "ask 40 3 0",
    ];
    assert_eq!(short, expected);
    assert_eq!(fake.log.len(), 2);
    let ways = "Pictures can come from: interface 0 setting 1 endpoint 0x81 (isochronous, 128 \
                bytes), interface 0 setting 2 endpoint 0x81 (isochronous, 512 bytes).";
    assert_eq!(fake.log[0], ways);
    assert!(
        fake.log[1].contains("8 bytes instead of 8"),
        "{}",
        fake.log[1]
    );
}

fn short(request: &UsbRequest) -> String {
    match request {
        UsbRequest::Control {
            kind,
            request,
            length,
            ..
        } => format!("ask {kind:x} {request} {length}"),
        UsbRequest::Stream {
            interface, setting, ..
        } => format!("stream {interface} {setting}"),
        UsbRequest::Free { part, .. } => format!("free {part}"),
        UsbRequest::Quiet { .. } => "quiet".into(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_try_ends_with_the_first_whole_picture() {
    let mut test = Test::begins("return { setting: 1, last: { byte: 0, mask: 1 }, head: 1 };");
    packets(0, &test.fake, &[&[1], &[1, 1, 2, 3, 4, 5, 6, 7, 8]]);
    let end = done(ENDPOINT, &[]);
    test.fake.borrow_mut().answers.push_back(end);
    assert_eq!(test.driver.look(room), Ok(()));
    let fake = test.fake.borrow();
    let last = fake.log.last().unwrap();
    assert!(last.starts_with("The camera sent 2 packets"), "{last}");
    let first = &fake.log[1];
    assert!(
        first.contains("2 x 2 points and 8 bytes came after 0 ms"),
        "{first}"
    );
}

#[test]
fn a_try_without_a_picture_says_what_arrived() {
    let mut test = Test::begins("return { last: { byte: 0, mask: 1 }, head: 2 };");
    packets(0, &test.fake, &[&[1, 0], &[1, 1, 2, 3, 4, 5, 6, 7, 8]]);
    let text = test.driver.look(room).unwrap_err();
    let expected = "The camera shows nothing: no whole picture came. The camera sent 2 packets \
                    with 11 bytes. 1 pictures ended, the last one with 7 bytes instead of 8. \
                    Packets begin with: 01 00, 01 01 02 03 04 05 06 07 08.";
    assert_eq!(text, expected);
    assert!(test.fake.borrow().time >= Duration::from_secs(4));

    let mut test = Test::begins("return false;");
    let text = test.driver.look(room).unwrap_err();
    assert!(text.contains("does not take the first mode"), "{text}");
}

#[test]
fn a_stream_that_breaks_is_told() {
    let mut test = Test::begins("return { last: { byte: 0, mask: 1 } };");
    assert_eq!(test.request(CameraRequest::Start { mode: 1 }), None);
    test.fake.borrow_mut().answers = [UsbEvent::Failed {
        endpoint: ENDPOINT,
        problem: UsbProblem::Failed,
    }]
    .into();
    let event = test.driver.arrived().unwrap();
    assert!(matches!(event, Some(CameraEvent::Failed { mode: 1, .. })));
    assert_eq!(test.driver.arrived(), Ok(None));
    test.fake.borrow_mut().is_gone = true;
    assert_eq!(test.driver.arrived().unwrap_err(), "The device is gone.");
}

#[test]
fn a_mistake_in_the_description_is_explained() {
    for (body, reason) in [
        (
            "",
            "What begin returns has to be an object with interface, setting",
        ),
        ("return { heads: 2 };", "has no heads, only interface"),
        ("return { head: 2 };", "how a picture ends"),
        ("return { head: -1 };", "from 0 to 1024 for head, not -1"),
        (
            "return { setting: 5 };",
            "no way of this device. Pictures can come from: interface 0",
        ),
        (
            "return { last: { byte: 1, mask: 0 } };",
            "last needs bits from 1 to 255",
        ),
        (
            "return { last: { mask: 1 } };",
            "last needs the place in the packet for byte",
        ),
        (
            "return { first: { byte: 1, bytes: [256] } };",
            "first needs a list of up to 16 bytes",
        ),
        ("return { turn: { byte: 1 } };", "turn needs bits"),
        ("return { head: { at: 1 } };", "head has no at, only byte"),
        ("usb.nothing();", "begin, line 8: There is no usb.nothing"),
        ("camera.modes([]);", "camera.modes belongs into start"),
        ("while (true) {}", "begin, line 8: This takes too long"),
    ] {
        let text = Test::begins(body).mistake();
        assert!(text.contains(reason), "{body}: {text}");
    }
    let mut test = Test::begins("return {};");
    test.fake.borrow_mut().answers.clear();
    let text = test.mistake();
    assert!(text.contains("no endpoint for pictures"), "{text}");
}

#[test]
fn only_modes_that_can_be_shown_are_taken() {
    for (modes, reason) in [
        ("", "a list of 1 to 64 modes"),
        ("[]", "a list of 1 to 64 modes"),
        ("[1]", "A mode has to be an object"),
        (
            "[{ width: 640, height: 480 }]",
            "\"yuy2\", \"nv12\" or \"jpeg\" for format",
        ),
        (
            "[{ width: 640, format: 'jpeg' }]",
            "the number of points for height",
        ),
        (
            "[{ width: 3, height: 2, format: 'yuy2' }]",
            "3 x 2 points is too large, or",
        ),
        (
            "[{ width: 9000, height: 9000, format: 'nv12' }]",
            "too large",
        ),
        (
            "[{ width: 2, height: 2, format: 'nv12', fps: 3 }]",
            "A mode has no fps",
        ),
    ] {
        let source = format!("function start() {{ camera.modes({modes}); }} function begin() {{}}");
        let (driver, _) = read(&source, rights());
        let text = driver.unwrap().start().unwrap_err();
        assert!(text.contains(reason), "{modes}: {text}");
    }
}

#[test]
fn a_camera_needs_no_rounds_but_a_beginning() {
    let check = |source: &str| check_for(Bus::Usb, source);
    let source = "function start() { camera.modes([]); }";
    assert_eq!(
        check(source).unwrap_err(),
        "The program has no function begin."
    );
    assert_eq!(check(&format!("{source} function begin() {{}}")), Ok(()));
    let text = check("function start() { usb.endpoints(); }").unwrap_err();
    assert_eq!(text, "The program has no function round.");
    let source = "function start() { camera.modes([]); } function round() {}";
    assert!(
        check_for(Bus::Pci, source)
            .unwrap_err()
            .contains("no right to use camera")
    );
}
