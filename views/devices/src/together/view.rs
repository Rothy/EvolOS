//! How it looks on the page of a device, and the dialogs.

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_device::PublicKey;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    icon::Icon,
    list::Entry,
    paint::Rect,
    scene::{Button, Look, Scene as AnyScene},
    style::{AMBER, BESIDE, BODY, EDGE, LIVING, STROKE},
};
use evolos_protocol::{Harm, Introduction, IntroductionInfo, IntroductionState};

use super::{Choice, Side, can_end, chosen_before};
use crate::{
    Action, Devices, Field,
    setup::{Draft, field},
    state::{Device, is_output},
};

type Scene<'a> = AnyScene<'a, Action>;

/// Of the dialog, which has long rows.
const WIDTH: i32 = 560;
/// Least width of the sentences next to the buttons.
const SENTENCE: i32 = 360;
const WIRE: i32 = 46;
const LAMP: i32 = 10;

/// The part on the page of a device.
impl Devices {
    pub(crate) fn draw_together(&self, scene: &mut Scene, at: At, device: &Device) -> i32 {
        let key = device.info.key;
        let can_change = self.can_change();
        let of_page = |side| {
            let all = self.introductions.iter();
            all.filter(move |(_, one)| match side {
                Side::Asks => one.introduction.asks == key,
                Side::Acts => one.introduction.acts == key,
            })
        };
        let all: Vec<_> = of_page(Side::Asks).chain(of_page(Side::Acts)).collect();
        if !can_change && all.is_empty() {
            return 0;
        }
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, "Together with other devices"));
        let name = &device.info.name;
        let text = format!(
            "{name} can use an output of another device directly, also while EvolOS is off. For \
             example, a button here switches a lamp there."
        );
        if can_change {
            flow.near(|at| scene.note(at, &text));
        }
        for (&number, info) in all {
            flow.add(|at| self.draw_use(scene, at, number, info));
        }
        if !can_change {
            return flow.height();
        }
        match self.obstacle(device, Side::Asks, None) {
            Some(obstacle) => flow.add(|at| scene.note(at, &obstacle.advice(name))),
            None => flow.add(|at| {
                let label = "Use something of another device";
                let ask = Button::new(Some(Action::AskUse), label, Look::Outlined);
                scene.buttons(at, &[ask.icon(Icon::Plus)])
            }),
        }
        flow.height()
    }

    fn draw_use(&self, scene: &mut Scene, at: At, number: u32, info: &IntroductionInfo) -> i32 {
        let mut buttons = Vec::new();
        if self.can_change() && can_end(info.state) {
            if info.state == IntroductionState::Lost {
                let again = Some(Action::RepairUse(number));
                buttons.push(Button::new(again, "Set up again", Look::Outlined));
            }
            let end = Some(Action::EndUse(number));
            buttons.push(Button::new(end, "End", Look::Outlined));
        }
        let widths = buttons.iter().map(|one| scene.width_of(one) + BESIDE);
        let width: i32 = widths.sum();
        draw_wire(scene, (at.x, at.y + BODY.1 / 2), info.state);
        let shift = WIRE + BESIDE;
        let at = At::new(at.x + shift, at.y, at.width - shift);
        let texts = [self.sentence(info), self.condition(info)];
        let draw = |scene: &mut Scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.body(at, &texts[0]));
            flow.near(|at| scene.note(at, &texts[1]));
            flow.height()
        };
        if at.width - width >= SENTENCE {
            let height = draw(scene, At::new(at.x, at.y, at.width - width - BESIDE));
            let right = At::new(at.x + at.width - width + BESIDE, at.y, width);
            return height.max(scene.buttons(right, &buttons));
        }
        let mut flow = Flow::new(at);
        flow.add(|at| draw(scene, at));
        flow.near(|at| scene.buttons(at, &buttons));
        flow.height()
    }

    /// Who can use what. A device that was removed hears nothing any more, so
    /// nobody knows whether it goes on.
    fn sentence(&self, info: &IntroductionInfo) -> String {
        let one = &info.introduction;
        let Introduction { name, function, .. } = one;
        let (asks, acts) = match (self.name(one.asks), self.name(one.acts)) {
            (Some(asks), Some(acts)) => (asks, acts),
            (Some(asks), None) => {
                return format!("{asks} may still use {function} of a device that was removed.");
            }
            (None, Some(acts)) => {
                return format!("A device that was removed may still use {function} of {acts}.");
            }
            (None, None) => return format!("Two devices that were removed used {function}."),
        };
        let sentence = match info.state {
            IntroductionState::Beginning => {
                format!("EvolOS lets {asks} use {function} of {acts}.")
            }
            IntroductionState::Known => format!("{asks} can use {function} of {acts}."),
            IntroductionState::Lost => format!("{asks} cannot use {function} of {acts} now."),
            IntroductionState::Ending {
                asks: true,
                acts: true,
            } => return format!("{asks} may still use {function} of {acts}."),
            IntroductionState::Ending { .. } => {
                return format!("{asks} cannot use {function} of {acts}.");
            }
        };
        if name == function || self.selected != Some(one.asks) {
            return sentence;
        }
        let own_name = format!("{asks} calls it {name}.");
        [sentence, own_name].join(" ")
    }

    /// How it stands.
    fn condition(&self, info: &IntroductionInfo) -> String {
        let (asks, acts) = (info.introduction.asks, info.introduction.acts);
        let ends = |key| match self.name(key) {
            Some(name) => format!("This ends completely as soon as EvolOS reaches {name}."),
            None => "This ends as soon as EvolOS reaches the other device.".into(),
        };
        match info.state {
            IntroductionState::Beginning => "Both devices are being told.".into(),
            IntroductionState::Known => match self.name(asks) {
                Some(name) => {
                    format!("Both devices know this. It takes a rule on {name} to make it happen.")
                }
                None => "Both devices know this.".into(),
            },
            IntroductionState::Lost => "One of the two devices does not have this any more. \
                                        Somebody may have changed its setup."
                .into(),
            IntroductionState::Ending {
                asks: true,
                acts: true,
            } => "This ends as soon as EvolOS reaches one of the two devices.".into(),
            IntroductionState::Ending { asks: true, .. } => ends(asks),
            IntroductionState::Ending { acts: true, .. } => ends(acts),
            IntroductionState::Ending { .. } => "This has ended.".into(),
        }
    }
}

