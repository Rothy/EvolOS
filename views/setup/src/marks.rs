//! What a click or Enter would do, and what it would be about. Somebody who operates
//! this computer from another one means only what stood there in their picture.
//! See docs/adr/0073-operate-another-evolos.md

use alloc::vec::Vec;
use core::fmt::Debug;
use evolos_actions::{Call, Change};
use evolos_elements::paint::Rect;
use evolos_protocol::{ModelOffer, ModelState, UpdateState};

use crate::{Action, Field, Setup, key_of, shown};

/// What an element does. Two are the same only if both numbers are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    does: u64,
    about: u64,
}

impl Mark {
    /// `about` is what the action alone does not say, such as the name behind a place in
    /// a list. It never depends on the time.
    pub fn new(action: &impl Debug, about: u64) -> Mark {
        Mark {
            does: key_of(action),
            about,
        }
    }

    /// Whether it is the same button, but for something else.
    pub fn is_about_another(self, other: Mark) -> bool {
        self.does == other.does && self.about != other.about
    }
}

/// A view that somebody can operate from another computer.
pub trait Marked {
    type Action: Copy + Debug;

    /// As in the last picture. The last one at a place counts.
    fn hits(&self) -> &[(Rect, Self::Action)];

    fn focus(&self) -> Option<Self::Action>;

    /// What the action means now, as a number. Each new action has to be thought about, so
    /// this names all of them.
    fn about(&self, action: Self::Action) -> u64;

    /// Whether a space would only write now, like every other letter.
    fn is_space_a_letter(&self) -> bool;

    fn mark(&self, action: Self::Action) -> Mark {
        Mark::new(&action, self.about(action))
    }

    fn marks(&self) -> Vec<(Rect, Mark)> {
        let hits = self.hits().iter();
        hits.map(|&(area, action)| (area, self.mark(action)))
            .collect()
    }

    fn focus_mark(&self) -> Option<Mark> {
        self.focus().map(|focus| self.mark(focus))
    }
}

impl Marked for Setup {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    fn about(&self, action: Action) -> u64 {
        let offers = self.library.offers();
        let about = match action {
            Action::Show(place)
            | Action::Load(place)
            | Action::Next(place)
            | Action::Remove(place) => key_of(&offers.get(place).map(|one| &one.id)),
            Action::Recommended => {
                let offer = self.library.recommended(self.computer.memory_mib);
                let is_there = |offer: &ModelOffer| offer.state == ModelState::OnStick;
                key_of(&offer.map(|offer| (&offer.id, is_there(offer))))
            }
            Action::UseModel(place) | Action::RemoveModel(place) => {
                key_of(&self.models.list().get(place))
            }
            Action::OpenCamera(place)
            | Action::Build(place)
            | Action::StartAgain(place)
            | Action::LookForDriver(place)
            | Action::LoadDriver(place) => key_of(&self.without_driver(place)),
            Action::Install(number) => key_of(&self.installable(number)),
            Action::Part(part) => key_of(&self.part_is_here(part)),
            Action::CopyKeys => key_of(&self.copyable()),
            Action::InstallUpdate => key_of(&match &self.updates.state {
                Some(UpdateState::Available { version, .. }) => version.as_str(),
                _ => "",
            }),
            Action::Run(Call::Set(id, Change::Flip)) => key_of(&self.now(id).ok().map(shown)),
            Action::ChooseWifi(place) => key_of(&self.wifi.name_at(place)),
            Action::JoinWifi | Action::LeaveWifi | Action::MakeKeys => key_of(&self.wifi.names()),
            Action::Write(Field::WifiPassword | Field::NewPassphrase) => key_of(&self.wifi.names()),
            // The place in the table of all zones never changes. The others say all.
            Action::Zone(_)
            | Action::Write(_)
            | Action::Open(_)
            | Action::Finish
            | Action::Close
            | Action::Run(_)
            | Action::AllZones
            | Action::CheckTime
            | Action::StopLoading
            | Action::UseThisPc
            | Action::FindOnComputer
            | Action::Unlock
            | Action::LookAgain
            | Action::CheckNetwork
            | Action::Share(..)
            | Action::Update(_)
            | Action::FindUpdate
            | Action::StopUpdate
            | Action::TrySound
            | Action::ShareDriver(_)
            | Action::RemoveDriver(_)
            | Action::LookForWifi
            | Action::Agree
            | Action::Cancel => 0,
        };
        key_of(&(about, self.question_key()))
    }

