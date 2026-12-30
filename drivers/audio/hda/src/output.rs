//! Opens the routes of a codec, and keeps the circle of the device filled.

use crate::codec::{Codec, Kind, Outlet, Widget};
use crate::controller::{CIRCLE, Controller, NUMBER, Talk};
use crate::registers::*;
use crate::routes::{Route, find_routes};
use alloc::vec::Vec;
use core::time::Duration;
use evolos_cell::{DeviceMemory, Memory};

/// What a codec needs after power came back.
const TO_WAKE: Duration = Duration::from_millis(10);

/// The outlets of a codec that play.
pub struct Outlets {
    codec: Codec,
    routes: Vec<Route>,
    /// The speakers are silent while headphones are plugged in.
    speakers_play: bool,
}

impl Outlets {
    /// `None` if the codec has no outlet that EvolOS can use, such as one that
    /// only serves a screen.
    pub fn open<R: Memory, M: DeviceMemory, P: FnMut(Duration)>(
        controller: &mut Controller<R, M, P>,
        address: u8,
    ) -> Option<Outlets> {
        let codec = Codec::read(controller, address)?;
        let routes = find_routes(&codec);
        if routes.is_empty() {
            return None;
        }
        controller.ask(address, codec.group, verb::POWER, 0)?;
        controller.pause(TO_WAKE);
        let mut outlets = Outlets {
            codec,
            routes,
            speakers_play: true,
        };
        outlets.open_routes(controller)?;
        outlets.feel_plugs(controller);
        Some(outlets)
    }

    pub fn kinds(&self) -> impl Iterator<Item = Outlet> {
        self.routes.iter().map(|route| route.outlet)
    }

    pub fn maker(&self) -> u32 {
        self.codec.maker
    }

    fn open_routes(&self, talk: &mut impl Talk) -> Option<()> {
        for route in &self.routes {
            // From the converter to the pin, so that nothing crackles.
            for step in route.steps.iter().rev() {
                let widget = self.codec.widget(step.node)?;
                self.open_widget(talk, widget, step.input)?;
            }
        }
        Some(())
    }

    fn open_widget(&self, talk: &mut impl Talk, widget: &Widget, input: Option<u8>) -> Option<()> {
        let (codec, node) = (self.codec.address, widget.node);
        if widget.abilities & widget::HAS_POWER != 0 {
            talk.ask(codec, node, verb::POWER, 0)?;
        }
        if widget.kind == Kind::Converter {
            talk.ask_long(codec, node, long_verb::FORMAT, FORMAT)?;
            talk.ask(codec, node, verb::LISTEN, NUMBER << 4)?;
        }
        if let Some(input) = input {
            if widget.kind != Kind::Mixer && widget.inputs.len() > 1 {
                talk.ask(codec, node, verb::SELECT, input)?;
            }
            if widget.abilities & widget::HAS_INPUT_VOLUME != 0 {
                let volume = widget.input_volume;
                for other in 0..widget.inputs.len().min(16) as u8 {
                    let step = if other == input {
                        volume.neutral()
                    } else if widget.kind == Kind::Mixer {
                        volume::MUTE
                    } else {
                        continue;
                    };
                    let place = volume::INPUT | volume::BOTH_SIDES | u16::from(other) << 8;
                    talk.ask_long(codec, node, long_verb::VOLUME, place | step)?;
                }
            }
        }
        if widget.abilities & widget::HAS_OUTPUT_VOLUME != 0 {
            let step = volume::OUTPUT | volume::BOTH_SIDES | widget.output_volume.neutral();
            talk.ask_long(codec, node, long_verb::VOLUME, step)?;
        }
        if widget.kind == Kind::Pin {
            self.open_pin(talk, widget)?;
        }
        Some(())
    }

