//! The Wi-Fi networks nearby, and the way into one of them.

mod keep;

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    editor::Editor,
    field::Field as Words,
    flow::{At, Flow},
    list::Entry,
    scene::{Button, Look},
};
use evolos_protocol::{
    MAX_NETWORKS, MAX_WIFI_PASSWORD, Safety, WifiEvent, WifiKey, WifiNetwork, WifiProblem,
    WifiRequest, WifiState,
};

use crate::{Action, Effect, Field, LONGEST_PASSPHRASE, Section, Setup, state::Question};

type Scene<'a> = evolos_elements::scene::Scene<'a, Action>;

const INDENT: i32 = 14;

pub(crate) struct Wifi {
    state: WifiState,
    is_looking: bool,
    networks: Vec<WifiNetwork>,
    /// Parts of the next list.
    arriving: Vec<WifiNetwork>,
    /// The network with its details below. It stays when it is out of reach.
    chosen: Option<WifiNetwork>,
    /// The password that was just tried does not fit.
    pub(crate) is_wrong: bool,
    pub(crate) password: Editor,
    /// Of a file for the keys that does not exist yet.
    pub(crate) new_passphrase: Editor,
    /// This field should be in view.
    pub(crate) seeks_field: Option<Field>,
}

impl Default for Wifi {
    fn default() -> Self {
        Wifi {
            state: WifiState::default(),
            is_looking: false,
            networks: Vec::new(),
            arriving: Vec::new(),
            chosen: None,
            is_wrong: false,
            password: Editor::secret(MAX_WIFI_PASSWORD),
            new_passphrase: Editor::line(LONGEST_PASSPHRASE),
            seeks_field: None,
        }
    }
}

impl Wifi {
    pub(crate) fn has_card(&self) -> bool {
        !matches!(self.state, WifiState::NoCard | WifiState::Broken(_))
    }

    /// In the order of [`Action::ChooseWifi`].
    pub(crate) fn shown(&self) -> impl Iterator<Item = &WifiNetwork> {
        let is_gone = |one: &&WifiNetwork| self.networks.iter().all(|it| it.name != one.name);
        let gone = self.chosen.as_ref().filter(is_gone);
        self.networks.iter().chain(gone)
    }

    /// Of the network with this place in the list.
    pub(crate) fn name_at(&self, place: usize) -> Option<&str> {
        self.shown().nth(place).map(|it| it.name.as_str())
    }

    /// Of the chosen one, and of the one in use.
    pub(crate) fn names(&self) -> [Option<&str>; 2] {
        let in_use = match &self.state {
            WifiState::Joining(name) | WifiState::Joined { name, .. } => Some(name.as_str()),
            _ => None,
        };
        [self.chosen.as_ref().map(|it| it.name.as_str()), in_use]
    }

    pub(crate) fn place(&self, name: &str) -> Option<usize> {
        self.shown().position(|it| it.name == name)
    }

    pub(crate) fn is_chosen(&self, name: &str) -> bool {
        self.chosen.as_ref().is_some_and(|it| it.name == name)
    }

    /// Forgets what somebody began to write.
    pub(crate) fn close(&mut self) {
        self.chosen = None;
        self.is_wrong = false;
        self.seeks_field = None;
        self.password.clear();
        self.new_passphrase.clear();
    }

    /// Whether the password that EvolOS has is the wrong one.
    fn is_refused(&self, name: &str) -> bool {
        matches!(&self.state, WifiState::Failed { name: failed, problem: WifiProblem::WrongPassword }
            if failed == name)
    }

    fn needs_password(&self, network: &WifiNetwork) -> bool {
        let has_one = matches!(network.safety, Safety::Wpa2 | Safety::Wpa3);
        has_one && (!network.known || self.is_refused(&network.name))
    }

    pub(crate) fn is_joined(&self, name: &str) -> bool {
        matches!(&self.state, WifiState::Joined { name: joined, .. } if joined == name)
    }

    /// What is known about the chosen network may have changed.
    fn update_chosen(&mut self) {
        let Some(chosen) = &self.chosen else {
            return;
        };
        let Some(now) = self.networks.iter().find(|it| it.name == chosen.name) else {
            return;
        };
        if now.safety != chosen.safety || now.known != chosen.known && !self.needs_password(now) {
            self.close();
        } else {
            self.chosen = Some(now.clone());
        }
    }

