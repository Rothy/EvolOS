//! From a wish to its yes: which group, which Wi-Fi, its password if nobody has it, and at
//! the end the names of the devices. Only that last yes lets the keys give a password to
//! the devices.

use alloc::{string::String, vec::Vec};
use core::{fmt, time::Duration};
use evolos_device::PublicKey;
use evolos_protocol::{
    DevicesRequest, KeysState, MAX_WIFI_RULES, Tag, WifiName, WifiRule, move_devices,
};

use super::{agree::Plan, words};
use crate::{
    Action, Devices, Field,
    folders::Label,
    setup::{Draft, access},
    state::Question,
};

/// The cell `keys` can be busy for seconds while it opens the file.
const LETS: Duration = Duration::from_secs(60);

/// The dialogs, in their usual order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Group,
    Network,
    Type,
    Unlock,
    /// Names the devices, and hands out the password.
    Agree,
    /// A group should have no Wi-Fi of its own any more.
    Remove,
}

/// Why somebody is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Why {
    /// The rule is new or changes.
    Rule,
    /// Devices are not in the Wi-Fi of their rule.
    Missing,
    /// They just got the tag of this group.
    Tagged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Waits {
    No,
    /// Until the keys let devices have the network.
    Keys(Duration),
    /// For the answers of the service to these numbers.
    Devices {
        rule: Option<u32>,
        moving: Option<u32>,
    },
}

/// What the open dialog is about.
pub(crate) struct Wanted {
    pub(super) place: Option<Tag>,
    pub(super) why: Why,
    pub(super) network: Option<WifiName>,
    /// Its password is in the field of the dialog for it.
    is_typed: bool,
    pub(super) plan: Plan,
    /// The devices that got a tag, with all their tags now.
    tagged: Vec<(PublicKey, Vec<Tag>)>,
    pub(super) waits: Waits,
}

impl Wanted {
    fn new(place: Option<Tag>, why: Why, network: Option<WifiName>) -> Self {
        Wanted {
            place,
            why,
            network,
            is_typed: false,
            plan: Plan::default(),
            tagged: Vec::new(),
            waits: Waits::No,
        }
    }

    pub(super) fn name(&self) -> &str {
        self.network.as_ref().map_or("", |network| &network.0)
    }
}

/// What the program around this view knows about networks.
#[derive(Clone, Default)]
pub struct Networks {
    /// Devices can join them, and the keys have their passwords. The best one is first.
    pub usable: Vec<String>,
    /// They allowed only WPA3 when this computer joined them.
    pub only_wpa3: Vec<String>,
    /// This computer is in it.
    pub mine: Option<String>,
    /// This computer joins it right now, and does not know yet what it allows.
    pub joining: Option<String>,
    pub keys: KeysState,
    /// The keys try a passphrase.
    pub is_opening: bool,
    /// The last passphrase did not open them.
    pub is_wrong: bool,
}

impl Networks {
    pub(super) fn knows(&self, name: &str) -> bool {
        self.usable.iter().any(|one| one == name)
    }

    /// Why no device may join this name now.
    fn doubt(&self, name: &str) -> Option<String> {
        if !WifiName(name.into()).is_possible() {
            // The service would refuse it.
            Some(words::HIDDEN_LETTERS.into())
        } else if self.only_wpa3.iter().any(|one| one == name) {
            Some(words::only_wpa3(name))
        } else if self.joining.as_deref() == Some(name) {
            Some(words::is_joining(name))
        } else {
            None
        }
    }
}

/// What only the program around this view can ask from the keys.
#[derive(PartialEq, Eq)]
pub enum KeysWish {
    /// Opens the file with this passphrase.
    Open(String),
    /// A person lets devices have this network. The answer is
    /// [`Devices::network_is_let`].
    Let {
        network: WifiName,
        /// If the person typed it.
        password: Option<String>,
    },
}

/// Says no secret, wherever this is printed.
impl fmt::Debug for KeysWish {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            KeysWish::Open(_) => "Open",
            KeysWish::Let { .. } => "Let",
        })
    }
}

/// What the program around this view says.
impl Devices {
    pub fn set_networks(&mut self, networks: Networks) {
        let was_locked = self.wifi.networks.keys == KeysState::Locked;
        self.wifi.networks = networks;
        let is_open = !matches!(
            self.wifi.networks.keys,
            KeysState::Locked | KeysState::Unknown
        );
        if was_locked && is_open && self.is_at(Step::Unlock) {
            self.go_on();
        }
    }

