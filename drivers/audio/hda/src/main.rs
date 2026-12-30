//! Driver for sound that is built into the PC. It plays what the cell `sound`
//! mixed, and knows nothing about where that comes from.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{collections::VecDeque, format, string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, Registers, Shared, log, now, sleep, wait};
use evolos_hda::{
    codec::Outlet,
    controller::{Controller, FRAME, PAGES},
    output::{Outlets, Player},
};
use evolos_protocol::{
    FromManager, Link, MANAGER, ROUND, SOUND_FRAMES, Service, SpeakerEvent, SpeakerRequest,
    ToManager, VERSION,
};

evolos_cell::main!(main, heap: 1 << 20);

const RETRY: Duration = Duration::from_millis(10);
/// Between two looks at a device that plays. Interrupts do not reach cells yet.
const LOOK: Duration = Duration::from_millis(5);
/// Between two looks at the sockets.
const FEEL: Duration = Duration::from_millis(500);
/// Progress in frames that is worth a message.
const NEWS: u64 = 480;

struct Output {
    device: String,
    controller: Controller<Registers<'static>, Shared, fn(Duration)>,
    outlets: Vec<Outlets>,
    felt: Duration,
    player: Player,
    sound: Option<Registers<'static>>,
    filled: u64,
    goes_on: bool,
    /// What the other side knows.
    told: (u64, u32),
}

fn main() {
    let mut manager = Link::<ToManager, FromManager>::new(Handle::given(MANAGER));
    let mut dma = None;
    let mut found = VecDeque::new();
    let mut outputs: Vec<Output> = Vec::new();
    let mut user: Option<Link<SpeakerEvent, SpeakerRequest>> = None;
    loop {
        while let Some((message, handle)) = manager.receive().expect("the manager is gone") {
            match (message, handle) {
                (FromManager::PciDevice { vendor, device }, Some(memory)) => {
                    found.push_back((format!("sound {vendor:04x}:{device:04x}"), memory));
                }
                (FromManager::Dma, Some(authority)) => dma = Some(authority),
                (FromManager::SwitchOff, _) => {
                    for output in &mut outputs {
                        output.player.stop(&mut output.controller);
                    }
                    return;
                }
                (
                    FromManager::Connect {
                        service: Service::Speakers,
                        version: VERSION,
                    },
                    Some(channel),
                ) => {
                    let mut link = Link::new(channel);
                    for (number, output) in (0..).zip(&mut outputs) {
                        output.forget();
                        let _ = link.send(&output.introduce(number));
                    }
                    user = Some(link);
                }
                _ => {}
            }
        }
        if let Some(dma) = &dma
            && let Some((device, memory)) = found.pop_front()
        {
            match Output::open(device.clone(), &memory, dma) {
                Ok(Some(output)) => {
                    let number = outputs.len() as u32;
                    if let Some(user) = &mut user {
                        let _ = user.send(&output.introduce(number));
                    }
                    outputs.push(output);
                }
                Ok(None) => log!("{device}: no speakers, headphones or line"),
                Err(problem) => {
                    let problem = format!("{device}: the sound {problem}");
                    log!("{problem}");
                    let _ = manager.send(&ToManager::Problem(problem));
                }
            }
        }
        if user.as_mut().is_some_and(|user| !serve(user, &mut outputs)) {
            user = None;
            outputs.iter_mut().for_each(Output::forget);
        }
        for output in &mut outputs {
            output.go_on();
        }
        // Afterwards, because nothing wakes this cell once the sound is over.
        if let Some(user) = &mut user {
            tell(user, &mut outputs);
        }
        let _ = manager.flush();
        let mut is_behind = manager.is_behind();
        let mut handles = Vec::from([manager.handle()]);
        if let Some(user) = &user {
            is_behind |= user.is_behind();
            handles.push(user.handle());
        }
        let limit = if dma.is_some() && !found.is_empty() {
            Some(Duration::ZERO)
        } else if outputs.iter().any(|output| output.player.is_running()) {
            Some(LOOK)
        } else {
            is_behind.then_some(RETRY)
        };
        let _ = wait(&handles, limit);
    }
}

