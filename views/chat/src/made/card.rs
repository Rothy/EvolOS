//! How a view appears in the conversation.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    flow::{At, Flow},
    scene::{Button, Look},
};
use evolos_protocol::Format;

use super::{Built, Offer, Origin, State};
use crate::{
    app::{Action, App, Message},
    share::Share,
    view::{Scene, waiting},
};

const CARD: i32 = 420;

/// How a view appears in the conversation.
pub(crate) struct Card {
    title: String,
    pub(super) note: String,
    buttons: Vec<Offer>,
}

impl App {
    /// What the model does right now. `object` follows the word for it.
    pub(super) fn progress(&self, message: &Message, view: &Built, object: &str) -> String {
        /// Before that, nobody wonders how long it takes.
        const LEAST_SECONDS: u64 = 5;
        let is_repair = view.draft.format == Format::Repair;
        let doing = if is_repair { "Correcting" } else { "Building" };
        let so_far = view.draft.so_far();
        let state = if view.draft.is_thinking && message.text.is_empty() {
            "Thinking".into()
        } else if !so_far.is_empty() {
            so_far
        } else if is_repair {
            String::new()
        } else if message.text.is_empty() {
            waiting(&self.model, self.setup.models.writer.as_ref())
        } else if is_choice(&message.text) {
            "Filling in a ready-made view".into()
        } else {
            "Planning how it works".into()
        };
        let seconds = self.now.saturating_sub(view.since).as_secs();
        let time = match seconds {
            0..LEAST_SECONDS => String::new(),
            LEAST_SECONDS..60 => format!("{seconds} seconds"),
            _ => format!("{}:{:02} minutes", seconds / 60, seconds % 60),
        };
        let mut text = format!("{doing}{object}.");
        for part in [state, time].iter().filter(|part| !part.is_empty()) {
            text += &format!(" {part}.");
        }
        text
    }

    /// What the user can do if nothing fits.
    pub(super) fn missing(&self, view: &Built) -> &'static str {
        if view.of.is_some() {
            "The fields of this view do not cover that. A larger model can rebuild it."
        } else if self.shelf.is_loading() {
            "Nothing here fits. Looking for newer views."
        } else {
            "There is no ready-made view for this yet. A larger model can build one."
        }
    }

    /// Whether the user can ask the same model to build what it did not find.
    pub(super) fn can_build_anyway(&self, index: usize) -> bool {
        let is_last = self.last_view().is_some_and(|(last, ..)| last == index);
        is_last && index > 0 && self.can_ask()
    }

    pub(crate) fn card(&self, index: usize) -> Option<Card> {
        let message = self.messages.get(index)?;
        let view = message.view.as_ref()?;
        let title = |instead| view.title(instead);
        let instead = (Action::AnswerInstead, "Answer instead");
        let instead = self.can_answer_instead(index).then_some(instead);
        Some(match &view.state {
            State::Building => Card {
                title: title("A new view"),
                note: if view.answers_instead {
                    "Stopping. The answer comes next.".into()
                } else {
                    self.progress(message, view, "")
                },
                buttons: instead.into_iter().collect(),
            },
            State::Ready => {
                let is_open = self
                    .open
                    .iter()
                    .any(|open| open.origin == Origin::Message(index));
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
                    note: reason.clone(),
                    buttons: again.into_iter().chain(instead).collect(),
                }
            }
        })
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
