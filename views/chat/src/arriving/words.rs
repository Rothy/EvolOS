//! What the card for a new device says.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_device::{Link, PublicKey};
use evolos_devices_view::manager_name;
use evolos_elements::font::with_boxes;
use evolos_protocol::{KeysState, Met, Tag};

use super::{Act, Card, Stage, Way, guess::Doubt};
use crate::app::{Action, App};

pub(super) const NOT_IN_ITS_WIFI: &str =
    "The device does not get into its Wi-Fi any more. Choose another Wi-Fi.";
pub(super) const KEYS_ARE_SILENT: &str =
    "EvolOS got no answer about the password. Try again in a moment.";
pub(super) const NOT_SAVED: &str = "EvolOS forgets the Wi-Fi password when you switch this PC off. \
                                    Write \"wifi\" to save it.";
const FORGETS: &str = "EvolOS forgets the Wi-Fi password when you switch this PC off.";
const UNREADABLE: &str = "EvolOS cannot read your file of keys. Type the Wi-Fi once.";
const NO_POWER: &str =
    "The device does not answer. It needs power, for example from a USB charger.";
const ON_ITS_OWN: &str = "The cable is out. The device needs power from somewhere else now.";
/// Most letters of a name in a sentence.
const MOST: usize = 32;

pub(super) fn in_the_list(name: &str) -> String {
    let name = plain(name);
    format!("{name} is already in your list.")
}

pub(super) fn is_ready(name: &str) -> String {
    let name = plain(name);
    format!("{name} is ready.")
}

pub(super) fn is_back(name: &str) -> String {
    let name = plain(name);
    format!("{name} is in your Wi-Fi again.")
}

pub(super) fn is_late(name: &str) -> String {
    let name = plain(name);
    format!("{name} is paired, but it has not sent a value yet.")
}

pub(super) fn has_page(name: &str) -> String {
    let name = plain(name);
    format!("{name} is paired. Write \"show devices\" to decide what EvolOS may use of it.")
}

pub(super) fn has_no_power(name: &str) -> String {
    let name = plain(name);
    format!("{name} has your Wi-Fi, but it needs power to answer.")
}

pub(super) fn is_joining(name: &str) -> String {
    let name = plain(name);
    format!("This computer is joining \"{name}\" right now. Try again in a few seconds.")
}

pub(super) fn is_away(name: &str) -> String {
    let name = plain(name);
    format!("{name} has your Wi-Fi, but this computer does not reach it there.")
}

pub(super) fn no_password(name: &str) -> String {
    if name.is_empty() {
        return "EvolOS does not know the password of this Wi-Fi. Type it once.".into();
    }
    let name = plain(name);
    format!("EvolOS does not know the password of \"{name}\". Type it once.")
}

pub(super) fn wrong_password(name: &str) -> String {
    let name = plain(name);
    format!("The Wi-Fi \"{name}\" did not take the password. Type it again.")
}

pub(super) fn same_password(name: &str) -> String {
    let name = plain(name);
    format!(
        "This computer is in \"{name}\" with the same password, but the device could not join. \
         Move it closer."
    )
}

pub(super) fn not_found(name: &str) -> String {
    let name = plain(name);
    format!(
        "The device does not find \"{name}\". Devices use only 2.4 GHz. Move it closer or choose \
         another Wi-Fi."
    )
}

pub(super) fn only_wpa3(name: &str) -> String {
    let name = plain(name);
    format!("\"{name}\" allows only WPA3, which this device cannot do yet. Choose another Wi-Fi.")
}

fn gets_tag(tag: &Tag) -> String {
    format!("It gets the tag \"{tag}\".")
}

fn unheard(name: &str) -> String {
    format!("EvolOS hears \"{name}\" only at 5 GHz. The device may not find it.")
}

fn unreached(name: &str) -> String {
    format!(
        "The device is in \"{name}\", but this computer does not reach it there. A guest Wi-Fi \
         often keeps devices apart."
    )
}

/// The rule for all devices is not the Wi-Fi of this computer.
fn differs(all: &str, mine: &str) -> String {
    let (all, mine) = (plain(all), plain(mine));
    format!(
        "Your devices should all be in \"{all}\", and this computer is in \"{mine}\". If \
         \"{mine}\" is your new Wi-Fi, change it for all devices first."
    )
}

/// Anybody can send letters that change the text around them, or that leave nothing on the
/// screen.
pub(super) fn plain(text: &str) -> String {
    let letters = text.chars().filter(|letter| !letter.is_control());
    with_boxes(&letters.take(MOST).collect::<String>())
}

