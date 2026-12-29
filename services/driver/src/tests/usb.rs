use super::*;
use evolos_protocol::{UsbEndpoint, UsbEvent, UsbKind, UsbProblem, UsbRequest};

fn endpoint(address: u8, kind: UsbKind) -> UsbEndpoint {
    UsbEndpoint {
        address,
        kind,
        size: 64,
        interface: 0,
    }
}

fn rights() -> Rights {
    let endpoints = [
        (0x02, UsbKind::Bulk),
        (0x81, UsbKind::Interrupt),
        (0x83, UsbKind::Bulk),
    ];
    let endpoints = endpoints.map(|(address, kind)| endpoint(address, kind));
    Rights {
        usb: Some(endpoints.into()),
        ..Rights::default()
    }
}

fn done(endpoint: u8, bytes: &[u8]) -> UsbEvent {
    UsbEvent::Done {
        endpoint,
        bytes: bytes.into(),
    }
}

/// Runs the body as `start`, while the device gives these answers.
fn with(body: &str, answers: Vec<UsbEvent>) -> (Result<bool, String>, Rc<RefCell<Fake>>) {
    let source = format!("function start() {{\n{body}\n}}\nfunction round() {{}}");
    let (driver, fake) = read(&source, rights());
    fake.borrow_mut().answers = answers.into();
    (driver.and_then(|mut driver| driver.start()), fake)
}

#[test]
fn a_program_talks_to_its_usb_device() {
    let (result, fake) = with(
        "log.write(usb.control(0xA1, 1, 0x0200, 3, 4).join(' '));
        log.write(usb.control(0x21, 9, 1, 0, [7, 255]));
        log.write(usb.write(0x02, [1, 2, 3]));
        log.write(usb.read(0x83, 64, 100).length);
        for (const one of usb.endpoints()) log.write(`${one.address} ${one.kind} ${one.size}`);",
        vec![
            done(0, &[1, 2, 3, 4]),
            done(0, &[]),
            done(2, &[]),
            UsbEvent::Part {
                endpoint: 0x83,
                bytes: vec![9; 512],
            },
            done(0x83, &[9; 10]),
        ],
    );
    assert_eq!(result, Ok(true));
    let fake = fake.borrow();
    let all = [
        "1 2 3 4",
        "true",
        "true",
        "522",
        "2 bulk 64",
        "129 interrupt 64",
        "131 bulk 64",
    ];
    assert_eq!(fake.log, all);
    let expected = [
        UsbRequest::Control {
            kind: 0xA1,
            request: 1,
            value: 0x200,
            index: 3,
            data: vec![],
            length: 4,
        },
        UsbRequest::Control {
            kind: 0x21,
            request: 9,
            value: 1,
            index: 0,
            data: vec![7, 255],
            length: 0,
        },
        UsbRequest::Write {
            endpoint: 2,
            bytes: vec![1, 2, 3],
            last: true,
        },
        UsbRequest::Read {
            endpoint: 0x83,
            length: 64,
        },
    ];
    assert_eq!(fake.asked, expected);
}