    fn badge(&self, name: &str) -> Option<(Tone, &'static str)> {
        match &self.state {
            WifiState::Joined { .. } if self.is_joined(name) => Some((Tone::Success, "Connected")),
            WifiState::Joining(joining) if joining == name => Some((Tone::Info, "Connecting")),
            _ => None,
        }
    }
}

impl Setup {
    pub fn wifi_lost(&mut self) {
        self.wifi = Wifi::default();
        self.forget_wifi();
    }

    pub fn wifi(&mut self, event: WifiEvent) {
        match event {
            WifiEvent::State { state, looking } => self.wifi_state(state, looking),
            WifiEvent::Networks { networks, last } => {
                let room = MAX_NETWORKS.saturating_sub(self.wifi.arriving.len());
                self.wifi.arriving.extend(networks.into_iter().take(room));
                if last {
                    let before = self.wifi.shown().map(|it| it.name.clone()).collect();
                    self.wifi.networks = take(&mut self.wifi.arriving);
                    self.wifi.update_chosen();
                    self.renumber_wifi(before);
                }
            }
        }
    }

    fn wifi_state(&mut self, state: WifiState, looking: bool) {
        let had_card = self.wifi.has_card();
        let is_new = self.wifi.state != state;
        self.wifi.state = state;
        self.wifi.is_looking = looking;
        if !self.wifi.has_card() {
            self.wifi.close();
            self.wifi.networks.clear();
            return self.forget_wifi();
        }
        if !had_card {
            self.enter_wifi();
        }
        match &self.wifi.state {
            WifiState::Joining(name) | WifiState::Joined { name, .. }
                if self.wifi.is_chosen(name) =>
            {
                self.wifi.close();
                self.forget_wifi();
            }
            WifiState::Failed {
                name,
                problem: WifiProblem::WrongPassword,
            } if is_new && self.wifi.chosen.is_none() => {
                let network = self.wifi.networks.iter().find(|it| it.name == *name);
                self.wifi.chosen = network.cloned();
                self.wifi.is_wrong = network.is_some();
                let is_free = self.focus.is_none() && self.question.is_none();
                if self.wifi.is_wrong && is_free && self.section == Section::Network {
                    self.write_wifi_password();
                }
            }
            _ => {}
        }
    }

    /// The section with the networks is open now.
    pub(crate) fn enter_wifi(&mut self) {
        if self.section == Section::Network {
            self.look_for_wifi();
        }
    }

    pub fn look_for_wifi(&mut self) {
        if self.wifi.has_card() && !self.wifi.is_looking {
            self.effects.push(Effect::Wifi(WifiRequest::Look));
        }
    }

    /// Nothing that belongs to Wi-Fi can be chosen any more.
    fn forget_wifi(&mut self) {
        if matches!(self.question, Some(Question::OpenNetwork(_))) {
            self.question = None;
        }
        self.renumber_wifi(Vec::new());
        let secret = [Field::WifiPassword, Field::NewPassphrase].map(Action::Write);
        if self.focus.is_some_and(|focus| secret.contains(&focus)) {
            self.focus = None;
        }
    }

    /// The same network may have another number in the new list.
    fn renumber_wifi(&mut self, before: Vec<String>) {
        let wifi = &self.wifi;
        let moved = |action: Action| match action {
            Action::ChooseWifi(place) => {
                let name = before.get(place)?;
                wifi.place(name).map(Action::ChooseWifi)
            }
            action => Some(action),
        };
        self.focus = self.focus.and_then(moved);
        self.hover = self.hover.and_then(moved);
        self.pressed = self.pressed.and_then(moved);
        self.hits.clear();
        self.stops.clear();
    }

    /// The next key already belongs to the field, even before it is drawn.
    fn write_wifi_password(&mut self) {
        self.focus = Some(Action::Write(Field::WifiPassword));
        self.wifi.seeks_field = Some(Field::WifiPassword);
    }

    fn can_choose(&self, network: &WifiNetwork) -> bool {
        !self.wifi.is_joined(&network.name)
    }

    pub(crate) fn choose_wifi(&mut self, place: usize) {
        let Some(network) = self.wifi.shown().nth(place).cloned() else {
            return;
        };
        if !self.can_choose(&network) {
            return;
        }
        let was_chosen = self.wifi.is_chosen(&network.name);
        self.wifi.close();
        let needs_password = self.wifi.needs_password(&network);
        if !network.safety.can_join() || needs_password {
            if !was_chosen {
                self.wifi.chosen = Some(network);
                if needs_password {
                    self.write_wifi_password();
                }
            }
        } else if network.known {
            self.join_wifi(network.name, WifiKey::Known);
        } else {
            self.ask(Question::OpenNetwork(network.name));
        }
    }

