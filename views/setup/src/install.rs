//! Installing EvolOS on a disk of this PC. A person chooses it and agrees, and
//! no model can.

use alloc::{format, string::String, vec::Vec};
use evolos_actions::Call;
use evolos_elements::{
    content::Tone,
    flow::Flow,
    list::Entry,
    scene::{Button, Look, Scene},
};
use evolos_protocol::{
    CellState, ChosenDisk, DiskContent, DiskInfo, InstallEvent, InstallProblem, KeysState,
};

use crate::{
    Action, Effect, Setup,
    disks::{self, LEAST, Verdict},
    size,
    state::Question,
};

pub(crate) const AGREE: &str = "Erase and install";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Installation {
    #[default]
    None,
    Runs {
        name: String,
        percent: u8,
    },
    Done {
        name: String,
    },
    /// Without a problem, the installer just ended.
    Failed {
        name: String,
        problem: Option<InstallProblem>,
    },
}

impl Setup {
    /// The view may have started again and does not know which disk it is.
    pub fn install_connected(&mut self) {
        if !self.is_installing() {
            let name = "the chosen disk".into();
            self.installation = Installation::Runs { name, percent: 0 };
        }
    }

    pub fn install_event(&mut self, event: InstallEvent) {
        let Installation::Runs { name, percent } = &mut self.installation else {
            return;
        };
        match event {
            InstallEvent::Progress { percent: now } => *percent = now,
            InstallEvent::Done => {
                let name = core::mem::take(name);
                self.installation = Installation::Done { name };
            }
            InstallEvent::Failed(problem) => self.install_failed(Some(problem)),
        }
    }

    /// Nothing changes after the last message.
    pub fn install_lost(&mut self) {
        self.install_failed(None);
    }

    pub fn installer(&mut self, state: CellState) {
        if state == CellState::Failed {
            self.install_failed(None);
        }
    }

    fn install_failed(&mut self, problem: Option<InstallProblem>) {
        if let Installation::Runs { name, .. } = &mut self.installation {
            let name = core::mem::take(name);
            self.installation = Installation::Failed { name, problem };
        }
    }

    pub fn is_installing(&self) -> bool {
        matches!(self.installation, Installation::Runs { .. })
    }

    pub fn is_installed(&self) -> bool {
        matches!(self.installation, Installation::Done { .. })
    }

    /// What EvolOS started from.
    fn start(&self) -> Option<&DiskInfo> {
        self.disks.iter().find(|disk| disk.is_start)
    }

    fn can_install(&self) -> bool {
        let runs_from_stick = self.start().is_some_and(|disk| disk.inside.is_none());
        runs_from_stick
            && !self.is_installing()
            && !self.is_installed()
            && !self.library.is_loading()
    }

    pub(crate) fn runs_inside(&self) -> bool {
        self.start().is_some_and(|disk| disk.inside.is_some())
    }

    /// The disk with this number, if EvolOS can be installed there now.
    pub(crate) fn installable(&self, number: u32) -> Option<&DiskInfo> {
        let mut disks = self.disks.iter().filter(|_| self.can_install());
        disks.find(|disk| disk.number == number && disks::verdict(disk) == Verdict::Ready)
    }

    /// The question named this disk. If anything about it changed, the answer
    /// does not count.
    pub(crate) fn install(&mut self, asked: DiskInfo) {
        let is_same = self.installable(asked.number) == Some(&asked);
        let Some(inside) = asked.inside.filter(|_| is_same) else {
            return;
        };
        let name = asked.name.clone();
        self.installation = Installation::Runs { name, percent: 0 };
        self.effects.push(Effect::Install(ChosenDisk {
            number: inside.number,
            bytes: asked.bytes,
            name: asked.name,
        }));
    }

    /// Takes the question back if it is about a disk that is not the same now.
    pub(crate) fn check_install_question(&mut self) {
        if let Some(Question::Install(asked)) = &self.question
            && self.installable(asked.number) != Some(asked)
        {
            self.question = None;
        }
    }

