//! Asks for the passphrase of the keys at the start, before anything else is on
//! the screen. Everything behind it goes on meanwhile.

use alloc::{format, vec::Vec};
use core::{mem, time::Duration};
use evolos_actions::{Call, Layout};
use evolos_elements::{
    editor::{Edit, Editor},
    field::Field,
    flow::{At, Flow, Scroll, Stop, next_stop},
    font::Fonts,
    paint::{Item, Rect},
    scene::{Button, Look, Scene, hit_at},
    style::{GROUND, MARGIN},
};
use evolos_protocol::{CellState, Key, KeysState, WindowEvent, keys};
use evolos_setup::{LONGEST_PASSPHRASE, Mark, Setup, key_of, keyboard, layout_name};

use crate::app::App;

/// A PC without a stick that EvolOS can read does not wait longer.
const LONGEST: Duration = Duration::from_secs(8);
/// Usually the keys are found before anybody asks why the screen is empty.
const QUIET: Duration = Duration::from_secs(2);
const COLUMN: i32 = 440;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// Nobody knows yet whether there are keys.
    Waiting,
    /// It took too long, so the chat is there. The question still comes if the
    /// person did nothing until then.
    Late,
    Asking,
    /// Does not come back until the next start of the PC.
    #[default]
    Over,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Write,
    Open,
    Continue,
    SwitchKeyboard,
}

pub(crate) struct Unlock {
    phase: Phase,
    began: Option<Duration>,
    passphrase: Editor,
    focus: Action,
    hover: Option<Action>,
    pressed: Option<Action>,
    button: bool,
    hits: Vec<(Rect, Action)>,
    stops: Vec<Stop<Action>>,
    scroll: Scroll,
}

/// What the view shows of the rest of EvolOS.
struct Known {
    layout: Layout,
    /// Of whoever operates this computer from another one.
    far: Option<Layout>,
    can_try: bool,
    is_opening: bool,
    problem: &'static str,
    is_slow: bool,
}

impl Default for Unlock {
    fn default() -> Self {
        Unlock {
            phase: Phase::Over,
            began: None,
            passphrase: Editor::secret(LONGEST_PASSPHRASE),
            focus: Action::Write,
            hover: None,
            pressed: None,
            button: false,
            hits: Vec::new(),
            stops: Vec::new(),
            scroll: Scroll::default(),
        }
    }
}

impl Unlock {
    pub(crate) fn waiting() -> Self {
        Unlock {
            phase: Phase::Waiting,
            ..Unlock::default()
        }
    }

    /// Covers everything else.
    pub(crate) fn is_open(&self) -> bool {
        matches!(self.phase, Phase::Waiting | Phase::Asking)
    }

    /// Whether it wants the passphrase now.
    pub(crate) fn asks(&self) -> bool {
        self.phase == Phase::Asking
    }

    pub(crate) fn rest(&self, now: Duration) -> Option<Duration> {
        let began = self.began.filter(|_| self.phase == Phase::Waiting)?;
        let waited = now.saturating_sub(began);
        let limit = if waited < QUIET { QUIET } else { LONGEST };
        Some(limit.saturating_sub(waited))
    }

    fn end(&mut self) {
        self.passphrase.clear();
        self.phase = Phase::Over;
    }

    fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> Option<Action> {
        self.hover = hit_at(&self.hits, place);
        let was_down = mem::replace(&mut self.button, button);
        if button && !was_down {
            self.pressed = self.hover;
            if self.pressed == Some(Action::Write) {
                self.focus = Action::Write;
                self.passphrase.point(fonts, place);
            }
        }
        if button || !was_down {
            return None;
        }
        self.pressed.take().filter(|&it| self.hover == Some(it))
    }

    /// What is where, for somebody who sees this from another computer.
    pub(crate) fn marks(&self, layout: Layout) -> Vec<(Rect, Mark)> {
        let all = self.hits.iter();
        all.map(|&(area, action)| (area, self.mark(action, layout)))
            .collect()
    }

    pub(crate) fn focus_mark(&self, layout: Layout) -> Mark {
        self.mark(self.focus, layout)
    }

