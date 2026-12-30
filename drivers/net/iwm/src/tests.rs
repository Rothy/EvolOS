use crate::card::Card;
use crate::commands::*;
use crate::fake::{ERROR, Fake, NEW, ODD, OLD, STAY};
use crate::frames::rate;
use crate::frames::tests::received;
use crate::registers::{CARD_FAILED, PROGRAM_FAILED};
use evolos_intel_wifi::bytes::{Bytes, u16_at, u32_at};
use evolos_intel_wifi::fake::{
    Computer, HOME, OPENED, OTHER, OWN, POINT, WHOLE, beacon, data, ethernet, frame, key, noise,
    random, station,
};
use evolos_intel_wifi::radio::{Card as _, LAST_WORD, MISSING, Radio, SCAN_LIMIT};
use evolos_intel_wifi::wake::is_switched_off;
use evolos_protocol::{RadioEvent, RadioKeyKind, RadioRequest, split_frame};
use std::time::Duration;

struct Room {
    fake: Fake,
    radio: Radio<Card<Fake, Computer>>,
}

impl Room {
    fn new(device: u16) -> Room {
        let fake = Fake::new(device);
        let card = start(&fake).unwrap_or_else(|reason| panic!("the card {reason}"));
        let radio = Radio::new(card);
        let room = Room { fake, radio };
        room.fake.commands();
        room
    }

    fn ask(&mut self, request: RadioRequest) {
        self.radio.request(request).unwrap();
        self.radio.work().unwrap();
    }

    fn hear(&mut self, (status, frame): (u32, Vec<u8>)) {
        let [about, data] = received(status, &frame);
        self.fake.tell_all(&[(HEARD, about), (RECEIVED, data)]);
        self.radio.work().unwrap();
    }

    fn tell(&mut self, name: Name, data: &[u8]) {
        self.fake.tell(name, data);
        self.radio.work().unwrap();
    }

    fn events(&mut self) -> Vec<RadioEvent> {
        std::iter::from_fn(|| self.radio.next_event()).collect()
    }

    fn names(&self) -> Vec<u8> {
        let commands = self.fake.commands();
        commands.into_iter().map(|(_, code, _)| code).collect()
    }

    fn join(&mut self) {
        self.ask(RadioRequest::Tune(station(6)));
        self.ask(RadioRequest::Associated { number: 0xc001 });
        self.hear((WHOLE, beacon()));
    }

    fn open(&mut self) {
        self.join();
        self.ask(key(RadioKeyKind::Pairwise, 0));
        self.ask(key(RadioKeyKind::Group, 1));
        self.ask(RadioRequest::Open);
        self.events();
        self.fake.commands();
    }
}

fn start(fake: &Fake) -> Result<Card<Fake, Computer>, String> {
    Card::start(fake.clone(), fake.computer().clone(), fake.device())
}

fn codes(names: &[Name]) -> Vec<u8> {
    names.iter().map(|name| name.1).collect()
}

#[test]
fn every_card_starts() {
    for device in [OLD, NEW, ODD] {
        let fake = Fake::new(device);
        let card = start(&fake).ok().unwrap();
        assert_eq!((card.address(), card.channels().len()), (OWN, 39));
        let commands = fake.commands();
        let has = |name: Name| commands.iter().any(|it| (it.0, it.1) == (name.0, name.1));
        assert_eq!(has(COUNTRY), device != OLD);
        assert_eq!(has(HEAT_LIMITS), device != OLD);
        let given = commands.iter().filter(|it| it.1 == MEASUREMENT.1);
        let given: Vec<&[u8]> = given.map(|it| &it.2[..]).collect();
        assert_eq!(given[0], [1, 0, 5, 0, 6, 6, 6, 6, 6]);
        assert_eq!((given.len(), given[2]), (3, &[4, 0, 3, 0, 1, 0, 5][..]));
        let calibrations = commands.iter().filter(|it| it.1 == CALIBRATION.1);
        let values: Vec<u8> = calibrations.map(|it| it.2[4]).collect();
        assert_eq!(values, [6, 5], "each program has its own");
        assert!(!fake.is_stopped());
        card.stop();
        assert!(fake.is_stopped());
    }
}

