//! Several nets: the page of one, and what comes from the cell.

use super::*;
use crate::{
    net::devices::EditStep,
    nets::{About, Nets},
};
use evolos_protocol::{Joins, MAX_DEVICES, MAX_NETS, MAX_PLANS, Parts};

fn edit(view: &mut Automation, step: EditStep) {
    act(view, Step::Edit(step));
}

fn with_devices() -> Automation {
    let mut view = home();
    for (owner, name, tags) in [
        (1, "Kitchen board", &["Room: Kitchen"][..]),
        (2, "Garden board", &["Room: Garden", "outside"]),
        (3, "Hall board", &[]),
        (9, "Spare board", &["Outside"]),
    ] {
        view.event(AutomationEvent::NetDevice(device(owner, name, tags)));
    }
    view
}

fn garden() -> Net {
    Net {
        name: "Garden".into(),
        joins: Joins::Tagged(vec![Tag::read("outside").unwrap()]),
        ..Net::default()
    }
}

/// The only net that is on its way to be saved.
fn sent_net(view: &mut Automation) -> (u32, Option<u32>, Net) {
    let mut parts = Parts::default();
    let mut found = None;
    for effect in view.take_effects() {
        let AutomationRequest::SaveNet {
            id,
            number,
            data,
            last,
        } = effect
        else {
            panic!("{effect:?}");
        };
        let net = parts.add::<Net>(&data, last);
        found = net.map(|net| (id, number, net.unwrap()));
    }
    found.expect("a net")
}

fn tag(view: &Automation, text: &str) -> EditStep {
    let _ = view;
    EditStep::Tag(evolos_setup::key_of(&text.to_lowercase()))
}

#[test]
fn an_empty_net_says_that_there_is_nothing_in_it() {
    const NOTHING: &str = "Nothing in this net can be switched or measured yet.";
    let mut view = empty_home();
    learn_net(&mut view, 2, &garden());
    assert!(!says(&mut view, NOTHING), "the first net has all things");
    act(&mut view, Step::Net(2));
    assert!(says(&mut view, NOTHING));
    assert!(!says(&mut view, "select a room"), "there is none");
    let tag = |tags| AutomationEvent::NetDevice(device(1, "Board 1", tags));
    view.event(tag(&["Outside"]));
    assert!(!says(&mut view, NOTHING));
    assert!(says(&mut view, "select a room"));
}

#[test]
fn a_person_makes_a_net_with_a_tag() {
    let mut view = with_devices();
    act(&mut view, Step::NewNet);
    assert!(says(&mut view, "New net") && says(&mut view, "Spare board"));
    edit(&mut view, EditStep::Tagged);
    assert!(says(&mut view, "Choose a tag, or something else."));
    edit(&mut view, EditStep::Save);
    assert_eq!(view.take_effects(), []);
    let outside = tag(&view, "outside");
    edit(&mut view, outside);
    assert!(says(
        &mut view,
        "A device that you connect later comes in by itself, too."
    ));
    assert!(says(&mut view, "Comes in by itself"));
    edit(&mut view, EditStep::Device([3; 16]));
    edit(&mut view, EditStep::Device([9; 16]));
    assert!(says(&mut view, "You put it in") && says(&mut view, "You left it out"));
    edit(&mut view, EditStep::Save);
    let (id, number, net) = sent_net(&mut view);
    assert_eq!(
        (number, net.name.as_str()),
        (None, "outside"),
        "the name of the tag"
    );
    assert_eq!(
        (&net.with[..], &net.without[..]),
        (&[[3; 16]][..], &[[9; 16]][..])
    );
    assert!(net.is_good());
    learn_net(&mut view, 5, &net);
    view.event(AutomationEvent::Chosen { id });
    assert_eq!(view.nets.open().unwrap().0, 5, "it is shown at once");
    assert_eq!(view.net.page, Page::Net);
    assert!(says(&mut view, "Garden") && !says(&mut view, "Kitchen"));
}

/// One that has no room there lies on what is below.
#[test]
fn the_ways_to_the_other_pages_are_in_one_line() {
    let mut view = with_devices();
    view.view(&mut Fonts::new(), (1920, 1080));
    let top = |step: Step| {
        let hit = view.hits.iter().find(|hit| hit.1 == Action::Net(step));
        hit.expect("the button").0.y
    };
    assert_eq!(top(Step::Now), top(Step::Things));
    assert_eq!(top(Step::Now), top(Step::Devices));
}

#[test]
fn the_same_page_changes_and_removes_a_net() {
    let mut view = with_devices();
    act(&mut view, Step::Devices);
    assert!(says(&mut view, "Devices in this net"));
    assert!(!says(&mut view, "Remove net"), "the last one stays");
    edit(&mut view, EditStep::Cancel);
    learn_net(&mut view, 2, &garden());
    let mut plan = evening();
    plan.net = 2;
    learn(&mut view, 50, &plan);
    act(&mut view, Step::Net(2));
    act(&mut view, Step::Devices);
    view.focus = Some(Action::Net(Step::Edit(EditStep::Name)));
    write(&mut view, " two");
    edit(&mut view, EditStep::Save);
    let (id, number, net) = sent_net(&mut view);
    assert_eq!((number, net.name.as_str()), (Some(2), "Garden two"));
    view.event(AutomationEvent::NotChosen { id });
    assert!(says(&mut view, "EvolOS could not save the net."));
    edit(&mut view, EditStep::Remove);
    assert_eq!(view.take_effects(), [], "it asks first");
    edit(&mut view, EditStep::AskToRemove(true));
    assert!(says(&mut view, "Remove the net \"Garden\"?"));
    assert!(says(&mut view, "Its automation goes with it."));
    edit(&mut view, EditStep::Remove);
    let effects = view.take_effects();
    let [AutomationRequest::RemoveNet { id, number: 2 }] = effects[..] else {
        panic!("{effects:?}");
    };
    view.event(AutomationEvent::NetGone(2));
    view.event(AutomationEvent::Chosen { id });
    assert_eq!(view.nets.open().unwrap().0, 1);
    assert!(view.nets.plan(50).is_none() && !view.is_waiting());
    assert_eq!(view.net.page, Page::Net);
}

