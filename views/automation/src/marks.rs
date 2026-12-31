//! What a click or Enter would do here, and with what, for somebody who operates this
//! computer from another one. See docs/adr/0073-operate-another-evolos.md

use evolos_elements::paint::Rect;
use evolos_protocol::Member;
use evolos_setup::{Marked, key_of};

use crate::{Action, Automation, GroupStep, Pick};

impl Marked for Automation {
    type Action = Action;

    fn hits(&self) -> &[(Rect, Action)] {
        &self.hits
    }

    fn focus(&self) -> Option<Action> {
        self.focus
    }

    /// The questions here are cards between others, so a new one says nothing about the
    /// buttons of the next card.
    fn about(&self, action: Action) -> u64 {
        match action {
            Action::Switch(number, _) => key_of(&self.things.id_of(number)),
            Action::Choose(number, _)
            | Action::End(number)
            | Action::Quiet(number, _)
            | Action::Change(number)
            | Action::Prove(number) => {
                let use_of = self.sensors.get(number).map(|sensor| sensor.what_for);
                key_of(&(number, use_of, self.sensors.is_changing(number)))
            }
            Action::SwitchGroup(number, _) => self.about_group(number),
            Action::Group(step) => self.about_step(step),
            Action::Net(step) => self.about_net_step(step),
            Action::Close
            | Action::Search
            | Action::ShowDevices
            | Action::ShowCells
            | Action::RunHere
            | Action::AskToForget(_)
            | Action::Forget => 0,
        }
    }

    fn is_space_a_letter(&self) -> bool {
        if self.is_net_shown() {
            return self.is_writing();
        }
        let writes = Some(Action::Group(GroupStep::Name));
        self.focus == writes || matches!(self.focus, None | Some(Action::Search))
    }
}

impl Automation {
    /// The same number can have other things in it, if somebody changed the group.
    fn about_group(&self, number: u32) -> u64 {
        let group = self.groups.get(number).map(|known| &known.group);
        key_of(&group.map(|group| (&group.name, &group.members)))
    }

    fn about_step(&self, step: GroupStep) -> u64 {
        let choice = self.groups.choice.as_ref();
        let chosen = choice.map(|choice| (choice.is_aside, choice.number()));
        match step {
            GroupStep::New
            | GroupStep::GoOn
            | GroupStep::Name
            | GroupStep::When(_)
            | GroupStep::Cancel => key_of(&chosen),
            GroupStep::Pick(pick) => key_of(&(chosen, self.about_pick(pick))),
            // What the person did themselves is no surprise. What others did is one.
            GroupStep::Save | GroupStep::AskToRemove(_) | GroupStep::Remove => {
                let before = choice.map(|choice| (&choice.before, choice.moves));
                key_of(&(chosen, before))
            }
            GroupStep::Change(number) | GroupStep::Tell(number, _) => self.about_group(number),
            // These two turn something, so the same click would do the opposite.
            GroupStep::Show(number) => {
                let is_open = self.groups.open == Some(number);
                key_of(&(self.about_group(number), is_open))
            }
            GroupStep::Turn(number, contact) => {
                let id = self.things.id_of(contact);
                let known = self.groups.get(number);
                let is_turned = known
                    .zip(id)
                    .is_some_and(|(known, id)| known.group.turned.contains(id));
                key_of(&(self.about_group(number), id, is_turned))
            }
        }
    }

