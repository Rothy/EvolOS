//! The card for a device that was just plugged in: one yes pairs it and gives it the
//! Wi-Fi. The passwords stay in the file of keys, and this program never sees one that
//! nobody typed here.

mod after;
#[cfg(test)]
mod card_tests;
mod guess;
mod input;
#[cfg(test)]
mod steps_tests;
#[cfg(test)]
pub(crate) mod tests;
mod view;
mod words;

use alloc::{string::String, vec::Vec};
use core::time::Duration;
use evolos_device::{Access, Link, NetworkProblem, PublicKey};
use evolos_devices_view::{access, not_paired};
use evolos_elements::editor::Editor;
use evolos_protocol::{
    DevicesEvent, DevicesRequest, KeysEvent, KeysRequest, KeysState, KnownWifi, MAX_NETWORKS, Met,
    PairWifi, PairingProblem, UnitInfo,
};
use evolos_setup::{Effect as Request, LONGEST_PASSPHRASE, Section, key_of};

use crate::app::{App, Effect, Question, View};
use guess::{Around, Guess, Usable};

/// The cell `keys` can be busy for seconds while it opens the file.
const LETS: Duration = Duration::from_secs(60);

/// What a person can do on the card, besides agreeing and leaving it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    OtherWifi,
    /// One of the networks that EvolOS knows.
    Choose(usize),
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
    /// Another manager has the devices.
    Elsewhere,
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
}

