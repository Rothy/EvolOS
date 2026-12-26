//! Views that the model makes: the wish, the time until they are complete, and
//! their use.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::time::Duration;
use evolos_elements::{
    editor::Editor,
    field::Field,
    flow::{At, Flow, Stop, next_stop},
    font::{Face, Fonts},
    icon::Icon,
    paint::Rect,
    scene::{Button, Drawn, Look},
    style::{AMBER, BESIDE, BODY, BUTTON, GROUND, LINE, MARGIN, MUTED, NEAR, SMALL, TEXT},
};
use evolos_made::{Made, Screen};
use evolos_protocol::{End, Key, ModelRequest, keys, parts};
use evolos_setup::keyboard;
use evolos_views::{
    Begun, Choice, Filled, Offers, about_open_view, begin_with, begun, check, offers::OPEN, tidy,
};

use crate::{
    app::{Action, App, Author, Message, View},
    share::Share,
    view::{COLUMN, HEADER, Scene, waiting},
};

/// How many views keep their values.
const MOST_OPEN: usize = 4;
const MAX_LETTERS: usize = 2000;
const CARD: i32 = 420;
/// Below this width, the header has no room for everything.
const NARROW: i32 = 640;
const SECOND: u64 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Building,
    Ready,
    /// The model had to choose, and nothing fits.
    Missing,
    /// Why there is no view, in a sentence for the user.
    Failed(&'static str),
}

/// What is known about the view in a message.
pub(crate) struct Built {
    state: State,
    begun: Begun,
    /// The message with the view that this one changes.
    of: Option<usize>,
    /// The user had it open, and it may have had other values.
    was_open: bool,
    /// The entry of the catalog it came from.
    entry: Option<String>,
    /// The entries that the model could choose from.
    offered: Vec<String>,
    /// What the model wished for and the entry does not allow.
    adjusted: Vec<String>,
    /// The model must not choose.
    is_free: bool,
    /// The user wants an answer as soon as the model stopped.
    answers_instead: bool,
    /// `None` if others have it already, or if nobody knows who made it.
    pub(crate) share: Option<Share>,
}

/// A view with its values.
pub(crate) struct Open {
    message: usize,
    pub screen: Screen,
    /// What should change in it.
    change: Editor,
}

