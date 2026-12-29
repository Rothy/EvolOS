use super::*;
use crate::boot::is_switched_off;
use crate::commands::*;
use crate::fake::{ERROR, Fake, NEW, OLD, OWN};
use crate::frames::tests::{POINT, frame, received};
use crate::registers::{CARD_FAILED, PROGRAM_FAILED, part};
use evolos_protocol::RadioKey;

const HOME: &[u8] = b"Home";
const OTHER: [u8; 6] = [2, 0, 0, 0, 0, 5];
const WHOLE: u32 = 3;
const OPENED: u32 = WHOLE | 1 << 6 | 2 << 8 | 1 << 11;

struct Room {
    fake: Fake,
    radio: Radio<Fake, Fake>,
}

fn station(channel: u8) -> Station {
    Station {
        address: POINT,
        channel,
        interval: 100,
        rates: [0x82, 0x84, 12, 108].into(),
        short_preamble: false,
        short_slot: true,
        protect: false,
        safe_farewells: false,
    }
}

fn beacon() -> Vec<u8> {
    let mut body = vec![0; 12];
    body.extend([0, 4]);
    body.extend(HOME);
    body.extend([5, 4, 0, 1, 0, 0]);
    frame([0x80, 0], [0xff; 6], 1, &body)
}

fn key(kind: RadioKeyKind, id: u8) -> RadioRequest {
    RadioRequest::Key(RadioKey {
        kind,
        id,
        key: [7; 16],
        counter: [0; 6],
    })
}

/// Data for the network, with a number if it is encrypted.
fn data(to: [u8; 6], number: Option<(u8, u8)>, kind: u16, content: &[u8]) -> (u32, Vec<u8>) {
    let typed = [&[0xaa, 0xaa, 3, 0, 0, 0], &kind.to_be_bytes()[..], content].concat();
    match number {
        None => (WHOLE, frame([8, 2], to, 1, &typed)),
        Some((id, number)) => {
            let number = [number, 0, 0, id << 6 | 0x20, 0, 0, 0, 0];
            let content = [&number[..], &typed].concat();
            (OPENED, frame([8, 0x42], to, 1, &content))
        }
    }
}

impl Room {
    fn new(device: u16) -> Room {
        let fake = Fake::new(device);
        let radio = Radio::start(fake.clone(), fake.clone(), device);
        let radio = radio.unwrap_or_else(|reason| panic!("the card {reason}"));
        let room = Room { fake, radio };
        room.fake.commands();
        room
    }

    fn ask(&mut self, request: RadioRequest) {
        self.radio.request(request).unwrap();
        self.radio.work().unwrap();
    }

    fn hear(&mut self, (status, frame): (u32, Vec<u8>)) {
        let is_new = self.fake.device() == NEW;
        self.fake
            .tell(RECEIVED, &received(is_new, 0, status, &frame));
        self.radio.work().unwrap();
    }

    fn events(&mut self) -> Vec<RadioEvent> {
        std::iter::from_fn(|| self.radio.next_event()).collect()
    }

