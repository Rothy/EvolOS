//! What a person has to hear of by itself, wherever they are in EvolOS. One cause
//! makes one alert, and it ends by itself, see docs/adr/0052-automation.md

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_elements::content::Tone;
use evolos_protocol::{KnownGroup, Sensor, Tells, Use, Watched};

use crate::{
    cards::name,
    groups::{How, sort_of_contacts, words},
    net::Step,
    state::{Action, Automation},
    words::long_ago,
};

/// A router that starts again is no reason. Without any device for so long,
/// nothing is watched any more.
const AWAY: Duration = Duration::from_secs(30 * 60);
/// A freezer needs some hours until it is cold. After this time, a person has to know
/// that nothing is watched yet.
pub(crate) const SETTLES: Duration = Duration::from_secs(12 * 60 * 60);
/// Whoever has seen an alert hears of it again after this time, if it is still true.
const AGAIN: Duration = Duration::from_secs(24 * 60 * 60);
/// Or if the value got worse by so much, in thousandths of a degree.
const WORSE: i32 = 5_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub title: String,
    pub text: String,
    pub tone: Tone,
    /// Whether there is something to look at.
    pub can_show: bool,
}

/// Something is wrong.
fn wrong(title: String, text: String) -> Alert {
    Alert {
        title,
        text,
        tone: Tone::Danger,
        can_show: true,
    }
}

/// How long a contact is open until a person hears of it, if they want it so.
const A_WHILE: Duration = Duration::from_secs(15 * 60);

/// The causes that can be seen on their own, the most urgent one first. A number is
/// that of a sensor or of a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Cause {
    /// It measures something that is wrong.
    Value(u32),
    /// The plan with this number has told something that the person wanted to hear.
    Told(u32),
    /// Contacts of a group are open.
    Open(u32),
    /// No device is reached.
    Away,
    Silent(u32),
    /// Nobody knows whether the contacts of a group are open.
    GroupSilent(u32),
    /// It was wrong while nobody looked.
    Over(u32),
    /// It is not watched yet, and has not been for long.
    Unsettled(u32),
    Unproven(u32),
    Gone(u32),
    /// A member of a group does not exist any more.
    GroupGone(u32),
}

pub(crate) struct Seen {
    cause: Cause,
    at: Duration,
    value: Option<i32>,
}

/// Food that thawed and froze again looks as before, so a person has to know.
pub(crate) struct Over {
    number: u32,
    since: Duration,
    until: Duration,
}

impl Automation {
    /// The most urgent one that nobody has seen yet.
    pub fn alert(&self) -> Option<Alert> {
        self.say(&self.unseen())
    }

    /// The titles of all of them, also of those that a person has seen.
    pub(crate) fn titles_of_alerts(&self) -> Vec<String> {
        let mut causes = self.causes();
        // That is over once a person has seen it, and nothing is wrong.
        causes.retain(|cause| !matches!(cause, Cause::Told(_)));
        causes.sort();
        let is_same = |one: &Cause, other: &Cause| {
            use Cause::{GroupSilent, Silent};
            matches!(
                (one, other),
                (Silent(_), Silent(_)) | (GroupSilent(_), GroupSilent(_))
            )
        };
        let all = causes.chunk_by(is_same);
        let all = all.filter_map(|causes| self.say(causes));
        all.map(|alert| alert.title).collect()
    }

    /// Several causes only if they are of one kind.
    fn say(&self, causes: &[Cause]) -> Option<Alert> {
        match *causes.first()? {
            Cause::Away => Some(wrong(
                "EvolOS does not reach your devices".into(),
                "Nothing is watched until it does. Is there a power cut, or is the Wi-Fi off?"
                    .into(),
            )),
            Cause::Silent(_) if causes.len() > 1 => Some(wrong(
                format!("{} sensors send no new values", causes.len()),
                "Do they have power, and does the Wi-Fi reach them?".into(),
            )),
            Cause::GroupSilent(_) if causes.len() > 1 => Some(wrong(
                words::many_silent(causes.len()),
                words::MANY_SILENT_TEXT.into(),
            )),
            Cause::Told(number) => self.alert_of_plan(number),
            Cause::Open(number) | Cause::GroupSilent(number) | Cause::GroupGone(number) => {
                self.alert_of_group(causes[0], self.groups.get(number)?)
            }
            Cause::Over(number) => self.over(number),
            Cause::Value(number)
            | Cause::Silent(number)
            | Cause::Unsettled(number)
            | Cause::Unproven(number)
            | Cause::Gone(number) => {
                let sensor = self.sensors.get(number)?;
                let (_, title, text) = self.watched(sensor)?;
                let from = &sensor.from;
                let title = match causes[0] {
                    Cause::Value(_) => format!("{title}: {from}"),
                    _ => format!("{title}: {} ({from})", name(sensor.what_for?)),
                };
                Some(wrong(title, text))
            }
        }
    }

