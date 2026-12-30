//! Who has seen or operated this computer from another one, for whoever comes back to
//! it. See docs/adr/0073-operate-another-evolos.md

use alloc::{format, string::String, vec::Vec};
use core::mem::{replace, take};
use evolos_device::PublicKey;
use evolos_elements::{
    flow::{At, Flow},
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{DevicesRequest, MOST_VISITS, RemoteSession, Visit, What};
use evolos_setup::clock::{Clock, Moment};

use crate::{Action, Devices, state::Question, words::span};

type Scene<'a> = AnyScene<'a, Action>;

/// So many are in the unit itself.
const FIRST: usize = 3;

#[derive(Default)]
pub(crate) struct Visits {
    /// The newest one comes first.
    known: Vec<Visit>,
    /// What came since the last question for them, until all are there.
    coming: Vec<Visit>,
    was_asked: bool,
    /// Somebody sees this screen now.
    goes_on: bool,
    /// The one that also uses mouse and keyboard here, by its name in the unit.
    operator: Option<String>,
}

impl Devices {
    /// Asks for them each time a person opens the unit.
    pub(crate) fn read_visits(&mut self, is_shown: bool) {
        let is_open = matches!(self.question, Some(Question::Unit | Question::Visits));
        // Whoever cannot say what the others may do here knows no visits either.
        let wants = is_open && is_shown && self.knows_access();
        if !replace(&mut self.visits.was_asked, wants) && wants {
            self.visits.coming.clear();
            self.effects.push(DevicesRequest::ReadVisits);
        }
    }

    pub(crate) fn show_visits(&mut self, visits: Vec<Visit>, last: bool) {
        let Visits { known, coming, .. } = &mut self.visits;
        coming.extend(visits);
        coming.truncate(MOST_VISITS);
        if last {
            *known = take(coming);
        }
    }

    /// Another visit has begun, or it is over.
    pub(crate) fn show_session(&mut self, session: &RemoteSession) {
        self.visits.goes_on = session.end.is_none();
        let operates = self.visits.goes_on && session.what == What::Operate;
        self.visits.operator = operates.then(|| session.with.clone());
        self.visits.was_asked = false;
    }

    /// Somebody operates this computer from another one of the unit.
    pub(crate) fn is_operated(&self) -> bool {
        self.visits.operator.is_some()
    }

    /// Whether they sit at that one.
    pub(crate) fn is_operated_from(&self, key: PublicKey) -> bool {
        let one = self.manager(|one| one.key == key);
        let name = self.visits.operator.as_deref();
        name.is_some_and(|name| one.is_some_and(|one| !one.is_me && one.name == name))
    }

    pub(crate) fn forget_visits(&mut self) {
        self.visits = Visits::default();
        if self.question == Some(Question::Visits) {
            self.close_dialog();
        }
    }

    /// The newest ones in the unit. Nothing if there are none.
    pub(crate) fn draw_newest_visits(&self, scene: &mut Scene, at: At) -> i32 {
        let known = &self.visits.known;
        if known.is_empty() {
            return 0;
        }
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, "Who was here"));
        flow.near(|at| self.draw_some_visits(scene, at, FIRST));
        if known.len() > FIRST {
            flow.add(|at| {
                let all = Button::new(Some(Action::AllVisits), "Show all visits", Look::Outlined);
                scene.buttons(at, &[all])
            });
        }
        flow.height()
    }

    pub(crate) fn draw_visits(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        scene.dialog("Who was here", &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let text = "From these computers of the unit, somebody has seen or operated this one.";
            flow.add(|at| scene.body(at, text));
            flow.add(|at| self.draw_some_visits(scene, at, MOST_VISITS));
            flow.add(|at| {
                let back = Button::new(Some(Action::AskUnit), "Back", Look::Outlined);
                scene.buttons(at, &[back])
            });
            flow.height()
        });
        self.dialog = scroll;
    }

    fn draw_some_visits(&self, scene: &mut Scene, at: At, most: usize) -> i32 {
        let mut flow = Flow::new(at);
        for (place, visit) in self.visits.known.iter().take(most).enumerate() {
            let goes_on = place == 0 && self.visits.goes_on && visit.seconds.is_none();
            let who = match visit.name.as_str() {
                "" => "The EvolOS that started the unit",
                name => name,
            };
            let when = visit.began.map(|began| when(&self.clock, began));
            let text = format!("{} {}", when.unwrap_or_default(), what(visit, goes_on));
            flow.add(|at| scene.body(at, who));
            flow.near(|at| scene.note(at, text.trim_start()));
        }
        flow.height()
    }
}

fn when(clock: &Clock, began: u64) -> String {
    match clock.moment(began) {
        Moment::Today(time) => format!("Today at {time}."),
        Moment::Yesterday(time) => format!("Yesterday at {time}."),
        Moment::On(date, time) => format!("On {date} at {time}."),
    }
}

fn what(visit: &Visit, goes_on: bool) -> String {
    let time = visit.seconds.map(|seconds| span(seconds.into()));
    match (visit.what, time) {
        (What::See, Some(time)) => format!("Saw this screen for {time}."),
        (What::Operate, Some(time)) => format!("Operated this computer for {time}."),
        (What::See, None) if goes_on => "Sees this screen now.".into(),
        (What::Operate, None) if goes_on => "Operates this computer now.".into(),
        (What::See, None) => "Saw this screen. Nobody knows for how long.".into(),
        (What::Operate, None) => "Operated this computer. Nobody knows for how long.".into(),
    }
}
