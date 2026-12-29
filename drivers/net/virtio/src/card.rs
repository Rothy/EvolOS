use crate::queue::{AVAILABLE, DESCRIPTORS, MOST_BUFFERS, Queue, USED};
use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};
use evolos_protocol::{Broken, Ethernet};

mod common {
    pub const DEVICE_FEATURE_SELECT: usize = 0x00;
    pub const DEVICE_FEATURE: usize = 0x04;
    pub const DRIVER_FEATURE_SELECT: usize = 0x08;
    pub const DRIVER_FEATURE: usize = 0x0C;
    pub const NUMBER_OF_QUEUES: usize = 0x12;
    pub const STATUS: usize = 0x14;
    pub const QUEUE_SELECT: usize = 0x16;
    pub const QUEUE_SIZE: usize = 0x18;
    pub const QUEUE_ENABLE: usize = 0x1C;
    pub const QUEUE_NOTIFY: usize = 0x1E;
    pub const QUEUE_DESCRIPTORS: usize = 0x20;
    pub const QUEUE_AVAILABLE: usize = 0x28;
    pub const QUEUE_USED: usize = 0x30;
}

mod status {
    pub const ACKNOWLEDGE: u8 = 1;
    pub const DRIVER: u8 = 2;
    pub const DRIVER_OK: u8 = 4;
    pub const FEATURES_OK: u8 = 8;
    pub const NEEDS_RESET: u8 = 64;
    pub const FAILED: u8 = 128;
}

const HAS_ADDRESS: u32 = 1 << 5;
const HAS_CABLE_STATE: u32 = 1 << 16;
/// Bit 32: the device follows version 1 or later.
const VERSION_1: u32 = 1 << 0;
/// Bit 33: the device reaches memory only the way the IOMMU allows.
const OBEYS_IOMMU: u32 = 1 << 1;
/// Bit 63.
const HAS_SPEED: u32 = 1 << 31;

const CABLE_STATE: usize = 6;
const CABLE: u16 = 1;
const SPEED: usize = 12;
/// Every larger value means that the speed is unknown.
const MOST_SPEED: u32 = 0x7FFF_FFFF;

const RECEIVE: u16 = 0;
const TRANSMIT: u16 = 1;
const RESET_ATTEMPTS: usize = 1000;

/// The structures of the device, as the manager found them.
pub struct Structures<R> {
    pub common: R,
    pub notify: R,
    /// Bytes between the notifications of two queues.
    pub multiplier: u32,
    pub device: R,
}

pub struct Card<R, M> {
    structures: Structures<R>,
    state: Prepared<M>,
}

struct Prepared<M> {
    receiving: Queue<M>,
    sending: Queue<M>,
    /// Where to notify each queue.
    notify: [usize; 2],
    has_cable_state: bool,
    has_speed: bool,
    address: [u8; 6],
}

