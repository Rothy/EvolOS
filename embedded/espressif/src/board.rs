//! The pins and the memory of the chip.

use esp_bootloader_esp_idf::partitions::{
    FlashRegion, PARTITION_TABLE_MAX_LEN, read_partition_table,
};
use esp_hal::{
    Blocking, efuse,
    flash::{Config, Flash},
    gpio::{AnyPin, Flex, InputConfig, Level, OutputConfig, Pull as Resistor},
    i2c::master::{Config as BusConfig, I2c, SoftwareTimeout},
    peripherals::{FLASH, I2C0},
    rtc_cntl::reset_reason,
    system::Cpu,
    time::{Duration, Instant, Rate},
};
use evolos_device::{Ear, Heard, PART, Pull, Start, Voltage};
use evolos_embedded::{Board, Entry, Facts, MAX_KEPT, PinUse, Wires};

use crate::{
    chip::{self, BOOTLOADER, BOOTLOADER_START, PINS},
    ear,
};

const SECTOR: u32 = Flash::<Blocking>::SECTOR_SIZE;

pub struct Chip {
    flash: Option<Flash<'static, Blocking>>,
    places: Option<Places>,
    pins: [Option<Flex<'static>>; PINS],
    bus: Option<I2c<'static, Blocking>>,
}

/// Every known part can do this, also with long wires.
const SPEED: Rate = Rate::from_khz(100);
/// Longer than one line of a screen takes. Without it, a wire that is held
/// low would stop the chip.
const PATIENCE: Duration = Duration::from_millis(50);

impl Chip {
    /// # Safety
    /// There must be no other driver for the first I2C bus, and none for a pin
    /// that [`Board::rule`] allows.
    pub unsafe fn new(flash: FLASH<'static>) -> Self {
        let mut flash = Flash::new(flash, Config::default()).ok();
        Self {
            places: flash.as_mut().and_then(places),
            flash,
            pins: [const { None }; PINS],
            bus: None,
        }
    }

    fn may_use(&self, pin: u8) -> bool {
        matches!(self.rule(pin), PinUse::Free | PinUse::Caution(_))
    }

    fn pin(&mut self, pin: u8) -> Option<&mut Flex<'static>> {
        if !self.may_use(pin) {
            return None;
        }
        // SAFETY: Each pin gets one driver, and `new` rules out others.
        let new = || Flex::new(unsafe { AnyPin::steal(pin) });
        Some(self.pins.get_mut(usize::from(pin))?.get_or_insert_with(new))
    }

    /// A part of the memory, by its name in `partitions.csv`.
    fn partition<T>(
        &mut self,
        name: &str,
        run: impl FnOnce(FlashRegion<'_, 'static>) -> Option<T>,
    ) -> Option<T> {
        let flash = self.flash.as_mut()?;
        let mut table = [0; PARTITION_TABLE_MAX_LEN];
        let table = read_partition_table(flash, &mut table).ok()?;
        let entry = table.iter().find(|entry| entry.label_as_str() == name)?;
        run(entry.as_flash_region(flash).ok()?)
    }
}

/// The two places for a firmware, as start and length, and which one runs.
struct Places {
    all: [(u32, u32); 2],
    running: usize,
}

/// `None` if the bootloader could not go back to this firmware.
fn places(flash: &mut Flash<'_, Blocking>) -> Option<Places> {
    if !goes_back(flash) {
        return None;
    }
    let mut table = [0; PARTITION_TABLE_MAX_LEN];
    let table = read_partition_table(flash, &mut table).ok()?;
    let place = |name| {
        let entry = table.iter().find(|entry| entry.label_as_str() == name)?;
        Some((entry.offset(), entry.len()))
    };
    let all = [place("ota_0")?, place("ota_1")?];
    let booted = table.booted_partition().ok()??.offset();
    let running = all.iter().position(|&(start, _)| start == booted)?;
    Some(Places { all, running })
}

const CHOICE: &str = "otadata";

/// The tool that installs it sets the kind of memory in the header, and with
/// it the hash at the end. What is between them stays the same.
const HEADER: usize = 24;
const HASH: usize = 32;

/// Whether the bootloader on the chip is ours, which can go back.
fn goes_back(flash: &mut Flash<'_, Blocking>) -> bool {
    let ours = &BOOTLOADER[HEADER..BOOTLOADER.len() - HASH];
    let mut start = BOOTLOADER_START + HEADER as u32;
    ours.chunks(4 * 64).all(|ours| {
        let mut words = [0; 64];
        let words = &mut words[..ours.len() / 4];
        let read = flash.read(start, words).is_ok();
        start += ours.len() as u32;
        read && ours
            .chunks(4)
            .eq(words.iter().map(|word| word.to_le_bytes()))
    })
}

impl Chip {
    /// Where something is in the memory that belongs to the place that does not
    /// run. `None` if it does not fit there.
    fn other(&self, start: u32, length: usize) -> Option<u32> {
        let places = self.places.as_ref()?;
        let (first, room) = places.all[1 - places.running];
        let end = start.checked_add(u32::try_from(length).ok()?)?;
        (end <= room).then_some(first + start)
    }
}

fn slot_start(slot: usize) -> u32 {
    slot as u32 * SECTOR
}

impl Board for Chip {
    type Bus = I2c<'static, Blocking>;

    fn rule(&self, pin: u8) -> PinUse {
        chip::rule(pin)
    }

    fn output(&mut self, pin: u8, high: bool) {
        if let Some(pin) = self.pin(pin) {
            pin.apply_input_config(&InputConfig::default());
            // A bus leaves a pin that only pulls down.
            pin.apply_output_config(&OutputConfig::default());
            pin.set_level(Level::from(high));
            pin.set_output_enable(true);
            // To measure what really arrives at the pin.
            pin.set_input_enable(true);
        }
    }

