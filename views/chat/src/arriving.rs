//! The card for a device that was just plugged in: one yes pairs it and gives it the
//! Wi-Fi. The passwords stay in the file of keys, and this program never sees one that
//! nobody typed here.

mod after;
mod agree;
#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod change_tests;
#[cfg(test)]
mod elsewhere_tests;
mod groups;
#[cfg(test)]
mod groups_tests;
mod guess;
mod input;
mod place;
#[cfg(test)]
mod steps_tests;
#[cfg(test)]
pub(crate) mod tests;
mod view;
mod words;

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_device::{Link, NetworkProblem, PublicKey};
use evolos_devices_view::{Networks, READY_WITHOUT_LIST, not_paired};
use evolos_elements::editor::Editor;
use evolos_protocol::{
    DeskState, DevicesEvent, ForDevices, KeysEvent, KeysState, KnownWifi, MAX_NETWORKS, Met,
    PairWifi, PairingProblem, Tag, WifiState,
};
use evolos_setup::{LONGEST_PASSPHRASE, key_of};

use crate::app::{App, Question, View};
use guess::{Around, Guess};
use place::Place;

/// The cell `keys` can be busy for seconds while it opens the file.
const LETS: Duration = Duration::from_secs(60);

/// What a person can do on the card, besides agreeing and leaving it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    OtherWifi,
    /// One of the networks that EvolOS knows.
    Choose(usize),
    /// One of the groups with a Wi-Fi of its own. The device gets the tag, too.
    Group(usize),
    /// A network that EvolOS does not know.
    Type,
    /// Opens the file of keys.
    Unlock,
    Write(Field),
    /// Ends the pairing.
    Stop,
    /// Opens the page of the device.
    Show,
    /// Opens Setup, which keeps the password in a file.
    Save,
    /// Opens the page with the Wi-Fi of all devices.
    Rules,
    /// Opens the page of the computer that keeps the list.
    Keeper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Network,
    Password,
    Passphrase,
}

/// How the device gets its Wi-Fi. The names are only for the card.
#[derive(Clone, PartialEq, Eq)]
enum Way {
    /// It is in this one already.
    Stay(String),
    /// The keys have the password.
    Known(String),
    /// It has no password.
    Open(String),
    /// What was typed went straight to the device, and nobody has it any more.
    Direct(String),
}

impl Way {
    fn name(&self) -> &str {
        let (Way::Stay(name) | Way::Known(name) | Way::Open(name) | Way::Direct(name)) = self;
        name
    }
}

#[derive(Clone, PartialEq, Eq)]
enum Stage {
    /// Whether to use it, in the Wi-Fi of the card.
    Offer,
    Choose,
    Unlock,
    Type,
    /// A keyboard at the same port could press "yes" by itself.
    Beside,
    /// Another computer keeps the list, and nothing can be added to it now.
    Elsewhere(DeskState),
    /// The keys were asked to let devices have the network.
    Letting {
        id: u32,
        until: Duration,
    },
    Pairing {
        id: u32,
    },
    Failed,
    /// It is paired, and nobody has heard of it over the network yet.
    Waiting(after::Waiting),
    /// It measures this.
    Works {
        device: PublicKey,
        value: String,
    },
}

impl Stage {
    /// Whether it needs nobody. The person can do something else meanwhile.
    fn goes_on(&self) -> bool {
        match self {
            Stage::Letting { .. } | Stage::Pairing { .. } => true,
            Stage::Waiting(waiting) => !waiting.is_late,
            _ => false,
        }
    }
}

struct Card {
    port: u32,
    stage: Stage,
    way: Option<Way>,
    /// What went wrong. It stands above everything else.
    problem: String,
    /// The person does something else meanwhile.
    is_hidden: bool,
    /// The person chose this Wi-Fi. Otherwise EvolOS can still find a better one.
    is_chosen: bool,
    /// The group that the person chose together with it.
    tag: Option<Tag>,
    /// The Wi-Fi of this PC, if the rule for all devices proposes another one.
    differs: Option<String>,
    /// The device was told something, so the pairing did not end before it began.
    has_begun: bool,
}

/// The newest talk with the device at one port.
struct Talk {
    met: Met,
    /// If it is in a Wi-Fi, EvolOS should reach it there by then.
    until: Duration,
    /// The person has read that it is in the list.
    is_told: bool,
}