    pub fn take_keys_wish(&mut self) -> Option<KeysWish> {
        self.wifi.wish.take()
    }

    /// The answer to the last [`KeysWish::Let`].
    pub fn network_is_let(&mut self, is_let: bool) {
        if !matches!(self.waits_for_wifi(), Waits::Keys(_)) {
            return;
        }
        self.stop_waiting(String::new());
        if is_let {
            return self.tell_devices();
        }
        self.draft.password.clear();
        let is_locked = self.wifi.networks.keys == KeysState::Locked;
        if let Some(wanted) = &mut self.wifi.wanted {
            wanted.is_typed = false;
            let problem = words::no_password(wanted.name());
            if is_locked {
                self.go_to(Step::Unlock);
            } else {
                self.go_to(Step::Type);
                self.draft.problem = problem;
            }
        }
    }

    /// The keys are gone, and the next ones have let nothing.
    pub fn keys_lost(&mut self) {
        if matches!(self.waits_for_wifi(), Waits::Keys(_)) {
            self.stop_waiting(words::KEYS_ARE_SILENT.into());
        }
    }

    pub(crate) fn wait_for_keys(&mut self) {
        if matches!(self.waits_for_wifi(), Waits::Keys(until) if self.now >= until) {
            self.stop_waiting(words::KEYS_ARE_SILENT.into());
        }
    }

    /// Returns whether the answer was for a dialog about a Wi-Fi.
    pub(crate) fn wifi_answered(&mut self, id: u32, problem: Option<&String>) -> bool {
        let Waits::Devices {
            mut rule,
            mut moving,
        } = self.waits_for_wifi()
        else {
            return false;
        };
        if rule.take_if(|one| *one == id).is_none() && moving.take_if(|one| *one == id).is_none() {
            return false;
        }
        if let Some(problem) = problem {
            // If the rule is refused, the move says less about the reason.
            self.stop_waiting(problem.clone());
        } else if (rule, moving) == (None, None) {
            self.close_dialog();
        } else if let Some(wanted) = &mut self.wifi.wanted {
            wanted.waits = Waits::Devices { rule, moving };
        }
        true
    }

    fn waits_for_wifi(&self) -> Waits {
        let wanted = self.wifi.wanted.as_ref();
        wanted.map_or(Waits::No, |wanted| wanted.waits)
    }

    fn stop_waiting(&mut self, problem: String) {
        if let Some(wanted) = &mut self.wifi.wanted {
            wanted.waits = Waits::No;
            self.draft.problem = problem;
        }
    }
}

/// Which dialog comes next.
impl Devices {
    fn is_at(&self, step: Step) -> bool {
        self.question == Some(Question::Wifi(step))
    }

    /// For [`Devices::question_key`]. Another number as soon as the dialog says something
    /// else, but never because of the time or of what is being typed.
    pub(crate) fn key_of_wifi(&self) -> u64 {
        let Some(wanted) = &self.wifi.wanted else {
            return 0;
        };
        let place = wanted.place.as_ref();
        let network = wanted.network.as_ref().map(|network| &network.0);
        let networks = &self.wifi.networks;
        let choice = self.is_at(Step::Network).then(|| self.wifi_choices());
        let removal = self
            .is_at(Step::Remove)
            .then(|| self.after_removal(wanted.place.as_ref()));
        evolos_setup::key_of(&(
            (place, network, wanted.why, &wanted.plan, choice, removal),
            (&self.draft.problem, networks.is_wrong),
            wanted.waits == Waits::No,
            self.why_not_now(),
        ))
    }

    fn go_to(&mut self, step: Step) {
        if step != Step::Agree {
            // Only the last dialog still needs what was typed.
            self.draft = Draft::default();
        }
        self.draft.passphrase.clear();
        self.draft.problem.clear();
        self.ask(Question::Wifi(step));
        let field = match step {
            Step::Unlock => Some(Field::Passphrase),
            Step::Type if self.wanted_network().is_some() => Some(Field::Password),
            Step::Type => Some(Field::Network),
            Step::Group | Step::Network | Step::Agree | Step::Remove => None,
        };
        if let Some(field) = field {
            self.focus = Some(Action::Write(field));
        }
    }

