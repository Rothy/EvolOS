//! Views that are open: their time, their keys and what is around them.

use alloc::{
    format,
    string::{String, ToString},
};
use core::time::Duration;
use evolos_elements::{
    editor::Editor,
    field::Field,
    flow::{At, Stop, next_stop},
    font::{Face, Fonts},
    icon::Icon,
    paint::Rect,
    scene::{Button, Drawn, Look},
    style::{AMBER, BESIDE, BODY, BUTTON, GROUND, LINE, MARGIN, MUTED, NEAR, SMALL, TEXT},
};
use evolos_made::{Live, Made, Screen};
use evolos_parts::{Checked, Parts};
use evolos_protocol::{Key, keys};
use evolos_setup::keyboard;
use evolos_views::check;

use super::{Offer, State, draft::is_in_parts};
use crate::{
    app::{Action, App, View},
    view::{COLUMN, HEADER, Scene},
};

/// How many views keep their values.
pub(super) const MOST_OPEN: usize = 4;
const MAX_LETTERS: usize = 2000;
/// Below this width, the header has no room for everything.
const NARROW: i32 = 640;
const SECOND: u64 = 1000;

/// What a description becomes if nothing is wrong with it.
enum Ready {
    Json(evolos_views::Description),
    Parts(Checked),
}

impl Ready {
    fn read(text: &str) -> Option<Ready> {
        if is_in_parts(text) {
            let view = evolos_parts::check(&Parts::read(text).ok()?).ok()?;
            Some(Ready::Parts(view))
        } else {
            check(text).ok().map(Ready::Json)
        }
    }
}

/// A view with its values.
pub(crate) struct Open {
    pub(super) message: usize,
    is_in_parts: bool,
    pub screen: Screen,
    /// What should change in it.
    pub(super) change: Editor,
}

impl App {
    pub(crate) fn open_view(&mut self, message: usize) {
        let old = self.open.iter().position(|open| open.message == message);
        let open = if let Some(old) = old {
            self.open.remove(old)
        } else {
            let (now, seed) = (self.seconds(), self.seed());
            let Some(answer) = self.messages.get_mut(message) else {
                return;
            };
            let (Some(ready), Some(view)) = (Ready::read(&answer.text), &mut answer.view) else {
                return;
            };
            let is_first = !core::mem::replace(&mut view.was_open, true);
            // The next version goes on where the one before was.
            let before = view.of.filter(|_| is_first);
            let before = before.and_then(|of| {
                let mut open = self.open.iter();
                open.position(|open| open.message == of && open.is_in_parts)
            });
            match (ready, before) {
                (Ready::Parts(ready), Some(before)) => {
                    let mut open = self.open.remove(before);
                    open.screen.change(ready);
                    open.message = message;
                    open
                }
                (ready, _) => {
                    if self.open.len() == MOST_OPEN {
                        self.open.remove(0);
                    }
                    let is_in_parts = matches!(ready, Ready::Parts(_));
                    let screen = match ready {
                        Ready::Json(view) => Screen::new(Made::new(view, now, seed)),
                        Ready::Parts(view) => Screen::parts(Live::new(view, now, seed)),
                    };
                    Open {
                        message,
                        is_in_parts,
                        screen,
                        change: Editor::line(MAX_LETTERS),
                    }
                }
            }
        };
        self.open.push(open);
        self.show(View::Made(message));
    }

    pub(crate) fn send_change(&mut self) {
        let can_ask = self.can_ask();
        if let Some(open) = self.open.last_mut()
            && can_ask
            && !open.change.is_blank()
        {
            let (text, of) = (open.change.text().trim().to_string(), open.message);
            open.change.clear();
            self.ask_view(text, Some(of), false);
        }
    }

    pub(crate) fn write_change(&mut self) {
        self.focus = Some(Action::WriteChange);
        if let Some(open) = self.open.last_mut() {
            open.change.point(&mut self.fonts, self.pointer);
        }
    }

    /// In milliseconds. Without a known time, the steady clock has to do.
    fn wall(&self) -> u64 {
        let steady = self.now.as_millis().try_into().unwrap_or(u64::MAX);
        self.setup.clock.on_the_wall().unwrap_or(steady)
    }

    fn seconds(&self) -> f64 {
        self.wall() as f64 / SECOND as f64
    }

    fn seed(&self) -> u64 {
        self.wall() ^ (self.now.as_nanos() as u64).rotate_left(32)
    }

    pub(crate) fn tick_views(&mut self) {
        let now = self.seconds();
        for open in &mut self.open {
            open.screen.tick(now);
        }
    }

