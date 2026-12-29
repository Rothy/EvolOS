use super::*;
use evolos_protocol::{Ethernet, MAX_FRAME};

const CARD: Rights = Rights {
    memory: true,
    network: true,
    ports: false,
    registers: None,
    input: false,
    usb: None,
};
const KNOWN: &str = "network.card([2, 0, 0, 0, 0, 7], true);";

#[test]
fn frames_pass_in_both_directions() {
    let source = "let place = 0;
        function start() { place = memory.take(4096); }
        function round() {
            network.card([2, 0, 0, 0, 0, 7], place > 0);
            const length = network.next(place + 100);
            if (!length) return;
            log.write(length + ' ' + memory.read8(place + 101) + ' ' + memory.read8(place + 159));
            memory.write8(place + 100, 9);
            network.receive(place + 100, length);
        }";
    let (driver, fake) = read(source, CARD);
    let mut driver = driver.unwrap();
    driver.start().unwrap();
    assert!(driver.card().is_none(), "it said nothing yet");
    driver.round().unwrap();
    {
        let mut card = driver.card().unwrap();
        assert_eq!(card.address(), [2, 0, 0, 0, 0, 7]);
        assert!(card.has_cable());
        assert_eq!(card.receive(), Ok(None));
        assert_eq!(card.send(&[5; 20]), Ok(true));
        assert_eq!(card.send(&[6; MAX_FRAME]), Ok(true));
    }
    driver.round().unwrap();
    driver.round().unwrap();
    assert_eq!(fake.borrow().log, ["60 5 0", "1514 6 6"]);
    let mut card = driver.card().unwrap();
    let mut short = vec![0; 60];
    short[..20].fill(5);
    short[0] = 9;
    assert_eq!(card.receive(), Ok(Some(short)), "filled up with zeros");
    assert_eq!(card.receive().unwrap().unwrap().len(), MAX_FRAME);
    assert_eq!(card.receive(), Ok(None));
}

#[test]
fn a_card_reaches_only_the_memory_of_its_program() {
    for (call, reason) in [
        ("network.receive(4096, 60)", "not in memory"),
        (
            "network.receive(memory.take(4096) + 4090, 60)",
            "not in memory",
        ),
        (
            "network.receive(memory.take(4096), 1515)",
            "from 14 to 1514",
        ),
        ("network.receive(memory.take(4096), 13)", "from 14 to 1514"),
        ("network.next(memory.take(4096) + 2583)", "not in memory"),
        ("network.next(-1)", "whole number"),
        (
            "network.card([1, 0, 0, 0, 0, 7], true)",
            "6 bytes of one card",
        ),
        (
            "network.card([0, 0, 0, 0, 0, 0], true)",
            "6 bytes of one card",
        ),
        ("network.card([2, 0, 0, 0, 7], true)", "6 bytes of one card"),
        ("network.card([2, 0, 0, 0, 0, 7], 1)", "true or false"),
        ("network.send(1)", "only network.card"),
    ] {
        let text = start(&format!("{KNOWN}\n{call};"), CARD).0.unwrap_err();
        let is_right = text.starts_with("start, line 3: ") && text.contains(reason);
        assert!(is_right, "{call}: {text}");
    }
    let last = format!("{KNOWN} return network.next(memory.take(4096) + 2582) === 0;");
    assert_eq!(start(&last, CARD).0, Ok(true));
}

#[test]
fn neither_direction_fills_the_memory() {
    let source = "let place = 0;
        function start() { place = memory.take(4096); }
        function round() {
            network.card([2, 0, 0, 0, 0, 7], true);
            for (let i = 0; i < 100; i++) {
                memory.write8(place, i);
                network.receive(place, 60);
            }
        }";
    let mut driver = read(source, CARD).0.unwrap();
    driver.start().unwrap();
    driver.round().unwrap();
    let mut card = driver.card().unwrap();
    let first = card.receive().unwrap().unwrap();
    assert_eq!(first[0], 36, "the oldest are gone");
    for turn in 0..100 {
        assert_eq!(card.send(&[0; 60]), Ok(turn < 64), "{turn}");
    }
}
