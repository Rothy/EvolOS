//! Makes tasks of what is wrong with a sensor or a group. One cause makes one task, and it
//! closes by itself, see docs/adr/0059-monitoring-and-tasks.md

use alloc::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    format,
    string::String,
    vec,
    vec::Vec,
};
use core::time::Duration;
use evolos_protocol::{NewTask, TaskEvent, TaskRequest, TaskTag, ThingId, Use, Watched};

use crate::groups::GroupFinding;

/// A router that starts again makes no work for a person.
const AWAY: Duration = Duration::from_secs(30 * 60);
const NOTHING_REACHED: &str = "away";

/// What the watch of one sensor says about its tasks.
pub struct Finding<'a> {
    pub sensor: &'a ThingId,
    pub what_for: Use,
    /// The name of the device.
    pub from: &'a str,
    pub watched: Watched,
}

/// What can be wrong with one sensor.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Value,
    Silent,
    Unproven,
    Gone,
}

/// What the findings say about all tasks.
#[derive(Default)]
struct Causes {
    wanted: BTreeMap<String, NewTask>,
    /// Nobody can say whether these are gone.
    unclear: BTreeSet<String>,
}

impl Causes {
    /// Without anything reached, this is the cause and nothing else.
    fn away(&mut self, since: Duration, now: Duration) {
        let ago = now.saturating_sub(since);
        if ago >= AWAY {
            let key = NOTHING_REACHED.into();
            self.wanted.insert(key, nothing_reached(ago));
        } else {
            self.unclear.insert(NOTHING_REACHED.into());
        }
    }

    fn sensor(&mut self, finding: &Finding, now: Duration) {
        for kind in [Kind::Value, Kind::Silent, Kind::Unproven, Kind::Gone] {
            let key = key(finding.sensor, kind);
            match since(kind, finding.watched, now) {
                Some(ago) => {
                    let task = task(key.clone(), kind, finding, ago);
                    self.wanted.insert(key, task);
                }
                None if is_over(kind, finding.watched) => {}
                None => _ = self.unclear.insert(key),
            }
        }
        if let Watched::Away { since } = finding.watched {
            self.away(since, now);
        }
    }

    /// That something is open is no task, because its alert ends by itself.
    fn group(&mut self, finding: &GroupFinding, now: Duration) {
        let health = &finding.health;
        let key = format!("group/{}/silent", finding.number);
        if let Some(since) = health.silent {
            let ago = now.saturating_sub(since);
            let task = group_task(key.clone(), &finding.name, SILENT_CONTACT, ago);
            self.wanted.insert(key, task);
        } else if !health.is_seen {
            self.unclear.insert(key);
        }
        let key = format!("group/{}/gone", finding.number);
        if finding.is_gone {
            let task = group_task(key.clone(), &finding.name, GONE_MEMBER, Duration::ZERO);
            self.wanted.insert(key, task);
        } else if !finding.knows_members {
            self.unclear.insert(key);
        }
        if let Some(since) = health.away {
            self.away(since, now);
        }
    }
}

#[derive(Default)]
pub struct Chores {
    is_ready: bool,
    /// The keys of the tasks whose reason is not gone.
    open: BTreeSet<String>,
    /// There was no room for these. They come again once another one closes.
    refused: BTreeSet<String>,
    leaving: VecDeque<TaskRequest>,
}

impl Chores {
    /// The cell with the tasks begins to say which ones there are.
    pub fn connected(&mut self) {
        *self = Chores::default();
    }

    pub fn hear(&mut self, event: TaskEvent) {
        match event {
            TaskEvent::Known { key, .. } => _ = self.open.insert(key),
            TaskEvent::Ready => self.is_ready = true,
            TaskEvent::Refused { key, .. } => {
                self.open.remove(&key);
                self.refused.insert(key);
            }
        }
    }

    pub fn next(&mut self) -> Option<TaskRequest> {
        self.leaving.pop_front()
    }

    /// Compares the tasks with how it goes. Without a proof that a reason is gone,
    /// such as right after a start, its task stays.
    pub fn look<'a>(
        &mut self,
        sensors: impl Iterator<Item = Finding<'a>>,
        groups: Vec<GroupFinding>,
        now: Duration,
    ) {
        if !self.is_ready {
            return;
        }
        let mut causes = Causes::default();
        sensors.for_each(|finding| causes.sensor(&finding, now));
        groups.iter().for_each(|finding| causes.group(finding, now));
        let Causes { wanted, unclear } = causes;
        let is_needed = |key: &String| wanted.contains_key(key) || unclear.contains(key);
        let over = self.open.iter().filter(|key| !is_needed(key));
        for key in over.cloned().collect::<VecDeque<_>>() {
            self.open.remove(&key);
            self.refused.clear();
            self.leaving.push_back(TaskRequest::Close { key });
        }
        self.refused.retain(|key| wanted.contains_key(key));
        for (key, task) in wanted {
            if !self.refused.contains(&key) && self.open.insert(key) {
                self.leaving.push_back(TaskRequest::Put(task));
            }
        }
    }
}

