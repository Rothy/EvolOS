//! Says at this computer that somebody sees its screen from another one, as long as
//! it lasts and above everything else. docs/adr/0073-operate-another-evolos.md

use alloc::{format, string::String, vec::Vec};
use core::mem::{replace, take};
use evolos_elements::{
    flow::{At, Flow},
    font::{Face, Fonts},
    icon::Icon,
    paint::{Item, Rect},
    scene::{Button, Look},
    style::{AMBER, BESIDE, BUTTON, DOT, EDGE, MARGIN, NEAR, RAISED_MORE, SMALL, TEXT},
};
use evolos_protocol::{
    Choice, DevicesRequest, RemoteEnd, RemoteSession, RemoteSide, SIGN_SIZE, What, WindowEvent,
};

use evolos_setup::{Mark, key_of};

use crate::{
    afar::{Name, layout_of},
    app::{Action, App, Effect, Question},
    view::Scene,
};

/// Its version is newer than the one here.
const OTHER_KEYS: &str = "This computer does not know the keyboard there, so the letters are those of \
                          the keyboard here.";
/// Below this width, the button is above the sign of the display and not beside it, so
/// that the text has more room.
const NARROW: i32 = 480;

#[derive(Default)]
pub(crate) struct Shown {
    /// The whole window. The bar takes a part of it from everything else.
    surface: (i32, i32),
    session: Option<RemoteSession>,
    /// Who was here and may come back without a question, after somebody here
    /// stopped it.
    stopped: Option<String>,
    /// Where the button is that ends it.
    close: Rect,
    button: bool,
    /// The button of the mouse went down in the bar.
    is_held: bool,
    /// And it was on the button that ends it.
    began_on_close: bool,
    is_over_close: bool,
    /// The pointer is in the bar, and nothing else hears of it.
    is_inside: bool,
}

impl Shown {
    /// Who was here and may come back.
    pub fn stopped(&self) -> Option<&str> {
        self.stopped.as_deref()
    }
}

impl App {
    /// Whoever sees or operates this computer now.
    pub(crate) fn session_here(&self) -> Option<&RemoteSession> {
        self.shown_to.session.as_ref()
    }

    /// The button that ends it, as in the last picture.
    pub(crate) fn mark_in_bar(&self) -> Option<(Rect, Mark)> {
        let session = self.session_here()?;
        let about = key_of(&(&session.with, session.what));
        Some((self.shown_to.close, Mark::new(&"end", about)))
    }

    pub(crate) fn is_shown_to_others(&self) -> bool {
        self.shown_to.session.is_some()
    }

    pub(crate) fn resize(&mut self, surface: (i32, i32)) {
        self.shown_to.surface = surface;
        self.make_room_for_bar();
    }

    /// Everything else gets smaller, so the bar never covers a button.
    fn make_room_for_bar(&mut self) {
        let (width, height) = self.shown_to.surface;
        let bar = self.bar_height(width);
        self.size = (width, (height - bar).max(height.min(1)));
    }

    /// Another computer sees this screen now, or no longer.
    pub(crate) fn screen_is_shown(&mut self, session: RemoteSession) {
        self.shown_to.stopped = None;
        self.close_card(Question::Stopped);
        match session.end {
            None => self.shown_to.session = Some(session),
            Some(ref end) => {
                self.shown_to.session = None;
                let may_return = self.devices.allows(session.what) == Some(Choice::Always);
                if *end == RemoteEnd::StoppedThere && may_return {
                    self.shown_to.stopped = Some(session.with);
                }
            }
        }
        self.make_room_for_bar();
    }

    /// The cell `devices` is gone, and the session with it.
    pub(crate) fn forget_shown(&mut self) {
        self.shown_to.session = None;
        self.shown_to.stopped = None;
        self.close_card(Question::Stopped);
        self.make_room_for_bar();
    }

    pub(crate) fn says_who_was_stopped(&self) -> bool {
        self.shown_to.stopped.is_some()
    }

    pub(crate) fn close_stopped(&mut self) {
        self.shown_to.stopped = None;
        self.close_card(Question::Stopped);
    }

    /// Less than before, so it needs no other question.
    pub(crate) fn allow_less(&mut self, most: Choice) {
        self.devices.allow_at_most(most);
        self.close_stopped();
    }

    /// Takes the pointer while it is in the bar, whatever is open above it.
    pub(crate) fn is_for_bar(&mut self, event: WindowEvent) -> bool {
        let WindowEvent::Pointer { x, y, pressed } = event else {
            return false;
        };
        let place = (x as i32, y as i32);
        let has_bar = self.is_shown_to_others();
        let is_inside = has_bar && place.1 >= self.size.1;
        let bar = &mut self.shown_to;
        let was_down = replace(&mut bar.button, pressed);
        let begins = pressed && !was_down && is_inside;
        bar.is_over_close = is_inside && bar.close.contains(place);
        if begins {
            (bar.is_held, bar.began_on_close) = (true, bar.is_over_close);
        }
        let is_mine = bar.is_held || is_inside && !pressed && !was_down;
        let stops = !pressed && has_bar && bar.began_on_close && bar.is_over_close;
        if !pressed {
            (bar.is_held, bar.began_on_close) = (false, false);
        }
        if stops {
            // Whoever ends it from their own computer has not stopped it here.
            let close = match self.is_from_afar() {
                true => DevicesRequest::CloseFromAfar,
                false => DevicesRequest::CloseRemote(RemoteSide::Shown),
            };
            self.effects.push(Effect::Devices(close));
        }
        if !replace(&mut self.shown_to.is_inside, is_mine) && is_mine {
            self.leave_with_pointer();
        }
        is_mine
    }