    /// What would be selected, and whether it is already.
    fn about_pick(&self, pick: Pick) -> u64 {
        let choice = self.groups.choice.as_ref();
        let member = match pick {
            Pick::Thing(number) => self.things.id_of(number).cloned().map(Member::Thing),
            Pick::Value(number) => self.sensors.id_of(number).cloned().map(Member::Thing),
            Pick::Device(owner) => Some(Member::Device(owner)),
            Pick::Missing(place) => choice.and_then(|choice| choice.member_before(place).cloned()),
        };
        let is_picked = choice.zip(member.as_ref()).is_some_and(|(choice, member)| {
            let device = match member {
                Member::Thing(id) => Member::Device(id.owner),
                Member::Device(owner) => Member::Device(*owner),
            };
            choice.picked.contains(member) || choice.picked.contains(&device)
        });
        key_of(&(member, is_picked))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        net::Step,
        tests::{
            SIZE,
            cards::{freezer, measuring, sensor},
            groups::{group, home, members, output, step, tell, window},
        },
    };
    use evolos_elements::font::Fonts;
    use evolos_protocol::{AutomationEvent, Tells, Thing, ThingId, Use, Watched};
    use evolos_setup::Mark;

    fn pick(view: &mut Automation, id: &ThingId) {
        let number = view.things.number_of(id).unwrap();
        step(view, GroupStep::Pick(Pick::Thing(number)));
    }

    /// Two windows and a lamp in group 7.
    fn things() -> [Thing; 3] {
        [
            window(1, "Kitchen", Some(true)),
            window(2, "Bath", Some(true)),
            output(3, "lamp", "Hall", Some(false)),
        ]
    }

    /// Everything that a person can press for a group in the list.
    const IN_THE_LIST: [Action; 5] = [
        Action::SwitchGroup(7, true),
        Action::Group(GroupStep::Change(7)),
        Action::Group(GroupStep::Show(7)),
        Action::Group(GroupStep::Tell(7, Tells::AtOnce)),
        Action::Group(GroupStep::Turn(7, 1)),
    ];

    #[test]
    fn a_group_that_somebody_changed_is_another_one() {
        let things = things();
        let mut view = home(&things, None, Watched::New);
        let first = IN_THE_LIST.map(|action| view.mark(action));
        // How it goes says nothing about what a click does.
        let open = window(1, "Kitchen", Some(false));
        view.event(AutomationEvent::Thing(open));
        let since = core::time::Duration::ZERO;
        let same = group("Windows, Downstairs", members(&things), None);
        tell(&mut view, 7, &same, Watched::Alert { since });
        assert_eq!(IN_THE_LIST.map(|action| view.mark(action)), first);

        let fewer = group("Windows, Downstairs", members(&things[..2]), None);
        let renamed = group("Garden", members(&things), None);
        for other in [fewer, renamed] {
            tell(&mut view, 7, &other, Watched::Well);
            for (action, first) in IN_THE_LIST.into_iter().zip(first) {
                assert!(view.mark(action).is_about_another(first), "{action:?}");
            }
        }
    }

    #[test]
    fn a_second_click_does_not_undo_the_first() {
        let mut view = home(&things(), Some(Tells::AtOnce), Watched::Well);
        let contact = view.things.number_of(&things()[0].id).unwrap();
        let show = GroupStep::Show(7);
        let before = view.mark(Action::Group(show));
        step(&mut view, show);
        assert!(view.mark(Action::Group(show)).is_about_another(before));

        let turn = Action::Group(GroupStep::Turn(7, contact));
        let before = view.mark(turn);
        let mut turned = group("Windows, Downstairs", members(&things()), None);
        turned.turned = vec![things()[0].id.clone()];
        tell(&mut view, 7, &turned, Watched::Well);
        assert!(view.mark(turn).is_about_another(before));

        step(&mut view, GroupStep::New);
        let number = view.things.number_of(&things()[0].id).unwrap();
        let one = Action::Group(GroupStep::Pick(Pick::Thing(number)));
        let device = Action::Group(GroupStep::Pick(Pick::Device([1; 16])));
        let before = [one, device].map(|action| view.mark(action));
        pick(&mut view, &things()[0].id);
        assert!(view.mark(one).is_about_another(before[0]));
        assert_eq!(view.mark(device), before[1], "it is not selected");
        pick(&mut view, &things()[0].id);
        assert_eq!(view.mark(one), before[0]);
        step(&mut view, GroupStep::Pick(Pick::Device([1; 16])));
        assert!(view.mark(one).is_about_another(before[0]), "all of it is");
    }