    /// Whether a space belongs to the passphrase.
    pub(crate) fn writes(&self) -> bool {
        self.focus == Action::Write
    }

    fn mark(&self, action: Action, layout: Layout) -> Mark {
        let about = match action {
            Action::Write | Action::Open | Action::Continue => 0,
            // It switches to the other one.
            Action::SwitchKeyboard => key_of(&layout),
        };
        Mark::new(&action, about)
    }

    fn key(
        &mut self,
        fonts: &mut Fonts,
        key: Key,
        setup: &mut Setup,
        layout: Layout,
    ) -> Option<Action> {
        let is_in_field = self.focus == Action::Write;
        match key.usage {
            keys::ESCAPE => self.passphrase.clear(),
            keys::TAB | keys::UP | keys::DOWN => {
                let forward = key.usage == keys::DOWN || key.usage == keys::TAB && !key.shift;
                if let Some(stop) = next_stop(&self.stops, Some(self.focus), forward) {
                    self.focus = stop.action;
                    self.scroll.show(&stop);
                }
            }
            keys::PAGE_UP | keys::PAGE_DOWN => self.scroll.page(key.usage == keys::PAGE_DOWN),
            keys::ENTER | keys::KEYPAD_ENTER if is_in_field => return Some(Action::Open),
            keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE if !is_in_field => {
                return Some(self.focus);
            }
            _ => {
                let edit = keyboard::edit(layout, key)?;
                if !setup.keys.is_opening && (is_in_field || matches!(edit, Edit::Insert(_))) {
                    self.focus = Action::Write;
                    self.passphrase.edit(fonts, edit);
                    setup.keys.is_wrong = false;
                }
            }
        }
        None
    }

    fn view(&mut self, fonts: &mut Fonts, size: (i32, i32), known: &Known) -> Vec<Item> {
        let whole = Rect::new(0, 0, size.0, size.1);
        let mut scene = Scene::new(fonts, whole);
        scene.fill(whole, 0, GROUND);
        (scene.hover, scene.pressed) = (self.hover, self.pressed);
        scene.focus = Some(self.focus);
        let width = COLUMN.min(whole.width - 2 * MARGIN).max(0);
        let height = scene.measure(|scene| self.column(scene, At::new(0, 0, width), known));
        // As high as the first words of the chat.
        let top = ((whole.height - height) * 2 / 5 - MARGIN).max(0);
        let mut scroll = mem::take(&mut self.scroll);
        scene.scroll(whole, COLUMN, &mut scroll, |scene, at| {
            let at = At::new(at.x, at.y + top, at.width);
            top + self.column(scene, at, known)
        });
        self.scroll = scroll;
        let drawn = scene.finish();
        (self.hits, self.stops) = (drawn.hits, drawn.stops);
        if !self.stops.iter().any(|stop| stop.action == self.focus) {
            self.focus = Action::Write;
        }
        drawn.items
    }

    fn column(&mut self, scene: &mut Scene<Action>, at: At, known: &Known) -> i32 {
        let mut flow = Flow::new(at);
        if self.phase == Phase::Waiting {
            if known.is_slow {
                flow.add(|at| scene.note(at, "Looking for your keys."));
            }
            return flow.height();
        }
        flow.add(|at| scene.heading(at, 1, "Open your keys"));
        let text = "They open your models in the cloud and your Wi-Fi.";
        flow.near(|at| scene.body(at, text));
        let field = Field {
            label: "Passphrase",
            placeholder: match known.is_opening {
                true => "Opening your keys. This takes a few seconds.",
                false => "",
            },
            error: known.problem,
        };
        let write = (!known.is_opening).then_some(Action::Write);
        flow.add(|at| scene.field(at, &field, &mut self.passphrase, write));
        let can_open = known.can_try && !self.passphrase.letters().is_empty();
        let open = can_open.then_some(Action::Open);
        let skip = Some(Action::Continue);
        let buttons = [
            Button::new(open, "Open your keys", Look::Strong),
            Button::new(skip, "Continue without your keys", Look::Outlined),
        ];
        flow.add(|at| scene.buttons(at, &buttons));
        flow.near(|at| {
            scene.note(
                at,
                "You can also open them later, in Setup under Language model.",
            )
        });
        let mut label = format!("Keyboard: {}", layout_name(known.layout));
        if let Some(far) = known.far {
            let text = format!(
                "Whoever operates this computer from elsewhere writes with their own keyboard: {}.",
                layout_name(far)
            );
            flow.apart(|at| scene.note(at, &text));
            label = format!("Keyboard at this computer: {}", layout_name(known.layout));
        }
        let switch = Button::new(Some(Action::SwitchKeyboard), &label, Look::Outlined);
        flow.apart(|at| scene.buttons(at, &[switch]));
        flow.height()
    }
}

