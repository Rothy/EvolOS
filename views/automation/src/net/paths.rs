//! Makes the net from what Automation knows: the plans of the open net, the sensors with a
//! purpose, the groups that EvolOS watches, and what a person has not saved yet.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use evolos_protocol::{
    KnownPlan, Member, PlanDoes, PlanStart, PlanState, Side, Target, ThingId, ThingKind,
};

use super::{
    draft::Draft,
    groups,
    kind::{Kind, of_all, of_output},
    model::{At, End, Key, Model, NewPath, Source, State, Text},
    sensors,
    sentence::Said,
    state::Page,
    words::{self, Begins},
};
use crate::{
    cards::{number, value},
    groups::{Known, Part, Sort, sort_of_contacts, value_name, watches, words as group_words},
    state::Automation,
    things::Kept,
    words::{full_name, plain},
};

/// So many outputs of a room are shown as dots.
const DOTS: usize = 9;
/// So many values of a room are told.
const VALUES: usize = 2;

/// Which names say enough. Many boards have a lamp.
pub(super) struct Names<'a> {
    /// Whether several things have this name.
    all: BTreeMap<&'a str, bool>,
    in_rooms: BTreeMap<(&'a str, &'a str), bool>,
}

impl<'a> Names<'a> {
    pub fn new(all: &'a Automation) -> Names<'a> {
        let mut names = Names {
            all: BTreeMap::new(),
            in_rooms: BTreeMap::new(),
        };
        for (_, one) in all.things.sorted() {
            let name = one.name();
            let several = names.all.entry(name).and_modify(|several| *several = true);
            several.or_insert(false);
            if let Some(room) = one.room() {
                let several = names.in_rooms.entry((name, room));
                several
                    .and_modify(|several| *several = true)
                    .or_insert(false);
            }
        }
        names
    }

    /// The shortest one that tells it apart.
    pub fn of(&self, one: &Kept) -> String {
        let name = one.name();
        if self.all.get(name) == Some(&false) {
            return name.into();
        }
        match one.room() {
            Some(room) if self.in_rooms.get(&(name, room)) == Some(&false) => {
                group_words::in_room(name, room)
            }
            _ => full_name(one),
        }
    }
}

/// Which device is not in the net, if any.
fn owner_of_start(start: &PlanStart) -> Option<&[u8; 16]> {
    match start {
        PlanStart::At { .. } | PlanStart::Once { .. } | PlanStart::Sun { .. } => None,
        PlanStart::Contact { thing: id, .. } | PlanStart::Value { sensor: id, .. } => {
            Some(&id.owner)
        }
    }
}

impl Automation {
    pub(super) fn make_model(&self) -> Model {
        let names = Names::new(self);
        let draft = self.draft();
        let hidden = draft.and_then(Draft::number);
        let open = self.nets.open().map(|(number, _)| number);
        let plans = open.into_iter().flat_map(|open| self.nets.plans_of(open));
        let plans: Vec<&KnownPlan> = plans.filter(|known| Some(known.number) != hidden).collect();
        let mut model = self.rooms_of_net(&plans);
        for known in plans {
            model.add(self.path_of(&names, known));
        }
        sensors::add(&mut model, self);
        groups::add(&mut model, self);
        if let Some(draft) = draft {
            model.add(self.path_of_draft(&names, draft));
        }
        if let Some(place) = self.net.place.as_ref().and_then(|key| model.place(key)) {
            self.add_unused(&mut model, &names, place);
            model.room = self.state_of_room(&names, &model, place);
        }
        if self.net.page == Page::Now {
            model.now = self.things_now(&model);
            model.values = self.values_now(&model);
        }
        model
    }

    fn rooms_of_net(&self, plans: &[&KnownPlan]) -> Model {
        let things = || {
            let all = self.things.with_ids();
            all.filter(|(id, ..)| self.nets.has(&id.owner))
        };
        let values = self.sensors.all().map(|(_, one)| one);
        let values = values.filter(|one| self.nets.has(&one.id.owner));
        // What has left the net still stands where it was.
        let of_plan = |known: &&KnownPlan| {
            let id = match &known.plan.target {
                Target::Output(id) => Some(id),
                Target::Group(_) | Target::You(_) => None,
            };
            id.and_then(|id| self.things.find(id)?.1.room())
        };
        let rooms = things()
            .filter_map(|(_, _, one)| one.room())
            .chain(values.filter_map(|one| one.room.as_deref()))
            .chain(plans.iter().filter_map(of_plan))
            .filter(|room| !room.is_empty());
        let mut model =
            Model::with_rooms(rooms, [words::SEVERAL, words::NO_ROOM, words::NOT_CHOSEN]);
        // The things of a device are often in one room, so it is looked up once.
        let mut last: Option<(&Kept, usize)> = None;
        for (_, _, one) in things() {
            let place = match last {
                Some((other, place)) if other.room() == one.room() => place,
                _ => model.place_of(one.room()),
            };
            last = Some((one, place));
            let Some(place) = model.places.get_mut(place) else {
                continue;
            };
            place.has_things = true;
            if one.kind == ThingKind::Output && place.outputs.len() < DOTS {
                place.outputs.push(self.known(one) == Known::Yes(true));
            }
        }
        for (_, one) in self.sensors.all() {
            if self.nets.has(&one.id.owner) {
                let place = model.place_of(one.room.as_deref());
                model.places[place].has_things = true;
            }
        }
        model
    }