fn key(sensor: &ThingId, kind: Kind) -> String {
    let owner = u128::from_be_bytes(sensor.owner);
    let kind = match kind {
        Kind::Value => "value",
        Kind::Silent => "silent",
        Kind::Unproven => "unproven",
        Kind::Gone => "gone",
    };
    format!("{owner:032x}/{}/{kind}", sensor.name)
}

/// How long this has been wrong, if it is.
fn since(kind: Kind, watched: Watched, now: Duration) -> Option<Duration> {
    match (kind, watched) {
        (Kind::Value, Watched::Alert { since }) | (Kind::Silent, Watched::Silent { since }) => {
            Some(now.saturating_sub(since))
        }
        (Kind::Unproven, Watched::Unproven) | (Kind::Gone, Watched::Gone) => Some(Duration::ZERO),
        _ => None,
    }
}

/// Whether this says that the reason is gone.
fn is_over(kind: Kind, watched: Watched) -> bool {
    match watched {
        Watched::Well => true,
        // There are new values, but they are not good yet.
        Watched::Beyond { .. } | Watched::Alert { .. } | Watched::Settling { .. } => {
            kind != Kind::Value
        }
        Watched::New | Watched::Silent { .. } | Watched::Away { .. } | Watched::Unproven => {
            kind == Kind::Gone
        }
        // Nobody can do anything about the rest any more.
        Watched::Gone => true,
    }
}

fn nothing_reached(ago: Duration) -> NewTask {
    NewTask {
        key: NOTHING_REACHED.into(),
        title: "Find out why EvolOS reaches no device".into(),
        text: "Nothing is watched until it does.".into(),
        step: "Is there a power cut, or is the Wi-Fi off?".into(),
        thing: String::new(),
        tags: vec![TaskTag::Operator],
        ago,
        until: None,
    }
}

fn task(key: String, kind: Kind, finding: &Finding, ago: Duration) -> NewTask {
    let (title, text, step) = match kind {
        Kind::Value => about_value(finding.what_for),
        Kind::Silent => about_silence(finding.what_for),
        Kind::Unproven => (
            "Update a device that watches something",
            "Its firmware is too old to say when a value was measured. So EvolOS cannot notice if \
             the sensor stops.",
            "Open the page of the device and update it.",
        ),
        Kind::Gone => (
            "Decide about a sensor without a device",
            "Its device was removed, or nobody accepted its new functions. So nothing is watched \
             there.",
            "Look at the page of the device, or remove the card of the sensor in Automation.",
        ),
    };
    NewTask {
        key,
        title: title.into(),
        text: text.into(),
        step: step.into(),
        thing: finding.from.into(),
        tags: vec![TaskTag::Operator],
        ago,
        until: None,
    }
}

