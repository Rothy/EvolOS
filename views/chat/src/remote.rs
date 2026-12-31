//! What a manager of the unit wants at this computer: the card that asks, the
//! notice before a restart, a new version, and how this computer is.
//! docs/adr/0073-operate-another-evolos.md

#[cfg(test)]
mod tests;
#[cfg(test)]
mod whole_tests;

use alloc::{format, string::String, vec::Vec};
use core::{net::Ipv4Addr, time::Duration};
use evolos_elements::{
    content::Tone,
    flow::Flow,
    font::Fonts,
    paint::{Item, Rect},
    scene::{Button, Look},
};
use evolos_protocol::{
    Address, CellState, DevicesRequest, MOST_FAILED, NetworkState, PcOrder, PcState, RemoteAnswer,
    RemoteQuestion, RemoteWish, Safety, ToManager, UpdateRequest, UpdateState, What, WifiEvent,
    WifiState,
};
use evolos_setup::Effect as Request;

use crate::{
    app::{Action, App, Effect, Question},
    view::Scene,
};

/// How long an order for a new version waits until this computer has looked for one.
/// Later, a person here could have pressed the same button for something else.
const LOOKS: Duration = Duration::from_secs(120);

/// What came from the cell `devices`, and what it was told.
#[derive(Default)]
pub(crate) struct Remote {
    question: Option<RemoteQuestion>,
    restart: Option<Restart>,
    /// A new version is installed as soon as this computer has found it.
    installs_until: Option<Duration>,
    is_connected: bool,
    /// See [`outline`].
    told: Option<PcState>,
    update: UpdateState,
    wifi: WifiState,
    /// Somebody wanted to answer from another computer.
    pub needs_a_hand: bool,
    /// The storage can keep the password of a Wi-Fi for a restart from far away.
    pub keeps_wifi: bool,
}

struct Restart {
    from: String,
    at: Duration,
}

impl App {
    /// A new cell `devices` knows nothing about this computer.
    pub fn devices_connected(&mut self) {
        self.remote.is_connected = true;
        self.remote.told = None;
    }

    /// A restart that was announced still happens.
    pub(crate) fn forget_remote(&mut self) {
        self.remote.is_connected = false;
        self.remote.question = None;
        self.close_card(Question::Remote);
    }

    pub fn wifi(&mut self, event: WifiEvent) {
        if let WifiEvent::State { state, .. } = &event {
            self.remote.wifi = state.clone();
            self.note_wifi();
        }
        self.setup.wifi(event);
    }

    /// Whether this PC is in a Wi-Fi, and in which one.
    pub(crate) fn wifi_of_pc(&self) -> &WifiState {
        &self.remote.wifi
    }

    pub fn wifi_lost(&mut self) {
        self.remote.wifi = WifiState::default();
        self.setup.wifi_lost();
    }

    /// A new storage says by itself what it can keep.
    pub fn settings_connected(&mut self) {
        self.remote.keeps_wifi = false;
        self.setup.settings_connected();
    }

    pub fn updates_connected(&mut self) {
        self.forget_update();
        self.setup.updates_connected();
    }

    pub(crate) fn forget_update(&mut self) {
        self.remote.update = UpdateState::default();
        self.remote.installs_until = None;
    }

    pub(crate) fn note_update(&mut self, state: &UpdateState) {
        self.remote.update = state.clone();
        match state {
            UpdateState::Unknown | UpdateState::Checking => {}
            UpdateState::Available { .. } => {
                let until = self.remote.installs_until.take();
                if until.is_some_and(|until| self.now < until) {
                    self.ask_updates(UpdateRequest::Install);
                }
            }
            _ => self.remote.installs_until = None,
        }
    }

    /// A manager may update this computer. Often nobody has looked for a new version
    /// here yet, and nobody has to come here for that.
    pub(crate) fn update_for_manager(&mut self, request: UpdateRequest) {
        if request != UpdateRequest::Install {
            return self.ask_updates(request);
        }
        let has_to_look = match &self.remote.update {
            UpdateState::Unknown | UpdateState::Newest | UpdateState::Failed(_) => true,
            UpdateState::Checking => false,
            _ => return self.ask_updates(request),
        };
        self.remote.installs_until = Some(self.now + LOOKS);
        if has_to_look {
            self.ask_updates(UpdateRequest::Check);
        }
    }

    fn ask_updates(&mut self, request: UpdateRequest) {
        self.effects.push(Effect::Setup(Request::Updates(request)));
    }

