//! EvolOS Embedded for chips of Espressif. It answers requests that come over USB
//! and joins a Wi-Fi network. There, it answers only its owners.
#![no_std]
#![no_main]

mod board;
mod chip;
mod connection;
mod radio;

use core::cell::RefCell;

use embassy_executor::Spawner;
use embassy_futures::join::{join, join5};
use embassy_net::{ConfigV6, DhcpConfig, Stack, StackResources};
use embassy_time::{Duration, Timer, with_timeout};
use esp_hal::{
    peripherals::TIMG0,
    rng::Rng,
    timer::timg::{MwdtStage, TimerGroup, Wdt},
};
use esp_radio::wifi::{ControllerConfig, Interface, WifiController};
use evolos_device::{
    Request,
    frame::{self, MAX_FRAME, Receiver},
};
use evolos_embedded::{Asker, Node};
use static_cell::StaticCell;

use board::Chip;
use chip::Cable;

esp_bootloader_esp_idf::esp_app_desc!();

/// After this time without a sign of life, the chip starts again.
const HANG: esp_hal::time::Duration = esp_hal::time::Duration::from_secs(5);
const SIGN_OF_LIFE: Duration = Duration::from_secs(1);
/// Short enough for a button.
const RULES: Duration = Duration::from_millis(10);
/// For the answer to whoever installs a firmware.
const LAST_ANSWER: Duration = Duration::from_millis(500);
/// A PC that does not listen must not stop the device.
const SEND: Duration = Duration::from_millis(200);
/// For the radio, besides the memory that starting the chip has left over.
const RADIO_MEMORY: usize = 64 << 10;

#[esp_hal::main]
async fn main(spawner: Spawner) -> ! {
    static NODE: StaticCell<RefCell<Node<Chip>>> = StaticCell::new();
    static RESOURCES: StaticCell<StackResources<{ connection::PLACES + 3 }>> = StaticCell::new();
    static FREE: StaticCell<connection::Free> = StaticCell::new();

    let chip = esp_hal::init(esp_hal::Config::default());
    let timers = TimerGroup::new(chip.TIMG0);
    let mut watchdog = timers.wdt;
    watchdog.set_timeout(MwdtStage::Stage0, HANG);
    watchdog.enable();

    // First of all, because a paired device needs it to load its key.
    esp_alloc::heap_allocator!(
        #[esp_hal::ram(reclaimed)]
        size: esp_bootloader_esp_idf::RECLAIMED_MEMORY_SIZE
    );
    esp_alloc::heap_allocator!(size: RADIO_MEMORY);

    // SAFETY: Nothing else in this program creates a driver for the first I2C
    // bus, or for a pin that the rules of the board allow.
    let node = &*NODE.init_with(|| RefCell::new(Node::start(unsafe { Chip::new(chip.FLASH) })));

    esp_rtos::start(timers.timer0);

    let usb = chip::cable!(chip);

    let radio = WifiController::new(chip.WIFI, ControllerConfig::default())
        .expect("nothing else uses the radio");
    let random = Rng::new();
    let seed = u64::from(random.random()) << 32 | u64::from(random.random());
    let resources = RESOURCES.init_with(StackResources::new);
    let mut config = embassy_net::Config::dhcpv4(DhcpConfig::default());
    config.ipv6 = ConfigV6::Static(radio::own_address());
    let (stack, mut runner) = embassy_net::new(Interface::station(), config, resources, seed);

    let free = &*FREE.init_with(connection::Free::new);
    for _ in 0..connection::PLACES {
        spawner.spawn(serve(stack, node, free).expect("there is room for each place"));
    }
    join5(
        answer(usb, node),
        radio::run(radio, stack, node),
        runner.run(),
        connection::call(stack, node),
        join(live(watchdog, node), rules(node)),
    )
    .await
    .0
}

/// A task of its own for each place. Together in one, they would have to pass
/// through the stack at the start, and it is too small for that on an ESP32.
#[embassy_executor::task(pool_size = connection::PLACES)]
async fn serve(
    stack: Stack<'static>,
    node: &'static RefCell<Node<Chip>>,
    free: &'static connection::Free,
) {
    connection::serve(stack, node, free).await;
}

async fn answer(mut usb: Cable, node: &RefCell<Node<Chip>>) -> ! {
    let mut receiver = Receiver::new();
    let mut data = [0; 64];
    let mut buffer = [0; MAX_FRAME];
    loop {
        let count = usb.read_async(&mut data).await.unwrap_or(0);
        for &byte in &data[..count] {
            let Some(request) = receiver.push::<Request>(byte) else {
                continue;
            };
            let reply = node.borrow_mut().answer(Asker::Cable, &request);
            if let Some(answer) = frame::write(request.number, &reply, &mut buffer) {
                let _ = with_timeout(SEND, send(&mut usb, answer)).await;
            }
        }
    }
}

async fn send(usb: &mut Cable, mut data: &[u8]) {
    while let Ok(sent @ 1..) = usb.write_async(data).await {
        data = &data[sent..];
    }
    let _ = usb.flush_async().await;
}

/// Lets the rules of the device switch its outputs.
async fn rules(node: &RefCell<Node<Chip>>) -> ! {
    loop {
        node.borrow_mut().run();
        Timer::after(RULES).await;
    }
}

/// Stops as soon as one of the other parts no longer lets anybody else work.
async fn live(mut watchdog: Wdt<TIMG0<'static>>, node: &RefCell<Node<Chip>>) -> ! {
    loop {
        watchdog.feed();
        node.borrow_mut().work();
        // A new device has no key, and neither has one that forgot everything.
        node.borrow_mut().make_identity(connection::random);
        let restarts = node.borrow_mut().wants_restart();
        if restarts {
            Timer::after(LAST_ANSWER).await;
            esp_hal::system::software_reset();
        }
        Timer::after(SIGN_OF_LIFE).await;
    }
}

/// Starts again at once, which brings all outputs to their safe state.
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    esp_hal::system::software_reset()
}
