//! Finds what a person means with a name. A name that could be several things is a question
//! and no guess.

use alloc::{format, string::String, vec::Vec};
use evolos_actions::{PlanWish, StartWish};
use evolos_elements::names::small;
use evolos_protocol::{PlanStart, Target, ThingKind};

use super::{draft::Draft, model::End, paths::Names, state::Page, words};
use crate::{
    groups::{value_name, words as group_words},
    plans::NoPlan,
    state::Automation,
    things::Kept,
    words::full_name,
};

/// Letters of a name that is only shown.
const SHORT: usize = 60;

/// Something with all the names that it goes by.
struct Candidate<T> {
    names: Vec<String>,
    room: Option<String>,
    is: T,
}

fn lower(text: &str) -> String {
    small(text.trim()).collect()
}

/// How well a name fits. The best way that fits at all counts.
fn fits(name: &str, wanted: &str, way: usize) -> bool {
    match way {
        0 => name == wanted.trim(),
        1 => lower(name) == lower(wanted),
        2 => lower(name).starts_with(&lower(wanted)),
        _ => {
            let is_letter = |letter: char| letter.is_alphanumeric();
            let name = lower(name);
            let wanted = lower(wanted);
            let mut wanted = wanted
                .split(|letter| !is_letter(letter))
                .filter(|word| !word.is_empty())
                .peekable();
            wanted.peek().is_some()
                && wanted.all(|word| {
                    name.split(|letter| !is_letter(letter))
                        .any(|own| own == word)
                })
        }
    }
}

/// `None` if nothing has this name.
fn find<T: Clone>(
    all: &[Candidate<T>],
    wanted: &str,
    room: Option<&str>,
) -> Option<Result<T, NoPlan>> {
    if wanted.trim().is_empty() {
        return None;
    }
    for way in 0..4 {
        let has_name = |one: &&Candidate<T>| one.names.iter().any(|name| fits(name, wanted, way));
        let found: Vec<&Candidate<T>> = all.iter().filter(has_name).collect();
        match found[..] {
            [] => {}
            [one] => return Some(Ok(one.is.clone())),
            _ => {
                // The room that the person looks at decides.
                let is_here = |one: &&&Candidate<T>| {
                    room.is_some() && one.room.as_deref().map(lower) == room.map(lower)
                };
                let mut here = found.iter().filter(is_here);
                return Some(match (here.next(), here.next()) {
                    (Some(one), None) => Ok(one.is.clone()),
                    _ => Err(NoPlan::Several(wanted.into())),
                });
            }
        }
    }
    None
}

impl Automation {
    fn things_named(&self, kind: ThingKind) -> Vec<Candidate<evolos_protocol::ThingId>> {
        let names = Names::new(self);
        let own = self.things.with_ids();
        let own = own.filter(|(id, _, one)| one.kind == kind && self.nets.has(&id.owner));
        own.map(|(id, _, one)| Candidate {
            names: names_of(&names, one),
            room: one.room().map(Into::into),
            is: id.clone(),
        })
        .collect()
    }

    fn values_named(&self) -> Vec<Candidate<evolos_protocol::ThingId>> {
        let own = self.sensors.all().map(|(_, one)| one);
        let own = own.filter(|one| self.nets.has(&one.id.owner));
        own.map(|one| {
            let mut names = Vec::from([
                one.what.clone(),
                value_name(one),
                words::the_value(&one.what, &one.from),
                format!("{} of {}", one.what, one.from),
            ]);
            if let Some(room) = &one.room {
                names.push(group_words::in_room(&one.what, room));
            }
            Candidate {
                names,
                room: one.room.clone(),
                is: one.id.clone(),
            }
        })
        .collect()
    }

    pub(super) fn chosen_room(&self) -> Option<&str> {
        let model = &self.net.model;
        let place = model.place(self.net.place.as_ref()?)?;
        Some(&model.places[place].name)
    }

    fn start_of(&self, wish: &StartWish) -> Result<PlanStart, NoPlan> {
        let room = self.chosen_room();
        let unfit = |name: &String, others: [Vec<Candidate<_>>; 2]| {
            let mut others = others.iter();
            if others.any(|all| find(all, name, room).is_some()) {
                NoPlan::Unfit(name.clone())
            } else {
                NoPlan::Unknown(name.clone())
            }
        };
        match wish {
            &StartWish::At { minute, days } => Ok(PlanStart::At { minute, days }),
            StartWish::Contact { name, on } => {
                let found = find(&self.things_named(ThingKind::Contact), name, room);
                let thing = found.unwrap_or_else(|| {
                    let outputs = self.things_named(ThingKind::Output);
                    Err(unfit(name, [outputs, self.values_named()]))
                })?;
                Ok(PlanStart::Contact { thing, on: *on })
            }
            StartWish::Value { name, side, at } => {
                let found = find(&self.values_named(), name, room);
                let sensor = found.unwrap_or_else(|| {
                    let outputs = self.things_named(ThingKind::Output);
                    let contacts = self.things_named(ThingKind::Contact);
                    Err(unfit(name, [outputs, contacts]))
                })?;
                Ok(PlanStart::Value {
                    sensor,
                    side: *side,
                    at: *at,
                })
            }
        }
    }