#[test]
fn a_long_write_goes_in_parts() {
    let body = "usb.write(2, Array.from({ length: 1100 }, () => 5));";
    let (result, fake) = with(body, vec![done(2, &[])]);
    assert_eq!(result, Ok(true));
    let parts: Vec<(usize, bool)> = fake
        .borrow()
        .asked
        .iter()
        .map(|request| match request {
            UsbRequest::Write { bytes, last, .. } => (bytes.len(), *last),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(parts, [(512, false), (512, false), (76, true)]);
}

#[test]
fn a_read_goes_on_until_the_device_sends() {
    let (result, fake) = with(
        "log.write(usb.read(0x81, 8, 10));
        log.write(usb.read(0x81, 8, 0));
        log.write(usb.control(0, 9, 1, 0, []));
        log.write(usb.read(0x81, 8, 10));",
        // The answer to the read comes while the program waits for another one.
        vec![],
    );
    assert!(result.unwrap_err().contains("longer than 10 seconds"));
    let fake = fake.borrow();
    assert_eq!(fake.log, ["null", "null"]);
    let reads = |it: &&UsbRequest| matches!(it, UsbRequest::Read { .. });
    assert_eq!(fake.asked.iter().filter(reads).count(), 1);

    let (result, fake) = with(
        "log.write(usb.control(0xC0, 1, 1, 0, 1));
        log.write(usb.read(0x81, 8, 0));
        log.write(usb.read(0x81, 8, 0));",
        vec![done(0x81, &[4]), done(0, &[1])],
    );
    assert_eq!(result, Ok(true));
    assert_eq!(fake.borrow().log, ["1", "4", "null"]);
}

#[test]
fn a_failed_transfer_does_not_end_the_program() {
    let failed = |endpoint, problem| UsbEvent::Failed { endpoint, problem };
    let (result, fake) = with(
        "log.write(usb.control(0xC0, 1, 1, 0, 1));
        log.write(usb.control(0x40, 1, 1, 0, [1]));
        log.write(usb.read(0x83, 8, 10));
        log.write(usb.write(0x02, [1]));
        log.write(usb.write(0x02, [1]));",
        vec![
            failed(0, UsbProblem::Refused),
            failed(0, UsbProblem::Failed),
            failed(0x83, UsbProblem::Refused),
        ],
    );
    assert_eq!(result, Ok(true));
    let expected = [
        "usb.control: the device refused it",
        "null",
        "usb.control: the transfer failed",
        "false",
        "usb.read: the device refused it",
        "null",
        "usb.write: the device takes nothing",
        "false",
        "usb.write: the device takes nothing",
        "false",
    ];
    assert_eq!(fake.borrow().log, expected);
}

#[test]
fn a_locked_request_ends_the_program() {
    let locked = UsbEvent::Failed {
        endpoint: 0,
        problem: UsbProblem::Locked,
    };
    let (result, _) = with(
        "try { usb.control(0, 5, 1, 0, []); } catch { }",
        vec![locked],
    );
    let text = result.unwrap_err();
    assert!(
        text.starts_with("start, line 2: usb.control is locked"),
        "{text}"
    );
}

#[test]
fn only_what_the_device_has_can_be_asked_for() {
    for (call, reason) in [
        ("usb.read(0x02, 8, 1)", "one of 0x81, 0x83"),
        ("usb.write(0x81, [1])", "one of 0x02"),
        ("usb.write(3, [1])", "one of 0x02"),
        ("usb.write(2, 1)", "a list of up to 4096 bytes"),
        ("usb.write(2, [256])", "a list of up to 4096 bytes"),
        ("usb.write(2, [-1])", "a list of up to 4096 bytes"),
        ("usb.write(2, ['a'])", "a list of up to 4096 bytes"),
        ("usb.read(0x81, 0, 1)", "from 1 to 4096"),
        ("usb.read(0x81, 4097, 1)", "from 1 to 4096"),
        ("usb.read(0x81, 8, 20000)", "longer than 10 seconds"),
        ("usb.control(256, 0, 0, 0, 1)", "from 0 to 255"),
        ("usb.control(0x80, 6, 65536, 0, 1)", "from 0 to 65535"),
        ("usb.control(0x80, 6, 1, 0, [1])", "from 0 to 4096"),
        ("usb.control(0x40, 6, 1, 0, 8)", "a list of up to 512 bytes"),
        ("usb.reset()", "There is no usb.reset"),
    ] {
        let (result, fake) = with(&format!("{call};"), vec![]);
        let text = result.unwrap_err();
        assert!(
            text.starts_with("start, line 2: ") && text.contains(reason),
            "{call}: {text}"
        );
        assert!(fake.borrow().asked.is_empty(), "{call}");
    }
}

#[test]
fn a_device_that_goes_ends_the_program() {
    let source = "function start() {}\nfunction round() { usb.read(0x81, 8, 10); }";
    let (driver, fake) = read(source, rights());
    let mut driver = driver.unwrap();
    assert_eq!(driver.start(), Ok(true));
    assert!(driver.round().is_ok());
    fake.borrow_mut().is_gone = true;
    let text = driver.round().unwrap_err();
    assert!(text.contains("The device is gone."), "{text}");
}

#[test]
fn a_program_can_be_checked_without_running_it() {
    let check = |source: &str| crate::check_for(Bus::Usb, source);
    assert_eq!(
        check("function start() { usb.endpoints(); } function round() {}"),
        Ok(())
    );
    let text = check("while (true) {}\nfunction start() {} function round() {}");
    assert_eq!(text, Ok(()));
    let text = check("function start() { ports.read(1); } function round() {}").unwrap_err();
    assert!(text.contains("no right to use ports"), "{text}");
    assert!(check("function start() {").is_err());

    let source = "function start() { registers.read8(memory.take(1)); } function round() {}";
    assert_eq!(crate::check_for(Bus::Pci, source), Ok(()));
    assert!(check(source).is_err(), "USB devices have no registers");
    let source = "function start() { usb.endpoints(); } function round() {}";
    assert!(crate::check_for(Bus::Pci, source).is_err());
}