    fn wanted_network(&self) -> Option<&WifiName> {
        self.wifi.wanted.as_ref()?.network.as_ref()
    }

    /// Asks only for what is still missing.
    fn go_on(&mut self) {
        let Some(wanted) = &self.wifi.wanted else {
            return;
        };
        let networks = &self.wifi.networks;
        let has_none = networks.usable.is_empty();
        let step = match (&wanted.network, networks.keys) {
            // Without a password, there is only the choice and the yes.
            (None, _) if !self.keeps_list() => Step::Network,
            (None, KeysState::Locked) if has_none => Step::Unlock,
            (None, KeysState::Unknown) => Step::Network,
            (None, _) if has_none => Step::Type,
            (None, _) => Step::Network,
            // Nobody gets a password, so nobody needs one.
            _ if wanted.plan.moves.is_empty() || wanted.is_typed => Step::Agree,
            (Some(network), _) if networks.knows(&network.0) => Step::Agree,
            (Some(_), KeysState::Unknown) => Step::Agree,
            (Some(_), KeysState::Locked) => Step::Unlock,
            (Some(_), _) => Step::Type,
        };
        let lacks_password = step == Step::Type && wanted.network.is_some();
        let problem = lacks_password.then(|| words::no_password(wanted.name()));
        self.go_to(step);
        self.draft.problem = problem.unwrap_or_default();
    }

    /// The person chose the network, so it is known whom the rule moves.
    fn use_network(&mut self, name: String, is_typed: bool) {
        let network = WifiName(name);
        if let Some(wanted) = &mut self.wifi.wanted {
            wanted.network = Some(network);
            wanted.is_typed = is_typed;
            self.make_plan();
            self.go_on();
        }
    }

    fn make_plan(&mut self) {
        let Some(wanted) = &self.wifi.wanted else {
            return;
        };
        let Some(network) = wanted.network.clone() else {
            return;
        };
        let rule = WifiRule {
            place: wanted.place.clone(),
            network,
        };
        let tagged = &wanted.tagged;
        let only: Vec<PublicKey> = tagged.iter().map(|(key, _)| *key).collect();
        let tags_of = |key| {
            let mut tagged = tagged.iter();
            let (_, tags) = tagged.find(|(one, _)| *one == key)?;
            Some(tags.clone())
        };
        let only = (wanted.why == Why::Tagged).then_some(&only[..]);
        let plan = self.plan(&rule, tags_of, only);
        if let Some(wanted) = &mut self.wifi.wanted {
            wanted.plan = plan;
        }
    }
}

/// What a person does.
impl Devices {
    fn begin(&mut self, wanted: Wanted) {
        self.draft = Draft::default();
        self.wifi.wanted = Some(wanted);
        self.make_plan();
    }

    pub(super) fn ask_group(&mut self) {
        self.begin(Wanted::new(None, Why::Rule, None));
        self.go_to(Step::Group);
    }

    pub(super) fn ask_network_for(&mut self, label: Option<Label>) {
        let place = label.map(|label| self.words.tag(label));
        let has_room = self.wifi.rules().len() < MAX_WIFI_RULES;
        if has_room || self.rule_of(place.as_ref()).is_some() {
            self.begin(Wanted::new(place, Why::Rule, None));
            self.go_on();
        }
    }

    pub(super) fn ask_missing(&mut self, label: Option<Label>, types: bool) {
        let place = label.map(|label| self.words.tag(label));
        let Some(rule) = self.rule_of(place.as_ref()).cloned() else {
            return;
        };
        self.begin(Wanted::new(rule.place, Why::Missing, Some(rule.network)));
        let is_empty = |wanted: &Wanted| wanted.plan.moves.is_empty();
        if self.wifi.wanted.as_ref().is_some_and(is_empty) {
            // They got there since the page was drawn.
            self.wifi.wanted = None;
        } else if types {
            self.go_to(Step::Type);
        } else {
            self.go_on();
        }
    }

    pub(super) fn ask_remove_rule(&mut self, label: Option<Label>) {
        let place = label.map(|label| self.words.tag(label));
        if self.rule_of(place.as_ref()).is_some() {
            self.begin(Wanted::new(place, Why::Rule, None));
            self.go_to(Step::Remove);
        }
    }