/// From one device to the other, as on the board above. It is cut where they do
/// not know each other any more.
fn draw_wire(scene: &mut Scene, (x, y): (i32, i32), state: IntroductionState) {
    let (color, gap) = match state {
        IntroductionState::Known => (LIVING, 0),
        IntroductionState::Lost => (AMBER, 10),
        IntroductionState::Beginning | IntroductionState::Ending { .. } => (EDGE, 0),
    };
    let lamp = |x| Rect::new(x, y - LAMP / 2, LAMP, LAMP);
    let (from, to) = (x + LAMP, x + WIRE - LAMP);
    let middle = (from + to) / 2;
    scene.fill(lamp(x), LAMP / 2, color);
    scene.line((from, y), (middle - gap / 2, y), STROKE, color);
    scene.line((middle + gap / 2, y), (to, y), STROKE, color);
    scene.outline(lamp(to), LAMP / 2, color, STROKE);
}

/// The dialogs.
impl Devices {
    pub(crate) fn draw_use_dialog(&mut self, scene: &mut Scene) {
        let mut scroll = take(&mut self.dialog);
        let mut draft = take(&mut self.draft);
        let uses = &draft.uses;
        let asks = uses.asks.and_then(|key| self.name(key)).unwrap_or_default();
        let acts = uses.acts.and_then(|key| self.device(key));
        let function = uses.function.clone().filter(|_| acts.is_some());
        let title = match (&function, &uses.repairs) {
            (Some(function), Some(_)) => format!("Let {asks} use {function} again?"),
            (Some(function), None) => format!("Let {asks} use {function}?"),
            (None, _) => format!("What should {asks} use?"),
        };
        let agree = self.if_may(Action::Agree);
        let buttons = use_buttons(&draft, acts, function.as_deref(), agree);
        let body = |scene: &mut Scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_why_not(scene, at));
            flow.add(|at| scene.alert(at, Tone::Warning, "", &draft.problem));
            flow.add(|at| match (acts, &function) {
                (Some(acts), Some(function)) => {
                    draw_consent(scene, at, &mut draft, (asks, acts), function)
                }
                (Some(acts), None) => self.draw_outputs(scene, at, asks, acts, draft.uses.asks),
                (None, _) => self.draw_candidates(scene, at, &mut draft.uses),
            });
            flow.height()
        };
        scene.dialog_with_foot(WIDTH, &title, &mut scroll, body, |scene, at| {
            scene.buttons(at, &buttons)
        });
        self.draft = draft;
        self.dialog = scroll;
    }

    fn draw_candidates(&self, scene: &mut Scene, at: At, uses: &mut Choice) -> i32 {
        if self.others(uses.asks).next().is_none() {
            let text = "An output switches something, such as a lamp. To add one to another \
                        device, open its page, turn on \"Change the setup\" and select \"Add a \
                        connection\".";
            return scene.empty(at, "No other device has an output", text, &[]);
        }
        let mut flow = Flow::new(at);
        flow.add(|at| scene.body(at, "Choose the device with the output."));
        if self.is_searched(uses) {
            let label = ("", "Search by name, tag or output");
            flow.add(|at| field(scene, at, label, &mut uses.search, Field::Find));
        }
        let found = self.candidates(uses);
        if found.is_empty() {
            flow.add(|at| scene.empty(at, "Nothing fits", "Change the search.", &[]));
        }
        let rows: Vec<(&str, String, Option<Action>)> = found
            .iter()
            .map(|(device, obstacle)| {
                let name = device.info.name.as_str();
                match obstacle {
                    Some(obstacle) => (name, obstacle.short().into(), None),
                    None => {
                        let action = Action::UseDevice(device.info.key);
                        (name, outputs(device).join(", "), Some(action))
                    }
                }
            })
            .collect();
        let entries: Vec<Entry<Action>> = rows
            .iter()
            .map(|(title, detail, action)| Entry {
                title,
                detail,
                action: *action,
                ..Entry::default()
            })
            .collect();
        let (ready, others) = entries.split_at(entries.partition_point(|one| one.action.is_some()));
        flow.add(|at| scene.list(at, ready));
        if !others.is_empty() {
            flow.add(|at| scene.heading(at, 3, "Not possible now"));
            flow.near(|at| scene.list(at, others));
        }
        flow.height()
    }

    fn draw_outputs(
        &self,
        scene: &mut Scene,
        at: At,
        name: &str,
        acts: &Device,
        asks: Option<PublicKey>,
    ) -> i32 {
        let functions = acts.functions.iter().enumerate();
        let outputs = functions.filter(|(_, one)| is_output(&one.function));
        let outputs: Vec<_> = outputs
            .map(|(place, one)| {
                let function = one.function.name.as_str();
                let state = asks.and_then(|asks| self.state_of_use(asks, acts.info.key, function));
                (place, one, state.map(|state| chosen_before(name, state)))
            })
            .collect();
        let entries: Vec<Entry<Action>> = outputs
            .iter()
            .map(|(place, one, before)| {
                let is_free = before.as_ref().is_none_or(|(_, problem)| problem.is_none());
                Entry {
                    title: one.function.name.as_str(),
                    detail: before.as_ref().map_or(&one.said.about, |(short, _)| short),
                    badge: (one.said.harm == Harm::Possible)
                        .then_some((Tone::Warning, "Can do harm")),
                    action: is_free.then_some(Action::UseOutput(*place)),
                    ..Entry::default()
                }
            })
            .collect();
        let mut flow = Flow::new(at);
        let text = format!("Choose an output of {}.", acts.info.name);
        flow.add(|at| scene.body(at, &text));
        flow.add(|at| scene.list(at, &entries));
        flow.height()
    }

    /// The question before one ends.
    pub(crate) fn end_use_text(&self) -> (String, String) {
        let Some(one) = &self.draft.uses.ends else {
            return Default::default();
        };
        let function = &one.function;
        let text = match (self.name(one.asks), self.name(one.acts)) {
            (Some(asks), Some(acts)) => format!(
                "{asks} can no longer switch {function} of {acts}. The output stays as it is then: \
                 what is on stays on. If {asks} stopped a rule on {acts} for it, that rule rests \
                 until {acts} starts again. A rule for it on {asks} goes. As long as EvolOS reaches \
                 neither of the two devices, {asks} may still switch it."
            ),
            _ => format!(
                "The other device can no longer switch {function}, and its rule for it goes. The \
                 output stays as it is then: what is on stays on. If the other device stopped a \
                 rule of the output itself, that rule rests until the device with the output \
                 starts again."
            ),
        };
        (format!("End the use of {function}?"), text)
    }

    /// The question before a device is removed.
    pub(crate) fn remove_text(&self, device: &Device) -> String {
        let key = device.info.key;
        let mut all = self.introductions.values().map(|one| &one.introduction);
        if all.any(|one| one.asks == key || one.acts == key) {
            "EvolOS forgets this device and cannot use it any more. What it can use of other \
             devices ends, and what they can use of it. The others hear of it as soon as EvolOS \
             reaches them, and every output stays as it is then. If one device stopped a rule of \
             another one, that rule rests until its device starts again. The removed device does \
             not hear of it, and still knows EvolOS until you remove it there with a cable."
        } else {
            "EvolOS forgets this device and cannot use it any more. The device still knows EvolOS \
             until you remove it there with a cable."
        }
        .into()
    }
}