    /// Until the next second begins, if a view counts them.
    pub(crate) fn rest_of_views(&self) -> Option<Duration> {
        let counts = self.open.iter().any(|open| open.screen.needs_time());
        counts.then(|| Duration::from_millis(SECOND - self.wall() % SECOND))
    }

    /// Whether the keys and the pointer can reach a made view.
    pub(crate) fn is_on_screen(&self) -> bool {
        matches!(self.view, View::Made(_)) && self.question.is_none() && !self.is_covered()
    }

    pub(crate) fn on_screen<R>(
        &mut self,
        act: impl FnOnce(&mut Screen, &mut Fonts) -> R,
    ) -> Option<R> {
        let can_reach = self.is_on_screen();
        let open = self.open.last_mut().filter(|_| can_reach)?;
        Some(act(&mut open.screen, &mut self.fonts))
    }

    pub(crate) fn key_on_screen(&mut self, key: Key) {
        let edit = keyboard::edit(self.setup.layout, key);
        let is_page = matches!(key.usage, keys::PAGE_UP | keys::PAGE_DOWN);
        if is_page && self.shown.is_some() && self.panel_scroll.limit > 0 {
            self.panel_scroll.page(key.usage == keys::PAGE_DOWN);
            return;
        }
        if key.usage == keys::TAB {
            return self.move_focus_on_screen(!key.shift);
        }
        if (is_page || self.focus.is_none())
            && self.on_screen(|screen, fonts| screen.key(fonts, key, edit)) == Some(true)
        {
            return;
        }
        let is_enter = matches!(key.usage, keys::ENTER | keys::KEYPAD_ENTER);
        match self.focus {
            _ if key.usage == keys::ESCAPE => self.escape(),
            Some(Action::WriteChange) if is_enter => self.send_change(),
            Some(Action::WriteChange) => {
                self.hint = None;
                if let (Some(edit), Some(open)) = (edit, self.open.last_mut()) {
                    open.change.edit(&mut self.fonts, edit);
                }
            }
            Some(action) if is_enter || key.usage == keys::SPACE => self.act(action),
            _ => {}
        }
    }

    /// The focus goes through the view, then through what is around it.
    fn move_focus_on_screen(&mut self, forward: bool) {
        let step = |screen: &mut Screen, _: &mut Fonts| screen.step(forward);
        let ends = [self.stops.first(), self.stops.last()];
        let is_at_end = ends[usize::from(forward)].map(|stop| stop.action) == self.focus;
        if self.focus.is_none() || is_at_end {
            self.focus = None;
            if self.on_screen(step) == Some(true) {
                return;
            }
            self.on_screen(|screen, _| screen.leave());
        }
        let next: Option<Stop<Action>> = next_stop(&self.stops, self.focus, forward);
        if let Some(stop) = next {
            self.focus = Some(stop.action);
            self.panel_scroll.show(&stop);
        }
    }

    /// The open view with everything around it.
    pub(crate) fn draw_made(
        &mut self,
        fonts: &mut Fonts,
        whole: Rect,
        message: usize,
    ) -> Drawn<Action> {
        let mut scene = self.scene(fonts, whole);
        scene.fill(whole, 0, GROUND);
        let (panel, is_covered) = (self.panel_area(whole), self.is_covered());
        let width = panel.map_or(whole.width, |panel| panel.x);
        let below = Rect::new(0, HEADER, width, (whole.height - HEADER).max(0));
        let mut area = below;
        if !is_covered {
            area.height = self.draw_change(&mut scene, below, message);
        }
        self.draw_title(&mut scene, whole);
        if let Some(panel) = panel {
            self.draw_panel(&mut scene, panel);
        }
        let mut drawn = scene.finish();
        if let Some(open) = self.open.last_mut()
            && !is_covered
        {
            drawn.items.extend(open.screen.view(fonts, area));
        }
        drawn
    }

    /// The header stays above every view and says where it comes from.
    fn draw_title(&self, scene: &mut Scene, whole: Rect) {
        let is_narrow = whole.width < NARROW;
        let left = self.draw_home(scene, !is_narrow) + NEAR;
        let right = self.draw_state(scene, whole, !is_narrow) - BESIDE;
        let label = if is_narrow { "" } else { "Back to chat" };
        let y = (HEADER - BUTTON) / 2;
        let back = Button::new(Some(Action::BackToChat), label, Look::Quiet).icon(Icon::Left);
        let width = scene.width_of(&back);
        scene.buttons(At::new(left, y, width), &[back]);
        scene.fill(Rect::new(0, HEADER - 1, whole.width, 1), 0, LINE);

        let left = left + width + BESIDE;
        let title = self.open.last().map_or("", |open| open.screen.title());
        let message = self
            .open
            .last()
            .and_then(|open| self.messages.get(open.message));
        let view = message.and_then(|message| message.view.as_ref());
        let origin = if view.is_some_and(|view| view.entry.is_some()) {
            "A ready-made view"
        } else {
            "A view you asked for"
        };
        let y = (HEADER - BODY.1 - SMALL.1) / 2;
        for (y, size, face, color, text) in [
            (y, BODY, Face::Bold, TEXT, title),
            (y + BODY.1, SMALL, Face::Regular, MUTED, origin),
        ] {
            let text = scene.shortened(size, face, text, right - left);
            scene.text((left, y), size, face, color, &text);
        }
    }