    /// A person gave these devices other tags. If they are in a group with a Wi-Fi of its
    /// own now, one question decides whether they move. The tag alone moves nothing.
    pub(crate) fn ask_after_tags(&mut self, tagged: Vec<(PublicKey, Vec<Tag>)>) {
        if self.question.is_some() || !self.keeps_list() {
            return;
        }
        let folders = self.folder_names();
        let new_rule = |(key, tags): &(PublicKey, Vec<Tag>)| {
            let device = self.device(*key)?;
            let rule = evolos_protocol::wifi_for(self.wifi.rules(), &folders, tags)?;
            let place = rule.place.as_ref()?;
            let is_new = !device.info.tags.iter().any(|tag| tag.is_like(place));
            is_new.then(|| rule.clone())
        };
        let Some(rule) = tagged.iter().find_map(new_rule) else {
            return;
        };
        // The others got the tag of another group, and the page says where they are.
        let is_there = |one: &(PublicKey, Vec<Tag>)| new_rule(one).as_ref() == Some(&rule);
        let tagged: Vec<_> = tagged.iter().filter(|one| is_there(one)).cloned().collect();
        let mut wanted = Wanted::new(rule.place, Why::Tagged, Some(rule.network));
        wanted.tagged = tagged;
        self.begin(wanted);
        let moves = |wanted: &Wanted| !wanted.plan.moves.is_empty();
        if self.wifi.wanted.as_ref().is_some_and(moves) {
            // First whether, and only then the keys.
            self.go_to(Step::Agree);
        } else {
            self.wifi.wanted = None;
        }
    }

    /// The networks to choose from. The computer that keeps the list needs a password for
    /// each. Another one only says which, so it also offers those that the unit uses.
    pub(crate) fn wifi_choices(&self) -> Vec<String> {
        let networks = &self.wifi.networks;
        let mut all = networks.usable.clone();
        if self.keeps_list() {
            return all;
        }
        let rules = self.wifi.rules().iter().map(|rule| &rule.network);
        for one in rules.chain(self.all.iter().filter_map(|device| device.network())) {
            let is_new = !all.contains(&one.0) && !networks.only_wpa3.contains(&one.0);
            if is_new && one.is_possible() {
                all.push(one.0.clone());
            }
        }
        all
    }

    pub(super) fn choose_network(&mut self, place: usize) {
        if !self.is_at(Step::Network) {
            return;
        }
        let chosen = self.wifi_choices().get(place).cloned();
        if let Some(name) = chosen.filter(|name| !self.is_present_network(name)) {
            self.use_network(name, false);
        }
    }

    /// Whether the rule that the dialog changes names this network already.
    pub(super) fn is_present_network(&self, name: &str) -> bool {
        let wanted = self.wifi.wanted.as_ref();
        let wanted = wanted.filter(|wanted| wanted.why == Why::Rule);
        let rule = wanted.and_then(|wanted| self.rule_of(wanted.place.as_ref()));
        rule.is_some_and(|rule| rule.network.0 == name)
    }

    pub(super) fn type_network(&mut self) {
        if self.is_at(Step::Network) || self.is_at(Step::Unlock) {
            self.go_to(Step::Type);
        }
    }

    pub(super) fn unlock_for_wifi(&mut self) {
        if self.is_at(Step::Network) {
            self.go_to(Step::Unlock);
        }
    }

    /// The strong button of a dialog with fields.
    pub(crate) fn save_wifi(&mut self, step: Step) {
        match step {
            Step::Unlock => {
                let networks = &self.wifi.networks;
                let can_try = networks.keys == KeysState::Locked && !networks.is_opening;
                let passphrase = self.draft.passphrase.text();
                if can_try && !passphrase.is_empty() {
                    self.draft.passphrase.clear();
                    self.wifi.wish = Some(KeysWish::Open(passphrase));
                }
            }
            Step::Type => self.use_typed(),
            Step::Group | Step::Network | Step::Agree | Step::Remove => {}
        }
    }

    fn use_typed(&mut self) {
        let fixed = self.wanted_network().map(|network| network.0.clone());
        let name = fixed.unwrap_or_else(|| self.draft.network.text());
        let password = self.draft.password.text();
        let problem = match access(&name, &password) {
            Err(problem) => Some(problem),
            // The devices would stay where they are, and nobody would know why.
            Ok(_) if self.is_present_network(&name) => Some(words::same_name(&name)),
            Ok(_) if password.is_empty() => Some(words::NEEDS_PASSWORD.into()),
            Ok(_) => self.wifi.networks.doubt(&name),
        };
        match problem {
            Some(problem) => self.draft.problem = problem,
            None => self.use_network(name, true),
        }
    }

