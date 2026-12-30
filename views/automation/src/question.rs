//! Tells whether the view asks something, for an answer from another computer.
//! See docs/adr/0073-operate-another-evolos.md

use alloc::vec::Vec;
use evolos_setup::key_of;

use crate::Automation;

impl Automation {
    /// Which questions are open: whether to forget everything, and what the sensors are
    /// for. It is another number as soon as one comes, goes or moves to another card.
    pub fn question_key(&self) -> Option<u64> {
        if self.is_net_shown() {
            return None;
        }
        let cards = self.open_cards();
        let is_any = self.is_asked_to_forget || !cards.is_empty();
        is_any.then(|| key_of(&(self.is_asked_to_forget, cards)))
    }

    /// Whether one of them came by itself, and not because of what the person did.
    pub fn asks_by_itself(&self) -> bool {
        let is_new = |number: u32| {
            let sensor = self.sensors.get(number);
            sensor.is_some_and(|sensor| sensor.what_for.is_none())
        };
        !self.is_net_shown() && self.open_cards().iter().any(|card| is_new(card.1))
    }

    /// The cards with a question: their place among all cards, the number of the sensor,
    /// and whether a person wants to change the answer, which gives more buttons.
    fn open_cards(&self) -> Vec<(usize, u32, bool)> {
        let groups = self.shown_groups();
        let cards = groups.iter().enumerate().filter_map(|(place, group)| {
            let (number, sensor) = group.main?;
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
        view.act(Action::Net(Step::Open));
        assert_eq!(view.question_key(), None);
        assert!(!view.asks_by_itself());
    }
}