    /// Where EvolOS runs, in a few words.
    pub(crate) fn place(&self) -> &'static str {
        match self.installation {
            Installation::Runs { .. } => "Installing on a disk",
            Installation::Done { .. } => "Installed on a disk",
            _ if self.runs_inside() => "A disk of this PC",
            _ => "The stick",
        }
    }

    /// The title and the text.
    pub(crate) fn install_question(&self, disk: &DiskInfo) -> (String, String) {
        let bytes = size(disk.bytes);
        let loss = match disk.content {
            DiskContent::Windows => {
                format!("This erases the whole disk of {bytes}, with Windows and every file on it.")
            }
            DiskContent::Linux => {
                format!("This erases the whole disk of {bytes}, with Linux and every file on it.")
            }
            DiskContent::Data => {
                format!("This erases the whole disk of {bytes} and every file on it.")
            }
            DiskContent::Empty => {
                format!("This erases the whole disk of {bytes}. EvolOS found nothing on it.")
            }
            DiskContent::Unknown => format!(
                "This erases the whole disk of {bytes}. EvolOS cannot read what is on it, so \
                 there may be files."
            ),
        };
        let copied = match self.keys.state {
            KeysState::Unknown | KeysState::NoFile => {
                "Your settings, views, drivers and models are copied to it."
            }
            _ => {
                "Your settings, views, drivers and models are copied to it, and so is the locked \
                 file with your keys."
            }
        };
        let text = format!("{loss} Nobody can bring that back.\n\n{copied}");
        (format!("Install EvolOS on {}?", disk.name), text)
    }

    pub(crate) fn draw_place(&self, scene: &mut Scene<Action>, flow: &mut Flow) {
        let text = match self.start() {
            Some(DiskInfo {
                inside: Some(_),
                name,
                ..
            }) => format!("EvolOS runs from {name}. What you save stays on this disk."),
            Some(_) if self.is_installing() || self.is_installed() => {
                "EvolOS runs from the stick.".into()
            }
            Some(_) => "EvolOS runs from the stick. You can install it on a disk of this PC, and \
                        then it starts without the stick."
                .into(),
            None => "EvolOS is looking for what it started from. Until it finds that, it cannot \
                     be installed on a disk."
                .into(),
        };
        flow.add(|at| scene.body(at, &text));
        self.draw_installation(scene, flow);
        if self.disks.is_empty() {
            flow.add(|at| scene.note(at, "No disk was found so far."));
            return;
        }
        flow.apart(|at| scene.heading(at, 3, "Disks of this PC"));
        if self.library.is_loading() && !self.is_installing() {
            let text = "You can install EvolOS as soon as the model is loaded.";
            flow.near(|at| scene.note(at, text));
        } else if self.can_install() {
            let is_ready = |disk| disks::verdict(disk) == Verdict::Ready;
            let text = if self.disks.iter().any(is_ready) {
                "Installing erases the whole disk that you choose. The others stay as they are."
                    .into()
            } else {
                format!(
                    "EvolOS needs an NVMe disk of at least {} inside this PC, and there is none.",
                    size(LEAST)
                )
            };
            flow.near(|at| scene.note(at, &text));
        }
        let rows: Vec<(String, String)> = self
            .disks
            .iter()
            .map(|disk| {
                let is_known = disk.bytes != 0;
                let bytes = is_known.then(|| size(disk.bytes));
                (bytes.unwrap_or_default(), disks::reason(disk))
            })
            .collect();
        let entries: Vec<Entry<Action>> = self
            .disks
            .iter()
            .zip(&rows)
            .map(|(disk, (bytes, reason))| {
                let action = Action::Install(disk.number);
                let button = Button::new(Some(action), "Install", Look::Outlined);
                Entry {
                    title: &disk.name,
                    detail: reason,
                    trailing: bytes,
                    badge: match disks::verdict(disk) {
                        Verdict::Start => Some((Tone::Info, "In use")),
                        Verdict::Ready => None,
                        _ => Some((Tone::Plain, "Not suitable")),
                    },
                    button: self.installable(disk.number).map(|_| button),
                    ..Entry::default()
                }
            })
            .collect();
        flow.near(|at| scene.list(at, &entries));
    }

    fn draw_installation(&self, scene: &mut Scene<Action>, flow: &mut Flow) {
        match &self.installation {
            Installation::None => {}
            Installation::Runs { name, percent } => {
                let label = format!("Installing on {name}");
                let part = f64::from(*percent) / 100.0;
                flow.add(|at| scene.progress(at, &label, part));
                let text = "Leave the stick plugged in and this PC switched on. You can go on \
                            working.";
                flow.near(|at| scene.note(at, text));
            }
            Installation::Done { name } => {
                let title = format!("EvolOS is installed on {name}");
                let text = "Take out the stick, then restart. What you change before that stays \
                            only on the stick.";
                flow.add(|at| scene.alert(at, Tone::Success, &title, text));
                let restart = Action::Run(Call::Restart);
                let restart = Button::new(Some(restart), "Restart", Look::Strong);
                flow.near(|at| scene.buttons(at, &[restart]));
            }
            Installation::Failed { name, problem } => {
                let title = format!("EvolOS is not installed on {name}");
                let text = match problem {
                    Some(InstallProblem::TooSmall) => {
                        "The disk is too small for everything on the stick. Nothing on it was \
                         changed."
                    }
                    Some(InstallProblem::Source) => {
                        "The stick could not be read to the end. It still starts EvolOS, so you \
                         can try again."
                    }
                    Some(InstallProblem::Disk) => {
                        "The disk does not keep what is written to it, or it is gone. It may be \
                         damaged."
                    }
                    None => {
                        "The installation stopped. The stick still starts EvolOS, so you can try \
                         again."
                    }
                };
                flow.add(|at| scene.alert(at, Tone::Danger, &title, text));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Section,
        disks::tests::disk,
        state::tests::{SIZES, Screen},
    };
    use evolos_protocol::{KeysEvent, LibraryEvent, ModelState, SettingsEvent, keys};

    const LARGE: u64 = 500_000_000_000;

    fn screen() -> Screen {
        let mut screen = Screen::full();
        let mut stick = disk(9, 64_000_000_000, DiskContent::Data);
        (stick.is_start, stick.inside) = (true, None);
        screen.setup.settings(SettingsEvent::Disk(stick));
        screen.open(Section::Place);
        screen.setup.take_effects();
        screen
    }

    fn chosen(number: u32) -> Effect {
        Effect::Install(ChosenDisk {
            number,
            bytes: LARGE,
            name: format!("Disk {number}"),
        })
    }

    fn agreed() -> Screen {
        let mut screen = screen();
        screen.click(Action::Install(1));
        screen.click(Action::Agree);
        assert_eq!(screen.caused(), [chosen(1)]);
        screen
    }

    #[test]
    fn only_a_clear_yes_installs() {
        let mut screen = screen();
        assert!(!screen.is_shown(Action::Install(9)), "EvolOS runs from it");
        for key in [keys::ENTER, keys::ESCAPE] {
            screen.click(Action::Install(1));
            assert_eq!(screen.setup.focus, Some(Action::Cancel));
            screen.press(key);
            assert_eq!(screen.setup.question, None);
        }
        assert_eq!(screen.caused(), []);
        assert!(!screen.setup.is_installing());

        screen.click(Action::Install(1));
        screen.click(Action::Agree);
        assert_eq!(screen.caused(), [chosen(1)], "and no other disk");
        for number in [1, 2, 9] {
            assert!(!screen.is_shown(Action::Install(number)));
            screen.setup.act(Action::Install(number));
            screen.setup.act(Action::Agree);
        }
        assert_eq!(screen.caused(), [], "once is enough");
    }

    #[test]
    fn the_question_names_the_disk_and_what_is_lost() {
        let mut screen = screen();
        let ask = |screen: &Screen, content| {
            let disk = disk(1, LARGE, content);
            screen.setup.install_question(&disk)
        };
        use DiskContent::*;
        for (content, expected) in [
            (Windows, "with Windows and every file"),
            (Linux, "with Linux and every file"),
            (Data, "and every file"),
            (Empty, "found nothing on it"),
            (Unknown, "cannot read what is on it"),
        ] {
            let (title, text) = ask(&screen, content);
            assert_eq!(title, "Install EvolOS on Disk 1?");
            assert!(text.contains(expected), "{text}");
            assert!(text.contains("erases the whole disk of 500 GB"), "{text}");
            assert!(!text.contains("keys"), "there are none");
        }
        screen.setup.keys(KeysEvent::State(KeysState::Locked));
        let (_, text) = ask(&screen, Empty);
        assert!(text.contains("the locked file with your keys"), "{text}");
    }

    #[test]
    fn a_disk_that_changed_needs_a_new_question() {
        let mut other = disk(1, LARGE, DiskContent::Data);
        let gone = SettingsEvent::DiskGone { number: 1 };
        for event in [SettingsEvent::Disk(other.clone()), gone] {
            let mut screen = screen();
            screen.click(Action::Install(1));
            screen.setup.settings(event);
            assert_eq!(screen.setup.question, None);
            screen.setup.act(Action::Agree);
            assert_eq!(screen.caused(), []);
        }
        let mut screen = screen();
        screen.click(Action::Install(1));
        screen.setup.settings_connected();
        assert_eq!(screen.setup.question, None);
        screen.setup.take_effects();

        other.name = "Another one".into();
        screen.setup.install(other);
        assert_eq!(screen.caused(), []);
    }

    #[test]
    fn evolos_has_to_run_from_a_known_stick() {
        let mut screen = screen();
        assert_eq!(screen.setup.place(), "The stick");
        let mut start = disk(9, LARGE, DiskContent::Data);
        start.is_start = true;
        screen.setup.settings(SettingsEvent::Disk(start));
        assert_eq!(screen.setup.place(), "A disk of this PC");
        assert!(!screen.is_shown(Action::Install(1)));
        let gone = SettingsEvent::DiskGone { number: 9 };
        screen.setup.settings(gone);
        assert!(!screen.is_shown(Action::Install(1)));
        assert_eq!(screen.setup.installable(1), None);
    }

    #[test]
    fn a_model_is_loaded_first() {
        let mut screen = screen();
        let id = "large".into();
        let state = ModelState::Loading { done: 1 };
        screen.setup.library(LibraryEvent::State { id, state });
        assert!(screen.setup.library.is_loading());
        assert!(!screen.is_shown(Action::Install(1)));
    }

    #[test]
    fn the_view_follows_the_installer() {
        let mut screen = agreed();
        screen.setup.settings(SettingsEvent::DiskGone { number: 1 });
        for percent in [0, 42, 99, u8::MAX] {
            screen
                .setup
                .install_event(InstallEvent::Progress { percent });
            assert!(screen.setup.is_installing());
            for size in SIZES {
                screen.size = size;
                screen.draw();
            }
        }
        screen.size = (1024, 768);
        screen.setup.install_event(InstallEvent::Done);
        screen.setup.install_lost();
        screen.setup.installer(CellState::Failed);
        assert!(screen.setup.is_installed(), "the last message counts");
        assert!(!screen.is_shown(Action::Install(2)));
        let restart = Action::Run(Call::Restart);
        assert_eq!(screen.click(restart), Some(restart));
    }

    #[test]
    fn a_failure_can_be_repeated() {
        for problem in [
            InstallProblem::Source,
            InstallProblem::TooSmall,
            InstallProblem::Disk,
        ] {
            let mut screen = agreed();
            let event = InstallEvent::Failed(problem);
            screen.setup.install_event(event);
            assert!(!screen.setup.is_installing() && !screen.setup.is_installed());
            assert!(screen.is_shown(Action::Install(1)));
        }
        let mut lost = agreed();
        lost.setup.install_lost();
        let mut broken = agreed();
        broken.setup.installer(CellState::Running);
        assert!(broken.setup.is_installing());
        broken.setup.installer(CellState::NotNeeded);
        assert!(broken.setup.is_installing(), "its last message may follow");
        broken.setup.installer(CellState::Failed);
        for mut screen in [lost, broken] {
            assert!(screen.is_shown(Action::Install(2)));
            screen.click(Action::Install(2));
            screen.click(Action::Agree);
            assert_eq!(screen.caused(), [chosen(2)]);
        }
    }

    #[test]
    fn a_view_that_started_again_shows_the_installation() {
        let mut screen = screen();
        screen.setup.install_event(InstallEvent::Done);
        assert!(!screen.setup.is_installed(), "nobody asked for it");
        screen.setup.install_connected();
        assert!(screen.setup.is_installing());
        assert!(!screen.is_shown(Action::Install(1)));
        screen.setup.install_event(InstallEvent::Done);
        assert!(screen.setup.is_installed());
    }
}