pub(crate) struct Arriving {
    talks: Vec<Talk>,
    /// The ports that need no card any more.
    done: Vec<u32>,
    /// The card for this port comes back as soon as the rules are other ones.
    later: Option<u32>,
    networks: Vec<KnownWifi>,
    /// The networks that allowed only WPA3 when this PC joined them, since the start.
    /// Whoever joins one of these names with less gives the password to somebody else.
    only_wpa3: Vec<String>,
    card: Option<Card>,
    network: Editor,
    password: Editor,
    passphrase: Editor,
    /// Until when letters are still meant for a field that is gone.
    writes_on: Option<Duration>,
}

impl Default for Arriving {
    fn default() -> Self {
        Arriving {
            talks: Vec::new(),
            done: Vec::new(),
            later: None,
            networks: Vec::new(),
            only_wpa3: Vec::new(),
            card: None,
            network: Editor::line(32),
            password: Editor::secret(63),
            passphrase: Editor::secret(LONGEST_PASSPHRASE),
            writes_on: None,
        }
    }
}

impl Arriving {
    /// Whether this program knows more about this port than that something is there.
    pub fn knows(&self, port: u32) -> bool {
        let mut talks = self.talks.iter();
        self.done.contains(&port) || talks.any(|talk| talk.met.port == port && talk.is_told)
    }

    fn met(&self, port: u32) -> Option<&Met> {
        let mut mets = self.talks.iter().map(|talk| &talk.met);
        mets.find(|met| met.port == port)
    }

    fn forget_secrets(&mut self) {
        self.password.clear();
        self.passphrase.clear();
    }

    /// Whether a device or the keys are at work for the card.
    pub fn is_busy(&self) -> bool {
        self.card.as_ref().is_some_and(|card| {
            let stage = &card.stage;
            matches!(stage, Stage::Letting { .. } | Stage::Pairing { .. })
        })
    }

    /// Whether the card wants an answer. Otherwise it only tells how it goes on.
    pub fn asks(&self) -> bool {
        let card = self.card.as_ref();
        card.is_some_and(|card| !card.stage.goes_on())
    }

    /// Another number as soon as the card says something else. Never depends on the time
    /// or on what is being typed.
    pub fn key(&self) -> u64 {
        let Some(card) = &self.card else {
            return 0;
        };
        let stage = match &card.stage {
            Stage::Offer => (0, String::new()),
            Stage::Choose => {
                let names = self.networks.iter().map(|one| one.name.as_str());
                (1, names.collect::<Vec<_>>().join("\n"))
            }
            Stage::Unlock => (2, String::new()),
            Stage::Type => (3, String::new()),
            Stage::Beside => (4, String::new()),
            Stage::Elsewhere(desk) => (5, format!("{desk:?}")),
            // The card says the same in both.
            Stage::Letting { .. } | Stage::Pairing { .. } => (6, String::new()),
            Stage::Failed => (7, String::new()),
            Stage::Waiting(waiting) => (8, waiting.key()),
            Stage::Works { value, .. } => (9, value.clone()),
        };
        let met = self.met(card.port).map(shown);
        let way = card.way.as_ref().map(Way::name);
        let choice = (&card.tag, &card.differs);
        key_of(&(card.port, stage, way, &card.problem, met, choice))
    }
}

/// What the card shows of a talk, as a number. The rest of it can change behind the back
/// of the person.
fn shown(met: &Met) -> u64 {
    let network = match &met.network.link {
        Link::Connected { name, .. } => Some(name.as_str()),
        _ => None,
    };
    let kept = met.network.kept.as_ref().map(|name| name.as_str());
    let kept = kept.filter(|_| met.known.is_some());
    key_of(&(
        met.known,
        &met.measures,
        met.steers,
        met.beside_input,
        (network, kept),
    ))
}

/// What the other cells say.
impl App {
    /// Returns whether the event was only for the card.
    pub(crate) fn note_arrival(&mut self, event: &DevicesEvent) -> bool {
        match event {
            DevicesEvent::Met(met) => {
                self.meet(Met::clone(met));
                return true;
            }
            DevicesEvent::Unplugged(port) => self.unplugged(*port),
            DevicesEvent::Removed(device) => self.forget_removed(*device),
            // The card says the same during all steps.
            DevicesEvent::Pairing { id, .. } if self.is_pairing(*id) => {
                if let Some(card) = &mut self.arriving.card {
                    card.has_begun = true;
                }
                return true;
            }
            DevicesEvent::Paired { id, device } if self.is_pairing(*id) => {
                self.is_paired(*device);
                return true;
            }
            DevicesEvent::Paired { id, .. } => self.is_paired_in_the_list(*id),
            DevicesEvent::NotPaired { id, problem } if self.is_pairing(*id) => {
                self.is_not_paired(problem);
                return true;
            }
            _ => {}
        }
        false
    }