#[test]
fn a_card_that_does_not_start_says_why() {
    let reason = |change: fn(&Fake)| {
        let fake = Fake::new(NEW);
        change(&fake);
        let reason = start(&fake).err().unwrap();
        assert!(fake.is_stopped());
        reason
    };
    let text = reason(|fake| fake.computer().remove_files());
    assert_eq!(text, "needs the file IWM7265D.FW");
    let off = Fake::new(NEW);
    off.switch_radio(true);
    let text = start(&off).err().unwrap();
    assert_eq!(text, "is switched off with a switch or a key of this PC");
    assert!(is_switched_off(&off));
    off.switch_radio(false);
    assert!(start(&off).is_ok());
    let damaged = reason(|fake| fake.computer().put_file("IWM7265D.FW", vec![0; 500]));
    assert!(!damaged.is_empty());
    assert!(reason(Fake::go_away).starts_with("does not"));
    let silent = reason(|fake| fake.be_silent(true));
    assert_eq!(silent, "does not answer, at the command 0/0x9b");
    let refused = reason(|fake| fake.refuse(COUNTRY));
    assert_eq!(refused, "refuses the command 0/0xc8");
    let odd = reason(|fake| fake.answer_with(ABOUT_CARD, &[1]));
    assert_eq!(odd, "says nothing about itself");
    let alone = reason(|fake| fake.answer_with(STATION, &[2, 0, 0, 0]));
    assert_eq!(alone, "does not accept its first station");
}

#[test]
fn a_scan_tells_what_it_heard() {
    let mut room = Room::new(NEW);
    room.hear((WHOLE, beacon()));
    assert_eq!(room.events(), [], "nobody asked");
    room.ask(RadioRequest::Scan { name: HOME.into() });
    room.hear((WHOLE, beacon()));
    room.tell(SCAN_DONE, &[]);
    let [RadioEvent::Heard { signal, safe, .. }, RadioEvent::ScanDone] = room.events()[..] else {
        panic!("other events");
    };
    assert_eq!((signal, safe), (-60, false));
    assert_eq!(room.names(), codes(&[SCAN]));
}

#[test]
fn a_scan_always_ends() {
    let mut room = Room::new(OLD);
    room.ask(RadioRequest::Scan { name: vec![] });
    room.fake.computer().wait(SCAN_LIMIT);
    room.radio.work().unwrap();
    assert_eq!(room.events(), [RadioEvent::ScanDone]);
    room.ask(RadioRequest::Scan { name: vec![] });
    room.tell(SCAN_ROUND_DONE, &[]);
    assert_eq!(room.events(), []);
    room.fake.computer().wait(LAST_WORD);
    room.radio.work().unwrap();
    assert_eq!(room.events(), [RadioEvent::ScanDone]);
    // The end of one scan must not shorten the next one.
    room.ask(RadioRequest::Scan { name: vec![] });
    room.ask(RadioRequest::Scan { name: vec![] });
    room.fake.computer().wait(LAST_WORD * 2);
    room.radio.work().unwrap();
    assert_eq!(room.events(), []);
}

#[test]
fn a_connection_is_made_step_by_step() {
    let mut room = Room::new(OLD);
    room.ask(RadioRequest::Tune(station(6)));
    assert_eq!(room.events(), [RadioEvent::Tuned(true)]);
    let steps = [PHY, MAC, BINDING, STATION, RATES, STAY_ON_CHANNEL];
    assert_eq!(room.names(), codes(&steps));

    let hello = frame([0xb0, 0], POINT, 0, &[0, 0, 1, 0, 0, 0]);
    for part in split_frame(&hello) {
        room.ask(RadioRequest::Send(part));
    }
    let sent = room.fake.sent();
    assert_eq!((sent[0].flags, sent[0].rate), (0x3008, rate(0)));
    assert_eq!(sent[0].content, hello[24..]);
    room.hear((WHOLE, frame([0xb0, 0], OWN, 1, &[0, 0, 2, 0, 0, 0])));
    assert!(matches!(
        room.events()[..],
        [RadioEvent::Heard { safe: false, .. }]
    ));

    room.ask(RadioRequest::Associated { number: 0xc001 });
    assert_eq!(room.names(), [], "it does not know the beacons yet");
    room.hear((WHOLE, beacon()));
    let settled = [
        STATION,
        MAC,
        QUEUE_LIMITS,
        GROUP_FILTER,
        POWER,
        MAC_POWER,
        SHARES,
    ];
    assert_eq!(room.names(), codes(&settled));
    assert_eq!(room.events(), [RadioEvent::Signal(-60)]);
    room.hear((WHOLE, beacon()));
    assert_eq!((room.names(), room.events()), (vec![], vec![]));
}

#[test]
fn the_card_stays_as_long_as_needed() {
    let mut room = Room::new(NEW);
    room.ask(RadioRequest::Tune(station(6)));
    room.fake.commands();
    let ended = |number| Bytes::default().all(&[0, 0, number, 0, 2, 1]).0;
    let hello = split_frame(&frame([0xb0, 0], POINT, 0, &[0; 6]))
        .next()
        .unwrap();
    room.tell(STAYS_ON_CHANNEL, &ended(STAY + 1));
    room.ask(RadioRequest::Send(hello.clone()));
    assert_eq!(room.names(), [], "it still stays");
    room.tell(STAYS_ON_CHANNEL, &ended(STAY));
    room.ask(RadioRequest::Send(hello));
    assert_eq!(room.names(), codes(&[STAY_ON_CHANNEL]));
}

