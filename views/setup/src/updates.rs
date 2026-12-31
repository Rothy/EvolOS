//! New versions of EvolOS: what the user wants, and how far it is.

use alloc::{format, string::String};
use evolos_actions::{Call, JobId};
use evolos_elements::{
    content::Tone,
    flow::Flow,
    scene::{Button, Look, Scene},
    select::Choice,
};
use evolos_protocol::{UpdateMode, UpdateProblem, UpdateRequest, UpdateState};

use crate::{Action, Effect, Setup, size, values::Before};

pub(crate) const MODES: [(UpdateMode, &str, &str); 3] = [
    (UpdateMode::Off, "Off", "off"),
    (UpdateMode::Manual, "Manual", "manual"),
    (UpdateMode::Automatic, "Automatic", "automatic"),
];

/// A program cannot see that a screen shows nothing.
const DARK: &str = "If the screen stays dark after the update, switch the PC off within half a minute and on again. It then starts the version from before.";

#[derive(Default)]
pub struct Updates {
    pub(crate) mode: UpdateMode,
    /// `None` until their cell says something.
    pub(crate) state: Option<UpdateState>,
    /// The number of the last list of drivers.
    pub(crate) driver_list: u32,
}

/// What there is to say, and what to do about it.
struct News {
    tone: Tone,
    title: String,
    text: &'static str,
}

impl Updates {
    /// In a few words.
    pub(crate) fn summary(&self) -> String {
        match &self.state {
            Some(UpdateState::NoKey | UpdateState::NoRoom) => "Not possible".into(),
            Some(UpdateState::Available { version, .. }) => format!("{version} is here"),
            Some(UpdateState::Loading { .. }) => "Loading".into(),
            Some(UpdateState::NextStart { .. }) => "Restart to finish".into(),
            Some(UpdateState::Failed(_)) => "Something went wrong".into(),
            _ => name(self.mode).into(),
        }
    }

    /// Without this, a choice would change nothing.
    fn is_possible(&self) -> bool {
        !matches!(self.state, Some(UpdateState::NoKey | UpdateState::NoRoom))
    }

    fn leads_to_a_restart(&self) -> bool {
        use UpdateState::{Available, Loading, NextStart};
        matches!(
            self.state,
            Some(Available { .. } | Loading { .. } | NextStart { .. })
        )
    }

    fn can_look(&self) -> bool {
        use UpdateState::{Failed, Newest, Unknown};
        self.mode != UpdateMode::Off && matches!(self.state, Some(Unknown | Newest | Failed(_)))
    }
}

fn name(mode: UpdateMode) -> &'static str {
    let mut modes = MODES.iter();
    modes.find(|one| one.0 == mode).map_or("", |one| one.1)
}

fn explain(mode: UpdateMode) -> &'static str {
    match mode {
        UpdateMode::Off => "EvolOS never asks for new versions.",
        UpdateMode::Manual => "EvolOS asks GitHub for a new version when you want it.",
        UpdateMode::Automatic => {
            "EvolOS asks GitHub once a day and installs what is new. It never restarts by itself."
        }
    }
}

fn news(state: &UpdateState) -> Option<News> {
    let (tone, title, text) = match state {
        UpdateState::Unknown | UpdateState::Loading { .. } => return None,
        UpdateState::NoKey => (
            Tone::Info,
            "This build gets no updates".into(),
            "Nobody signs new versions for it. Copy them onto a stick on another PC.",
        ),
        UpdateState::NoRoom => (
            Tone::Info,
            "There is no room for updates".into(),
            "EvolOS needs 128 MB for them. Make room and start again.",
        ),
        UpdateState::Checking => (Tone::Info, "Looking for a new version".into(), ""),
        UpdateState::Newest => (Tone::Success, "You have the newest version".into(), ""),
        UpdateState::Available { version, .. } => (
            Tone::Info,
            format!("EvolOS {version} is here"),
            "You can go on working while it loads.",
        ),
        UpdateState::NextStart { version } => (
            Tone::Success,
            format!("EvolOS {version} is ready"),
            "It starts with the next restart.",
        ),
        UpdateState::TakesOver { version } => (
            Tone::Success,
            format!("EvolOS {version} is ready"),
            "It takes over without a restart once Setup is closed, the chat is empty and nothing loads.",
        ),
        UpdateState::OnTrial { version } => (
            Tone::Info,
            format!("EvolOS {version} is on trial"),
            "If something does not work in the first half minute, the version before comes back.",
        ),
        UpdateState::Failed(problem) => {
            let (title, text) = why(problem);
            (Tone::Warning, title, text)
        }
    };
    Some(News { tone, title, text })
}