    fn is_pairing(&self, number: u32) -> bool {
        let card = self.arriving.card.as_ref();
        card.is_some_and(|card| card.stage == Stage::Pairing { id: number })
    }

    fn meet(&mut self, met: Met) {
        let port = met.port;
        if let Some(key) = met.known {
            self.devices.note_paired(port, key);
            self.has_power_again(port, key);
        }
        let arriving = &mut self.arriving;
        let is_other = arriving.met(port).map(shown) != Some(shown(&met));
        let is_told = arriving.knows(port);
        if !arriving.done.contains(&port) {
            // The card asks for less.
            self.devices.leave_empty_pairing(port);
        }
        arriving.talks.retain(|talk| talk.met.port != port);
        arriving.talks.push(Talk {
            met,
            until: self.now + after::REACHED_WITHIN,
            is_told,
        });
        let stage = arriving.card.as_ref().filter(|card| card.port == port);
        match stage.map(|card| &card.stage) {
            // The answer to what the person agreed to comes later.
            Some(Stage::Pairing { .. } | Stage::Waiting(_) | Stage::Works { .. }) => {}
            // What it says about itself changes nothing about the other computer.
            Some(Stage::Elsewhere(_)) => self.propose_again(),
            Some(_) if is_other => {
                self.replaces_card();
                self.begin(port, String::new());
            }
            Some(_) => {}
            None => _ = self.place_of(port),
        }
    }

    fn unplugged(&mut self, port: u32) {
        self.arriving.talks.retain(|talk| talk.met.port != port);
        self.arriving.done.retain(|&one| one != port);
        let card = self.arriving.card.as_mut().filter(|card| card.port == port);
        match card.map(|card| &mut card.stage) {
            // What is being paired gets an answer, and after that a device needs the cable
            // only for power.
            None | Some(Stage::Pairing { .. } | Stage::Works { .. }) => {}
            Some(Stage::Waiting(waiting)) => waiting.is_unplugged = true,
            Some(_) => self.take_card_away(),
        }
    }

    /// Everything that was plugged in comes again with a new cell.
    pub(crate) fn forget_arrivals(&mut self) {
        self.arriving.talks.clear();
        self.arriving.done.clear();
        self.take_card_away();
    }

    pub fn keys(&mut self, event: KeysEvent) {
        match &event {
            KeysEvent::Networks {
                first, networks, ..
            } => {
                if *first {
                    self.arriving.networks.clear();
                }
                let room = MAX_NETWORKS.saturating_sub(self.arriving.networks.len());
                let networks = networks.iter().take(room).cloned();
                self.arriving.networks.extend(networks);
            }
            KeysEvent::Let { id, is_let } if self.is_let_for_page(*id, *is_let) => {}
            KeysEvent::Let { id, is_let } => self.is_let(*id, *is_let),
            _ => {}
        }
        let is_state = matches!(event, KeysEvent::State(_));
        let has_all = is_state || matches!(event, KeysEvent::Networks { last: true, .. });
        let is_proven = event == KeysEvent::Proven;
        self.setup.keys(event);
        if is_proven && self.unlock.is_leaving() {
            self.end_kiosk();
        }
        if has_all {
            self.tell_page_of_networks();
        }
        if is_state {
            self.keys_may_be_open();
        }
    }

    pub fn keys_lost(&mut self) {
        self.setup.keys_lost();
        self.arriving.networks.clear();
        self.page_lost_keys();
        let card = self.arriving.card.as_ref();
        if card.is_some_and(|card| matches!(card.stage, Stage::Letting { .. })) {
            // Nothing was let, so the person agrees once more.
            self.go(Stage::Offer, String::new());
        }
    }

    fn keys_may_be_open(&mut self) {
        let is_known = !matches!(
            self.setup.keys.state,
            KeysState::Unknown | KeysState::Locked
        );
        let card = self.arriving.card.as_ref().filter(|_| is_known);
        if let Some(port) = card.and_then(|card| (card.stage == Stage::Unlock).then_some(card.port))
        {
            if !self.arriving.passphrase.letters().is_empty() {
                // They were opened somewhere else, while somebody still writes here.
                self.replaces_card();
            }
            self.begin(port, String::new());
        }
    }