    /// Somebody wants something here, or no longer.
    pub(crate) fn ask_for_manager(&mut self, question: Option<RemoteQuestion>) {
        let number = |question: &Option<RemoteQuestion>| question.as_ref().map(|one| one.number);
        if question.is_some() && number(&question) == number(&self.remote.question) {
            return;
        }
        self.remote.question = None;
        self.remote.needs_a_hand = false;
        self.close_card(Question::Remote);
        let Some(question) = question else {
            return;
        };
        self.tell_manager(question.number, RemoteAnswer::Seen);
        self.remote.question = Some(question);
    }

    pub(crate) fn number_of_manager(&self) -> Option<u32> {
        Some(self.remote.question.as_ref()?.number)
    }

    pub(crate) fn waits_for_manager(&self) -> bool {
        self.remote.question.is_some()
    }

    pub(crate) fn answer_manager(&mut self, agreed: bool) {
        self.close_card(Question::Remote);
        if let Some(question) = self.remote.question.take() {
            let answer = if agreed {
                RemoteAnswer::Yes
            } else {
                RemoteAnswer::No
            };
            self.tell_manager(question.number, answer);
        }
    }

    fn tell_manager(&mut self, number: u32, answer: RemoteAnswer) {
        let answer = DevicesRequest::AnswerRemote { number, answer };
        self.effects.push(Effect::Devices(answer));
    }

    /// A manager restarts this computer. The person here gets a moment to end a
    /// sentence.
    pub(crate) fn restart_for_manager(&mut self, number: u32, from: String, seconds: u16) {
        self.tell_manager(number, RemoteAnswer::Seen);
        let at = self.now + Duration::from_secs(seconds.into());
        if self.remote.restart.as_ref().is_none_or(|one| at < one.at) {
            self.remote.restart = Some(Restart { from, at });
        }
    }

    pub(crate) fn is_restarting(&self) -> bool {
        self.remote.restart.is_some()
    }

    pub(crate) fn restart_in_time(&mut self) {
        let now = self.now;
        if self.remote.restart.take_if(|one| one.at <= now).is_some() {
            self.effects
                .push(Effect::Manager(ToManager::RestartFromAfar));
        }
    }

    /// Until the notice says something else.
    pub(crate) fn rest_of_restart(&self) -> Option<Duration> {
        let left = self.remote.restart.as_ref()?.at.saturating_sub(self.now);
        let part = Duration::from_nanos(left.subsec_nanos().into());
        Some(if part.is_zero() {
            left.min(Duration::from_secs(1))
        } else {
            part
        })
    }

    /// After each connection, each change and each question for it.
    pub(crate) fn tell_state(&mut self) {
        if !self.remote.is_connected {
            return;
        }
        let state = self.own_state();
        let outline = outline(&state);
        if self.remote.told.as_ref() != Some(&outline) {
            self.remote.told = Some(outline);
            self.effects
                .push(Effect::Devices(DevicesRequest::MyState(state)));
        }
    }

    /// Also if nothing has changed, because it shows that the chat does not hang.
    pub(crate) fn tell_state_again(&mut self) {
        self.remote.told = None;
    }

    fn own_state(&self) -> PcState {
        let failed = self.cells.iter();
        let failed = failed.filter(|cell| cell.state == CellState::Failed);
        PcState {
            update: self.remote.update.clone(),
            failed: failed
                .map(|cell| cell.name.clone())
                .take(MOST_FAILED)
                .collect(),
            seconds: self.now.as_secs().try_into().unwrap_or(u32::MAX),
            comes_back: self.comes_back(),
        }
    }

    /// Whether it is in its networks again after a restart from far away, with nobody
    /// here. The keys are closed then, so the password of the Wi-Fi in use has to go
    /// through them to the storage first. Each start asks again before it joins an open
    /// network. Nobody knows here which network the managers are in, so a cable helps
    /// only if it leads into the one of the Wi-Fi.
    pub(crate) fn comes_back(&self) -> bool {
        let lines = self.setup.network.iter();
        let in_use = lines.filter(|line| line.address.is_some());
        let is_wireless = |line: &&NetworkState| line.card.is_some_and(|card| card.wireless);
        let (wifis, cables): (Vec<_>, Vec<_>) = in_use.partition(is_wireless);
        let has_cable = cables
            .iter()
            .any(|cable| wifis.iter().all(|wifi| network(cable) == network(wifi)));
        let has_keys = || {
            let mut failed = self.cells.iter().filter(|it| it.state == CellState::Failed);
            failed.all(|cell| cell.name != "keys")
        };
        let finds_wifi = match self.remote.wifi {
            WifiState::Joined { safety, .. } => {
                let has_password = matches!(safety, Safety::Wpa2 | Safety::Wpa3);
                has_password && self.remote.keeps_wifi && has_keys()
            }
            _ => true,
        };
        has_cable || finds_wifi
    }

