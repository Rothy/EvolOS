//! Tells a model what is in the open net and how it goes there. A small model reads only
//! the beginning, so what the person means comes first.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{Member, PlanState, Sensor, ThingId, ThingKind, Watched};

use super::{
    model::{Key, Path, Source, State},
    paths::Names,
    propose::name_of_end,
    words,
};
use crate::{
    cards::value,
    groups::value_name,
    state::Automation,
    things::Kept,
    words::{long_ago, state_name},
};

/// Things on one line. Only whole lines are left out.
const NAMES: usize = 6;

/// What a line has in common.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sort {
    Outputs,
    Held,
    Contacts,
    Values,
}

/// How near something is to what the person means.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Near {
    Meant,
    SameRoom,
    Rest,
}

struct Told {
    near: Near,
    /// Its room.
    place: usize,
    sort: Sort,
    text: String,
}

impl Told {
    fn line(&self) -> (Near, usize, Sort) {
        (self.near, self.place, self.sort)
    }
}

impl Automation {
    /// The most important first, so that whatever is cut matters least.
    pub(crate) fn tell_model(&self, most: usize) -> String {
        let model = &self.net.model;
        let meant = self.net.meant();
        let rooms = self.rooms_meant(&meant);
        let mut text = Text {
            all: String::new(),
            most,
            is_full: false,
        };
        text.line(&format!("The open net is \"{}\".", self.nets.name()));
        if let Some(room) = self.chosen_room() {
            text.line(&format!("The person looks at this room: {room}."));
        }
        if let Some(end) = self.selected_end() {
            text.line(&format!("The person has selected: {}.", name_of_end(end)));
        }
        for &path in &meant {
            let sentence = self.told(&model.paths[path]);
            text.line(&format!(
                "The person has selected this automation: {sentence}"
            ));
        }
        let things = self.things_told(&meant, &rooms);
        let (near, far): (Vec<_>, Vec<_>) = things.iter().partition(|one| one.near != Near::Rest);
        let paths = model.paths.iter().enumerate();
        let paths =
            paths.filter(|(place, path)| path.source != Source::Draft && !meant.contains(place));
        let (here, elsewhere): (Vec<_>, Vec<_>) =
            paths.partition(|(_, path)| path.rooms.iter().any(|room| rooms.contains(room)));
        // Many names must not take the place of the automations.
        let for_things = if here.is_empty() && elsewhere.is_empty() {
            most
        } else {
            most * 3 / 5
        };
        text.up_to(for_things);
        self.tell_things(&mut text, &near);
        let mut was_cut = text.up_to(most);
        self.tell_paths(&mut text, "Automations in the same room:", &here);
        text.up_to(for_things);
        self.tell_groups(&mut text);
        self.tell_things(&mut text, &far);
        was_cut |= text.up_to(most);
        if was_cut {
            text.line("There are more things in this net.");
        }
        let title = if elsewhere.len() == model.paths.len() {
            "All automations in this net:"
        } else {
            "Other automations in this net:"
        };
        self.tell_paths(&mut text, title, &elsewhere);
        text.all
    }

    /// The rooms of what the person means. What has no room has none in common.
    fn rooms_meant(&self, meant: &[usize]) -> Vec<usize> {
        let model = &self.net.model;
        let is_room = |place: &usize| {
            let place = model.places.get(*place);
            place.is_some_and(|place| matches!(place.key, Key::Room(_)))
        };
        let of_end = self.selected_end().map(|end| end.place);
        let of_paths = meant.iter().flat_map(|&path| &model.paths[path].rooms);
        let rooms = of_end.into_iter().chain(of_paths.copied()).filter(is_room);
        let chosen = self.net.place.as_ref().and_then(|key| model.place(key));
        rooms.chain(chosen).collect()
    }

    /// What is selected, and what the selected automations are about.
    fn members_meant(&self, meant: &[usize]) -> Vec<Member> {
        let model = &self.net.model;
        let paths = meant.iter().map(|&path| &model.paths[path]);
        let ends = paths.flat_map(|path| [&model.starts[path.start], &model.effects[path.effect]]);
        let mut members = Vec::new();
        for end in ends.chain(self.selected_end()) {
            match &end.key {
                Key::Contact(id) | Key::Output(id) | Key::Value(id, ..) | Key::Measured(id) => {
                    members.push(Member::Thing(id.clone()));
                }
                Key::Group(number) | Key::Watch(number) => {
                    let known = self.groups.get(*number);
                    members.extend(known.iter().flat_map(|known| known.group.members.clone()));
                }
                _ => {}
            }
        }
        members
    }

    /// Everything in the net, sorted by how near it is.
    fn things_told(&self, meant: &[usize], rooms: &[usize]) -> Vec<Told> {
        let model = &self.net.model;
        let names = Names::new(self);
        let members = self.members_meant(meant);
        let told = |id: &ThingId, room: Option<&str>, sort, text| {
            let place = model.place_of(room);
            let is_meant = |member: &Member| match member {
                Member::Thing(one) => one == id,
                Member::Device(owner) => *owner == id.owner,
            };
            let near = if members.iter().any(is_meant) {
                Near::Meant
            } else if rooms.contains(&place) {
                Near::SameRoom
            } else {
                Near::Rest
            };
            Told {
                near,
                place,
                sort,
                text,
            }
        };
        let things = self.things.with_ids();
        let things = things.filter(|(id, ..)| self.nets.has(&id.owner));
        let things = things.map(|(id, number, one)| {
            let sort = match one.kind {
                ThingKind::Contact => Sort::Contacts,
                ThingKind::Output if self.is_harmless(number) => Sort::Outputs,
                ThingKind::Output => Sort::Held,
            };
            let state = self.state_told(id, one);
            let text = format!("{} ({state})", names.of(one));
            told(id, one.room(), sort, text)
        });
        let values = self.sensors.all().map(|(_, one)| one);
        let values = values.filter(|one| self.nets.has(&one.id.owner));
        let values = values.map(|one| {
            let text = format!("{} ({})", value_name(one), self.value_told(one));
            told(&one.id, one.room.as_deref(), Sort::Values, text)
        });
        let mut all: Vec<Told> = things.chain(values).collect();
        all.sort_by_key(Told::line);
        all
    }

