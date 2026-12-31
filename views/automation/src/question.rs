//! Tells whether the view asks something, for an answer from another computer.
//! See docs/adr/0073-operate-another-evolos.md

use alloc::vec::Vec;
use evolos_setup::key_of;

use crate::Automation;

impl Automation {
    /// Which questions are open: whether to forget everything, what the sensors are for,
    /// when to tell something about a group, and what belongs to a group. It is another
    /// number as soon as one comes, goes or moves to another card.
    pub fn question_key(&self) -> Option<u64> {
        if self.is_net_shown() {
            return self.question_in_net();
        }
        if let Some(choice) = self.groups.choice.as_ref().filter(|_| self.is_choosing()) {
            // The list below the buttons can move while somebody clicks from elsewhere.
            let is_asked = choice.is_asked_to_remove;
            return Some(key_of(&("group", choice.number(), is_asked, choice.moves)));
        }
        let (cards, groups) = (self.open_cards(), self.open_groups());
        let is_any = self.is_asked_to_forget || !cards.is_empty() || !groups.is_empty();
        is_any.then(|| key_of(&(self.is_asked_to_forget, cards, groups)))
    }

    /// Whether one of them came by itself, and not because of what the person did.
    pub fn asks_by_itself(&self) -> bool {
        let is_new = |number: u32| {
            let sensor = self.sensors.get(number);
            sensor.is_some_and(|sensor| sensor.what_for.is_none())
        };
        if self.is_net_shown() || self.is_choosing() {
            return false;
        }
        // A group also asks after a restart, or if somebody made it elsewhere.
        self.open_cards().iter().any(|card| is_new(card.1)) || !self.open_groups().is_empty()
    }

    /// The groups with a question: their place among all groups, and their number.
    fn open_groups(&self) -> Vec<(usize, u32)> {
        let all = self.fitting_groups().into_iter().enumerate();
        let open = all.filter(|(_, (_, known))| self.asks_when(known));
        open.map(|(place, (number, _))| (place, number)).collect()
    }

    /// The cards with a question: their place among all cards, the number of the sensor,
    /// and whether a person wants to change the answer, which gives more buttons.
    fn open_cards(&self) -> Vec<(usize, u32, bool)> {
        let all = self.shown_cards();
        let cards = all.iter().enumerate().filter_map(|(place, card)| {
            let (number, sensor) = card.main?;
            let is_changing = self.sensors.is_changing(number);
            let is_open = self.is_question_open(number, sensor);
            is_open.then_some((place, number, is_changing))
        });
        cards.collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Action, Automation,
        net::Step,
        tests::cards::{actions, freezer, measuring, sensor},
    };
    use evolos_protocol::{AutomationEvent, Sensor, Use, Watched};
    use std::{collections::BTreeSet, time::Duration};

    #[test]
    fn the_question_has_a_number_while_it_is_open() {
        let mut view = Automation::default();
        assert_eq!(view.question_key(), None);
        view.act(Action::AskToForget(true));
        assert!(view.question_key().is_some());
        view.act(Action::AskToForget(false));
        assert_eq!(view.question_key(), None);
    }

    /// The same buttons would otherwise stand for another sensor.
    #[test]
    fn every_change_of_the_open_cards_is_another_question() {
        let mut view = measuring([freezer(3, Watched::Well)]);
        let mut keys = vec![view.question_key()];
        assert_eq!(keys, [None], "nothing to answer");
        assert!(!view.asks_by_itself());

        view.event(AutomationEvent::Sensor(sensor(2, "temperature", 21_000)));
        keys.push(view.question_key());
        assert!(view.asks_by_itself(), "nobody here wanted a new sensor");
        // It comes before the other one.
        let first = sensor(1, "temperature", 21_000);
        view.event(AutomationEvent::Sensor(first.clone()));
        keys.push(view.question_key());
        // One without a question gets above both.
        let since = Duration::ZERO;
        view.event(AutomationEvent::Sensor(freezer(
            3,
            Watched::Alert { since },
        )));
        keys.push(view.question_key());
        view.act(Action::AskToForget(true));
        keys.push(view.question_key());
        view.act(Action::AskToForget(false));
        view.event(AutomationEvent::SensorGone(first.id));
        keys.push(view.question_key());
        assert!(keys[1..].iter().all(Option::is_some), "{keys:?}");
        let different: BTreeSet<_> = keys.iter().collect();
        assert_eq!(different.len(), keys.len(), "{keys:?}");
    }

    #[test]
    fn a_person_who_changes_an_answer_is_asked_too() {
        let mut view = measuring([freezer(1, Watched::Well), freezer(2, Watched::Well)]);
        let is_change = |one: &Action| matches!(one, Action::Change(_));
        let changes = actions(&mut view).into_iter().filter(is_change);
        let mut keys = BTreeSet::from([None]);
        for change in changes.collect::<Vec<_>>() {
            view.act(change);
            assert!(keys.insert(view.question_key()));
            assert!(!view.asks_by_itself(), "the person wanted it");
            view.act(change);
            assert_eq!(view.question_key(), None);
        }
        assert_eq!(keys.len(), 3);
    }

    #[test]
    fn what_a_sensor_measures_is_no_other_question() {
        let mut view = measuring([sensor(1, "temperature", 21_000)]);
        let key = view.question_key();
        view.event(AutomationEvent::Sensor(sensor(1, "temperature", 5_000)));
        view.tick(Duration::from_secs(20_000));
        assert_eq!(view.question_key(), key);
        view.event(AutomationEvent::Sensor(Sensor {
            what_for: Some(Use::Room),
            ..sensor(1, "temperature", 5_000)
        }));
        assert_eq!(view.question_key(), None);
    }

    #[test]
    fn what_nobody_sees_asks_nothing() {
        let mut view = measuring([sensor(1, "temperature", 21_000)]);
        view.act(Action::Net(Step::ToNet));
        assert_eq!(view.question_key(), None);
        assert!(!view.asks_by_itself());
    }
}
