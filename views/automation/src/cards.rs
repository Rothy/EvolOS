//! Draws a card for each device that measures something: the value, one question
//! about what it is for, and how it goes.

use alloc::{format, string::String, vec::Vec};
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    names::{has_letters, small},
    scene::{Button, Look},
};
use evolos_protocol::{DevicesState, Proof, Sensor, Use, Watched};

use crate::{
    alerts::SETTLES,
    sensors::Group,
    state::{Action, Automation},
    view::Scene,
    words::long_ago,
};

const QUESTION: &str = "What is this for?";
/// The answers, in the order of the buttons.
const ANSWERS: [(Use, &str); 5] = [
    (Use::Freezer, "Freezer"),
    (Use::Fridge, "Fridge"),
    (Use::Room, "Room"),
    (Use::Outside, "Outside"),
    (Use::Other, "Something else"),
];
const HOLD: &str = "Hold the sensor in your hand. EvolOS waits until the value rises.";
const PROVEN: &str = "It works. The value rose in your hand.";
const NOT_PROVEN: &str = "The value did not rise. Hold the sensor itself, not its case, and try \
                          again.";
const NOT_SAVED: &str = "EvolOS could not save this. Select it once more.";
const QUIET: &str = "You turned the alerts off. This card still says how it goes.";
const ONLY_HERE: &str = "You see it on the screen of this EvolOS, and only while it is on.";

