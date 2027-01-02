//! The view of how it is now: one sentence, and the rooms with their things around them.
//! It builds itself, and fixed code writes the sentence, so it also works without a model.
//! Whoever wants to see something else says so.
//! See docs/adr/0052-automation.md#the-view-builds-itself

mod arrange;
mod change;
mod draw;
mod kiosk;
mod say;
mod sight;
mod views;
mod words;

pub use change::NoSight;
pub(super) use sight::Sight;
pub(super) use words::NOW;

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use evolos_protocol::{Harm, ThingKind, Watched};

use sight::{what_is, what_is_measured};

use super::{
    kind::{Kind, of_output},
    model::Model,
    state::Step,
    words::capital,
};
use crate::{
    cards::value,
    groups::Known,
    state::{Action, Automation},
    things::Kept,
    words::full_name,
};

/// So many things stand around a room while there are others. The last place says how many
/// more there are.
const MOST: usize = 8;
/// So many values of a room are told.
const VALUES: usize = 2;

/// How something looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Light {
    Off,
    /// A lamp that is on. It lights up its room.
    Lamp,
    /// Something else is on or open.
    On,
    Red,
}

/// A thing beside its room.
struct Dot {
    name: String,
    state: &'static str,
    light: Light,
    /// It is not as somebody wanted it.
    is_wrong: bool,
    /// Whether a click does something. Everything else is only to look at.
    action: Option<Action>,
    /// It stands for things that are not shown, and does the same as its room. So the
    /// keyboard needs only one of them.
    is_more: bool,
}

struct Room {
    id: u64,
    name: String,
    values: Vec<(String, bool)>,
    dots: Vec<Dot>,
    is_lit: bool,
    is_red: bool,
}

/// What a thing is for this view. Lamps come first, and the order does not depend on the
/// state, so that everything keeps its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    Lamp,
    /// A window or a door, and whether it is open while its contact is on.
    Opening {
        open_while: bool,
    },
    Output,
    /// Perhaps a button. It says nothing about how it is now.
    Contact,
}

/// What does not change while lamps go on and off. To find it out takes time with hundreds
/// of things, so it is not done for each picture.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fixed {
    number: u32,
    owner: [u8; 16],
    is: Is,
    place: usize,
}

/// One thing as it is now.
struct Here<'a> {
    fixed: Fixed,
    one: &'a Kept,
    known: Known,
}

impl Here<'_> {
    /// On, or open.
    fn is_on(&self) -> bool {
        let on = match self.fixed.is {
            Is::Opening { open_while } => open_while,
            _ => true,
        };
        self.known == Known::Yes(on)
    }
}

