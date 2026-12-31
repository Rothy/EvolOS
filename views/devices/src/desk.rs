//! What a person can change at this computer now. If another one keeps the list, the pages
//! say why nothing can be changed, and what was not done. See docs/adr/0051-units.md

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::PublicKey;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    font::Face,
    scene::{Button, Look, Scene as AnyScene},
    style::{GAP, MUTED, SMALL, TITLE},
};
use evolos_protocol::{Contact, DeskState, DeviceProblem, Tag};

use crate::{
    Action, Devices, Show, WifiAct, explain, state::Question, view::STRIP, wifi::Step, words::plain,
};

type Scene<'a> = AnyScene<'a, Action>;

/// Shorter waits are not worth a word.
const SHORT: Duration = Duration::from_secs(1);

pub(crate) const ASKING: &str = "Asking for the state of your devices.";
const AWAY: &str = "The computer that keeps your list does not answer, so you cannot change your \
                    devices here now. You see what this computer knew last.";
const OLDER: &str = "The computer that keeps your list has an older version. Update it to change \
                     devices here.";
const NEWER: &str = "This computer has an older version. Update it to change devices here.";
const REFUSED: &str = "The computer that keeps your list does not know this computer any more. \
                       Leave the unit, and join again.";
const STILL_SAVING: &str = "Your last change is still being saved. Try again in a moment.";
/// For somebody who only asked for a state.
const NOT_READ: &str =
    "The computer that keeps your list does not answer at the moment. Try again.";

fn away(name: &str) -> String {
    format!(
        "{name} does not answer, so you cannot change your devices here now. You see what this \
         computer knew last."
    )
}

fn older(name: &str) -> String {
    format!("{name} has an older version. Update it to change devices here.")
}

fn refused(name: &str) -> String {
    format!("{name} does not know this computer any more. Leave the unit, and join again.")
}

/// Which of the devices that got a tag together have it.
fn missed(count: usize, all: usize) -> String {
    match count {
        1 => format!("1 of {all} devices was not changed. The list shows which ones have the tag."),
        _ => format!(
            "{count} of {all} devices were not changed. The list shows which ones have the tag."
        ),
    }
}

/// What the state of the desk means for the pages.
#[derive(Default)]
pub(crate) struct Desk {
    state: DeskState,
    since: Duration,
    /// Something that is about no device was not done. Empty if there is nothing to say.
    not_taken: String,
    tagged: Tagged,
}

/// Devices that got a tag with one click.
#[derive(Default)]
struct Tagged {
    /// With the tags that they should have.
    waits: Vec<(PublicKey, Vec<Tag>)>,
    all: usize,
    missed: usize,
    problem: Option<DeviceProblem>,
}

impl Tagged {
    /// Returns whether it was one of them.
    fn note(&mut self, device: PublicKey, problem: &DeviceProblem) -> bool {
        let Some(place) = self.waits.iter().position(|(key, _)| *key == device) else {
            return false;
        };
        self.waits.swap_remove(place);
        self.missed += 1;
        // Of all reasons, only this one says that nobody knows it.
        if self.problem != Some(DeviceProblem::LineEnded) {
            self.problem = Some(problem.clone());
        }
        true
    }

    fn text(&self) -> String {
        match &self.problem {
            None => String::new(),
            Some(problem) if self.all == 1 => not_taken(problem),
            Some(DeviceProblem::LineEnded) => {
                let sentences = [
                    missed(self.missed, self.all),
                    explain(&DeviceProblem::LineEnded),
                ];
                sentences.join(" ")
            }
            Some(_) => missed(self.missed, self.all),
        }
    }
}

/// A device says it when it has too much to do, but this comes from a computer.
fn not_taken(problem: &DeviceProblem) -> String {
    match problem {
        DeviceProblem::Busy => STILL_SAVING.into(),
        _ => explain(problem),
    }
}

/// What has to be so before an action does something.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Needs {
    Nothing,
    /// Devices can be changed here.
    Desk,
    /// This computer keeps the list itself.
    List,
}

const fn of_wifi(act: WifiAct) -> Needs {
    match act {
        WifiAct::Open | WifiAct::Filter(..) | WifiAct::EndFilter => Needs::Nothing,
        WifiAct::AskGroup
        | WifiAct::Group(_)
        | WifiAct::Change(_)
        | WifiAct::Remove(_)
        | WifiAct::Stop
        | WifiAct::Choose(_) => Needs::Desk,
        // Passwords go only from the computer that has the lines to the devices.
        WifiAct::Move(_) | WifiAct::Retype(_) | WifiAct::Type | WifiAct::Unlock => Needs::List,
    }
}