    pub(crate) fn draw_remote_question(&mut self, scene: &mut Scene) {
        let mut scroll = core::mem::take(&mut self.sharing.scroll);
        if let Some(question) = &self.remote.question {
            let from = &question.from[..];
            let (title, text) = match (question.wish, from) {
                (RemoteWish::Order(PcOrder::Install), "") => (
                    "May the EvolOS that started the unit install a new version here?".into(),
                    LOADS,
                ),
                (RemoteWish::Order(PcOrder::Install), _) => {
                    (format!("May {from} install a new version here?"), LOADS)
                }
                (RemoteWish::Session(What::Operate), "") => (
                    "May the EvolOS that started the unit operate this computer?".into(),
                    OPERATES,
                ),
                (RemoteWish::Session(What::Operate), _) => {
                    (format!("May {from} operate this computer?"), OPERATES)
                }
                (RemoteWish::Session(What::See), "") => (
                    "May the EvolOS that started the unit see this screen?".into(),
                    SEES,
                ),
                (RemoteWish::Session(What::See), _) => {
                    (format!("May {from} see this screen?"), SEES)
                }
                (_, "") => (
                    "May the EvolOS that started the unit restart this computer?".into(),
                    NOT_SAVED,
                ),
                _ => (format!("May {from} restart this computer?"), NOT_SAVED),
            };
            let needs_a_hand = self.remote.needs_a_hand;
            let has_end = question.seconds.is_some();
            let yes = match question.wish {
                RemoteWish::Session(_) => "Yes, this time",
                RemoteWish::Order(_) => "Yes",
            };
            let buttons = [
                Button::new(Some(Action::Cancel), "No", Look::Outlined),
                Button::new(Some(Action::Agree), yes, Look::Strong),
            ];
            scene.dialog(&title, &mut scroll, |scene, at| {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.body(at, text));
                if has_end {
                    flow.add(|at| scene.note(at, "If nobody answers, this counts as no."));
                }
                if needs_a_hand {
                    flow.add(|at| scene.alert(at, Tone::Warning, "", ONLY_HERE));
                }
                flow.add(|at| scene.buttons(at, &buttons));
                flow.height()
            });
            self.card_is_drawn();
        }
        self.sharing.scroll = scroll;
    }

    /// On top of everything, also of the question for the passphrase: this computer
    /// restarts in a moment, whatever is open.
    pub(crate) fn draw_notice(&self, fonts: &mut Fonts) -> Vec<Item> {
        if !self.is_restarting() {
            return Vec::new();
        }
        let mut scene = self.scene(fonts, Rect::new(0, 0, self.size.0, self.size.1));
        self.draw_restart(&mut scene);
        scene.finish().items
    }

    fn draw_restart(&self, scene: &mut Scene) {
        let Some(Restart { from, at }) = &self.remote.restart else {
            return;
        };
        let left = at.saturating_sub(self.now);
        let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
        let text = match (seconds, &from[..]) {
            (0 | 1, "") => {
                format!("The EvolOS that started the unit restarts this computer now. {NOT_SAVED}")
            }
            (0 | 1, _) => format!("{from} restarts this computer now. {NOT_SAVED}"),
            (_, "") => format!(
                "The EvolOS that started the unit restarts this computer in {seconds} seconds. \
                 {NOT_SAVED}"
            ),
            _ => format!("{from} restarts this computer in {seconds} seconds. {NOT_SAVED}"),
        };
        scene.toast(Tone::Warning, &text, None);
    }
}

const LOADS: &str = "You can go on working while it loads.";
const SEES: &str = "It sees everything that you see here, until you stop it. Agree only if you expect \
                    this.";
const OPERATES: &str = "It sees this screen and can do everything that you can do here. Agree \
                        only if you expect this.";
const ONLY_HERE: &str = "Only somebody who sits at this computer can agree to this.";
const NOT_SAVED: &str = "What is not saved gets lost.";

/// Two lines with the same one lead into the same network.
fn network(line: &NetworkState) -> Option<(u32, u8, Option<Ipv4Addr>)> {
    let Address { ip, prefix } = line.address?;
    let hosts = u32::MAX.checked_shr(prefix.into()).unwrap_or(0);
    Some((ip.to_bits() & !hosts, prefix, line.router))
}

/// What makes a difference. The time counts on by itself, and a version that loads
/// says each percent only once.
fn outline(state: &PcState) -> PcState {
    let mut state = PcState {
        seconds: 0,
        ..state.clone()
    };
    if let UpdateState::Loading { done, bytes, .. } = &mut state.update {
        *done = (u128::from(*done) * 100 / u128::from((*bytes).max(1))) as u64;
        *bytes = 0;
    }
    state
}
