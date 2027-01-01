//! What a person does with the card, and what leaves the chat for it.

use alloc::string::String;
use evolos_device::Access;
use evolos_devices_view::{Action as Change, WifiAct, access};
use evolos_protocol::{DeskState, DevicesRequest, KeysRequest, KeysState, PairWifi};
use evolos_setup::{Effect as Request, Section};

use super::{Act, LETS, Stage, Way, guess::Usable, words};
use crate::app::{App, Effect, View};

impl App {
    /// The button that agrees.
    pub(crate) fn agree_to_arrival(&mut self) {
        let Some(card) = &self.arriving.card else {
            return;
        };
        let port = card.port;
        match (card.stage.clone(), card.way.clone()) {
            // What this PC knows about it can be newer than the card.
            (Stage::Offer | Stage::Failed, Some(Way::Known(name) | Way::Open(name)))
                if self.around().is_joining(&name) || self.refuses(&name) => {}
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
            (Stage::Elsewhere(_), _) => match self.propose(port) {
                Some((Stage::Elsewhere(desk), ..)) => {
                    let is_asking = desk == DeskState::Asking;
                    let problem = if is_asking { "" } else { words::STILL_AWAY };
                    self.go(Stage::Elsewhere(desk), problem.into());
                }
                _ => self.begin(port, String::new()),
            },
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
                    card.is_chosen = true;
                    card.tag = None;
                    self.go(Stage::Offer, String::new());
                }
            }
            Act::Group(place) => self.choose_group(place),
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
            Act::Rules => {
                self.arriving.later = self.arriving.card.as_ref().map(|card| card.port);
                self.finish_card();
                self.show(View::Devices);
                self.devices.act(Change::Wifi(WifiAct::Open));
            }
            Act::Keeper => {
                let keeper = self.keeper().map(|keeper| keeper.key);
                self.finish_card();
                self.show(View::Devices);
                self.devices.act(Change::Back);
                keeper
                    .into_iter()
                    .for_each(|key| self.devices.act(Change::AskManager(key)));
            }
            Act::Save => {
                self.finish_card();
                self.open(Section::Network);
            }
        }
    }

    pub(super) fn is_at(&self, stage: &Stage) -> bool {
        let card = self.arriving.card.as_ref();
        card.is_some_and(|card| card.stage == *stage)
    }

    /// Whether the keys must not give this device a password.
    pub(super) fn is_beside_input(&self) -> bool {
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
        if self.around().is_joining(&name) {
            return self.complain(words::is_joining(&name));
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
        card.is_chosen = true;
        // The tag belongs to the Wi-Fi that was chosen with it.
        let is_same = card.way.as_ref().is_some_and(|way| way.name() == name);
        card.tag = card.tag.take().filter(|_| is_same);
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

    pub(super) fn pair(&mut self, wifi: PairWifi) {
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
        if let Some(card) = &mut self.arriving.card {
            card.has_begun = false;
        }
        self.go(Stage::Pairing { id }, String::new());
    }

    fn tell_devices_about_arrival(&mut self, request: DevicesRequest) {
        self.effects.push(Effect::Devices(request));
    }
}
