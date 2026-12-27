//! What is around an open view: the header with its news, and the field for
//! changes.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    field::Field,
    flow::At,
    font::{Face, Fonts},
    icon::Icon,
    paint::Rect,
    scene::{Button, Drawn, Look},
    style::{
        AMBER, BESIDE, BODY, BUTTON, CARD_RADIUS, EDGE, GROUND, LINE, MARGIN, MUTED, NEAR, RAISED,
        SMALL, TEXT,
    },
};

use super::{Offer, Origin, State, notice, open::Open};
use crate::{
    app::{Action, App},
    view::{HEADER, Scene},
    web::State as PageState,
};

/// Below this width, the header has no room for the network and all names.
const ROOMY: i32 = 1000;
/// Below this one, its own buttons are only icons.
const NARROW: i32 = 640;
/// Width of the field for changes.
const CHANGE: i32 = 560;

/// What the header says, and the buttons at its right. They are only icons
/// where there is little room.
struct Head {
    title: String,
    line: String,
    color: u32,
    buttons: Vec<(Action, &'static str, Option<Icon>)>,
}

impl App {
    /// The open view with everything around it.
    pub(crate) fn draw_made(
        &mut self,
        fonts: &mut Fonts,
        whole: Rect,
        origin: Origin,
    ) -> Drawn<Action> {
        let (menus, is_covered) = (self.menus(whole), self.is_covered());
        let (left, right) =
            menus.map_or((0, whole.width), |(views, cells)| (views.right(), cells.x));
        let area = Rect::new(left, HEADER, right - left, (whole.height - HEADER).max(0));
        let open = self.open.last_mut().filter(|_| !is_covered);
        let (of_view, notice) = open.map_or((Vec::new(), None), |open| {
            (open.content.view(fonts, area), open.notice())
        });

        let mut ground = self.scene(fonts, whole);
        ground.fill(whole, 0, GROUND);
        let mut items = ground.finish().items;
        items.extend(of_view.into_iter().filter(|_| notice.is_none()));

        let mut scene = self.scene(fonts, whole);
        if let Some(notice) = &notice {
            notice::draw(&mut scene, area, notice);
        }
        self.draw_title(&mut scene, whole, origin);
        if let Some((views, cells)) = menus {
            self.draw_menu(&mut scene, views);
            self.draw_panel(&mut scene, cells);
        }
        if !is_covered {
            self.draw_change(&mut scene, area);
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
        let left = self.draw_home(scene, is_roomy) + NEAR;
        let state = self.draw_state(scene, whole, is_roomy);
        scene.fill(Rect::new(0, HEADER - 1, whole.width, 1), 0, LINE);

        let Head {
            title,
            line,
            color,
            buttons,
        } = self.head(origin);
        let label = if is_narrow { "" } else { "Back to chat" };
        // Not the same arrow twice.
        let has_arrow = buttons.iter().any(|(.., icon)| *icon == Some(Icon::Left));
        let icon = if is_narrow && has_arrow {
            Icon::Chat
        } else {
            Icon::Left
        };
        let back = Button::new(Some(Action::BackToChat), label, Look::Quiet).icon(icon);
        let width = scene.width_of(&back);
        scene.buttons(At::new(left, y, width), &[back]);
        let left = left + width + BESIDE;

        let mut right = state - NEAR;
        for (action, label, icon) in buttons.into_iter().rev() {
            let button = |label| Button::new(Some(action), label, Look::Outlined);
            let button = match icon {
                Some(icon) if is_narrow => button("").icon(icon),
                _ => button(label),
            };
            let width = scene.width_of(&button);
            right -= width;
            scene.buttons(At::new(right, y, width), &[button]);
            right -= BESIDE;
        }

        let y = (HEADER - BODY.1 - SMALL.1) / 2;
        for (y, size, face, color, text) in [
            (y, BODY, Face::Bold, TEXT, &title),
            (y + BODY.1, SMALL, Face::Regular, color, &line),
        ] {
            let text = scene.shortened(size, face, text, right - left);
            scene.text((left, y), size, face, color, &text);
        }
    }

    fn head(&self, origin: Origin) -> Head {
        let open = self.open.last();
        let title: String = open.map_or("", |open| open.content.title()).into();
        if let Some(page) = open.and_then(|open| open.page.as_ref()) {
            let back = (Action::PreviousPage, "Previous page", Some(Icon::Left));
            let more = (Action::AskForFiles, "Load missing files", Some(Icon::Down));
            let has_more = page.state == PageState::There && !page.left_out.is_empty();
            let more = has_more.then_some(more);
            let line = if page.state == PageState::Opening {
                format!("Opening {}", page.shown())
            } else {
                page.shown().into()
            };
            return Head {
                title: if title.is_empty() {
                    page.site().into()
                } else {
                    title
                },
                line,
                color: MUTED,
                buttons: page
                    .can_go_back()
                    .then_some(back)
                    .into_iter()
                    .chain(more)
                    .collect(),
            };
        }
        let change = if open.is_some_and(|open| open.is_change_open) {
            (Action::OpenChange, "Close", Some(Icon::Close))
        } else {
            (Action::OpenChange, "Change", Some(Icon::Edit))
        };
        let news = self.news(origin);
        let button = news.as_ref().and_then(|(.., button)| *button);
        let button = button.map(|(action, label)| (action, label, None));
        let source = self.source(origin);
        let about = if source.is_some_and(|(_, entry)| entry.is_some()) {
            "A ready-made view"
        } else {
            "A view you asked for"
        };
        let (line, color) = news.map_or((about.into(), MUTED), |(text, color, _)| (text, color));
        Head {
            title,
            line,
            color,
            buttons: button.into_iter().chain([change]).collect(),
        }
    }

    /// The field for changes hangs below its button and covers the view, which
    /// keeps its size.
    fn draw_change(&mut self, scene: &mut Scene, area: Rect) {
        let can_ask = self.can_ask();
        let Some(open) = self.open.last_mut().filter(|open| open.is_change_open) else {
            return;
        };
        let width = CHANGE.min(area.width - 2 * MARGIN).max(1);
        let x = area.right() - MARGIN - width;
        let card = Rect::new(x, area.y + NEAR, width, BUTTON + 2 * BESIDE);
        scene.hit(card, Action::Nothing);
        scene.fill(card, CARD_RADIUS, RAISED);
        scene.outline(card, CARD_RADIUS, EDGE, 1);

        let (y, inner) = (card.y + BESIDE, width - 2 * BESIDE);
        let can_change = can_ask && !open.change.is_blank();
        let action = can_change.then_some(Action::Change);
        let button = Button::new(action, "Change", Look::Strong);
        let button_width = scene.width_of(&button);
        let field = Field {
            placeholder: "What should change?",
            ..Field::default()
        };
        let place = At::new(x + BESIDE, y, (inner - button_width - BESIDE).max(1));
        scene.field(place, &field, &mut open.change, Some(Action::WriteChange));
        let place = At::new(x + BESIDE + inner - button_width, y, button_width);
        scene.buttons(place, &[button]);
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
        match (last, problem) {
            (Some((_, answer, view)), _) if view.state == State::Building => {
                let progress = self.progress(answer, view, " the new view");
                Some((progress, MUTED, Some((Action::Stop, "Stop"))))
            }
            (Some((index, _, view)), _) if view.state == State::Missing => {
                let can_build = self.can_build_anyway(index);
                let button = can_build.then_some((Action::BuildAnyway, "Build it anyway"));
                Some((self.missing(view).into(), MUTED, button))
            }
            (Some((_, answer, view)), _) if let State::Failed(reason) = &view.state => {
                let can_try = self.can_try_again(answer);
                let button = can_try.then_some((Action::TryAgain, "Try again"));
                Some((reason.clone(), AMBER, button))
            }
            (None, Some((problem, _))) => {
                let button = self.can_ask().then_some((Action::RepairView, "Repair"));
                Some((format!("Something went wrong: {problem}"), AMBER, button))
            }
            _ if is_warning => Some((status, AMBER, None)),
            (Some((index, ..)), _) => {
                let button = Some((Action::OpenView(index), "Open"));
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
