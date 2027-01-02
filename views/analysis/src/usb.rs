//! What appears at USB while a person connects the old device to this PC.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_elements::{
    content::Tone,
    flow::Flow,
    list::Entry,
    scene::{Button, Look},
};
use evolos_protocol::{AnalysisRequest, AnalysisStep as Step, MAX_TEXT};
use evolos_setup::hardware::sections;

use crate::{Action, Analysis, view::Scene};

/// The parts of the report without devices at USB.
const OTHERS: [&str; 3] = ["This PC", "Problems", "Disks"];
/// What EvolOS does with a device can come later than the device.
const USE: &str = ", used as ";
/// A report comes up to three seconds after the device that it is about, and the
/// devices of a PC arrive one after the other.
const QUIET: Duration = Duration::from_secs(6);

#[derive(Default)]
pub(crate) struct Usb {
    /// A line for each device there. `None` before the first report.
    now: Option<Vec<String>>,
    /// What was there when the page began and was not unplugged since.
    before: Option<Vec<String>>,
    /// The page is from before the PC started. The devices of this PC still
    /// arrive then, and none of them is new.
    settles: bool,
    /// Since when a person has seen the page without another report.
    quiet_since: Option<Duration>,
}

impl Usb {
    /// From now on, it matters what appears.
    pub fn begin(&mut self, is_restored: bool) {
        self.before = self.now.clone();
        self.settles = is_restored;
        self.quiet_since = None;
    }

    fn tick(&mut self, now: Duration, is_shown: bool) {
        if !self.settles || !is_shown || self.now.is_none() {
            self.quiet_since = None;
            return;
        }
        let since = *self.quiet_since.get_or_insert(now);
        self.settles = now < since + QUIET;
    }

    fn set(&mut self, now: Vec<String>) {
        self.quiet_since = None;
        match &mut self.before {
            _ if self.settles => self.before = Some(now.clone()),
            Some(before) => before.retain(|old| now.iter().any(|new| device(new) == device(old))),
            None => self.before = Some(now.clone()),
        }
        self.now = Some(now);
    }

    /// What appeared, as far as it fits into one message.
    pub fn seen(&self) -> Vec<&str> {
        let before = self.before.as_deref().unwrap_or_default();
        let is_new = |line: &&str| before.iter().all(|old| device(old) != device(line));
        let mut room = MAX_TEXT;
        let now = self.now.iter().flatten().map(String::as_str);
        let fits = |line: &&str| {
            let is_enough = line.len() < room;
            room = room.saturating_sub(line.len() + 1);
            is_enough
        };
        now.filter(is_new).take_while(fits).collect()
    }
}

fn device(line: &str) -> &str {
    line.split_once(USE).map_or(line, |(device, _)| device)
}

/// Whether this part of a line is a place such as "USB 1-3.2".
fn is_place(part: &str) -> bool {
    let place = part.strip_prefix("USB ").and_then(|it| it.split_once('-'));
    place.is_some_and(|(controller, _)| controller.parse::<u8>().is_ok())
}

impl Analysis {
    /// With the steady clock, and whether a person sees the view.
    pub fn tick(&mut self, now: Duration, is_shown: bool) {
        self.usb.tick(now, is_shown && self.state.step == Step::Usb);
    }

    /// Until the view changes by itself, while a person sees it.
    pub fn rest(&self, now: Duration) -> Option<Duration> {
        let since = self.usb.quiet_since.filter(|_| self.usb.settles)?;
        Some((since + QUIET).saturating_sub(now))
    }

    /// The report about the devices in and at this PC.
    pub fn set_hardware(&mut self, report: &str) {
        let parts = sections(report).filter(|(heading, _)| !OTHERS.contains(heading));
        let lines = parts.flat_map(|(_, lines)| lines);
        let at_usb = lines.filter(|(_, detail)| detail.split(", ").any(is_place));
        let lines = at_usb.map(|(kind, detail)| format!("{kind}: {detail}"));
        self.usb.set(lines.collect());
    }

