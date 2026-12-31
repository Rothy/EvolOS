//! How the page "Wi-Fi" looks: the move that goes on, a card for each rule, and what helps
//! with a new router.

use alloc::{string::String, vec::Vec};
use core::mem::take;
use evolos_device::NetworkProblem;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    icon::Icon,
    list::Entry,
    paint::Rect,
    scene::{Button, Look, Scene as AnyScene},
    style::{BUTTON, INSET, MARGIN},
};
use evolos_protocol::{MAX_WIFI_RULES, MoveEnd, MoveState, MoveStep, Moving};

use super::{Act, Row, Stand, words};
use crate::{
    Action, Devices,
    state::Device,
    view::{LIST, STRIP},
};

type Scene<'a> = AnyScene<'a, Action>;

/// Names on a card, before it only counts the others.
const NAMES: usize = 6;
/// Devices that say why they are not there.
const REASONS: usize = 3;
/// A page to read needs no more.
const PAGE: i32 = 760;

const fn does(act: Act) -> Option<Action> {
    Some(Action::Wifi(act))
}

impl Devices {
    /// In the tools of the list.
    pub(crate) fn wifi_button(&self) -> Button<'static, Action> {
        Button::new(does(Act::Open), "Wi-Fi", Look::Quiet).icon(Icon::Wifi)
    }

    /// Which devices the list shows, with the way back to all of them.
    pub(crate) fn filter_labels(&self) -> Option<(String, Act, String)> {
        let filter = self.wifi.filter.as_ref()?;
        let place = filter.place.as_ref();
        let label = place.and_then(|place| self.words.label_of(place));
        let row = self.row_of(label)?;
        // As in the list, those that were there last count as there.
        let is_there = |(device, _): &&(&Device, Stand)| device.network() == Some(&filter.network);
        let there = row.devices.iter().filter(is_there).count();
        let all = row.devices.len();
        let network = &filter.network.0;
        let is = words::in_filter(network, filter.is_there, self.hides_wifi);
        let others = if filter.is_there { all - there } else { there };
        let other = words::other_filter(others, !filter.is_there);
        let turn = Act::Filter(label, !filter.is_there);
        Some((is, turn, if others > 0 { other } else { String::new() }))
    }

    pub(crate) fn draw_wifi(&mut self, scene: &mut Scene, whole: Rect) {
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
        let back = Button::new(Some(Action::Back), words::ALL, Look::Quiet).icon(Icon::Left);
        let left = ((whole.width - width) / 2 - INSET).max(0);
        scene.buttons(At::new(left, (STRIP - BUTTON) / 2, width), &[back]);
        let area = Rect::new(0, STRIP, whole.width, whole.height - STRIP);
        let mut scroll = take(&mut self.scroll);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            self.draw_rules(scene, At::new(at.x, at.y, at.width.min(PAGE))) + MARGIN
        });
        self.scroll = scroll;
    }

    fn draw_rules(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| self.draw_title(scene, at, words::TITLE));
        flow.add(|at| self.draw_desk(scene, at));
        flow.add(|at| self.draw_not_taken(scene, at));
        if self.hides_wifi {
            flow.add(|at| scene.body(at, words::HIDDEN));
            return flow.height();
        }
        if self.wifi.rules.is_none() {
            flow.add(|at| scene.body(at, words::NOT_READ));
            return flow.height();
        }
        let rows = self.rows();
        if !self.can_change() {
            for row in &rows {
                let title = self.title_of(row);
                let text = words::is_for(row.devices.len());
                flow.add(|at| scene.card(at, &title, |scene, at| scene.body(at, &text)));
            }
            return flow.height();
        }
        if let Some(moving) = self.wifi.runs() {
            flow.add(|at| self.draw_moving(scene, at, moving));
        }
        if rows.first().is_none_or(|row| row.label.is_some()) {
            flow.add(|at| self.draw_no_rule(scene, at, rows.is_empty()));
        }
        // Only the first of them is the next step.
        let next = rows.iter().position(|row| !row.missing().is_empty());
        for (place, row) in rows.iter().enumerate() {
            flow.add(|at| self.draw_rule(scene, at, row, next == Some(place)));
        }
        flow.add(|at| {
            let is_full = self.wifi.rules().len() >= MAX_WIFI_RULES;
            let action = does(Act::AskGroup).filter(|_| !is_full);
            let label = "Another Wi-Fi for a group";
            let another = Button::new(action, label, Look::Outlined).icon(Icon::Plus);
            let mut flow = Flow::new(at);
            flow.add(|at| scene.buttons(at, &[another]));
            if is_full {
                flow.near(|at| scene.note(at, words::FULL));
            }
            flow.height()
        });
        if self.all.iter().any(|device| device.has_rule()) {
            flow.apart(|at| {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.heading(at, 3, words::NEW_ROUTER));
                flow.near(|at| scene.body(at, words::OLD_NAME));
                flow.near(|at| scene.body(at, words::NEW_PASSWORD));
                flow.height()
            });
        }
        flow.height()
    }

    fn title_of(&self, row: &Row) -> String {
        let place = row.label.map(|label| self.words.text(label));
        words::title(place.as_deref(), &row.rule.network.0)
    }

    fn draw_no_rule(&self, scene: &mut Scene, at: At, is_first: bool) -> i32 {
        let has_devices = self.all.iter().any(|device| device.has_rule());
        let text = match has_devices {
            true => words::NO_RULE,
            false => words::NO_DEVICES,
        };
        let look = match is_first {
            true => Look::Strong,
            false => Look::Outlined,
        };
        scene.card(at, words::ALL, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.body(at, text));
            flow.add(|at| {
                let choose = Button::new(does(Act::Change(None)), "Choose a Wi-Fi", look);
                scene.buttons(at, &[choose])
            });
            flow.height()
        })
    }

    fn draw_moving(&self, scene: &mut Scene, at: At, moving: &Moving) -> i32 {
        let title = words::moving_to(&moving.network.0);
        let progress = words::are_there(moving.done, moving.all);
        let part = f64::from(moving.done) / f64::from(moving.all.max(1));
        let mut lines = Vec::new();
        match moving.step {
            MoveStep::At(key) => {
                let left = self.time_left();
                if let Some(device) = self.device(key) {
                    let name = &device.info.name;
                    lines.push(match device.move_state() {
                        MoveState::Tries => words::changes_now(name, left.is_some()),
                        _ => words::is_next(name),
                    });
                }
                lines.extend(left.map(|(left, is_all)| words::time_left(left, is_all)));
            }
            MoveStep::Before(key) => {
                let device = self.device(key);
                lines.extend(device.map(|device| words::is_before(&device.info.name)));
            }
            MoveStep::Waits => lines.push(words::OTHERS_AWAY.into()),
            MoveStep::Over(_) => {}
        }
        scene.card(at, &title, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.progress(at, &progress, part));
            for line in &lines {
                flow.near(|at| scene.body(at, line));
            }
            flow.near(|at| scene.note(at, words::KEEP_OLD_ON));
            flow.add(|at| {
                let stop = Button::new(does(Act::Stop), "Stop", Look::Outlined);
                scene.buttons(at, &[stop])
            });
            flow.height()
        })
    }

    fn draw_rule(&self, scene: &mut Scene, at: At, row: &Row, is_next: bool) -> i32 {
        let title = self.title_of(row);
        scene.card(at, &title, |scene, at| {
            let mut flow = Flow::new(at);
            let (there, all) = (row.count(Stand::There), row.devices.len());
            let has_any = there + row.count(Stand::Silent) > 0;
            if all == 0 {
                flow.add(|at| scene.body(at, words::NO_ONE));
            } else {
                let count = words::are_in(there, all);
                let show = Entry {
                    title: &count,
                    trailing: "Show",
                    // Nobody searches for an empty list.
                    action: does(Act::Filter(row.label, has_any)),
                    ..Entry::default()
                };
                let outside = |at: At| At::new(at.x - INSET, at.y, at.width + 2 * INSET);
                flow.add(|at| scene.list(outside(at), &[show]));
            }
            let (alerts, notes) = self.about_row(row);
            for text in &alerts {
                flow.near(|at| scene.alert(at, Tone::Warning, "", text));
            }
            for text in &notes {
                flow.near(|at| scene.note(at, text));
            }
            flow.add(|at| self.draw_rule_buttons(scene, at, row, is_next));
            flow.height()
        })
    }

    /// What went wrong, and what a person should know.
    fn about_row(&self, row: &Row) -> (Vec<String>, Vec<String>) {
        let network = &row.rule.network.0;
        let mut alerts = Vec::new();
        let is_missing = |stand: &Stand| matches!(stand, Stand::Elsewhere | Stand::Unheard);
        let is_missing = row.devices.iter().any(|(_, stand)| is_missing(stand));
        let ended = row.ended.filter(|_| is_missing);
        if let Some((end, all)) = ended {
            let key = match end {
                MoveEnd::First(key) | MoveEnd::Password(key) | MoveEnd::Lost(key) => Some(key),
                _ => None,
            };
            let device = key.and_then(|key| self.device(key));
            let name = device.map_or("A device", |device| &device.info.name);
            // It can have got there since, for example with the cable, and then lost its power.
            let is_there = |device: &Device| device.network() == Some(&row.rule.network);
            if !device.is_some_and(is_there) {
                alerts.push(words::end(end, network, all, name));
            }
        }
        let missing = row
            .devices
            .iter()
            .filter(|(_, stand)| *stand != Stand::There);
        let reasons = missing.map(|(device, _)| {
            let state = device.move_state();
            words::reason(&device.info.name, network, state)
        });
        alerts.extend(reasons.filter(|text| !text.is_empty()).take(REASONS));
        alerts.retain(|text| !text.is_empty());

        let named = |is_meant: &dyn Fn(&Device, Stand) -> bool| {
            let devices = row.devices.iter();
            let devices = devices.filter(|(device, stand)| is_meant(device, *stand));
            let mut names: Vec<&str> = devices.map(|(one, _)| one.info.name.as_str()).collect();
            names.sort_by_cached_key(|name| crate::words::in_order(name));
            (names.len(), words::names(names, NAMES))
        };
        let of = |wanted| named(&|_, stand| stand == wanted);
        let mut notes = Vec::new();
        let (silent, names) = of(Stand::Silent);
        if silent > 0 {
            let has_others = row.count(Stand::There) > 0;
            let texts = if has_others { &mut notes } else { &mut alerts };
            texts.push(words::not_reached(silent, &names));
        }
        if self.wifi.runs().is_none() {
            let told = row.devices.iter().map(|(device, _)| device);
            let told = told.filter(|device| *device.move_state() == MoveState::Tries);
            notes.extend(told.map(|device| words::can_still_go(&device.info.name)));
        }
        // The end of a move that reached nobody says already what helps.
        let has_help = ended.is_some_and(|(end, _)| end == MoveEnd::Unreachable);
        let will_say = |device: &Device| device.info.is_connected || has_help;
        type Say = fn(usize, &str) -> String;
        let all: [((usize, String), Say); 6] = [
            (of(Stand::Elsewhere), |_, names| words::not_there(names)),
            (
                named(&|device, stand| stand == Stand::Unheard && will_say(device)),
                |count, _| words::not_heard(count),
            ),
            (
                named(&|device, stand| stand == Stand::Unheard && !will_say(device)),
                words::never_heard,
            ),
            (of(Stand::Old), words::too_old),
            (of(Stand::Stranded), words::is_stranded),
            (of(Stand::Blind), words::is_blind),
        ];
        let said = all.iter().filter(|((count, _), _)| *count > 0);
        notes.extend(said.map(|((count, names), say)| say(*count, names)));
        (alerts, notes)
    }

    fn draw_rule_buttons(&self, scene: &mut Scene, at: At, row: &Row, is_next: bool) -> i32 {
        let missing = row.missing();
        let there = row.devices.len() - missing.len();
        let change = Button::new(does(Act::Change(row.label)), "Change", Look::Outlined);
        let remove = Button::new(does(Act::Remove(row.label)), "Remove", Look::Outlined);
        if !self.keeps_list() {
            // Only the other computer has the lines to the devices, and the password.
            let there = words::move_there(missing.len(), there, self.keeper().as_deref());
            let open = self.keeper_button().filter(|_| !missing.is_empty());
            let mut buttons = Vec::new();
            if let Some((action, label)) = &open {
                buttons.push(Button::new(Some(*action), label, Look::Outlined));
            }
            buttons.extend([change, remove]);
            let mut flow = Flow::new(at);
            if !missing.is_empty() {
                flow.add(|at| scene.body(at, &there));
            }
            flow.add(|at| scene.buttons(at, &buttons));
            return flow.height();
        }
        let label = words::move_others(missing.len(), there);
        let is_wrong = missing.iter().any(|device| {
            let wrong = MoveState::Failed(NetworkProblem::Password);
            *device.move_state() == wrong
        });
        let has_ended = matches!(row.ended, Some((MoveEnd::Password(_), _)));
        let is_wrong = is_wrong || has_ended && !missing.is_empty();
        // The same password again would only fail again.
        let is_next = is_next && self.wifi.runs().is_none();
        let look = |is_strong| match is_strong && is_next {
            true => Look::Strong,
            false => Look::Outlined,
        };
        let mut buttons = Vec::new();
        if is_wrong {
            let retype = does(Act::Retype(row.label));
            let label = "Type the password again";
            buttons.push(Button::new(retype, label, look(true)));
        }
        if !missing.is_empty() {
            let others = does(Act::Move(row.label));
            buttons.push(Button::new(others, &label, look(!is_wrong)));
        }
        buttons.extend([change, remove]);
        scene.buttons(at, &buttons)
    }
}
