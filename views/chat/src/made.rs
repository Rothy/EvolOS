//! Views that the model makes: the wish, and the time until they are complete.

mod card;
mod open;
#[cfg(test)]
mod tests;

use alloc::{string::String, vec, vec::Vec};
use evolos_protocol::{End, ModelRequest, parts};
use evolos_views::{
    Begun, Choice, Filled, Offers, about_open_view, begin_with, begun, check, offers::OPEN, tidy,
};

use crate::{
    app::{Action, App, Author, Message, View},
    share::Share,
};

pub(crate) use card::draw_card;
pub(crate) use open::Open;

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

/// What a button does, and its name.
type Offer = (Action, &'static str);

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
            View::Setup => false,
            View::Made(message) => {
                let current = self.open.last();
                view.of == Some(message) && current.is_none_or(|open| open.change.is_blank())
            }
        };
        if waits && self.editor.is_blank() && self.question.is_none() && self.shown.is_none() {
            self.open_view(self.messages.len() - 1);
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
}
