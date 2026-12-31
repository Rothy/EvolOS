//! What the program around the view may ask of the nets and their plans.

use alloc::string::String;
use evolos_actions::PlanWish;
use evolos_protocol::AutomationRequest;

use crate::state::Automation;

/// What a sentence of a person is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Meant {
    /// An automation that does not exist yet.
    #[default]
    New,
    /// The saved one with this number.
    Plan(u32),
    /// The one that is open and not saved yet.
    Draft,
}

/// Why a wish of a person is no plan yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPlan {
    /// Nothing in the open net has this name. The name is the one from the wish.
    Unknown(String),
    /// Several things have it.
    Several(String),
    /// It is there, but cannot start or do that.
    Unfit(String),
    /// The single time was today, and it is over.
    Over,
    /// Nobody knows which time it is now.
    NoTime,
    /// Nobody knows where the sun rises and sets.
    NoPlace,
    /// The one that is open has unsaved work of the person, which would be lost.
    Unsaved,
    /// The one before is still being saved.
    Saving,
    /// What it is about does not exist any more.
    Gone,
    /// There are as many as EvolOS can keep.
    Full,
    /// Automation cannot save anything now.
    NotNow,
    /// Another EvolOS of the unit runs Automation, with its name if it is known.
    Elsewhere(Option<String>),
}

impl Automation {
    /// What is selected in the open net, such as "Hall light", as the last
    /// picture has it. Only for showing it.
    pub fn selected_name(&self) -> Option<String> {
        self.name_of_selected()
    }

    /// What a sentence such as "ten minutes later" is about: the one that is open and not
    /// saved yet, else the saved one that is selected. Whoever asks a model keeps the answer
    /// until the model has answered, so nobody changes another one than the person meant.
    pub fn meant(&mut self) -> Option<Meant> {
        self.refresh_net();
        if self.has_draft_to_change() {
            return Some(Meant::Draft);
        }
        self.meant_plan().map(Meant::Plan)
    }

    /// Whether something waits in the net until a person saves it or agrees to it.
    pub fn asks_in_net(&self) -> bool {
        self.net.draft.is_some() || self.net.asked.is_some()
    }

    #[cfg(test)]
    pub(crate) fn selected_plan(&mut self) -> Option<u32> {
        self.refresh_net();
        self.meant_plan()
    }

    /// Shows a plan that nobody has agreed to yet, in the place of what it is about. The
    /// person saves it or leaves it. Nothing has the focus afterwards, so that no key that
    /// was meant for something else can save it. The next Tab leads to Save.
    pub fn propose(&mut self, wish: &PlanWish, about: Meant) -> Result<(), NoPlan> {
        self.show_wish(wish, about)
    }

    /// The person looks at something else now. What they have selected here decides nothing
    /// any more, neither which lamp a sentence means nor what a key does.
    pub fn look_away(&mut self) {
        self.net.look_away();
        self.leave_focus();
    }

    /// Asks the person whether this plan shall go. `false` if it does not exist. The next
    /// Tab leads to the answer that keeps it.
    pub fn propose_to_remove(&mut self, number: u32) -> bool {
        self.ask_to_remove(number)
    }

    /// Whether the page with the net is open, and not the one with all things.
    pub fn shows_net(&self) -> bool {
        self.is_picture_shown()
    }

    /// For a model: what is selected in the open net, then its room, then the rest. Each
    /// thing with its room and what was measured, each automation as a sentence with its last
    /// run. Whole lines, and at most this many bytes. It is about what is known now, whether
    /// somebody has looked at the net or not.
    pub fn about_net(&mut self, most: usize) -> String {
        self.refresh_net();
        self.tell_model(most)
    }

    /// The height of the bar with the sentence and its buttons at the lower edge of the last
    /// picture, or 0 without one. Whatever the program puts above the view stays above it.
    pub fn foot(&self) -> i32 {
        self.foot_height()
    }

    /// The IANA name of the zone that the person chose. Automation hears of it.
    pub fn set_zone(&mut self, name: &'static str) {
        if self.nets.set_zone(name) {
            // The sun sets at another time there.
            self.net.changed();
            if self.is_there {
                self.tell_zone();
            }
        }
    }

    /// The first message on each channel.
    pub(crate) fn tell_zone(&mut self) {
        let zone = self.nets.zone();
        self.effects
            .extend(zone.map(|zone| AutomationRequest::Zone(zone.into())));
    }
}