impl Automation {
    /// The things that the person sees now: of all rooms, or of the one that they chose.
    fn all_here(&self) -> Vec<Here<'_>> {
        let chosen = self.room_in_sight();
        let all = self.net.model.now.iter();
        let all = all.filter(|one| chosen.is_none_or(|place| place == one.place));
        let all = all.filter_map(|&fixed| {
            let one = self.things.get(fixed.number)?;
            Some(Here {
                fixed,
                one,
                known: self.known(one),
            })
        });
        all.collect()
    }

    /// The things of the open net in the order in which they are shown.
    pub(super) fn things_now(&self, model: &Model) -> Vec<Fixed> {
        let in_net = self.things.with_ids();
        let in_net = in_net.filter(|(id, ..)| self.nets.has(&id.owner));
        let all = in_net.filter_map(|(id, number, one)| {
            let is = match one.kind {
                ThingKind::Output if of_output(one) == Kind::Light => Is::Lamp,
                ThingKind::Output => Is::Output,
                ThingKind::Contact => self
                    .open_while(id)
                    .map_or(Is::Contact, |open_while| Is::Opening { open_while }),
            };
            if !self.is_in_sight(id, one.room(), what_is(is, one)) {
                return None;
            }
            let place = model.place_of(one.room());
            let fixed = Fixed {
                number,
                owner: id.owner,
                is,
                place,
            };
            Some((one, fixed))
        });
        let mut all: Vec<(&Kept, Fixed)> = all.collect();
        all.sort_by(|(one, here), (other, there)| {
            let kinds = (here.place, rank(here.is)).cmp(&(there.place, rank(there.is)));
            kinds.then_with(|| one.compare(here.number, other, there.number))
        });
        all.into_iter().map(|(_, fixed)| fixed).collect()
    }

    fn room_in_sight(&self) -> Option<usize> {
        self.net.model.place(self.net.place.as_ref()?)
    }

    /// The rooms in which something is, in the order of their names.
    fn rooms_now(&self, all: &[Here]) -> Vec<Room> {
        let chosen = self.room_in_sight();
        let first = all.first().map(|one| one.fixed.place);
        // One room alone has room for everything.
        let is_alone = chosen.is_some() || all.iter().all(|one| Some(one.fixed.place) == first);
        let has_contacts = is_alone || self.is_button_wanted();
        let places = self.net.model.places.iter().enumerate();
        let places = places.filter(|(place, _)| chosen.is_none_or(|chosen| chosen == *place));
        let rooms = places.map(|(place, known)| {
            // Nobody has to look at a button while there is more to see.
            let own = all.iter().filter(|one| {
                one.fixed.place == place && (has_contacts || one.fixed.is != Is::Contact)
            });
            let own: Vec<&Here> = own.collect();
            let most = if !is_alone && own.len() > MOST {
                MOST - 1
            } else {
                own.len()
            };
            let (shown, more) = own.split_at(most);
            let mut dots: Vec<Dot> = Vec::with_capacity(most + 1);
            for (index, here) in shown.iter().enumerate() {
                let is_same = |other: Option<&&Here>| {
                    other.is_some_and(|other| other.one.name() == here.one.name())
                };
                let before = index.checked_sub(1).and_then(|before| own.get(before));
                // Things with the same name are beside each other.
                let has_double = is_same(before) || is_same(own.get(index + 1));
                dots.push(self.dot(here, has_double));
            }
            if !more.is_empty() {
                let light = if more.iter().any(|one| one.known == Known::NotReached) {
                    Light::Red
                } else if more.iter().any(|one| one.is_on()) {
                    Light::On
                } else {
                    Light::Off
                };
                dots.push(Dot {
                    name: words::more(more.len()),
                    state: words::SHOW_ALL,
                    light,
                    is_wrong: false,
                    action: Some(Action::Net(Step::Node(known.id))),
                    is_more: true,
                });
            }
            let values = self
                .net
                .model
                .values
                .get(&place)
                .cloned()
                .unwrap_or_default();
            Room {
                id: known.id,
                name: capital(&known.name),
                is_red: dots.iter().any(|dot| dot.light == Light::Red)
                    || values.iter().any(|(_, is_well)| !is_well),
                is_lit: own
                    .iter()
                    .any(|one| one.fixed.is == Is::Lamp && one.is_on()),
                values,
                dots,
            }
        });
        rooms
            .filter(|room| !room.dots.is_empty() || !room.values.is_empty())
            .collect()
    }

    /// What is measured in each room, and whether that is well. The temperature says most.
    pub(super) fn values_now(&self, model: &Model) -> BTreeMap<usize, Vec<(String, bool)>> {
        let values = self.sensors.all().map(|(_, one)| one);
        let values = values.filter(|one| one.thousandths.is_some() && self.nets.has(&one.id.owner));
        let values = values
            .filter(|one| self.is_in_sight(&one.id, one.room.as_deref(), what_is_measured(one)));
        let is_well = |watched| !matches!(watched, Watched::Alert { .. } | Watched::Silent { .. });
        let mut values: Vec<_> = values.collect();
        values.sort_by_key(|one| (is_well(one.watched), !one.unit.contains('°'), &one.id));
        let mut rooms: BTreeMap<usize, Vec<(String, bool)>> = BTreeMap::new();
        for one in values {
            let room = rooms
                .entry(model.place_of(one.room.as_deref()))
                .or_default();
            if room.len() < VALUES {
                room.push((value(one), is_well(one.watched)));
            }
        }
        rooms
    }

    fn dot(&self, here: &Here, has_double: bool) -> Dot {
        let one = here.one;
        let is_opening = matches!(here.fixed.is, Is::Opening { .. });
        let is_on = here.is_on();
        let wrong = |on: bool| one.desired == Some(!on) && one.kind == ThingKind::Output;
        let wish = self.wish_for(here.fixed.number);
        let (state, light, is_wrong) = match here.known {
            Known::NotReached => (words::NOT_REACHED, Light::Red, true),
            _ if wish.is_some() => {
                let light = match (is_on, here.fixed.is) {
                    (true, Is::Lamp) => Light::Lamp,
                    (true, _) => Light::On,
                    _ => Light::Off,
                };
                let state = wish.map_or("", |wish| words::waits(wish.waits, wish.on));
                (state, light, false)
            }
            Known::NotMeasured => (words::NOT_KNOWN, Light::Off, false),
            Known::Yes(on) if is_on => {
                let light = match here.fixed.is {
                    Is::Lamp => Light::Lamp,
                    _ => Light::On,
                };
                let state = match (is_opening, wrong(on)) {
                    (true, _) => words::OPEN,
                    (_, true) => words::SHOULD_BE_OFF,
                    _ => words::ON,
                };
                (state, light, wrong(on))
            }
            Known::Yes(on) => {
                let state = match (is_opening, wrong(on)) {
                    (true, _) => words::CLOSED,
                    (_, true) => words::SHOULD_BE_ON,
                    _ => words::OFF,
                };
                (state, Light::Off, wrong(on))
            }
        };
        // Without a measurement, the last answer says which way it goes.
        let measured = one.reported.or(one.answer.map(|answer| answer.measured));
        let on = !measured.unwrap_or(false);
        // In kiosk mode, nobody is there who could answer a question.
        let may = self.may_switch(one) && (one.harm == Harm::Harmless || !self.net.own.is_kiosk);
        let name = if has_double {
            full_name(one)
        } else {
            one.name().into()
        };
        Dot {
            name: capital(&name),
            state,
            light,
            is_wrong,
            is_more: false,
            action: may.then_some(Action::Switch(here.fixed.number, on)),
        }
    }
}

const fn rank(is: Is) -> u8 {
    match is {
        Is::Lamp => 0,
        Is::Opening { .. } => 1,
        Is::Output => 2,
        Is::Contact => 3,
    }
}
