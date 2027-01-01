//! How the dialogs of the page "Wi-Fi" look. The last one names the devices before they
//! get a password.

use alloc::{string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow, Scroll},
    icon::Icon,
    list::Entry,
    scene::{Button, Look, Scene as AnyScene},
    style::DIALOG,
};
use evolos_protocol::{KeysState, MAX_WIFI_RULES};

use super::{
    Act,
    flow::{Step, Waits, Wanted, Why},
    words,
};
use crate::{
    Action, Devices, Field,
    folders::Label,
    setup::{Draft, field},
};

type Scene<'a> = AnyScene<'a, Action>;

const CANCEL: Button<'static, Action> = Button {
    action: Some(Action::Cancel),
    label: "Cancel",
    look: Look::Outlined,
    icon: None,
};
const NOT_HERE: Button<'static, Action> = Button {
    action: Some(Action::Wifi(Act::Type)),
    label: "A Wi-Fi that is not here",
    look: Look::Outlined,
    icon: None,
};

impl Devices {
    pub(crate) fn draw_wifi_dialog(&mut self, scene: &mut Scene, step: Step) {
        // A picture that no person sees has no names of networks.
        let Some(wanted) = self.wifi.wanted.take_if(|_| !self.hides_wifi) else {
            return;
        };
        let mut scroll = take(&mut self.dialog);
        let mut draft = take(&mut self.draft);
        match step {
            Step::Group => self.draw_groups(scene, &mut scroll),
            Step::Network => self.draw_networks(scene, &mut scroll, &wanted),
            Step::Type => self.draw_typing(scene, &mut scroll, &wanted, &mut draft),
            Step::Unlock => self.draw_unlocking(scene, &mut scroll, &wanted, &mut draft),
            Step::Agree => {
                // It looks at what is open now.
                self.wifi.wanted = Some(wanted);
                self.draw_agreeing(scene, &mut scroll, &draft.problem);
                (self.draft, self.dialog) = (draft, scroll);
                return;
            }
            Step::Remove => self.draw_removing(scene, &mut scroll, &wanted, &draft.problem),
        }
        self.wifi.wanted = Some(wanted);
        (self.draft, self.dialog) = (draft, scroll);
    }

    fn place_of(&self, wanted: &Wanted) -> Option<String> {
        let label = self.words.label_of(wanted.place.as_ref()?)?;
        Some(self.words.text(label))
    }