    fn is_let(&mut self, number: u32, is_let: bool) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        if !matches!(card.stage, Stage::Letting { id, .. } if id == number) {
            return;
        }
        match &card.way {
            Some(Way::Known(name)) if is_let => {
                let name = name.clone();
                if !self.refuses(&name) {
                    self.pair(PairWifi::Known(name));
                }
            }
            _ => self.lacks_password(),
        }
    }

    /// The keys did not give it.
    fn lacks_password(&mut self) {
        if self.setup.keys.state == KeysState::Locked {
            return self.go(Stage::Unlock, String::new());
        }
        let name = self.name_on_card();
        self.arriving.network.set(&name);
        self.go(Stage::Type, words::no_password(&name));
    }

    fn name_on_card(&self) -> String {
        let way = self
            .arriving
            .card
            .as_ref()
            .and_then(|card| card.way.as_ref());
        way.map(Way::name).unwrap_or_default().into()
    }

    fn around(&self) -> Around<'_> {
        Around {
            wifi: self.wifi_of_pc(),
            networks: &self.arriving.networks,
            only_wpa3: &self.arriving.only_wpa3,
            keys: self.setup.keys.state,
        }
    }

    pub(crate) fn networks_for_devices(&self) -> Networks {
        let keys = &self.setup.keys;
        Networks {
            is_opening: keys.is_opening,
            is_wrong: keys.is_wrong,
            ..self.around().for_page()
        }
    }

    /// What EvolOS proposes for the device of this talk.
    fn guess(&self, met: &Met) -> Guess {
        let rule = self.devices.wanted_wifi(met.known);
        self.around().guess(&met.network, met.known.is_some(), rule)
    }

    /// The Wi-Fi of this PC, if the card proposes another one because of the rule for all
    /// devices. After a new router, the rule can be the old one.
    fn wifi_that_differs(&self, port: u32, way: Option<&Way>) -> Option<String> {
        let known = self.arriving.met(port)?.known;
        let all = self.devices.wifi_of_all()?;
        let is_because = way?.name() == all && self.devices.wanted_wifi(known) == Some(all);
        let mine = self
            .around()
            .fits()
            .filter(|mine| is_because && *mine != all);
        mine.map(String::from)
    }

    /// The Wi-Fi of this PC is another one, or it says more about it.
    pub(crate) fn note_wifi(&mut self) {
        if let WifiState::Joined {
            name, for_devices, ..
        } = self.wifi_of_pc()
        {
            let (name, for_devices) = (name.clone(), *for_devices);
            let all = &mut self.arriving.only_wpa3;
            all.retain(|one| *one != name);
            if for_devices == ForDevices::OnlyWpa3 {
                all.truncate(MAX_NETWORKS - 1);
                all.insert(0, name);
            }
        }
        self.propose_again();
    }

    pub(crate) fn propose_again(&mut self) {
        if self.devices.desk() == DeskState::Asking {
            // The other computer answers in a moment, or it turns out to be away.
            return;
        }
        let is_open = |card: &&Card| !card.is_chosen || matches!(card.stage, Stage::Elsewhere(_));
        // Nobody chose what the card says, so it can say something better now.
        let Some(card) = self.arriving.card.as_ref().filter(is_open) else {
            return;
        };
        let is_guess = match card.stage {
            Stage::Offer | Stage::Elsewhere(_) => true,
            // Without a Wi-Fi, nobody has asked for the others yet.
            Stage::Choose => card.way.is_none(),
            _ => false,
        };
        if is_guess
            && let Some((stage, way, _)) = self.propose(card.port)
            // What it says about the last try stays until the other computer changes.
            && !(stage == card.stage && matches!(stage, Stage::Elsewhere(_)))
            && ((&stage, &way) != (&card.stage, &card.way)
                || self.wifi_that_differs(card.port, way.as_ref()) != card.differs)
        {
            self.begin(card.port, String::new());
        }
    }

    /// Whether a device must not get the password of this network. The card says why.
    fn refuses(&mut self, name: &str) -> bool {
        let is_refused = self.around().is_only_wpa3(name);
        if is_refused && let Some(card) = &mut self.arriving.card {
            card.is_chosen = false;
            let port = card.port;
            self.begin(port, words::only_wpa3(name));
        }
        is_refused
    }

    fn is_not_paired(&mut self, problem: &PairingProblem) {
        let name = self.name_on_card();
        let Some(port) = self.arriving.card.as_ref().map(|card| card.port) else {
            return;
        };
        match problem {
            PairingProblem::Unplugged => {
                self.hint = Some((not_paired(problem), true));
                self.drop_card();
            }
            PairingProblem::NoPassword => self.lacks_password(),
            PairingProblem::BesideInput => self.go(Stage::Beside, String::new()),
            // Nothing is missing at the device.
            PairingProblem::Away | PairingProblem::Passive => {
                let card = self.arriving.card.as_ref();
                let has_begun = card.is_some_and(|card| card.has_begun);
                let problem = if has_begun { READY_WITHOUT_LIST } else { "" };
                self.go(Stage::Elsewhere(self.devices.desk()), problem.into());
            }
            PairingProblem::Changed => self.begin(port, not_paired(problem)),
            PairingProblem::NoNetwork => {
                self.go(Stage::Failed, words::NOT_IN_ITS_WIFI.into());
            }
            PairingProblem::Network(NetworkProblem::Password) => {
                let around = self.around();
                if around.is_in(&name) && !around.is_own(&name) && !self.is_direct() {
                    return self.go(Stage::Failed, words::same_password(&name));
                }
                self.arriving.network.set(&name);
                self.go(Stage::Type, words::wrong_password(&name));
            }
            PairingProblem::Network(NetworkProblem::NotFound) => {
                self.go(Stage::Failed, words::not_found(&name));
            }
            _ => self.go(Stage::Failed, not_paired(problem)),
        }
    }

    fn is_direct(&self) -> bool {
        let card = self.arriving.card.as_ref();
        card.is_some_and(|card| matches!(card.way, Some(Way::Direct(_))))
    }
}