    fn open_pin(&self, talk: &mut impl Talk, widget: &Widget) -> Option<()> {
        let (codec, node) = (self.codec.address, widget.node);
        let is_for_headphones = widget.outlet() == Some(Outlet::Headphones);
        let is_strong = is_for_headphones && widget.pin & pin::DRIVES_HEADPHONES != 0;
        let strong = if is_strong { pin::HEADPHONES } else { 0 };
        talk.ask(codec, node, verb::PIN, pin::OUTPUT | strong)?;
        if widget.pin & pin::HAS_AMPLIFIER_SWITCH != 0 {
            let others = talk.ask(codec, node, verb::AMPLIFIER_SWITCH, 0)? as u8;
            let on = others | pin::AMPLIFIER_ON;
            talk.ask(codec, node, verb::SET_AMPLIFIER_SWITCH, on)?;
        }
        Some(())
    }

    /// Call it from time to time. Returns whether something changed.
    pub fn feel_plugs(&mut self, talk: &mut impl Talk) -> bool {
        let codec = &self.codec;
        let pins = |outlet| {
            let of_kind = self.routes.iter().filter(move |it| it.outlet == outlet);
            of_kind.filter_map(|route| codec.widget(route.steps[0].node))
        };
        let mut headphones = pins(Outlet::Headphones).filter(|widget| widget.feels_plug());
        let is_plugged = headphones.any(|widget| {
            let answer = talk.ask(codec.address, widget.node, verb::SENSE, 0);
            answer.is_some_and(|it| it & pin::IS_PLUGGED != 0)
        });
        if self.speakers_play != is_plugged {
            return false;
        }
        for widget in pins(Outlet::Speakers) {
            let control = if is_plugged { 0 } else { pin::OUTPUT };
            talk.ask(codec.address, widget.node, verb::PIN, control);
        }
        self.speakers_play = !is_plugged;
        true
    }
}

/// How far ahead of the device sound is written, so that a late driver is no gap.
/// QEMU also takes up to 42 ms at once.
pub const AHEAD: u64 = 3840;
/// The device reads a little ahead of the position that it tells.
const BEHIND: u64 = 256;
/// Frames in a second.
const RATE: u128 = 48_000;

/// Where the device and the sound are, in frames since the start of the device.
#[derive(Default)]
pub struct Player {
    is_running: bool,
    looked: Duration,
    /// The device has played everything before this.
    played: u64,
    /// The circle is silent up to here, from where the sound ends.
    cleared: u64,
    /// The circle has sound up to here.
    written: u64,
    /// Frames of the sound that are in the circle.
    taken: u64,
    /// How many times the device had nothing to play.
    gaps: u32,
    is_dry: bool,
}

impl Player {
    pub fn is_running(&self) -> bool {
        self.is_running
    }

    pub fn gaps(&self) -> u32 {
        self.gaps
    }

    /// Frames of the sound that the circle got so far.
    pub fn taken(&self) -> u64 {
        self.taken
    }

    /// Frames of the sound that a person has heard.
    pub fn heard(&self) -> u64 {
        self.taken - self.written.saturating_sub(self.played).min(self.taken)
    }

    /// When the driver last followed the device.
    pub fn looked(&self) -> Duration {
        self.looked
    }

    /// Everything that was written is over.
    pub fn is_over(&self) -> bool {
        self.played >= self.written + BEHIND
    }