    fn bar_height(&mut self, width: i32) -> i32 {
        let Some(text) = self.bar_text() else {
            return 0;
        };
        let mut fonts = take(&mut self.fonts);
        let mut scene = self.scene(&mut fonts, Rect::new(0, 0, width, 1));
        let height = scene.measure(|scene| write(scene, text_place(width, 0), &text));
        drop(scene);
        self.fonts = fonts;
        let least = match width < NARROW {
            true => BUTTON + SIGN_SIZE.1 as i32,
            false => BUTTON,
        };
        height.max(least) + 2 * NEAR
    }

    fn bar_text(&self) -> Option<String> {
        let session = self.shown_to.session.as_ref()?;
        let name = Name(&session.with);
        let text = match session.what {
            What::See => name.put(
                |name| {
                    format!(
                        "{name} sees this screen. Click the X or press Control + Escape to stop."
                    )
                },
                "The EvolOS that started the unit sees this screen. Click the X or press Control + \
                 Escape to stop.",
            ),
            What::Operate => name.put(
                |name| {
                    format!(
                        "{name} operates this computer. Click the X or press Control + Escape to \
                         stop."
                    )
                },
                "The EvolOS that started the unit operates this computer. Click the X or press \
                 Control + Escape to stop.",
            ),
        };
        let is_known = session.what == What::See || layout_of(&session.layout).is_some();
        Some(match is_known {
            true => text,
            false => format!("{text} {OTHER_KEYS}"),
        })
    }

    pub(crate) fn draw_bar(&mut self, fonts: &mut Fonts) -> Vec<Item> {
        let Some(text) = self.bar_text() else {
            return Vec::new();
        };
        let (width, bottom) = self.shown_to.surface;
        let top = self.size.1;
        let bar = Rect::new(0, top, width, bottom - top);
        let mut scene = self.scene(fonts, Rect::new(0, 0, width, bottom));
        scene.fill(bar, 0, RAISED_MORE);
        scene.fill(Rect { height: 1, ..bar }, 0, EDGE);
        let at = text_place(width, 0);
        let height = scene.measure(|scene| write(scene, at, &text));
        let y = top + (bar.height - height) / 2;
        let dot = Rect::new(at.x - BESIDE - DOT, y + (SMALL.1 - DOT) / 2, DOT, DOT);
        scene.fill(dot, DOT / 2, AMBER);
        write(&mut scene, At { y, ..at }, &text);
        let close = Rect::new(button_place(width), top + NEAR, BUTTON, BUTTON);
        let button = Button::new(Some(Action::Nothing), "", Look::Outlined).icon(Icon::Close);
        scene.hover = self.shown_to.is_over_close.then_some(Action::Nothing);
        let is_down = self.shown_to.began_on_close && self.shown_to.is_over_close;
        scene.pressed = is_down.then_some(Action::Nothing);
        scene.focus = None;
        scene.buttons(At::new(close.x, close.y, BUTTON), &[button]);
        let items = scene.finish().items;
        self.shown_to.close = close;
        items
    }

    /// After a person here ended a session that needs no question.
    pub(crate) fn draw_stopped(&mut self, scene: &mut Scene) {
        let Some(who) = &self.shown_to.stopped else {
            return;
        };
        let text = Name(who).put(
            |name| format!("{name} may come back at any time."),
            "The EvolOS that started the unit may come back at any time.",
        );
        let buttons = [
            Button::new(Some(Action::Cancel), "Close", Look::Outlined),
            Button::new(
                Some(Action::AskHere),
                "Ask here from now on",
                Look::Outlined,
            ),
            Button::new(Some(Action::AllowNothing), "Never", Look::Outlined),
        ];
        let mut scroll = take(&mut self.sharing.scroll);
        scene.dialog("Stopped", &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.body(at, &text));
            flow.add(|at| scene.buttons(at, &buttons));
            flow.height()
        });
        self.sharing.scroll = scroll;
        self.card_is_drawn();
    }
}

/// Small, so that it takes little room, but as clear as every other text.
fn write(scene: &mut Scene, at: At, text: &str) -> i32 {
    scene.paragraph((at.x, at.y), SMALL, Face::Regular, TEXT, text, at.width)
}

/// Between the dot and what is at the right.
fn text_place(width: i32, y: i32) -> At {
    let left = MARGIN + DOT + BESIDE;
    let right = button_place(width).min(width - SIGN_SIZE.0 as i32);
    At::new(left, y, (right - BESIDE - left).max(1))
}

/// The sign of the display would cover it in the corner.
const fn button_place(width: i32) -> i32 {
    let right = match width < NARROW {
        true => width,
        false => width - SIGN_SIZE.0 as i32,
    };
    right - BESIDE - BUTTON
}

#[cfg(test)]
mod tests;