    /// Why nobody can agree to the open dialog now.
    pub(super) fn why_not_now(&self) -> Option<String> {
        let wanted = self.wifi.wanted.as_ref()?;
        let network = wanted.network.as_ref()?;
        if wanted.plan.moves.is_empty() {
            return None;
        }
        if let Some(doubt) = self.wifi.networks.doubt(&network.0) {
            return Some(doubt);
        }
        let runs = self.wifi.runs();
        if runs.is_some_and(|moving| moving.network != *network) {
            return Some(words::OTHER_MOVE.into());
        }
        let is_waiting = self.wifi.networks.keys == KeysState::Unknown;
        is_waiting.then(|| words::KEYS_ARE_COMING.into())
    }

    /// The person agreed to what the dialog says.
    pub(crate) fn agree_to_wifi(&mut self, step: Step) {
        let Some(wanted) = &self.wifi.wanted else {
            return;
        };
        if wanted.waits != Waits::No {
            return;
        }
        match step {
            Step::Remove => self.set_rule(None),
            Step::Agree if self.why_not_now().is_none() => {
                let Some(network) = wanted.network.clone() else {
                    return;
                };
                if wanted.plan.moves.is_empty() && !wanted.is_typed {
                    return self.tell_devices();
                }
                if !wanted.is_typed && !self.wifi.networks.knows(&network.0) {
                    // Only the question after a new tag comes before the keys are open.
                    return self.go_on();
                }
                let typed = wanted.is_typed.then(|| self.draft.password.text());
                self.wifi.wish = Some(KeysWish::Let {
                    network,
                    password: typed,
                });
                self.draft.problem.clear();
                self.wait(Waits::Keys(self.now + LETS));
            }
            _ => {}
        }
    }

    fn wait(&mut self, waits: Waits) {
        if let Some(wanted) = &mut self.wifi.wanted {
            wanted.waits = waits;
        }
    }

    fn set_rule(&mut self, network: Option<WifiName>) {
        let id = self.next_number();
        if let Some(wanted) = &self.wifi.wanted {
            let place = wanted.place.clone();
            self.effects
                .push(DevicesRequest::SetWifi { id, place, network });
            self.wait(Waits::Devices {
                rule: Some(id),
                moving: None,
            });
        }
    }

    /// The rule and its move go one behind the other. If the service refuses the rule, it
    /// moves nobody.
    fn tell_devices(&mut self) {
        self.draft.password.clear();
        let Some(wanted) = &mut self.wifi.wanted else {
            return;
        };
        wanted.is_typed = false;
        let (Some(network), why) = (wanted.network.clone(), wanted.why) else {
            return;
        };
        let moves = wanted.plan.moves.iter().map(|(key, _)| *key);
        let moves: Vec<PublicKey> = moves.collect();
        if why == Why::Rule {
            self.set_rule(Some(network.clone()));
        }
        if moves.is_empty() {
            return;
        }
        let id = self.next_number();
        self.effects.extend(move_devices(id, &network, &moves));
        let rule = match self.waits_for_wifi() {
            Waits::Devices { rule, .. } => rule,
            _ => None,
        };
        let moving = Some(id);
        self.wait(Waits::Devices { rule, moving });
    }

    /// The dialog is closed. Nothing that was typed in it stays.
    pub(crate) fn leave_wifi_dialog(&mut self) {
        self.wifi.wanted = None;
        self.wifi.wish = None;
    }

    /// Whether letters that somebody types now are a secret.
    pub fn writes_secret(&self) -> bool {
        let field = match self.focus {
            Some(Action::Write(field)) if self.question.is_some() => field,
            _ => return false,
        };
        match field {
            Field::Password => !self.draft.password.letters().is_empty(),
            Field::Passphrase => !self.draft.passphrase.letters().is_empty(),
            _ => false,
        }
    }

    /// The open dialog about a Wi-Fi, for a guard against a click or a key that was meant
    /// for what was there before. It is another number once it says something else.
    pub fn wifi_question(&self) -> Option<u64> {
        let is_wifi = matches!(self.question, Some(Question::Wifi(_)));
        self.question_key().filter(|_| is_wifi)
    }
}
