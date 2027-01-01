//! The net from the outside: what a person sees and does, and what goes to the cell.

mod drafting;
mod keyboard;
mod kiosk;
mod nets;
mod now;
mod proposing;
mod shown;
mod sights;
mod telling;
mod telling_you;

use std::time::Duration;

use evolos_elements::font::Fonts;
use evolos_protocol::{
    AutomationEvent, AutomationRequest, DevicesState, EVERY_DAY, Harm, KnownPlan, LastRun, Member,
    Net, NetDevice, Plan, PlanDoes, PlanStart, PlanState, Tag, Target, Thing, ThingId, Watched,
    in_parts, keys,
};

use super::{
    draft::{Dial, DraftStep},
    kind::Kind,
    model::{Key, Source},
    sentence::Part,
    state::{Page, Step},
};
use crate::{
    Action, Automation,
    tests::{
        SIZE,
        cards::sensor,
        groups::{group, output, tell, window},
        press, says, texts,
    },
};

const NOW: Duration = Duration::from_secs(20_000);

fn act(view: &mut Automation, step: Step) {
    view.act(Action::Net(step));
    view.view(&mut Fonts::new(), SIZE);
}

fn draft(view: &mut Automation, step: DraftStep) {
    act(view, Step::Draft(step));
}

fn learn_net(view: &mut Automation, number: u32, net: &Net) {
    for (data, last) in in_parts(&(number, net)) {
        view.event(AutomationEvent::Net { data, last });
    }
}

fn button() -> Thing {
    let mut button = window(3, "Hall", Some(false));
    button.id.name = "button".into();
    button
}

fn lamp() -> Thing {
    output(1, "lamp", "Kitchen", Some(false))
}

fn lights() -> Thing {
    output(2, "lights", "Garden", Some(true))
}

fn boiler() -> Thing {
    Thing {
        harm: Harm::Possible,
        ..output(5, "boiler", "Cellar", Some(false))
    }
}

/// Things and one net, but no automation yet.
fn empty_home() -> Automation {
    let mut view = Automation::default();
    view.tick(NOW);
    view.connected();
    view.event(AutomationEvent::Devices(DevicesState::Active));
    learn_net(&mut view, 1, &Net::default());
    for one in [
        lamp(),
        lights(),
        button(),
        window(4, "Kitchen", Some(true)),
        boiler(),
    ] {
        view.event(AutomationEvent::Thing(one));
    }
    let mut warm = sensor(6, "temperature", 21_000);
    warm.what_for = Some(evolos_protocol::Use::Room);
    warm.room = Some("Office".into());
    view.event(AutomationEvent::Sensor(warm));
    let both = [lamp().id, lights().id].map(Member::Thing);
    tell(
        &mut view,
        7,
        &group("All lights", both, None),
        Watched::Well,
    );
    view.take_effects();
    view
}

fn at(minute: u16) -> PlanStart {
    PlanStart::At {
        minute,
        days: EVERY_DAY,
    }
}

fn plan(start: PlanStart, target: ThingId, does: PlanDoes) -> Plan {
    Plan {
        net: 1,
        start,
        between: None,
        target: Target::Output(target),
        does,
        runs: true,
    }
}

fn learn(view: &mut Automation, number: u32, plan: &Plan) {
    learn_with(view, number, plan, PlanState::Ready, None);
}

fn learn_with(
    view: &mut Automation,
    number: u32,
    plan: &Plan,
    state: PlanState,
    last: Option<LastRun>,
) {
    view.event(AutomationEvent::Plan(KnownPlan {
        number,
        plan: plan.clone(),
        state,
        last,
    }));
}

fn evening() -> Plan {
    plan(at(22 * 60), lights().id, PlanDoes::TurnsOff)
}

/// The lights go off in the evening, and the button turns the lamp.
fn home() -> Automation {
    let mut view = empty_home();
    learn(&mut view, 1, &evening());
    let pressed = PlanStart::Contact {
        thing: button().id,
        on: true,
    };
    learn(&mut view, 2, &plan(pressed, lamp().id, PlanDoes::Turns));
    view.view(&mut Fonts::new(), SIZE);
    view
}

fn node(view: &mut Automation, key: &Key) {
    act(view, Step::Node(key.id()));
}

fn stops(view: &mut Automation) -> Vec<Step> {
    view.view(&mut Fonts::new(), SIZE);
    let stops = view.stops.iter().filter_map(|stop| match stop.action {
        Action::Net(step) => Some(step),
        _ => None,
    });
    stops.collect()
}

/// The only plan that is on its way to be saved.
fn sent(view: &mut Automation) -> (u32, Option<u32>, Plan) {
    match &view.take_effects()[..] {
        [AutomationRequest::SavePlan { id, number, plan }] => (*id, *number, plan.clone()),
        other => panic!("{other:?}"),
    }
}

fn number(view: &Automation, id: &ThingId) -> u32 {
    view.things.number_of(id).unwrap()
}

fn write(view: &mut Automation, text: &str) {
    for letter in text.chars() {
        view.write(&mut Fonts::new(), letter);
    }
    view.view(&mut Fonts::new(), SIZE);
}

fn device(owner: u8, name: &str, tags: &[&str]) -> NetDevice {
    NetDevice {
        owner: [owner; 16],
        name: name.into(),
        tags: tags.iter().map(|tag| Tag::read(tag).unwrap()).collect(),
    }
}