    pub fn start<R: Memory, M: DeviceMemory, P: FnMut(Duration)>(
        &mut self,
        controller: &mut Controller<R, M, P>,
        now: Duration,
        filled: u64,
        sound: impl Fn(u64) -> u32,
    ) -> Result<(), &'static str> {
        controller.prepare()?;
        *self = Player {
            is_running: true,
            looked: now,
            cleared: CIRCLE as u64,
            taken: self.taken,
            gaps: self.gaps,
            ..Player::default()
        };
        self.fill(controller, filled, sound);
        controller.run();
        Ok(())
    }

    pub fn stop<R: Memory, M: DeviceMemory, P: FnMut(Duration)>(
        &mut self,
        controller: &mut Controller<R, M, P>,
    ) {
        controller.stop();
        self.is_running = false;
    }

    /// Follows the device and writes what it plays next. `sound` has all frames
    /// before `filled`. If `goes_on` is false, the end of them is no gap.
    pub fn go_on<R: Memory, M: DeviceMemory, P: FnMut(Duration)>(
        &mut self,
        controller: &mut Controller<R, M, P>,
        now: Duration,
        filled: u64,
        goes_on: bool,
        sound: impl Fn(u64) -> u32,
    ) {
        let circle = CIRCLE as u64;
        let position = controller.position() as u64;
        let mut moved = (position + circle - self.played % circle) % circle;
        // After a long pause, the device has gone around more than once.
        let passed = now.saturating_sub(self.looked).as_micros() * RATE / 1_000_000;
        let passed = passed as u64;
        if moved > passed + circle / 2 {
            // Some devices tell a position that is a little older than the last one.
            moved = 0;
        }
        moved += (passed.saturating_sub(moved) + circle / 2) / circle * circle;
        self.looked = now;
        self.played += moved;
        // Old sound must not come again if the driver is late the next time.
        let clear_to = self.played.saturating_sub(BEHIND) + circle;
        if clear_to > self.cleared {
            let count = (clear_to - self.cleared).min(circle);
            controller.write((clear_to - count) as usize, count as usize, |_| 0);
            self.cleared = clear_to;
        }
        if self.played >= self.written {
            self.gaps += u32::from(goes_on && !self.is_dry);
            self.is_dry = true;
        }
        self.fill(controller, filled, sound);
    }

    fn fill<R: Memory, M: DeviceMemory, P: FnMut(Duration)>(
        &mut self,
        controller: &mut Controller<R, M, P>,
        filled: u64,
        sound: impl Fn(u64) -> u32,
    ) {
        if filled <= self.taken {
            return;
        }
        if self.is_dry {
            // The device may already have read the next frames.
            self.written = self.played + BEHIND;
            self.is_dry = false;
        }
        let room = (self.played + AHEAD).saturating_sub(self.written);
        let count = room.min(filled - self.taken);
        let taken = self.taken;
        controller.write(self.written as usize, count as usize, |frame| {
            sound(taken + frame as u64)
        });
        self.written += count;
        self.taken += count;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{
        CONVERTER, Device, FakeController, HEADPHONES, LOOP, MICROPHONE, MIXER, SPEAKERS,
    };
    use alloc::rc::Rc;
    use core::cell::RefCell;

    fn start() -> (Rc<RefCell<Device>>, FakeController) {
        let device = Device::new();
        let controller = Device::start(&device).unwrap();
        (device, controller)
    }

    #[test]
    fn the_way_to_the_outlets_is_opened() {
        let (device, mut controller) = start();
        let outlets = Outlets::open(&mut controller, 0).unwrap();
        assert!(outlets.kinds().eq([Outlet::Speakers, Outlet::Headphones]));
        let changes = &device.borrow().changes;
        let of = |node: u8| {
            let mut all: Vec<u32> = changes
                .iter()
                .filter(|it| it.0 == node)
                .map(|it| it.1)
                .collect();
            all.dedup();
            all
        };
        assert_eq!(of(1), [0x7_0500]);
        assert!(of(CONVERTER).starts_with(&[0x7_0500, 0x2_0011, 0x7_0610, 0x3_B057]));
        // The way from the microphone stays silent.
        assert!(of(MIXER).starts_with(&[0x3_7080, 0x3_7100]));
        assert_eq!(of(SPEAKERS), [0x7_0740, 0x7_0C03]);
        assert_eq!(of(HEADPHONES), [0x7_0101, 0x7_07C0]);
        assert_eq!([of(LOOP), of(MICROPHONE)], [[], []]);
    }

    #[test]
    fn headphones_silence_the_speakers() {
        let (device, mut controller) = start();
        device.borrow_mut().is_plugged = true;
        let mut outlets = Outlets::open(&mut controller, 0).unwrap();
        assert_eq!(device.borrow().changes.last(), Some(&(SPEAKERS, 0x7_0700)));
        assert!(!outlets.feel_plugs(&mut controller));
        device.borrow_mut().is_plugged = false;
        assert!(outlets.feel_plugs(&mut controller));
        assert_eq!(device.borrow().changes.last(), Some(&(SPEAKERS, 0x7_0740)));
    }

    #[test]
    fn a_codec_that_falls_silent_is_no_output() {
        let (device, mut controller) = start();
        device.borrow_mut().is_deaf = true;
        assert!(Outlets::open(&mut controller, 0).is_none());
    }

    /// Frame 0 has the number 1, so that silence is no sound.
    fn sound(frame: u64) -> u32 {
        frame as u32 + 1
    }

    fn after(frames: u64) -> Duration {
        Duration::from_nanos(frames * 1_000_000_000 / 48_000)
    }

    #[test]
    fn sound_arrives_without_a_gap() {
        let (device, mut controller) = start();
        let mut player = Player::default();
        let end = 50_000;
        player.start(&mut controller, after(0), end, sound).unwrap();
        let mut heard = Vec::new();
        let mut time = 0;
        for step in [240, 1, 900, 1900, 0, 500].iter().cycle() {
            heard.extend(device.borrow_mut().play(*step as usize));
            time += step;
            player.go_on(&mut controller, after(time), end, false, sound);
            if player.is_over() {
                break;
            }
            assert!(player.heard() == time.min(end));
        }
        let (all, rest) = heard.split_at(end as usize);
        assert!(all.iter().copied().eq((0..end).map(sound)));
        assert!(rest.iter().all(|it| *it == 0));
        assert_eq!((player.gaps(), player.heard()), (0, end));
    }

    #[test]
    fn a_late_driver_leaves_silence_and_counts_it() {
        let (device, mut controller) = start();
        let mut player = Player::default();
        player
            .start(&mut controller, after(0), 1 << 20, sound)
            .unwrap();
        let mut time = 0;
        let mut heard = Vec::new();
        for late in [240, 5000, 240, 8000, 240, 240] {
            heard.extend(device.borrow_mut().play(late as usize));
            time += late;
            player.go_on(&mut controller, after(time), 1 << 20, true, sound);
        }
        assert_eq!(player.gaps(), 2);
        // Nothing is lost, and nothing comes twice.
        let is_sound = |it: &&u32| **it != 0;
        let all: Vec<u32> = heard.iter().filter(is_sound).copied().collect();
        assert!(all.iter().copied().eq((0..all.len() as u64).map(sound)));
        assert!(heard.len() - all.len() > 5000);
        // Whole rounds of the device are counted as well.
        let before = player.heard();
        device.borrow_mut().play(30_000);
        player.go_on(&mut controller, after(time + 30_000), 1 << 20, true, sound);
        assert_eq!((player.gaps(), player.played), (3, time + 30_000));
        assert!(player.heard() - before <= AHEAD);
    }

    #[test]
    fn sound_that_comes_late_is_a_gap_and_an_end_is_none() {
        let (device, mut controller) = start();
        let mut player = Player::default();
        player
            .start(&mut controller, after(0), 1000, sound)
            .unwrap();
        for (time, filled, goes_on, gaps) in [
            (900, 1000, true, 0),
            (1800, 1000, true, 1),
            (2700, 1000, true, 1),
            (3600, 3000, true, 1),
            (4500, 3000, false, 1),
            (7200, 3000, false, 1),
        ] {
            device
                .borrow_mut()
                .play(if time == 7200 { 2700 } else { 900 });
            player.go_on(&mut controller, after(time), filled, goes_on, sound);
            assert_eq!(player.gaps(), gaps, "{time}");
        }
        assert!(player.is_over() && player.heard() == 3000);
        // It goes on where it was.
        player.stop(&mut controller);
        device
            .borrow()
            .registers
            .write(crate::fake::STREAM + stream::POSITION, 0u32);
        player
            .start(&mut controller, after(0), 4000, sound)
            .unwrap();
        let next = device.borrow_mut().play(1000);
        assert!(next.iter().copied().eq((3000..4000).map(sound)));
    }

    #[test]
    fn a_position_that_steps_back_is_not_a_whole_round() {
        let (device, mut controller) = start();
        let mut player = Player::default();
        player
            .start(&mut controller, after(0), 9000, sound)
            .unwrap();
        device.borrow_mut().play(500);
        player.go_on(&mut controller, after(500), 9000, true, sound);
        let place = crate::fake::STREAM + stream::POSITION;
        device.borrow().registers.write(place, 480u32 * 4);
        player.go_on(&mut controller, after(501), 9000, true, sound);
        assert_eq!((player.heard(), player.gaps()), (500, 0));
    }
}
