//! What only the ESP32-C3 has. The sources are in `SOURCES.md`.

use esp_hal::{
    Blocking,
    analog::adc::{Adc, AdcCalCurve, AdcChannel, AdcConfig, Attenuation},
    gpio::AnalogPin,
    peripherals::{ADC1, GPIO0, GPIO1, GPIO2, GPIO3, GPIO4, RMT_CH2},
    rtc_cntl::SocResetReason,
    usb::usb_serial_jtag::UsbSerialJtag,
};
use evolos_device::{Start, Task, Voltage};
use evolos_embedded::PinUse;

pub const NAME: &str = "ESP32-C3";
pub const PINS: usize = 22;
pub const BOOTLOADER: &[u8] = include_bytes!("../../bootloader/esp32c3.bin");
pub const BOOTLOADER_START: u32 = 0;

/// The chip has a USB interface of its own.
pub type Cable = UsbSerialJtag<'static, Blocking>;

macro_rules! cable {
    ($chip:ident) => {
        esp_hal::usb::usb_serial_jtag::UsbSerialJtag::new(
            $chip.USB_DEVICE,
            $chip.GPIO19,
            $chip.GPIO18,
            esp_hal::usb::usb_serial_jtag::Config::default(),
        )
        .expect("these are the USB pins of this chip")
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

/// # Safety
/// Nothing else may use this channel.
pub unsafe fn pulse_channel() -> RMT_CH2<'static> {
    // SAFETY: as above.
    unsafe { RMT_CH2::steal() }
}

/// How often one question looks at the pin.
const LOOKS: u32 = 64;
/// One look takes some microseconds. Whoever waits longer waits for nothing.
const PATIENCE: u32 = 100_000;

/// # Safety
/// Nothing else may use the first converter, or this pin.
pub unsafe fn voltage(pin: u8) -> Option<Voltage> {
    // The pins have different types, so each one needs a line.
    macro_rules! at {
        ($($number:literal => $pin:ident),+) => {
            match pin {
                // SAFETY: as above.
                $($number => measure(unsafe { ADC1::steal() }, unsafe { $pin::steal() }),)+
                _ => None,
            }
        };
    }
    at!(0 => GPIO0, 1 => GPIO1, 2 => GPIO2, 3 => GPIO3, 4 => GPIO4)
}

/// With the correction that the manufacturer wrote into this very chip.
fn measure(converter: ADC1<'static>, pin: impl AdcChannel + AnalogPin) -> Option<Voltage> {
    let mut config = AdcConfig::new();
    let pin = config.enable_pin_with_cal::<_, AdcCalCurve<ADC1<'static>>>(pin, Attenuation::_11dB);
    let mut pin = pin.ok()?;
    let mut converter = Adc::new(converter, config).ok()?;
    let (mut low, mut sum, mut high) = (u16::MAX, 0, 0);
    for _ in 0..LOOKS {
        let look = (0..PATIENCE).find_map(|_| converter.read_oneshot(&mut pin).ok())?;
        (low, high) = (low.min(look), high.max(look));
        sum += u32::from(look);
    }
    Some(Voltage {
        low,
        mean: (sum / LOOKS) as u16,
        high,
    })
}