    /// Whether a contact at a window or a door is open while it is on. `None` if nobody
    /// knows what it is.
    pub(super) fn open_while(&self, id: &ThingId) -> Option<bool> {
        let mut groups = self.groups.all().map(|(_, known)| &known.group);
        if let Some(group) = groups.find(|group| watches(group) && group.has(id)) {
            return Some(group.turned.contains(id));
        }
        let (_, one) = self.things.find(id)?;
        let sort = sort_of_contacts(core::iter::once(one));
        matches!(sort, Sort::Windows | Sort::Doors).then_some(false)
    }

    pub(super) fn begins(&self, start: Option<&PlanStart>) -> Begins {
        match start {
            None => Begins::Nothing,
            Some(PlanStart::At { .. }) => Begins::Time,
            Some(PlanStart::Once { .. }) => Begins::Once,
            Some(PlanStart::Sun { .. }) => Begins::Sun,
            Some(PlanStart::Contact { thing, on }) => match self.open_while(thing) {
                Some(open) if open == *on => Begins::Opens,
                Some(_) => Begins::Closes,
                None if *on => Begins::GoesOn,
                None => Begins::GoesOff,
            },
            Some(PlanStart::Value { side, .. }) => match side {
                Side::Above => Begins::Above,
                Side::Below => Begins::Below,
            },
        }
    }

    pub(super) fn name_of(&self, names: &Names, id: &ThingId) -> String {
        match self.things.find(id) {
            Some((_, one)) => names.of(one),
            None => plain(&id.name).collect(),
        }
    }

    /// The limit with the unit of its sensor.
    pub(super) fn limit_of(&self, sensor: &ThingId, at: i32) -> String {
        let unit = self.sensors.find(sensor).map(|(_, one)| one.unit.as_str());
        match unit {
            Some(unit) if !unit.is_empty() => alloc::format!("{} {unit}", number(at)),
            _ => number(at),
        }
    }

    /// What starts it, its word on the line, and its room.
    fn start(
        &self,
        names: &Names,
        start: Option<&PlanStart>,
    ) -> (End, String, Vec<Option<String>>) {
        let word: String = words::begins(self.begins(start)).into();
        match start {
            None => {
                let end = End::new(Key::NoStart, Kind::Times, words::NOT_CHOSEN.into());
                (end, word, Vec::new())
            }
            Some(PlanStart::At { minute, days }) => {
                let key = Key::Time(*minute, *days);
                let about = words::days(*days);
                let end = End {
                    about: about.clone(),
                    ..End::new(key, Kind::Times, words::time(*minute))
                };
                (end, about, Vec::new())
            }
            Some(PlanStart::Once { day, minute }) => {
                let about = words::day(*day, self.today());
                let key = Key::Once(*day, *minute);
                let end = End {
                    about: about.clone(),
                    ..End::new(key, Kind::Times, words::time(*minute))
                };
                (end, about, Vec::new())
            }
            Some(&PlanStart::Sun { sets, after, days }) => {
                let about = words::days(days);
                let today = self.today().and_then(|day| self.by_sun(day, sets, after));
                let by_sun = today.map(|(_, minute)| minute);
                let name = words::sun_today(sets, after, by_sun);
                let end = End {
                    about: about.clone(),
                    by_sun,
                    ..End::new(Key::Sun(sets, after, days), Kind::Times, name)
                };
                (end, about, Vec::new())
            }
            Some(PlanStart::Contact { thing, .. }) => {
                let name = self.name_of(names, thing);
                let room = self.things.find(thing).and_then(|(_, one)| one.room());
                let end = End::new(Key::Contact(thing.clone()), Kind::Contacts, name);
                (end, word, Vec::from([room.map(Into::into)]))
            }
            Some(PlanStart::Value { sensor, side, at }) => {
                let known = self.sensors.find(sensor).map(|(_, one)| one);
                let limit = self.limit_of(sensor, *at);
                let name = match side {
                    Side::Above => words::above(&limit),
                    Side::Below => words::below(&limit),
                };
                let plain_name = || plain(&sensor.name).collect::<String>();
                let end = End {
                    about: known.map_or_else(plain_name, value_name),
                    ..End::new(Key::Value(sensor.clone(), *side, *at), Kind::Values, name)
                };
                let what = known.map_or_else(plain_name, |one| one.what.clone());
                let room = known.and_then(|one| one.room.clone());
                (end, what, Vec::from([room]))
            }
        }
    }

