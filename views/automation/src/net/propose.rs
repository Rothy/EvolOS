//! Finds what a person means with a name. A name that could be several things is a question
//! and no guess.

use alloc::{format, string::String, vec::Vec};
use evolos_actions::{OneDay, PlanWish, StartWish};
use evolos_elements::names::small;
use evolos_protocol::{DevicesState, PlanDoes, PlanStart, Target, ThingKind};

use super::{
    draft::{Draft, DraftStep, next_day},
    model::End,
    paths::Names,
    state::{Page, Step},
    words,
};
use crate::{
    apart::Runs,
    groups::{value_name, words as group_words},
    nets::About,
    plans::{Meant, NoPlan},
    state::Automation,
    things::Kept,
    words::full_name,
};

/// Letters of a name that is only shown.
const SHORT: usize = 60;

/// Something with all the names that it goes by.
pub(super) struct Candidate<T> {
    pub names: Vec<String>,
    pub room: Option<String>,
    pub is: T,
}

fn lower(text: &str) -> String {
    small(text.trim()).collect()
}

/// In letters. "In" is the start of too many names.
const SHORTEST_PART: usize = 3;

/// How well a name fits. The best way that fits at all counts.
pub(super) fn fits(name: &str, wanted: &str, way: usize) -> bool {
    match way {
        0 => name == wanted.trim(),
        1 => lower(name) == lower(wanted),
        2 => {
            const SMALL: [&str; 10] = [
                "the", "my", "our", "der", "die", "das", "dem", "den", "in", "im",
            ];
            let is_letter = |letter: char| letter.is_alphanumeric();
            let name = lower(name);
            let wanted = lower(wanted);
            let mut wanted = wanted
                .split(|letter| !is_letter(letter))
                .filter(|word| !word.is_empty() && !SMALL.contains(word))
                .peekable();
            wanted.peek().is_some()
                && wanted.all(|word| {
                    name.split(|letter| !is_letter(letter))
                        .any(|own| own == word)
                })
        }
        // "Door" is the front door as well as the doorbell, so it is asked. In German, the
        // last part of a word says what it is: "Tür" and "Haustür".
        _ => {
            let (name, wanted) = (lower(name), lower(wanted));
            let mut words = name.split(|letter: char| !letter.is_alphanumeric());
            wanted.chars().count() >= SHORTEST_PART
                && (name.starts_with(&wanted) || words.any(|word| word.ends_with(&wanted)))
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

    /// Everything in the net that is there by itself.
    pub(super) fn all_named(&self) -> Vec<Candidate<evolos_protocol::ThingId>> {
        let mut all = self.things_named(ThingKind::Output);
        all.extend(self.things_named(ThingKind::Contact));
        all.extend(self.values_named(""));
        all
    }

    /// Only those with this unit, or all of them if it is empty.
    fn values_named(&self, unit: &str) -> Vec<Candidate<evolos_protocol::ThingId>> {
        let own = self.sensors.all().map(|(_, one)| one);
        let own = own.filter(|one| self.nets.has(&one.id.owner));
        let own = own.filter(|one| unit.is_empty() || one.unit == unit);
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
            &StartWish::Once { minute, day } => {
                let now = self.day_and_minute().ok_or(NoPlan::NoTime)?;
                let day = match day {
                    OneDay::Ahead(ahead) => now.0 + u32::from(ahead),
                    OneDay::Next(weekday) => next_day(now, minute, Some(weekday)),
                };
                let is_ahead = (day, minute) > now;
                is_ahead
                    .then_some(PlanStart::Once { day, minute })
                    .ok_or(NoPlan::Over)
            }
            // If the clock is set forward or back until then, the person sees which time it is.
            &StartWish::Soon(minutes) => {
                let wall = self.net.clock(self.now).wall.ok_or(NoPlan::NoTime)?;
                let at = wall.as_secs().div_ceil(60) + u64::from(minutes);
                let day = u32::try_from(at / 1440).map_err(|_| NoPlan::NoTime)?;
                let minute = (at % 1440) as u16;
                Ok(PlanStart::Once { day, minute })
            }
            &StartWish::Sun { sets, after, days } => {
                let start = PlanStart::Sun { sets, after, days };
                self.has_sun().then_some(start).ok_or(NoPlan::NoPlace)
            }
            // The person sees which time that is.
            &StartWish::SunOnce { sets, after, day } => {
                let now = self.day_and_minute().ok_or(NoPlan::NoTime)?;
                if !self.has_sun() {
                    return Err(NoPlan::NoPlace);
                }
                let at = |day| self.by_sun(day, sets, after);
                let is_ahead = |at: &(u32, u16)| *at > now;
                let found = match day {
                    OneDay::Ahead(ahead) => at(now.0 + u32::from(ahead)).filter(is_ahead),
                    OneDay::Next(weekday) => {
                        let is_it =
                            |day: &u32| words::weekday(u64::from(*day)) == usize::from(weekday);
                        let days = (now.0..=now.0 + 7).filter(is_it);
                        days.filter_map(at).find(is_ahead)
                    }
                };
                let (day, minute) = found.ok_or(NoPlan::Over)?;
                Ok(PlanStart::Once { day, minute })
            }
            StartWish::Contact { name, .. } | StartWish::Opening { name, .. } => {
                let found = find(&self.things_named(ThingKind::Contact), name, room);
                let thing = found.unwrap_or_else(|| {
                    let outputs = self.things_named(ThingKind::Output);
                    Err(unfit(name, [outputs, self.values_named("")]))
                })?;
                let on = match wish {
                    StartWish::Contact { on, .. } => *on,
                    // The usual contact is on while the door is closed. The proposal says
                    // which of both it is.
                    StartWish::Opening { opens, .. } => {
                        *opens == self.open_while(&thing).unwrap_or(false)
                    }
                    _ => return Err(NoPlan::Unfit(name.clone())),
                };
                Ok(PlanStart::Contact { thing, on })
            }
            StartWish::Value {
                name,
                side,
                at,
                unit,
            } => {
                let found = find(&self.values_named(unit), name, room);
                let sensor = found.unwrap_or_else(|| {
                    let outputs = self.things_named(ThingKind::Output);
                    let contacts = self.things_named(ThingKind::Contact);
                    // "Above 60 %" says nothing to a thermometer.
                    if find(&self.values_named(""), name, room).is_some() {
                        return Err(NoPlan::Unfit(name.clone()));
                    }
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
                || find(&self.values_named(""), name, room).is_some();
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
            Target::You(_) => true,
        };
        is_good
            .then_some(target)
            .ok_or_else(|| NoPlan::Unfit(name.into()))
    }

    pub(crate) fn show_wish(&mut self, wish: &PlanWish, about: Meant) -> Result<(), NoPlan> {
        if self.nets.is_saving(About::Draft) {
            return Err(NoPlan::Saving);
        }
        let open = self.nets.open().filter(|_| self.may_change_nets());
        let Some((open, _)) = open else {
            return Err(match (&self.runs, self.devices) {
                (Runs::Elsewhere { on, .. }, _) => NoPlan::Elsewhere(Some(on.clone())),
                (_, DevicesState::Passive) => NoPlan::Elsewhere(None),
                _ => NoPlan::NotNow,
            });
        };
        if about != Meant::Draft && self.has_unsaved() {
            return Err(NoPlan::Unsaved);
        }
        self.refresh_net();
        let fresh = match about {
            Meant::Draft => None,
            Meant::Plan(number) => {
                let known = self.nets.plan(number).ok_or(NoPlan::Gone)?;
                Some(Draft::of(known))
            }
            Meant::New if self.nets.is_full() => return Err(NoPlan::Full),
            Meant::New => Some(Draft::new(open)),
        };
        let net = fresh.as_ref().or(self.net.draft.as_ref());
        // The names are those of the net with the automation.
        self.nets.choose(net.ok_or(NoPlan::Gone)?.net);
        let found = self.start_of(&wish.start).and_then(|start| {
            let target = match wish.does {
                // Whoever only wants to be reminded at a time can still write why.
                PlanDoes::Tells if start.is_time() && wish.target.is_empty() => {
                    Target::You(words::REMINDER.into())
                }
                PlanDoes::Tells => Target::You(wish.target.clone()),
                _ => self.target_of(&wish.target)?,
            };
            Ok((start, target))
        });
        let (start, target) = match found {
            Ok(found) => found,
            Err(no) => {
                self.nets.choose(open);
                return Err(no);
            }
        };
        let is_fresh = fresh.is_some();
        let Some(mut draft) = fresh.or(self.net.draft.take()) else {
            return Err(NoPlan::Gone);
        };
        let had_work = !is_fresh && draft.has_work();
        draft.show(None);
        draft.between = wish.between.filter(|_| !start.is_time());
        (draft.start, draft.target, draft.does) = (Some(start), Some(target), wish.does);
        if !had_work {
            draft.begin_here();
        }
        self.net.page = Page::Net;
        self.put_choice_aside();
        (self.net.selected, self.net.source, self.net.asked) = (None, None, None);
        self.nets.forget_failure(About::Draft);
        self.net.draft = Some(draft);
        self.net.changed();
        self.offer(Step::Draft(DraftStep::Save));
        Ok(())
    }

    /// Whatever key somebody presses now was meant for something else. Only the Tab key
    /// leads to what is offered.
    fn offer(&mut self, next: Step) {
        self.go(None);
        self.net.next = Some(next);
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
        self.offer(Step::AskToRemove(false));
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
        Key::Value(..) | Key::Measured(_) | Key::Time(..) | Key::Once(..) | Key::Sun(..)
            if !end.about.is_empty() =>
        {
            format!("{}, {}", end.name, end.about)
        }
        _ => end.name.clone(),
    }
}