impl<R: Memory, M: DeviceMemory> Card<R, M> {
    /// Resets and starts the device. `pause` waits a moment.
    pub fn start(
        structures: Structures<R>,
        memory: [M; 2],
        pause: impl Fn(),
    ) -> Result<Card<R, M>, &'static str> {
        let common = &structures.common;
        common.write(common::STATUS, 0u8);
        if !(0..RESET_ATTEMPTS).any(|_| {
            let is_reset = common.read::<u8>(common::STATUS) == 0;
            if !is_reset {
                pause();
            }
            is_reset
        }) {
            return Err("does not reset");
        }
        match Card::prepare(&structures, memory) {
            Ok(state) => {
                let card = Card { structures, state };
                card.notify(RECEIVE);
                Ok(card)
            }
            Err(reason) => {
                let state: u8 = common.read(common::STATUS);
                common.write(common::STATUS, state | status::FAILED);
                Err(reason)
            }
        }
    }

    fn prepare(structures: &Structures<R>, memory: [M; 2]) -> Result<Prepared<M>, &'static str> {
        let common = &structures.common;
        let mut state = 0;
        let mut add = |bit: u8| {
            state |= bit;
            common.write(common::STATUS, state);
        };
        add(status::ACKNOWLEDGE);
        add(status::DRIVER);

        let offered = |half: u32| {
            common.write(common::DEVICE_FEATURE_SELECT, half);
            common.read::<u32>(common::DEVICE_FEATURE)
        };
        let low = offered(0) & (HAS_ADDRESS | HAS_CABLE_STATE);
        let high = offered(1) & (VERSION_1 | OBEYS_IOMMU | HAS_SPEED);
        if high & VERSION_1 == 0 {
            return Err("is older than version 1");
        }
        if low & HAS_ADDRESS == 0 {
            return Err("does not tell its address");
        }
        for (half, features) in [(0u32, low), (1, high)] {
            common.write(common::DRIVER_FEATURE_SELECT, half);
            common.write(common::DRIVER_FEATURE, features);
        }
        add(status::FEATURES_OK);
        if common.read::<u8>(common::STATUS) & status::FEATURES_OK == 0 {
            return Err("refuses the features");
        }

        if common.read::<u16>(common::NUMBER_OF_QUEUES) < 2 {
            return Err("has too few queues");
        }
        let [receiving, sending] = memory;
        let size = queue_size(common, RECEIVE)?;
        let receiving = Queue::receiving(receiving, size);
        let first = enable(structures, RECEIVE, size, receiving.bus());
        let size = queue_size(common, TRANSMIT)?;
        let sending = Queue::sending(sending, size);
        let second = enable(structures, TRANSMIT, size, sending.bus());
        add(status::DRIVER_OK);

        Ok(Prepared {
            receiving,
            sending,
            notify: [first, second],
            has_cable_state: low & HAS_CABLE_STATE != 0,
            has_speed: high & HAS_SPEED != 0,
            address: core::array::from_fn(|index| structures.device.read(index)),
        })
    }

    fn notify(&self, queue: u16) {
        let place = self.state.notify[usize::from(queue)];
        self.structures.notify.write(place, queue);
    }
}

impl<R: Memory, M: DeviceMemory> Ethernet for Card<R, M> {
    fn address(&self) -> [u8; 6] {
        self.state.address
    }

    fn has_cable(&mut self) -> bool {
        !self.state.has_cable_state || self.structures.device.read::<u16>(CABLE_STATE) & CABLE != 0
    }

    fn speed(&mut self) -> Option<u32> {
        let speed = self
            .state
            .has_speed
            .then(|| self.structures.device.read(SPEED));
        speed.filter(|speed| (1..=MOST_SPEED).contains(speed))
    }

    fn has_stopped(&mut self, _time: Duration) -> bool {
        self.structures.common.read::<u8>(common::STATUS) & status::NEEDS_RESET != 0
    }

    fn receive(&mut self) -> Result<Option<Vec<u8>>, Broken> {
        let frame = self.state.receiving.receive()?;
        if frame.is_some() && self.state.receiving.should_notify() {
            self.notify(RECEIVE);
        }
        Ok(frame)
    }

    fn send(&mut self, frame: &[u8]) -> Result<bool, Broken> {
        let sent = self.state.sending.send(frame)?;
        if sent && self.state.sending.should_notify() {
            self.notify(TRANSMIT);
        }
        Ok(sent)
    }
}

fn queue_size(common: &impl Memory, queue: u16) -> Result<u16, &'static str> {
    common.write(common::QUEUE_SELECT, queue);
    match common.read::<u16>(common::QUEUE_SIZE) {
        0 => Err("lacks a queue"),
        size if size.is_power_of_two() => Ok(size.min(MOST_BUFFERS)),
        _ => Err("has a queue of a wrong size"),
    }
}

