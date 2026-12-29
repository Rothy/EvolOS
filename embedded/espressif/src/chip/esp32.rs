//! What only the ESP32 has. The sources are in `SOURCES.md`.

use esp_hal::{Blocking, peripherals::RMT_CH1, rtc_cntl::SocResetReason, uart::Uart};
use evolos_device::{Start, Task, Voltage};
use evolos_embedded::PinUse;

pub const NAME: &str = "ESP32";
pub const PINS: usize = 40;
pub const BOOTLOADER: &[u8] = include_bytes!("../../bootloader/esp32.bin");
pub const BOOTLOADER_START: u32 = 0x1000;

/// Another chip on the board makes USB out of it.
pub type Cable = Uart<'static, Blocking>;

macro_rules! cable {
    ($chip:ident) => {
        esp_hal::uart::Uart::new($chip.UART0, esp_hal::uart::Config::default())
            .expect("the usual speed is possible")
            .with_tx($chip.GPIO1)
            .with_rx($chip.GPIO3)
    };
}
pub(crate) use cable;

pub fn rule(pin: u8) -> PinUse {
    match pin {
        4 | 13 | 14 | 18 | 19 | 21..=23 | 25..=27 | 32 | 33 => PinUse::Free,
        0 | 2 | 5 | 12 | 15 => PinUse::Caution(Task::Start),
        // Many modules have a second memory at 16 and 17.
        6..=11 | 16 | 17 => PinUse::Needed(Task::Flash),
        1 | 3 => PinUse::Needed(Task::Usb),
        // 34 to 39 exist, but can only read.
        _ => PinUse::Missing,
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

/// # Safety
/// Nothing else may use this channel.
pub unsafe fn pulse_channel() -> RMT_CH1<'static> {
    // SAFETY: as above.
    unsafe { RMT_CH1::steal() }
}

/// Not built yet. The pins that measure are 32 to 39, and nobody has compared
/// this chip with a meter.
///
/// # Safety
/// None is needed.
pub unsafe fn voltage(_: u8) -> Option<Voltage> {
    None
}
