//! Which view of the rooms this EvolOS shows alone, and which ones its menu leaves out.
//! See docs/adr/0058-views-on-devices.md

use alloc::{string::String, vec::Vec};
use core::fmt::Write;
use evolos_protocol::{MAX_ROOM_VIEWS, MAX_SETTING_VALUE, Shown};

use crate::Setup;

/// The numbers are the ones of Automation.
#[derive(Default)]
pub(crate) struct Kiosk {
    view: Option<u32>,
    hidden: Vec<u32>,
}

impl Setup {
    /// The view that this EvolOS starts into.
    pub fn kiosk(&self) -> Option<u32> {
        self.kiosk.view
    }

    pub fn shown(&self, view: u32) -> Shown {
        if self.kiosk.view == Some(view) {
            Shown::Forced
        } else if self.kiosk.hidden.contains(&view) {
            Shown::Never
        } else {
            Shown::Automatic
        }
    }

    /// On this EvolOS, nobody has to offer something to the person who decides.
    pub fn show_view(&mut self, view: u32, shown: Shown) {
        let was_kiosk = self.kiosk.view == Some(view);
        let kiosk = match shown {
            Shown::Forced => Some(view),
            _ if was_kiosk => None,
            _ => self.kiosk.view,
        };
        if kiosk != self.kiosk.view {
            self.kiosk.view = kiosk;
            self.effects.extend(self.settings.kiosk(kiosk));
        }
        let is_hidden = self.kiosk.hidden.contains(&view);
        let hides = matches!(shown, Shown::Never | Shown::Manual);
        if hides == is_hidden || shown == Shown::Forced {
            return;
        }
        self.kiosk.hidden.retain(|one| *one != view);
        if hides {
            self.kiosk.hidden.push(view);
        }
        self.effects
            .extend(self.settings.hidden_views(&self.kiosk.hidden));
    }

    /// Nobody keeps this view any more.
    pub fn forget_view(&mut self, view: u32) {
        self.show_view(view, Shown::Automatic);
    }

    pub(crate) fn restore_kiosk(&mut self, view: u32) {
        self.kiosk.view = Some(view);
    }

    pub(crate) fn restore_hidden_views(&mut self, hidden: Vec<u32>) {
        self.kiosk.hidden = hidden;
    }
}

/// The newest ones, as many as there is room for.
pub(crate) fn write(hidden: &[u32]) -> String {
    let mut text = String::new();
    for view in hidden.iter().rev().take(MAX_ROOM_VIEWS) {
        let before = text.len();
        let space = if text.is_empty() { "" } else { " " };
        _ = write!(text, "{space}{view}");
        if text.len() > MAX_SETTING_VALUE {
            text.truncate(before);
            break;
        }
    }
    text
}

pub(crate) fn read(text: &str) -> Option<Vec<u32>> {
    let all = text.split(' ').map(|view| view.parse().ok());
    let mut all = all.collect::<Option<Vec<u32>>>()?;
    all.reverse();
    (all.len() <= MAX_ROOM_VIEWS).then_some(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Effect;
    use evolos_protocol::{SettingsEvent, SettingsRequest};

    /// What a new start finds after this.
    fn restarted(setup: &mut Setup) -> Setup {
        let mut new = Setup::default();
        for effect in setup.take_effects() {
            if let Effect::Settings(SettingsRequest::Set { name, value }) = effect
                && !value.is_empty()
            {
                new.settings(SettingsEvent::Value { name, value });
            }
        }
        new
    }

    #[test]
    fn what_is_shown_here_is_there_after_a_restart() {
        let mut setup = Setup::default();
        assert_eq!((setup.kiosk(), setup.shown(3)), (None, Shown::Automatic));
        setup.show_view(3, Shown::Never);
        setup.show_view(7, Shown::Forced);
        let mut setup = restarted(&mut setup);
        assert_eq!(setup.kiosk(), Some(7));
        assert_eq!(setup.shown(3), Shown::Never);
        assert_eq!(setup.take_effects(), []);
        // Another one takes its place, and the menu still leaves out the same.
        setup.show_view(3, Shown::Forced);
        assert_eq!((setup.shown(7), setup.kiosk()), (Shown::Automatic, Some(3)));
        setup.show_view(3, Shown::Automatic);
        assert_eq!((setup.shown(3), setup.kiosk()), (Shown::Automatic, None));
    }

    #[test]
    fn a_view_that_is_gone_is_forgotten() {
        let mut setup = Setup::default();
        setup.show_view(3, Shown::Forced);
        setup.show_view(4, Shown::Never);
        setup.forget_view(3);
        setup.forget_view(4);
        assert_eq!((setup.kiosk(), setup.shown(4)), (None, Shown::Automatic));
        let writes = setup.take_effects().len();
        setup.forget_view(5);
        assert_eq!((writes, setup.take_effects().len()), (4, 0));
    }

    #[test]
    fn a_damaged_list_hides_nothing() {
        assert_eq!(read("3 5"), Some([5, 3].into()));
        for text in ["", "3 x", "-1", "3  5"] {
            assert_eq!(read(text), None, "{text}");
        }
        let all: Vec<u32> = (0..40).map(|number| u32::MAX - number).collect();
        let text = write(&all);
        assert!(text.len() <= MAX_SETTING_VALUE);
        assert!(read(&text).is_some_and(|kept| kept.last() == all.last()));
    }
}
