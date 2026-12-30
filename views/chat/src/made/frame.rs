//! What is around an open view: the header with its news, the menus and the
//! line to the model.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    content::Tone,
    flow::At,
    font::{Face, Fonts},
    icon::Icon,
    paint::Rect,
    scene::{Button, Drawn, Look},
    style::{AMBER, BESIDE, BODY, BUTTON, GROUND, LINE, MUTED, NEAR, SMALL, TEXT},
};

use super::{
    Offer, Origin, State,
    notice::{self, Notice},
    open::Open,
};
use crate::{
    app::{Action, App},
    view::{HEADER, Scene, draw_above},
    web::State as PageState,
};

/// Below this width, the header has no room for the network and all names.
const ROOMY: i32 = 1000;
/// Below this one, its own buttons are only icons.
const NARROW: i32 = 640;

// A page chooses its own title and could call itself a bank. So each of these
// lines begins with the site.

fn scripts_stopped(site: &str) -> String {
    format!("{site} did too much with JavaScript and was stopped.")
}

fn too_much(site: &str) -> String {
    format!("{site} has a form with too much in it, so nothing was sent.")
}

fn needs_cookies(site: &str) -> String {
    format!("{site} wants to keep cookies. A login needs them.")
}

fn scripts_lost(site: &str) -> String {
    format!("{site} stopped, so JavaScript is off now.")
}

/// What the header says, and the buttons at its right.
struct Head {
    title: String,
    line: String,
    color: u32,
    buttons: Vec<Button<'static, Action>>,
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
        // Else its cell would hear that a picture is on the screen that nobody has seen.
        let only_looks = self.only_looks();
        let places = self.places();
        let open = self.open.last_mut().filter(|_| !is_covered);
        let (of_view, notice, card) = open.map_or((Vec::new(), None, None), |open| {
            let of_view = match only_looks {
                true => Vec::new(),
                false => open.content.view(places.view),
            };
            (of_view, open.notice(), open.card())
        });

        let mut ground = self.scene(fonts, whole);
        ground.fill(whole, 0, GROUND);
        let mut items = ground.finish().items;
        items.extend(of_view.into_iter().filter(|_| notice.is_none()));