impl App {
    pub(crate) fn follow_keys(&mut self) {
        if self.unlock.phase == Phase::Over {
            return;
        }
        let began = *self.unlock.began.get_or_insert(self.now);
        let has_no_question = self.cells.iter().any(|cell| match cell.name.as_str() {
            "chat" => cell.restarts > 0,
            "keys" => matches!(cell.state, CellState::Failed | CellState::NotNeeded),
            _ => false,
        });
        let is_too_late = self.unlock.phase == Phase::Late && self.is_used();
        if has_no_question || is_too_late {
            return self.unlock.end();
        }
        match self.setup.keys.state {
            KeysState::Locked => self.unlock.phase = Phase::Asking,
            KeysState::NoFile | KeysState::Unusable(_) | KeysState::Open => self.unlock.end(),
            KeysState::Unknown => {
                let is_waiting = self.unlock.phase == Phase::Waiting;
                if is_waiting && self.now.saturating_sub(began) >= LONGEST {
                    self.unlock.phase = Phase::Late;
                }
            }
        }
    }

    /// Takes what the person does while this view is there.
    pub(crate) fn unlocking(&mut self, event: WindowEvent) -> bool {
        use WindowEvent::{Key, Pointer, Wheel};
        if !self.unlock.is_open() || !matches!(event, Key(_) | Pointer { .. } | Wheel(_)) {
            return false;
        }
        let layout = self.layout();
        let action = match event {
            // A passphrase that comes too early must not end up in the chat.
            _ if self.unlock.phase == Phase::Waiting => None,
            Key(key) => self
                .unlock
                .key(&mut self.fonts, key, &mut self.setup, layout),
            Pointer { x, y, pressed } => {
                let place = (x as i32, y as i32);
                self.unlock.point(&mut self.fonts, place, pressed)
            }
            Wheel(steps) => {
                self.unlock.scroll.wheel(steps);
                None
            }
            _ => None,
        };
        match action {
            Some(Action::Open) => {
                let passphrase = self.unlock.passphrase.text();
                if self.setup.keys.can_try() && !passphrase.is_empty() {
                    self.unlock.passphrase.clear();
                    self.setup.try_passphrase(passphrase);
                }
            }
            Some(Action::Continue) => self.unlock.end(),
            Some(Action::SwitchKeyboard) => {
                let other = match self.setup.layout {
                    Layout::Us => Layout::German,
                    Layout::German => Layout::Us,
                };
                self.setup.run(Call::SetKeyboard(other));
                // Some letters of it would be others now, and nobody sees them.
                self.unlock.passphrase.clear();
                self.unlock.focus = Action::Write;
            }
            Some(Action::Write) | None => {}
        }
        true
    }

    pub(crate) fn draw_unlock(&mut self) -> Vec<Item> {
        let keys = &self.setup.keys;
        let began = self.unlock.began.unwrap_or(self.now);
        let known = Known {
            layout: self.setup.layout,
            far: self.layout_of_far(),
            can_try: keys.can_try(),
            is_opening: keys.is_opening,
            problem: match (keys.is_wrong, self.can_write()) {
                (true, _) => "That passphrase does not open your keys. Try again.",
                (_, false) => "Connect a USB keyboard to write.",
                _ => "",
            },
            is_slow: self.now.saturating_sub(began) >= QUIET,
        };
        self.unlock.view(&mut self.fonts, self.size, &known)
    }
}

#[cfg(test)]
mod tests;