#[test]
fn a_net_says_if_somebody_else_changes_it() {
    let mut view = with_devices();
    learn_net(&mut view, 2, &garden());
    act(&mut view, Step::Net(2));
    act(&mut view, Step::Devices);
    let renamed = Net {
        name: "Outside".into(),
        ..garden()
    };
    learn_net(&mut view, 2, &renamed);
    assert!(
        !says(&mut view, "Somebody else"),
        "nothing was done with it yet"
    );
    edit(&mut view, EditStep::Device([3; 16]));
    learn_net(&mut view, 2, &garden());
    assert!(says(&mut view, "Somebody else has just changed this net."));
    view.event(AutomationEvent::NetGone(2));
    assert!(says(&mut view, "Somebody else has just removed this net."));
    edit(&mut view, EditStep::Save);
    assert_eq!(sent_net(&mut view).1, None, "a new one");
}

#[test]
fn the_nets_are_tabs() {
    let mut view = with_devices();
    assert!(
        !stops(&mut view)
            .iter()
            .any(|step| matches!(step, Step::Net(_)))
    );
    learn_net(&mut view, 2, &garden());
    assert!(stops(&mut view).contains(&Step::Net(2)));
    act(&mut view, Step::Net(2));
    assert!(!says(&mut view, "Hall") && says(&mut view, "Garden"));
    act(&mut view, Step::Net(77));
    assert_eq!(view.nets.open().unwrap().0, 2);
    // It stays over a restart of the cell.
    view.connected();
    learn_net(&mut view, 1, &Net::default());
    learn_net(&mut view, 2, &garden());
    assert_eq!(view.nets.open().unwrap().0, 2);
}

#[test]
fn nonsense_from_the_cell_is_ignored() {
    let mut nets = Nets::default();
    assert_eq!(nets.learn(&[1, 2, 3], true), None);
    assert!(nets.has_ignored);
    let put = |nets: &mut Nets, number: u32, net: &Net| {
        for (data, last) in in_parts(&(number, net)) {
            nets.learn(&data, last);
        }
    };
    let mut nets = Nets::default();
    put(&mut nets, 1, &Net::default());
    let known = |number, plan| KnownPlan {
        number,
        plan,
        state: PlanState::Ready,
        last: None,
    };
    assert!(nets.learn_plan(known(1, evening())));
    let mut other = evening();
    other.net = 9;
    assert!(!nets.learn_plan(known(2, other)), "no such net");
    let senseless = plan(at(5000), lamp().id, PlanDoes::TurnsOn);
    assert!(!nets.learn_plan(known(1, senseless)));
    assert!(nets.plan(1).is_none(), "the old one would be wrong now");
    let nameless = Net {
        name: String::new(),
        ..Net::default()
    };
    put(&mut nets, 1, &nameless);
    assert_eq!(nets.len(), 0);

    let mut nets = Nets::default();
    for number in 0..100 {
        put(&mut nets, number, &Net::default());
    }
    assert_eq!(nets.len(), MAX_NETS);
    for number in 0..1000 {
        let mut plan = evening();
        plan.net = 0;
        nets.learn_plan(known(number, plan));
    }
    assert!(nets.is_full());
    assert_eq!(nets.plans_of(0).count(), MAX_PLANS);
    for number in 0..MAX_DEVICES + 100 {
        let mut one = device(0, "Board\n\u{202e}", &[]);
        one.owner[..8].copy_from_slice(&(number as u64).to_le_bytes());
        nets.learn_device(one);
    }
    assert_eq!(nets.devices().count(), MAX_DEVICES);
    assert!(
        nets.devices()
            .all(|one| !one.name.contains(char::is_control))
    );
}

#[test]
fn an_answer_belongs_to_one_change() {
    let mut nets = Nets::default();
    nets.begin(5, About::Draft, NOW);
    assert_eq!(nets.answered(6, true), None);
    assert!(nets.is_saving(About::Draft));
    assert_eq!(nets.answered(5, false), Some(About::Draft));
    assert!(nets.is_not_saved(About::Draft) && !nets.is_waiting());
    nets.begin(7, About::Runs(3), NOW);
    assert!(
        !nets.is_not_saved(About::Draft),
        "the person does something else"
    );
    nets.clear();
    assert!(nets.is_not_saved(About::Runs(3)), "the answer is lost");
}

/// More nets than there can be are not even offered.
#[test]
fn there_is_a_most_of_everything() {
    let mut view = home();
    for number in 2..=MAX_NETS as u32 {
        learn_net(&mut view, number, &garden());
    }
    act(&mut view, Step::Net(1));
    assert!(!stops(&mut view).contains(&Step::NewNet));
    act(&mut view, Step::NewNet);
    assert_eq!(view.net.page, Page::Net);
    for number in 0..MAX_PLANS as u32 {
        learn(&mut view, 100 + number, &evening());
    }
    act(&mut view, Step::New);
    assert!(view.net.draft.is_none());
    assert!(says(&mut view, "There are 200 automations"));
}