#[test]
fn the_handshake_and_data_pass() {
    let mut room = Room::new(NEW);
    room.join();
    room.events();
    room.hear(data(OWN, None, 0x888e, b"first"));
    let [RadioEvent::Eapol(part)] = &room.events()[..] else {
        panic!("no message about keys");
    };
    assert_eq!(part.data, b"first");
    for part in split_frame(b"second") {
        room.ask(RadioRequest::Eapol(part));
    }
    let sent = room.fake.sent();
    assert_eq!((sent[0].flags, sent[0].header[1]), (0x3008, 1));
    assert!(room.radio.send(&ethernet(OTHER)));
    assert_eq!(room.fake.sent(), [], "nothing passes before the keys");

    room.fake.commands();
    room.ask(key(RadioKeyKind::Pairwise, 0));
    room.ask(key(RadioKeyKind::Group, 1));
    let keys: Vec<Vec<u8>> = room.fake.commands().into_iter().map(|it| it.2).collect();
    assert_eq!(keys[0][..5], [0, 0, 0x0a, 0, 7]);
    assert_eq!(keys[1][..5], [0, 2, 0x0a, 0x41, 7]);
    room.ask(key(RadioKeyKind::Integrity, 4));
    assert_eq!(room.names(), [], "the card has no use for it");
    room.ask(RadioRequest::Open);
    for number in [1, 2] {
        assert!(room.radio.send(&ethernet(OTHER)));
        let sent = room.fake.sent();
        assert_eq!((sent[0].flags, sent[0].rate), (0x3018, 0));
        assert_eq!(sent[0].header[1], 0x41, "encrypted for the access point");
        assert_eq!(sent[0].header[16..22], OTHER);
        assert_eq!(sent[0].content[..8], [number, 0, 0, 0x20, 0, 0, 0, 0]);
        assert_eq!(sent[0].content[8..11], [0xaa, 0xaa, 3]);
    }

    room.hear(data(OWN, Some((0, 1)), 0x800, b"hello"));
    let expected = [&OWN[..], &OTHER, &[8, 0], b"hello"].concat();
    assert_eq!(room.radio.receive(), Some(expected));
    room.hear(data(OWN, Some((0, 1)), 0x800, b"hello"));
    room.hear(data(OWN, None, 0x800, b"forged"));
    room.hear(data(OTHER, Some((0, 2)), 0x800, b"for others"));
    assert_eq!((room.radio.receive(), room.events()), (None, vec![]));
    room.hear(data([0xff; 6], Some((1, 1)), 0x806, b"who"));
    assert!(room.radio.receive().is_some());
}

#[test]
fn a_farewell_is_only_believed_with_a_key() {
    let mut room = Room::new(OLD);
    room.open();
    room.hear((WHOLE, frame([0xc0, 0], OWN, 2, &[3, 0])));
    let content = [&[1, 0, 0, 0x20, 0, 0, 0, 0][..], &[3, 0]].concat();
    room.hear((OPENED, frame([0xc0, 0x40], OWN, 3, &content)));
    let events = room.events();
    let safe = |event: &RadioEvent| matches!(event, RadioEvent::Heard { safe: true, .. });
    assert_eq!(events.iter().map(safe).collect::<Vec<_>>(), [false, true]);
}

#[test]
fn leaving_undoes_everything() {
    let mut room = Room::new(NEW);
    room.open();
    room.fake.keep_frames(true);
    assert!(room.radio.send(&ethernet(OTHER)));
    room.ask(RadioRequest::Leave);
    let commands = room.fake.commands();
    let expected = [
        KEY,
        KEY,
        QUEUE_LIMITS,
        BEACON_FILTER,
        SHARES,
        MAC,
        STAY_ON_CHANNEL,
        STATION,
        FLUSH,
        STATION,
        REMOVE_STATION,
        BINDING,
        MAC,
        PHY,
    ];
    let names: Vec<u8> = commands.iter().map(|it| it.1).collect();
    assert_eq!(names, codes(&expected));
    assert_eq!(u16_at(&commands[0].2, 2), Some(0x808), "the key is gone");
    for index in [6, 11, 12] {
        assert_eq!(u32_at(&commands[index].2, 4), Some(REMOVE));
    }
    assert_eq!(commands[8].2, [0x20, 0, 0, 0, 2, 0, 0, 0]);
    assert!(!room.radio.is_open());
    room.fake.keep_frames(false);
    room.fake.sent();
    room.open();
    assert!(room.radio.send(&ethernet(OTHER)));
    let sent = room.fake.sent();
    assert_eq!(
        (sent.len(), sent[0].content[0]),
        (1, 1),
        "a new key counts anew"
    );
}

