//! What the program around the view may ask of the nets and their plans.

use alloc::string::String;
use evolos_actions::PlanWish;
use evolos_protocol::AutomationRequest;

use crate::state::Automation;

/// Why a wish of a person is no plan yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPlan {
    /// Nothing in the open net has this name. The name is the one from the wish.
    Unknown(String),
    /// Several things have it.
    Several(String),
    /// It is there, but cannot start or do that.
    Unfit(String),
    /// Automation cannot save anything now.
    NotNow,
}

impl Automation {
    /// What is selected in the open net, such as "Hall light", as the last
    /// picture has it. Only for showing it.
    pub fn selected_name(&self) -> Option<String> {
        self.name_of_selected()
    }

    /// The number of the one plan that is selected. A model that wants to change it says
    /// this number later, so nobody changes another one than the person asked about.
    pub fn selected_plan(&mut self) -> Option<u32> {
        self.refresh_net();
        self.meant_plan()
    }

    /// Shows a plan that nobody has agreed to yet. With a number in `changes`, it takes the
    /// place of that plan, whatever is selected by now. The person saves it or leaves it.
    pub fn propose(&mut self, wish: &PlanWish, changes: Option<u32>) -> Result<(), NoPlan> {
        self.show_wish(wish, changes)
    }

    /// Asks the person whether this plan shall go. `false` if it does not exist.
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
        if self.nets.set_zone(name) && self.is_there {
            self.tell_zone();
        }
    }

    /// The first message on each channel.
    pub(crate) fn tell_zone(&mut self) {
        let zone = self.nets.zone();
        self.effects
            .extend(zone.map(|zone| AutomationRequest::Zone(zone.into())));
    }
}
