//! Mixes what other cells play and hands it to the driver of the speakers. It
//! hears everything, so it has no other rights.
#![no_std]
#![no_main]

extern crate alloc;

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_cell::{Handle, Registers, api::Rights, log, wait};
use evolos_protocol::{
    FromManager, Link, MANAGER, MixerRequest, MixerState, PROGRAM_FRAMES, ROUND, SOUND_FRAMES,
    Service, SoundEvent, SoundRequest, SpeakerEvent, SpeakerRequest, ToManager, VERSION,
};
use evolos_sound::{FRAME, Mixer, Source};

evolos_cell::main!(main, heap: 1 << 20);

const RETRY: Duration = Duration::from_millis(5);
const BYTES: u64 = (SOUND_FRAMES * FRAME) as u64;
const PROGRAM_BYTES: usize = PROGRAM_FRAMES * FRAME;

struct Program {
    link: Link<SoundEvent, SoundRequest>,
    source: Source<Registers<'static>>,
    /// How many times it was late, as the log has it.
    late: u32,
}

/// The first output that has a driver. Others come with the mixes of ADR 0074.
struct Output {
    number: u32,
    memory: Registers<'static>,
}

struct Cell {
    manager: Link<ToManager, FromManager>,
    driver: Option<Link<SpeakerRequest, SpeakerEvent>>,
    chat: Option<Link<MixerState, MixerRequest>>,
    programs: Vec<Program>,
    output: Option<Output>,
    names: Vec<String>,
    mixer: Mixer,
    gaps: u32,
    told: Option<MixerState>,
}

fn main() {
    let mut cell = Cell {
        manager: Link::new(Handle::given(MANAGER)),
        driver: None,
        chat: None,
        programs: Vec::new(),
        output: None,
        names: Vec::new(),
        mixer: Mixer::default(),
        gaps: 0,
        told: None,
    };
    loop {
        cell.serve_manager();
        cell.serve_driver();
        cell.serve_chat();
        cell.serve_programs();
        cell.mix();
        cell.tell();
        cell.sleep();
    }
}

impl Cell {
    fn serve_manager(&mut self) {
        for _ in 0..ROUND {
            let message = self.manager.receive().expect("the manager is gone");
            let Some((message, handle)) = message else {
                break;
            };
            let (
                FromManager::Connect {
                    service,
                    version: VERSION,
                },
                Some(channel),
            ) = (message, handle)
            else {
                continue;
            };
            match service {
                Service::Speakers => {
                    self.lose_driver();
                    self.driver = Some(Link::new(channel));
                }
                Service::Mixer => {
                    self.chat = Some(Link::new(channel));
                    self.told = None;
                }
                Service::Sound => self.programs.push(Program {
                    link: Link::new(channel),
                    source: Source::default(),
                    late: 0,
                }),
                _ => {}
            }
        }
    }

    fn lose_driver(&mut self) {
        self.driver = None;
        self.output = None;
        self.names.clear();
        self.mixer.restart();
    }

    fn serve_driver(&mut self) {
        if self.driver.as_mut().is_some_and(|it| it.flush().is_err()) {
            self.lose_driver();
        }
        for _ in 0..ROUND {
            match self.driver.as_mut().map(Link::receive) {
                Some(Ok(Some((SpeakerEvent::Output { output, name }, _)))) => {
                    self.names.push(name);
                    if self.output.is_none() {
                        self.output = self.share(output);
                    }
                }
                Some(Ok(Some((SpeakerEvent::Played { frames, gaps, .. }, _)))) => {
                    self.mixer.played(frames);
                    if gaps > self.gaps {
                        log!("the speakers had nothing to play, {gaps} times so far");
                    }
                    self.gaps = gaps;
                }
                Some(Err(_)) => self.lose_driver(),
                _ => break,
            }
        }
    }

    fn share(&mut self, output: u32) -> Option<Output> {
        let handle = Handle::memory(BYTES).ok()?;
        let memory = Registers::map(&handle).ok()?;
        let driver = self.driver.as_mut()?;
        let request = SpeakerRequest::Share { output };
        driver.give(&request, handle, Rights::READ).ok()?;
        self.mixer.restart();
        self.gaps = 0;
        Some(Output {
            number: output,
            memory,
        })
    }

    fn serve_chat(&mut self) {
        self.chat.take_if(|chat| chat.flush().is_err());
        for _ in 0..ROUND {
            match self.chat.as_mut().map(Link::receive) {
                Some(Ok(Some((request, _)))) => match request {
                    MixerRequest::Volume(volume) => self.mixer.set_volume(volume),
                    MixerRequest::Mute(is_muted) => self.mixer.mute(is_muted),
                    MixerRequest::Try => self.mixer.play_melody(),
                },
                Some(Err(_)) => self.chat = None,
                _ => break,
            }
        }
    }

    fn serve_programs(&mut self) {
        self.programs.retain_mut(|program| {
            for _ in 0..ROUND {
                match program.link.receive() {
                    Ok(Some((SoundRequest::Share, Some(handle)))) => {
                        let memory = Registers::map_to_read(&handle).ok();
                        if let Some(memory) = memory.filter(|it| it.bytes() >= PROGRAM_BYTES) {
                            program.source.share(memory);
                        }
                    }
                    Ok(Some((request, _))) => program.source.request(request),
                    Ok(None) => break,
                    Err(_) => return false,
                }
            }
            program.link.flush().is_ok()
        });
    }

    fn mix(&mut self) {
        let (Some(output), Some(driver)) = (&self.output, &mut self.driver) else {
            return;
        };
        let programs = self.programs.iter_mut();
        let mut sources: Vec<_> = programs.map(|it| &mut it.source).collect();
        if let Some((frames, goes_on)) = self.mixer.mix(&mut sources, &output.memory) {
            let _ = driver.send(&SpeakerRequest::Filled {
                output: output.number,
                frames,
                goes_on,
            });
        }
        for program in &mut self.programs {
            if let Some(news) = program.source.news(self.mixer.heard()) {
                let _ = program.link.send(&news);
            }
            let late = program.source.late();
            if late > program.late {
                program.late = late;
                log!("a program was late with its sound, {late} times so far");
            }
        }
    }

    fn tell(&mut self) {
        let state = MixerState {
            outputs: self.names.clone(),
            volume: self.mixer.volume(),
            is_muted: self.mixer.is_muted(),
            is_trying: self.mixer.plays_melody(),
            gaps: self.gaps + self.programs.iter().map(|it| it.source.late()).sum::<u32>(),
        };
        if let Some(chat) = &mut self.chat
            && self.told.as_ref() != Some(&state)
        {
            let _ = chat.send(&state);
            self.told = Some(state);
        }
        let _ = self.manager.flush();
    }

    fn sleep(&self) {
        let mut is_behind = self.manager.is_behind();
        let mut handles = Vec::from([self.manager.handle()]);
        if let Some(driver) = &self.driver {
            is_behind |= driver.is_behind();
            handles.push(driver.handle());
        }
        if let Some(chat) = &self.chat {
            is_behind |= chat.is_behind();
            handles.push(chat.handle());
        }
        for program in &self.programs {
            is_behind |= program.link.is_behind();
            handles.push(program.link.handle());
        }
        let _ = wait(&handles, is_behind.then_some(RETRY));
    }
}
