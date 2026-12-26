//! What only the ESP32 has. The sources are in `SOURCES.md`.

use esp_hal::{Async, rtc_cntl::SocResetReason, uart::Uart};
use evolos_device::{Start, Task};
use evolos_embedded::Rule;

pub const NAME: &str = "ESP32";
pub const PINS: usize = 40;
pub const BOOTLOADER: &[u8] = include_bytes!("../../bootloader/esp32.bin");
pub const BOOTLOADER_START: u32 = 0x1000;

/// Another chip on the board makes USB out of it.
pub type Cable = Uart<'static, Async>;

macro_rules! cable {
    ($chip:ident) => {
        esp_hal::uart::Uart::new($chip.UART0, esp_hal::uart::Config::default())
            .expect("the usual speed is possible")
            .with_tx($chip.GPIO1)
            .with_rx($chip.GPIO3)
            .into_async()
    };
}
pub(crate) use cable;

pub fn rule(pin: u8) -> Rule {
    match pin {
        4 | 13 | 14 | 18 | 19 | 21..=23 | 25..=27 | 32 | 33 => Rule::Free,
        0 | 2 | 5 | 12 | 15 => Rule::Caution(Task::Start),
        // Many modules have a second memory at 16 and 17.
        6..=11 | 16 | 17 => Rule::Needed(Task::Flash),
        1 | 3 => Rule::Needed(Task::Usb),
        // 34 to 39 exist, but can only read.
        _ => Rule::Missing,
    }
}

/// A restart over the cable looks like switching on the power.
pub fn start(reason: SocResetReason) -> Start {
    use SocResetReason::*;
    match reason {
        ChipPowerOn => Start::Power,
        CoreSw | Cpu0Sw => Start::Crash,
        CoreMwdt0 | CoreMwdt1 | CoreRtcWdt | CpuMwdt0 | Cpu0RtcWdt | SysRtcWdt => Start::Hang,
        SysBrownOut => Start::LowVoltage,
        _ => Start::Other,
    }
}