/// Which card is open.
impl App {
    /// Whether the card should be on the screen, if no other one is.
    pub(crate) fn waits_for_arrival(&mut self) -> bool {
        if self.asks_for_usb() {
            // What is connected now is for the open page.
            let ports = self.arriving.talks.iter().map(|talk| talk.met.port);
            let ports = ports.collect();
            self.arriving.done = ports;
            return false;
        }
        if self.unlock.is_open() || self.has_dialog_of_view() {
            return false;
        }
        if let Some(card) = &self.arriving.card
            && !(card.is_hidden && matches!(card.stage, Stage::Waiting(_)))
        {
            return !card.is_hidden;
        }
        let done = &self.arriving.done;
        let ports = self.arriving.talks.iter().map(|talk| talk.met.port);
        let ports: Vec<u32> = ports.filter(|port| !done.contains(port)).collect();
        let next = ports.into_iter().find(|&port| self.is_ready_for(port));
        let Some(port) = next else {
            return false;
        };
        self.begin(port, String::new());
        self.arriving.card.is_some()
    }

    /// A dialog of a view is a question too, and the first start goes on step by step.
    fn has_dialog_of_view(&self) -> bool {
        match self.view {
            View::Setup => !self.setup.is_finished || self.setup.question_key().is_some(),
            View::Devices => self.devices.question_key().is_some(),
            View::Workshop => self.workshop.question_key().is_some(),
            View::Analysis => self.analysis.question_key().is_some(),
            View::Automation | View::Chat | View::Tasks | View::Music | View::Made(_) => false,
        }
    }

    fn is_ready_for(&mut self, port: u32) -> bool {
        match self.place_of(port) {
            Place::Fine => return false,
            Place::Unreached(_) => return true,
            Place::Missing => {}
        }
        let met = self.arriving.met(port);
        met.is_some_and(|met| {
            if met.known.is_none() && !self.has_list() {
                return self.devices.desk() != DeskState::Asking;
            }
            let waits = self.guess(met) == Guess::Wait;
            !waits || met.beside_input
        })
    }

    /// The person wants this port on the card, also if it was there before. Returns false
    /// if nobody knows more about the device.
    pub(crate) fn asks_about_port(&mut self, port: u32) -> bool {
        let now = self.now;
        let mut talks = self.arriving.talks.iter_mut();
        let Some(talk) = talks.find(|talk| talk.met.port == port) else {
            return false;
        };
        talk.until = now;
        match &mut self.arriving.card {
            Some(card) if card.port == port => card.is_hidden = false,
            Some(_) => return false,
            None => {
                self.arriving.done.retain(|&one| one != port);
                self.begin(port, String::new());
            }
        }
        self.open_waiting_card();
        self.question == Some(Question::Device)
    }

