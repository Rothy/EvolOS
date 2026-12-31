//! What a click or Enter would do here, and with what, for somebody who operates this
//! computer from another one. See docs/adr/0073-operate-another-evolos.md

use evolos_elements::paint::Rect;
use evolos_setup::{Marked, key_of};

use crate::{Action, Player};

impl Marked for Player {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    fn about(&self, action: Action) -> u64 {
        match action {
            // A stick that comes back gives its files other numbers. A click on the open one
            // plays or pauses it.
            Action::Open(number) => {
                let mut files = self.files.iter();
                let place = files.position(|file| file.number == number);
                let is_open = place.is_some() && place == self.place_of_open();
                let file = place.map(|place| &self.files[place]);
                let file = file.map(|file| (&file.folder, &file.name, file.bytes));
                key_of(&(file, is_open && self.plays()))
            }
            Action::Toggle => key_of(&self.plays()),
            Action::Close
            | Action::Search
            | Action::Position
            | Action::Volume
            | Action::ShowCells => 0,
        }
    }

    /// Without a focus, it plays or pauses.
    fn is_space_a_letter(&self) -> bool {
        self.focus == Some(Action::Search)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::*;
    use evolos_protocol::Playing;

    /// After a stick was unplugged for a moment, the same number can be another song.
    #[test]
    fn a_number_means_the_file_that_has_it_now() {
        let mut view = with_music();
        let rain = view.mark(Action::Open(4));
        tell(&mut view, 1, &[("Autumn", "Rain.ogg")]);
        assert!(view.mark(Action::Open(4)).is_about_another(rain));
        tell(&mut view, 4, &[("Autumn", "Rain.ogg")]);
        assert_eq!(view.mark(Action::Open(4)), rain);
    }

    /// The same button plays and pauses.
    #[test]
    fn a_button_that_turned_is_another_one() {
        let mut view = playing(4);
        let (song, button) = (view.mark(Action::Open(4)), view.mark(Action::Toggle));
        view.player_state(state(4, 20_000, Playing::Plays));
        assert_eq!(
            view.mark(Action::Toggle),
            button,
            "the time is no difference"
        );
        view.player_state(state(4, 20_000, Playing::Pauses));
        assert!(view.mark(Action::Toggle).is_about_another(button));
        assert!(view.mark(Action::Open(4)).is_about_another(song));
    }

    #[test]
    fn a_space_is_a_letter_only_in_the_search() {
        let mut view = with_music();
        assert!(!view.is_space_a_letter(), "it plays or pauses");
        view.act(Action::Search);
        assert!(view.is_space_a_letter());
    }
}
