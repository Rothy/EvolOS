//! The language models that can run on this PC, and what to say about them.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{LibraryEvent, LibraryProblem, MAX_OFFERS, ModelOffer, ModelState};

use crate::size;

#[derive(Default)]
pub struct Library {
    offers: Vec<ModelOffer>,
    /// The list that is arriving, and how long it will be.
    next: Option<(usize, Vec<ModelOffer>)>,
    /// Free bytes on the stick.
    room: Option<u64>,
}

impl Library {
    pub fn offers(&self) -> &[ModelOffer] {
        &self.offers
    }

    pub fn event(&mut self, event: LibraryEvent) {
        match event {
            LibraryEvent::List { count, .. } => {
                self.next = Some((usize::from(count).min(MAX_OFFERS), Vec::new()));
            }
            LibraryEvent::Offer(offer) => {
                if let Some((_, offers)) = &mut self.next
                    && offers.iter().all(|other| other.id != offer.id)
                {
                    offers.push(offer);
                }
            }
            LibraryEvent::State { id, state } => {
                let next = self.next.iter_mut().flat_map(|(_, offers)| offers);
                for offer in self.offers.iter_mut().chain(next) {
                    if offer.id == id {
                        offer.state = state;
                    }
                }
            }
            LibraryEvent::Room(room) => self.room = Some(room),
        }
        if let Some((_, offers)) = self.next.take_if(|(count, offers)| offers.len() >= *count) {
            self.offers = offers;
        }
    }

    pub fn get(&self, id: &str) -> Option<&ModelOffer> {
        self.offers.iter().find(|offer| offer.id == id)
    }

    pub fn running(&self) -> Option<&ModelOffer> {
        let mut offers = self.offers.iter();
        offers.find(|offer| offer.state == ModelState::Running)
    }

    /// The one that came with EvolOS, if it can take over.
    pub fn included(&self) -> Option<(usize, &ModelOffer)> {
        let mut offers = self.offers.iter().enumerate();
        offers.find(|(_, offer)| offer.is_included && offer.state == ModelState::OnStick)
    }

    /// The one that takes over with the next start.
    pub fn next(&self) -> Option<&ModelOffer> {
        let mut offers = self.offers.iter();
        offers.find(|offer| offer.state == ModelState::Next)
    }

    /// Only one model is loaded at a time.
    pub fn is_loading(&self) -> bool {
        use ModelState::{Checking, Loading, Waiting};
        let is_loading = |state| matches!(state, Loading { .. } | Waiting { .. } | Checking);
        self.offers.iter().any(|offer| is_loading(offer.state))
    }

    pub fn has_room(&self, offer: &ModelOffer) -> bool {
        let old = match offer.state {
            ModelState::Outdated { bytes } => bytes,
            _ => 0,
        };
        self.room
            .is_none_or(|room| room.saturating_add(old) >= offer.bytes)
    }

    pub fn room(&self) -> Option<u64> {
        self.room
    }

    /// The largest model for which this PC has enough memory, if it is larger
    /// than the one that runs.
    pub fn recommended(&self, memory_mib: u32) -> Option<&ModelOffer> {
        let size = |offer: &&ModelOffer| (offer.memory_mib, offer.bytes);
        let running = self.running();
        let offers = self.offers.iter();
        offers
            .filter(|offer| offer.memory_mib <= memory_mib)
            .max_by_key(size)
            .filter(|offer| running.is_none_or(|running| size(offer) > size(&running)))
    }
}

/// Whether the file is on the stick although the model did not start.
pub fn is_unusable(state: ModelState) -> bool {
    use LibraryProblem::{Damaged, Memory};
    matches!(state, ModelState::Failed(Memory | Damaged))
}

