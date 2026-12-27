//! What only the ESP32-C3 has. The sources are in `SOURCES.md`.

use esp_hal::{Async, rtc_cntl::SocResetReason, usb::usb_serial_jtag::UsbSerialJtag};
use evolos_device::{Start, Task};
use evolos_embedded::PinUse;

pub const NAME: &str = "ESP32-C3";
pub const PINS: usize = 22;
pub const BOOTLOADER: &[u8] = include_bytes!("../../bootloader/esp32c3.bin");
pub const BOOTLOADER_START: u32 = 0;

/// The chip has a USB interface of its own.
pub type Cable = UsbSerialJtag<'static, Async>;

macro_rules! cable {
    ($chip:ident) => {
        esp_hal::usb::usb_serial_jtag::UsbSerialJtag::new(
            $chip.USB_DEVICE,
            $chip.GPIO19,
            $chip.GPIO18,
            esp_hal::usb::usb_serial_jtag::Config::default(),
        )
        .expect("these are the USB pins of this chip")
        .into_async()
    };
}
pub(crate) use cable;

pub fn rule(pin: u8) -> PinUse {
    match pin {
        0 | 1 | 3..=7 | 10 => PinUse::Free,
        2 | 8 | 9 => PinUse::Caution(Task::Start),
        20 | 21 => PinUse::Caution(Task::StartMessages),
        11..=17 => PinUse::Needed(Task::Flash),
        18 | 19 => PinUse::Needed(Task::Usb),
        _ => PinUse::Missing,
    }
}

pub fn start(reason: SocResetReason) -> Start {
    use SocResetReason::*;
    match reason {
        ChipPowerOn => Start::Power,
        CoreUsbUart | CoreUsbJtag => Start::Cable,
        CoreSw | Cpu0Sw => Start::Crash,
        CoreMwdt0 | CoreMwdt1 | CoreRtcWdt | Cpu0Mwdt0 | Cpu0Mwdt1 | Cpu0RtcWdt | SysRtcWdt
        | SysSuperWdt => Start::Hang,
        SysBrownOut => Start::LowVoltage,
        _ => Start::Other,
    }
}