    /// The field for changes at the lower end. Returns the height above it.
    fn draw_change(&mut self, scene: &mut Scene, area: Rect, message: usize) -> i32 {
        let width = COLUMN.min(area.width - 2 * MARGIN).max(1);
        let x = (area.width - width) / 2;
        let news = self.news(message);
        let news_height = match &news {
            None => 0,
            Some((.., Some(_))) => BUTTON + NEAR,
            Some(_) => SMALL.1 + NEAR,
        };
        let top = area.bottom() - 2 * BESIDE - BUTTON - news_height;
        scene.fill(Rect::new(0, top, area.width, 1), 0, LINE);
        let mut y = top + BESIDE;
        if let Some((text, color, button)) = news {
            let button =
                button.map(|(action, label)| Button::new(Some(action), label, Look::Outlined));
            let end = button.map_or(0, |button| {
                let width_of_button = scene.width_of(&button);
                let place = At::new(x + width - width_of_button, y, width_of_button);
                scene.buttons(place, &[button]);
                width_of_button + BESIDE
            });
            let text = scene.shortened(SMALL, Face::Regular, &text, width - end);
            let middle = (news_height - NEAR - SMALL.1) / 2;
            scene.text((x, y + middle), SMALL, Face::Regular, color, &text);
            y += news_height;
        }

        let can_ask = self.can_ask();
        let is_building = self.is_changing(message);
        let Some(open) = self.open.last_mut() else {
            return 0;
        };
        let can_change = can_ask && !open.change.is_blank();
        let button = if is_building {
            Button::new(Some(Action::Stop), "Stop", Look::Outlined)
        } else {
            let action = can_change.then_some(Action::Change);
            Button::new(action, "Change", Look::Strong)
        };
        let button_width = scene.width_of(&button);
        let field = Field {
            placeholder: "What should change?",
            ..Field::default()
        };
        let place = At::new(x, y, (width - button_width - BESIDE).max(1));
        scene.field(place, &field, &mut open.change, Some(Action::WriteChange));
        scene.buttons(
            At::new(x + width - button_width, y, button_width),
            &[button],
        );
        (top - area.y).max(0)
    }

    /// Whether the model writes a new version of this view.
    pub(super) fn is_changing(&self, message: usize) -> bool {
        self.last_view()
            .is_some_and(|(_, _, view)| view.of == Some(message) && view.state == State::Building)
    }

    /// What the user should know above the field for changes.
    fn news(&self, message: usize) -> Option<(String, u32, Option<Offer>)> {
        let last = self
            .last_view()
            .filter(|(.., view)| view.of == Some(message));
        let (status, is_warning) = self.status();
        match last.map(|(index, answer, view)| (index, answer, view, &view.state)) {
            Some((_, answer, view, State::Building)) => {
                let progress = self.progress(answer, view, " the new view");
                Some((progress, MUTED, None))
            }
            Some((index, _, view, State::Missing)) => {
                let can_build = self.can_build_anyway(index);
                let button = can_build.then_some((Action::BuildAnyway, "Build it anyway"));
                Some((self.missing(view).into(), MUTED, button))
            }
            Some((_, answer, _, State::Failed(reason))) => {
                let can_try = self.can_try_again(answer);
                let button = can_try.then_some((Action::TryAgain, "Try again"));
                Some((reason.clone(), AMBER, button))
            }
            _ if is_warning => Some((status, AMBER, None)),
            Some((index, .., State::Ready)) => {
                let button = Some((Action::OpenView(index), "Open"));
                Some(("The new view is ready.".into(), MUTED, button))
            }
            None => {
                let view = self.messages.get(message)?.view.as_ref()?;
                let adjusted = view.adjusted.join(", ");
                let text = format!("Adjusted to what this view allows: {adjusted}.");
                (!adjusted.is_empty()).then_some((text, MUTED, None))
            }
        }
    }
}