/// Returns whether the other side is still there.
fn serve(user: &mut Link<SpeakerEvent, SpeakerRequest>, outputs: &mut [Output]) -> bool {
    for _ in 0..ROUND {
        let (request, handle) = match user.receive() {
            Ok(Some(received)) => received,
            Ok(None) => break,
            Err(_) => return false,
        };
        let (SpeakerRequest::Share { output } | SpeakerRequest::Filled { output, .. }) = request;
        let Some(output) = outputs.get_mut(output as usize) else {
            continue;
        };
        match (request, handle) {
            (SpeakerRequest::Share { .. }, Some(memory)) => {
                output.forget();
                let sound = Registers::map_to_read(&memory).ok();
                output.sound = sound.filter(|it| it.bytes() >= SOUND_FRAMES * FRAME);
            }
            (
                SpeakerRequest::Filled {
                    frames, goes_on, ..
                },
                _,
            ) => {
                output.filled = frames;
                output.goes_on = goes_on;
            }
            _ => {}
        }
    }
    user.flush().is_ok()
}

/// Says how far the sound is, if that is new enough.
fn tell(user: &mut Link<SpeakerEvent, SpeakerRequest>, outputs: &mut [Output]) {
    for (number, output) in (0..).zip(outputs) {
        let news = (output.player.heard(), output.player.gaps());
        let is_new = news.0 >= output.told.0 + NEWS || news.1 != output.told.1;
        let is_end = !output.player.is_running() && news != output.told;
        if is_new || is_end {
            output.told = news;
            let _ = user.send(&SpeakerEvent::Played {
                output: number,
                frames: news.0,
                gaps: news.1,
            });
        }
    }
}

impl Output {
    /// `Ok(None)` if there is nowhere to hear something, such as on a graphics
    /// card, which only sends sound to a screen.
    fn open(device: String, memory: &Handle, dma: &Handle) -> Result<Option<Output>, String> {
        let registers = Registers::map(memory).map_err(|_| "has no registers")?;
        let shared = Shared::new(dma, PAGES).map_err(|_| "gets no memory")?;
        let pause: fn(Duration) = sleep;
        let bytes = registers.bytes();
        let mut controller = Controller::start(registers, bytes, shared, pause)?;
        let codecs = controller.codecs();
        let outlets: Vec<_> = codecs
            .filter_map(|codec| Outlets::open(&mut controller, codec))
            .collect();
        for codec in &outlets {
            let kinds: Vec<Outlet> = codec.kinds().collect();
            log!("{device}: codec {:08x} with {kinds:?}", codec.maker());
        }
        Ok((!outlets.is_empty()).then_some(Output {
            device,
            controller,
            outlets,
            felt: now(),
            player: Player::default(),
            sound: None,
            filled: 0,
            goes_on: false,
            told: (0, 0),
        }))
    }

    fn introduce(&self, output: u32) -> SpeakerEvent {
        let name = "Built-in sound".into();
        SpeakerEvent::Output { output, name }
    }

    /// Whoever sent the sound is gone, or begins again.
    fn forget(&mut self) {
        if self.player.is_running() {
            self.player.stop(&mut self.controller);
        }
        self.player = Player::default();
        self.sound = None;
        self.filled = 0;
        self.told = (0, 0);
    }

    fn go_on(&mut self) {
        let Some(sound) = self.sound else {
            return;
        };
        let read = |frame: u64| sound.read(frame as usize % SOUND_FRAMES * FRAME);
        if !self.player.is_running() {
            if self.filled > self.player.taken() {
                self.feel_plugs();
                let started = self
                    .player
                    .start(&mut self.controller, now(), self.filled, read);
                if let Err(problem) = started {
                    log!("{}: the sound {problem}", self.device);
                    self.sound = None;
                }
            }
            return;
        }
        if now() >= self.felt + FEEL {
            self.feel_plugs();
        }
        let (time, looked, gaps) = (now(), self.player.looked(), self.player.gaps());
        self.player
            .go_on(&mut self.controller, time, self.filled, self.goes_on, read);
        if self.player.gaps() > gaps {
            // A short pause means that the sound came late, and not this driver.
            let pause = time.saturating_sub(looked).as_millis();
            log!("{}: a gap after a pause of {pause} ms", self.device);
        }
        if !self.goes_on && self.player.is_over() {
            self.player.stop(&mut self.controller);
        }
    }

    fn feel_plugs(&mut self) {
        self.felt = now();
        for outlets in &mut self.outlets {
            if outlets.feel_plugs(&mut self.controller) {
                log!("{}: headphones came or went", self.device);
            }
        }
    }
}