    fn target_of(&self, name: &str) -> Result<Target, NoPlan> {
        let room = self.chosen_room();
        let outputs = self.things_named(ThingKind::Output).into_iter();
        let mut all: Vec<Candidate<Target>> = outputs
            .map(|one| Candidate {
                names: one.names,
                room: one.room,
                is: Target::Output(one.is),
            })
            .collect();
        let groups = self
            .groups
            .all()
            .filter(|(_, known)| self.is_group_in_net(known));
        all.extend(groups.map(|(number, known)| Candidate {
            names: Vec::from([known.group.name.clone()]),
            room: None,
            is: Target::Group(number),
        }));
        let Some(found) = find(&all, name, room) else {
            let contacts = self.things_named(ThingKind::Contact);
            let is_other = find(&contacts, name, room).is_some()
                || find(&self.values_named(), name, room).is_some();
            return Err(if is_other {
                NoPlan::Unfit(name.into())
            } else {
                NoPlan::Unknown(name.into())
            });
        };
        let target = found?;
        let is_good = match &target {
            Target::Output(id) => {
                let number = self.things.number_of(id);
                number.is_some_and(|number| self.is_harmless(number))
            }
            Target::Group(number) => self.is_group_harmless(*number),
        };
        is_good
            .then_some(target)
            .ok_or_else(|| NoPlan::Unfit(name.into()))
    }

    pub(crate) fn show_wish(
        &mut self,
        wish: &PlanWish,
        changes: Option<u32>,
    ) -> Result<(), NoPlan> {
        let known = changes.map(|number| self.nets.plan(number).cloned());
        let is_saving = self.nets.is_saving(crate::nets::About::Draft);
        let has_no_room = changes.is_none() && self.nets.is_full();
        if known == Some(None) || is_saving || has_no_room || !self.may_change_nets() {
            return Err(NoPlan::NotNow);
        }
        let Some((open, _)) = self.nets.open() else {
            return Err(NoPlan::NotNow);
        };
        self.refresh_net();
        let mut draft = match known.flatten() {
            Some(known) => Draft::of(&known),
            None => Draft::new(open),
        };
        // The names are those of the net with the automation.
        self.nets.choose(draft.net);
        let found = self.start_of(&wish.start).and_then(|start| {
            let target = self.target_of(&wish.target)?;
            Ok((start, target))
        });
        let (start, target) = match found {
            Ok(found) => found,
            Err(no) => {
                self.nets.choose(open);
                return Err(no);
            }
        };
        draft.between = wish
            .between
            .filter(|_| !matches!(start, PlanStart::At { .. }));
        (draft.start, draft.target, draft.does) = (Some(start), Some(target), wish.does);
        self.net.page = Page::Net;
        self.put_choice_aside();
        (self.net.selected, self.net.source) = (None, None);
        self.open_draft(draft);
        Ok(())
    }

    pub(crate) fn ask_to_remove(&mut self, number: u32) -> bool {
        let Some(known) = self.nets.plan(number) else {
            return false;
        };
        let net = known.plan.net;
        self.nets.choose(net);
        self.net.page = Page::Net;
        self.put_choice_aside();
        self.net.asked = Some(number);
        self.select_plan(number);
        true
    }

    pub(crate) fn name_of_selected(&self) -> Option<String> {
        let model = &self.net.model;
        let text = match self.net.meant()[..] {
            [path] => {
                let path = &model.paths[path];
                let (start, effect) = (&model.starts[path.start], &model.effects[path.effect]);
                format!("{}, {}, {}", start.name, path.words[1], effect.name)
            }
            _ => match self.selected_end() {
                Some(end) => name_of_end(end),
                None => self.chosen_room()?.into(),
            },
        };
        if text.chars().count() <= SHORT {
            return Some(text);
        }
        let cut: String = text.chars().take(SHORT - 3).collect();
        Some(format!("{}...", cut.trim_end()))
    }
}

fn names_of(names: &Names, one: &Kept) -> Vec<String> {
    let mut all = Vec::from([one.name().into(), names.of(one), full_name(one)]);
    if let Some(room) = one.room() {
        all.push(group_words::in_room(one.name(), room));
        all.push(format!("{} {room}", one.name()));
        all.push(format!("{room} {}", one.name()));
    }
    all
}

pub(super) fn name_of_end(end: &End) -> String {
    use super::model::Key;
    match end.key {
        Key::Value(..) | Key::Measured(_) | Key::Time(..) if !end.about.is_empty() => {
            format!("{}, {}", end.name, end.about)
        }
        _ => end.name.clone(),
    }
}
