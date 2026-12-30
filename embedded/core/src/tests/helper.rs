use evolos_device::{HEARD_PART, SPEEDS};

use super::*;

const WIRE: u8 = 4;

fn ear(pin: u8, speed: Option<u32>) -> Option<Ear> {
    Some(Ear { pin, speed })
}

fn heard(node: &mut Node<Fake>, from: u32) -> Heard {
    match ask(node, Request::Heard(from)) {
        Reply::Heard(heard) => heard,
        other => panic!("{other:?}"),
    }
}

fn refused(reply: Reply) -> Refusal {
    match reply {
        Reply::Refused(refusal) => refusal,
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_voltage_needs_no_description() {
    let mut node = Node::start(Fake::new());
    let voltage = Voltage {
        low: 299,
        mean: 300,
        high: 301,
    };
    assert_eq!(ask(&mut node, Request::Voltage(3)), Reply::Voltage(voltage));
    let at_5 = ask(&mut node, Request::Voltage(5));
    assert_eq!(refused(at_5), Refusal::CannotMeasure);
}

#[test]
fn only_free_pins_are_used() {
    let fake = Fake::new();
    let mut node = Node::start(fake.clone());
    describe(&mut node, &[output("light", 3, false, true)]);
    // In use, needed for the start, for the memory, and missing.
    for pin in [3, 9, 12, 60] {
        let voltage = ask(&mut node, Request::Voltage(pin));
        assert_eq!(refused(voltage), Refusal::PinInUse, "{pin}");
        let listen = ask(&mut node, Request::Listen(ear(pin, None)));
        assert_eq!(refused(listen), Refusal::PinInUse, "{pin}");
    }
    assert_eq!(fake.pin(3), Some(Pin::Output(true)), "it stays as it was");
    assert_eq!(fake.0.borrow().ear, None);
}

#[test]
fn it_listens_until_somebody_ends_it() {
    let fake = Fake::new();
    let mut node = Node::start(fake.clone());
    assert_eq!(
        refused(ask(&mut node, Request::Heard(0))),
        Refusal::NotListening
    );
    let wrong = ask(&mut node, Request::Listen(ear(WIRE, Some(12_345))));
    assert_eq!(refused(wrong), Refusal::Speed);
    let wish = ear(WIRE, None);
    let reply = ask(&mut node, Request::Listen(wish));
    assert_eq!(reply, Reply::Listening(true));
    assert_eq!(fake.0.borrow().ear, wish);
    let busy = ask(&mut node, Request::Voltage(WIRE));
    assert_eq!(refused(busy), Refusal::PinInUse);

    fake.0.borrow_mut().log.push(b"Hello");
    assert_eq!(&heard(&mut node, 0).text[..], b"Hello");
    assert_eq!(&heard(&mut node, 4).text[..], b"o");
    // Another connection may use the other pins meanwhile.
    describe(&mut node, &[button("button", 5)]);
    assert_eq!(&heard(&mut node, 0).text[..], b"Hello");

    let reply = ask(&mut node, Request::Listen(None));
    assert_eq!(reply, Reply::Listening(false));
    assert_eq!(fake.0.borrow().ear, None);
}

#[test]
fn a_new_description_takes_the_pin() {
    let fake = Fake::new();
    let mut node = Node::start(fake.clone());
    ask(&mut node, Request::Listen(ear(WIRE, None)));
    describe(&mut node, &[output("light", WIRE, false, false)]);
    assert_eq!(fake.0.borrow().ear, None);
    assert_eq!(
        refused(ask(&mut node, Request::Heard(0))),
        Refusal::NotListening
    );
}

#[test]
fn nobody_misses_a_gap() {
    let mut log = Log::<1000>::new();
    let text: Vec<u8> = (0..2500u32).map(|number| (number % 251) as u8).collect();
    log.push(&text[..1]);
    assert_eq!((log.heard(0).start, log.heard(9).start), (0, 1));
    log.push(&text[1..]);
    let (mut from, mut all) = (0, vec![]);
    loop {
        let heard = log.heard(from);
        if from == 0 {
            assert_eq!(heard.start, 1500, "there is no room for more");
        } else {
            assert_eq!(heard.start, from);
        }
        if heard.text.is_empty() {
            break;
        }
        from = heard.start + heard.text.len() as u32;
        all.extend_from_slice(&heard.text);
    }
    assert_eq!(all, text[1500..]);
    log.push(&text);
    assert_eq!(log.heard(from).text.len(), HEARD_PART);
}

/// The pulses of a text on a line, each a little too long or too short.
fn pulses(text: &[u8], speed: u32) -> Vec<u16> {
    let bits = text.iter().flat_map(|byte| {
        let data = (0..8).map(move |bit| byte >> bit & 1 == 1);
        [false].into_iter().chain(data).chain([true])
    });
    let bits: Vec<bool> = bits.collect();
    let one = 1e9 / f64::from(TICK_NANOSECONDS) / f64::from(speed);
    let mut wobble = [0.4, -0.3, 0.0, -0.5, 0.2].into_iter().cycle();
    let same = bits.chunk_by(|one, other| one == other);
    let length = |bits: &[bool]| (bits.len() as f64 * one + wobble.next().unwrap()).round();
    same.map(length).map(|ticks| ticks as u16).collect()
}

#[test]
fn the_speed_shows_in_the_pulses() {
    for speed in SPEEDS {
        // The clock of the other device is off by up to two percent.
        for off in [980, 1000, 1020] {
            for text in ["U-Boot 2014.01", "\r\nLinux version", "Hello, world!\n"] {
                let real = speed / 1000 * off + speed % 1000 * off / 1000;
                let pulses = pulses(text.as_bytes(), real);
                assert_eq!(find_speed(&pulses), Some(speed), "{text:?} at {real}");
            }
        }
    }
}

#[test]
fn noise_has_no_speed() {
    assert_eq!(find_speed(&[]), None);
    assert_eq!(find_speed(&[87; FEWEST_PULSES - 1]), None, "too few");
    // A light that somebody dims, and pulses of any length.
    assert_eq!(find_speed(&[5000; 40]), None);
    let any: Vec<u16> = (0..60).map(|number| 87 + number * 37 % 611).collect();
    assert_eq!(find_speed(&any), None);
}
