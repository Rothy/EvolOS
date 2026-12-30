//! Views that the model makes: the wish, and the time until they are complete.

mod card;
mod cell;
mod draft;
mod frame;
mod notice;
mod open;
mod origin;
#[cfg(test)]
mod tests;

use alloc::{
    string::{String, ToString},
    vec,
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{End, Format, ModelRequest, parts};
use evolos_views::{Choice, Filled, Offers, begin_with, check, offers::OPEN, tidy};

use crate::{
    app::{Action, App, Author, Message, Model, View},
    share::Share,
};

pub(crate) use card::draw_card;
pub(crate) use evolos_made::is_in_parts;
pub(crate) use notice::Notice;
pub(crate) use open::Open;
pub use origin::Origin;
pub(crate) use origin::symbol;

use draft::Draft;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Building,
    Ready,
    /// The model had to choose, and nothing fits.
    Missing,
    /// Why there is no view, in a sentence for the user.
    Failed(String),
}

/// What is known about the view in a message.
pub(crate) struct Built {
    state: State,
    draft: Draft,
    /// When the user asked for it, on the steady clock.
    since: Duration,
    /// The view that this one changes.
    of: Option<Origin>,
    /// The user had it open, and it may have had other values.
    was_open: bool,
    /// Its number in the menu, as soon as it was open.
    kept: Option<u32>,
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

/// What a button does, and its name.
type Offer = (Action, &'static str);

impl Built {
    fn new(of: Option<Origin>) -> Self {
        Built {
            state: State::Building,
            draft: Draft::new(),
            since: Duration::ZERO,
            of,
            was_open: false,
            kept: None,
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
        match self.draft.title.trim() {
            "" => instead.into(),
            title => title.into(),
        }
    }

    pub fn read(&mut self, text: &str) {
        self.draft.read(text);
    }

    /// The answer is complete, from before this program was started again.
    pub fn recall(&mut self, text: &str) {
        if self.draft.is_in_parts() {
            self.draft.recall(text);
        }
    }
}

impl App {
    /// Large models build the view, small ones choose a ready-made one, unless
    /// `is_free`.
    pub(crate) fn ask_view(&mut self, wish: String, of: Option<Origin>, is_free: bool) {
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
        if let Some((open, _)) = of.and_then(|of| self.source(of)) {
            let open = open.to_string();
            for text in parts(&open) {
                let text = text.into();
                self.ask_model(ModelRequest::Open { chat, text });
            }
        }
        self.asked.clear();
        self.tell(wish);
        if of.is_none() {
            self.show_conversation();
        }
        let since = self.now;
        if let Some(answer) = self.messages.last_mut() {
            let offers = offers.into_iter().flat_map(|offers| offers.views);
            answer.view = Some(Built {
                offered: offers.map(|offer| offer.id).collect(),
                is_free,
                since,
                ..Built::new(of)
            });
        }
    }

    /// The seconds that building takes are counted.
    pub(crate) fn rest_of_building(&self) -> Option<Duration> {
        let (.., view) = self.last_view()?;
        let passed = self.now.saturating_sub(view.since);
        let part = Duration::from_nanos(passed.subsec_nanos().into());
        (view.state == State::Building).then(|| Duration::from_secs(1) - part)
    }

    /// The last question was a wish for a tool, and the model understood that.
    pub(crate) fn make_tool(&mut self) {
        let wish = core::mem::take(&mut self.asked);
        let question = self.messages.len().saturating_sub(2);
        self.messages.truncate(question);
        self.ask_view(wish, None, false);
    }

    /// The next version of a ready-made view begins with what the user did.
    fn keep_values(&mut self, origin: Origin) {
        let open = self.open.iter().find(|open| open.origin == origin);
        let (Some(open), Some((text, Some(_)))) = (open, self.source(origin)) else {
            return;
        };
        let text = begin_with(text, &cell::values(&open.content));
        match origin {
            Origin::Message(message) => self.messages[message].text = text,
            Origin::Kept(id) => self.kept.set_text(id, text),
            Origin::Camera | Origin::Remote(_) => {}
        }
    }

    /// What a small model may choose from, unless the wish is for a view that
    /// was built.
    fn offers(&mut self, wish: &str, of: Option<Origin>) -> Option<Offers> {
        let views = if let Some(of) = of {
            let (text, entry) = self.source(of)?;
            let (text, entry) = (text.to_string(), entry?.to_string());
            let ready = self.shelf.catalog().get(&entry)?;
            let mut offer = ready.with(&text).offer();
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
        if found
            .iter()
            .any(|ready| !offered.iter().any(|id| id == ready.id()))
        {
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
        let origin = match last.view.as_ref()?.of {
            Some(of) => of,
            None => Origin::Message(before.iter().rposition(|message| {
                let view = message.view.as_ref();
                view.is_some_and(|view| view.entry.is_some())
            })?),
        };
        let (text, entry) = self.source(origin)?;
        let (text, entry) = (text.to_string(), entry?.to_string());
        let ready = self.shelf.catalog().get(&entry)?;
        Some((ready.with(&text).filled(choice), entry))
    }

    /// The model begins its description, or begins again.
    pub(crate) fn begin_view(&mut self, format: Format) {
        let last = self.messages.last().and_then(|last| last.view.as_ref());
        let open = last.and_then(|view| self.source(view.of?));
        let open = open.map(|(text, _)| text.to_string());
        if let Some(answer) = self.messages.last_mut()
            && let Some(view) = &mut answer.view
        {
            view.draft.begin(format, open.as_deref());
            answer.text.clear();
        }
    }

    pub(crate) fn thinks_about_view(&mut self) {
        let last = self.messages.last_mut();
        if let Some(view) = last.and_then(|last| last.view.as_mut()) {
            view.draft.is_thinking = true;
        }
    }

    /// Tries the view that is complete now. Returns whether the model corrects
    /// it first.
    pub(crate) fn corrects_view(&mut self) -> bool {
        let Some(answer) = self.messages.last_mut() else {
            return false;
        };
        let Some(view) = answer.view.as_mut().filter(|it| it.draft.is_in_parts()) else {
            return false;
        };
        view.draft.finish(&mut answer.text, &self.at_work);
        if view.draft.problems.is_empty() || view.answers_instead {
            return false;
        }
        let problems = evolos_view_parts::repair(&view.draft.problems);
        view.draft.begin(Format::Repair, None);
        answer.text.clear();
        self.model = Model::Reading { done: 0, total: 0 };
        let mut rest = parts(&problems).peekable();
        while let Some(text) = rest.next() {
            let request = ModelRequest::Repair {
                chat: self.chat,
                text: text.into(),
                last: rest.peek().is_none(),
            };
            self.ask_model(request);
        }
        true
    }

    /// The last answer is over.
    pub(crate) fn end_view(&mut self, end: End) {
        let is_in_parts = |view: &Built| view.draft.is_in_parts();
        let last = self.messages.last();
        let last = last.filter(|last| last.view.as_ref().is_some_and(|view| !is_in_parts(view)));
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
            view.draft.choose(&answer.text);
            view.adjusted = filled.adjusted;
            view.entry = Some(entry);
            view.share = None;
        } else if let Some(Choice { view: id, .. }) = choice {
            view.state = match id {
                None => State::Missing,
                Some(_) => State::Failed("This ready-made view is not here any more.".into()),
            };
            return;
        } else if !is_in_parts(view)
            && let Some(tidied) = tidy(&answer.text)
        {
            answer.text = tidied;
        }
        let checked = if is_in_parts(view) {
            let is_good = end == End::Finished && view.draft.problems.is_empty();
            is_good.then_some(()).ok_or_else(|| view.draft.failure())
        } else {
            match check(&answer.text) {
                Ok(description) if !description.is_blank() => {
                    view.draft.title = description.title;
                    Ok(())
                }
                Ok(_) => Err("The model ended before the view had content.".into()),
                Err(refused) => Err(refused.user.into()),
            }
        };
        let reason = match (checked, end) {
            (Ok(()), _) => None,
            (Err(reason), End::Finished) => Some(reason),
            (_, End::Unable) => Some(view.draft.failure()),
            (_, End::Stopped) => Some("Stopped before the view was complete.".into()),
            (_, End::Interrupted) => Some("Interrupted before the view was complete.".into()),
            (_, End::TooLong) => Some("The view became too long.".into()),
            (_, End::Full) => Some("This chat has no room for the view. Start a new one.".into()),
        };
        view.state = reason.map_or(State::Ready, State::Failed);
        // The next version takes its place.
        let old = match view.of {
            Some(Origin::Message(old)) if view.state == State::Ready => self.messages.get_mut(old),
            _ => None,
        };
        let old = old.and_then(|old| old.view.as_mut());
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
            is_new && view.was_open && !self.is_changing(Origin::Message(message))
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
            View::Setup
            | View::Devices
            | View::Automation
            | View::Tasks
            | View::Music
            | View::Workshop
            | View::Analysis => false,
            View::Made(origin) => view.of == Some(origin),
        };
        if waits && self.editor.is_blank() && self.question.is_none() && self.shown.is_none() {
            let was_writing = self.has_line() && self.focus == self.field();
            self.open_view(self.messages.len() - 1);
            if was_writing && self.line.is_open {
                self.leave_focus();
                self.focus = self.field();
            }
        }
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
        let last = self
            .last_view()
            .map(|(index, _, view)| (index, view.state.clone()));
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
}
