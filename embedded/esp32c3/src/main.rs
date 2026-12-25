//! EvolOS Embedded for the ESP32-C3. It answers requests that come over USB.
#![no_std]
#![no_main]

mod board;

use esp_hal::{
    main,
    peripherals::TIMG0,
    time::Duration,
    timer::timg::{MwdtStage, Wdt},
    usb::usb_serial_jtag::{Config, TxConfig, UsbSerialJtag},
};
use evolos_device::{
    Request,
    frame::{self, MAX_FRAME, Receiver},
};
use evolos_embedded::Node;

esp_bootloader_esp_idf::esp_app_desc!();

/// After this time without a sign of life, the chip starts again.
const HANG: Duration = Duration::from_secs(5);
/// A PC that does not listen must not stop the device.
const SEND: Duration = Duration::from_millis(100);

#[main]
fn main() -> ! {
    let chip = esp_hal::init(esp_hal::Config::default());
    let mut watchdog = Wdt::<TIMG0>::new();
    watchdog.set_timeout(MwdtStage::Stage0, HANG);
    watchdog.enable();

    // SAFETY: Nothing else in this program creates a driver for a pin that
    // the rules of the board allow.
    let mut node = Node::start(unsafe { board::Chip::new(chip.FLASH) });

    let config = Config::default().with_tx(TxConfig::default().with_timeout(SEND));
    let mut usb = UsbSerialJtag::new(chip.USB_DEVICE, chip.GPIO19, chip.GPIO18, config)
        .expect("these are the USB pins of this chip");
    let mut receiver = Receiver::new();
    let mut data = [0; 64];
    let mut answer = [0; MAX_FRAME];
    loop {
        watchdog.feed();
        let count = usb.read_buffered(&mut data).unwrap_or(0);
        for &byte in &data[..count] {
            let Some(request) = receiver.push::<Request>(byte) else {
                continue;
            };
            let reply = node.answer(&request);
            if let Some(mut rest) = frame::write(request.number, &reply, &mut answer) {
                while let Ok(sent @ 1..) = usb.write(rest) {
                    rest = &rest[sent..];
                }
                let _ = usb.flush();
            }
        }
    }
}

/// Starts again at once, which brings all outputs to their safe state.
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    esp_hal::system::software_reset()
}