    /// What was measured, and when if that is long ago.
    fn state_told(&self, id: &ThingId, one: &Kept) -> String {
        let open_while = match one.kind {
            ThingKind::Contact => self.open_while(id),
            ThingKind::Output => None,
        };
        let known = one.reported.map(|is_on| (is_on, one.measured));
        // Without the right to see it, the answer to a switch is all that is known.
        let known = known.or_else(|| {
            let answer = one.answer?;
            Some((answer.measured, Some(answer.at)))
        });
        let mut text = match (known, open_while) {
            _ if !one.is_reached => String::from("not reached"),
            (None, _) => "not measured".into(),
            (Some((is_on, _)), Some(open)) if is_on == open => "open".into(),
            (Some(_), Some(_)) => "closed".into(),
            (Some((is_on, _)), None) => state_name(is_on).to_lowercase(),
        };
        if one.is_reached
            && let Some((is_on, at)) = known
        {
            if let Some(old) = at.and_then(|at| long_ago(at, self.now)) {
                text += &format!(", measured {old} ago");
            }
            match one.desired.filter(|desired| *desired != is_on) {
                Some(true) => text += ", should be on",
                Some(false) => text += ", should be off",
                None => {}
            }
        }
        match open_while {
            Some(true) => text += ", on is open",
            Some(false) => text += ", on is closed",
            None => {}
        }
        text
    }

    fn value_told(&self, one: &Sensor) -> String {
        let value = value(one);
        match one.watched {
            Watched::Silent { since } | Watched::Away { since } => {
                match long_ago(since, self.now) {
                    Some(span) => format!("{value}, not reached for {span}"),
                    None => format!("{value}, not reached"),
                }
            }
            Watched::Unproven => format!("{value}, nobody knows how old"),
            Watched::Gone => "does not exist any more".into(),
            _ => value,
        }
    }

    fn tell_things(&self, text: &mut Text, all: &[&Told]) {
        for line in all.chunk_by(|one, other| one.line() == other.line()) {
            let place = &self.net.model.places[line[0].place];
            let room = if place.key == Key::NoRoom {
                "without a room".into()
            } else {
                format!("in {}", place.name)
            };
            let title = match line[0].sort {
                Sort::Outputs => format!("Outputs {room}"),
                Sort::Held => format!("Outputs {room} that must not switch by themselves"),
                Sort::Contacts => format!("Contacts {room}"),
                Sort::Values => format!("Values {room}"),
            };
            let names = line.iter().map(|one| one.text.as_str());
            text.names(&title, &names.collect::<Vec<_>>());
        }
    }

    fn tell_paths(&self, text: &mut Text, title: &str, paths: &[(usize, &Path)]) {
        for (number, (_, path)) in paths.iter().enumerate() {
            let line = format!("- {}", self.told(path));
            // A title without anything below it says nothing.
            if number == 0 {
                text.line(&format!("{title}\n{line}"));
            } else {
                text.line(&line);
            }
        }
    }

    fn tell_groups(&self, text: &mut Text) {
        let (mut free, mut held) = (Vec::new(), Vec::new());
        for (number, known) in self.groups.all() {
            if !self.is_group_in_net(known) {
                continue;
            }
            let list = if self.is_group_harmless(number) {
                &mut free
            } else {
                &mut held
            };
            list.push(known.group.name.as_str());
        }
        text.names("Groups that can switch by themselves", &free);
        text.names("Groups that must not switch by themselves", &held);
    }

    /// The sentence, whether it is only shown yet, and how it goes.
    fn told(&self, path: &Path) -> String {
        let sentence = path.sentence();
        let number = match path.source {
            Source::Draft => return format!("{sentence} It is not saved yet."),
            Source::Plan(number) => Some(number),
            _ => None,
        };
        if path.state == State::Plan(PlanState::Stopped) {
            let last = number.and_then(|number| self.nets.plan(number)?.last);
            let last =
                last.map(|last| words::last(last.at, last.result, &self.net.clock(self.now)));
            let last = last.map_or(String::new(), |last| format!(" {last}"));
            return format!("{sentence} It is stopped.{last}");
        }
        match self.how_it_goes(path) {
            (_, how) if how.is_empty() => sentence,
            (_, how) => format!("{sentence} {how}"),
        }
    }
}

/// Whole lines, as long as there is room.
struct Text {
    all: String,
    most: usize,
    is_full: bool,
}

impl Text {
    /// Returns whether something had no room before.
    fn up_to(&mut self, most: usize) -> bool {
        self.most = most;
        core::mem::take(&mut self.is_full)
    }

    fn line(&mut self, line: &str) {
        if self.is_full || self.all.len() + line.len() + 1 > self.most {
            self.is_full = true;
            return;
        }
        self.all += line;
        self.all.push('\n');
    }

    fn names(&mut self, title: &str, names: &[&str]) {
        for some in names.chunks(NAMES) {
            self.line(&format!("{title}: {}.", some.join(", ")));
        }
    }
}