    fn alert_of_group(&self, cause: Cause, known: &KnownGroup) -> Option<Alert> {
        let (name, how) = (&known.group.name, self.how(&known.group));
        let (title, text) = match (cause, known.watched) {
            (Cause::Open(_), Watched::Alert { since }) => {
                let contacts = how.contacts.iter().map(|(_, _, one)| *one);
                let (sort, open) = (sort_of_contacts(contacts), how.open());
                let ago = long_ago(since, self.now);
                let time = how.since(since, ago.as_deref());
                let text = words::open_where(open, &how.names_of_open(), time);
                let title = match open {
                    0 if how.has_unknown() => words::was_open(name),
                    _ => words::some_are_open(sort, open, name),
                };
                match how.doubt_of_contacts().as_str() {
                    "" => (title, text),
                    doubt => (title, format!("{text} {doubt}")),
                }
            }
            (Cause::GroupSilent(_), _) => (
                words::silent_title(name),
                words::silent_text(&how.names_of_unknown()),
            ),
            _ => (words::gone_title(name), words::GONE_TEXT.into()),
        };
        Some(wrong(title, text))
    }

    fn how_of(&self, number: u32) -> Option<(&KnownGroup, How<'_>)> {
        let known = self.groups.get(number)?;
        Some((known, self.how(&known.group)))
    }

    /// How many contacts have been open for as long as the person said.
    fn long_open(&self, number: u32) -> Option<i32> {
        let (known, how) = self.how_of(number)?;
        let count = match known.group.tells? {
            Tells::AfterAWhile => how.open_since(self.now.checked_sub(A_WHILE)?),
            _ => how.open(),
        };
        i32::try_from(count).ok()
    }

    fn over(&self, number: u32) -> Option<Alert> {
        let over = self.over.iter().find(|over| over.number == number)?;
        let sensor = self.sensors.get(number)?;
        let long = long_ago(over.since, over.until).unwrap_or_else(|| "a moment".into());
        let ago = long_ago(over.until, self.now);
        let title = match sensor.what_for? {
            Use::Freezer => format!("The freezer was too warm: {}", sensor.from),
            _ => format!("The fridge was too warm: {}", sensor.from),
        };
        let text = match ago {
            Some(ago) => format!(
                "It lasted {long} and ended {ago} ago. All is well again, but look at the food."
            ),
            None => format!("It lasted {long}. All is well again, but look at the food."),
        };
        Some(wrong(title, text))
    }

    /// The person has seen what [`Automation::alert`] says. It comes back if its
    /// reason was gone meanwhile, if it gets worse, or if it lasts.
    pub fn see_alert(&mut self) {
        let unseen = self.unseen();
        self.seen_last = unseen.last().copied();
        for cause in unseen {
            if let Cause::Told(number) = cause {
                self.see_told(number);
                continue;
            }
            if let Cause::Over(number) = cause {
                self.over.retain(|over| over.number != number);
                continue;
            }
            self.seen.retain(|seen| seen.cause != cause);
            let value = match cause {
                // The title has told of all of them, also of one that is not reached now.
                Cause::Open(number) => {
                    let open = self.how_of(number).map(|(_, how)| how.open().max(1));
                    open.and_then(|open| i32::try_from(open).ok())
                }
                _ => self.value(cause),
            };
            let at = self.now;
            self.seen.push(Seen { cause, at, value });
        }
    }

    /// Whether time alone can bring an alert, now or later.
    pub fn may_alert(&self) -> bool {
        let mut watched = self.sensors.watched();
        let mut groups = self.groups.all();
        watched.any(|(_, sensor)| sensor.watched != Watched::Well)
            || groups.any(|(_, known)| known.watched != Watched::Well)
            || !self.plans_with_news().is_empty()
    }

    /// All of the most urgent kind. Only what is silent comes together.
    fn unseen(&self) -> Vec<Cause> {
        let mut causes = self.causes();
        causes.retain(|cause| !self.has_seen(*cause));
        causes.sort();
        match causes.first() {
            Some(Cause::Silent(_)) => causes.retain(|cause| matches!(cause, Cause::Silent(_))),
            Some(Cause::GroupSilent(_)) => {
                causes.retain(|cause| matches!(cause, Cause::GroupSilent(_)));
            }
            _ => causes.truncate(1),
        }
        causes
    }