    fn effect(&self, names: &Names, target: Option<&Target>) -> (End, Vec<Option<String>>) {
        match target {
            None => (
                End::new(Key::NoEffect, Kind::Other, words::NOT_CHOSEN.into()),
                Vec::new(),
            ),
            Some(Target::Output(id)) => {
                let known = self.things.find(id).map(|(_, one)| one);
                let kind = known.map_or(Kind::Other, of_output);
                let room = known.and_then(|one| one.room()).map(Into::into);
                let name = self.name_of(names, id);
                (
                    End::new(Key::Output(id.clone()), kind, name),
                    Vec::from([room]),
                )
            }
            Some(Target::You(_)) => (sensors::you(), Vec::new()),
            Some(Target::Group(number)) => {
                let known = self.groups.get(*number);
                let name = known.map_or(words::GROUPS, |known| &known.group.name);
                let members: &[Member] = known.map_or(&[], |known| &known.group.members);
                let parts = self.parts_of(members);
                let outputs = || {
                    parts.iter().filter_map(|part| match part {
                        Part::Thing(_, one) if one.kind == ThingKind::Output => Some(*one),
                        _ => None,
                    })
                };
                let mut rooms: Vec<Option<String>> = Vec::new();
                for one in outputs() {
                    if !rooms.iter().any(|room| room.as_deref() == one.room()) {
                        rooms.push(one.room().map(Into::into));
                    }
                }
                let kind = of_all(outputs().map(of_output));
                (End::new(Key::Group(*number), kind, name.into()), rooms)
            }
        }
    }

    /// The sentence of an automation, also of one that is not whole yet.
    pub(super) fn said(
        &self,
        names: &Names,
        start: Option<&PlanStart>,
        target: Option<&Target>,
        does: PlanDoes,
        between: Option<(u16, u16)>,
    ) -> Said {
        let (minute, days) = match start {
            Some(PlanStart::At { minute, days }) => (*minute, *days),
            Some(PlanStart::Once { minute, .. }) => (*minute, 0),
            Some(PlanStart::Sun { days, .. }) => (0, *days),
            _ => (0, 0),
        };
        let sun = match start {
            Some(&PlanStart::Sun { sets, after, .. }) => words::by_sun(sets, after),
            _ => String::new(),
        };
        let day = match start {
            Some(PlanStart::Once { day, .. }) => words::day_in_sentence(*day, self.today()),
            _ => String::new(),
        };
        let (name, value) = match start {
            None | Some(PlanStart::At { .. } | PlanStart::Once { .. } | PlanStart::Sun { .. }) => {
                (None, String::new())
            }
            Some(PlanStart::Contact { thing, .. }) => {
                let name = words::capital(&self.name_of(names, thing));
                (Some(name), String::new())
            }
            Some(PlanStart::Value { sensor, at, .. }) => {
                let name = match self.sensors.find(sensor) {
                    Some((_, one)) => words::the_value(&one.what, &one.from),
                    None => plain(&sensor.name).collect(),
                };
                (Some(name), self.limit_of(sensor, *at))
            }
        };
        let words = match target {
            Some(Target::You(words)) => words.clone(),
            _ => String::new(),
        };
        // "EvolOS turns Garden light on": it is written as a name, as it stands in the net.
        let target = target.map(|target| self.effect(names, Some(target)).0.name);
        Said {
            begins: self.begins(start),
            start: name,
            minute,
            days,
            day,
            sun,
            value,
            target: target.map(|name| words::capital(&name)),
            words,
            does,
            between,
        }
    }

    fn path_of(&self, names: &Names, known: &KnownPlan) -> NewPath {
        let plan = &known.plan;
        let (start, word, from) = self.start(names, Some(&plan.start));
        let (effect, to) = self.effect(names, Some(&plan.target));
        let failed = known.last.and_then(|last| last.result?.err());
        let state = match (known.state, failed) {
            (PlanState::Ready, Some(problem)) => State::Failed(problem),
            (state, _) => State::Plan(state),
        };
        let has_left = owner_of_start(&plan.start).is_some_and(|owner| !self.nets.has(owner));
        let at = match known.state {
            PlanState::NoTime | PlanState::StartGone | PlanState::StartAway => At::Start,
            PlanState::NotInNet if has_left => At::Start,
            _ => At::Effect,
        };
        let said = self.said(
            names,
            Some(&plan.start),
            Some(&plan.target),
            plan.does,
            plan.between,
        );
        NewPath {
            source: Source::Plan(known.number),
            start,
            effect,
            state,
            at,
            words: [word, words::does(plan.does)],
            text: Text::Plan(said),
            from,
            to,
        }
    }