/// What a button does, and its name.
type Offer = (Action, &'static str);

/// How a view appears in the conversation.
pub(crate) struct Card {
    title: String,
    note: String,
    buttons: Vec<Offer>,
}

impl Built {
    fn new(of: Option<usize>) -> Self {
        Built {
            state: State::Building,
            begun: Begun::default(),
            of,
            was_open: false,
            entry: None,
            offered: Vec::new(),
            adjusted: Vec::new(),
            is_free: false,
            answers_instead: false,
            share: Some(Share::New),
        }
    }

    /// The view in an answer from before this program was started again.
    pub fn again() -> Self {
        Built {
            was_open: true,
            share: None,
            ..Built::new(None)
        }
    }

    pub fn title(&self, instead: &str) -> String {
        match self.begun.title.trim() {
            "" => instead.into(),
            title => title.into(),
        }
    }

    pub fn read(&mut self, text: &str) {
        self.begun = begun(text);
    }
}

impl App {
    /// Large models build the view, small ones choose a ready-made one, unless
    /// `is_free`.
    pub(crate) fn ask_view(&mut self, wish: String, of: Option<usize>, is_free: bool) {
        let chat = self.chat;
        self.ask_model(ModelRequest::View { chat });
        if let Some(of) = of {
            self.keep_values(of);
        }
        let offers = if is_free {
            None
        } else {
            self.offers(&wish, of)
        };
        if let Some(offers) = &offers {
            for text in parts(&offers.write()) {
                let text = text.into();
                self.ask_model(ModelRequest::Form { chat, text });
            }
        }
        if let Some(open) = of.and_then(|of| self.messages.get(of)) {
            let context = about_open_view(&open.text);
            self.tell_facts(&context);
        }
        self.asked.clear();
        self.tell(wish);
        if let Some(answer) = self.messages.last_mut() {
            let offers = offers.into_iter().flat_map(|offers| offers.views);
            answer.view = Some(Built {
                offered: offers.map(|offer| offer.id).collect(),
                is_free,
                ..Built::new(of)
            });
        }
    }

    /// The last question was a wish for a tool, and the model understood that.
    pub(crate) fn make_tool(&mut self) {
        let wish = core::mem::take(&mut self.asked);
        let question = self.messages.len().saturating_sub(2);
        self.messages.truncate(question);
        self.ask_view(wish, None, false);
    }

    /// The next version of a ready-made view begins with what the user did.
    fn keep_values(&mut self, message: usize) {
        let open = self.open.iter().find(|open| open.message == message);
        let (Some(open), Some(answer)) = (open, self.messages.get_mut(message)) else {
            return;
        };
        if answer
            .view
            .as_ref()
            .is_some_and(|view| view.entry.is_some())
        {
            answer.text = begin_with(&answer.text, &open.screen.values());
        }
    }

    /// What a small model may choose from, unless the wish is for a view that
    /// was built.
    fn offers(&mut self, wish: &str, of: Option<usize>) -> Option<Offers> {
        let views = if let Some(of) = of {
            let open = self.messages.get(of)?;
            let entry = open.view.as_ref()?.entry.as_deref()?;
            let ready = self.shelf.catalog().get(entry)?;
            let mut offer = ready.with(&open.text).offer();
            offer.id = OPEN.into();
            vec![offer]
        } else {
            if self.setup.is_online() && !self.setup.is_fetching() {
                let request = self.shelf.refresh();
                self.fetch(request);
            }
            let found = self.shelf.catalog().find(wish);
            found.into_iter().map(|ready| ready.offer()).collect()
        };
        Some(Offers {
            views,
            today: self.setup.clock.today().unwrap_or_default(),
            is_open: of.is_some(),
        })
    }

    /// There are more ready-made views now. One of them may be what the user
    /// waits for.
    pub(crate) fn choose_again(&mut self) {
        let Some((index, _, view)) = self.last_view() else {
            return;
        };
        let is_waiting = view.state == State::Missing && view.of.is_none() && !view.is_free;
        if index == 0 || !is_waiting {
            return;
        }
        let offered = view.offered.clone();
        let wish = self.messages[index - 1].text.clone();
        let found = self.shelf.catalog().find(&wish);
        if found.iter().any(|ready| !offered.contains(&ready.id)) {
            self.try_again(false);
        }
    }

    /// The ready-made view that the model chose for the last message, and its
    /// entry.
    fn chosen(&mut self, choice: &Choice) -> Option<(Filled, String)> {
        let id = choice.view.as_deref()?;
        if id != OPEN {
            let ready = self.shelf.catalog().get(id)?;
            return Some((ready.filled(choice), id.into()));
        }
        let (last, before) = self.messages.split_last()?;
        // After a restart nobody knows any more which one was open.
        let open = match last.view.as_ref()?.of {
            Some(of) => before.get(of)?,
            None => before.iter().rev().find(|message| {
                let view = message.view.as_ref();
                view.is_some_and(|view| view.entry.is_some())
            })?,
        };
        let entry = open.view.as_ref()?.entry.clone()?;
        let ready = self.shelf.catalog().get(&entry)?;
        Some((ready.with(&open.text).filled(choice), entry))
    }

    /// The last answer is over.
    pub(crate) fn end_view(&mut self, end: End) {
        let last = self.messages.last().filter(|last| last.view.is_some());
        let choice = last.and_then(|last| Choice::read(&last.text));
        let chosen = choice.as_ref().and_then(|choice| self.chosen(choice));
        let Some(answer) = self.messages.last_mut() else {
            return;
        };
        let Some(view) = &mut answer.view else {
            return;
        };
        if let Some((filled, entry)) = chosen {
            answer.text = filled.description;
            view.adjusted = filled.adjusted;
            view.entry = Some(entry);
            view.share = None;
        } else if let Some(Choice { view: id, .. }) = choice {
            view.state = match id {
                None => State::Missing,
                Some(_) => State::Failed("This ready-made view is not here any more."),
            };
            return;
        } else if let Some(tidied) = tidy(&answer.text) {
            answer.text = tidied;
        }
        view.state = match (check(&answer.text), end) {
            (Ok(description), _) if !description.is_blank() => {
                view.begun.title = description.title;
                State::Ready
            }
            (Ok(_), End::Finished) => State::Failed("The model ended before the view had content."),
            (Err(refused), End::Finished) => State::Failed(refused.user),
            (_, End::Stopped) => State::Failed("Stopped before the view was complete."),
            (_, End::Interrupted) => State::Failed("Interrupted before the view was complete."),
            (_, End::TooLong) => State::Failed("The view became too long."),
            (_, End::Full) => State::Failed("This chat has no room for the view. Start a new one."),
        };
        // The next version takes its place.
        let old = view.of.filter(|_| view.state == State::Ready);
        let old = old.and_then(|of| self.messages.get_mut(of)?.view.as_mut());
        if let Some(old) = old.filter(|old| old.share == Some(Share::New)) {
            old.share = Some(Share::Asked);
        }
    }

    /// Whether the model built this view, and the user saw it and was not asked
    /// yet whether to share it.
    pub(crate) fn is_new_and_known(&self, message: usize) -> bool {
        let view = self.messages.get(message).and_then(|it| it.view.as_ref());
        view.is_some_and(|view| {
            let is_new = view.state == State::Ready && view.share == Some(Share::New);
            is_new && view.was_open && !self.is_changing(message)
        })
    }

    /// The new view opens by itself, unless the user does something else.
    pub(crate) fn open_new_view(&mut self) {
        let Some(answer) = self.messages.last() else {
            return;
        };
        let Some(view) = answer
            .view
            .as_ref()
            .filter(|view| view.state == State::Ready)
        else {
            return;
        };
        let waits = match self.view {
            View::Chat => true,
            View::Setup | View::Devices => false,
            View::Made(message) => {
                let current = self.open.last();
                view.of == Some(message) && current.is_none_or(|open| open.change.is_blank())
            }
        };
        if waits && self.editor.is_blank() && self.question.is_none() && self.shown.is_none() {
            self.open_view(self.messages.len() - 1);
        }
    }

    pub(crate) fn open_view(&mut self, message: usize) {
        let old = self.open.iter().position(|open| open.message == message);
        let open = if let Some(old) = old {
            self.open.remove(old)
        } else {
            let Some(answer) = self.messages.get_mut(message) else {
                return;
            };
            let (Ok(description), Some(view)) = (check(&answer.text), &mut answer.view) else {
                return;
            };
            view.was_open = true;
            if self.open.len() == MOST_OPEN {
                self.open.remove(0);
            }
            Open {
                message,
                screen: Screen::new(Made::new(description, self.seconds(), self.seed())),
                change: Editor::line(MAX_LETTERS),
            }
        };
        self.open.push(open);
        self.show(View::Made(message));
    }

    /// The last answer, if it should have become a view, and where it is.
    fn last_view(&self) -> Option<(usize, &Message, &Built)> {
        let mut messages = self.messages.iter().enumerate().rev();
        let (index, answer) = messages.find(|(_, message)| message.author != Author::Notice)?;
        Some((index, answer, answer.view.as_ref()?))
    }

    pub(crate) fn try_again(&mut self, is_free: bool) {
        let last = self.last_view();
        let last = last.map(|(index, _, view)| (index, view.of, view.is_free || is_free));
        let Some((index, of, is_free)) = last.filter(|last| last.0 > 0 && self.can_ask()) else {
            return;
        };
        self.messages.remove(index);
        let wish = self.messages.remove(index - 1).text;
        self.ask_view(wish, of, is_free);
    }

    /// Without room, it would only fail again.
    fn can_try_again(&self, answer: &Message) -> bool {
        let was_full = matches!(answer.result, Some((End::Full, _)));
        self.can_ask() && !was_full
    }

    /// Whether the last view is a wish that can become a question.
    fn can_answer_instead(&self, index: usize) -> bool {
        self.last_view().is_some_and(|(last, _, view)| {
            let is_possible = match view.state {
                State::Building => !view.answers_instead,
                State::Ready | State::Missing | State::Failed(_) => self.can_ask(),
            };
            last == index && index > 0 && view.of.is_none() && is_possible
        })
    }

    /// Whether the user chose this while the model still wrote the last view.
    pub(crate) fn waits_for_answer(&self) -> bool {
        self.last_view()
            .is_some_and(|(.., view)| view.answers_instead)
    }

    /// A finished view stays, everything else makes room for the answer.
    pub(crate) fn answer_instead(&mut self) {
        let last = self.last_view().map(|(index, _, view)| (index, view.state));
        let Some((index, state)) = last.filter(|&(index, _)| self.can_answer_instead(index)) else {
            return;
        };
        if state == State::Building {
            if let Some(view) = &mut self.messages[index].view {
                view.answers_instead = true;
            }
            return self.ask_model(ModelRequest::Stop);
        }
        let wish = self.messages[index - 1].text.clone();
        if state != State::Ready {
            self.messages.drain(index - 1..=index);
        }
        self.ask(wish, true);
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

    fn progress(&self, message: &Message, view: &Built) -> String {
        match view.begun.parts {
            _ if message.text.is_empty() => waiting(&self.model, self.setup.models.writer.as_ref()),
            0 if is_choice(&message.text) => "Filling in a ready-made view".into(),
            0 => "Planning how it works".into(),
            1 => "1 part so far".into(),
            parts => format!("{parts} parts so far"),
        }
    }

    /// What the user can do if nothing fits.
    fn missing(&self, view: &Built) -> &'static str {
        if view.of.is_some() {
            "The fields of this view do not cover that. A larger model can rebuild it."
        } else if self.shelf.is_loading() {
            "Nothing here fits. Looking for newer views."
        } else {
            "There is no ready-made view for this yet. A larger model can build one."
        }
    }

    /// Whether the user can ask the same model to build what it did not find.
    fn can_build_anyway(&self, index: usize) -> bool {
        let is_last = self.last_view().is_some_and(|(last, ..)| last == index);
        is_last && index > 0 && self.can_ask()
    }

    pub(crate) fn card(&self, index: usize) -> Option<Card> {
        let message = self.messages.get(index)?;
        let view = message.view.as_ref()?;
        let title = |instead| view.title(instead);
        let instead = (Action::AnswerInstead, "Answer instead");
        let instead = self.can_answer_instead(index).then_some(instead);
        Some(match view.state {
            State::Building => Card {
                title: title("A new view"),
                note: if view.answers_instead {
                    "Stopping. The answer comes next.".into()
                } else {
                    format!("Building. {}.", self.progress(message, view))
                },
                buttons: instead.into_iter().collect(),
            },
            State::Ready => {
                let is_open = self.open.iter().any(|open| open.message == index);
                let is_new = view.was_open && !is_open;
                let begins = is_new.then_some("It starts from the beginning");
                let ready = view.entry.is_some().then_some("Ready-made");
                let shared = view.share.as_ref().and_then(Share::note);
                let notes = [ready, message.writer.as_deref(), begins, shared.as_deref()];
                let notes: Vec<&str> = notes.into_iter().flatten().collect();
                Card {
                    title: title("View"),
                    note: notes.join(". "),
                    buttons: [
                        Some((Action::OpenView(index), "Open")),
                        self.share_button(index),
                        instead,
                    ]
                    .into_iter()
                    .flatten()
                    .collect(),
                }
            }
            State::Missing => {
                let can_build = self.can_build_anyway(index);
                let build = can_build.then_some((Action::BuildAnyway, "Build it anyway"));
                let models = (Action::OpenModels, "Models");
                let models = can_build.then_some(models);
                Card {
                    title: "No ready-made view".into(),
                    note: self.missing(view).into(),
                    buttons: [build, models, instead].into_iter().flatten().collect(),
                }
            }
            State::Failed(reason) => {
                let is_last = self.last_view().is_some_and(|(last, ..)| last == index);
                let can_try = is_last && self.can_try_again(message);
                let again = can_try.then_some((Action::TryAgain, "Try again"));
                Card {
                    title: title("No view yet"),
                    note: reason.into(),
                    buttons: again.into_iter().chain(instead).collect(),
                }
            }
        })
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
    fn is_changing(&self, message: usize) -> bool {
        self.last_view()
            .is_some_and(|(_, _, view)| view.of == Some(message) && view.state == State::Building)
    }

    /// What the user should know above the field for changes.
    fn news(&self, message: usize) -> Option<(String, u32, Option<Offer>)> {
        let last = self
            .last_view()
            .filter(|(.., view)| view.of == Some(message));
        let (status, is_warning) = self.status();
        match last.map(|(index, answer, view)| (index, answer, view, view.state)) {
            Some((_, answer, view, State::Building)) => {
                let progress = self.progress(answer, view);
                Some((format!("Building the new view. {progress}."), MUTED, None))
            }
            Some((index, _, view, State::Missing)) => {
                let can_build = self.can_build_anyway(index);
                let button = can_build.then_some((Action::BuildAnyway, "Build it anyway"));
                Some((self.missing(view).into(), MUTED, button))
            }
            Some((_, answer, _, State::Failed(reason))) => {
                let can_try = self.can_try_again(answer);
                let button = can_try.then_some((Action::TryAgain, "Try again"));
                Some((reason.into(), AMBER, button))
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

/// Whether the model fills in a ready-made view and does not build one.
fn is_choice(text: &str) -> bool {
    let start = text.trim_start_matches(|letter: char| !letter.is_alphabetic());
    start.starts_with("view\"")
}

/// Returns the height.
pub(crate) fn draw_card(scene: &mut Scene, at: At, card: &Card) -> i32 {
    let width = at.width.min(CARD);
    scene.card(At { width, ..at }, &card.title, |scene, at| {
        let mut flow = Flow::new(at);
        flow.add(|at| scene.note(at, &card.note));
        let button = |&(action, label)| Button::new(Some(action), label, Look::Outlined);
        let buttons: Vec<_> = card.buttons.iter().map(button).collect();
        if !buttons.is_empty() {
            flow.add(|at| scene.buttons(at, &buttons));
        }
        flow.height()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        Effect, Model,
        tests::{click, done, is_shown, press, ready, say, started, text, write},
    };
    use evolos_elements::paint::{Item, Shape};
    use evolos_protocol::{ModelEvent, TimeEvent, TimeSource, WindowEvent};
    use evolos_setup::{Action as Change, Section};

    const VIEW: &str = r#"{"title":"Thing","values":{"a":1},"content":[{"text":"= {a}"},{"button":"B","do":"a += 1"}]}"#;
    const COUNTS: &str = r#"{"title":"Seconds","values":{"a":0},"content":[{"text":"= {a}"},{"button":"B","do":"a = 0"}],"every second":"a += 1"}"#;
    const EVERY_ELEMENT: &str = include_str!("../../made/examples/every-element.json");
    const WISH: &str = "i need a flibber";

    fn texts(app: &mut App) -> Vec<String> {
        let shown = app.view().into_iter().filter_map(|item| match item.shape {
            Shape::Text { text, .. } => Some(text),
            _ => None,
        });
        shown.collect()
    }

    fn shows(app: &mut App, text: &str) -> bool {
        texts(app).join(" ").contains(text)
    }

    /// The model answers the last question with this.
    fn answer(app: &mut App, description: &str, end: End) {
        app.model(text(0, description));
        app.model(done(0, end, 90));
        app.view();
    }

    fn with_view(description: &str) -> App {
        let mut app = started();
        write(&mut app, WISH);
        press(&mut app, keys::ENTER);
        answer(&mut app, description, End::Finished);
        app.take_effects();
        app
    }

    fn change(app: &mut App, text: &str) {
        click(app, Action::WriteChange);
        write(app, text);
        press(app, keys::ENTER);
    }

    fn view(chat: u32) -> Effect {
        Effect::Model(ModelRequest::View { chat })
    }

    /// Without the ready-made views, which have their own tests.
    fn asked(app: &mut App) -> Vec<Effect> {
        let mut effects = app.take_effects();
        effects.retain(|effect| !matches!(effect, Effect::Model(ModelRequest::Form { .. })));
        effects
    }

    #[test]
    fn a_wish_grows_into_a_view_and_opens() {
        let mut app = started();
        write(&mut app, WISH);
        press(&mut app, keys::ENTER);
        assert_eq!(asked(&mut app), [view(0), say(0, WISH)]);
        assert!(shows(&mut app, "Building. Reading your message."));
        assert!(is_shown(&mut app, Action::Stop));
        for letter in VIEW.chars() {
            app.model(text(0, &letter.to_string()));
            let shown = texts(&mut app);
            assert!(
                !shown.iter().any(|text| text.contains(['{', '"', ':'])),
                "{shown:?}"
            );
        }
        assert!(shows(&mut app, "Thing") && shows(&mut app, "Building. 2 parts so far."));
        app.model(done(0, End::Finished, 90));
        assert_eq!(app.view, View::Made(1));
        assert!(shows(&mut app, "A view you asked for") && shows(&mut app, "= 1"));
        assert!(is_shown(&mut app, Action::ToggleCells), "the header stays");

        press(&mut app, keys::ENTER);
        assert!(shows(&mut app, "= 2"));
        press(&mut app, keys::ESCAPE);
        assert_eq!(app.view, View::Chat);
        assert!(shows(&mut app, "Thing") && !shows(&mut app, "beginning"));
        click(&mut app, Action::OpenView(1));
        assert!(shows(&mut app, "= 2"), "it keeps its values");
        click(&mut app, Action::BackToChat);
        write(&mut app, "hello");
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [say(0, "hello")]);
        assert!(app.messages[3].view.is_none());
    }

    #[test]
    fn a_button_turns_the_next_message_into_a_wish() {
        let mut app = started();
        click(&mut app, Action::Build);
        assert!(shows(&mut app, "What do you need?"));
        press(&mut app, keys::ESCAPE);
        assert!(shows(&mut app, "Write a message"));
        click(&mut app, Action::Build);
        click(&mut app, Action::Build);
        assert!(!app.builds);
        click(&mut app, Action::Build);
        write(&mut app, "network");
        press(&mut app, keys::ENTER);
        assert_eq!(asked(&mut app), [view(0), say(0, "network")]);
        assert!(!app.builds, "only for one message");
        write(&mut app, "next");
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), []);
        app.model(ModelEvent::Unavailable("it is gone".into()));
        assert!(!is_shown(&mut app, Action::Build));
    }

    #[test]
    fn a_view_waits_for_a_user_who_does_something_else() {
        type Other = fn(&mut App);
        let others: [(Other, View); 4] = [
            (|app| write(app, "next"), View::Chat),
            (|app| app.act(Action::Power), View::Chat),
            (|app| app.act(Action::ToggleCells), View::Chat),
            (|app| app.act(Action::Open(Section::Zone)), View::Setup),
        ];
        for (other, view) in others {
            let mut app = started();
            app.ask_view(WISH.into(), None, false);
            other(&mut app);
            answer(&mut app, VIEW, End::Finished);
            assert_eq!(app.view, view);
            app.act(Action::OpenView(1));
            assert!(shows(&mut app, "= 1"));
        }
    }

    #[test]
    fn setup_leads_back_to_the_open_view() {
        let mut app = with_view(VIEW);
        click(&mut app, Action::Open(Section::Keyboard));
        assert_eq!(app.view, View::Setup);
        app.change(Change::Close);
        assert_eq!(app.view, View::Made(1));
        app.view();
        press(&mut app, keys::ENTER);
        assert!(shows(&mut app, "= 2"));
    }

    #[test]
    fn a_failed_view_can_be_tried_again() {
        let half = &VIEW[..60];
        for (description, end, reason) in [
            (
                "no",
                End::Finished,
                "The model did not write a complete view.",
            ),
            (
                r#"{"title":"T","plan":".","values":{},"computed":{},"content":[{"big":""}]}"#,
                End::Finished,
                "The model ended before the view had content.",
            ),
            (half, End::Stopped, "Stopped before the view was complete."),
            (half, End::TooLong, "The view became too long."),
        ] {
            let mut app = started();
            app.ask_view(WISH.into(), None, false);
            answer(&mut app, description, end);
            assert_eq!(app.view, View::Chat);
            assert!(!shows(&mut app, "{") && shows(&mut app, reason));
            app.take_effects();
            click(&mut app, Action::TryAgain);
            assert_eq!(asked(&mut app), [view(0), say(0, WISH)]);
            assert_eq!(app.messages.len(), 2);
            answer(&mut app, VIEW, End::Finished);
            assert_eq!(app.view, View::Made(1));
        }
        let mut app = started();
        app.ask_view(WISH.into(), None, false);
        answer(&mut app, "", End::Full);
        assert!(shows(&mut app, "no room") && !is_shown(&mut app, Action::TryAgain));
        app.model(ModelEvent::Loading(3));
        assert!(!is_shown(&mut app, Action::TryAgain));
    }

    #[test]
    fn a_view_without_room_leaves_room_for_questions() {
        let mut app = started();
        app.ask_view(WISH.into(), None, false);
        answer(&mut app, "", End::Full);
        assert!(!app.status().1 && !app.is_full());
        app.take_effects();
        write(&mut app, "hello");
        press(&mut app, keys::ENTER);
        assert_eq!(app.take_effects(), [say(0, "hello")]);
        answer(&mut app, "", End::Full);
        assert!(app.is_full(), "this was a question");
    }

    fn asked_in_words() -> [Effect; 3] {
        let text = "Answer in words. I do not want a tool.
My question: "
            .into();
        let facts = Effect::Model(ModelRequest::Facts { chat: 0, text });
        let words = Effect::Model(ModelRequest::Words { chat: 0 });
        [words, facts, say(0, WISH)]
    }

    #[test]
    fn a_wish_can_become_a_question_while_the_view_is_built() {
        for (description, end, stays) in [
            ("", End::Stopped, false),
            (&VIEW[..40], End::Stopped, false),
            // The model was faster than the button.
            (VIEW, End::Finished, true),
        ] {
            let mut app = started();
            app.ask_view(WISH.into(), None, false);
            app.take_effects();
            click(&mut app, Action::AnswerInstead);
            let stop = Effect::Model(ModelRequest::Stop);
            assert_eq!(app.take_effects(), [stop]);
            assert!(!is_shown(&mut app, Action::AnswerInstead));
            assert!(shows(&mut app, "Stopping. The answer comes next."));
            answer(&mut app, description, end);
            assert_eq!(app.take_effects(), asked_in_words());
            assert_eq!(app.view, View::Chat);
            assert_eq!(app.messages.len(), if stays { 4 } else { 2 });
            assert!(app.is_answering() && app.messages.last().unwrap().view.is_none());
            answer(&mut app, "Hi", End::Finished);
            assert!(shows(&mut app, "Hi") && app.take_effects().is_empty());
        }
        let mut app = started();
        app.ask_view(WISH.into(), None, false);
        click(&mut app, Action::AnswerInstead);
        app.model(ModelEvent::Loading(3));
        assert!(!is_shown(&mut app, Action::AnswerInstead));
        app.model(ready(0));
        app.take_effects();
        click(&mut app, Action::AnswerInstead);
        assert_eq!(app.take_effects(), asked_in_words());
    }

    #[test]
    fn a_wish_can_become_a_question_afterwards() {
        for end in [End::Stopped, End::Finished, End::Full, End::TooLong] {
            let mut app = started();
            app.ask_view(WISH.into(), None, false);
            answer(&mut app, "", end);
            app.take_effects();
            click(&mut app, Action::AnswerInstead);
            assert_eq!(app.take_effects(), asked_in_words());
            assert_eq!(app.messages.len(), 2);
            assert!(app.messages[1].view.is_none());
        }
        let mut app = with_view(VIEW);
        press(&mut app, keys::ESCAPE);
        click(&mut app, Action::AnswerInstead);
        assert_eq!(app.take_effects(), asked_in_words());
        assert!(app.messages.len() == 4 && is_shown(&mut app, Action::OpenView(1)));
        assert!(!is_shown(&mut app, Action::AnswerInstead));
        app.act(Action::AnswerInstead);
        assert_eq!(app.take_effects(), []);

        let mut app = with_view(VIEW);
        change(&mut app, "more");
        app.act(Action::BackToChat);
        assert!(!is_shown(&mut app, Action::AnswerInstead), "it is a change");
        app.model(done(0, End::Stopped, 90));
        assert!(!is_shown(&mut app, Action::AnswerInstead));
    }

    #[test]
    fn a_change_leaves_the_old_view_until_the_new_one_is_ready() {
        let mut app = with_view(VIEW);
        press(&mut app, keys::ENTER);
        change(&mut app, "more");
        let effects = app.take_effects();
        assert_eq!(
            (&effects[0], &effects[2..]),
            (&view(0), &[say(0, "more")][..])
        );
        let Effect::Model(ModelRequest::Facts { text: facts, .. }) = &effects[1] else {
            panic!("{effects:?}");
        };
        assert!(facts.contains(VIEW));
        app.model(text(0, "{\"title\": \"Oth"));
        assert!(shows(&mut app, "Building the new view."));
        press(&mut app, keys::ESCAPE);
        app.act(Action::OpenView(1));
        app.view();
        press(&mut app, keys::ENTER);
        assert!(shows(&mut app, "= 3"), "the old view can be used");
        click(&mut app, Action::Stop);
        app.model(done(0, End::Stopped, 90));
        assert_eq!(app.view, View::Made(1));
        assert!(shows(&mut app, "Stopped before the view was complete."));

        click(&mut app, Action::TryAgain);
        assert_eq!(app.messages.len(), 4);
        answer(&mut app, &VIEW.replace("Thing", "Other"), End::Finished);
        assert_eq!(app.view, View::Made(3));
        assert!(shows(&mut app, "Other") && shows(&mut app, "= 1"));
        app.act(Action::OpenView(1));
        assert!(shows(&mut app, "Thing") && shows(&mut app, "= 3"));

        change(&mut app, "again");
        click(&mut app, Action::WriteChange);
        write(&mut app, "and");
        answer(&mut app, VIEW, End::Finished);
        assert_eq!(app.view, View::Made(1), "the user writes something");
        click(&mut app, Action::OpenView(5));
        assert_eq!(app.view, View::Made(5));
    }

    #[test]
    fn a_change_starts_from_the_tidied_view() {
        let useless = r#"{"button":"Useless","do":"b = 1"},{"text":"= {a}"}"#;
        let untidy = VIEW.replace(r#"{"text":"= {a}"}"#, useless);
        let untidy = untidy.replace(r#""a":1"#, r#""a":1,"b":0"#);
        let mut app = with_view(&untidy);
        assert!(shows(&mut app, "= 1") && !shows(&mut app, "Useless"));
        assert_eq!(app.messages[1].text, tidy(&untidy).unwrap());
        change(&mut app, "more");
        let is_untidy = |effect: &Effect| format!("{effect:?}").contains("Useless");
        assert!(!app.take_effects().iter().any(is_untidy));

        let mut again = App::new();
        again.model_connected();
        for (user, text) in [(true, WISH), (false, &untidy)] {
            again.model(ModelEvent::History {
                user,
                text: text.into(),
                last: true,
                end: End::Finished,
                view: !user,
            });
        }
        assert_eq!(again.messages[1].text, app.messages[1].text);
    }

    #[test]
    fn only_the_last_views_keep_their_values() {
        let mut app = started();
        for _ in 0..=MOST_OPEN {
            app.ask_view(WISH.into(), None, false);
            answer(&mut app, VIEW, End::Finished);
            press(&mut app, keys::ENTER);
            app.act(Action::BackToChat);
        }
        assert_eq!(app.open.len(), MOST_OPEN);
        app.act(Action::OpenView(3));
        assert!(shows(&mut app, "= 2"));
        app.act(Action::BackToChat);
        let card = app.card(1).unwrap();
        assert_eq!(card.note, "It starts from the beginning");
        app.act(Action::OpenView(1));
        assert!(shows(&mut app, "= 1"));
        app.act(Action::ForgetChat);
        assert!(app.open.is_empty() && app.view == View::Chat);
        app.act(Action::OpenView(1));
        app.view();
    }

    #[test]
    fn a_new_program_shows_views_and_no_descriptions() {
        let mut app = App::new();
        let (width, height) = (800, 600);
        app.window(WindowEvent::Surface { width, height });
        app.model_connected();
        let fenced = format!("```json\n{VIEW}\n```");
        for (text, last, end, view) in [
            (WISH, true, End::Finished, false),
            (&VIEW[..1], false, End::Finished, true),
            (&VIEW[1..], true, End::Finished, true),
            (&VIEW[..70], true, End::Interrupted, true),
            (&fenced, true, End::Finished, true),
            ("Text", true, End::Finished, false),
            ("", true, End::Stopped, true),
        ] {
            app.model(ModelEvent::History {
                user: text == WISH,
                text: text.into(),
                last,
                end,
                view,
            });
        }
        app.model(ready(0));
        assert!(!shows(&mut app, "{") && shows(&mut app, "Interrupted before"));
        assert!(shows(&mut app, "Stopped before") && shows(&mut app, "Text"));
        assert_eq!(app.view, View::Chat, "nothing opens by itself");
        app.act(Action::OpenView(1));
        assert!(shows(&mut app, "= 1"));
        app.act(Action::OpenView(3));
        assert!(shows(&mut app, "= 1") && shows(&mut app, "Thing"));
    }

    #[test]
    fn an_answer_that_only_looks_like_a_view_stays_text() {
        for answer in [r#"{"title": "A", "year": 1999}"#, r#"{"title": "#, VIEW] {
            let mut app = App::new();
            let (width, height) = (800, 600);
            app.window(WindowEvent::Surface { width, height });
            app.model_connected();
            for (user, text) in [(true, "write some json"), (false, answer)] {
                app.model(ModelEvent::History {
                    user,
                    text: text.into(),
                    last: true,
                    end: End::Finished,
                    view: false,
                });
            }
            app.model(ready(0));
            assert_eq!(app.messages[1].text, answer);
            assert!(app.messages[1].view.is_none() && shows(&mut app, "{"));
        }
    }

    #[test]
    fn a_view_counts_seconds_with_and_without_a_known_time() {
        let mut app = with_view(COUNTS);
        assert_eq!(app.rest(), Some(Duration::from_secs(1)));
        for milliseconds in [1000, 2000, 2400] {
            app.tick(Duration::from_millis(milliseconds));
        }
        assert!(shows(&mut app, "= 2"));
        assert_eq!(app.rest(), Some(Duration::from_millis(600)));
        app.act(Action::BackToChat);
        app.tick(Duration::from_secs(3));
        app.act(Action::OpenView(1));
        assert!(
            shows(&mut app, "= 3"),
            "it counts while the user is elsewhere"
        );

        let (started, source) = (1_798_124_670_000, TimeSource::Network);
        app.setup.clock.event(TimeEvent::Time { started, source });
        for seconds in 4..=6 {
            app.tick(Duration::from_secs(seconds));
        }
        let count = |app: &mut App| {
            let texts = texts(app);
            texts
                .iter()
                .find_map(|text| text.strip_prefix("= ")?.parse::<u32>().ok())
        };
        assert!(count(&mut app).is_some_and(|count| (4..=6).contains(&count)));
        assert_eq!(with_view(VIEW).rest(), None, "nothing would change");
    }

    #[test]
    fn the_tab_key_reaches_everything_and_comes_back() {
        let mut app = with_view(EVERY_ELEMENT);
        let has_focus = |app: &App| app.open.last().unwrap().screen.has_focus();
        assert!(has_focus(&app));
        let mut around = Vec::new();
        for _ in 0..100 {
            press(&mut app, keys::TAB);
            around.extend(app.focus);
            assert!(
                app.focus.is_none() || !has_focus(&app),
                "one place at a time"
            );
        }
        let stops: Vec<Action> = app.stops.iter().map(|stop| stop.action).collect();
        assert!(stops.contains(&Action::WriteChange) && stops.contains(&Action::BackToChat));
        assert_eq!(around[..stops.len()], stops);
        press(&mut app, keys::ESCAPE);
        app.act(Action::OpenView(1));
        app.view();
        let back = Key {
            usage: keys::TAB,
            shift: true,
            ..Key::default()
        };
        app.window(WindowEvent::Key(back));
        app.view();
        assert_eq!(app.focus, stops.last().copied());
    }

    #[test]
    fn any_input_and_any_size_are_survived() {
        let mut app = with_view(EVERY_ELEMENT);
        let mut seed = 7u32;
        for round in 0..4000u32 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, d] = seed.to_be_bytes().map(u32::from);
            match a % 9 {
                0..=2 => app.window(WindowEvent::Pointer {
                    x: b * 5,
                    y: c * 3,
                    pressed: d % 2 == 0,
                }),
                3 => app.window(WindowEvent::Wheel(b as i32 - 128)),
                4 if round % 9 == 0 => app.window(WindowEvent::Surface {
                    width: [0, 1, 320, 800, 1920][b as usize % 5],
                    height: [0, 1, 200, 600, 1080][c as usize % 5],
                }),
                5 => app.tick(Duration::from_millis(u64::from(round) * 300)),
                6 if app.is_answering() => {
                    let end = [End::Finished, End::Stopped][b as usize % 2];
                    let description = [VIEW, "{\"title\"", COUNTS][c as usize % 3];
                    app.model(text(app.chat, description));
                    app.model(done(app.chat, end, 90));
                }
                6 if app.model == Model::Clearing => app.model(ready(app.chat)),
                6 => app.act(Action::OpenView(b as usize % 8)),
                7 => app.act(Action::AnswerInstead),
                _ => press(&mut app, (d % 0x54) as u8),
            }
            app.view();
            app.take_effects();
        }
    }

    #[test]
    fn a_made_view_never_draws_over_the_header() {
        for (width, height) in [(1920, 1080), (800, 600), (320, 200), (200, 100)] {
            let mut app = with_view(EVERY_ELEMENT);
            app.window(WindowEvent::Surface { width, height });
            let is_above = |item: &Item| item.visible.y < HEADER;
            for _ in 0..40 {
                let items = app.view();
                let above = items.iter().filter(|item| is_above(item)).count();
                app.window(WindowEvent::Wheel(-3));
                let items = app.view();
                assert_eq!(items.iter().filter(|item| is_above(item)).count(), above);
                app.on_screen(|screen, _| screen.step(true));
            }
        }
    }
}