/// What the device does, in whole sentences.
fn about(met: &Met) -> String {
    let mut names: Vec<String> = Vec::new();
    for one in &met.measures {
        let name = plain(&one.what);
        if !name.trim().is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    let measures = match &names[..] {
        [] => String::new(),
        [one] => format!("It measures {one}."),
        [one, other] => format!("It measures {one} and {other}."),
        [one, other, third] => format!("It measures {one}, {other} and {third}."),
        [one, other, third, ..] => format!("It measures {one}, {other}, {third} and more."),
    };
    let steers = "It can switch things. You see them next and decide what EvolOS may use.";
    match (measures.is_empty(), met.steers) {
        (true, true) => steers.into(),
        (true, false) => "It does not say what is connected to it. You can add that next.".into(),
        (false, true) => format!("{measures} {steers}"),
        (false, false) => measures,
    }
}

/// All texts and buttons of the card. The fields and the names of the networks are drawn
/// between the texts and the note.
pub(super) struct Words {
    pub title: String,
    /// What is wrong. Empty if nothing is.
    pub alert: String,
    pub body: Vec<String>,
    pub note: String,
    /// Those without an action wait for something.
    pub buttons: Vec<(Option<Action>, &'static str, Kind)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// What most people want.
    First,
    Other,
    Quiet,
}

const NOT_NOW: (Option<Action>, &str, Kind) = (Some(Action::Cancel), "Not now", Kind::Other);
const CLOSE: (Option<Action>, &str, Kind) = (Some(Action::Cancel), "Close", Kind::Other);
const MEANWHILE: (Option<Action>, &str, Kind) = (
    Some(Action::Cancel),
    "Continue in the background",
    Kind::Other,
);

const fn does(act: Act, label: &'static str, kind: Kind) -> (Option<Action>, &'static str, Kind) {
    (Some(Action::Device(act)), label, kind)
}

const OTHER_WIFI: (Option<Action>, &str, Kind) = does(Act::OtherWifi, "Another Wi-Fi", Kind::Other);
const RULES: (Option<Action>, &str, Kind) = does(Act::Rules, "Change it for all", Kind::Other);

impl App {
    /// The name of a device in the list, for a sentence.
    pub(super) fn called(&self, device: PublicKey) -> String {
        let name = self.devices.name_of(device).map(plain);
        name.filter(|name| !name.is_empty())
            .unwrap_or_else(|| "The device".into())
    }

    pub(super) fn words_of_arrival(&self) -> Option<Words> {
        let card = self.arriving.card.as_ref()?;
        let met = self.arriving.met(card.port);
        let known = met.and_then(|met| Some(self.about_known(met, met.known?)));
        let name = plain_name(card.way.as_ref());
        let keys = self.setup.keys.state;
        // Without the keys, nobody could give the device a password now.
        let may_agree = match &card.way {
            Some(Way::Known(name)) => keys != KeysState::Unknown && !self.around().is_joining(name),
            _ => true,
        };
        let agree = |label| (may_agree.then_some(Action::Agree), label, Kind::First);
        let mut words = Words {
            title: String::new(),
            alert: card.problem.clone(),
            body: Vec::new(),
            note: String::new(),
            buttons: Vec::new(),
        };
        match &card.stage {
            Stage::Offer => {
                let about = || met.map(about).unwrap_or_default();
                let body = known.clone().unwrap_or_else(about);
                let had = met.and_then(|met| met.network.kept.as_ref());
                let had_it = had.is_some_and(|kept| Some(kept.as_str()) == card.way_name());
                words.body = Vec::from([
                    body,
                    self.wifi_sentence(card, known.is_some(), had_it),
                    card.tag.as_ref().map(gets_tag).unwrap_or_default(),
                ]);
                if let (Some(Doubt::Unheard(mine)), Some(Way::Known(wanted) | Way::Open(wanted))) =
                    (self.around().doubt(), &card.way)
                    && mine == *wanted
                {
                    words.note = unheard(&name);
                } else if let Some(Way::Known(wanted)) = &card.way
                    && self.around().is_joining(wanted)
                {
                    words.note = is_joining(wanted);
                }
                let (title, label) = match known {
                    Some(_) => ("Use this device again?", "Give it"),
                    None => ("Use this device?", "Use it"),
                };
                words.title = title.into();
                words.buttons = Vec::from([agree(label), OTHER_WIFI, NOT_NOW]);
            }
            Stage::Choose => {
                words.title = "Which Wi-Fi?".into();
                words.body = Vec::from([
                    known.unwrap_or_default(),
                    "The device joins it and keeps its password.".into(),
                ]);
                words.note = self.doubt_in_words();
                words
                    .buttons
                    .push(does(Act::Type, "A Wi-Fi that is not here", Kind::Other));
                if keys == KeysState::Locked {
                    words
                        .buttons
                        .push(does(Act::Unlock, "Open your keys", Kind::Other));
                }
                words.buttons.push(NOT_NOW);
            }
            Stage::Unlock => self.words_to_unlock(&mut words, known),
            Stage::Type => self.words_to_type(&mut words, known),
            Stage::Beside => {
                words.title = "Use another port".into();
                words.body = Vec::from([
                    "A keyboard or a mouse is at the same USB port of this computer.".into(),
                    "Plug the device into a port of its own. Then EvolOS can give it your Wi-Fi."
                        .into(),
                ]);
                let label = "Type the Wi-Fi";
                words.buttons = Vec::from([NOT_NOW, does(Act::OtherWifi, label, Kind::Other)]);
            }
            Stage::Elsewhere => {
                words.title = "Use another computer".into();
                words.body = Vec::from([self.who_manages()]);
                words.buttons = Vec::from([CLOSE]);
            }
            Stage::Letting { .. } | Stage::Pairing { .. } => {
                words.title = "Connecting the device".into();
                words.body = Vec::from([match &card.way {
                    Some(Way::Stay(_)) | None => {
                        "EvolOS pairs with the device. Leave the cable in.".into()
                    }
                    Some(_) => format!(
                        "The device joins \"{name}\". Leave the cable in. This can take some \
                         minutes."
                    ),
                }]);
                words.buttons = Vec::from([MEANWHILE, does(Act::Stop, "Stop", Kind::Quiet)]);
            }
            Stage::Failed => {
                words.title = "The device is not ready yet".into();
                words.buttons = Vec::from([agree("Try again"), OTHER_WIFI, NOT_NOW]);
            }
            Stage::Waiting(waiting) => {
                let device = self.called(waiting.device);
                words.title = match (waiting.is_known, waiting.is_unreached) {
                    (true, true) => format!("EvolOS does not reach {device}"),
                    (true, false) => format!("{device} has your Wi-Fi again"),
                    (false, _) => format!("{device} is paired"),
                };
                words.alert = match (waiting.is_unreached, waiting.is_unplugged) {
                    (true, true) => NO_POWER.into(),
                    (true, false) => unreached(&name),
                    (false, _) => String::new(),
                };
                words.body = Vec::from([match (waiting.is_late, waiting.is_known) {
                    (true, _) => "It has not sent a value yet.".into(),
                    (false, true) => "EvolOS waits until it answers there.".into(),
                    (false, false) => "EvolOS waits for its first value.".into(),
                }]);
                if waiting.is_unplugged && !waiting.is_unreached {
                    words.body.push(ON_ITS_OWN.into());
                }
                let show = does(Act::Show, "Show it", Kind::First);
                let can_change = waiting.is_unreached && self.is_at_the_cable(waiting.device);
                words.buttons = match waiting.is_late || waiting.is_unreached {
                    true if can_change => Vec::from([show, OTHER_WIFI, CLOSE]),
                    true => Vec::from([show, CLOSE]),
                    false => Vec::from([MEANWHILE]),
                };
                self.offer_to_save(&mut words);
            }
            Stage::Works { device, value } => {
                words.title = format!("{} works", self.called(*device));
                words.body = Vec::from([format!("It measures {}.", value.trim_end_matches('.'))]);
                let show = does(Act::Show, "Show it", Kind::First);
                words.buttons = Vec::from([show, CLOSE]);
                self.offer_to_save(&mut words);
            }
        }
        if matches!(card.stage, Stage::Offer | Stage::Failed)
            && let (Some(mine), Some(all), false) = (&card.differs, card.way_name(), card.is_chosen)
        {
            words.body.push(differs(all, mine));
            words.buttons.push(RULES);
        }
        words.body.retain(|text| !text.is_empty());
        Some(words)
    }

    fn wifi_sentence(&self, card: &Card, is_known: bool, had_it: bool) -> String {
        let name = plain_name(card.way.as_ref());
        match &card.way {
            Some(Way::Stay(_)) => format!("It stays in the Wi-Fi \"{name}\"."),
            Some(_) if is_known && had_it => format!("Give it \"{name}\" again?"),
            Some(_) if is_known => format!("Give it \"{name}\"?"),
            Some(Way::Open(_)) => {
                format!("It joins the Wi-Fi \"{name}\", which has no password.")
            }
            Some(_) => format!("It joins your Wi-Fi \"{name}\" and keeps its password."),
            None => String::new(),
        }
    }

    /// What a person has to know about a device of the list.
    fn about_known(&self, met: &Met, device: PublicKey) -> String {
        let name = self.called(device);
        match met.network.link {
            Link::Connected { .. } => {
                format!("This says it is {name}. EvolOS does not reach it in its Wi-Fi.")
            }
            _ => format!("This says it is {name}. It is not in your Wi-Fi any more."),
        }
    }

    fn words_to_unlock(&self, words: &mut Words, known: Option<String>) {
        words.title = "Open your keys".into();
        words.body = Vec::from([
            known.unwrap_or_default(),
            "The Wi-Fi is in your file of keys. Open it with your passphrase.".into(),
        ]);
        let keys = &self.setup.keys;
        words.note = match keys.is_opening {
            true => "Opening your keys. This takes a few seconds.".into(),
            false => String::new(),
        };
        if keys.is_wrong {
            // The person has read the rest before.
            words.body.clear();
            words.alert = "That passphrase does not open your keys. Try again.".into();
        }
        let has_words = !self.arriving.passphrase.letters().is_empty();
        let open = (keys.can_try() && has_words).then_some(Action::Agree);
        words.buttons = Vec::from([(open, "Open your keys", Kind::First), OTHER_WIFI, NOT_NOW]);
    }

    fn words_to_type(&self, words: &mut Words, known: Option<String>) {
        words.title = "Your Wi-Fi".into();
        let keys = self.setup.keys.state;
        if words.alert.is_empty() {
            words.alert = match (keys, self.around().doubt()) {
                (KeysState::Unusable(_), _) => UNREADABLE.into(),
                (_, Some(Doubt::OnlyWpa3(mine))) => only_wpa3(&plain(&mine)),
                _ => String::new(),
            };
        }
        let label = if known.is_some() { "Give it" } else { "Use it" };
        words.body = Vec::from([
            known.unwrap_or_default(),
            "The device joins this Wi-Fi and keeps its password.".into(),
        ]);
        let is_beside = self.is_beside_input();
        words.note = match keys {
            _ if is_beside => "The password goes straight to the device. EvolOS does not keep it.",
            KeysState::Open => {
                "EvolOS saves the password in your file of keys once the device has joined."
            }
            KeysState::Locked => {
                "EvolOS keeps the password for your next devices, and saves it once your keys are \
                 open."
            }
            KeysState::Unknown | KeysState::NoFile | KeysState::Unusable(_) => {
                "EvolOS keeps the password for your next devices until you switch this PC off."
            }
        }
        .into();
        let has_name = !self.arriving.network.letters().is_empty();
        let is_ready = has_name && (is_beside || keys != KeysState::Unknown);
        let agree = is_ready.then_some(Action::Agree);
        words.buttons.push((agree, label, Kind::First));
        if !is_beside && !self.around().usable().is_empty() {
            words.buttons.push(OTHER_WIFI);
        }
        words.buttons.push(NOT_NOW);
    }

    fn doubt_in_words(&self) -> String {
        match self.around().doubt() {
            Some(Doubt::OnlyWpa3(mine)) => only_wpa3(&plain(&mine)),
            Some(Doubt::Unheard(mine)) => unheard(&plain(&mine)),
            None => String::new(),
        }
    }

    fn offer_to_save(&self, words: &mut Words) {
        if self.is_password_unsaved() {
            words.note = FORGETS.into();
            let label = "Save the Wi-Fi password";
            words.buttons.push(does(Act::Save, label, Kind::Quiet));
        }
    }

    fn who_manages(&self) -> String {
        let managers = self.devices.unit().into_iter();
        let mut managers = managers.flat_map(|unit| &unit.managers);
        match managers.find(|one| one.is_active) {
            Some(one) if !one.name.is_empty() => format!(
                "The computer {} manages the devices. Plug it in there.",
                manager_name(one)
            ),
            _ => "Another computer manages the devices. Plug it in there.".to_string(),
        }
    }
}

impl Card {
    fn way_name(&self) -> Option<&str> {
        self.way.as_ref().map(Way::name)
    }
}

fn plain_name(way: Option<&Way>) -> String {
    way.map(|way| plain(way.name())).unwrap_or_default()
}