    fn names(&self) -> Vec<(u8, u8)> {
        let commands = self.fake.commands();
        let names = commands.into_iter().map(|(group, code, _)| (group, code));
        names.collect()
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

fn start(fake: &Fake) -> Result<(), String> {
    Radio::start(fake.clone(), fake.clone(), fake.device()).map(drop)
}

fn both(mut test: impl FnMut(Room)) {
    for device in [OLD, NEW] {
        test(Room::new(device));
    }
}

fn ethernet(to: [u8; 6]) -> Vec<u8> {
    [&to[..], &OWN, &[8, 0], b"hello"].concat()
}

#[test]
fn a_card_starts() {
    for device in [OLD, NEW] {
        let room = Room::new(device);
        assert_eq!(room.radio.address(), OWN);
        let channels = &room.radio.card.channels;
        assert_eq!(channels.len(), 50);
        assert!(!channels.contains(&13), "forbidden in this country");
        assert!(!room.radio.is_open());
    }
}

#[test]
fn a_card_that_does_not_start_says_why() {
    let reason = |change: fn(&Fake)| {
        let fake = Fake::new(NEW);
        change(&fake);
        let reason = start(&fake).unwrap_err();
        assert_eq!(fake.part(part::RECEIVE_NEW), 0);
        reason
    };
    assert_eq!(reason(Fake::remove_files), "needs the file IWXTY.FW");
    let off = Fake::new(NEW);
    off.switch_radio(true);
    let text = start(&off).unwrap_err();
    assert_eq!(text, "is switched off with a switch or a key of this PC");
    assert!(is_switched_off(&off));
    off.switch_radio(false);
    assert!(!is_switched_off(&off));
    assert_eq!(start(&off), Ok(()));
    let damaged = reason(|fake| fake.put_file("IWXTY.FW", vec![0; 500]));
    assert!(!damaged.is_empty());
    assert!(reason(Fake::go_away).starts_with("does not"));
    let silent = reason(|fake| fake.be_silent(true));
    assert_eq!(silent, "does not answer, at the command 2/0x03");
    let refused = reason(|fake| fake.refuse(COUNTRY));
    assert_eq!(refused, "refuses the command 0/0xc8");
    let odd = reason(|fake| fake.answer_with(ABOUT_CARD, &[1]));
    assert_eq!(odd, "says nothing about itself");
}

#[test]
fn a_new_card_without_extra_settings_still_starts() {
    let fake = Fake::new(NEW);
    fake.put_file("IWXTYP.FW", vec![1; 30]);
    assert_eq!(start(&fake), Ok(()));
}

#[test]
fn a_scan_tells_what_it_heard() {
    both(|mut room| {
        room.hear((WHOLE, beacon()));
        assert_eq!(room.events(), [], "nobody asked");
        room.ask(RadioRequest::Scan { name: HOME.into() });
        assert_eq!(room.events(), []);
        room.hear((WHOLE, beacon()));
        room.fake.tell(SCAN_DONE, &[]);
        room.radio.work().unwrap();
        let [RadioEvent::Heard { signal, safe, .. }, RadioEvent::ScanDone] = room.events()[..]
        else {
            panic!("other events");
        };
        assert_eq!((signal, safe), (-60, false));
        assert_eq!(room.names(), [(0, SCAN.1)]);
    });
}

#[test]
fn a_scan_always_ends() {
    let mut room = Room::new(NEW);
    room.ask(RadioRequest::Scan { name: vec![] });
    room.fake.wait(SCAN_LIMIT);
    room.radio.work().unwrap();
    assert_eq!(room.events(), [RadioEvent::ScanDone]);
    room.ask(RadioRequest::Scan { name: vec![] });
    room.fake.tell(SCAN_ROUND_DONE, &[]);
    room.radio.work().unwrap();
    assert_eq!(room.events(), []);
    room.fake.wait(LAST_WORD);
    room.radio.work().unwrap();
    assert_eq!(room.events(), [RadioEvent::ScanDone]);
    room.ask(RadioRequest::Scan { name: vec![0; 33] });
    assert_eq!(room.events(), [RadioEvent::ScanDone]);
}

#[test]
fn a_connection_is_made_step_by_step() {
    both(|mut room| {
        room.ask(RadioRequest::Tune(station(6)));
        assert_eq!(room.events(), [RadioEvent::Tuned(true)]);
        let steps = [PHY, PATHS_OF_CHANNEL, MAC, BINDING, STATION, QUEUE];
        let more = [STATISTICS, STAY_ON_CHANNEL];
        let expected = steps.iter().chain(&more).map(|it| (it.0, it.1));
        assert_eq!(room.names(), expected.collect::<Vec<_>>());

        let hello = frame([0xb0, 0], POINT, 0, &[0, 0, 1, 0, 0, 0]);
        for part in split_frame(&hello) {
            room.ask(RadioRequest::Send(part));
        }
        let sent = room.fake.sent();
        assert_eq!((sent[0].flags, sent[0].rate), (0b11, 1 << 14));
        assert_eq!(sent[0].content, hello[24..]);
        room.hear((WHOLE, frame([0xb0, 0], OWN, 1, &[0, 0, 2, 0, 0, 0])));
        assert!(matches!(
            room.events()[..],
            [RadioEvent::Heard { safe: false, .. }]
        ));

        room.ask(RadioRequest::Associated { number: 0xc001 });
        assert_eq!(room.names(), [], "it does not know the beacons yet");
        room.hear((WHOLE, beacon()));
        let names = room.names();
        assert_eq!(names[..2], [(0, STATION.1), (0, MAC.1)]);
        assert_eq!(names.len(), 7);
        assert_eq!(room.events(), [RadioEvent::Signal(-60)]);
        room.hear((WHOLE, beacon()));
        assert_eq!((room.names(), room.events()), (vec![], vec![]));
    });
}

#[test]
fn the_handshake_and_data_pass() {
    both(|mut room| {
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
        assert_eq!((sent[0].flags, sent[0].header[1]), (0b111, 1));
        room.hear(data(OWN, None, 0x800, b"too early"));
        assert!(room.radio.send(&ethernet(OTHER)));
        assert_eq!((room.radio.receive(), room.fake.sent()), (None, vec![]));

        room.ask(key(RadioKeyKind::Pairwise, 0));
        room.ask(key(RadioKeyKind::Group, 1));
        room.ask(RadioRequest::Open);
        assert!(room.radio.is_open());
        assert!(room.radio.send(&ethernet(OTHER)));
        let sent = room.fake.sent();
        assert_eq!((sent[0].flags, sent[0].rate), (0, 0));
        assert_eq!(sent[0].header[1], 0x41, "encrypted for the access point");
        assert_eq!(sent[0].header[16..22], OTHER);

        room.hear(data(OWN, Some((0, 1)), 0x800, b"hello"));
        let expected = [&OWN[..], &OTHER, &[8, 0], b"hello"].concat();
        assert_eq!(room.radio.receive(), Some(expected));
        room.hear(data(OWN, Some((0, 1)), 0x800, b"hello"));
        room.hear(data(OWN, None, 0x800, b"forged"));
        room.hear(data(OWN, None, 0x888e, b"forged"));
        room.hear(data(OTHER, Some((0, 2)), 0x800, b"for others"));
        assert_eq!((room.radio.receive(), room.events()), (None, vec![]));
        room.hear(data([0xff; 6], Some((1, 1)), 0x806, b"who"));
        assert!(room.radio.receive().is_some());
    });
}

#[test]
fn a_farewell_is_only_believed_with_a_key() {
    let mut room = Room::new(OLD);
    room.open();
    room.hear((WHOLE, frame([0xc0, 0], OWN, 2, &[3, 0])));
    let content = [&[1, 0, 0, 0x20, 0, 0, 0, 0][..], &[3, 0]].concat();
    room.hear((OPENED, frame([0xc0, 0x40], OWN, 3, &content)));
    let events = room.events();
    let is_safe = |event: &RadioEvent| match event {
        RadioEvent::Heard { safe, .. } => *safe,
        _ => panic!("another event"),
    };
    assert_eq!(
        events.iter().map(is_safe).collect::<Vec<_>>(),
        [false, true]
    );
}

#[test]
fn leaving_undoes_everything() {
    both(|mut room| {
        room.open();
        room.ask(RadioRequest::Leave);
        let commands = room.fake.commands();
        let ends = |name: Name| {
            let mut last = commands.iter().rev();
            let command = last.find(|it| (it.0, it.1) == (name.0, name.1));
            let content = &command.expect("it is undone").2;
            crate::bytes::u32_at(content, if name == KEY { 0 } else { 4 })
        };
        for name in [KEY, MAC, BINDING, PHY] {
            assert_eq!(ends(name), Some(REMOVE), "{name:?}");
        }
        let at = |name: Name| {
            let mut places = commands.iter();
            places.position(|it| (it.0, it.1) == (name.0, name.1))
        };
        assert!(at(KEY) < at(QUEUE) && at(QUEUE) < at(REMOVE_STATION));
        assert!(at(REMOVE_STATION) < at(BINDING) && at(BINDING) < at(PHY));
        assert!(!room.radio.is_open());
        assert!(room.radio.send(&ethernet(OTHER)));
        assert_eq!(room.fake.sent(), []);
        room.open();
        assert!(room.radio.send(&ethernet(OTHER)));
        assert_eq!(room.fake.sent().len(), 1);
    });
}

#[test]
fn a_connection_that_the_card_does_not_want_is_undone() {
    let mut room = Room::new(NEW);
    room.fake.answer_with(STATION, &[2, 0, 0, 0]);
    room.ask(RadioRequest::Tune(station(6)));
    assert_eq!(room.events(), [RadioEvent::Tuned(false)]);
    assert_eq!(room.names()[5..], [(0, BINDING.1), (0, MAC.1), (0, PHY.1)]);
    room.ask(RadioRequest::Tune(station(13)));
    assert_eq!(room.events(), [RadioEvent::Tuned(false)]);
    assert_eq!(room.names(), [], "it may not send there");
    room.fake.answer_with(STATION, &[1, 0, 0, 0]);
    room.ask(RadioRequest::Tune(station(36)));
    assert_eq!(room.events(), [RadioEvent::Tuned(true)]);
}

#[test]
fn a_key_is_replaced() {
    let mut room = Room::new(NEW);
    room.open();
    room.ask(key(RadioKeyKind::Group, 2));
    assert_eq!(room.names(), [(5, KEY.1)]);
    room.ask(key(RadioKeyKind::Group, 1));
    assert_eq!(room.names(), [(5, KEY.1); 2], "the old one goes first");
}

#[test]
fn a_lost_access_point_is_told() {
    let missing = |count: u32| [[0; 4], count.to_le_bytes()].concat();
    let mut room = Room::new(OLD);
    room.fake.tell(NEW_MISSED_BEACONS, &missing(99));
    room.radio.work().unwrap();
    assert_eq!(room.events(), []);
    room.open();
    room.fake.tell(NEW_MISSED_BEACONS, &missing(MISSING));
    room.radio.work().unwrap();
    assert_eq!(room.events(), []);
    room.fake.tell(MISSED_BEACONS, &missing(MISSING + 1));
    room.radio.work().unwrap();
    assert_eq!(room.events(), [RadioEvent::Lost]);
    room.ask(RadioRequest::Tune(station(6)));
    room.ask(RadioRequest::Associated { number: 1 });
    room.events();
    room.fake.wait(PATIENCE);
    room.radio.work().unwrap();
    assert_eq!(room.events(), [RadioEvent::Lost], "no beacon came");
}

#[test]
fn a_scan_works_while_joined() {
    let mut room = Room::new(NEW);
    room.ask(RadioRequest::Tune(station(6)));
    room.events();
    room.ask(RadioRequest::Scan { name: vec![] });
    assert_eq!(room.events(), [RadioEvent::ScanDone], "not while it joins");
    room.open();
    room.ask(RadioRequest::Scan { name: vec![] });
    assert_eq!(room.names(), [(0, SCAN.1)]);
    room.hear((WHOLE, beacon()));
    assert_eq!(room.events().len(), 1);
    room.ask(RadioRequest::Tune(station(11)));
    assert_eq!(room.events(), [RadioEvent::Tuned(true)]);
    assert_eq!(room.names()[0], (0, END_SCAN.1));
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
    room.fake.wait(Duration::from_secs(15));
    let reason = room.radio.work().unwrap_err();
    assert_eq!(reason, "does not send any more");
}

#[test]
fn the_rings_go_round() {
    both(|mut room| {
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
            room.fake.tell(SCAN_DONE, &[]);
            room.radio.work().unwrap();
            assert_eq!(room.events().last(), Some(&RadioEvent::ScanDone));
        }
    });
}

#[test]
fn a_long_ride_keeps_its_count() {
    let mut room = Room::new(NEW);
    room.open();
    for _ in 0..70_000 {
        assert!(room.radio.send(&ethernet(OTHER)));
        room.radio.work().unwrap();
    }
    assert_eq!(room.fake.sent().len(), 70_000);
}

#[test]
fn an_old_card_puts_packets_together() {
    let mut room = Room::new(OLD);
    room.ask(RadioRequest::Scan { name: vec![] });
    let heard = received(false, 0, WHOLE, &beacon());
    let packets = [
        (RECEIVED, heard.clone()),
        (RECEIVED, heard),
        (SCAN_DONE, vec![]),
    ];
    room.fake.tell_all(&packets);
    room.radio.work().unwrap();
    assert_eq!(room.events().len(), 3);
}

#[test]
fn nothing_from_the_air_breaks_the_driver() {
    let mut seed = 1u32;
    let mut random = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    both(|mut room| {
        room.open();
        for round in 0..20_000 {
            let length = random() as usize % 200;
            let mut packet: Vec<u8> = (0..length).map(|_| random() as u8).collect();
            if round % 2 == 0 && length > 70 {
                let frame = &packet[70..];
                let is_new = room.fake.device() == NEW;
                let mut bytes = frame.to_vec();
                if bytes.len() > 24 {
                    bytes[10..16].copy_from_slice(&POINT);
                    bytes[0] &= 0x8c;
                }
                packet = received(is_new, random() as u8, random() | WHOLE, &bytes);
            }
            room.fake.tell(RECEIVED, &packet);
            room.radio.work().unwrap();
            room.events();
            while room.radio.receive().is_some() {}
        }
    });
}
