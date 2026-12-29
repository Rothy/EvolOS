use super::*;
use crate::fake::{ADDRESS, Behavior, Fake, Wire};
use evolos_cell::fake::Ram;
use evolos_protocol::MAX_FRAME;

type Started = Card<Fake, Box<dyn Fn(Duration)>, Ram>;

const FULL: u32 = status::LINK | status::FULL_DUPLEX;

fn start_with(
    behavior: Behavior,
    prepare: impl FnOnce(&Fake),
) -> (Fake, [Wire; 2], Result<Started, String>) {
    let fake = Fake::new(behavior);
    prepare(&fake);
    let wires = [0x1000_0000, 0x7_2000_0000].map(|bus| Wire::new(&fake, bus));
    let memory = [wires[0].memory(), wires[1].memory()];
    let card = Card::start(fake.clone(), memory, fake.clock());
    (fake, wires, card)
}

fn start(behavior: Behavior) -> (Fake, [Wire; 2], Started) {
    let (fake, wires, card) = start_with(behavior, |_| {});
    (fake, wires, card.unwrap())
}

/// The reason of a failure without the numbers.
fn text(card: Result<Started, String>) -> String {
    let reason = card.err().expect("starts");
    let (text, numbers) = reason.split_once(" (").unwrap();
    assert_eq!(numbers.split(' ').count(), 4);
    text.into()
}

fn reason(behavior: Behavior) -> String {
    text(start_with(behavior, |_| {}).2)
}

#[test]
fn the_card_starts_and_moves_frames() {
    let (fake, [receive, send], mut card) = start(Behavior::default());
    assert_eq!(card.address(), ADDRESS);
    assert_eq!(fake.get(RCTL), 0x0400_8012);
    assert_eq!(fake.get(TCTL), 0x0103_F0FA);
    assert_eq!(fake.get(RXDCTL), 0x0201_0808);
    assert_eq!(fake.get(TXDCTL), 0x0200_0108);
    assert_eq!(fake.get(RXCSUM), 0);
    assert_eq!(fake.get(CTRL) & 0x1844, ctrl::LINK_UP);
    assert_ne!(fake.get(CTRL_EXT) & ctrl_ext::DRIVER_LOADED, 0);
    assert!(!card.has_stopped(Duration::ZERO));

    assert!(receive.deliver_frame(&[3; 80]));
    assert_eq!(card.receive(), Ok(Some(vec![3; 80])));
    assert_eq!(card.receive(), Ok(None));
    assert_eq!(card.send(&[4; 90]), Ok(true));
    assert_eq!(send.take(), Some(vec![4; 90]));
    assert_eq!(send.take(), None);
}

#[test]
fn the_cable_port_offers_every_speed_before_it_negotiates() {
    let (fake, _, _) = start(Behavior::default());
    assert_eq!(fake.phy(0, 4), 0x01E1);
    assert_eq!(fake.phy(0, 9), 0x0200);
    assert_eq!(fake.phy(7, 0x20), 0x0080);
    let last = fake.phy_writes.borrow().last().copied();
    assert_eq!(last, Some((0, 0x1340)), "negotiates from the start");
    assert_eq!(fake.get(PHPM) & phpm::DISCONNECT, 0);
    assert_eq!(fake.get(SW_FW_SYNC), 0, "the firmware gets it back");
    assert_eq!(fake.get(SWSM), 0);
}

#[test]
fn permanent_memory_is_never_written() {
    // EECD, the way to the NVM and the flash, and the memory inside the card.
    const PERMANENT: [usize; 10] = [
        0x10, 0x1C, 0x103C, 0x12010, 0x12014, 0x12018, 0x12048, 0x1204C, 0x12050, 0x12114,
    ];
    let (fake, _, mut card) = start(Behavior::default());
    fake.connect(FULL | status::SPEED_1000 | status::SPEED_2500);
    card.has_cable();
    let writes = fake.writes.borrow();
    assert!(!writes.is_empty());
    for (register, _) in writes.iter() {
        assert!(!PERMANENT.contains(register), "{register:x}");
        assert!(*register < 0x6000, "{register:x}");
    }
}

