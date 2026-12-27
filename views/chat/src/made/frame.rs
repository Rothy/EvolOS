//! What is around an open view: the header with its news, the menus and the
//! line to the model.

use alloc::{format, string::String};
use evolos_elements::{
    flow::At,
    font::{Face, Fonts},
    icon::Icon,
    paint::Rect,
    scene::{Button, Drawn, Look},
    style::{AMBER, BESIDE, BODY, BUTTON, GROUND, LINE, MUTED, NEAR, SMALL, TEXT},
};

use super::{Offer, Origin, State, open::Open};
use crate::{
    app::{Action, App},
    view::{HEADER, Scene},
};

/// Below this width, the header has no room for the network and all names.
const ROOMY: i32 = 1000;
/// Below this one, its own buttons are only icons.
const NARROW: i32 = 640;

impl App {
    /// The open view with everything around it.
    pub(crate) fn draw_made(
        &mut self,
        fonts: &mut Fonts,
        whole: Rect,
        origin: Origin,
    ) -> Drawn<Action> {
        let (menus, is_covered) = (self.menus(whole), self.is_covered());
        let places = self.places();
        let open = self.open.last_mut().filter(|_| !is_covered);
        let of_view = open.map(|open| open.screen.view(fonts, places.view));

        let mut ground = self.scene(fonts, whole);
        ground.fill(whole, 0, GROUND);
        let mut items = ground.finish().items;
        items.extend(of_view.into_iter().flatten());

        let mut scene = self.scene(fonts, whole);
        self.draw_line(&mut scene, &places);
        if self.has_header() {
            self.draw_title(&mut scene, whole, origin);
        }
        if let Some((views, cells)) = menus {
            self.draw_menu(&mut scene, views);
            self.draw_panel(&mut scene, cells);
        }
        let mut drawn = scene.finish();
        items.append(&mut drawn.items);
        Drawn { items, ..drawn }
    }

    /// The header stays above every view. Below the title are the news, or where
    /// the view comes from.
    fn draw_title(&self, scene: &mut Scene, whole: Rect, origin: Origin) {
        let (is_roomy, is_narrow) = (whole.width >= ROOMY, whole.width < NARROW);
        let y = (HEADER - BUTTON) / 2;
        let header = Rect::new(0, 0, whole.width, HEADER);
        scene.hit(header, Action::Nothing);
        scene.fill(header, 0, GROUND);
        let left = self.draw_home(scene, is_roomy) + NEAR;
        let state = self.draw_state(scene, whole, is_roomy);
        scene.fill(Rect::new(0, HEADER - 1, whole.width, 1), 0, LINE);

        let label = if is_narrow { "" } else { "Back to chat" };
        let back = Button::new(Some(Action::BackToChat), label, Look::Quiet).icon(Icon::Left);
        let width = scene.width_of(&back);
        scene.buttons(At::new(left, y, width), &[back]);
        let left = left + width + BESIDE;

        let own = |action, label, icon, is_on| {
            let look = if is_on { Look::Filled } else { Look::Quiet };
            Button::new(Some(action), label, look).icon(icon)
        };
        let label = if is_narrow { "" } else { "Change" };
        let change = own(Action::OpenChange, label, Icon::Edit, self.line.changes);
        let label = if is_roomy { "Full screen" } else { "" };
        let full = own(Action::ToggleFull, label, Icon::Corners, self.line.is_full);
        let news = self.news(origin);
        let button = news.as_ref().and_then(|(.., button)| *button);
        let button = button.map(|(action, label)| Button::new(Some(action), label, Look::Outlined));
        let mut right = state - NEAR;
        let buttons = [button, Some(change), Some(full)];
        for button in buttons.into_iter().flatten().rev() {
            let width = scene.width_of(&button);
            right -= width;
            scene.buttons(At::new(right, y, width), &[button]);
            right -= BESIDE;
        }

        let title = self.open.last().map_or("", |open| open.screen.title());
        let is_ready_made = self
            .source(origin)
            .is_some_and(|(_, entry)| entry.is_some());
        let origin = if is_ready_made {
            "A ready-made view"
        } else {
            "A view you asked for"
        };
        let (line, color) = news.map_or((origin.into(), MUTED), |(text, color, _)| (text, color));
        let y = (HEADER - BODY.1 - SMALL.1) / 2;
        for (y, size, face, color, text) in [
            (y, BODY, Face::Bold, TEXT, title),
            (y + BODY.1, SMALL, Face::Regular, color, &line),
        ] {
            let text = scene.shortened(size, face, text, right - left);
            scene.text((left, y), size, face, color, &text);
        }
    }

    /// Whether the model writes a new version of this view.
    pub(super) fn is_changing(&self, origin: Origin) -> bool {
        self.last_view()
            .is_some_and(|(.., view)| view.of == Some(origin) && view.state == State::Building)
    }

    /// What the user should know, and what to do about it.
    fn news(&self, origin: Origin) -> Option<(String, u32, Option<Offer>)> {
        let last = self
            .last_view()
            .filter(|(.., view)| view.of == Some(origin));
        let (status, is_warning) = self.status();
        let problem = self.open.last().and_then(Open::problem);
        // The open conversation has the same buttons.
        let is_alone = !self.line.is_open;
        match (last, problem) {
            (Some((_, answer, view)), _) if view.state == State::Building => {
                let progress = self.progress(answer, view, " the new view");
                Some((progress, MUTED, None))
            }
            (Some((index, _, view)), _) if view.state == State::Missing => {
                let can_build = is_alone && self.can_build_anyway(index);
                let button = can_build.then_some((Action::BuildAnyway, "Build it anyway"));
                Some((self.missing(view).into(), MUTED, button))
            }
            (Some((_, answer, view)), _) if let State::Failed(reason) = &view.state => {
                let can_try = is_alone && self.can_try_again(answer);
                let button = can_try.then_some((Action::TryAgain, "Try again"));
                Some((reason.clone(), AMBER, button))
            }
            (None, Some((problem, _))) => {
                let button = self.can_ask().then_some((Action::RepairView, "Repair"));
                Some((format!("Something went wrong: {problem}"), AMBER, button))
            }
            _ if is_warning && self.hint.is_none() => Some((status, AMBER, None)),
            (Some((index, ..)), _) => {
                let button = is_alone.then_some((Action::OpenView(index), "Open"));
                Some(("The new view is ready.".into(), MUTED, button))
            }
            (None, None) => {
                let Origin::Message(message) = origin else {
                    return None;
                };
                let view = self.messages.get(message)?.view.as_ref()?;
                let adjusted = view.adjusted.join(", ");
                let text = format!("Adjusted to what this view allows: {adjusted}.");
                (!adjusted.is_empty()).then_some((text, MUTED, None))
            }
        }
    }
}