    /// What the card says first about a device, and the name of the Wi-Fi for its field.
    fn propose(&self, port: u32) -> Option<(Stage, Option<Way>, String)> {
        let met = self.arriving.met(port)?;
        let guess = self.guess(met);
        // What the person chose stays chosen, for example while they open their keys.
        let card = self.arriving.card.as_ref();
        let chosen = card.filter(|card| card.port == port && card.is_chosen);
        let chosen = match chosen.map(|card| &card.way) {
            Some(Some(Way::Known(name))) => {
                let usable = self.around().usable().into_iter();
                usable.into_iter().find(|one| one.name == *name)
            }
            _ => None,
        };
        let guess = match (guess, chosen) {
            (Guess::Stay(name), _) => Guess::Stay(name),
            (_, Some(chosen)) => Guess::Use(chosen),
            (guess, None) => guess,
        };
        let is_beside = met.beside_input;
        let (stage, way) = match guess {
            // One that is in the list only needs a Wi-Fi, and nobody else for that.
            _ if met.known.is_none() && !self.has_list() => {
                (Stage::Elsewhere(self.devices.desk()), None)
            }
            Guess::Stay(name) => (Stage::Offer, Some(Way::Stay(name))),
            Guess::Use(one) if one.is_open => (Stage::Offer, Some(Way::Open(one.name))),
            _ if is_beside => (Stage::Beside, None),
            Guess::Use(one) => (Stage::Offer, Some(Way::Known(one.name))),
            Guess::Choose => (Stage::Choose, None),
            Guess::Unlock | Guess::Wait => (Stage::Unlock, None),
            Guess::Type(name) => return Some((Stage::Type, None, name)),
        };
        Some((stage, way, String::new()))
    }

    /// Asks about the device at this port from the start.
    fn begin(&mut self, port: u32, problem: String) {
        let is_open = |card: &Card| card.port == port;
        let is_open = self.arriving.card.as_ref().is_some_and(is_open);
        let (stage, way) = match self.place_of(port) {
            Place::Fine => return self.drop_card(),
            Place::Unreached(name) if !is_open => {
                let Some(device) = self.arriving.met(port).and_then(|met| met.known) else {
                    return;
                };
                self.arriving.done.push(port);
                let waiting = after::Waiting::unreached(device, self.now);
                (Stage::Waiting(waiting), Some(Way::Stay(name)))
            }
            _ => {
                let Some((stage, way, name)) = self.propose(port) else {
                    return self.drop_card();
                };
                if stage == Stage::Type {
                    self.arriving.network.set(&name);
                }
                (stage, way)
            }
        };
        let old = self.arriving.card.as_ref().filter(|_| is_open);
        let is_chosen = old.is_some_and(|old| old.is_chosen && old.way == way);
        let tag = old.filter(|_| is_chosen).and_then(|old| old.tag.clone());
        let differs = self.wifi_that_differs(port, way.as_ref());
        self.arriving.forget_secrets();
        self.arriving.card = Some(Card {
            port,
            stage,
            way,
            problem,
            is_hidden: false,
            is_chosen,
            tag,
            differs,
            has_begun: false,
        });
        self.card_says_something_else(self.focus_of_arrival());
    }

    fn go(&mut self, stage: Stage, problem: String) {
        self.arriving.forget_secrets();
        if let Some(card) = &mut self.arriving.card {
            // Whoever does something else has to hear of a question.
            card.is_hidden &= stage.goes_on();
            (card.stage, card.problem) = (stage, problem);
            self.card_says_something_else(self.focus_of_arrival());
        }
    }

    /// Nobody at the keyboard wanted this.
    fn take_card_away(&mut self) {
        if self.replaces_card() {
            self.hint = Some((not_paired(&PairingProblem::Unplugged), true));
        }
        self.drop_card();
    }

    fn drop_card(&mut self) {
        self.arriving.card = None;
        self.arriving.network.clear();
        self.arriving.forget_secrets();
        self.close_card(Question::Device);
    }

    /// The person leaves the card. What a device already does goes on.
    pub(crate) fn leave_arrival(&mut self) {
        let Some(card) = &mut self.arriving.card else {
            return;
        };
        if card.stage.goes_on() {
            card.is_hidden = true;
            self.close_card(Question::Device);
        } else {
            self.finish_card();
        }
    }

    /// This port needs no card any more.
    fn finish_card(&mut self) {
        if let Some(card) = &self.arriving.card
            && !self.arriving.done.contains(&card.port)
        {
            self.arriving.done.push(card.port);
        }
        self.drop_card();
    }
}