        let mut scene = self.scene(fonts, whole);
        if let Some(notice) = &notice {
            notice::draw(&mut scene, places.view, notice);
        }
        if let Some(Notice {
            title,
            text,
            button,
        }) = &card
        {
            let button = button.as_ref();
            let button =
                button.map(|(action, label)| Button::new(Some(*action), label, Look::Strong));
            let texts = (Tone::Warning, &title[..], &text[..]);
            draw_above(
                &mut scene,
                whole,
                Some(places.view),
                texts,
                button.as_slice(),
            );
        }
        self.draw_line(&mut scene, &places);
        let trouble = self.trouble_there();
        let is_said =
            self.has_header() && self.draw_title(&mut scene, whole, origin, trouble.as_deref());
        if let Some((views, cells)) = menus {
            self.draw_menu(&mut scene, views);
            self.draw_panel(&mut scene, cells);
        }
        let mut drawn = scene.finish();
        items.append(&mut drawn.items);
        if let Some(text) = trouble.filter(|_| !is_said) {
            // It takes no click away from what is below it. A very low view has no room
            // for a sentence.
            let is_low = places.view.height < 2 * HEADER;
            let mut note = self.scene(fonts, if is_low { whole } else { places.view });
            note.toast(Tone::Warning, &text, None);
            items.append(&mut note.finish().items);
        }
        Drawn { items, ..drawn }
    }

    /// Why mouse and keyboard do nothing on another computer right now.
    fn trouble_there(&self) -> Option<String> {
        let open = self.open.last()?;
        let look = open.look.as_ref()?;
        look.trouble_for(open.content.has_picture())
    }

    /// The header stays above every view. Below the title are the news, or where
    /// the view comes from. Trouble on another computer goes before them, if there is
    /// room for all of it. The answer is whether it stands there.
    fn draw_title(
        &self,
        scene: &mut Scene,
        whole: Rect,
        origin: Origin,
        trouble: Option<&str>,
    ) -> bool {
        let (is_roomy, is_narrow) = (whole.width >= ROOMY, whole.width < NARROW);
        let y = (HEADER - BUTTON) / 2;
        let header = Rect::new(0, 0, whole.width, HEADER);
        scene.hit(header, Action::Nothing);
        scene.fill(header, 0, GROUND);
        let left = self.draw_home(scene, is_roomy) + NEAR;
        let state = self.draw_state(scene, whole, is_roomy);
        scene.fill(Rect::new(0, HEADER - 1, whole.width, 1), 0, LINE);

        let Head {
            title,
            line,
            color,
            buttons,
        } = self.head(origin, whole.width);
        let label = match is_narrow {
            true => "",
            false if self.is_trying_camera() || self.is_afar() => "Back",
            false => "Back to chat",
        };
        // Not the same arrow twice.
        let has_arrow = buttons.iter().any(|button| button.icon == Some(Icon::Left));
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
        for button in buttons.into_iter().rev() {
            let width = scene.width_of(&button);
            right -= width;
            scene.buttons(At::new(right, y, width), &[button]);
            right -= BESIDE;
        }

        let trouble = trouble.filter(|text| {
            let shown = scene.shortened(SMALL, Face::Regular, text, right - left);
            shown == **text
        });
        let (line, color) = trouble.map_or((&line[..], color), |text| (text, AMBER));
        let y = (HEADER - BODY.1 - SMALL.1) / 2;
        for (y, size, face, color, text) in [
            (y, BODY, Face::Bold, TEXT, &title[..]),
            (y + BODY.1, SMALL, Face::Regular, color, line),
        ] {
            let text = scene.shortened(size, face, text, right - left);
            scene.text((left, y), size, face, color, &text);
        }
        trouble.is_some()
    }

    fn head(&self, origin: Origin, width: i32) -> Head {
        let own = |action, label, icon, is_on| {
            let look = if is_on { Look::Filled } else { Look::Quiet };
            Button::new(Some(action), label, look).icon(icon)
        };
        let short = |label| if width < NARROW { "" } else { label };
        let label = if width >= ROOMY { "Full screen" } else { "" };
        let full = own(Action::ToggleFull, label, Icon::Corners, self.line.is_full);
        let open = self.open.last();
        let title = open.map_or(String::new(), |open| open.content.title.clone());
        if let Some(page) = open.and_then(|open| open.page.as_ref()) {
            let label = short("Previous page");
            let back = own(Action::PreviousPage, label, Icon::Left, false);
            let label = short("Load missing files");
            let more = own(Action::AskForFiles, label, Icon::Down, false);
            let has_more = page.state == PageState::There && !page.left_out.is_empty();
            let runs_scripts = page.runs_scripts();
            let label = short("Cookies");
            let cookies = own(
                Action::ToggleCookies,
                label,
                Icon::Cookie,
                page.has_cookies(),
            );
            let label = short("JavaScript");
            let scripts = own(Action::ToggleScripts, label, Icon::Chip, runs_scripts);
            let is_open = !matches!(page.state, PageState::Failed(_));
            let buttons = [
                page.can_go_back().then_some(back),
                has_more.then_some(more),
                is_open.then_some(cookies),
                is_open.then_some(scripts),
                Some(full),
            ];
            let has_stopped = open.is_some_and(|open| !open.content.problem.is_empty());
            let site = page.site();
            let (line, color) = if page.has_lost_scripts {
                (scripts_lost(site), AMBER)
            } else if runs_scripts && has_stopped {
                (scripts_stopped(site), AMBER)
            } else if page.has_too_much {
                (too_much(site), AMBER)
            } else if page.misses_cookies && page.state == PageState::There {
                (needs_cookies(site), AMBER)
            } else if page.state == PageState::Opening {
                (format!("Opening {}", page.shown()), MUTED)
            } else {
                (page.shown().into(), MUTED)
            };
            return Head {
                title: if title.is_empty() {
                    page.site().into()
                } else {
                    title
                },
                line,
                color,
                buttons: buttons.into_iter().flatten().collect(),
            };
        }
        if let Some((view, look)) = open.and_then(|open| Some((&open.content, open.look.as_ref()?)))
        {
            let (line, color) = look.line(view.has_picture(), self.is_shown_to_others());
            let real = look.real_size().map(|is_real| {
                let label = short("Real size");
                own(Action::ToggleRealSize, label, Icon::Search, is_real)
            });
            return Head {
                title,
                line,
                color,
                buttons: real.into_iter().chain([full]).collect(),
            };
        }
        if origin == Origin::Camera {
            let (line, color) = self.state_of_camera();
            return Head {
                title,
                line,
                color,
                buttons: Vec::from([full]),
            };
        }
        let label = short("Change");
        let change = own(Action::OpenChange, label, Icon::Edit, self.line.changes);
        let news = self.news(origin);
        let button = news.as_ref().and_then(|(.., button)| *button);
        let button = button.map(|(action, label)| Button::new(Some(action), label, Look::Outlined));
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
            buttons: button.into_iter().chain([change, full]).collect(),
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
