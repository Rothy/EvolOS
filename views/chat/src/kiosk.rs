//! Kiosk mode: this EvolOS shows one view of the rooms and nothing else, also after each
//! start. It takes its own way for the picture, the keys and the pointer, so that no card, no
//! menu and no key for something else can get in between.
//! See docs/adr/0058-views-on-devices.md

use alloc::vec::Vec;
use core::{mem::take, time::Duration};
use evolos_elements::paint::Item;
use evolos_protocol::{Key, KeysState, Shown, WindowEvent, keys};

use crate::app::{Action, App, View};

/// Nobody leans on a screen for so long by mistake.
const HOLD: Duration = Duration::from_secs(3);
/// Somebody without a pointer presses Escape so often, and not slower than this.
const ESCAPES: u8 = 3;
const TOGETHER: Duration = Duration::from_secs(3);
/// Then the next person sees the whole view again.
const LEFT_ALONE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(crate) struct Kiosk {
    /// Since when the button is down.
    held: Option<Duration>,
    /// The first Escape, and how many there were.
    escapes: Option<(Duration, u8)>,
    used: Duration,
}

impl App {
    /// Nothing but the view is there.
    pub(crate) fn is_kiosk(&self) -> bool {
        self.setup.kiosk().is_some() && self.has_part_for(Action::OpenNow)
    }

    /// The keys are in a file that only its passphrase opens, whether it is open now or not.
    pub(crate) fn has_passphrase(&self) -> bool {
        matches!(self.setup.keys.state, KeysState::Locked | KeysState::Open)
    }

    /// A person has selected what this EvolOS does with the open view.
    pub(crate) fn assign_view(&mut self, shown: Shown) {
        let Some(view) = self.automation.view_on_screens() else {
            return;
        };
        self.setup.show_view(view, shown);
        if shown == Shown::Forced {
            self.kiosk = Kiosk {
                used: self.now,
                ..Kiosk::default()
            };
            (self.shown, self.before_menu, self.focus, self.hint) = (None, None, None, None);
            self.follow_kiosk();
        }
    }

    pub(crate) fn follow_kiosk(&mut self) {
        if !self.is_kiosk() {
            return;
        }
        self.view = View::Automation;
        self.automation.set_kiosk(self.setup.kiosk());
        let is_over = |since: Duration, most| self.now.saturating_sub(since) >= most;
        if self.kiosk.held.is_some_and(|since| is_over(since, HOLD)) {
            return self.ask_to_leave();
        }
        if is_over(self.kiosk.used, LEFT_ALONE) && self.automation.is_away_in_kiosk() {
            self.automation.begin_kiosk_anew();
        }
    }

    pub(crate) fn rest_of_kiosk(&self) -> Option<Duration> {
        if !self.is_kiosk() {
            return None;
        }
        let until = |since: Duration, most| (since + most).saturating_sub(self.now);
        let held = self.kiosk.held.map(|since| until(since, HOLD));
        let is_away = self.automation.is_away_in_kiosk();
        let alone = is_away.then(|| until(self.kiosk.used, LEFT_ALONE));
        held.into_iter().chain(alone).min()
    }

    fn ask_to_leave(&mut self) {
        self.kiosk.held = None;
        self.kiosk.escapes = None;
        // The button is still down, and what it is on must not switch.
        self.automation.let_go();
        self.unlock.leave(self.setup.keys.state, self.now);
    }

    pub(crate) fn end_kiosk(&mut self) {
        if let Some(view) = self.setup.kiosk() {
            self.setup.show_view(view, Shown::Automatic);
        }
        self.unlock.close();
        self.automation.set_kiosk(None);
        self.kiosk = Kiosk::default();
        self.show(View::Chat);
    }

    /// Whether the event was for the view in kiosk mode.
    pub(crate) fn in_kiosk(&mut self, event: WindowEvent) -> bool {
        if !self.is_kiosk() {
            return false;
        }
        self.follow_kiosk();
        let action = match event {
            WindowEvent::Key(key) => self.key_in_kiosk(key),
            WindowEvent::Pointer { x, y, pressed } => {
                let place = (x as i32, y as i32);
                match (pressed, self.kiosk.held) {
                    (true, None) => self.kiosk.held = Some(self.now),
                    (false, _) => self.kiosk.held = None,
                    _ => {}
                }
                self.automation.point(&mut self.fonts, place, pressed)
            }
            WindowEvent::Wheel(steps) => {
                self.automation.wheel(steps);
                None
            }
            _ => return false,
        };
        self.kiosk.used = self.now;
        if let Some(action) = action.filter(|&action| self.automation.is_for_kiosk(action)) {
            self.change_thing(action);
        }
        true
    }

    fn key_in_kiosk(&mut self, key: Key) -> Option<evolos_automation_view::Action> {
        match key.usage {
            keys::ESCAPE => {
                let is_soon = |since| self.now.saturating_sub(since) <= TOGETHER;
                let before = self.kiosk.escapes.filter(|(since, _)| is_soon(*since));
                let (since, count) = before.unwrap_or((self.now, 0));
                self.kiosk.escapes = Some((since, count + 1));
                if count + 1 >= ESCAPES {
                    self.ask_to_leave();
                    return None;
                }
            }
            keys::TAB
            | keys::UP
            | keys::DOWN
            | keys::LEFT
            | keys::RIGHT
            | keys::PAGE_UP
            | keys::PAGE_DOWN
            | keys::ENTER
            | keys::KEYPAD_ENTER
            | keys::SPACE => {}
            _ => return None,
        }
        let layout = self.layout();
        self.automation.key(&mut self.fonts, key, layout)
    }

    pub(crate) fn draw_kiosk(&mut self) -> Vec<Item> {
        self.follow_kiosk();
        let mut fonts = take(&mut self.fonts);
        self.automation.set_paired(self.paired());
        self.automation.set_runs(self.runs());
        let mut items = self.automation.view_kiosk(&mut fonts, self.size);
        // Whoever stands here has to know that somebody sees this screen.
        items.extend(self.draw_notice(&mut fonts));
        items.extend(self.draw_bar(&mut fonts));
        self.fonts = fonts;
        (self.hits, self.stops) = (Vec::new(), Vec::new());
        self.focus = None;
        items
    }
}

#[cfg(test)]
mod tests;
