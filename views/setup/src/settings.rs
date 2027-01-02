//! What the user set, as lines of text for the stick.

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use evolos_actions::{Layout, RemoteComputer};
use evolos_protocol::{
    Address, Addressing, Cloud, MAX_CHOSEN, RemoteModel, Server, SettingsRequest, SystemPart,
    UpdateMode,
};
use evolos_system_parts::{about, choices};
use evolos_zones::{Zone, find};

use crate::{Consent, Effect, Part, network::hardware_address, sound::Loudness, updates::MODES};

const KEYBOARD: &str = "keyboard";
const ADDRESS: &str = "address";
const ZONE: &str = "zone";
const SETUP: &str = "setup";
const FINISHED: &str = "finished";
const UPDATES: &str = "updates";
const SOUND: &str = "sound";
/// The view of the rooms that this EvolOS starts into, see [`crate::kiosk`].
const KIOSK: &str = "kiosk";
/// The ones that are not in the menu here.
const HIDDEN_VIEWS: &str = "views.hidden";
/// Behind the volume.
const MUTED: &str = " muted";
/// The number of the last list of drivers.
const DRIVERS: &str = "drivers";
/// Behind the name of a part. An older EvolOS skips such a line, and then has all parts.
const PART: [(bool, &str); 2] = [(true, "installed"), (false, "removed")];
/// With the place in the list behind it, beginning with 1.
const MODEL: &str = "model.";
const CLOUDS: [(Cloud, &str); 3] = [
    (Cloud::Mistral, "mistral"),
    (Cloud::Foundry, "foundry"),
    (Cloud::Claude, "claude"),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Keyboard(Layout),
    /// With the hardware address of the card, if one was known.
    Address(Addressing, Option<[u8; 6]>),
    Model(RemoteModel),
    Zone(&'static Zone),
    /// Setup was finished once.
    Finished,
    Share(Part, Consent),
    Updates(UpdateMode),
    DriverList(u32),
    Sound(Loudness),
    Kiosk(u32),
    HiddenViews(Vec<u32>),
    /// Whether this part of EvolOS is here.
    Part(SystemPart, bool),
}

/// Remembers what was set since the start. That counts more than what was
/// saved earlier.
#[derive(Default)]
pub struct Settings(BTreeMap<String, String>);

impl Settings {
    pub fn keyboard(&mut self, layout: Layout) -> Vec<Effect> {
        let value = match layout {
            Layout::Us => "us",
            Layout::German => "german",
        };
        self.set(KEYBOARD.into(), value.into())
    }

    pub fn address(&mut self, addressing: Addressing, card: Option<[u8; 6]>) -> Vec<Effect> {
        let value = match addressing {
            Addressing::Automatic => "automatic".into(),
            Addressing::Fixed {
                address,
                router,
                names,
            } => {
                let [router, names] =
                    [router, names].map(|ip| ip.map_or("none".into(), |ip| format!("{ip}")));
                let card =
                    card.map_or(String::new(), |card| format!(" {}", hardware_address(card)));
                format!("{}/{} {router} {names}{card}", address.ip, address.prefix)
            }
        };
        self.set(ADDRESS.into(), value)
    }

    pub fn zone(&mut self, zone: &Zone) -> Vec<Effect> {
        self.set(ZONE.into(), zone.name.into())
    }

    pub fn finished(&mut self) -> Vec<Effect> {
        self.set(SETUP.into(), FINISHED.into())
    }

    pub fn share(&mut self, part: Part, consent: Consent) -> Vec<Effect> {
        self.set(part.setting().into(), consent.value().into())
    }

    pub fn updates(&mut self, mode: UpdateMode) -> Vec<Effect> {
        let word = MODES.iter().find(|one| one.0 == mode);
        self.set(UPDATES.into(), word.map_or("", |one| one.2).into())
    }

    pub fn sound(&mut self, Loudness { volume, is_muted }: Loudness) -> Vec<Effect> {
        let muted = if is_muted { MUTED } else { "" };
        self.set(SOUND.into(), format!("{volume}{muted}"))
    }

    pub fn kiosk(&mut self, view: Option<u32>) -> Vec<Effect> {
        let value = view.map_or(String::new(), |view| format!("{view}"));
        self.set(KIOSK.into(), value)
    }

    pub fn hidden_views(&mut self, views: &[u32]) -> Vec<Effect> {
        self.set(HIDDEN_VIEWS.into(), crate::kiosk::write(views))
    }

    pub fn driver_list(&mut self, number: u32) -> Vec<Effect> {
        self.set(DRIVERS.into(), format!("{number}"))
    }

    /// Nothing if nobody can choose about this part.
    pub fn part(&mut self, part: SystemPart, is_here: bool) -> Vec<Effect> {
        let word = PART.iter().find(|one| one.0 == is_here);
        match (&about(part).choice, word) {
            (Some(choice), Some((_, word))) => self.set(choice.setting.into(), (*word).into()),
            _ => Vec::new(),
        }
    }

    /// Whether it was set since the start.
    pub fn was_set(&self, name: &str) -> bool {
        self.0.contains_key(name)
    }

    /// The best one first.
    pub fn models(&mut self, models: &[RemoteModel]) -> Vec<Effect> {
        let places = 0..MAX_CHOSEN;
        places
            .flat_map(|place| {
                let value = models.get(place).map(|model| {
                    let name = &model.name;
                    match model.server {
                        Server::Computer(server) => format!("{server} {name}"),
                        Server::Cloud(cloud) => {
                            let word = CLOUDS.iter().find(|it| it.0 == cloud);
                            format!("{} {name}", word.map_or("", |it| it.1))
                        }
                    }
                });
                self.set(format!("{MODEL}{}", place + 1), value.unwrap_or_default())
            })
            .collect()
    }

    fn set(&mut self, name: String, value: String) -> Vec<Effect> {
        if self.0.get(&name) == Some(&value) {
            return Vec::new();
        }
        self.0.insert(name.clone(), value.clone());
        [Effect::Settings(SettingsRequest::Set { name, value })].into()
    }

    /// What a new storage service has to know.
    pub fn connected(&self) -> Vec<Effect> {
        let all = self.0.clone().into_iter();
        all.map(|(name, value)| Effect::Settings(SettingsRequest::Set { name, value }))
            .collect()
    }

    /// Understands a saved setting, unless the user set something else.
    pub fn read(&self, name: &str, value: &str) -> Option<Setting> {
        if self.was_set(name) {
            return None;
        }
        if let Some((about, _)) = choices().find(|(_, choice)| choice.setting == name) {
            let word = PART.iter().find(|one| one.1 == value)?;
            return Some(Setting::Part(about.part, word.0));
        }
        match name {
            KEYBOARD => match value {
                "us" => Some(Setting::Keyboard(Layout::Us)),
                "german" => Some(Setting::Keyboard(Layout::German)),
                _ => None,
            },
            ADDRESS => address(value)
                .filter(|(addressing, _)| addressing.is_usable())
                .map(|(addressing, card)| Setting::Address(addressing, card)),
            ZONE => find(value).map(Setting::Zone),
            UPDATES => {
                let mode = MODES.iter().find(|one| one.2 == value)?;
                Some(Setting::Updates(mode.0))
            }
            SOUND => {
                let volume = value.strip_suffix(MUTED);
                let is_muted = volume.is_some();
                let volume = volume.unwrap_or(value).parse().ok()?;
                (volume <= 100).then_some(Setting::Sound(Loudness { volume, is_muted }))
            }
            DRIVERS => value.parse().ok().map(Setting::DriverList),
            KIOSK => value.parse().ok().map(Setting::Kiosk),
            HIDDEN_VIEWS => crate::kiosk::read(value).map(Setting::HiddenViews),
            SETUP => (value == FINISHED).then_some(Setting::Finished),
            _ if name.starts_with(MODEL) => model(value).map(Setting::Model),
            _ => {
                let mut parts = Part::ALL.into_iter();
                let part = parts.find(|part| part.setting() == name)?;
                let mut all = Consent::ALL.into_iter();
                let consent = all.find(|consent| consent.value() == value)?;
                Some(Setting::Share(part, consent))
            }
        }
    }
}

fn address(value: &str) -> Option<(Addressing, Option<[u8; 6]>)> {
    if value == "automatic" {
        return Some((Addressing::Automatic, None));
    }
    let mut words = value.split(' ');
    let (ip, prefix) = words.next()?.split_once('/')?;
    let mut server = || match words.next()? {
        "none" => Some(None),
        ip => ip.parse().ok().map(Some),
    };
    let addressing = Addressing::Fixed {
        address: Address {
            ip: ip.parse().ok()?,
            prefix: prefix.parse().ok()?,
        },
        router: server()?,
        names: server()?,
    };
    let card = match words.next() {
        Some(word) => Some(card(word)?),
        None => None,
    };
    Some((addressing, card))
}

fn card(word: &str) -> Option<[u8; 6]> {
    let mut parts = word.split(':');
    let mut card = [0; 6];
    for byte in &mut card {
        *byte = u8::from_str_radix(parts.next()?, 16).ok()?;
    }
    parts.next().is_none().then_some(card)
}

fn model(value: &str) -> Option<RemoteModel> {
    let (server, name) = value.split_once(' ')?;
    let server = match CLOUDS.iter().find(|it| it.1 == server) {
        Some(&(cloud, _)) => Server::Cloud(cloud),
        None => {
            // Refuses computers outside of the own network.
            server.parse::<RemoteComputer>().ok()?;
            Server::Computer(server.parse().ok()?)
        }
    };
    Some(RemoteModel {
        server,
        name: name.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::tests::{cloud, model};
    use evolos_protocol::{MAX_MODEL_NAME, MAX_SETTING_NAME, MAX_SETTING_VALUE};

    fn lines(effects: Vec<Effect>) -> Vec<(String, String)> {
        let effects = effects.into_iter();
        effects
            .map(|effect| match effect {
                Effect::Settings(SettingsRequest::Set { name, value }) => (name, value),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn everything_is_understood_after_a_restart() {
        let fixed = |router, names| Addressing::Fixed {
            address: Address {
                ip: [192, 168, 1, 50].into(),
                prefix: 24,
            },
            router,
            names,
        };
        let router = Some([192, 168, 1, 1].into());
        let models = [
            model(
                "10.0.0.255:65535",
                &format!("{} x", "x".repeat(MAX_MODEL_NAME - 2)),
            ),
            cloud(Cloud::Mistral, "mistral-5-flash"),
            cloud(Cloud::Foundry, &"x".repeat(MAX_MODEL_NAME)),
            cloud(Cloud::Claude, "my-opus"),
        ];
        let mut settings = Settings::default();
        let mut saved = lines(settings.models(&models));
        let mut expected: Vec<Setting> = models.map(Setting::Model).into();
        for layout in [Layout::Us, Layout::German] {
            saved.extend(lines(settings.keyboard(layout)));
            expected.push(Setting::Keyboard(layout));
        }
        for (addressing, card) in [
            (Addressing::Automatic, None),
            (fixed(None, None), None),
            (fixed(router, None), Some([0x52, 0x54, 0, 0x12, 0xAB, 0xFF])),
            (fixed(router, router), None),
        ] {
            saved.extend(lines(settings.address(addressing, card)));
            expected.push(Setting::Address(addressing, card));
        }
        for name in ["UTC", "Europe/Berlin"] {
            let zone = find(name).unwrap();
            saved.extend(lines(settings.zone(zone)));
            expected.push(Setting::Zone(zone));
        }
        for part in Part::ALL {
            for consent in Consent::ALL {
                saved.extend(lines(settings.share(part, consent)));
                expected.push(Setting::Share(part, consent));
            }
        }
        for (mode, ..) in MODES {
            saved.extend(lines(settings.updates(mode)));
            expected.push(Setting::Updates(mode));
        }
        for (volume, is_muted) in [(0, false), (100, true)] {
            let loudness = Loudness { volume, is_muted };
            saved.extend(lines(settings.sound(loudness)));
            expected.push(Setting::Sound(loudness));
        }
        saved.extend(lines(settings.kiosk(Some(7))));
        expected.push(Setting::Kiosk(7));
        saved.extend(lines(settings.hidden_views(&[3, 12])));
        expected.push(Setting::HiddenViews([3, 12].into()));
        for (about, _) in choices() {
            for is_here in [true, false] {
                saved.extend(lines(settings.part(about.part, is_here)));
                expected.push(Setting::Part(about.part, is_here));
            }
        }
        saved.extend(lines(settings.driver_list(u32::MAX)));
        expected.push(Setting::DriverList(u32::MAX));
        saved.extend(lines(settings.finished()));
        expected.push(Setting::Finished);
        assert_eq!(saved.len(), expected.len() + 1, "one place is empty");
        let empty = Settings::default();
        let read = |(name, value): &(String, String)| {
            assert!(name.len() <= MAX_SETTING_NAME && value.len() <= MAX_SETTING_VALUE);
            empty.read(name, value)
        };
        assert_eq!(saved.iter().filter_map(read).collect::<Vec<_>>(), expected);
    }

    #[test]
    fn what_was_set_counts_more_than_what_was_saved() {
        let mut settings = Settings::default();
        assert_eq!(settings.connected(), []);
        assert_eq!(settings.keyboard(Layout::Us).len(), 1);
        assert_eq!(settings.keyboard(Layout::Us), [], "nothing is new");
        assert_eq!(settings.read(KEYBOARD, "german"), None);
        settings.models(&[]);
        assert_eq!(settings.read("model.1", "192.168.1.30:1 a"), None);
        assert_eq!(settings.connected().len(), 1 + MAX_CHOSEN);
    }

    #[test]
    fn nonsense_is_ignored() {
        let settings = Settings::default();
        for (name, value) in [
            ("keyboard", "klingon"),
            ("address", ""),
            ("address", "192.168.1.50"),
            ("address", "192.168.1.50/24"),
            ("address", "192.168.1.50/24 none"),
            ("address", "192.168.1.50/240 none none"),
            ("address", "192.168.1.255/24 none none"),
            ("address", "192.168.1.50/24 none none 52:54:00"),
            ("address", "192.168.1.50/24 none none 52:54:00:12:34:56:78"),
            ("address", "192.168.1.50/24 none none card"),
            ("model.1", "192.168.1.30:11434"),
            ("model.1", "192.168.1.30 a"),
            ("model.1", "203.0.113.7:11434 a"),
            ("model.1", "mistral"),
            ("model.1", "example.com a"),
            ("zone", "Berlin"),
            ("zone", ""),
            ("setup", "started"),
            ("updates", "Automatic"),
            ("updates", ""),
            ("drivers", "new"),
            ("drivers", "4294967296"),
            ("share.view", "sometimes"),
            ("share.view", ""),
            ("share.", "always"),
            ("share.everything", "always"),
            ("part.music", "yes"),
            ("part.", "installed"),
            ("part.tasks", "removed"),
            ("color", "blue"),
        ] {
            assert_eq!(settings.read(name, value), None, "{name} {value}");
        }
    }
}