/// What went wrong, and what a person can do.
pub fn explain(problem: LibraryProblem, offer: &ModelOffer) -> (&'static str, String) {
    let ModelOffer { source, bytes, .. } = offer;
    match problem {
        LibraryProblem::Unreachable => (
            "The connection broke",
            format!("{source} did not answer. Check the network, then try again."),
        ),
        LibraryProblem::Clock => (
            "The clock of this PC is wrong",
            format!(
                "So {source} cannot prove who it is. Set date and time in the firmware of this \
                 PC, then try again."
            ),
        ),
        LibraryProblem::Gone => (
            "The file is gone",
            format!("{source} no longer offers it. Choose another model."),
        ),
        LibraryProblem::WrongFile => (
            "This is not the right file",
            format!("{source} sent something else than the list names. EvolOS did not keep it."),
        ),
        LibraryProblem::NoRoom => (
            "The stick is full",
            format!(
                "This model needs {}. Remove another one or use a larger stick.",
                size(*bytes)
            ),
        ),
        LibraryProblem::Stick => (
            "The stick does not take the model",
            "It may be write protected or damaged. Restart this PC, then try again.".into(),
        ),
        LibraryProblem::Memory => (
            "It did not fit into the memory",
            "The model that came with EvolOS answers instead.".into(),
        ),
        LibraryProblem::Damaged => (
            "The stick does not give it back",
            "The model that came with EvolOS answers instead. Remove this one, then load it again."
                .into(),
        ),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use alloc::{string::ToString, vec};

    pub fn offer(id: &str, bytes: u64, memory_mib: u32, state: ModelState) -> ModelOffer {
        ModelOffer {
            id: id.into(),
            name: id.to_uppercase(),
            about: "Answers questions.".into(),
            license: "Apache-2.0".into(),
            source: "huggingface.co".into(),
            bytes,
            memory_mib,
            state,
            is_included: id == "usual",
        }
    }

    pub fn three() -> Vec<ModelOffer> {
        vec![
            offer("small", 400_000_000, 2048, ModelState::Offered),
            offer("usual", 1_100_000_000, 3072, ModelState::Running),
            offer("large", 2_500_000_000, 6144, ModelState::Offered),
        ]
    }

    pub fn events(offers: Vec<ModelOffer>) -> Vec<LibraryEvent> {
        let count = offers.len() as u8;
        let list = LibraryEvent::List {
            count,
            is_new: true,
        };
        let offers = offers.into_iter().map(LibraryEvent::Offer);
        [list].into_iter().chain(offers).collect()
    }

    fn with(offers: Vec<ModelOffer>) -> Library {
        let mut library = Library::default();
        events(offers)
            .into_iter()
            .for_each(|event| library.event(event));
        library
    }

    #[test]
    fn a_new_list_replaces_the_old_one_at_once() {
        let mut library = with(three());
        let mut news = events(vec![
            offer("usual", 1, 1, ModelState::Running),
            offer("new", 1, 1, ModelState::Offered),
        ])
        .into_iter();
        library.event(news.next().unwrap());
        library.event(news.next().unwrap());
        assert_eq!(library.offers().len(), 3, "until the new one is complete");
        let loading = ModelState::Loading { done: 1 };
        library.event(LibraryEvent::State {
            id: "usual".into(),
            state: loading,
        });
        library.event(news.next().unwrap());
        assert_eq!(library.offers().len(), 2);
        assert_eq!(library.get("usual").unwrap().state, loading);
        assert!(library.is_loading());
        library.event(LibraryEvent::List {
            count: 0,
            is_new: true,
        });
        assert!(library.offers().is_empty());
    }

    #[test]
    fn the_memory_decides_what_is_recommended() {
        let mut library = with(three());
        let name = |library: &Library, memory| {
            let offer = library.recommended(memory);
            offer.map(|offer| offer.id.to_string())
        };
        assert_eq!(name(&library, 16384).as_deref(), Some("large"));
        assert_eq!(name(&library, 6144).as_deref(), Some("large"));
        assert_eq!(name(&library, 6143), None, "the best one runs already");
        assert_eq!(name(&library, 2048), None, "a smaller one is no gain");
        assert_eq!(name(&library, 0), None);
        library.event(LibraryEvent::State {
            id: "usual".into(),
            state: ModelState::OnStick,
        });
        assert_eq!(name(&library, 2048).as_deref(), Some("small"));
        library.event(LibraryEvent::State {
            id: "large".into(),
            state: ModelState::Running,
        });
        assert_eq!(name(&library, 16384), None);
    }

    #[test]
    fn a_wrong_clock_is_not_blamed_on_the_network() {
        let model = offer("large", 1, 1, ModelState::Offered);
        let (title, text) = explain(LibraryProblem::Clock, &model);
        assert!(title.contains("clock") && text.contains("Set date and time"));
        assert!(!text.contains("network"));
    }

    #[test]
    fn nonsense_changes_nothing() {
        let mut library = Library::default();
        let stray = offer("stray", 1, 1, ModelState::Offered);
        library.event(LibraryEvent::Offer(stray.clone()));
        assert!(library.offers().is_empty(), "no list began");
        library.event(LibraryEvent::List {
            count: u8::MAX,
            is_new: false,
        });
        for number in 0..5000 {
            library.event(LibraryEvent::Offer(offer(
                &format!("m{}", number % 1000),
                u64::MAX,
                u32::MAX,
                ModelState::Loading { done: u64::MAX },
            )));
            library.event(LibraryEvent::Offer(stray.clone()));
        }
        assert_eq!(library.offers().len(), MAX_OFFERS);
        library.event(LibraryEvent::State {
            id: "unknown".into(),
            state: ModelState::Running,
        });
        assert_eq!(library.running(), None);
    }
}