type Words = (&'static str, &'static str, &'static str);

/// The name of the group stands beside it.
const SILENT_CONTACT: Words = (
    "Check a contact of a group",
    "EvolOS has not heard from it for a while. Nobody notices now if something is open there.",
    "Open the group in Automation to see which one it is. Has it power, and does the Wi-Fi reach \
     it?",
);
const GONE_MEMBER: Words = (
    "Decide about a group that misses something",
    "Something in it does not exist any more. EvolOS still watches the rest.",
    "Open the group in Automation and take out what is gone.",
);

fn group_task(key: String, name: &str, (title, text, step): Words, ago: Duration) -> NewTask {
    NewTask {
        key,
        title: title.into(),
        text: text.into(),
        step: step.into(),
        thing: name.into(),
        tags: vec![TaskTag::Operator],
        ago,
        until: None,
    }
}

const fn about_value(what_for: Use) -> Words {
    match what_for {
        Use::Freezer => (
            "Look after the freezer",
            "It was too warm inside for a while.",
            "Is its door closed, and does it have power? Look at the food too.",
        ),
        Use::Fridge => (
            "Look after the fridge",
            "It was too warm inside for a while.",
            "Is its door closed, and does it have power? Look at the food too.",
        ),
        Use::Room | Use::Outside | Use::Other => (
            "Look after a cold room",
            "It was so cold there that water pipes can freeze.",
            "Are the windows closed, and is the heating on?",
        ),
    }
}

const fn about_silence(what_for: Use) -> Words {
    let step = "Has it power, and does the Wi-Fi reach it?";
    match what_for {
        Use::Freezer => (
            "Check the sensor in the freezer",
            "It sends no new values. Nobody notices now if the freezer gets warm.",
            step,
        ),
        Use::Fridge => (
            "Check the sensor in the fridge",
            "It sends no new values. Nobody notices now if the fridge gets warm.",
            step,
        ),
        Use::Room | Use::Outside | Use::Other => (
            "Check the sensor in a room",
            "It sends no new values. Nobody notices now if it gets very cold there.",
            step,
        ),
    }
}

#[cfg(test)]
mod tests {
    use evolos_protocol::{
        MAX_TASK_KEY, MAX_TASK_STEP, MAX_TASK_TEXT, MAX_TASK_TITLE, TaskProblem, TaskState,
    };
    use std::string::ToString;

    use super::*;
    use crate::windows::Health;

    const fn at(minutes: u64) -> Duration {
        Duration::from_secs(minutes * 60)
    }

    const NOW: Duration = at(100);

    /// The tasks as the other cell keeps them.
    #[derive(Default)]
    struct Home {
        chores: Chores,
        groups: Vec<GroupFinding>,
        titles: BTreeMap<String, String>,
    }

    impl Home {
        fn ready() -> Home {
            let mut home = Home::default();
            home.chores.hear(TaskEvent::Ready);
            home
        }

        /// One sensor for each state.
        fn look(&mut self, states: &[Watched]) -> Vec<String> {
            let ids: Vec<ThingId> = (0..states.len()).map(|at| id(at as u8)).collect();
            let findings = ids.iter().zip(states).map(|(sensor, watched)| Finding {
                sensor,
                what_for: Use::Freezer,
                from: "Board",
                watched: *watched,
            });
            self.chores.look(findings, self.groups.clone(), NOW);
            while let Some(request) = self.chores.next() {
                match request {
                    TaskRequest::Put(task) => {
                        assert!(task.key.len() <= MAX_TASK_KEY && !task.title.is_empty());
                        self.titles.insert(task.key, task.title);
                    }
                    TaskRequest::Close { key } => {
                        assert!(self.titles.remove(&key).is_some(), "it was there: {key}");
                    }
                }
            }
            self.titles.values().cloned().collect()
        }

        /// EvolOS starts again, and the tasks are still there.
        fn start_again(self) -> Home {
            let mut chores = Chores::default();
            for key in self.titles.keys().cloned() {
                let state = TaskState::Done;
                chores.hear(TaskEvent::Known { key, state });
            }
            chores.hear(TaskEvent::Ready);
            Home { chores, ..self }
        }
    }

    fn id(owner: u8) -> ThingId {
        ThingId {
            owner: [owner; 16],
            name: "5F:temperature".into(),
        }
    }

    const ALERT: Watched = Watched::Alert { since: at(50) };
    const SILENT: Watched = Watched::Silent { since: at(50) };

    #[test]
    fn a_cause_is_one_task_until_it_is_gone() {
        let mut home = Home::ready();
        assert!(home.look(&[Watched::Well]).is_empty());
        assert_eq!(home.look(&[ALERT]), ["Look after the freezer"]);
        assert_eq!(home.look(&[ALERT]).len(), 1);
        assert_eq!(
            home.look(&[Watched::Beyond { since: at(50) }]).len(),
            1,
            "not well yet"
        );
        assert!(home.look(&[Watched::Well]).is_empty());
        assert_eq!(home.look(&[SILENT]), ["Check the sensor in the freezer"]);
        assert!(
            home.look(&[Watched::Beyond { since: at(99) }]).is_empty(),
            "it sends again"
        );
        for (watched, title) in [
            (Watched::Gone, "Decide about a sensor without a device"),
            (Watched::Unproven, "Update a device that watches something"),
        ] {
            assert_eq!(home.look(&[watched]), [title]);
        }
        assert!(
            home.look(&[]).is_empty(),
            "nobody wants to know it any more"
        );
    }

    #[test]
    fn a_start_closes_nothing_that_nobody_has_looked_at_yet() {
        let mut home = Home::ready();
        home.look(&[ALERT, SILENT]);
        let mut home = home.start_again();
        assert_eq!(home.look(&[Watched::New, Watched::New]).len(), 2);
        let away = Watched::Away { since: at(99) };
        assert_eq!(home.look(&[away, away]).len(), 2);
        assert_eq!(home.look(&[Watched::Well, SILENT]).len(), 1);
        assert!(home.look(&[Watched::Well, Watched::Well]).is_empty());
    }

    #[test]
    fn forty_devices_without_a_network_are_one_task() {
        let mut home = Home::ready();
        assert!(home.look(&[Watched::Away { since: at(71) }; 40]).is_empty());
        let all = home.look(&[Watched::Away { since: at(70) }; 40]);
        assert_eq!(all, ["Find out why EvolOS reaches no device"]);
        assert!(home.look(&[Watched::Well; 40]).is_empty());
    }

    #[test]
    fn nothing_is_said_before_it_is_known_what_there_is() {
        let mut home = Home::default();
        assert!(home.look(&[ALERT]).is_empty());
        home.chores.hear(TaskEvent::Ready);
        assert_eq!(home.look(&[ALERT]).len(), 1);
        home.chores.connected();
        home.titles.clear();
        assert!(home.look(&[ALERT]).is_empty());
    }

    #[test]
    fn without_room_it_waits_until_another_one_closes() {
        let mut home = Home::ready();
        home.look(&[ALERT, ALERT]);
        let key = home.titles.pop_last().unwrap().0;
        let problem = TaskProblem::Full;
        home.chores.hear(TaskEvent::Refused { key, problem });
        assert_eq!(home.look(&[ALERT, ALERT]).len(), 1);
        assert_eq!(
            home.look(&[Watched::Well, ALERT]).len(),
            1,
            "now there is room"
        );
        assert_eq!(
            home.titles.keys().next().unwrap(),
            &super::key(&id(1), Kind::Value)
        );
    }

    /// One group that is told.
    fn group(is_gone: bool, health: Health) -> Vec<GroupFinding> {
        let finding = GroupFinding {
            number: 7,
            name: "Downstairs".into(),
            is_gone,
            knows_members: true,
            health,
        };
        vec![finding]
    }

    fn seen() -> Health {
        Health {
            is_seen: true,
            ..Health::default()
        }
    }

    #[test]
    fn a_group_has_a_task_for_each_cause_and_none_for_an_open_window() {
        let mut home = Home::ready();
        let alert = Some(at(50));
        home.groups = group(false, Health { alert, ..seen() });
        assert!(home.look(&[]).is_empty(), "it ends by itself");
        // One does not hide the other.
        let silent = Health {
            alert,
            silent: alert,
            ..Health::default()
        };
        home.groups = group(true, silent);
        let both = [GONE_MEMBER.0, SILENT_CONTACT.0];
        assert_eq!(home.look(&[]), both);

        // Right after a start, nobody has looked yet.
        let mut home = home.start_again();
        home.groups = group(false, Health::default());
        home.groups[0].knows_members = false;
        assert_eq!(home.look(&[]), both);
        home.groups = group(false, Health::default());
        assert_eq!(home.look(&[]), [SILENT_CONTACT.0]);
        home.groups = group(false, seen());
        assert!(home.look(&[]).is_empty());

        home.groups = group(true, seen());
        assert_eq!(home.look(&[]).len(), 1);
        home.groups.clear();
        assert!(home.look(&[]).is_empty(), "nobody wants to hear of it");
    }

    #[test]
    fn without_a_network_sensors_and_groups_are_one_task() {
        let mut home = Home::ready();
        let since = at(70);
        let away = Some(since);
        home.groups = group(false, Health { away, ..seen() });
        let title = ["Find out why EvolOS reaches no device"];
        assert_eq!(home.look(&[Watched::Away { since }]), title);
        assert_eq!(home.look(&[]), title);
        home.groups = group(false, seen());
        assert!(home.look(&[]).is_empty());
    }

    #[test]
    fn all_texts_of_groups_have_room() {
        let name = "x".repeat(evolos_protocol::MAX_GROUP_NAME);
        for words in [SILENT_CONTACT, GONE_MEMBER] {
            let key = format!("group/{}/silent", u32::MAX);
            let task = group_task(key, &name, words, NOW);
            assert!(task.key.len() <= MAX_TASK_KEY && task.title.len() <= MAX_TASK_TITLE);
            assert!(task.text.len() <= MAX_TASK_TEXT && task.step.len() <= MAX_TASK_STEP);
            assert!(task.thing.len() <= evolos_protocol::MAX_TASK_THING);
        }
    }

    #[test]
    fn all_texts_have_room() {
        for what_for in [
            Use::Freezer,
            Use::Fridge,
            Use::Room,
            Use::Outside,
            Use::Other,
        ] {
            for kind in [Kind::Value, Kind::Silent, Kind::Unproven, Kind::Gone] {
                let sensor = ThingId {
                    owner: [0xFF; 16],
                    name: "x".repeat(evolos_device::MAX_NAME),
                };
                let finding = Finding {
                    sensor: &sensor,
                    what_for,
                    from: "Board",
                    watched: ALERT,
                };
                let task = task(super::key(&sensor, kind), kind, &finding, NOW);
                assert!(task.key.len() <= MAX_TASK_KEY && task.title.len() <= MAX_TASK_TITLE);
                assert!(task.text.len() <= MAX_TASK_TEXT && task.step.len() <= MAX_TASK_STEP);
                assert_eq!(task.thing, "Board".to_string());
            }
        }
    }
}