fn why(problem: &UpdateProblem) -> (String, &'static str) {
    let (title, text) = match problem {
        UpdateProblem::Offline => (
            "This PC is not connected to the internet",
            "The section Network says why.",
        ),
        UpdateProblem::Unreachable => ("GitHub is out of reach", "Try again later."),
        UpdateProblem::Clock => (
            "The clock of this PC is wrong",
            "Check the time in the section Time zone first.",
        ),
        UpdateProblem::Signature => (
            "The new version is not genuine",
            "Its signature is wrong, so EvolOS does not install it.",
        ),
        UpdateProblem::Unusable => (
            "This EvolOS cannot install the new version",
            "Copy it onto a stick on another PC and start from there.",
        ),
        UpdateProblem::WrongFile => (
            "A file arrived damaged",
            "Your version stays as it is. Try again.",
        ),
        UpdateProblem::Stick => (
            "The new version could not be saved",
            "Your version stays as it is.",
        ),
        UpdateProblem::DidNotWork { version } => {
            let title = format!("EvolOS {version} did not work on this PC");
            return (title, "The version before is back.");
        }
    };
    (title.into(), text)
}

/// Most cells are far below a megabyte.
fn amount(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => "less than 1 MB".into(),
        _ => size(bytes),
    }
}

impl Setup {
    pub fn updates_connected(&mut self) {
        self.updates.state = None;
        self.ask_updates(UpdateRequest::Mode(self.updates.mode));
    }

    pub fn updates_lost(&mut self) {
        self.updates.state = None;
    }

    pub fn updates(&mut self, state: UpdateState) {
        self.updates.state = Some(state);
    }

    /// An older list of drivers is not accepted any more.
    pub fn last_driver_list(&self) -> u32 {
        self.updates.driver_list
    }

    pub fn driver_list_checked(&mut self, number: u32) {
        if number > self.updates.driver_list {
            self.updates.driver_list = number;
            self.effects.extend(self.settings.driver_list(number));
        }
    }

    /// Whether this EvolOS trusts somebody who signs drivers.
    pub fn may_get_drivers(&self) -> bool {
        !matches!(self.updates.state, None | Some(UpdateState::NoKey))
    }

    /// Whether EvolOS looks for something new without being asked.
    pub fn looks_by_itself(&self) -> bool {
        self.updates.mode == UpdateMode::Automatic
    }

    pub(crate) fn ask_updates(&mut self, request: UpdateRequest) {
        self.effects.push(Effect::Updates(request));
    }

    /// `is_by_hand` if the user chose it now.
    pub(crate) fn set_update_mode(&mut self, mode: UpdateMode, is_by_hand: bool) {
        self.updates.mode = mode;
        self.ask_updates(UpdateRequest::Mode(mode));
        if is_by_hand {
            self.effects.extend(self.settings.updates(mode));
        }
    }

    pub(crate) fn choose_update_mode(&mut self, mode: UpdateMode) {
        self.before = Some(Before::Updates(self.updates.mode));
        self.set_update_mode(mode, true);
    }

    /// Whether there is a new version that only has to be loaded.
    fn has_update(&self) -> bool {
        matches!(self.updates.state, Some(UpdateState::Available { .. }))
    }

    /// What happens if somebody wants the new version, or why nothing can.
    fn on_the_way_to_update(&self) -> Result<JobId, String> {
        if self.has_update() {
            return Ok(JobId::InstallUpdate);
        }
        if self.updates.can_look() {
            return Ok(JobId::FindUpdate);
        }
        if self.updates.is_possible() && self.updates.mode == UpdateMode::Off {
            return Err("Updates are off. Write \"manual updates\" first.".into());
        }
        let news = self.updates.state.as_ref().and_then(news);
        Err(news.map_or("Updates are not ready yet.".into(), |news| {
            format!("{}.", news.title)
        }))
    }

    pub(crate) fn update_job(&self, id: JobId) -> Result<JobId, String> {
        match id {
            JobId::StopUpdate => match self.updates.state {
                Some(UpdateState::Loading { .. }) => Ok(id),
                _ => Err("No update is loading.".into()),
            },
            JobId::FindUpdate if self.updates.can_look() => Ok(id),
            JobId::FindUpdate if self.has_update() => {
                let version = self.updates.summary();
                Err(format!("EvolOS {version}. Write \"install the update\"."))
            }
            _ => self.on_the_way_to_update(),
        }
    }