/// What the strong button of a dialog needs.
const fn of_question(question: Question) -> Needs {
    match question {
        Question::MoreTags
        | Question::Switch(..)
        | Question::Remove
        | Question::Name
        | Question::Unit
        | Question::RemoveManager(_)
        | Question::Function(_)
        | Question::Use
        | Question::EndUse
        | Question::Folders
        | Question::Wifi(Step::Group | Step::Network | Step::Agree | Step::Remove) => Needs::Desk,
        Question::Network
        | Question::Allow
        | Question::RunThere(_)
        | Question::Wifi(Step::Type | Step::Unlock) => Needs::List,
        // The cable is here, and what the others may do here is up to this computer.
        Question::Pair(_)
        | Question::Access
        | Question::Tags
        | Question::Units
        | Question::Meeting
        | Question::Manager(_)
        | Question::TakeOver
        | Question::Changing
        | Question::Visits => Needs::Nothing,
    }
}

const fn of_action(action: Action, question: Option<Question>) -> Needs {
    match action {
        Action::Save | Action::Agree => match question {
            Some(question) => of_question(question),
            None => Needs::Nothing,
        },
        Action::Wifi(act) => of_wifi(act),
        Action::AskFolders
        | Action::Level(_)
        | Action::AskMore
        | Action::EditTags
        | Action::SaveTags
        | Action::Switch(..)
        | Action::Details(_)
        | Action::AddFunction
        | Action::AskUse
        | Action::RepairUse(_)
        | Action::EndUse(_)
        | Action::AskRemoveManager(_)
        | Action::AskName
        | Action::RemoveFunction
        | Action::Allow(..)
        | Action::Updates(_)
        | Action::Install
        | Action::Accept
        | Action::Remove => Needs::Desk,
        Action::AskAllow
        | Action::EndUnit
        | Action::AskRunThere(_)
        | Action::RunHere
        | Action::AskNetwork => Needs::List,
        // They only show something, are about this computer or its cable, or ask by
        // themselves who keeps the list.
        Action::Close
        | Action::Open(_)
        | Action::Back
        | Action::Show(_)
        | Action::Kind(_)
        | Action::Folder(_)
        | Action::Up(_)
        | Action::AskTags
        | Action::Tag(_)
        | Action::UseDevice(_)
        | Action::UseOutput(_)
        | Action::StepBack
        | Action::AskUnit
        | Action::FindUnits
        | Action::Join(_)
        | Action::SameDigits
        | Action::LeaveUnit
        | Action::AskManager(_)
        | Action::Order(_)
        | Action::AskAccess
        | Action::Allowed(..)
        | Action::AskTakeOver
        | Action::ChangeActive
        | Action::Look(_)
        | Action::AskPair(_)
        | Action::Write(_)
        | Action::Choose(_)
        | Action::Cancel
        | Action::SeeScreen
        | Action::Operate
        | Action::AllVisits => Needs::Nothing,
    }
}

/// Who changes the devices.
impl Devices {
    /// Which computer changes the devices for a person here.
    pub fn desk(&self) -> DeskState {
        self.desk.state
    }

    /// Whether a person can change devices here now. While the other computer says its state
    /// again, the page stays as it is.
    pub fn can_change(&self) -> bool {
        match self.desk.state {
            // Also if the service has not said more than the unit yet.
            DeskState::Here => self.keeps_list(),
            DeskState::Asking | DeskState::Open => true,
            DeskState::Away | DeskState::Older | DeskState::Newer => false,
        }
    }

    fn meets(&self, needs: Needs) -> bool {
        match needs {
            Needs::Nothing => true,
            Needs::Desk => self.can_change(),
            Needs::List => self.keeps_list(),
        }
    }

    /// Whether this would do something now.
    pub(crate) fn may(&self, action: Action) -> bool {
        self.meets(of_action(action, self.question))
    }

    /// For a button that stays in its place, but does nothing while it cannot.
    pub(crate) fn if_may(&self, action: Action) -> Option<Action> {
        Some(action).filter(|&action| self.may(action))
    }

    /// Whether it changes something that the computer with the list has to take.
    pub(crate) fn is_change(&self, action: Action) -> bool {
        of_action(action, self.question) != Needs::Nothing
    }

