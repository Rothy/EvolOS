//! What a device measures that a person has just plugged in, for the card that waits for
//! its first value.

use alloc::string::String;
use evolos_protocol::{ThingId, Watched};

use crate::{Automation, cards::value, net::Step, state::Action, words::plain};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum First {
    /// The view asks what this value is for.
    Asked(ThingId),
    /// It measures this, and nobody has to say anything about it.
    Measured(String),
}

impl Automation {
    /// The first value of the device with this name, `None` as long as there is none.
    /// One with a question comes before all others.
    pub fn first_of(&self, device: &str) -> Option<First> {
        let device: String = plain(device).collect();
        let all = self.sensors.all().filter(|(_, sensor)| {
            let is_there = sensor.watched != Watched::Gone && sensor.thousandths.is_some();
            is_there && sensor.from == device
        });
        let mut first = None;
        for (number, sensor) in all {
            if sensor.is_asked && self.is_question_open(number, sensor) {
                return Some(First::Asked(sensor.id.clone()));
            }
            first.get_or_insert_with(|| value(sensor));
        }
        first.map(First::Measured)
    }

    /// The card of this device comes first until a person has answered, or has closed the
    /// view.
    pub fn show_first(&mut self, thing: &ThingId) {
        self.act(Action::Close);
        self.clear_search();
        // The question is on the page beside the net.
        self.act(Action::Net(Step::Things));
        self.sensors.show_first(thing.owner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::cards::{actions, freezer, measuring, sensor};
    use evolos_protocol::{AutomationEvent, Sensor, Use};

    #[test]
    fn a_value_with_a_question_comes_before_the_others() {
        let mut view = measuring([sensor(2, "humidity", 48_000)]);
        assert_eq!(view.first_of("Board 1"), None);
        let humidity = Some(First::Measured("48 %".into()));
        assert_eq!(view.first_of("Board 2"), humidity);
        let asked = sensor(2, "temperature", 21_000);
        view.event(AutomationEvent::Sensor(asked.clone()));
        assert_eq!(view.first_of("Board 2"), Some(First::Asked(asked.id)));
        // Once a person has said what it is for, it is a value like the others.
        let mut view = measuring([freezer(2, Watched::Well)]);
        let cold = Some(First::Measured("-18 °C".into()));
        assert_eq!(view.first_of("Board 2"), cold);
        view.event(AutomationEvent::Sensor(freezer(2, Watched::Gone)));
        assert_eq!(view.first_of("Board 2"), None, "from a device that is gone");
    }

    #[test]
    fn without_a_value_there_is_nothing_yet() {
        let view = measuring([Sensor {
            thousandths: None,
            ..sensor(2, "temperature", 0)
        }]);
        assert_eq!(view.first_of("Board 2"), None);
    }

    #[test]
    fn its_question_is_at_the_top_until_it_has_an_answer() {
        let mut view = measuring([1, 2, 3].map(|owner| sensor(owner, "temperature", 21_000)));
        let first = |view: &mut Automation| match actions(view)[0] {
            Action::Choose(number, _) => view.sensors.get(number).unwrap().from.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(first(&mut view), "Board 1");
        let newest = sensor(3, "temperature", 21_000).id;
        view.show_first(&newest);
        assert_eq!(first(&mut view), "Board 3");
        view.event(AutomationEvent::Sensor(Sensor {
            what_for: Some(Use::Room),
            ..sensor(3, "temperature", 21_000)
        }));
        assert_eq!(first(&mut view), "Board 1");
        view.show_first(&sensor(2, "temperature", 0).id);
        assert_eq!(first(&mut view), "Board 2");
        view.act(Action::Close);
        assert!(view.shows_net());
        view.act(Action::Net(Step::Things));
        assert_eq!(first(&mut view), "Board 1");
    }
}