/// Returns where to notify the queue.
fn enable<R: Memory>(structures: &Structures<R>, queue: u16, size: u16, bus: u64) -> usize {
    let common = &structures.common;
    common.write(common::QUEUE_SELECT, queue);
    common.write(common::QUEUE_SIZE, size);
    for (register, part) in [
        (common::QUEUE_DESCRIPTORS, DESCRIPTORS),
        (common::QUEUE_AVAILABLE, AVAILABLE),
        (common::QUEUE_USED, USED),
    ] {
        let address = bus + part as u64;
        common.write(register, address as u32);
        common.write(register + 4, (address >> 32) as u32);
    }
    common.write(common::QUEUE_ENABLE, 1u16);
    let number: u16 = common.read(common::QUEUE_NOTIFY);
    usize::from(number) * structures.multiplier as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::{BYTES, tests::Device};
    use core::cell::RefCell;
    use evolos_cell::{Word, fake::Ram};
    use std::rc::Rc;

    const ADDRESS: [u8; 6] = [0x52, 0x54, 0, 0x12, 0x34, 0x56];

    struct Behavior {
        features: [u32; 2],
        accepts: bool,
        resets: bool,
        queues: [u16; 2],
    }

    const NORMAL: Behavior = Behavior {
        features: [
            HAS_ADDRESS | HAS_CABLE_STATE | 1 << 15,
            VERSION_1 | OBEYS_IOMMU | HAS_SPEED | 1 << 2,
        ],
        accepts: true,
        resets: true,
        queues: [256, 256],
    };

    /// Registers that react like those of a device, with a list of all writes.
    #[derive(Clone)]
    struct Fake {
        ram: Ram,
        behavior: Rc<Behavior>,
        writes: Rc<RefCell<Vec<(usize, u64)>>>,
        is_common: bool,
    }

    impl Fake {
        fn new(behavior: Rc<Behavior>, is_common: bool) -> Fake {
            let ram = Ram::new(64, 0);
            Fake {
                ram,
                behavior,
                writes: Rc::default(),
                is_common,
            }
        }

        fn written(&self, register: usize) -> Vec<u64> {
            let writes = self.writes.borrow();
            writes
                .iter()
                .filter(|(offset, _)| *offset == register)
                .map(|(_, value)| *value)
                .collect()
        }
    }

    impl Memory for Fake {
        fn read<T: Word>(&self, offset: usize) -> T {
            self.ram.read(offset)
        }

        fn write<T: Word>(&self, offset: usize, value: T) {
            let ram = &self.ram;
            ram.write(56, 0u64);
            ram.write(56, value);
            self.writes.borrow_mut().push((offset, ram.read(56)));
            ram.write(offset, value);
            if !self.is_common {
                return;
            }
            let behavior = &self.behavior;
            match offset {
                common::DEVICE_FEATURE_SELECT => {
                    let half: u32 = ram.read(offset);
                    ram.write(common::DEVICE_FEATURE, behavior.features[half as usize]);
                }
                common::STATUS => {
                    let mut state: u8 = ram.read(offset);
                    if state == 0 && !behavior.resets {
                        state = status::DRIVER_OK;
                    }
                    if !behavior.accepts {
                        state &= !status::FEATURES_OK;
                    }
                    ram.write(offset, state);
                }
                common::QUEUE_SELECT => {
                    let queue: u16 = ram.read(offset);
                    ram.write(common::QUEUE_SIZE, behavior.queues[usize::from(queue)]);
                    ram.write(common::QUEUE_NOTIFY, queue);
                }
                _ => {}
            }
        }
    }

    struct Setup {
        common: Fake,
        notify: Fake,
        device: Fake,
        memory: [Ram; 2],
    }

    impl Setup {
        fn new(behavior: Behavior) -> Setup {
            let behavior = Rc::new(behavior);
            let common = Fake::new(behavior.clone(), true);
            common.ram.write(common::NUMBER_OF_QUEUES, 3u16);
            let device = Fake::new(behavior.clone(), false);
            for (index, byte) in ADDRESS.iter().enumerate() {
                device.ram.write(index, *byte);
            }
            device.ram.write(CABLE_STATE, CABLE);
            Setup {
                common,
                notify: Fake::new(behavior, false),
                device,
                memory: [
                    Ram::new(BYTES, 0x7_1000_0000),
                    Ram::new(BYTES, 0x7_2000_0000),
                ],
            }
        }

        fn start(&self) -> Result<Card<Fake, Ram>, &'static str> {
            let structures = Structures {
                common: self.common.clone(),
                notify: self.notify.clone(),
                multiplier: 4,
                device: self.device.clone(),
            };
            Card::start(structures, self.memory.clone(), || {})
        }
    }

    #[test]
    fn the_device_is_started_in_the_right_order() {
        let setup = Setup::new(NORMAL);
        let card = setup.start().unwrap();
        assert_eq!(card.address(), ADDRESS);
        assert_eq!(setup.common.written(common::STATUS), [0, 1, 3, 11, 15]);
        let accepted = u64::from(HAS_ADDRESS | HAS_CABLE_STATE);
        let more = u64::from(HAS_SPEED | OBEYS_IOMMU | VERSION_1);
        assert_eq!(
            setup.common.written(common::DRIVER_FEATURE),
            [accepted, more]
        );
        assert_eq!(setup.common.written(common::QUEUE_SIZE), [64, 64]);
        assert_eq!(setup.common.written(common::QUEUE_ENABLE), [1, 1]);
        assert_eq!(
            setup.common.written(common::QUEUE_USED),
            [0x1000_0800, 0x2000_0800]
        );
        assert_eq!(setup.common.written(common::QUEUE_USED + 4), [7, 7]);
        assert_eq!(*setup.notify.writes.borrow(), [(0, 0)]);
    }

    #[test]
    fn frames_go_both_ways() {
        let setup = Setup::new(NORMAL);
        let mut card = setup.start().unwrap();
        let [receiving, sending] = setup.memory.clone();
        assert_eq!(card.send(&[5; 60]), Ok(true));
        assert_eq!(setup.notify.writes.borrow().last(), Some(&(4, 1)));
        assert_eq!(Device::new(sending, 64).collect(), Some(vec![5; 60]));
        assert_eq!(card.receive(), Ok(None));
        assert!(Device::new(receiving, 64).deliver(&[6; 99]));
        assert_eq!(card.receive(), Ok(Some(vec![6; 99])));
        assert_eq!(setup.notify.writes.borrow().last(), Some(&(0, 0)));
    }

    #[test]
    fn the_cable_and_errors_are_noticed() {
        let setup = Setup::new(NORMAL);
        let mut card = setup.start().unwrap();
        assert!(card.has_cable() && !card.has_stopped(Duration::ZERO));
        for (value, speed) in [
            (10_000, Some(10_000)),
            (MOST_SPEED, Some(MOST_SPEED)),
            (MOST_SPEED + 1, None),
            (u32::MAX, None),
            (0, None),
        ] {
            setup.device.ram.write(SPEED, value);
            assert_eq!(card.speed(), speed);
        }
        setup.device.ram.write(CABLE_STATE, 0u16);
        assert!(!card.has_cable());
        setup
            .common
            .ram
            .write(common::STATUS, status::NEEDS_RESET | 15);
        assert!(card.has_stopped(Duration::ZERO));

        let behavior = Behavior {
            features: [HAS_ADDRESS, VERSION_1],
            ..NORMAL
        };
        let setup = Setup::new(behavior);
        setup.device.ram.write(CABLE_STATE, 0u16);
        setup.device.ram.write(SPEED, 1000u32);
        let mut card = setup.start().unwrap();
        assert!(card.has_cable(), "unknown means yes");
        assert_eq!(card.speed(), None, "the device does not offer it");
    }

    #[test]
    fn unsuitable_devices_are_refused() {
        for (behavior, reason) in [
            (
                Behavior {
                    resets: false,
                    ..NORMAL
                },
                "does not reset",
            ),
            (
                Behavior {
                    accepts: false,
                    ..NORMAL
                },
                "refuses the features",
            ),
            (
                Behavior {
                    features: [HAS_ADDRESS, OBEYS_IOMMU],
                    ..NORMAL
                },
                "is older than version 1",
            ),
            (
                Behavior {
                    features: [0, VERSION_1],
                    ..NORMAL
                },
                "does not tell its address",
            ),
            (
                Behavior {
                    queues: [256, 0],
                    ..NORMAL
                },
                "lacks a queue",
            ),
            (
                Behavior {
                    queues: [100, 64],
                    ..NORMAL
                },
                "has a queue of a wrong size",
            ),
        ] {
            let setup = Setup::new(behavior);
            assert_eq!(setup.start().err(), Some(reason));
            let last = *setup.common.written(common::STATUS).last().unwrap() as u8;
            assert_eq!(last & status::DRIVER_OK, 0, "{reason}");
        }
    }
}
