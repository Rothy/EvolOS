//! The network card: start, and frames in both directions.

use crate::{
    Family, chipset, i82574,
    registers::*,
    ring::{EXTENDED, Receiving, Sending},
};
use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::{Broken, Ethernet};

/// Gaps between frames, in units of the card.
const FRAME_GAPS: u32 = 8 | 8 << 10 | 6 << 20;
/// About 64 microseconds. The card must not get a zero.
const REPORT_DELAY: u32 = 64;
/// How long the card may take to send one frame.
const PATIENCE: Duration = Duration::from_secs(5);
/// How often the driver tries to adapt the card to a new connection.
const ATTEMPTS: usize = 3;
/// Numbers that tell a developer in which state the card was.
const DIAGNOSIS: [usize; 4] = [STATUS, CTRL_EXT, FWSM, EXTCNF_CTRL];

type Prepared<M> = ([u8; 6], Receiving<M>, Sending<M>);

pub struct Card<R, P, M> {
    hardware: Hardware<R, P>,
    family: Family,
    address: [u8; 6],
    receiving: Receiving<M>,
    sending: Sending<M>,
    /// Cable and speed as the driver last saw them.
    connection: u32,
    /// Attempts left to adapt to the connection.
    attempts: usize,
    /// The frame that waits to be sent, and since when.
    waiting: Option<(usize, Duration)>,
}

impl<R: Memory, P: Fn(Duration), M: DeviceMemory> Card<R, P, M> {
    /// The reason of a failure continues the sentence "the card ...".
    pub fn start(registers: R, family: Family, memory: [M; 2], pause: P) -> Result<Self, String> {
        let hardware = Hardware { registers, pause };
        match Self::prepare(&hardware, family, memory) {
            Ok((address, receiving, sending)) => Ok(Card {
                hardware,
                family,
                address,
                receiving,
                sending,
                connection: 0,
                attempts: 0,
                waiting: None,
            }),
            Err(reason) => {
                let [a, b, c, d] = DIAGNOSIS.map(|register| hardware.read(register));
                Err(format!("{reason} ({a:x} {b:x} {c:x} {d:x})"))
            }
        }
    }

    fn prepare(
        card: &Hardware<R, P>,
        family: Family,
        memory: [M; 2],
    ) -> Result<Prepared<M>, Reason> {
        if card.read(STATUS) == u32::MAX {
            return Err("does not answer");
        }
        card.change(CTRL_EXT, 0, ctrl_ext::DRIVER_LOADED);
        if family.is_chipset() {
            chipset::reset(card)?;
        } else {
            i82574::reset(card)?;
        }
        if card.read(STATUS) == u32::MAX || card.has(CTRL, ctrl::RESET) {
            return Err("does not come back from its reset");
        }
        card.change(CTRL_EXT, 0, ctrl_ext::DRIVER_LOADED);
        let address = hardware_address(card).ok_or("has no valid address")?;
        if family.is_chipset() {
            chipset::set_up(card)?;
        } else {
            i82574::set_up(card);
        }
        let groups = if family.is_chipset() { 32 } else { 128 };
        (0..groups).for_each(|group| card.write(MTA + group * 4, 0));

        card.change(
            CTRL,
            ctrl::FORCE_SPEED | ctrl::FORCE_DUPLEX | ctrl::MASTER_DISABLE,
            ctrl::LINK_UP,
        );
        // If the firmware keeps the PHY, it has set up the connection as well.
        if !family.is_chipset() || chipset::may_reset_phy(card) {
            card.with_phy(family.is_chipset(), |phy| phy.negotiate())?;
        }

        let [receive, send] = memory;
        let sending = Sending::new(send, &card.registers, &EXTENDED);
        card.write(TIPG, FRAME_GAPS);
        card.write(TIDV, REPORT_DELAY);
        card.write(TADV, REPORT_DELAY);
        card.write(
            TCTL,
            tctl::ENABLE
                | tctl::PAD
                | tctl::COLLISION_THRESHOLD
                | tctl::COLLISION_DISTANCE
                | tctl::RETRY_LATE
                | tctl::MANY_REQUESTS,
        );
        if family == Family::Chipset100 {
            chipset::limit_requests(card);
        }

        card.write(RDTR, 0);
        card.write(RADV, 0);
        card.change(RFCTL, 0, rfctl::EXTENDED);
        card.change(RXCSUM, 7 << 8, 0);
        let receiving = Receiving::new(receive, &card.registers, &EXTENDED);
        let accepted = rctl::MULTICAST | rctl::BROADCAST;
        card.write(RCTL, rctl::ENABLE | accepted | rctl::STRIP_CHECKSUM);
        receiving.open(&card.registers);
        Ok((address, receiving, sending))
    }
}

