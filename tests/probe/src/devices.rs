//! Uses a device that copies memory for whoever asks, as a driver would that
//! somebody has taken over. Source: the specification of `edu` in QEMU,
//! https://www.qemu.org/docs/master/specs/edu.html

use core::{mem::ManuallyDrop, time::Duration};
use evolos_cell::{
    Handle,
    api::{Error, PAGE, first},
    log, now, sleep,
};

const VENDOR_AND_DEVICE: u32 = 0x11E8_1234;
/// Memory of the device itself, which it copies from and to.
const BUFFER: u64 = 0x4_0000;
const BYTES: u64 = 64;

const FROM: usize = 0x80;
const TO: usize = 0x88;
const COUNT: usize = 0x90;
const COMMAND: usize = 0x98;
const START: u64 = 1;
const TO_MEMORY: u64 = 2;

struct Edu {
    settings: Handle,
    device: u16,
    registers: *mut u8,
}

impl Edu {
    fn find(hardware: &Handle) -> Option<Edu> {
        let settings = hardware.ports(0xCF8, 8).unwrap();
        let mut edu = Edu {
            settings,
            device: 0,
            registers: core::ptr::null_mut(),
        };
        edu.device = (0..32)
            .map(|number| number << 3)
            .find(|&device| edu.setting(device, 0) == VENDOR_AND_DEVICE)?;
        // Memory and requests of its own.
        edu.set(0x04, edu.setting(edu.device, 0x04) & 0xFFFF | 6);
        let address = edu.setting(edu.device, 0x10) & !0xF;
        let registers = hardware.device_memory(address.into(), PAGE, false).unwrap();
        edu.registers = registers.map(true).unwrap();
        Some(edu)
    }

    fn setting(&self, device: u16, offset: u32) -> u32 {
        let address = 1 << 31 | u32::from(device) << 8 | offset;
        self.settings.port_write(0, 4, address).unwrap();
        self.settings.port_read(4, 4).unwrap()
    }

    fn set(&self, offset: u32, value: u32) {
        self.setting(self.device, offset);
        self.settings.port_write(4, 4, value).unwrap();
    }

    fn register<T>(&self, offset: usize) -> *mut T {
        // SAFETY: All offsets lie in the mapped page.
        unsafe { self.registers.add(offset).cast() }
    }

    fn copy(&self, from: u64, to: u64, direction: u64) {
        // SAFETY: The registers stay mapped as long as this cell runs.
        unsafe {
            let command = START | direction;
            for (offset, value) in [(FROM, from), (TO, to), (COUNT, BYTES), (COMMAND, command)] {
                self.register::<u64>(offset).write_volatile(value);
            }
            let end = now() + Duration::from_secs(10);
            while self.register::<u64>(COMMAND).read_volatile() & START != 0 {
                assert!(now() < end, "the device does not answer");
                sleep(Duration::from_millis(5));
            }
        }
    }

    fn load(&self, address: u64) {
        self.copy(address, BUFFER, 0);
    }

    fn store(&self, address: u64) {
        self.copy(BUFFER, address, TO_MEMORY);
    }

    /// Sends the message of an interrupt that looks like broken hardware. It
    /// asks for an entry of the table, as QEMU never blocks the older messages.
    fn interrupt_as_error(&self) {
        const ERROR_VECTOR: u32 = 18;
        const RAISE: usize = 0x60;

        let mut place = self.setting(self.device, 0x34) & 0xFC;
        while self.setting(self.device, place) & 0xFF != 5 {
            place = self.setting(self.device, place) >> 8 & 0xFC;
            assert!(place != 0, "no messages for interrupts");
        }
        self.set(place + 4, 0xFEE0_0010);
        self.set(place + 8, 0);
        self.set(place + 12, ERROR_VECTOR);
        self.set(place, 1 << 16);
        // SAFETY: As in `copy`.
        unsafe { self.register::<u32>(RAISE).write_volatile(1) }
        sleep(Duration::from_millis(100));
    }
}

struct Block {
    words: *mut [u64; 8],
    address: u64,
}

impl Block {
    fn new(authority: &Handle, content: u64) -> Block {
        let handle = authority.dma_memory(PAGE).unwrap();
        let words = handle.map(true).unwrap().cast();
        let address = handle.physical().unwrap();
        let block = Block { words, address };
        block.write(content);
        block
    }

    fn write(&self, content: u64) {
        // SAFETY: Mapped with a whole page, and no device is busy with it.
        unsafe { self.words.write_volatile([content; 8]) }
    }

    fn holds(&self, content: u64) -> bool {
        // SAFETY: As in `write`.
        unsafe { self.words.read_volatile() == [content; 8] }
    }
}

/// Returns how much went wrong. Does nothing without the device.
pub fn check(info: &str) -> u32 {
    let hardware = ManuallyDrop::new(Handle::given(first::HARDWARE));
    let all = ManuallyDrop::new(Handle::given(first::DMA));
    let mut failed = 0;
    let mut expect = |name: &str, is_fine: bool| {
        if is_fine {
            log!("ok {name}");
        } else {
            log!("FAILED {name}");
            failed += 1;
        }
    };
    let Some(edu) = Edu::find(&hardware) else {
        return failed;
    };
    let own = all.dma_for(&[edu.device]);
    if !info.contains("devices limited") {
        expect("device-no-limit", own.err() == Some(Error::Denied));
        let block = Block::new(&all, 1);
        edu.load(block.address);
        block.write(2);
        edu.store(block.address);
        expect("device-without-limit", block.holds(1));
        return failed;
    }

    let own = own.unwrap();
    let foreign = own.dma_for(&[edu.device]).err();
    expect(
        "device-foreign-authority",
        foreign == Some(Error::WrongType),
    );
    let (inside, second) = (Block::new(&own, 1), Block::new(&own, 2));
    let outside = Block::new(&all, 3);
    edu.load(inside.address);
    edu.store(second.address);
    expect("device-own-memory", second.holds(1));
    edu.store(outside.address);
    expect("device-foreign-write", outside.holds(3));
    wait_for_log();
    edu.load(outside.address);
    edu.store(second.address);
    expect("device-foreign-read", !second.holds(3));
    wait_for_log();

    // Somebody else gets the memory, and the device still knows the address.
    let lent = own.dma_memory(PAGE).unwrap();
    let address = lent.physical().unwrap();
    edu.load(inside.address);
    edu.store(address);
    drop(lent);
    let next = Block::new(&all, 4);
    expect("device-memory-comes-back", next.address == address);
    edu.store(address);
    expect("device-old-memory", next.holds(4));

    // A new driver takes the device over.
    let new = all.dma_for(&[edu.device]).unwrap();
    let third = Block::new(&new, 5);
    edu.load(third.address);
    inside.write(6);
    edu.store(inside.address);
    expect("device-old-driver", inside.holds(6));
    third.write(7);
    edu.store(third.address);
    expect("device-new-driver", third.holds(5));

    wait_for_log();
    edu.interrupt_as_error();
    expect("device-interrupt", true);
    wait_for_log();
    failed
}

/// The kernel looks for refused attempts once a second, and QEMU keeps only one.
fn wait_for_log() {
    sleep(Duration::from_millis(1200));
}