    fn has_seen(&self, cause: Cause) -> bool {
        let Some(seen) = self.seen.iter().find(|seen| seen.cause == cause) else {
            return false;
        };
        let has_time = matches!(
            cause,
            Cause::Value(_)
                | Cause::Open(_)
                | Cause::Silent(_)
                | Cause::GroupSilent(_)
                | Cause::Away
        );
        let is_long_ago = has_time && self.now.saturating_sub(seen.at) >= AGAIN;
        let is_worse = match (cause, seen.value, self.value(cause)) {
            (Cause::Value(_), Some(then), Some(now)) => now.saturating_sub(then) >= WORSE,
            (Cause::Open(_), Some(then), Some(now)) => now > then,
            _ => false,
        };
        !is_long_ago && !is_worse
    }

    /// How far beyond its limit it is, or how many contacts are open.
    fn value(&self, cause: Cause) -> Option<i32> {
        if let Cause::Open(number) = cause {
            return self.long_open(number);
        }
        let Cause::Value(number) = cause else {
            return None;
        };
        let sensor = self.sensors.get(number)?;
        let (limit, value) = (sensor.limit?, sensor.thousandths?);
        Some(match limit.side {
            evolos_protocol::Side::Above => value.saturating_sub(limit.at),
            evolos_protocol::Side::Below => limit.at.saturating_sub(value),
        })
    }

    fn causes(&self) -> Vec<Cause> {
        let mut causes: Vec<Cause> = Vec::new();
        for (number, sensor) in self.sensors.watched() {
            let is_long = |since, time| self.now.saturating_sub(since) >= time;
            let cause = match sensor.watched {
                Watched::Alert { .. } => Cause::Value(number),
                Watched::Silent { .. } => Cause::Silent(number),
                Watched::Unproven => Cause::Unproven(number),
                Watched::Gone => Cause::Gone(number),
                Watched::Away { since } if is_long(since, AWAY) => Cause::Away,
                Watched::Settling { since } if is_long(since, SETTLES) => Cause::Unsettled(number),
                _ => continue,
            };
            if cause != Cause::Away || !causes.contains(&cause) {
                causes.push(cause);
            }
        }
        for (number, known) in self.groups.all() {
            let is_away = |since| self.now.saturating_sub(since) >= AWAY;
            let cause = match known.watched {
                Watched::Alert { .. } => Cause::Open(number),
                Watched::Silent { .. } => Cause::GroupSilent(number),
                Watched::Gone => Cause::GroupGone(number),
                Watched::Away { since } if is_away(since) => Cause::Away,
                _ => continue,
            };
            if cause != Cause::Away || !causes.contains(&cause) {
                causes.push(cause);
            }
        }
        causes.extend(self.plans_with_news().into_iter().map(Cause::Told));
        causes.extend(self.over.iter().map(|over| Cause::Over(over.number)));
        causes
    }

    /// Before the news about it are taken.
    pub(crate) fn follow_alert(&mut self, new: &Sensor) {
        let Some((number, old)) = self.sensors.find(&new.id) else {
            return;
        };
        let is_food = matches!(new.what_for, Some(Use::Freezer | Use::Fridge));
        let is_same = is_food && old.what_for == new.what_for && !new.is_quiet;
        match (old.watched, new.watched) {
            (Watched::Alert { since }, Watched::Well | Watched::Beyond { .. })
                if is_same && !self.has_seen(Cause::Value(number)) =>
            {
                let until = self.now;
                self.over.push(Over {
                    number,
                    since,
                    until,
                });
            }
            (_, Watched::Alert { .. }) => self.over.retain(|over| over.number != number),
            _ => {}
        }
    }

    /// What was seen and is over can come again as something new.
    pub(crate) fn forget_seen(&mut self) {
        let causes = self.causes();
        let groups = &self.groups;
        // While something is open, Automation does not say that something else is missing or
        // silent. It is still so, until all is well.
        let is_hidden = |cause| match cause {
            Cause::GroupSilent(number) | Cause::GroupGone(number) => {
                let known = groups.get(number);
                known.is_some_and(|known| {
                    !matches!(known.watched, Watched::Well | Watched::Beyond { .. })
                })
            }
            _ => false,
        };
        self.seen
            .retain(|seen| causes.contains(&seen.cause) || is_hidden(seen.cause));
        let sensors = &self.sensors;
        self.over.retain(|over| sensors.get(over.number).is_some());
    }

    /// Brings the card or the group of the alert that was seen last to the top of the screen,
    /// or selects its automation in the net.
    pub fn show_alerts(&mut self) {
        if let Some(Cause::Told(number)) = self.seen_last {
            return self.show_told(number);
        }
        if self.is_net_shown() {
            self.act(Action::Net(Step::Things));
        }
        self.put_choice_aside();
        self.clear_search();
        self.sensors.leave();
        // Cards that only ask something can be above it.
        self.groups.to_show = match self.seen_last {
            Some(Cause::Open(number) | Cause::GroupSilent(number) | Cause::GroupGone(number)) => {
                Some(number)
            }
            _ => None,
        };
    }
}