#[test]
fn interrupts_stay_off_and_one_reset_is_enough() {
    let (fake, _, _) = start(Behavior::default());
    for turns_on in [0x1504, 0x1508, 0x1520, 0x1524] {
        assert!(fake.written(turns_on).is_empty());
    }
    for turns_off in [IMC, EIMC] {
        assert_eq!(fake.written(turns_off), [u32::MAX; 2]);
    }
    let commands = fake.written(CTRL);
    let resets = commands.iter().filter(|value| *value & ctrl::RESET != 0);
    assert_eq!(resets.count(), 1);
}

#[test]
fn a_card_without_registers_is_refused() {
    let (_, _, card) = start_with(Behavior::default(), |fake| fake.connect(u32::MAX));
    assert_eq!(text(card), "does not answer");
}

#[test]
fn a_card_without_a_valid_address_is_refused() {
    for address in [[0; 6], [0x01, 0, 0x5E, 0, 0, 1], [0xFF; 6]] {
        let behavior = Behavior {
            address,
            ..Behavior::default()
        };
        assert_eq!(reason(behavior), "has no valid address");
    }
}

#[test]
fn a_silent_cable_port_is_refused() {
    let behavior = Behavior {
        phy_answers: false,
        ..Behavior::default()
    };
    let (fake, _, card) = start_with(behavior, |_| {});
    assert_eq!(text(card), "gets no answer from its cable port");
    assert_eq!(fake.get(SW_FW_SYNC), 0, "the firmware gets it back");
}

#[test]
fn the_driver_waits_for_the_firmware() {
    let behavior = Behavior {
        firmware_rounds: 50,
        ..Behavior::default()
    };
    start(behavior);
}

#[test]
fn a_cable_port_kept_by_the_firmware_is_refused() {
    let kept = "keeps its cable port to itself";
    let behavior = Behavior {
        firmware_rounds: usize::MAX,
        ..Behavior::default()
    };
    assert_eq!(reason(behavior), kept);
    let behavior = Behavior {
        keeps_semaphore: true,
        ..Behavior::default()
    };
    assert_eq!(reason(behavior), kept);
}

#[test]
fn a_crashed_driver_does_not_lock_out_the_next_one() {
    for (semaphore, owner) in [(0u32, 2u32), (1, 0), (3, 0), (3, 2)] {
        let (_, _, card) = start_with(Behavior::default(), |fake| {
            fake.ram.write(SWSM, semaphore);
            fake.ram.write(SW_FW_SYNC, owner);
            fake.ram.write(RCTL, rctl::ENABLE);
            fake.ram.write(TCTL, tctl::ENABLE);
        });
        card.unwrap();
    }
}

#[test]
fn a_reset_without_end_is_refused() {
    let behavior = Behavior {
        resets: false,
        ..Behavior::default()
    };
    assert_eq!(reason(behavior), "does not come back from its reset");
}

#[test]
fn a_queue_that_does_not_start_is_refused() {
    let behavior = Behavior {
        starts_queues: false,
        ..Behavior::default()
    };
    assert_eq!(reason(behavior), "does not start its queues");
}

#[test]
fn a_connection_of_the_firmware_is_left_alone() {
    let behavior = Behavior {
        keeps_connection: true,
        ..Behavior::default()
    };
    let (fake, _, _) = start(behavior);
    assert!(fake.phy_writes.borrow().is_empty());
    let commands = fake.written(CTRL);
    assert!(commands.iter().all(|value| value & ctrl::PHY_RESET == 0));
}

#[test]
fn cable_and_speed_are_noticed() {
    let (fake, _, mut card) = start(Behavior::default());
    assert!(!card.has_cable());
    for (connection, speed, gap) in [
        (FULL | 1 << 7 | 1 << 22, 2500, 11),
        (FULL | 1 << 7, 1000, 8),
        (FULL | 1 << 6, 100, 8),
        (status::LINK, 10, 8),
    ] {
        fake.connect(connection);
        assert!(card.has_cable());
        assert_eq!(card.speed(), Some(speed));
        assert_eq!(fake.get(TIPG), 0x0060_2000 | gap);
        let writes = fake.writes.borrow().len();
        assert!(card.has_cable());
        assert_eq!(fake.writes.borrow().len(), writes, "nothing changed");
    }
    fake.connect(0);
    assert!(!card.has_cable());
    assert_eq!(card.speed(), None);
    fake.connect(u32::MAX);
    assert!(!card.has_cable());
}