    fn input(&mut self, pin: u8, pull: Pull) {
        let resistor = match pull {
            Pull::None => Resistor::None,
            Pull::Up => Resistor::Up,
            Pull::Down => Resistor::Down,
        };
        if let Some(pin) = self.pin(pin) {
            pin.set_output_enable(false);
            pin.apply_input_config(&InputConfig::default().with_pull(resistor));
            pin.set_input_enable(true);
        }
    }

    fn release(&mut self, pin: u8) {
        if let Some(pin) = self.pin(pin) {
            pin.set_output_enable(false);
            pin.apply_input_config(&InputConfig::default());
            pin.set_input_enable(false);
        }
    }

    fn connect(&mut self, wires: Option<Wires>) {
        self.bus = None;
        let Some(Wires { data, clock }) = wires else {
            return;
        };
        if data == clock || !self.may_use(data) || !self.may_use(clock) {
            return;
        }
        for pin in [data, clock] {
            self.pins[usize::from(pin)] = None;
        }
        let config = BusConfig::default()
            .with_frequency(SPEED)
            .with_software_timeout(SoftwareTimeout::Transaction(PATIENCE));
        // SAFETY: The bus before is gone, and so are the drivers of both pins.
        // `new` rules out others.
        self.bus = unsafe {
            I2c::new(I2C0::steal(), config).ok().map(|bus| {
                bus.with_sda(AnyPin::steal(data))
                    .with_scl(AnyPin::steal(clock))
            })
        };
    }

    fn bus(&mut self) -> Option<&mut Self::Bus> {
        self.bus.as_mut()
    }

    fn is_high(&self, pin: u8) -> bool {
        let pin = self.pins.get(usize::from(pin)).and_then(Option::as_ref);
        pin.is_some_and(Flex::is_high)
    }

    fn voltage(&mut self, pin: u8) -> Option<Voltage> {
        if !self.may_use(pin) {
            return None;
        }
        self.pins[usize::from(pin)] = None;
        // SAFETY: The driver of this pin is gone, and `new` rules out others.
        unsafe { chip::voltage(pin) }
    }

    fn listen(&mut self, ear: Option<Ear>) {
        let ear = ear.filter(|ear| self.may_use(ear.pin));
        if let Some(ear) = ear {
            self.pins[usize::from(ear.pin)] = None;
        }
        ear::listen(ear);
    }

    fn heard(&mut self, from: u32) -> Heard {
        ear::heard(from)
    }

    fn facts(&self) -> Facts {
        let mut id = [0; 6];
        id.copy_from_slice(efuse::base_mac_address().as_bytes());
        Facts {
            chip: chip::NAME,
            firmware: env!("CARGO_PKG_VERSION"),
            id,
            uptime_seconds: Instant::now().duration_since_epoch().as_secs() as u32,
            free_memory: esp_alloc::HEAP.free() as u32,
            start: reset_reason(Cpu::ProCpu).map_or(Start::Other, chip::start),
        }
    }

    fn milliseconds(&self) -> u64 {
        Instant::now().duration_since_epoch().as_millis()
    }

    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool {
        self.partition("settings", |mut region| {
            region.read(slot_start(slot), data).ok()
        })
        .is_some()
    }

    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool {
        let start = slot_start(slot);
        self.partition("settings", |mut region| {
            region.erase(start, start + SECTOR).ok()?;
            region.write(start, data).ok()
        })
        .is_some()
    }

    fn running(&mut self) -> Option<usize> {
        self.places.as_ref().map(|places| places.running)
    }

    fn load_choice(&mut self, index: usize) -> Option<Entry> {
        let mut entry = [0; size_of::<Entry>()];
        self.partition(CHOICE, |mut region| {
            region.read(slot_start(index), &mut entry).ok()
        })?;
        Some(entry)
    }

    fn save_choice(&mut self, index: usize, entry: &Entry) -> bool {
        let start = slot_start(index);
        self.partition(CHOICE, |mut region| {
            region.erase(start, start + SECTOR).ok()?;
            region.write(start, entry).ok()
        })
        .is_some()
    }

    fn room(&mut self) -> u32 {
        let places = self.places.as_ref();
        places.map_or(0, |places| places.all[1 - places.running].1)
    }

    fn write_firmware(&mut self, start: u32, data: &[u8]) -> bool {
        // The memory takes only whole words. What is behind the end is not part
        // of the firmware.
        let mut words = [u32::MAX; PART / 4];
        let Some(used) = words.get_mut(..data.len().div_ceil(4)) else {
            return false;
        };
        for (word, bytes) in used.iter_mut().zip(data.chunks(4)) {
            let mut whole = [0xFF; 4];
            whole[..bytes.len()].copy_from_slice(bytes);
            *word = u32::from_le_bytes(whole);
        }
        let Some(at) = self.other(start, size_of_val(used)) else {
            return false;
        };
        let Some(flash) = &mut self.flash else {
            return false;
        };
        // SAFETY: `other` leads only to the place that does not run, and
        // nothing uses it before the next start.
        unsafe {
            (!start.is_multiple_of(SECTOR) || flash.erase(at, at + SECTOR).is_ok())
                && flash.write(at, used).is_ok()
        }
    }

    fn read_firmware(&mut self, start: u32, data: &mut [u8; PART]) -> bool {
        let mut words = [0; PART / 4];
        let Some(at) = self.other(start, PART) else {
            return false;
        };
        let Some(flash) = &mut self.flash else {
            return false;
        };
        let read = flash.read(at, &mut words).is_ok();
        for (bytes, word) in data.chunks_mut(4).zip(words) {
            bytes.copy_from_slice(&word.to_le_bytes());
        }
        read
    }
}