impl Automation {
    /// The cards that fit the search, from the top.
    pub(crate) fn shown_groups(&self) -> Vec<Group<'_>> {
        let search: String = small(&self.search.text()).collect();
        let words: Vec<&str> = search.split_whitespace().collect();
        self.sensors.groups(&words, fits)
    }

    /// Whether its card asks what it is for. Another EvolOS that watches it asks there.
    pub(crate) fn is_question_open(&self, number: u32, sensor: &Sensor) -> bool {
        let is_open = sensor.what_for.is_none() || self.sensors.is_changing(number);
        is_open && self.devices != DevicesState::Passive
    }

    pub(crate) fn draw_cards(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        for group in self.shown_groups() {
            flow.add(|at| {
                scene.card(at, &title(&group), |scene, at| {
                    self.draw_card(scene, at, &group)
                })
            });
        }
        flow.height()
    }

    fn draw_card(&self, scene: &mut Scene, at: At, group: &Group) -> i32 {
        let mut flow = Flow::new(at);
        if let Some((number, sensor)) = group.main {
            flow.near(|at| scene.heading(at, 1, &value(sensor)));
            if let Some(ago) = self.old(sensor).filter(|_| sensor.what_for.is_none()) {
                flow.near(|at| scene.note(at, &format!("Measured {ago} ago")));
            }
            // Another EvolOS watches it, and is asked there.
            if self.devices != DevicesState::Passive {
                flow.add(|at| self.draw_purpose(scene, at, number, sensor));
            }
        }
        let others = group.others.iter().map(|one| match self.old(one) {
            Some(ago) => format!("{} ({ago} ago)", named(one)),
            None => named(one),
        });
        let others: Vec<String> = others.collect();
        flow.add(|at| scene.note(at, &others.join(", ")));
        flow.height()
    }

    /// How long ago an old value was measured.
    fn old(&self, sensor: &Sensor) -> Option<String> {
        match sensor.watched {
            Watched::Silent { since } => long_ago(since, self.now),
            _ => None,
        }
    }

    fn draw_purpose(&self, scene: &mut Scene, at: At, number: u32, sensor: &Sensor) -> i32 {
        let mut flow = Flow::new(at);
        let is_saving = self.sensors.is_saving(number);
        let is_changing = self.sensors.is_changing(number);
        let may = self.devices == DevicesState::Active && !is_saving;
        let button = |action, label| Button::new(may.then_some(action), label, Look::Outlined);
        if self.sensors.is_not_saved(number) {
            flow.add(|at| scene.alert(at, Tone::Warning, "", NOT_SAVED));
        }
        if self.is_question_open(number, sensor) {
            flow.add(|at| scene.heading(at, 3, QUESTION));
            let mut answers = Vec::from(
                ANSWERS.map(|(what_for, label)| button(Action::Choose(number, what_for), label)),
            );
            if is_changing {
                let back = (!is_saving).then_some(Action::Change(number));
                answers.push(button(Action::End(number), "Stop watching this"));
                answers.push(Button::new(back, "Leave it as it is", Look::Quiet));
            }
            flow.near(|at| scene.buttons(at, &answers));
            if is_saving {
                flow.near(|at| scene.note(at, "Saving"));
            }
            return flow.height();
        }
        if let Some((tone, title, text)) = self.watched(sensor) {
            flow.add(|at| scene.alert(at, tone, title, &text));
        }
        if sensor.watched == Watched::Gone {
            let end = button(Action::End(number), "Remove this card");
            flow.add(|at| scene.buttons(at, &[end]));
            return flow.height();
        }
        if sensor.is_quiet {
            flow.add(|at| scene.body(at, QUIET));
        } else if let Some(promise) = promise(sensor) {
            flow.add(|at| scene.body(at, &promise));
            flow.near(|at| scene.note(at, ONLY_HERE));
        }
        let proof = match sensor.proof {
            Some(Proof::Waiting) => Some((Tone::Info, HOLD)),
            Some(Proof::Works) => Some((Tone::Success, PROVEN)),
            Some(Proof::NotProven) => Some((Tone::Warning, NOT_PROVEN)),
            None => None,
        };
        if let Some((tone, text)) = proof {
            flow.add(|at| scene.alert(at, tone, "", text));
        }
        let mut buttons = Vec::new();
        if sensor.proof != Some(Proof::Waiting) {
            buttons.push(button(Action::Prove(number), "Test the sensor"));
        }
        buttons.push(button(Action::Change(number), "Change"));
        if sensor.limit.is_some() {
            let (is_quiet, label) = if sensor.is_quiet {
                (false, "Turn alerts on")
            } else {
                (true, "Turn alerts off")
            };
            buttons.push(button(Action::Quiet(number, is_quiet), label));
        }
        flow.add(|at| scene.buttons(at, &buttons));
        flow.height()
    }

    /// What a person should know about how it goes. If all is well, the value says
    /// enough.
    pub(crate) fn watched(&self, sensor: &Sensor) -> Option<(Tone, &'static str, String)> {
        let ago = |since| long_ago(since, self.now);
        let what_for = sensor.what_for?;
        Some(match sensor.watched {
            Watched::Well => return None,
            Watched::New => (Tone::Info, "", "The first value is on its way.".into()),
            // One thing after the other: the sensor is in the hand now.
            Watched::Settling { .. } if sensor.proof == Some(Proof::Waiting) => return None,
            Watched::Settling { since } => {
                settling(what_for, self.now.saturating_sub(since) >= SETTLES)
            }
            Watched::Beyond { since } => {
                let text = match ago(since) {
                    Some(time) => format!("{} This began {time} ago.", beyond(what_for)),
                    None => format!("{} This has just begun.", beyond(what_for)),
                };
                (Tone::Info, "", text)
            }
            Watched::Alert { since } => {
                let (title, todo) = reason(what_for);
                let text = match ago(since) {
                    Some(time) => format!("This began {time} ago. {todo}"),
                    None => todo.into(),
                };
                (Tone::Danger, title, text)
            }
            Watched::Silent { since } => {
                let text = match ago(since) {
                    Some(time) => format!(
                        "The last value came {time} ago. Has the sensor power, and does the Wi-Fi \
                         reach it?"
                    ),
                    None => "Has the sensor power, and does the Wi-Fi reach it?".into(),
                };
                (Tone::Warning, "No new values", text)
            }
            Watched::Unproven => (
                Tone::Warning,
                "Nobody knows how old this value is",
                "The firmware of the device is too old to say it. Update it on the page of the \
                 device."
                    .into(),
            ),
            Watched::Gone => (
                Tone::Warning,
                "Nobody watches this any more",
                "Its device was removed, or nobody accepted its new functions. Look at the page \
                 of the device, or remove this card."
                    .into(),
            ),
            Watched::Away { .. } => (
                Tone::Warning,
                "",
                "EvolOS does not reach your devices now, so it cannot watch this.".into(),
            ),
        })
    }
}

fn fits(sensor: &Sensor, word: &str) -> bool {
    let room = sensor.room.as_deref().unwrap_or_default();
    let what_for = sensor.what_for.map_or("", name);
    let texts = [&sensor.what, &sensor.from, room, what_for];
    texts.into_iter().any(|text| has_letters(text, word))
}