    fn draw_groups(&self, scene: &mut Scene, scroll: &mut Scroll) {
        let is_full = self.wifi.rules().len() >= MAX_WIFI_RULES;
        let mut rows: Vec<(Label, String, String, bool)> = Vec::new();
        for (label, count) in self.tags_of(|device| device.has_rule()) {
            let tag = self.words.tag(label);
            let rule = self.rule_of(Some(&tag));
            let trailing = match rule {
                Some(rule) => crate::words::plain(&rule.network.0),
                None => crate::words::count(count as u64, "device"),
            };
            let can = rule.is_some() || !is_full;
            rows.push((label, self.words.text(label), trailing, can));
        }
        let entries: Vec<Entry<Action>> = rows
            .iter()
            .map(|(label, title, trailing, can)| Entry {
                title,
                trailing,
                action: can.then_some(Action::Wifi(Act::Group(*label))),
                ..Entry::default()
            })
            .collect();
        scene.dialog("Which group?", scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let text = match entries.is_empty() {
                true => words::NO_GROUPS,
                false => words::CHOOSE_GROUP,
            };
            flow.add(|at| scene.body(at, text));
            flow.add(|at| scene.list(at, &entries));
            if is_full {
                flow.add(|at| scene.note(at, words::FULL));
            }
            flow.add(|at| scene.buttons(at, &[CANCEL]));
            flow.height()
        });
    }

    fn draw_networks(&self, scene: &mut Scene, scroll: &mut Scroll, wanted: &Wanted) {
        let networks = &self.wifi.networks;
        let place = self.place_of(wanted);
        let choices = self.wifi_choices();
        let names: Vec<String> = choices
            .iter()
            .map(|name| crate::words::plain(name))
            .collect();
        let is_present = |name: &str| {
            let rule = self.rule_of(wanted.place.as_ref());
            rule.is_some_and(|rule| rule.network.0 == name)
        };
        let entries: Vec<Entry<Action>> = names
            .iter()
            .zip(&choices)
            .enumerate()
            .map(|(place, (title, name))| {
                let is_present = is_present(name);
                Entry {
                    title,
                    trailing: if is_present { "Now" } else { "" },
                    action: (!is_present).then_some(Action::Wifi(Act::Choose(place))),
                    ..Entry::default()
                }
            })
            .collect();
        let title = words::which_wifi(place.as_deref());
        scene.dialog(&title, scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.note(at, words::CHOOSE));
            flow.add(|at| scene.list(at, &entries));
            if !self.keeps_list() {
                let text = words::type_there(self.keeper().as_deref());
                flow.add(|at| scene.note(at, &text));
                flow.add(|at| scene.buttons(at, &[CANCEL]));
                return flow.height();
            }
            if networks.keys == KeysState::Unknown {
                flow.add(|at| scene.note(at, words::KEYS_ARE_COMING));
            }
            flow.add(|at| {
                let mut buttons = Vec::from([NOT_HERE]);
                if networks.keys == KeysState::Locked {
                    let unlock = Some(Action::Wifi(Act::Unlock));
                    buttons.push(Button::new(unlock, "Open your keys", Look::Outlined));
                }
                buttons.push(CANCEL);
                scene.buttons(at, &buttons)
            });
            flow.height()
        });
    }

    fn draw_typing(
        &self,
        scene: &mut Scene,
        scroll: &mut Scroll,
        wanted: &Wanted,
        draft: &mut Draft,
    ) {
        let keys = self.wifi.networks.keys;
        let title = match wanted.network.as_ref() {
            Some(network) => words::password_of(&network.0),
            None => words::which_wifi(self.place_of(wanted).as_deref()),
        };
        scene.dialog(&title, scroll, |scene, at| {
            let mut flow = Flow::new(at);
            if !draft.problem.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &draft.problem));
            } else if matches!(keys, KeysState::Unusable(_)) {
                flow.add(|at| scene.alert(at, Tone::Warning, "", words::UNREADABLE));
            }
            if wanted.network.is_none() {
                let label = ("Name of the Wi-Fi", "");
                flow.add(|at| field(scene, at, label, &mut draft.network, Field::Network));
            }
            let label = ("Password", "");
            flow.add(|at| field(scene, at, label, &mut draft.password, Field::Password));
            let note = match keys {
                KeysState::Open => words::SAVES,
                KeysState::Locked => words::SAVES_LATER,
                _ => words::FORGETS,
            };
            flow.near(|at| scene.note(at, note));
            flow.add(|at| {
                let next = Button::new(Some(Action::Save), "Next", Look::Strong);
                scene.buttons(at, &[CANCEL, next])
            });
            flow.height()
        });
    }

    fn draw_unlocking(
        &self,
        scene: &mut Scene,
        scroll: &mut Scroll,
        wanted: &Wanted,
        draft: &mut Draft,
    ) {
        let networks = &self.wifi.networks;
        scene.dialog("Open your keys", scroll, |scene, at| {
            let mut flow = Flow::new(at);
            match networks.is_wrong {
                true => {
                    flow.add(|at| scene.alert(at, Tone::Warning, "", words::WRONG_PASSPHRASE));
                }
                false => flow.add(|at| scene.body(at, words::UNLOCK)),
            }
            let label = ("Passphrase", "");
            flow.add(|at| field(scene, at, label, &mut draft.passphrase, Field::Passphrase));
            if networks.is_opening {
                flow.near(|at| scene.note(at, words::KEYS_ARE_OPENING));
            }
            let can = networks.keys == KeysState::Locked && !networks.is_opening;
            let open = can.then_some(Action::Save);
            let open = Button::new(open, "Open your keys", Look::Strong);
            let other = match wanted.network {
                Some(_) => Button {
                    label: "Type the password",
                    ..NOT_HERE
                },
                None => NOT_HERE,
            };
            flow.add(|at| scene.buttons(at, &[CANCEL, open, other]));
            flow.height()
        });
    }

    fn draw_agreeing(&self, scene: &mut Scene, scroll: &mut Scroll, problem: &str) {
        let Some(wanted) = &self.wifi.wanted else {
            return;
        };
        let plan = &wanted.plan;
        let network = wanted.name();
        let place = self.place_of(wanted);
        let moved: Vec<&str> = plan.moves.iter().map(|(_, name)| name.as_str()).collect();
        let (title, yes) = match moved.len() {
            0 => (words::ask_use(place.as_deref(), network), "Use it"),
            1 => (words::ask_move(&moved, network), "Move it"),
            _ => (words::ask_move(&moved, network), "Move them"),
        };
        let mut texts = Vec::new();
        if moved.is_empty() {
            let stays = [&plan.old, &plan.stranded, &plan.blind];
            let text = match stays.iter().all(|all| all.is_empty()) {
                _ if !plan.waiting.is_empty() => words::NOBODY_MOVES_YET,
                true => words::NOBODY_MOVES,
                false => words::NOBODY_CAN_MOVE,
            };
            texts.push(text.into());
            let text = match place {
                Some(_) => words::NEW_IN_GROUP,
                None => words::NEW_ONES,
            };
            texts.push(text.into());
        } else {
            if wanted.why == Why::Tagged {
                texts.extend(place.map(|place| words::has_tag(moved.len(), &place)));
            }
            if moved.len() > 1 {
                texts.push(words::names(moved.iter().copied(), usize::MAX));
            }
            texts.push(words::gets_password(moved.len()).into());
            texts.push(words::may_need_cable(moved.len()).into());
        }
        let names = |all: &[String]| words::names(all.iter().map(String::as_str), 12);
        let mut notes: Vec<String> = Vec::new();
        if !moved.is_empty() {
            notes.push(words::KEEP_OLD_ON.into());
        }
        let mine = self.wifi.networks.mine.as_deref();
        if let Some(mine) = mine.filter(|mine| *mine != network && !moved.is_empty()) {
            notes.push(words::is_elsewhere(mine, network));
        }
        if !plan.waiting.is_empty() {
            let (count, names) = (plan.waiting.len(), names(&plan.waiting));
            let keeper = self.keeper();
            notes.push(words::wait_there(count, &names, keeper.as_deref()));
        }
        if plan.there > 0 {
            notes.push(words::are_there_already(plan.there));
        }
        if plan.moving > 0 {
            notes.push(words::are_moving_already(plan.moving));
        }
        if plan.silent > 0 {
            notes.push(words::were_there(plan.silent));
        }
        if !plan.old.is_empty() {
            notes.push(words::too_old(plan.old.len(), &names(&plan.old)));
        }
        if !plan.stranded.is_empty() {
            let count = plan.stranded.len();
            notes.push(words::is_stranded(count, &names(&plan.stranded)));
        }
        if !plan.blind.is_empty() {
            notes.push(words::is_blind(plan.blind.len(), &names(&plan.blind)));
        }
        if plan.others > 0 && wanted.why == Why::Rule {
            notes.push(words::keep_their_own(plan.others));
        }
        // Only the first rule changes how the list is saved.
        let is_first = wanted.why == Why::Rule && self.wifi.rules().is_empty();
        let others = self.unit.iter().flat_map(|unit| &unit.managers);
        let warns = is_first && others.count() > 1;
        let doubt = self.why_not_now();
        let waits = wanted.waits != Waits::No;
        let agree = (doubt.is_none() && !waits).then_some(Action::Agree);
        let yes = if waits { "Starting" } else { yes };
        let content = |scene: &mut Scene, at: At| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.alert(at, Tone::Warning, "", problem));
            if let Some(doubt) = &doubt {
                flow.add(|at| scene.alert(at, Tone::Info, "", doubt));
            }
            for text in &texts {
                flow.add(|at| scene.body(at, text));
            }
            if warns {
                flow.add(|at| scene.alert(at, Tone::Warning, "", words::OLD_MANAGERS));
            }
            for (place, text) in notes.iter().enumerate() {
                match place {
                    0 => flow.add(|at| scene.note(at, text)),
                    _ => flow.near(|at| scene.note(at, text)),
                }
            }
            flow.height()
        };
        let foot = |scene: &mut Scene, at: At| {
            let agree = Button::new(agree, yes, Look::Strong);
            scene.buttons(at, &[CANCEL, agree])
        };
        scene.dialog_with_foot(DIALOG, &title, scroll, content, foot);
    }

    fn draw_removing(
        &self,
        scene: &mut Scene,
        scroll: &mut Scroll,
        wanted: &Wanted,
        problem: &str,
    ) {
        let place = self.place_of(wanted);
        let texts = self.after_removal(wanted.place.as_ref());
        let remove = (wanted.waits == Waits::No).then_some(Action::Agree);
        scene.dialog(&words::ask_remove(place.as_deref()), scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.alert(at, Tone::Warning, "", problem));
            for text in &texts {
                flow.add(|at| scene.body(at, text));
            }
            flow.add(|at| {
                let remove = Button::new(remove, "Remove", Look::Danger).icon(Icon::Trash);
                scene.buttons(at, &[CANCEL, remove])
            });
            flow.height()
        });
    }
}