    pub(crate) fn can_join_wifi(&self) -> bool {
        let chosen = self.wifi.chosen.as_ref();
        let length = self.wifi.password.text().len();
        chosen.is_some_and(|it| self.wifi.needs_password(it))
            && (1..=MAX_WIFI_PASSWORD).contains(&length)
    }

    pub(crate) fn join_chosen_wifi(&mut self) {
        if !self.can_join_wifi() {
            return;
        }
        let password = self.wifi.password.text();
        let chosen = self.wifi.chosen.take();
        self.wifi.close();
        self.focus = None;
        if let Some(network) = chosen {
            self.join_wifi(network.name, WifiKey::Password(password));
        }
    }

    pub(crate) fn join_wifi(&mut self, name: String, key: WifiKey) {
        self.wifi.state = WifiState::Joining(name.clone());
        let request = WifiRequest::Join { name, key };
        self.effects.push(Effect::Wifi(request));
    }

    /// Only a PC with a Wi-Fi card shows all of this.
    pub(crate) fn draw_wifi(&mut self, scene: &mut Scene, flow: &mut Flow, is_operated: bool) {
        let told = self.network.first().and_then(|it| it.problem.as_ref());
        match &self.wifi.state {
            // Without a card, a password for devices can still wait to be saved.
            WifiState::NoCard => return self.draw_keeping_alone(scene, flow),
            WifiState::Broken(problem) if told == Some(problem) => {
                return self.draw_keeping_alone(scene, flow);
            }
            _ => flow.apart(|at| scene.heading(at, 3, "Wi-Fi")),
        }
        if let WifiState::Broken(problem) = &self.wifi.state {
            let title = "The Wi-Fi card does not work";
            let text = format!("The card {problem}.");
            flow.near(|at| scene.alert(at, Tone::Warning, title, &text));
            return self.draw_keeping(scene, flow);
        }
        let mut can_leave = None;
        match &self.wifi.state {
            WifiState::Joined { name, .. } => {
                can_leave = Some("Disconnect");
                let text = format!("This PC is connected to {name}.");
                flow.near(|at| scene.body(at, &text));
            }
            WifiState::Joining(name) => {
                can_leave = Some("Stop connecting");
                let text = format!("Connecting to {name}. This takes a few seconds.");
                flow.near(|at| scene.body(at, &text));
            }
            WifiState::Failed { name, problem }
                if !(self.wifi.is_chosen(name) && *problem == WifiProblem::WrongPassword) =>
            {
                let (title, text) = explain(name, *problem);
                flow.near(|at| scene.alert(at, Tone::Warning, &title, &text));
            }
            _ if self.wifi.shown().next().is_some() => {}
            _ => {
                let text = match self.wifi.is_looking {
                    true => "Looking for networks nearby. This takes a few seconds.",
                    false => {
                        "No network was found. Move closer to your router, and check that it is on."
                    }
                };
                flow.near(|at| scene.body(at, text));
            }
        }
        self.draw_keeping(scene, flow);
        let look = match self.wifi.is_looking {
            true => outlined(None, "Looking"),
            false => outlined(Some(Action::LookForWifi), "Look for networks"),
        };
        let leave = can_leave.map(|label| outlined(Some(Action::LeaveWifi), label));
        let buttons: Vec<Button<Action>> = [look].into_iter().chain(leave).collect();
        flow.add(|at| scene.buttons(at, &buttons));
        if is_operated && matches!(self.wifi.state, WifiState::Joined { .. }) {
            let text = "If you disconnect, this computer stays out of the Wi-Fi until somebody \
                        connects it again. Without a cable, nobody can do that from elsewhere.";
            flow.near(|at| scene.alert(at, Tone::Warning, "", text));
        }
        self.draw_wifi_list(scene, flow);
    }