    pub(crate) fn draw_updates(&self, scene: &mut Scene<Action>, flow: &mut Flow) {
        let updates = &self.updates;
        let version = &self.computer.version;
        if !version.is_empty() {
            let text = format!("This is EvolOS {version}.");
            flow.add(|at| scene.body(at, &text));
        }
        if updates.is_possible() {
            let choices =
                MODES.map(|(mode, name, _)| Choice::new(name, Some(Action::Update(mode))));
            let selected = MODES.iter().position(|one| one.0 == updates.mode);
            flow.add(|at| scene.segments(at, "New versions", &choices, selected));
            flow.near(|at| scene.note(at, explain(updates.mode)));
        }

        let news = updates.state.as_ref().and_then(news);
        if let Some(News { tone, title, text }) = news {
            flow.add(|at| scene.alert(at, tone, &title, text));
        }
        let install;
        let (action, label) = match &updates.state {
            Some(UpdateState::Available { version, bytes }) => {
                install = format!("Install {version}, {}", amount(*bytes));
                (Action::InstallUpdate, install.as_str())
            }
            Some(UpdateState::Loading {
                version,
                done,
                bytes,
                is_waiting,
            }) => {
                let word = if *is_waiting { "Paused" } else { "Loading" };
                let (done, all) = (size(*done), amount(*bytes));
                let label = format!("{word} EvolOS {version}, {done} of {all}");
                let part = self.loaded_part();
                flow.add(|at| scene.progress(at, &label, part));
                if *is_waiting {
                    let text = "Waiting for the network. Loading goes on by itself.";
                    flow.near(|at| scene.note(at, text));
                }
                (Action::StopUpdate, "Stop loading")
            }
            Some(UpdateState::NextStart { .. } | UpdateState::TakesOver { .. }) => {
                (Action::Run(Call::Restart), "Restart now")
            }
            _ if updates.can_look() => (Action::FindUpdate, "Look for a new version"),
            _ => return,
        };
        if updates.leads_to_a_restart() {
            flow.near(|at| scene.note(at, DARK));
        }
        let button = Button::new(Some(action), label, Look::Outlined);
        flow.add(|at| scene.buttons(at, &[button]));
    }