    fn path_of_draft(&self, names: &Names, draft: &Draft) -> NewPath {
        let (start, word, from) = self.start(names, draft.start.as_ref());
        let (effect, to) = self.effect(names, draft.target.as_ref());
        NewPath {
            source: Source::Draft,
            start,
            effect,
            state: State::Works,
            at: At::Start,
            words: [word, words::does(draft.does)],
            text: Text::Plan(self.said_of_draft(names, draft)),
            from,
            to,
        }
    }

    pub(super) fn said_of_draft(&self, names: &Names, draft: &Draft) -> Said {
        self.said(
            names,
            draft.start.as_ref(),
            draft.target.as_ref(),
            draft.does,
            draft.between,
        )
    }

    /// What is in this room without any automation, so that a person can begin with it.
    fn add_unused(&self, model: &mut Model, names: &Names, place: usize) {
        let is_here = |model: &Model, room: Option<&str>| model.place_of(room) == place;
        let used: Vec<ThingId> = model
            .starts
            .iter()
            .filter_map(|end| match &end.key {
                Key::Value(id, ..) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for (id, _, one) in self.things.with_ids() {
            if !self.nets.has(&id.owner) || !is_here(model, one.room()) {
                continue;
            }
            let (key, kind) = match one.kind {
                ThingKind::Contact => (Key::Contact(id.clone()), Kind::Contacts),
                ThingKind::Output => (Key::Output(id.clone()), of_output(one)),
            };
            model.add_unused(End {
                about: words::UNUSED.into(),
                place,
                ..End::new(key, kind, names.of(one))
            });
        }
        for (_, one) in self.sensors.all() {
            let is_new = !used.contains(&one.id);
            if is_new && self.nets.has(&one.id.owner) && is_here(model, one.room.as_deref()) {
                model.add_unused(End {
                    about: value(one),
                    place,
                    ..End::new(Key::Measured(one.id.clone()), Kind::Values, value_name(one))
                });
            }
        }
    }

    /// A few words for the large cell in the middle.
    fn state_of_room(&self, names: &Names, model: &Model, place: usize) -> Vec<(String, bool)> {
        let mut texts = Vec::new();
        let is_here = |room: Option<&str>| model.place_of(room) == place;
        let values = self.sensors.all().map(|(_, one)| one).filter(|one| {
            one.thousandths.is_some()
                && self.nets.has(&one.id.owner)
                && is_here(one.room.as_deref())
        });
        // The temperature says most about a room.
        let mut values: Vec<_> = values.collect();
        values.sort_by_key(|one| (!one.unit.contains('°'), one.id.clone()));
        texts.extend(values.iter().take(VALUES).map(|one| (value(one), true)));
        let (mut on, mut open) = (Vec::new(), Vec::new());
        let (mut outputs, mut closed, mut away) = (0, 0, 0);
        for (id, _, one) in self.things.with_ids() {
            if !self.nets.has(&id.owner) || !is_here(one.room()) {
                continue;
            }
            match (one.kind, self.known(one)) {
                (_, Known::NotReached) => away += 1,
                (_, Known::NotMeasured) => {}
                (ThingKind::Output, Known::Yes(is_on)) => {
                    outputs += 1;
                    if is_on {
                        on.push(one);
                    }
                }
                (ThingKind::Contact, Known::Yes(is_on)) => match self.open_while(id) {
                    Some(when) if when == is_on => open.push(one),
                    Some(_) => closed += 1,
                    None => {}
                },
            }
        }
        match on[..] {
            [] if outputs == 0 => {}
            [] => texts.push((words::NOTHING_ON.into(), true)),
            [one] => texts.push((words::is_on(&names.of(one)), true)),
            _ => texts.push((words::are_on(on.len()), true)),
        }
        match open[..] {
            [] if closed == 0 => {}
            [] => texts.push((words::ALL_CLOSED.into(), true)),
            [one] => texts.push((words::is_open(&names.of(one)), true)),
            _ => texts.push((words::are_open(open.len()), true)),
        }
        if away > 0 {
            texts.push((words::not_known(away), false));
        }
        texts
    }
}