    pub(crate) fn take_seen(&mut self) {
        let seen = self.usb.seen().join("\n");
        if !seen.is_empty() {
            self.tell(AnalysisRequest::Seen(seen));
        }
    }

    pub(crate) fn usb_buttons(&self) -> Vec<Button<'static, Action>> {
        let cannot = (Action::CannotConnect, "I cannot connect it", Look::Outlined);
        let button = |(action, label, look)| Button::new(Some(action), label, look);
        if self.usb.settles {
            return [button(cannot)].into();
        }
        let (action, label, look) = match self.usb.seen().is_empty() {
            true => (Action::NothingAppears, "Nothing appears", Look::Outlined),
            false => (Action::Take, "Show it to the AI", Look::Strong),
        };
        [(action, label, look), cannot].map(button).into()
    }

    pub(crate) fn draw_usb(&self, scene: &mut Scene, flow: &mut Flow) {
        flow.add(|at| scene.heading(at, 2, "Connect it to this PC"));
        flow.near(|at| scene.body(at, &self.task));
        let seen = self.usb.seen();
        if self.usb.settles {
            let text = "EvolOS still looks at what is connected to this PC. Connect your device \
                        after that.";
            flow.add(|at| scene.alert(at, Tone::Info, "One moment", text));
        } else if seen.is_empty() {
            let text = "EvolOS shows here what appears. Some cables only charge, so try another \
                        one if nothing comes. If the device is connected already, unplug it, wait \
                        five seconds and plug it in again.";
            flow.add(|at| scene.alert(at, Tone::Info, "Nothing new yet", text));
        } else {
            let entry = |line| str::split_once(line, ": ").unwrap_or((line, ""));
            let lines: Vec<(&str, &str)> = seen.into_iter().map(entry).collect();
            let entries = lines.iter().map(|&(title, detail)| Entry {
                title,
                detail,
                ..Entry::default()
            });
            let entries: Vec<Entry<Action>> = entries.collect();
            flow.add(|at| scene.heading(at, 3, "This appeared"));
            flow.near(|at| scene.list(at, &entries));
            let text = format!(
                "This is what the device says about itself. It goes to {} only if you select \
                 \"Show it to the AI\".",
                self.model
            );
            flow.near(|at| scene.note(at, &text));
        }
        let text = "Leave the device closed for this, and use a cable that fits without force.";
        flow.add(|at| scene.note(at, text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Order, tests::*};

    const PLAYER: &str = "Other device: Player, 0451:6141, class ff0000, USB 1-2";
    const DISK: &str = "Disk: Player, 0451:d022, class 080650, USB 1-2";

    fn connecting(before: &[&str]) -> Analysis {
        let mut view = at(Step::Photo);
        view.set_hardware(&report(before));
        go_to(&mut view, Step::Usb);
        view
    }

    /// A person looks until nothing arrives any more.
    fn settle(view: &mut Analysis) {
        view.tick(Duration::ZERO, true);
        view.tick(QUIET, true);
    }

    fn seen(line: &str) -> [Order; 1] {
        [Order::Tell(AnalysisRequest::Seen(line.into()))]
    }

    #[test]
    fn only_what_is_new_goes_to_the_ai_after_a_yes() {
        let mut view = connecting(&[]);
        assert!(words(&mut view, SIZE).contains("Nothing new yet"));
        assert!(!actions(&mut view).contains(&Action::Take));
        view.set_hardware(&report(&[PLAYER]));
        let words = words(&mut view, SIZE);
        assert!(words.contains("Player") && words.contains("Strong only if"));
        assert!(!words.contains("Typing") && !words.contains("Sound"));
        assert!(!actions(&mut view).contains(&Action::NothingAppears));
        assert_eq!(view.take_orders(), []);
        assert_eq!(told(&mut view, Action::Take), seen(PLAYER));
    }

    #[test]
    fn a_device_that_was_there_counts_after_it_was_unplugged() {
        let mut view = connecting(&[PLAYER]);
        assert_eq!(told(&mut view, Action::Take), []);
        // A driver began to use it, so its line is another one.
        view.set_hardware(&report(&[&format!("{PLAYER}, used as disk")]));
        assert_eq!(told(&mut view, Action::Take), []);
        view.set_hardware(&report(&[]));
        view.set_hardware(&report(&[PLAYER]));
        assert_eq!(told(&mut view, Action::Take), seen(PLAYER));
        // With a button held, it says something else about itself.
        go_to(&mut view, Step::Thinking);
        go_to(&mut view, Step::Usb);
        assert_eq!(told(&mut view, Action::Take), []);
        view.set_hardware(&report(&[DISK]));
        assert_eq!(told(&mut view, Action::Take), seen(DISK));
    }

    #[test]
    fn the_first_report_can_come_late() {
        let mut view = at(Step::Usb);
        assert!(view.usb.seen().is_empty());
        settle(&mut view);
        assert!(
            words(&mut view, SIZE).contains("One moment"),
            "no report yet"
        );
        view.set_hardware(&report(&[PLAYER]));
        settle(&mut view);
        assert!(view.usb.seen().is_empty(), "nobody knows since when");
        view.lost();
        view.set_model("Strong".into());
        go_to(&mut view, Step::Usb);
        settle(&mut view);
        view.set_hardware(&report(&[PLAYER, DISK]));
        assert_eq!(view.usb.seen(), [DISK]);
    }

    #[test]
    fn devices_that_arrive_while_the_pc_starts_are_not_new() {
        let mut view = Analysis::default();
        view.set_model("Strong".into());
        view.set_hardware(&report(&[]));
        go_to(&mut view, Step::Usb);
        let seconds = Duration::from_secs;
        view.tick(seconds(1), false);
        assert_eq!(view.rest(seconds(1)), None, "nobody looks");
        // A person is faster than the report with the stick.
        view.open("");
        view.tick(seconds(60), true);
        assert!(words(&mut view, SIZE).contains("One moment"));
        assert!(!actions(&mut view).contains(&Action::NothingAppears));
        assert_eq!(view.rest(seconds(62)), Some(seconds(4)));
        view.set_hardware(&report(&[DISK]));
        assert!(view.usb.seen().is_empty());
        view.tick(seconds(63), true);
        view.tick(seconds(68), true);
        assert!(
            words(&mut view, SIZE).contains("One moment"),
            "it begins again"
        );
        view.tick(seconds(69), true);
        assert!(words(&mut view, SIZE).contains("Nothing new yet"));
        assert_eq!(view.rest(seconds(69)), None);
        view.set_hardware(&report(&[DISK, PLAYER]));
        view.tick(seconds(70), false);
        view.open("");
        view.tick(seconds(71), true);
        assert_eq!(
            view.usb.seen(),
            [PLAYER],
            "it stays when the person comes back"
        );
    }

    #[test]
    fn a_person_can_say_that_it_does_not_work() {
        for (action, words) in [
            (Action::NothingAppears, "Nothing new appears"),
            (Action::CannotConnect, "cannot connect"),
        ] {
            let mut view = connecting(&[]);
            assert!(actions(&mut view).contains(&action));
            let orders = told(&mut view, action);
            let [Order::Tell(AnalysisRequest::Say(said))] = orders.as_slice() else {
                panic!("{orders:?}");
            };
            assert!(said.contains(words));
        }
    }

    #[test]
    fn many_devices_still_fit_into_a_message() {
        let mut view = connecting(&[]);
        let lines: Vec<String> = (1..40).map(|port| format!("{DISK}.{port}")).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        view.set_hardware(&report(&lines));
        let seen = view.usb.seen().join("\n");
        assert!(seen.len() <= MAX_TEXT && seen.lines().count() > 5);
    }
}