pub(crate) struct Arriving {
    /// The newest talk with the device at each port.
    met: Vec<Met>,
    /// The ports that need no card any more.
    done: Vec<u32>,
    networks: Vec<KnownWifi>,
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
            met: Vec::new(),
            done: Vec::new(),
            networks: Vec::new(),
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
        self.done.contains(&port)
    }

    fn met(&self, port: u32) -> Option<&Met> {
        self.met.iter().find(|met| met.port == port)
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
            Stage::Elsewhere => (5, String::new()),
            // The card says the same in both.
            Stage::Letting { .. } | Stage::Pairing { .. } => (6, String::new()),
            Stage::Failed => (7, String::new()),
            Stage::Waiting(waiting) => (8, waiting.key()),
            Stage::Works { value, .. } => (9, value.clone()),
        };
        let met = self.met(card.port).map(shown);
        let way = card.way.as_ref().map(Way::name);
        key_of(&(card.port, stage, way, &card.problem, met))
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
            DevicesEvent::Pairing { id, .. } if self.is_pairing(*id) => return true,
            DevicesEvent::Paired { id, device } if self.is_pairing(*id) => {
                self.is_paired(*device);
                return true;
            }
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
        let arriving = &mut self.arriving;
        let old = arriving.met(port).map(shown);
        let is_other = old != Some(shown(&met));
        arriving.met.retain(|one| one.port != port);
        arriving.met.push(met);
        let stage = arriving.card.as_ref().filter(|card| card.port == port);
        match stage.map(|card| &card.stage) {
            // The answer to what the person agreed to comes later.
            Some(Stage::Pairing { .. } | Stage::Waiting(_) | Stage::Works { .. }) => {}
            Some(_) if is_other => self.begin(port, String::new()),
            Some(_) => {}
            None => _ = self.is_in_its_place(port),
        }
    }

    /// Whether the device is in the list and in its network, so nobody has to do anything.
    fn is_in_its_place(&mut self, port: u32) -> bool {
        let Some(met) = self.arriving.met(port) else {
            return false;
        };
        let Some(key) = met.known else {
            return false;
        };
        let is_there = match met.network.link {
            Link::Connected { .. } => true,
            Link::Connecting(None) => self.devices.is_connected(key),
            Link::Off | Link::Connecting(Some(_)) => false,
        };
        let name = self.devices.name_of(key).filter(|_| is_there);
        let Some(hint) = name.map(words::in_the_list) else {
            return false;
        };
        if !self.arriving.done.contains(&port) {
            self.arriving.done.push(port);
            self.hint = Some((hint, false));
        }
        true
    }

    fn unplugged(&mut self, port: u32) {
        self.arriving.met.retain(|met| met.port != port);
        self.arriving.done.retain(|&one| one != port);
        let card = self.arriving.card.as_ref().filter(|card| card.port == port);
        // A paired device needs the cable only for power, and what is being paired gets an
        // answer.
        if card.is_some_and(|card| {
            let stage = &card.stage;
            !matches!(
                stage,
                Stage::Pairing { .. } | Stage::Waiting(_) | Stage::Works { .. }
            )
        }) {
            self.take_card_away();
        }
    }

    /// Everything that was plugged in comes again with a new cell.
    pub(crate) fn forget_arrivals(&mut self) {
        self.arriving.met.clear();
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
            KeysEvent::Let { id, is_let } => self.is_let(*id, *is_let),
            _ => {}
        }
        let is_state = matches!(event, KeysEvent::State(_));
        self.setup.keys(event);
        if is_state {
            self.keys_may_be_open();
        }
    }

    pub fn keys_lost(&mut self) {
        self.setup.keys_lost();
        self.arriving.networks.clear();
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
            Some(Way::Known(name)) if is_let => self.pair(PairWifi::Known(name.clone())),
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
            keys: self.setup.keys.state,
        }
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
            PairingProblem::Passive => self.go(Stage::Elsewhere, String::new()),
            PairingProblem::Changed => self.begin(port, not_paired(problem)),
            PairingProblem::NoNetwork => {
                self.go(Stage::Failed, words::NOT_IN_ITS_WIFI.into());
            }
            PairingProblem::Network(NetworkProblem::Password) => {
                let around = self.around();
                if around.is_mine(&name) && !around.is_own(&name) && !self.is_direct() {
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
        if self.asks_for_helper() {
            // What is connected now measures for the open page, and stays a helper.
            let ports = self.arriving.met.iter().map(|met| met.port).collect();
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
        let ports = self.arriving.met.iter().map(|met| met.port);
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
        if self.is_in_its_place(port) {
            return false;
        }
        let met = self.arriving.met(port);
        met.is_some_and(|met| {
            let waits = self.around().guess(&met.network) == Guess::Wait;
            !waits || met.beside_input || self.is_passive()
        })
    }

    fn is_passive(&self) -> bool {
        self.devices.unit().is_some_and(UnitInfo::is_passive)
    }

    /// Asks about the device at this port from the start.
    fn begin(&mut self, port: u32, problem: String) {
        if self.is_in_its_place(port) {
            return self.drop_card();
        }
        let Some(met) = self.arriving.met(port) else {
            return self.drop_card();
        };
        let guess = self.around().guess(&met.network);
        // What the person chose stays chosen, for example while they open their keys.
        let chosen = self.arriving.card.as_ref().filter(|card| card.port == port);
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
            _ if self.is_passive() => (Stage::Elsewhere, None),
            Guess::Stay(name) => (Stage::Offer, Some(Way::Stay(name))),
            Guess::Use(one) if one.is_open => (Stage::Offer, Some(Way::Open(one.name))),
            _ if is_beside => (Stage::Beside, None),
            Guess::Use(one) => (Stage::Offer, Some(Way::Known(one.name))),
            Guess::Choose => (Stage::Choose, None),
            Guess::Unlock | Guess::Wait => (Stage::Unlock, None),
            Guess::Type(name) => {
                self.arriving.network.set(&name);
                (Stage::Type, None)
            }
        };
        self.arriving.forget_secrets();
        self.arriving.card = Some(Card {
            port,
            stage,
            way,
            problem,
            is_hidden: false,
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
        if self.writes_on_card() {
            self.notice_later();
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

/// What the person wants.
impl App {
    /// The button that agrees.
    pub(crate) fn agree_to_arrival(&mut self) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        match (&card.stage, card.way.clone()) {
            (Stage::Offer | Stage::Failed, Some(way)) => match way {
                Way::Known(name) => self.let_devices(name, None),
                Way::Stay(_) => self.pair(PairWifi::Keep),
                Way::Open(name) => {
                    if let Ok(access) = access(&name, "") {
                        self.pair(PairWifi::Typed(access));
                    }
                }
                Way::Direct(name) => {
                    self.arriving.network.set(&name);
                    self.go(Stage::Type, String::new());
                }
            },
            (Stage::Type, _) => self.use_typed(),
            (Stage::Unlock, _) => {
                let passphrase = self.arriving.passphrase.text();
                if self.setup.keys.can_try() && !passphrase.is_empty() {
                    self.arriving.passphrase.clear();
                    self.setup.try_passphrase(passphrase);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn act_on_arrival(&mut self, act: Act) {
        let is_beside = self.is_beside_input();
        match act {
            Act::OtherWifi if is_beside => self.go(Stage::Type, String::new()),
            Act::OtherWifi => {
                let is_unlocking = self.is_at(&Stage::Unlock);
                let stage = if !self.around().usable().is_empty() {
                    Stage::Choose
                } else if self.setup.keys.state == KeysState::Locked && !is_unlocking {
                    Stage::Unlock
                } else {
                    Stage::Type
                };
                self.go(stage, String::new());
            }
            Act::Choose(place) => {
                if let Some(Usable { name, is_open }) =
                    self.around().usable().into_iter().nth(place)
                    && let Some(card) = &mut self.arriving.card
                {
                    let way = if is_open { Way::Open } else { Way::Known };
                    card.way = Some(way(name));
                    self.go(Stage::Offer, String::new());
                }
            }
            Act::Type => {
                self.arriving.network.clear();
                self.go(Stage::Type, String::new());
            }
            Act::Unlock => self.go(Stage::Unlock, String::new()),
            Act::Write(field) => self.write_in(field),
            Act::Stop => {
                self.tell_devices_about_arrival(DevicesRequest::StopPairing);
                self.finish_card();
            }
            Act::Show => self.show_arrived(),
            Act::Save => {
                self.finish_card();
                self.open(Section::Network);
            }
        }
    }

    fn is_at(&self, stage: &Stage) -> bool {
        let card = self.arriving.card.as_ref();
        card.is_some_and(|card| card.stage == *stage)
    }

    /// Whether the keys must not give this device a password.
    fn is_beside_input(&self) -> bool {
        let Some(card) = &self.arriving.card else {
            return false;
        };
        let met = self.arriving.met(card.port);
        card.stage == Stage::Beside || met.is_some_and(|met| met.beside_input)
    }

    /// Checks what was typed, and forgets the password at once.
    fn use_typed(&mut self) {
        let name = self.arriving.network.text();
        if self.around().is_only_wpa3(&name) {
            return self.complain(words::only_wpa3(&name));
        }
        let password = self.arriving.password.text();
        let access = match access(&name, &password) {
            Ok(access) => access,
            Err(problem) => return self.complain(problem),
        };
        self.arriving.password.clear();
        let is_beside = self.is_beside_input();
        let Some(card) = &mut self.arriving.card else {
            return;
        };
        let Access {
            password: typed, ..
        } = &access;
        if typed.0.is_empty() {
            card.way = Some(Way::Open(name));
            self.pair(PairWifi::Typed(access));
        } else if is_beside {
            card.way = Some(Way::Direct(name));
            self.pair(PairWifi::Typed(access));
        } else {
            card.way = Some(Way::Known(name.clone()));
            self.let_devices(name, Some(password));
        }
    }

    /// Something typed cannot be right. It stays there.
    fn complain(&mut self, problem: String) {
        if let Some(card) = &mut self.arriving.card {
            card.problem = problem;
        }
    }

    /// The keys give the password to the devices after this.
    fn let_devices(&mut self, name: String, password: Option<String>) {
        if self.setup.keys.state == KeysState::Unknown {
            // Nobody is there who could answer.
            return;
        }
        let id = self.next_order();
        let request = KeysRequest::LetDevices { id, name, password };
        self.effects.push(Effect::Setup(Request::Keys(request)));
        let until = self.now + LETS;
        self.go(Stage::Letting { id, until }, String::new());
    }

    fn pair(&mut self, wifi: PairWifi) {
        let port = self.arriving.card.as_ref().map(|card| card.port);
        let Some(met) = port.and_then(|port| self.arriving.met(port)) else {
            return self.drop_card();
        };
        let (port, met, is_known) = (met.port, met.number, met.known.is_some());
        let id = self.next_order();
        let request = if is_known {
            DevicesRequest::Rejoin {
                id,
                port,
                wifi,
                met,
            }
        } else {
            DevicesRequest::Pair {
                id,
                port,
                name: None,
                wifi,
                met: Some(met),
            }
        };
        self.tell_devices_about_arrival(request);
        self.go(Stage::Pairing { id }, String::new());
    }

    fn tell_devices_about_arrival(&mut self, request: DevicesRequest) {
        self.effects.push(Effect::Devices(request));
    }
}