    fn loaded_part(&self) -> f64 {
        match self.updates.state {
            Some(UpdateState::Loading { done, bytes, .. }) => {
                done.min(bytes) as f64 / bytes.max(1) as f64
            }
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Known, OwnModel, Section,
        state::tests::{Screen, strange, walk},
    };
    use alloc::vec::Vec;
    use evolos_elements::font::Fonts;
    use evolos_protocol::{SettingsEvent, SettingsRequest};

    fn at_updates(state: UpdateState) -> Screen {
        let mut screen = Screen::full();
        screen.setup.updates_connected();
        screen.setup.updates(state);
        screen.open(Section::Updates);
        screen.setup.take_effects();
        screen
    }

    fn available() -> UpdateState {
        UpdateState::Available {
            version: "0.3.0".into(),
            bytes: 12_000_000,
        }
    }

    fn all(text: &str) -> Vec<UpdateState> {
        let version = || String::from(text);
        let mut states = Vec::from([
            UpdateState::Unknown,
            UpdateState::NoKey,
            UpdateState::NoRoom,
            UpdateState::Checking,
            UpdateState::Newest,
            UpdateState::NextStart { version: version() },
            UpdateState::TakesOver { version: version() },
            UpdateState::OnTrial { version: version() },
        ]);
        for bytes in [0, u64::MAX] {
            let version = version();
            states.push(UpdateState::Available { version, bytes });
        }
        for (done, bytes) in [(0, 0), (u64::MAX, 1), (1, u64::MAX)] {
            states.push(UpdateState::Loading {
                version: version(),
                done,
                bytes,
                is_waiting: done == 1,
            });
        }
        let problems = [
            UpdateProblem::Offline,
            UpdateProblem::Unreachable,
            UpdateProblem::Clock,
            UpdateProblem::Signature,
            UpdateProblem::Unusable,
            UpdateProblem::WrongFile,
            UpdateProblem::Stick,
            UpdateProblem::DidNotWork { version: version() },
        ];
        states.extend(problems.map(UpdateState::Failed));
        states
    }

    #[test]
    fn the_choice_is_saved_and_told_to_every_new_cell() {
        let mut screen = at_updates(UpdateState::Unknown);
        assert_eq!(screen.setup.updates.mode, UpdateMode::Manual);
        screen.click(Action::Update(UpdateMode::Off));
        let told = Effect::Updates(UpdateRequest::Mode(UpdateMode::Off));
        let saved = Effect::Settings(SettingsRequest::Set {
            name: "updates".into(),
            value: "off".into(),
        });
        assert_eq!(screen.setup.take_effects(), [told.clone(), saved]);
        screen.setup.updates_connected();
        assert_eq!(screen.setup.take_effects(), [told]);

        let mut after = Setup::default();
        after.updates_connected();
        after.settings(SettingsEvent::Value {
            name: "updates".into(),
            value: "automatic".into(),
        });
        let modes = [UpdateMode::Manual, UpdateMode::Automatic].map(UpdateRequest::Mode);
        assert_eq!(after.take_effects(), modes.map(Effect::Updates));
    }

    #[test]
    fn the_number_of_the_drivers_only_grows() {
        let mut setup = Setup::default();
        let value = |value: &str| SettingsEvent::Value {
            name: "drivers".into(),
            value: value.into(),
        };
        setup.settings(value("7"));
        setup.driver_list_checked(7);
        setup.driver_list_checked(6);
        assert_eq!(
            (setup.last_driver_list(), setup.take_effects()),
            (7, [].into())
        );
        setup.driver_list_checked(8);
        let (name, number) = ("drivers".into(), "8".into());
        let save = SettingsRequest::Set {
            name,
            value: number,
        };
        assert_eq!(setup.take_effects(), [Effect::Settings(save)]);
        setup.settings(value("3"));
        assert_eq!(setup.last_driver_list(), 8);
    }

    #[test]
    fn drivers_need_somebody_who_signs_them() {
        let mut setup = Setup::default();
        assert!(!setup.may_get_drivers());
        for state in all("0.3.0") {
            let has_key = state != UpdateState::NoKey;
            setup.updates(state);
            assert_eq!(setup.may_get_drivers(), has_key);
        }
    }

    #[test]
    fn one_button_leads_through_an_update() {
        let mut screen = at_updates(UpdateState::Unknown);
        screen.click(Action::FindUpdate);
        screen.setup.updates(available());
        assert!(!screen.is_shown(Action::FindUpdate));
        screen.click(Action::InstallUpdate);
        screen.setup.updates(UpdateState::Loading {
            version: "0.3.0".into(),
            done: 1,
            bytes: 2,
            is_waiting: false,
        });
        screen.click(Action::StopUpdate);
        let expected = [
            UpdateRequest::Check,
            UpdateRequest::Install,
            UpdateRequest::Stop,
        ];
        assert_eq!(screen.caused(), expected.map(Effect::Updates));
        let version = "0.3.0".into();
        screen.setup.updates(UpdateState::NextStart { version });
        assert!(screen.is_shown(Action::Run(Call::Restart)));
        assert!(!screen.is_shown(Action::FindUpdate));
    }

    #[test]
    fn a_person_knows_the_way_back_before_the_restart() {
        for state in all("0.3.0") {
            let is_before = matches!(
                state,
                UpdateState::Available { .. }
                    | UpdateState::Loading { .. }
                    | UpdateState::NextStart { .. }
            );
            let mut setup = Setup::default();
            setup.updates(state);
            setup.open(Section::Updates);
            let known = Known {
                cells: &[],
                model: OwnModel::Missing,
                has_keyboard: true,
                is_operated: false,
            };
            let items = setup.view(&mut Fonts::new(), (1366, 768), &known);
            assert_eq!(format!("{items:?}").contains("stays dark"), is_before);
        }
    }

    #[test]
    fn nobody_looks_while_it_is_off_or_not_possible() {
        let mut screen = at_updates(UpdateState::Unknown);
        screen.click(Action::Update(UpdateMode::Off));
        assert!(!screen.is_shown(Action::FindUpdate));
        for state in [UpdateState::NoKey, UpdateState::NoRoom] {
            let mut screen = at_updates(state);
            assert!(!screen.is_shown(Action::FindUpdate));
            assert!(!screen.is_shown(Action::Update(UpdateMode::Off)));
        }
        let mut screen = at_updates(UpdateState::Unknown);
        screen.setup.updates_lost();
        assert!(!screen.is_shown(Action::FindUpdate), "nobody could answer");
        assert!(screen.is_shown(Action::Update(UpdateMode::Off)));
    }

    #[test]
    fn every_state_fits_on_every_screen() {
        let mut screen = at_updates(UpdateState::Unknown);
        for text in strange() {
            for state in all(&text) {
                screen.setup.updates(state);
                walk(&mut screen);
            }
        }
    }
}