fn outputs(device: &Device) -> Vec<&str> {
    let functions = device.functions.iter().map(|one| &one.function);
    let outputs = functions.filter(|one| is_output(one));
    outputs.map(|one| one.name.as_str()).collect()
}

fn use_buttons(
    draft: &Draft,
    acts: Option<&Device>,
    function: Option<&str>,
    agree: Option<Action>,
) -> Vec<Button<'static, Action>> {
    let button = |action, label, look| Button::new(action, label, look);
    if draft.saving.is_some() {
        return Vec::from([
            button(Some(Action::Cancel), "Close", Look::Outlined),
            button(None, "Telling both devices", Look::Strong),
        ]);
    }
    let mut buttons = Vec::from([button(Some(Action::Cancel), "Cancel", Look::Outlined)]);
    if acts.is_some() && draft.uses.repairs.is_none() {
        buttons.push(button(Some(Action::StepBack), "Back", Look::Outlined));
    }
    if let (Some(acts), Some(function)) = (acts, function) {
        let look = match acts.harm_of(function) {
            Harm::Harmless => Look::Strong,
            Harm::Possible | Harm::Unknown => Look::Danger,
        };
        buttons.push(button(agree, "Allow this", look));
    }
    buttons
}

/// All that a person agrees to.
fn draw_consent(
    scene: &mut Scene,
    at: At,
    draft: &mut Draft,
    (asks, acts): (&str, &Device),
    function: &str,
) -> i32 {
    let there = &acts.info.name;
    let mut flow = Flow::new(at);
    let text = format!(
        "{asks} can then switch {function} of {there} by itself, without asking anybody, also \
         while EvolOS is off."
    );
    flow.add(|at| scene.body(at, &text));
    if draft.uses.repairs.is_some() {
        let name = draft.name.text();
        let text = format!("If {asks} still has a rule for {name}, it can do so at once.");
        flow.near(|at| scene.body(at, &text));
    }
    match acts.harm_of(function) {
        Harm::Harmless => {}
        Harm::Possible => flow.add(|at| {
            let text = "Make sure that nobody is in danger if it is switched while nobody looks.";
            scene.alert(at, Tone::Warning, "You said that this can do harm", text)
        }),
        Harm::Unknown => flow.add(|at| {
            let text = "Nobody has said yet. Allow it only if nobody is in danger when it is \
                        switched while nobody looks.";
            scene.alert(at, Tone::Warning, "Can this do harm?", text)
        }),
    }
    let own_rule = format!(
        "As soon as {asks} switches it, a rule on {there} for it stops until {there} starts again."
    );
    flow.add(|at| scene.body(at, &own_rule));
    let rule = if draft.uses.repairs.is_some() {
        format!("If {asks} has no rule for it any more, write it again on another PC.")
    } else {
        let label = format!("Its name on {asks}");
        flow.add(|at| field(scene, at, (&label, ""), &mut draft.name, Field::Name));
        format!(
            "Nothing happens until {asks} has a rule that uses this name. For now, rules are \
             written on another PC."
        )
    };
    flow.near(|at| scene.note(at, &rule));
    let text = if draft.saving.is_some() {
        "This can take half a minute. It goes on if you close this."
    } else {
        "You can end this at any time. The output then stays as it is: what is on stays on."
    };
    flow.add(|at| scene.note(at, text));
    flow.height()
}