#[test]
fn a_card_that_keeps_its_frames_starts_again() {
    let mut room = Room::new(OLD);
    room.open();
    room.fake.keep_frames(true);
    room.fake.never_let_go();
    assert!(room.radio.send(&ethernet(OTHER)));
    let reason = room.radio.request(RadioRequest::Leave).unwrap_err();
    assert_eq!(reason, "does not let go of its frames");
}

#[test]
fn a_connection_that_the_card_does_not_want_is_undone() {
    let mut room = Room::new(NEW);
    room.fake.answer_with(STATION, &[2, 0, 0, 0]);
    room.ask(RadioRequest::Tune(station(6)));
    assert_eq!(room.events(), [RadioEvent::Tuned(false)]);
    assert_eq!(room.names()[4..], codes(&[BINDING, MAC, PHY]));
    room.ask(RadioRequest::Tune(station(181)));
    assert_eq!(room.events(), [RadioEvent::Tuned(false)]);
    assert_eq!(room.names(), [], "the card does not have this channel");
    room.fake.answer_with(STATION, &[1, 0, 0, 0]);
    // It has no time to stay, but that does not matter.
    room.fake.answer_with(STAY_ON_CHANNEL, &[1; 16]);
    room.ask(RadioRequest::Tune(station(36)));
    assert_eq!(room.events(), [RadioEvent::Tuned(true)]);
}

#[test]
fn a_lost_access_point_is_told() {
    let missing = |count: u32| [[0; 4], count.to_le_bytes()].concat();
    let mut room = Room::new(OLD);
    room.open();
    room.tell(MISSED_BEACONS, &missing(MISSING));
    assert_eq!(room.events(), []);
    room.tell(MISSED_BEACONS, &missing(MISSING + 1));
    assert_eq!(room.events(), [RadioEvent::Lost]);
}

#[test]
fn a_broken_card_is_told() {
    let reason = |change: fn(&Fake)| {
        let mut room = Room::new(NEW);
        change(&room.fake);
        room.radio.work().unwrap_err()
    };
    let text = reason(|fake| fake.cause(PROGRAM_FAILED));
    assert_eq!(text, format!("stopped with the error {ERROR:#x}"));
    assert_eq!(reason(|it| it.cause(CARD_FAILED)), "stopped with an error");
    assert_eq!(reason(Fake::go_away), "does not answer any more");
    let text = reason(|fake| fake.switch_radio(true));
    assert!(text.starts_with("is switched off"));
    let text = reason(|fake| fake.tell(TOO_HOT, &[110, 0, 0, 0]));
    assert_eq!(text, "is too hot, it says 110 °C");
}

#[test]
fn frames_that_never_go_out_are_noticed() {
    let mut room = Room::new(OLD);
    room.open();
    room.fake.keep_frames(true);
    let count = (0..300).take_while(|_| room.radio.send(&ethernet(OTHER)));
    assert_eq!(count.count(), 224, "then the ring is full");
    room.radio.work().unwrap();
    room.fake.computer().wait(Duration::from_secs(15));
    let reason = room.radio.work().unwrap_err();
    assert_eq!(reason, "does not send any more");
}

#[test]
fn the_rings_go_round() {
    let mut room = Room::new(NEW);
    room.open();
    for number in 0..1500u32 {
        let content = number.to_le_bytes();
        let frame = [&ethernet(OTHER)[..], &content].concat();
        assert!(room.radio.send(&frame));
        assert!(room.fake.sent()[0].content.ends_with(&content));
        room.hear((WHOLE, beacon()));
    }
    for _ in 0..300 {
        room.ask(RadioRequest::Scan { name: vec![] });
        room.tell(SCAN_DONE, &[]);
        assert_eq!(room.events().last(), Some(&RadioEvent::ScanDone));
    }
}

#[test]
fn nothing_from_the_air_breaks_the_driver() {
    let mut random = random();
    let mut room = Room::new(OLD);
    room.open();
    for _ in 0..20_000 {
        let packet = noise(&mut random);
        if random().is_multiple_of(2) {
            room.hear((random() | WHOLE, packet));
        } else {
            let names = [HEARD, RECEIVED, STAYS_ON_CHANNEL, SEND, MEASURED];
            let name = names[random() as usize % names.len()];
            room.tell(name, &packet);
        }
        room.events();
        while room.radio.receive().is_some() {}
    }
}