impl<R: Memory, P: Fn(Duration), M: DeviceMemory> Ethernet for Card<R, P, M> {
    fn address(&self) -> [u8; 6] {
        self.address
    }

    fn has_cable(&mut self) -> bool {
        let status = self.hardware.read(STATUS);
        if status == u32::MAX {
            return false;
        }
        let connection = status & (status::LINK | status::SPEED | status::FULL_DUPLEX);
        let has_cable = status & status::LINK != 0;
        if connection != self.connection {
            self.connection = connection;
            let must_adapt = has_cable && self.family.is_chipset();
            self.attempts = if must_adapt { ATTEMPTS } else { 0 };
        }
        if self.attempts > 0 {
            // The PHY is still busy with the new connection.
            self.hardware.pause(50);
            self.attempts = match chipset::adapt(&self.hardware, status) {
                Ok(()) => 0,
                Err(_) => self.attempts - 1,
            };
        }
        has_cable
    }

    fn speed(&mut self) -> Option<u32> {
        match self.connection & (status::LINK | status::SPEED) {
            connection if connection & status::LINK == 0 => None,
            connection if connection == status::LINK | status::SPEED_10 => Some(10),
            connection if connection == status::LINK | status::SPEED_100 => Some(100),
            // The card describes this speed in two ways.
            _ => Some(1000),
        }
    }

    fn has_stopped(&mut self, time: Duration) -> bool {
        let receiving = self.hardware.read(RCTL);
        if receiving == u32::MAX || receiving & rctl::ENABLE == 0 {
            return true;
        }
        let frame = self.sending.waiting();
        self.waiting = match (frame, self.waiting) {
            _ if self.connection & status::LINK == 0 => None,
            (Some(frame), Some((last, since))) if frame == last => Some((frame, since)),
            (frame, _) => frame.map(|frame| (frame, time)),
        };
        let since = self.waiting.map_or(time, |(_, since)| since);
        time.saturating_sub(since) >= PATIENCE
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken> {
        self.receiving.receive(&self.hardware.registers)
    }

    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken> {
        Ok(self.sending.send(&self.hardware.registers, frame))
    }
}

/// The card reads its address from its permanent memory during a reset.
fn hardware_address<R: Memory, P: Fn(Duration)>(card: &Hardware<R, P>) -> Option<[u8; 6]> {
    let (low, high) = (card.read(RAL), card.read(RAH));
    let [a, b, c, d] = low.to_le_bytes();
    let [e, f, ..] = high.to_le_bytes();
    let address = [a, b, c, d, e, f];
    let is_valid = high & ADDRESS_VALID != 0 && a & 1 == 0 && address != [0; 6];
    is_valid.then_some(address)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fake::{Behavior, Fake},
        phy,
        ring::{BYTES, tests::Device},
    };
    use evolos_cell::fake::Ram;

    const ADDRESS: [u8; 6] = [0x52, 0x54, 0, 0x12, 0x34, 0x56];
    const FAMILIES: [Family; 3] = [Family::Card, Family::Chipset100, Family::Chipset300];

    type Started = Card<Fake, fn(Duration), Ram>;

    fn start_with(
        family: Family,
        behavior: Behavior,
        prepare: impl FnOnce(&Fake),
    ) -> (Fake, [Device; 2], Result<Started, String>) {
        let fake = Fake::new(family.is_chipset(), behavior);
        prepare(&fake);
        let memory = [Ram::new(BYTES, 0x1000_0000), Ram::new(BYTES, 0x7_2000_0000)];
        let devices = memory.clone().map(|memory| Device {
            registers: fake.ram.clone(),
            memory,
        });
        let card = Card::start(fake.clone(), family, memory, (|_| {}) as fn(Duration));
        (fake, devices, card)
    }

    fn start(family: Family, behavior: Behavior) -> (Fake, [Device; 2], Result<Started, String>) {
        start_with(family, behavior, |_| {})
    }

    /// The reason of a failure without the numbers.
    fn text(card: Result<Started, String>) -> String {
        let reason = card.err().expect("starts");
        let (text, numbers) = reason.split_once(" (").unwrap();
        assert_eq!(numbers.split(' ').count(), 4);
        text.into()
    }

    fn reason(family: Family, behavior: Behavior) -> String {
        text(start(family, behavior).2)
    }