    fn draw_wifi_list(&mut self, scene: &mut Scene, flow: &mut Flow) {
        let networks: Vec<WifiNetwork> = self.wifi.shown().cloned().collect();
        let entries: Vec<Entry<Action>> = networks
            .iter()
            .enumerate()
            .map(|(place, network)| Entry {
                title: &network.name,
                detail: about(network),
                trailing: signal(network.signal),
                badge: self.wifi.badge(&network.name),
                action: self
                    .can_choose(network)
                    .then_some(Action::ChooseWifi(place)),
                ..Entry::default()
            })
            .collect();
        let chosen = networks.iter().position(|it| self.wifi.is_chosen(&it.name));
        let Some(chosen) = chosen else {
            flow.add(|at| scene.list(at, &entries));
            return;
        };
        let (before, after) = entries.split_at(chosen + 1);
        flow.add(|at| scene.list(at, before));
        flow.near(|at| {
            let inner = At::new(at.x + INDENT, at.y, at.width - 2 * INDENT);
            self.draw_chosen_wifi(scene, inner, networks[chosen].safety)
        });
        if !after.is_empty() {
            flow.add(|at| scene.list(at, after));
        }
    }

    fn draw_chosen_wifi(&mut self, scene: &mut Scene, at: At, safety: Safety) -> i32 {
        let mut flow = Flow::new(at);
        if let Some((title, text)) = why_not(safety) {
            flow.add(|at| scene.alert(at, Tone::Warning, title, text));
            return flow.height();
        }
        let error = match self.wifi.is_wrong {
            true => "That password is not right. Check the keyboard layout too.",
            false => "",
        };
        let words = Words {
            label: "Password",
            placeholder: "",
            error,
        };
        let mut password = take(&mut self.wifi.password);
        let write = Some(Action::Write(Field::WifiPassword));
        flow.add(|at| scene.field(at, &words, &mut password, write));
        self.wifi.password = password;
        let join = self.can_join_wifi().then_some(Action::JoinWifi);
        flow.add(|at| scene.buttons(at, &[Button::new(join, "Connect", Look::Strong)]));
        flow.add(|at| scene.note(at, self.keep_promise()));
        flow.height()
    }
}

/// What a person agrees to before EvolOS joins a network without a password.
pub(crate) fn open_question(name: &str) -> (String, String, String, Look) {
    let text = "This network is open, so everybody nearby can listen. Encrypted websites stay \
                private, but others can see which ones you visit.";
    let title = format!("Connect to {name}?");
    (title, text.into(), "Connect anyway".into(), Look::Strong)
}

fn about(network: &WifiNetwork) -> &'static str {
    match network.safety {
        Safety::Wpa3 | Safety::Wpa2 if network.known => "EvolOS knows the password",
        Safety::Wpa3 | Safety::Wpa2 => "Protected with a password",
        Safety::Open => "Open: everybody nearby can listen",
        Safety::Broken => "Protection is broken",
        Safety::Company => "Asks for a user name",
        Safety::Unknown => "Not supported yet",
    }
}

fn signal(strength: i8) -> &'static str {
    match strength {
        -60.. => "Strong signal",
        -72.. => "Good signal",
        _ => "Weak signal",
    }
}

/// Why nobody can join a network like this.
fn why_not(safety: Safety) -> Option<(&'static str, &'static str)> {
    match safety {
        Safety::Wpa3 | Safety::Wpa2 | Safety::Open => None,
        Safety::Broken => Some((
            "This network is not safe",
            "It uses WEP or the old WPA. Both are broken, so everybody nearby could read along. \
             Choose WPA2 or WPA3 in the settings of the router.",
        )),
        Safety::Company => Some((
            "This network asks for a user name",
            "EvolOS cannot answer that yet. Ask for a network with only a password, such as one \
             for guests.",
        )),
        Safety::Unknown => Some((
            "EvolOS does not know how this network is protected",
            "Choose WPA2 or WPA3 in the settings of the router.",
        )),
    }
}

fn explain(name: &str, problem: WifiProblem) -> (String, String) {
    match problem {
        WifiProblem::NotFound => (
            format!("{name} was not found"),
            "Move closer to the router, and check that it is on.".into(),
        ),
        WifiProblem::WrongPassword => (
            format!("The password for {name} is not right"),
            "Choose the network again and enter its password.".into(),
        ),
        WifiProblem::Refused(code) => (
            format!("{name} refuses this PC"),
            format!(
                "The router says no with the number {code}. Restart it, or check whether it lets \
                 in new devices."
            ),
        ),
        WifiProblem::NoAnswer => (
            format!("{name} does not answer"),
            "Move closer to the router and try again.".into(),
        ),
        WifiProblem::Unsafe => (
            format!("{name} is less safe than before"),
            "EvolOS did not connect. Somebody may pretend to be this network.".into(),
        ),
    }
}

fn outlined(action: Option<Action>, label: &str) -> Button<'_, Action> {
    Button::new(action, label, Look::Outlined)
}

#[cfg(test)]
pub(crate) mod tests;
