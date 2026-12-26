//! The pins and the memory of the ESP32-C3.

use esp_bootloader_esp_idf::partitions::{
    FlashRegion, PARTITION_TABLE_MAX_LEN, read_partition_table,
};
use esp_hal::{
    Blocking, efuse,
    flash::{Config, Flash},
    gpio::{AnyPin, Flex, InputConfig, Level, Pull as Resistor},
    peripherals::FLASH,
    rtc_cntl::{SocResetReason, reset_reason},
    system::Cpu,
    time::Instant,
};
use evolos_device::{PART, Pull, Start, Task};
use evolos_embedded::{Board, Entry, Facts, MAX_KEPT, Rule};

const PINS: usize = 22;
const SECTOR: u32 = Flash::<Blocking>::SECTOR_SIZE;

pub struct Chip {
    flash: Option<Flash<'static, Blocking>>,
    pins: [Option<Flex<'static>>; PINS],
}

impl Chip {
    /// # Safety
    /// There must be no other driver for a pin that [`Board::rule`] allows.
    pub unsafe fn new(flash: FLASH<'static>) -> Self {
        Self {
            flash: Flash::new(flash, Config::default()).ok(),
            pins: [const { None }; PINS],
        }
    }

    fn pin(&mut self, pin: u8) -> Option<&mut Flex<'static>> {
        if !matches!(self.rule(pin), Rule::Free | Rule::Caution(_)) {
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

/// The names of the two places for a firmware.
const PLACES: [&str; 2] = ["ota_0", "ota_1"];
const CHOICE: &str = "otadata";

/// The number that `bootloader/sdkconfig.defaults` gives to the bootloader that
/// can go back to the old firmware. It follows the headers of the image and
/// four other bytes, see `esp_bootloader_desc_t` in ESP-IDF.
const BOOTLOADER: u32 = 1_165_361_153;
const BOOTLOADER_NUMBER: u32 = 0x24;

impl Chip {
    /// Runs something with the place that does not run.
    fn other<T>(&mut self, run: impl FnOnce(FlashRegion<'_, 'static>) -> Option<T>) -> Option<T> {
        let running = self.running()?;
        self.partition(PLACES[1 - running], run)
    }
}

fn slot_start(slot: usize) -> u32 {
    slot as u32 * SECTOR
}

impl Board for Chip {
    /// The sources are in `SOURCES.md`.
    fn rule(&self, pin: u8) -> Rule {
        match pin {
            0 | 1 | 3..=7 | 10 => Rule::Free,
            2 | 8 | 9 => Rule::Caution(Task::Start),
            20 | 21 => Rule::Caution(Task::StartMessages),
            11..=17 => Rule::Needed(Task::Flash),
            18 | 19 => Rule::Needed(Task::Usb),
            _ => Rule::Missing,
        }
    }

    fn output(&mut self, pin: u8, high: bool) {
        if let Some(pin) = self.pin(pin) {
            pin.apply_input_config(&InputConfig::default());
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

    fn is_high(&self, pin: u8) -> bool {
        let pin = self.pins.get(usize::from(pin)).and_then(Option::as_ref);
        pin.is_some_and(Flex::is_high)
    }

    fn facts(&self) -> Facts {
        let mut id = [0; 6];
        id.copy_from_slice(efuse::base_mac_address().as_bytes());
        Facts {
            chip: "ESP32-C3",
            firmware: env!("CARGO_PKG_VERSION"),
            id,
            uptime_seconds: Instant::now().duration_since_epoch().as_secs() as u32,
            free_memory: esp_alloc::HEAP.free() as u32,
            start: start(),
        }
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
        let flash = self.flash.as_mut()?;
        let mut number = [0; 1];
        flash.read(BOOTLOADER_NUMBER, &mut number).ok()?;
        if number != [BOOTLOADER] {
            return None;
        }
        let mut table = [0; PARTITION_TABLE_MAX_LEN];
        let table = read_partition_table(flash, &mut table).ok()?;
        let running = table.booted_partition().ok()??;
        PLACES
            .iter()
            .position(|name| running.label_as_str() == *name)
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
        self.other(|region| u32::try_from(region.capacity()).ok())
            .unwrap_or(0)
    }

    fn write_firmware(&mut self, start: u32, data: &[u8]) -> bool {
        // The memory takes only whole words. What is behind the end is not part
        // of the firmware.
        let mut words = [0xFF; PART];
        let Some(used) = words.get_mut(..data.len()) else {
            return false;
        };
        used.copy_from_slice(data);
        let words = &words[..data.len().next_multiple_of(4)];
        self.other(|mut region| {
            if start.is_multiple_of(SECTOR) {
                region.erase(start, start + SECTOR).ok()?;
            }
            region.write(start, words).ok()
        })
        .is_some()
    }

    fn read_firmware(&mut self, start: u32, data: &mut [u8; PART]) -> bool {
        self.other(|mut region| region.read(start, data).ok())
            .is_some()
    }
}

fn start() -> Start {
    use SocResetReason::*;
    match reset_reason(Cpu::ProCpu) {
        Some(ChipPowerOn) => Start::Power,
        Some(CoreUsbUart | CoreUsbJtag) => Start::Cable,
        Some(CoreSw | Cpu0Sw) => Start::Crash,
        Some(
            CoreMwdt0 | CoreMwdt1 | CoreRtcWdt | Cpu0Mwdt0 | Cpu0Mwdt1 | Cpu0RtcWdt | SysRtcWdt
            | SysSuperWdt,
        ) => Start::Hang,
        Some(SysBrownOut) => Start::LowVoltage,
        _ => Start::Other,
    }
}
