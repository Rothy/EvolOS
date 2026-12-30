//! Keeps what the devices measure, and what a person says it is for. All values of
//! a device belong together, so a person sees one card for each device.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use core::time::Duration;
use evolos_protocol::{AutomationRequest, MAX_SENSORS, Sensor, ThingId, Use, Watched};

use crate::words::plain;

/// How long the cell may take to save an answer.
const PATIENCE: Duration = Duration::from_secs(90);

/// Something that a person said and that is not saved yet.
struct Choice {
    id: u32,
    number: u32,
    at: Duration,
}

#[derive(Default)]
pub(crate) struct Sensors {
    /// In the order of their devices.
    all: BTreeMap<ThingId, (u32, Sensor)>,
    last_number: u32,
    choices: Vec<Choice>,
    /// The person wants to say something else about this one.
    changing: Option<u32>,
    /// What was said about this one is not saved.
    not_saved: Option<u32>,
    /// The values of this device are at the top, because a person has just plugged it in.
    first: Option<[u8; 16]>,
}

/// All values of one device.
pub(crate) struct Card<'a> {
    /// The value that has a purpose, or that can get one.
    pub main: Option<(u32, &'a Sensor)>,
    pub others: Vec<&'a Sensor>,
}

impl Card<'_> {
    /// Any of them. A device without values has no card.
    pub fn one(&self) -> Option<&Sensor> {
        let main = self.main.map(|(_, sensor)| sensor);
        main.or_else(|| self.others.first().copied())
    }

    /// Whether it asks or says something that a person has to know.
    pub fn needs_person(&self) -> bool {
        self.rank() < 3
    }

    /// What needs a person is at the top.
    fn rank(&self) -> u8 {
        match self.main {
            Some((_, sensor)) => match sensor.watched {
                Watched::Alert { .. } => 0,
                Watched::Silent { .. } | Watched::Gone | Watched::Unproven
                    if sensor.limit.is_some() =>
                {
                    1
                }
                _ if sensor.what_for.is_none() => 2,
                _ => 3,
            },
            None => 4,
        }
    }
}

impl Sensors {
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// The cell sends everything again, and no answer comes any more. Whatever was
    /// saved arrives with the sensors.
    pub fn clear(&mut self) {
        *self = Sensors {
            last_number: self.last_number,
            ..Sensors::default()
        };
    }

    pub fn find(&self, id: &ThingId) -> Option<(u32, &Sensor)> {
        let (number, sensor) = self.all.get(id)?;
        Some((*number, sensor))
    }

    pub fn get(&self, number: u32) -> Option<&Sensor> {
        let mut all = self.all.values();
        all.find(|(one, _)| *one == number)
            .map(|(_, sensor)| sensor)
    }

    /// With their numbers.
    pub fn all(&self) -> impl Iterator<Item = (u32, &Sensor)> {
        self.all.values().map(|(number, sensor)| (*number, sensor))
    }

    pub fn show_first(&mut self, owner: [u8; 16]) {
        self.first = Some(owner);
    }

    pub fn show_none_first(&mut self) {
        self.first = None;
    }

    /// Those that a person wants to hear of.
    pub fn watched(&self) -> impl Iterator<Item = (u32, &Sensor)> {
        let all = self.all();
        all.filter(|(_, sensor)| sensor.limit.is_some() && !sensor.is_quiet)
    }

    /// Returns whether it is new or has another name now.
    pub fn learn(&mut self, sensor: Sensor) -> bool {
        let texts = |text: &str| plain(text).collect::<String>();
        let sensor = Sensor {
            what: texts(&sensor.what),
            unit: texts(&sensor.unit),
            from: texts(&sensor.from),
            room: sensor.room.as_deref().map(texts),
            ..sensor
        };
        if sensor.what_for.is_some() {
            self.first.take_if(|owner| *owner == sensor.id.owner);
        }
        if let Some((number, known)) = self.all.get_mut(&sensor.id) {
            // It was saved after all, or somebody else said something.
            if known.what_for != sensor.what_for {
                self.not_saved.take_if(|one| one == number);
            }
            let is_other = (&known.what, &known.from, &known.room)
                != (&sensor.what, &sensor.from, &sensor.room);
            *known = sensor;
            return is_other;
        }
        let has_room = self.all.len() < MAX_SENSORS;
        if has_room {
            self.last_number = self.last_number.wrapping_add(1);
            self.all
                .insert(sensor.id.clone(), (self.last_number, sensor));
        }
        has_room
    }