pub(crate) fn name(what_for: Use) -> &'static str {
    let found = ANSWERS.iter().find(|(one, _)| *one == what_for);
    found.map_or("", |(_, label)| label)
}

/// What a person called it. The name of the device tells two freezers apart.
fn title(group: &Group) -> String {
    let Some(one) = group.one() else {
        return String::new();
    };
    called(group.main.map_or(one, |(_, sensor)| sensor))
}

fn called(sensor: &Sensor) -> String {
    match sensor.what_for {
        Some(Use::Other) | None => sensor.from.clone(),
        Some(what_for) => format!("{}: {}", name(what_for), sensor.from),
    }
}

/// Only while it is true.
fn promise(sensor: &Sensor) -> Option<String> {
    let is_kept = match sensor.watched {
        Watched::New | Watched::Well | Watched::Beyond { .. } | Watched::Alert { .. } => true,
        // The person has just said it, and hears next how it begins.
        Watched::Settling { .. } => sensor.proof == Some(Proof::Waiting),
        _ => false,
    };
    plan(sensor).filter(|_| is_kept)
}

/// What is told and when, whether or not it is watched now.
pub(crate) fn plan(sensor: &Sensor) -> Option<String> {
    let limit = sensor.limit?;
    let (at, unit, minutes) = (number(limit.at), &sensor.unit, limit.lasts / 60);
    Some(match sensor.what_for? {
        Use::Freezer => format!(
            "EvolOS tells you before the freezer thaws: above {at} {unit} for {minutes} minutes."
        ),
        Use::Fridge => format!(
            "EvolOS tells you when the fridge gets too warm: above {at} {unit} for {minutes} \
             minutes."
        ),
        Use::Room => format!(
            "EvolOS tells you before it freezes in here: below {at} {unit} for {minutes} minutes."
        ),
        Use::Outside | Use::Other => return None,
    })
}

const fn is_cold(what_for: Use) -> bool {
    matches!(what_for, Use::Freezer | Use::Fridge)
}

/// It is not watched yet.
fn settling(what_for: Use, is_long: bool) -> (Tone, &'static str, String) {
    let (tone, title, text) = match (is_cold(what_for), is_long) {
        (true, false) => (
            Tone::Info,
            "",
            "Put the sensor in its place. EvolOS begins to watch once it is cold there.",
        ),
        (false, false) => (
            Tone::Info,
            "",
            "Put the sensor in its place. EvolOS begins to watch once it is warm there.",
        ),
        (true, true) => (
            Tone::Warning,
            "It is still not cold",
            "EvolOS watches this only once it was cold there. Is the sensor in its place, and is \
             it cold inside?",
        ),
        (false, true) => (
            Tone::Warning,
            "It is still not warm",
            "EvolOS watches this only once it was warm there. Is the sensor in its place?",
        ),
    };
    (tone, title, text.into())
}

const fn beyond(what_for: Use) -> &'static str {
    if is_cold(what_for) {
        "It is warmer than it should be, perhaps only for a moment."
    } else {
        "It is colder than it should be, perhaps only for a moment."
    }
}

/// What happened, and what to do.
const fn reason(what_for: Use) -> (&'static str, &'static str) {
    match what_for {
        Use::Freezer => (
            "The freezer is getting warm",
            "Is its door closed, and does it have power?",
        ),
        Use::Fridge => (
            "The fridge is too warm",
            "Is its door closed, and does it have power?",
        ),
        Use::Room | Use::Outside | Use::Other => (
            "It is getting very cold here",
            "Are the windows closed, and is the heating on? Water pipes can freeze.",
        ),
    }
}

fn named(sensor: &Sensor) -> String {
    format!("{} {}", sensor.what, value(sensor))
}

pub(crate) fn value(sensor: &Sensor) -> String {
    match sensor.thousandths {
        Some(value) => format!("{} {}", number(value), sensor.unit),
        None => "no value".into(),
    }
}

/// With one digit after the point, or none if it is a zero.
pub(crate) fn number(thousandths: i32) -> String {
    let tenths = (thousandths.unsigned_abs() + 50) / 100;
    let minus = if thousandths < 0 && tenths > 0 {
        "-"
    } else {
        ""
    };
    match (tenths / 10, tenths % 10) {
        (whole, 0) => format!("{minus}{whole}"),
        (whole, tenth) => format!("{minus}{whole}.{tenth}"),
    }
}