    fn is_space_a_letter(&self) -> bool {
        matches!(self.focus, None | Some(Action::Write(_)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Section,
        library::tests::{events, three},
        state::{Question, tests::Screen},
        wifi::tests::{nearby, with},
    };
    use alloc::format;
    use evolos_protocol::{LibraryEvent, WifiEvent, WifiNetwork};

    /// The same button at the same place, once the list is another one.
    #[test]
    fn a_place_in_a_list_means_what_stands_there() {
        let mut screen = Screen::full();
        screen.open(Section::Model);
        let places = [
            Action::Show(0),
            Action::Load(0),
            Action::Next(0),
            Action::Remove(0),
        ];
        let before = places.map(|action| screen.setup.mark(action));
        let again = places.map(|action| screen.setup.mark(action));
        assert_eq!(before, again, "nothing has changed");
        let mut offers = three();
        offers.reverse();
        for event in events(offers) {
            screen.setup.library(event);
        }
        for (action, old) in places.into_iter().zip(before) {
            let now = screen.setup.mark(action);
            assert!(old.is_about_another(now), "{action:?}");
        }
    }

    #[test]
    fn a_model_stays_the_same_while_it_loads() {
        let mut screen = Screen::full();
        let before = screen.setup.mark(Action::Show(0));
        let id = screen.setup.library.offers()[0].id.clone();
        let state = ModelState::Loading { done: 5 };
        screen.setup.library(LibraryEvent::State { id, state });
        assert_eq!(screen.setup.mark(Action::Show(0)), before);
    }

    #[test]
    fn a_wifi_at_the_same_place_can_be_another_one() {
        let mut screen = with(nearby());
        let mut heard = |networks: Vec<WifiNetwork>| {
            screen.setup.wifi(WifiEvent::Networks {
                networks,
                last: true,
            });
            screen.setup.mark(Action::ChooseWifi(0))
        };
        let first = heard(nearby());
        let mut louder = nearby();
        louder[0].signal = -30;
        assert_eq!(heard(louder), first, "the same network, and closer");
        let mut others = nearby();
        others.reverse();
        assert!(heard(others).is_about_another(first));
    }

    /// Enter there joins the network that is chosen at that moment.
    #[test]
    fn a_password_belongs_to_one_network() {
        let mut screen = with(nearby());
        let field = Action::Write(Field::WifiPassword);
        let mut chosen = |place| {
            screen.setup.act(Action::ChooseWifi(place));
            screen.setup.mark(field)
        };
        let first = chosen(0);
        assert!(chosen(1).is_about_another(first));
    }

    #[test]
    fn the_same_answer_belongs_to_one_question() {
        let mut setup = Setup::default();
        let mut last = setup.mark(Action::Agree);
        for question in [
            Question::Load("small".into()),
            Question::Load("large".into()),
            Question::OpenNetwork("Cafe".into()),
        ] {
            let name = format!("{question:?}");
            setup.question = Some(question);
            let now = setup.mark(Action::Agree);
            assert!(now.is_about_another(last), "{name}");
            last = now;
        }
    }

    #[test]
    fn what_is_drawn_has_a_mark_and_so_has_the_focus() {
        let mut screen = Screen::full();
        screen.open(Section::Updates);
        let marks = screen.setup.marks();
        assert!(!marks.is_empty());
        assert_eq!(marks.len(), screen.setup.hits.len());
        let focus = screen.setup.focus_mark();
        assert!(marks.iter().any(|(_, mark)| Some(*mark) == focus));
        assert!(!screen.setup.is_space_a_letter());
        screen.setup.focus = Some(Action::Write(Field::Zone));
        assert!(screen.setup.is_space_a_letter());
    }
}
