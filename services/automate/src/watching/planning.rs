//! What a person says about nets, plans and views. It waits in the same queue as all the rest, and
//! all of it together has to have room.

use evolos_protocol::{Net, Plan, RoomView};

use super::Watching;
use crate::{
    answers::Said,
    memory::{Saved, has_room},
};

impl Watching {
    /// All that a person said and that counts now, apart from the time zone.
    pub fn known_said(&self) -> Saved {
        Saved {
            purposes: self.known(),
            groups: self.groups.known(),
            last_group: self.groups.last(),
            planned: self.nets.known(),
            ..Saved::default()
        }
    }

    /// With every answer that is not saved yet, because it asks for that.
    pub fn all_said(&self) -> Saved {
        let mut all = self.known_said();
        self.answers.all().for_each(|said| said.change(&mut all));
        all
    }

    /// Something else counts now than when a person said what still waits, so that may not
    /// fit any more. If it came with another state, `last` has the last numbers in that one.
    pub fn check_waiting(&mut self, last: &Saved) {
        let refused = self.answers.check(self.known_said(), last);
        refused.iter().for_each(|asked| self.not_saved(*asked));
    }

    /// Whether it can be saved together with all the rest.
    fn has_room_for(&self, said: &Said) -> bool {
        let before = self.all_said();
        let mut after = before.clone();
        said.change(&mut after);
        has_room(&before, &after)
    }

    /// False if it cannot be. Then the answer is on its way already, as for all of these.
    pub fn save_net(&mut self, asked: u32, number: Option<u32>, net: Net) -> bool {
        let good = if self.answers.is_full() {
            None
        } else {
            let all = self.all_said().planned;
            self.nets.check(number, net, &all)
        };
        let said = good.map(|(given, net)| Said::Net {
            number: given,
            net: Some(net),
            is_new: number.is_none(),
        });
        self.say(asked, said)
    }

    pub fn remove_net(&mut self, asked: u32, number: u32) -> bool {
        let nets = self.all_said().planned.nets;
        let is_possible = nets.contains_key(&number) && nets.len() > 1;
        let said = is_possible.then_some(Said::Net {
            number,
            net: None,
            is_new: false,
        });
        self.say(asked, said)
    }

    /// `allows` says whether its things are there, with the plan that it changes and all that
    /// is said until now.
    pub fn save_plan(
        &mut self,
        asked: u32,
        number: Option<u32>,
        plan: Plan,
        allows: impl Fn(&Watching, &Plan, Option<&Plan>, &Saved) -> bool,
    ) -> bool {
        let all = self.all_said();
        let old = number.and_then(|number| all.planned.plans.get(&number));
        // One that somebody removed does not come back.
        let is_there = number.is_none() || old.is_some();
        let is_possible = !self.answers.is_full() && is_there && allows(self, &plan, old, &all);
        let given = is_possible.then(|| self.nets.number_for_plan(number));
        let said = given.flatten().map(|given| Said::Plan {
            number: given,
            plan: Some(plan),
            is_new: number.is_none(),
        });
        self.say(asked, said)
    }

    pub fn remove_plan(&mut self, asked: u32, number: u32) -> bool {
        let is_there = self.all_said().planned.plans.contains_key(&number);
        let said = is_there.then_some(Said::Plan {
            number,
            plan: None,
            is_new: false,
        });
        self.say(asked, said)
    }

    pub fn save_view(&mut self, asked: u32, number: Option<u32>, view: RoomView) -> bool {
        let all = self.all_said().planned;
        // One that somebody removed does not come back.
        let is_there = number.is_none_or(|number| all.views.contains_key(&number));
        let is_possible = is_there && view.is_good() && all.nets.contains_key(&view.net);
        let given = (is_possible && !self.answers.is_full())
            .then(|| self.nets.number_for_view(number))
            .flatten();
        let said = given.map(|given| Said::View {
            number: given,
            view: Some(view),
            is_new: number.is_none(),
        });
        self.say(asked, said)
    }

    pub fn remove_view(&mut self, asked: u32, number: u32) -> bool {
        let is_there = self.all_said().planned.views.contains_key(&number);
        let said = is_there.then_some(Said::View {
            number,
            view: None,
            is_new: false,
        });
        self.say(asked, said)
    }

    fn say(&mut self, asked: u32, said: Option<Said>) -> bool {
        let said = said.filter(|_| !self.answers.is_full());
        // As many as there can be, whatever else is said.
        let said = said.filter(|said| {
            let mut all = self.all_said();
            said.change(&mut all);
            all.planned.has_room()
        });
        match said {
            Some(said) => self.add(asked, said),
            None => {
                self.not_saved(asked);
                false
            }
        }
    }

    /// False if there is no room for it.
    pub(super) fn add(&mut self, asked: u32, said: Said) -> bool {
        let has_room = self.has_room_for(&said);
        match has_room {
            true => self.answers.add(asked, said),
            false => self.not_saved(asked),
        }
        has_room
    }
}
