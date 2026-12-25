//! The pins and the memory of the ESP32-C3.

use core::ptr::addr_of;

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
use evolos_device::{Pull, Start, Task};
use evolos_embedded::{Board, Facts, MAX_KEPT, Rule};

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

    /// The part of the memory that `partitions.csv` calls settings.
    fn settings<T>(
        &mut self,
        run: impl FnOnce(FlashRegion<'_, 'static>) -> Option<T>,
    ) -> Option<T> {
        let flash = self.flash.as_mut()?;
        let mut table = [0; PARTITION_TABLE_MAX_LEN];
        let table = read_partition_table(flash, &mut table).ok()?;
        let entry = table
            .iter()
            .find(|entry| entry.label_as_str() == "settings")?;
        run(entry.as_flash_region(flash).ok()?)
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
            free_memory: free_memory(),
            start: start(),
        }
    }

    fn load(&mut self, slot: usize, data: &mut [u8; MAX_KEPT]) -> bool {
        self.settings(|mut region| region.read(slot_start(slot), data).ok())
            .is_some()
    }

    fn save(&mut self, slot: usize, data: &[u8; MAX_KEPT]) -> bool {
        let start = slot_start(slot);
        self.settings(|mut region| {
            region.erase(start, start + SECTOR).ok()?;
            region.write(start, data).ok()
        })
        .is_some()
    }
}

/// There is no heap, so everything that no variable needs belongs to the
/// stack. This is what the stack has left right now.
fn free_memory() -> u32 {
    unsafe extern "C" {
        static _stack_end: u8;
    }
    let here = 0u8;
    (addr_of!(here) as u32).saturating_sub(addr_of!(_stack_end) as u32)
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
