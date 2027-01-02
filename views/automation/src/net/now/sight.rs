//! What the view shows: everything, or what a person wants to see. What comes into a room
//! later belongs to it as well, because it is no list of things.

use alloc::{string::String, vec::Vec};
use evolos_elements::names::same_letters;
use evolos_protocol::{Joins, Member, Net, RoomPart, RoomView, Sensor, ThingId};

use super::{Is, words};
use crate::{
    groups::{Sort, sort_of_contacts, value_name},
    net::{model::Key, paths::Names, words::capital},
    state::Automation,
    things::Kept,
};

/// What the person sees now.
#[derive(Default)]
pub(in crate::net) struct Sight {
    pub view: RoomView,
    /// The kept view that it began with.
    pub of: Option<u32>,
    /// The kept view that the person opened from outside, so Escape leads back out of it.
    pub came: Option<u32>,
    /// What is on its way to be kept.
    pub sent: Option<RoomView>,
}

/// What something is for a person who says what they want to see.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum What {
    Lamp,
    Window,
    Door,
    Other,
    /// Perhaps a button. Only its name leads to it.
    Contact,
    Temperature,
    Value,
}

/// Nothing is chosen, so everything is there.
pub(super) fn is_everything(view: &RoomView) -> bool {
    view.only.is_empty() && view.without.is_empty() && view.larger == 0
}

fn is_in(room: Option<&str>, part: &RoomPart) -> bool {
    match (part, room) {
        (RoomPart::Room(wanted), Some(room)) => same_letters(wanted, room).is_eq(),
        _ => false,
    }
}

pub(super) fn what_is_measured(sensor: &Sensor) -> What {
    if sensor.unit.contains('°') {
        What::Temperature
    } else {
        What::Value
    }
}

pub(super) fn what_is(is: Is, one: &Kept) -> What {
    match is {
        Is::Lamp => What::Lamp,
        Is::Output => What::Other,
        Is::Contact => What::Contact,
        Is::Opening { .. } => match sort_of_contacts([one].into_iter()) {
            Sort::Windows => What::Window,
            _ => What::Door,
        },
    }
}

impl Automation {
    fn is_part(&self, part: &RoomPart, id: &ThingId, room: Option<&str>, what: What) -> bool {
        match part {
            RoomPart::Lamps => what == What::Lamp,
            RoomPart::Windows => what == What::Window,
            RoomPart::Doors => what == What::Door,
            RoomPart::Others => what == What::Other,
            RoomPart::Values => matches!(what, What::Value | What::Temperature),
            RoomPart::Temperatures => what == What::Temperature,
            RoomPart::Room(_) => is_in(room, part),
            RoomPart::Thing(wanted) => wanted == id,
            RoomPart::Group(number) => self.groups.get(*number).is_some_and(|known| {
                known.group.members.iter().any(|member| match member {
                    Member::Thing(wanted) => wanted == id,
                    Member::Device(owner) => *owner == id.owner,
                })
            }),
        }
    }

    /// Whether the person sees this now.
    pub(super) fn is_in_sight(&self, id: &ThingId, room: Option<&str>, what: What) -> bool {
        let view = &self.net.sight.view;
        let is_it = |part: &RoomPart| self.is_part(part, id, room, what);
        // Of rooms and of all else, one each.
        let is_wanted = |is_room: bool| {
            let mut parts = view.only.iter().filter(|part| part.is_room() == is_room);
            let mut is_free = true;
            parts.any(|part| {
                is_free = false;
                is_it(part)
            }) || is_free
        };
        is_wanted(true) && is_wanted(false) && !view.without.iter().any(is_it)
    }

    /// Whether there is more of the same elsewhere, so that the sentence says "here".
    pub(super) fn sees_a_part(&self) -> bool {
        let view = &self.net.sight.view;
        let is_kind = |part: &RoomPart| {
            !matches!(
                part,
                RoomPart::Room(_) | RoomPart::Group(_) | RoomPart::Thing(_)
            )
        };
        let has_all = |net: &Net| net.joins == Joins::Everything && net.without.is_empty();
        self.room_in_sight().is_some()
            || !view.only.iter().chain(&view.without).all(is_kind)
            || self.nets.open().is_some_and(|(_, net)| !has_all(net))
    }

    /// Whether something of another kind is left out.
    pub(super) fn sees_some_kinds(&self) -> bool {
        let view = &self.net.sight.view;
        !view.only.is_empty() || !view.without.is_empty()
    }

    fn name_of_part(&self, part: &RoomPart) -> String {
        match part {
            RoomPart::Room(name) => {
                let key = Key::Room(evolos_elements::names::small(name).collect());
                let place = self.net.model.place(&key);
                let known = place.map(|place| &self.net.model.places[place].name);
                capital(known.unwrap_or(name))
            }
            RoomPart::Group(number) => match self.groups.get(*number) {
                Some(known) => known.group.name.clone(),
                None => words::GONE.into(),
            },
            RoomPart::Thing(id) => {
                let number = self.things.number_of(id);
                let thing = number.and_then(|number| self.things.get(number));
                let sensor = || {
                    let mut all = self.sensors.all();
                    all.find(|(_, one)| one.id == *id).map(|(_, one)| one)
                };
                match (thing, thing.is_none().then(sensor).flatten()) {
                    (Some(one), _) => capital(&Names::new(self).of(one)),
                    (_, Some(one)) => capital(&value_name(one)),
                    _ => words::GONE.into(),
                }
            }
            kind => words::kind(kind).into(),
        }
    }

    fn names_of_parts(&self, parts: &[RoomPart]) -> String {
        let names: Vec<String> = parts.iter().map(|part| self.name_of_part(part)).collect();
        names.join(", ")
    }

    /// What the view is called as long as nobody gave it a name.
    pub(super) fn name_of_view(&self, view: &RoomView) -> String {
        if !view.name.is_empty() {
            return view.name.clone();
        }
        match (&view.only[..], &view.without[..]) {
            ([], []) if view.larger > 0 => words::LARGER.into(),
            ([], []) if view.larger < 0 => words::SMALLER.into(),
            ([], []) => words::EVERYTHING.into(),
            ([], without) => words::without(&self.names_of_parts(without)),
            (only, _) => self.names_of_parts(only),
        }
    }

    pub(in crate::net) fn name_of_sight(&self) -> String {
        self.name_of_view(&self.net.sight.view)
    }

    /// The same in a sentence, or nothing if everything is there.
    pub(super) fn about_sight(&self) -> String {
        let view = &self.net.sight.view;
        let names = |parts: &[RoomPart]| self.names_of_parts(parts);
        match (&view.only[..], &view.without[..]) {
            ([], []) => String::new(),
            (only, []) => words::shows_only(&names(only)),
            ([], without) => words::shows_without(&names(without)),
            (only, without) => words::shows_only_without(&names(only), &names(without)),
        }
    }

    pub(super) fn is_button_wanted(&self) -> bool {
        let only = &self.net.sight.view.only;
        only.iter().any(|part| !part.is_room())
    }

    /// The view belongs to the net that is open.
    pub(in crate::net) fn check_sight(&mut self) {
        let open = self.nets.open().map_or(0, |(number, _)| number);
        if self.net.sight.view.net != open {
            self.net.sight = Sight {
                view: RoomView {
                    net: open,
                    ..RoomView::default()
                },
                ..Sight::default()
            };
        }
    }
}