    pub fn remove(&mut self, id: &ThingId) {
        if let Some((number, _)) = self.all.remove(id) {
            self.choices.retain(|choice| choice.number != number);
            self.changing.take_if(|one| *one == number);
            self.not_saved.take_if(|one| *one == number);
        }
    }

    pub fn cards(&self, words: &[&str], fits: impl Fn(&Sensor, &str) -> bool) -> Vec<Card<'_>> {
        let mut cards: Vec<Card> = Vec::new();
        let mut owner = None;
        for (id, (number, sensor)) in &self.all {
            if owner != Some(id.owner) {
                owner = Some(id.owner);
                cards.push(Card {
                    main: None,
                    others: Vec::new(),
                });
            }
            let Some(card) = cards.last_mut() else {
                continue;
            };
            if sensor.is_asked && card.main.is_none() {
                card.main = Some((*number, sensor));
            } else {
                card.others.push(sensor);
            }
        }
        cards.retain(|card| {
            let mut all = card
                .main
                .map(|(_, one)| one)
                .into_iter()
                .chain(card.others.iter().copied());
            words.is_empty() || all.any(|one| words.iter().all(|word| fits(one, word)))
        });
        cards.sort_by_key(|card| {
            let owner = card.one().map(|sensor| sensor.id.owner);
            let is_first = self.first.is_some() && owner == self.first;
            (!is_first, card.rank())
        });
        cards
    }

    /// The number of the wish comes back with its answer.
    pub fn choose(
        &mut self,
        id: u32,
        number: u32,
        what_for: Option<Use>,
        now: Duration,
    ) -> Option<AutomationRequest> {
        if self.is_saving(number) {
            return None;
        }
        let sensor = self.id_of(number)?.clone();
        self.choices.push(Choice {
            id,
            number,
            at: now,
        });
        self.not_saved = None;
        Some(AutomationRequest::Choose {
            id,
            sensor,
            what_for,
        })
    }

    pub fn chosen(&mut self, id: u32, is_saved: bool) {
        let Some(place) = self.choices.iter().position(|choice| choice.id == id) else {
            return;
        };
        let number = self.choices.remove(place).number;
        if is_saved {
            self.changing.take_if(|one| *one == number);
        } else {
            self.not_saved = Some(number);
        }
    }

    pub fn tick(&mut self, now: Duration) {
        let is_late = |one: &Choice| now.saturating_sub(one.at) >= PATIENCE;
        while let Some(late) = self.choices.iter().find(|one| is_late(one)) {
            self.chosen(late.id, false);
        }
    }

    pub fn quiet(&self, number: u32, is_quiet: bool) -> Option<AutomationRequest> {
        let sensor = self.id_of(number)?.clone();
        Some(AutomationRequest::Quiet { sensor, is_quiet })
    }

    pub fn prove(&self, number: u32) -> Option<AutomationRequest> {
        Some(AutomationRequest::Prove(self.id_of(number)?.clone()))
    }

    /// Asks again what it is for, or leaves it as it is.
    pub fn change(&mut self, number: u32) {
        self.changing = (self.changing != Some(number)).then_some(number);
        self.not_saved = None;
    }

    /// Nobody wants to say something else any more.
    pub fn leave(&mut self) {
        self.changing = None;
    }

    pub fn is_changing(&self, number: u32) -> bool {
        self.changing == Some(number)
    }

    pub fn is_saving(&self, number: u32) -> bool {
        self.choices.iter().any(|choice| choice.number == number)
    }

    pub fn is_waiting(&self) -> bool {
        !self.choices.is_empty()
    }

    pub fn is_not_saved(&self, number: u32) -> bool {
        self.not_saved == Some(number)
    }

    /// All values of a device.
    pub fn of(&self, owner: [u8; 16]) -> impl Iterator<Item = (u32, &Sensor)> {
        let name = String::new();
        let all = self.all.range(ThingId { owner, name }..);
        let own = all.take_while(move |(id, _)| id.owner == owner);
        own.map(|(_, (number, sensor))| (*number, sensor))
    }

    /// Slow. Only for what a person selects.
    pub fn id_of(&self, number: u32) -> Option<&ThingId> {
        let mut all = self.all.iter();
        all.find(|(_, (one, _))| *one == number).map(|(id, _)| id)
    }
}