#[test]
fn a_card_that_vanishes_has_stopped() {
    for value in [0, u32::MAX] {
        let (fake, _, mut card) = start(Behavior::default());
        assert!(!card.has_stopped(Duration::ZERO));
        fake.ram.write(RCTL, value);
        assert!(card.has_stopped(Duration::ZERO));
    }
}

#[test]
fn a_card_that_no_longer_sends_has_stopped() {
    let (fake, [_, send], mut card) = start(Behavior::default());
    card.send(&[1; 60]).unwrap();
    assert!(!card.has_stopped(Duration::ZERO));
    assert!(!card.has_stopped(PATIENCE), "waits for a cable");
    fake.connect(FULL);
    card.has_cable();
    assert!(!card.has_stopped(PATIENCE));
    send.take();
    card.send(&[1; 60]).unwrap();
    assert!(!card.has_stopped(PATIENCE * 2), "makes progress");
    assert!(card.has_stopped(PATIENCE * 3));
}

#[test]
fn frames_arrive_in_order_for_many_rounds() {
    let (_, [receive, _], mut card) = start(Behavior::default());
    for round in 0..1000usize {
        let frame: Vec<u8> = (0..60 + round).map(|index| (index + round) as u8).collect();
        assert!(receive.deliver_frame(&frame));
        assert_eq!(card.receive(), Ok(Some(frame)));
        assert_eq!(card.receive(), Ok(None));
    }
}

#[test]
fn a_full_ring_loses_nothing_that_was_accepted() {
    let (_, [receive, _], mut card) = start(Behavior::default());
    let accepted = (0..200u8).take_while(|number| receive.deliver_frame(&[*number; 60]));
    assert_eq!(accepted.count(), 127);
    for number in 0..127 {
        assert_eq!(card.receive(), Ok(Some(vec![number; 60])));
    }
    assert_eq!(card.receive(), Ok(None));
    assert!(receive.deliver_frame(&[7; 60]));
}

#[test]
fn only_damaged_frames_are_dropped() {
    const GOOD: u32 = 3;
    let (_, [receive, _], mut card) = start(Behavior::default());
    receive.deliver(&[1; 60], GOOD | 1 << 31, 60);
    receive.deliver(&[1; 60], GOOD, 0);
    receive.deliver(&[1; 60], GOOD, MAX_FRAME + 1);
    // Checksums inside of the frame are for the network cell, and the lower
    // bits have no meaning.
    receive.deliver(&[2; 60], GOOD | 0x7FF0_0000, 60);
    assert_eq!(card.receive(), Ok(Some(vec![2; 60])));

    receive.deliver(&[1; 60], 1, 2048);
    receive.deliver_frame(&[1; 60]);
    receive.deliver_frame(&[3; 60]);
    assert_eq!(card.receive(), Ok(Some(vec![3; 60])));

    receive.deliver(&[1; 60], GOOD, 2049);
    assert_eq!(card.receive(), Err(Broken));
}

#[test]
fn sent_frames_reach_the_cable() {
    let (_, [_, send], mut card) = start(Behavior::default());
    for length in [60, 61, 1000, MAX_FRAME].repeat(100) {
        let frame: Vec<u8> = (0..length).map(|index| index as u8).collect();
        assert_eq!(card.send(&frame), Ok(true));
        assert_eq!(send.take(), Some(frame));
    }
    assert_eq!(card.send(&[5; 14]), Ok(true));
    let mut filled = vec![5; 14];
    filled.resize(60, 0);
    assert_eq!(send.take(), Some(filled));
    assert_eq!(card.send(&[0; MAX_FRAME + 1]), Ok(false));

    let accepted = (0..200u8).take_while(|number| card.send(&[*number; 60]) == Ok(true));
    assert_eq!(accepted.count(), 127);
    for number in 0..127 {
        assert_eq!(send.take(), Some(vec![number; 60]));
    }
    assert_eq!(send.take(), None);
}

#[test]
fn the_manifest_names_the_whole_family() {
    let manifest = include_str!("../../driver.toml");
    let mut ids: Vec<&str> = manifest
        .lines()
        .filter_map(|line| line.strip_prefix("device = \"")?.strip_suffix('"'))
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 14);
    for on_the_development_pc in ["15f2", "5502"] {
        assert!(ids.contains(&on_the_development_pc));
    }
}