    /// Which devices the list shows. Nobody knows more about them while the other computer
    /// is away.
    pub(crate) fn shown(&self) -> Show {
        match self.can_change() {
            true => self.shows,
            false => Show::All,
        }
    }

    /// How a person calls the computer that keeps the list, if it is another one. It has no
    /// name if it started the unit.
    pub(crate) fn keeper(&self) -> Option<String> {
        let one = self.manager(|one| one.is_active && !one.is_me)?;
        Some(plain(&one.name)).filter(|name| !name.is_empty())
    }
}

/// What the service says.
impl Devices {
    pub(crate) fn show_desk(&mut self, state: DeskState) {
        if self.desk.state != state {
            self.desk.state = state;
            self.desk.since = self.now;
            self.wifi.check_move(state);
        }
        self.check_desk();
    }

    /// The service is gone.
    pub(crate) fn forget_desk(&mut self) {
        self.desk = Desk::default();
    }

    /// Another computer keeps the list now, or this one.
    pub(crate) fn list_moved(&mut self) {
        self.desk.since = self.now;
        // It said what could be moved from here, and with whose passwords.
        if matches!(self.question, Some(Question::Wifi(_) | Question::Network)) {
            self.close_dialog();
        }
    }

    /// Takes away what nobody knows any more once nothing can be changed here. The other
    /// dialogs stay with what was typed, but without a password.
    pub(crate) fn check_desk(&mut self) {
        if self.can_change() {
            return;
        }
        if matches!(self.question, Some(Question::Wifi(_))) {
            self.close_dialog();
        }
        self.draft.password.clear();
        self.wifi.forget_moves();
        for device in &mut self.all {
            device.wifi = None;
        }
    }

    /// Something without a number was not done, or nobody knows whether it was.
    pub(crate) fn show_not_taken(&mut self, device: Option<PublicKey>, problem: &DeviceProblem) {
        let text = not_taken(problem);
        let Some(key) = device else {
            match self.question {
                Some(Question::Unit) => {
                    self.draft.saving = None;
                    self.draft.problem = text;
                    // It said that another computer is removed.
                    self.wifi.still_known.clear();
                }
                // The dialog covers the list, and each click in it counts at once.
                Some(Question::Folders) => self.draft.problem = text,
                _ => self.desk.not_taken = text,
            }
            return;
        };
        let is_open = self.selected == Some(key);
        if self.desk.tagged.note(key, problem) && !is_open {
            return;
        }
        if is_open && self.question == Some(Question::Name) && self.draft.saving.is_some() {
            // The device itself must not keep a name that the list does not take.
            self.draft.saving = None;
            self.draft.problem = text;
        } else if let Some(device) = self.find(key) {
            device.problem = Some(text);
        }
    }

    /// These devices should have these tags, all because of one click.
    pub(crate) fn wait_for_tags(&mut self, waits: Vec<(PublicKey, Vec<Tag>)>) {
        let all = waits.len();
        self.desk.tagged = Tagged {
            waits,
            all,
            ..Tagged::default()
        };
    }

    /// The device has these tags now.
    pub(crate) fn note_tags(&mut self, device: PublicKey, tags: &[Tag]) {
        let waits = &mut self.desk.tagged.waits;
        waits.retain(|(key, wanted)| *key != device || wanted != tags);
    }

    /// The person has read it, and goes on.
    pub(crate) fn forget_not_taken(&mut self) {
        self.desk.not_taken.clear();
        if self.question == Some(Question::Folders) {
            self.draft.problem.clear();
        }
        if self.desk.tagged.missed > 0 {
            self.desk.tagged = Tagged::default();
        }
        if let Some(device) = self.selected.and_then(|key| self.find(key)) {
            device.problem = None;
        }
    }
}

/// How it looks.
impl Devices {
    /// Whether another computer is asked for a while now.
    pub(crate) fn is_asking(&self) -> bool {
        let is_asked = matches!(self.desk.state, DeskState::Here | DeskState::Asking);
        let is_long = self.now.saturating_sub(self.desk.since) >= SHORT;
        is_asked && is_long && !self.keeps_list()
    }

    /// Until the page says by itself that another computer is asked.
    pub fn rest(&self) -> Option<Duration> {
        let is_asked = matches!(self.desk.state, DeskState::Here | DeskState::Asking);
        let left = SHORT.saturating_sub(self.now.saturating_sub(self.desk.since));
        Some(left).filter(|left| is_asked && !self.keeps_list() && !left.is_zero())
    }

