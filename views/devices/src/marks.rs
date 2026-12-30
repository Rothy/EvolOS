//! What a click or Enter would do here, and with what, for somebody who operates this
//! computer from another one. See docs/adr/0073-operate-another-evolos.md

use alloc::vec::Vec;
use evolos_device::PublicKey;
use evolos_elements::paint::Rect;
use evolos_setup::{Marked, key_of};

use crate::{Action, Devices, Field, state::Question};

impl Marked for Devices {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    fn about(&self, action: Action) -> u64 {
        let device = self.current();
        let function = |place: usize| {
            let name = device.and_then(|device| device.functions.get(place));
            key_of(&(self.selected, name.map(|one| &one.function.name)))
        };
        let about = match action {
            Action::Switch(place, _) | Action::Details(place) => function(place),
            Action::UseOutput(place) => {
                let acts = self.draft.uses.acts();
                let acts = acts.and_then(|key| self.all.iter().find(|one| one.info.key == key));
                let output = acts.and_then(|device| device.functions.get(place));
                key_of(&output.map(|one| &one.function.name))
            }
            Action::Join(place) => key_of(&self.units.get(place)),
            Action::RepairUse(number) | Action::EndUse(number) => {
                let known = self.introductions.get(&number);
                key_of(&known.map(|one| &one.introduction))
            }
            // The functions that the page shows, and not those that came since then.
            Action::Accept => key_of(&device.map(|device| (device.info.key, &device.changed))),
            Action::Install => {
                let update = device.map(|device| (device.info.key, &device.info.update));
                key_of(&update)
            }
            Action::Up(count) => key_of(&self.path.get(..count)),
            // It does something else if the other one is gone.
            Action::ChangeActive => key_of(&self.is_active_there()),
            Action::Look(port) | Action::AskPair(port) => {
                let mut all = self.plugged.iter();
                key_of(&all.find(|one| one.port == port).map(|one| &one.state))
            }
            Action::Agree | Action::Write(Field::Tags)
                if self.question == Some(Question::MoreTags) =>
            {
                let found = self.found();
                let found: Vec<PublicKey> = found.iter().map(|one| one.info.key).collect();
                key_of(&found)
            }
            // Enter there opens what was found first.
            Action::Write(Field::Search) => {
                let (folders, devices) = self.listed();
                let device = devices.first().map(|device| device.info.key);
                key_of(&(folders.first().map(|folder| folder.value), device))
            }
            Action::Write(Field::Find) => key_of(&self.first_candidate()),
            Action::Wifi(act) => self.about_wifi(act),
            // These say all, or they mean the page of the open device.
            Action::Open(_)
            | Action::AskRemoveManager(_)
            | Action::AskManager(_)
            | Action::AskRunThere(_)
            | Action::UseDevice(_)
            | Action::Close
            | Action::Back
            | Action::Show(_)
            | Action::Kind(_)
            | Action::Folder(_)
            | Action::AskFolders
            | Action::Level(_)
            | Action::AskTags
            | Action::Tag(_)
            | Action::AskMore
            | Action::EditTags
            | Action::SaveTags
            | Action::AddFunction
            | Action::AskUse
            | Action::StepBack
            | Action::AskUnit
            | Action::EndUnit
            | Action::FindUnits
            | Action::AskAllow
            | Action::SameDigits
            | Action::LeaveUnit
            | Action::Order(_)
            | Action::AskAccess
            | Action::Allowed(..)
            | Action::AskTakeOver
            | Action::RunHere
            | Action::AskName
            | Action::AskNetwork
            | Action::Write(_)
            | Action::Choose(_)
            | Action::Save
            | Action::RemoveFunction
            | Action::Allow(..)
            | Action::Updates(_)
            | Action::Remove
            | Action::Agree
            | Action::Cancel
            | Action::SeeScreen
            | Action::Operate
            | Action::AllVisits => key_of(&self.selected),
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
    use crate::tests::*;
    use evolos_protocol::DevicesEvent;

    #[test]
    fn a_function_is_known_by_its_name_and_not_by_its_place() {
        let mut view = with_heater();
        let switch = Action::Switch(1, true);
        let first = view.mark(switch);
        assert_eq!(view.mark(switch), first);
        let key = view.selected.expect("an open device");
        let place = view.all.iter().position(|one| one.info.key == key).unwrap();
        view.all[place].functions.swap(0, 1);
        assert!(view.mark(switch).is_about_another(first));
        view.all[place].functions.swap(0, 1);
        assert_eq!(view.mark(switch), first);
        // The same place on the page of another device.
        view.selected = Some(PublicKey([77; 32]));
        assert!(view.mark(switch).is_about_another(first));
    }

    #[test]
    fn a_unit_at_the_same_place_can_be_another_one() {
        let mut view = Devices::default();
        view.find_units();
        let nothing = view.mark(Action::Join(0));
        let found = |id, name: &str| DevicesEvent::UnitFound {
            id: [id; 16],
            name: name.into(),
        };
        view.event(found(1, "Home"));
        let home = view.mark(Action::Join(0));
        assert!(home.is_about_another(nothing));
        view.event(found(2, "Garage"));
        assert_eq!(view.mark(Action::Join(0)), home);
        view.find_units();
        view.event(found(2, "Garage"));
        assert!(view.mark(Action::Join(0)).is_about_another(home));
    }

    #[test]
    fn an_answer_belongs_to_the_question_that_is_open() {
        let mut view = with_heater();
        view.act(Action::Switch(1, true));
        let on = view.mark(Action::Agree);
        view.act(Action::Cancel);
        view.act(Action::Remove);
        assert!(view.mark(Action::Agree).is_about_another(on));
    }

    #[test]
    fn only_a_field_takes_a_space() {
        let mut view = with_heater();
        view.focus = Some(Action::Remove);
        assert!(!view.is_space_a_letter());
        view.focus = Some(Action::Write(Field::Tags));
        assert!(view.is_space_a_letter());
    }
}