    #[test]
    fn every_family_starts_and_moves_frames() {
        for family in FAMILIES {
            for has_firmware in [false, true] {
                let behavior = Behavior {
                    has_firmware,
                    ..Behavior::default()
                };
                let (fake, [receive, send], card) = start(family, behavior);
                let mut card = card.unwrap();
                assert_eq!(card.address(), ADDRESS);
                assert_eq!(fake.get(RCTL), 0x0400_8012);
                assert_eq!(fake.get(TCTL), 0x1103_F0FA);
                assert_eq!(fake.get(CTRL) & 0x1844, ctrl::LINK_UP);
                assert_eq!(fake.get(EXTCNF_CTRL), 0);
                assert_ne!(fake.get(CTRL_EXT) & ctrl_ext::DRIVER_LOADED, 0);
                assert_eq!(fake.phy(phy::CONTROL) & 0x1A00, 0x1200);
                assert!(!card.has_stopped(Duration::ZERO));

                assert!(receive.deliver_frame(&[3; 80]));
                assert_eq!(card.receive(), Ok(Some(vec![3; 80])));
                assert_eq!(card.receive(), Ok(None));
                assert_eq!(card.send(&[4; 90]), Ok(true));
                assert_eq!(send.take(), Some(vec![4; 90]));
            }
        }
    }

    #[test]
    fn permanent_memory_is_never_written() {
        // Flash, NVM and the registers that lead to them.
        const PERMANENT: [usize; 4] = [0x14, 0x1C, 0x102C, 0x12030];
        for family in FAMILIES {
            let (fake, _, card) = start(family, Behavior::default());
            let mut card = card.unwrap();
            fake.connect(status::LINK | status::SPEED_1000 | status::FULL_DUPLEX);
            card.has_cable();
            let writes = fake.writes.borrow();
            assert!(!writes.is_empty());
            for (register, _) in writes.iter() {
                assert!(!PERMANENT.contains(register), "{register:x}");
                assert_ne!(*register, EECD, "also FEXTNVM6, a clock");
            }
        }
    }

    #[test]
    fn interrupts_stay_off_and_registers_rest_after_a_reset() {
        for family in FAMILIES {
            let (fake, _, card) = start(family, Behavior::default());
            card.unwrap();
            assert!(fake.written(0xD0).is_empty());
            assert!(fake.written(IMC).contains(&u32::MAX));
            assert_eq!(fake.resets(), 1);
        }
    }

    #[test]
    fn only_generation_100_limits_its_requests() {
        for family in FAMILIES {
            let (fake, _, card) = start(family, Behavior::default());
            card.unwrap();
            let is_limited = family == Family::Chipset100;
            assert_eq!(fake.get(IOSFPC) != 0, is_limited);
            assert_eq!(fake.get(TARC[0]) >> 28 & 3 == 2, is_limited);
        }
    }

    #[test]
    fn a_card_without_registers_is_refused() {
        for family in FAMILIES {
            let (_, _, card) = start_with(family, Behavior::default(), |fake| {
                fake.ram.write(STATUS, u32::MAX);
            });
            assert_eq!(text(card), "does not answer");
        }
    }

    #[test]
    fn a_card_without_a_valid_address_is_refused() {
        for address in [[0; 6], [0x01, 0, 0x5E, 0, 0, 1], [0xFF; 6]] {
            for family in FAMILIES {
                let behavior = Behavior {
                    address,
                    ..Behavior::default()
                };
                assert_eq!(reason(family, behavior), "has no valid address");
            }
        }
    }

    #[test]
    fn a_silent_cable_port_is_refused() {
        for family in FAMILIES {
            let behavior = Behavior {
                phy_answers: false,
                ..Behavior::default()
            };
            let (fake, _, card) = start(family, behavior);
            assert_eq!(text(card), "gets no answer from its cable port");
            assert_eq!(fake.get(EXTCNF_CTRL), 0, "the firmware gets it back");
        }
    }

    #[test]
    fn a_cable_port_kept_by_the_firmware_is_refused() {
        for family in FAMILIES {
            let behavior = Behavior {
                shares_phy: false,
                ..Behavior::default()
            };
            assert_eq!(reason(family, behavior), "keeps its cable port to itself");
        }
    }

    #[test]
    fn a_crashed_driver_does_not_lock_out_the_next_one() {
        for family in FAMILIES {
            let (_, _, card) = start_with(family, Behavior::default(), |fake| {
                fake.ram.write(EXTCNF_CTRL, extcnf::SOFTWARE);
            });
            card.unwrap();
        }
    }

    #[test]
    fn a_reset_without_end_is_refused() {
        for family in FAMILIES {
            let behavior = Behavior {
                resets: false,
                ..Behavior::default()
            };
            assert_eq!(
                reason(family, behavior),
                "does not come back from its reset"
            );
        }
    }

    #[test]
    fn a_connection_of_the_firmware_is_left_alone() {
        let behavior = Behavior {
            has_firmware: true,
            may_reset_phy: false,
            ..Behavior::default()
        };
        let (fake, _, card) = start(Family::Chipset100, behavior);
        card.unwrap();
        assert_eq!(fake.phy(phy::CONTROL), 0);
        let commands = fake.written(CTRL);
        assert!(commands.iter().all(|value| value & ctrl::PHY_RESET == 0));
    }