    /// The buttons are at the same place for each group.
    #[test]
    fn saving_and_removing_are_about_one_group() {
        let things = things();
        let mut view = home(&things, Some(Tells::Never), Watched::Well);
        let other = group("Garden", members(&things[..1]), Some(Tells::Never));
        tell(&mut view, 8, &other, Watched::Well);
        let buttons = [
            GroupStep::Save,
            GroupStep::Cancel,
            GroupStep::Name,
            GroupStep::When(Tells::AtOnce),
            GroupStep::AskToRemove(true),
            GroupStep::Remove,
        ];
        let marks = |view: &Automation| buttons.map(|step| view.mark(Action::Group(step)));
        let mut seen = Vec::new();
        for open in [GroupStep::New, GroupStep::Change(7), GroupStep::Change(8)] {
            step(&mut view, open);
            let now = marks(&view);
            for before in &seen {
                let mut both = now.iter().zip::<&[Mark; 6]>(before);
                assert!(both.all(|(now, before)| now.is_about_another(*before)));
            }
            seen.push(now);
            step(&mut view, GroupStep::Cancel);
        }

        // Somebody else changes it below the button.
        step(&mut view, GroupStep::Change(8));
        let before = marks(&view);
        let other = group("Garden", members(&things), Some(Tells::Never));
        tell(&mut view, 8, &other, Watched::Well);
        view.view(&mut Fonts::new(), SIZE);
        let after = marks(&view);
        for place in [0, 5] {
            assert!(after[place].is_about_another(before[place]));
        }
    }

    #[test]
    fn a_space_is_a_letter_in_the_name_of_a_group() {
        let mut view = home(&things(), None, Watched::New);
        step(&mut view, GroupStep::Change(7));
        for (now, writes) in [(GroupStep::Name, true), (GroupStep::Save, false)] {
            view.focus = Some(Action::Group(now));
            assert_eq!(view.is_space_a_letter(), writes, "{now:?}");
        }
    }

    #[test]
    fn a_card_keeps_its_marks_while_others_come() {
        let mut view = measuring([freezer(3, Watched::Well)]);
        let quiet = Action::Quiet(1, true);
        let first = view.mark(quiet);
        view.event(AutomationEvent::Sensor(sensor(2, "temperature", 21_000)));
        assert_eq!(view.mark(quiet), first);
        view.act(Action::Change(1));
        assert!(view.mark(quiet).is_about_another(first));
        let choose = |number| view.mark(Action::Choose(number, Use::Freezer));
        assert_ne!(choose(1), choose(2));
    }

    /// The net is built again and again, but what stands there keeps its number.
    #[test]
    fn a_place_in_the_net_means_what_stands_there() {
        let mut view = measuring([freezer(3, Watched::Well), freezer(5, Watched::Well)]);
        view.act(Action::Net(Step::ToNet));
        let nodes = |view: &mut Automation| -> Vec<Action> {
            view.view(&mut Fonts::new(), SIZE);
            let all = view.stops.iter().map(|stop| stop.action);
            all.filter(|action| matches!(action, Action::Net(Step::Node(_))))
                .collect()
        };
        let first = nodes(&mut view);
        let marks = |view: &Automation| first.iter().map(|&one| view.mark(one)).collect::<Vec<_>>();
        let before = marks(&view);
        view.event(AutomationEvent::Sensor(freezer(3, Watched::Well)));
        assert_eq!((nodes(&mut view), marks(&view)), (first.clone(), before));
        view.event(AutomationEvent::SensorGone(freezer(3, Watched::Well).id));
        let next = nodes(&mut view);
        assert!(next.len() < first.len() && next.iter().all(|one| first.contains(one)));
    }
}