    /// Whether a person removed this computer from the unit at the one with the list.
    pub(crate) fn is_removed(&self) -> bool {
        let keeper = self.manager(|one| one.is_active && !one.is_me);
        keeper.is_some_and(|one| one.contact == Contact::Refused)
    }

    /// Why nothing can be changed here, if the other computer answers and a new try does not
    /// help. Without its name, as in all answers to a wish.
    pub(crate) fn lasting_reason(&self) -> Option<&'static str> {
        match self.desk.state {
            DeskState::Here | DeskState::Asking | DeskState::Open => None,
            _ if self.is_removed() => Some(REFUSED),
            DeskState::Away => None,
            DeskState::Older => Some(OLDER),
            DeskState::Newer => Some(NEWER),
        }
    }

    /// Why an order in the chat was not carried out. The reason that the pages show is not
    /// on the screen there. `is_reading`: the order was to change nothing.
    pub fn explain_order(&self, problem: &DeviceProblem, is_reading: bool) -> String {
        match (problem, self.lasting_reason()) {
            (DeviceProblem::NotReached, Some(reason)) => reason.into(),
            (DeviceProblem::NotReached, None) if is_reading => NOT_READ.into(),
            _ => explain(problem),
        }
    }

    /// Why nobody can change devices here now, with the button that helps.
    fn why_closed(&self) -> Option<(String, Option<(Action, String)>)> {
        let name = self.keeper();
        let say = |with: fn(&str) -> String, without: &str| match &name {
            Some(name) => with(name),
            None => without.into(),
        };
        let unit = Some((Action::AskUnit, "Show the unit".into()));
        Some(match self.desk.state {
            DeskState::Here | DeskState::Asking | DeskState::Open => return None,
            _ if self.is_removed() => (say(refused, REFUSED), unit),
            DeskState::Away => (say(away, AWAY), unit),
            DeskState::Older => {
                let open = self.keeper_button();
                (say(older, OLDER), open)
            }
            DeskState::Newer => (NEWER.into(), None),
        })
    }

    /// The way to the page of the computer that keeps the list.
    pub(crate) fn keeper_button(&self) -> Option<(Action, String)> {
        let one = self.manager(|one| one.is_active && !one.is_me)?;
        let label = match self.keeper() {
            Some(name) => format!("Open {name}"),
            None => "Open its page".into(),
        };
        Some((Action::AskManager(one.key), label))
    }

    /// At the top of the list and of each page.
    pub(crate) fn draw_desk(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        if let Some((text, button)) = self.why_closed() {
            flow.add(|at| scene.alert(at, Tone::Warning, "", &text));
            if let Some((action, label)) = &button {
                let button = Button::new(Some(*action), label, Look::Outlined);
                flow.near(|at| scene.buttons(at, &[button]));
            }
        }
        flow.height()
    }

    /// What was not done, above the list and on the page about the Wi-Fi.
    pub(crate) fn draw_not_taken(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        for text in [self.desk.not_taken.clone(), self.desk.tagged.text()] {
            flow.near(|at| scene.alert(at, Tone::Warning, "", &text));
        }
        flow.height()
    }

    /// In a dialog whose strong button does nothing now.
    pub(crate) fn draw_why_not(&self, scene: &mut Scene, at: At) -> i32 {
        let is_closed = self
            .question
            .is_some_and(|question| !self.meets(of_question(question)));
        let why = self.why_closed().filter(|_| is_closed);
        why.map_or(0, |(text, _)| scene.alert(at, Tone::Warning, "", &text))
    }

    /// The title of a page. What is asked stands beside it, so nothing below moves while
    /// somebody clicks.
    pub(crate) fn draw_title(&self, scene: &mut Scene, at: At, title: &str) -> i32 {
        let height = scene.heading(at, 1, title);
        if self.is_asking() {
            let wanted = scene.fonts.width(SMALL.style(Face::Regular), ASKING) as i32;
            let shift = scene.fonts.width(TITLE.style(Face::Bold), title) as i32 + GAP;
            // The button that closes the view is above the right end.
            let (place, width) = match at.width - shift - STRIP {
                width if width >= wanted => ((at.x + shift, at.y + (TITLE.1 - SMALL.1) / 2), width),
                // On a narrow screen, the gap below the title has room for it.
                _ => ((at.x, at.y + height - (SMALL.1 - GAP)), at.width),
            };
            let text = scene.shortened(SMALL, Face::Regular, ASKING, width);
            scene.text(place, SMALL, Face::Regular, MUTED, &text);
        }
        height
    }
}