    #[test]
    fn a_sleeping_port_is_woken_up() {
        let behavior = Behavior {
            sleeps: true,
            ..Behavior::default()
        };
        let (fake, _, card) = start(Family::Chipset100, behavior);
        card.unwrap();
        assert_eq!(fake.get(CTRL_EXT) & ctrl_ext::FORCE_SMBUS, 0);
        assert_eq!(fake.phy(phy::SMBUS) & 1, 0);
    }

    #[test]
    fn cable_and_speed_are_noticed() {
        let (fake, _, card) = start(Family::Chipset100, Behavior::default());
        let mut card = card.unwrap();
        assert!(!card.has_cable());
        let full = status::LINK | status::FULL_DUPLEX;
        for (connection, speed, gap, pointers) in [
            (full | status::SPEED_1000, 1000, 0x08, 0x18 << 2),
            (full | status::SPEED_100, 100, 0x0C, 0xC023),
            (full | status::SPEED_10, 10, 0x0C, 0xC023),
            (status::LINK | status::SPEED_10, 10, 0xFF, 0xC023),
            (status::LINK | status::SPEED_100, 100, 0x08, 0xC023),
        ] {
            fake.set_phy(phy::POINTER_GAP, 0);
            fake.set_phy(phy::ENERGY_EFFICIENT, 0x6001);
            fake.connect(connection);
            assert!(card.has_cable());
            assert_eq!(card.speed(), Some(speed));
            assert_eq!(fake.get(TIPG), FRAME_GAPS & !0x3FF | gap);
            assert_eq!(fake.phy(phy::POINTER_GAP), pointers);
            assert_eq!(fake.phy(phy::ENERGY_EFFICIENT), 1);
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
            let (fake, _, card) = start(Family::Card, Behavior::default());
            let mut card = card.unwrap();
            assert!(!card.has_stopped(Duration::ZERO));
            fake.ram.write(RCTL, value);
            assert!(card.has_stopped(Duration::ZERO));
        }
    }

    #[test]
    fn a_card_that_no_longer_sends_has_stopped() {
        let (fake, [_, send], card) = start(Family::Card, Behavior::default());
        let mut card = card.unwrap();
        let mut time = Duration::ZERO;
        let mut rounds = |card: &mut Started| {
            let start = time;
            time += PATIENCE;
            card.has_stopped(start) || card.has_stopped(time)
        };
        card.send(&[1; 60]).unwrap();
        assert!(!rounds(&mut card), "waits for a cable");
        fake.connect(status::LINK);
        card.has_cable();
        send.take();
        assert!(!rounds(&mut card), "has nothing to do");
        for _ in 0..200 {
            card.send(&[1; 60]).unwrap();
            card.send(&[1; 60]).unwrap();
            assert!(!card.has_stopped(Duration::ZERO));
            send.take();
            assert!(!card.has_stopped(PATIENCE), "makes progress");
            send.take();
            assert!(!card.has_stopped(PATIENCE));
        }
        card.send(&[1; 60]).unwrap();
        assert!(rounds(&mut card));
    }

    #[test]
    fn a_failed_adaptation_is_tried_again() {
        let connection = status::LINK | status::FULL_DUPLEX | status::SPEED_1000;
        let (fake, _, card) = start(Family::Chipset100, Behavior::default());
        let mut card = card.unwrap();
        fake.connect(connection);
        fake.fail_phy(1);
        assert!(card.has_cable());
        assert!(card.has_cable());
        assert_eq!(fake.phy(phy::POINTER_GAP), 0x18 << 2);

        let (fake, _, card) = start(Family::Chipset100, Behavior::default());
        let mut card = card.unwrap();
        fake.connect(connection);
        fake.fail_phy(usize::MAX);
        (0..ATTEMPTS).for_each(|_| assert!(card.has_cable()));
        let writes = fake.writes.borrow().len();
        assert!(card.has_cable());
        assert_eq!(fake.writes.borrow().len(), writes, "gives up");
    }

    #[test]
    fn the_card_sets_up_its_cable_port_by_itself() {
        let (fake, _, card) = start_with(Family::Chipset100, Behavior::default(), |fake| {
            fake.ram.write(EXTCNF_CTRL, extcnf::NO_AUTOMATIC_PHY_SETUP);
        });
        card.unwrap();
        assert_eq!(fake.get(EXTCNF_CTRL), 0);
        assert_ne!(fake.get(FEXTNVM11) & 1 << 13, 0);
    }
}
