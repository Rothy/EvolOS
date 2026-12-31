//! What the entries in the file are for. The address says whose key it is. The
//! user name says for which models, unless the address is a whole project. With an
//! address that begins with `wifi:`, it is the name of a Wi-Fi network.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{
    Cloud, CloudPlace, MAX_MODEL_NAME, MAX_NETWORK_NAME, MAX_NETWORKS, MAX_TEXT, MAX_WIFI_PASSWORD,
    ModelList, RemoteModel, Server, has_room, is_project,
};
use zeroize::Zeroizing;

use crate::kdbx::Entry;

pub struct Key {
    pub model: RemoteModel,
    pub place: CloudPlace,
    pub key: Zeroizing<String>,
    /// The number of the project that named the model.
    pub project: Option<usize>,
}

/// A project in Foundry, which knows itself which models it has.
pub struct Project {
    pub server: String,
    pub name: String,
    pub key: Zeroizing<String>,
    pub list: ModelList,
}

/// Who joins a network with the password of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Joins {
    /// This PC does, by itself.
    Pc,
    /// Only devices do, after a person let them. An EvolOS from before does not know
    /// this address and leaves the entry alone.
    Devices,
}

impl Joins {
    pub const fn address(self) -> &'static str {
        match self {
            Joins::Pc => "wifi:",
            Joins::Devices => "wifi://devices",
        }
    }

    /// What the address of an entry says, `None` if it is no network.
    pub fn of(address: &str) -> Option<Self> {
        let is_it = |joins: &Joins| address.trim().eq_ignore_ascii_case(joins.address());
        [Joins::Pc, Joins::Devices].into_iter().find(is_it)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Network {
    pub joins: Joins,
    pub name: String,
    pub password: Zeroizing<String>,
}

/// The Wi-Fi networks of one kind that the file names.
pub fn networks(entries: &[Entry], joins: Joins) -> Vec<Network> {
    let is_network = |entry: &&Entry| {
        Joins::of(&entry.url) == Some(joins)
            && (1..=MAX_NETWORK_NAME).contains(&entry.user.len())
            && (1..=MAX_WIFI_PASSWORD).contains(&entry.password.len())
    };
    let networks = entries.iter().filter(is_network).map(|entry| Network {
        joins,
        name: entry.user.clone(),
        password: entry.password.clone(),
    });
    networks.take(MAX_NETWORKS).collect()
}

/// Whether the file has exactly this password. The first entry of a network
/// counts, and [`crate::kdbx::write`] changes that one. Devices also use the entry of
/// the PC, if they have none of their own.
pub fn has(entries: &[Entry], network: &Network) -> bool {
    let first = |joins| {
        let mut entries = entries.iter();
        entries.find(|it| Joins::of(&it.url) == Some(joins) && it.user == network.name)
    };
    let entry = match network.joins {
        Joins::Pc => first(Joins::Pc),
        Joins::Devices => first(Joins::Devices).or_else(|| first(Joins::Pc)),
    };
    entry.is_some_and(|entry| entry.password == network.password)
}

/// The keys for models that the file names, and the projects.
pub fn usable(entries: Vec<Entry>) -> (Vec<Key>, Vec<Project>) {
    let (mut keys, mut projects) = (Vec::new(), Vec::new());
    for entry in entries {
        let Some(address) = Address::read(&entry.url) else {
            continue;
        };
        let key = Zeroizing::new(String::from(entry.password.trim()));
        if !is_visible(&key, MAX_TEXT) {
            continue;
        }
        if let Some(project) = address.project() {
            projects.push(Project {
                server: address.server,
                name: project.into(),
                key,
                list: ModelList::Looking,
            });
            continue;
        }
        for name in entry.user.split([',', ' ']) {
            if let Some(cloud) = address.provider(name) {
                add(&mut keys, cloud, name, &address.server, &key, None);
            }
        }
    }
    (keys, projects)
}

/// Every model counts once, and all of them fit into a message.
pub fn add(
    keys: &mut Vec<Key>,
    cloud: Cloud,
    name: &str,
    server: &str,
    key: &Zeroizing<String>,
    project: Option<usize>,
) {
    let models: Vec<RemoteModel> = keys.iter().map(|key| key.model.clone()).collect();
    let model = RemoteModel {
        server: Server::Cloud(cloud),
        name: name.into(),
    };
    if !is_visible(name, MAX_MODEL_NAME) || models.contains(&model) || !has_room(&models, name) {
        return;
    }
    let server = server.into();
    let place = match cloud {
        Cloud::Mistral => CloudPlace::Mistral,
        Cloud::Foundry => CloudPlace::Foundry { server },
        Cloud::Claude => CloudPlace::Claude { server },
    };
    keys.push(Key {
        model,
        place,
        key: key.clone(),
        project,
    });
}

fn is_visible(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_graphic())
}

pub fn is_claude(name: &str) -> bool {
    without_start(name, "claude").is_some()
}

/// Whatever the case of its letters is.
fn without_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (begin, rest) = text.split_at_checked(start.len())?;
    begin.eq_ignore_ascii_case(start).then_some(rest)
}

struct Address<'a> {
    server: String,
    path: &'a str,
}

impl<'a> Address<'a> {
    fn read(url: &'a str) -> Option<Self> {
        let url = url.trim();
        let address = without_start(url, "https://").unwrap_or(url);
        let address = address.split(['?', '#']).next()?;
        let (server, path) = address.split_at(address.find('/').unwrap_or(address.len()));
        let server = server.to_ascii_lowercase();
        evolos_protocol::is_cloud(&server).then_some(Address { server, path })
    }

    /// The project whose address this is.
    fn project(&self) -> Option<&'a str> {
        let path = without_start(self.path, "/api/projects/")?;
        let project = path.strip_suffix('/').unwrap_or(path);
        (is_project(project) && Cloud::Claude.has_server(&self.server)).then_some(project)
    }

    /// Who answers for a model there.
    fn provider(&self, model: &str) -> Option<Cloud> {
        let has_claude = without_start(self.path, "/anthropic").is_some() || is_claude(model);
        let all = [Cloud::Claude, Cloud::Mistral, Cloud::Foundry];
        all.into_iter()
            .find(|cloud| cloud.has_server(&self.server) && (*cloud != Cloud::Claude || has_claude))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::{string::ToString, vec};
    use evolos_protocol::MAX_CLOUD_MODELS;

    fn entry(url: &str, user: &str, password: &str) -> Entry {
        Entry {
            user: user.into(),
            url: url.into(),
            password: Zeroizing::new(password.into()),
        }
    }

    #[test]
    fn the_address_says_whose_key_it_is() {
        let foundry = |server: &str| CloudPlace::Foundry {
            server: server.into(),
        };
        for (url, expected) in [
            ("https://api.mistral.ai", Some(CloudPlace::Mistral)),
            (" HTTPS://API.Mistral.ai/v1 ", Some(CloudPlace::Mistral)),
            ("api.mistral.ai", Some(CloudPlace::Mistral)),
            (
                "https://a.openai.azure.com/",
                Some(foundry("a.openai.azure.com")),
            ),
            (
                "https://a.openai.azure.com/openai/v1?b#c",
                Some(foundry("a.openai.azure.com")),
            ),
            (
                "https://a.openai.azure.com?/anthropic",
                Some(foundry("a.openai.azure.com")),
            ),
            ("http://api.mistral.ai", None),
            ("https://api.mistral.ai.example.com", None),
            ("https://api.mistral.ai@example.com", None),
            ("https://example.com/api.mistral.ai", None),
            ("https://openai.azure.com", None),
            ("https://console.mistral.ai", None),
            ("ä", None),
            ("", None),
        ] {
            let (keys, projects) = usable(vec![entry(url, "a", " key\n")]);
            assert_eq!(keys.first().map(|key| key.place.clone()), expected, "{url}");
            assert!(keys.iter().all(|key| *key.key == "key") && projects.is_empty());
        }
    }

    #[test]
    fn claude_has_a_place_of_its_own() {
        const RESOURCE: &str = "https://a.services.ai.azure.com";
        const OLD: &str = "https://a.openai.azure.com";
        const MISTRAL: &str = "https://api.mistral.ai";
        for (url, user, expected) in [
            (RESOURCE, "claude-opus-5-6", Cloud::Claude),
            (RESOURCE, "Claude", Cloud::Claude),
            (RESOURCE, "my-claude", Cloud::Foundry),
            (OLD, "claude-opus-5-6", Cloud::Foundry),
            (MISTRAL, "claude", Cloud::Mistral),
            (
                &(RESOURCE.to_string() + "/anthropic/v1/messages"),
                "my-model",
                Cloud::Claude,
            ),
        ] {
            let (keys, _) = usable(vec![entry(url, user, "key")]);
            assert_eq!(keys.len(), 1);
            assert_eq!(keys[0].model.server, Server::Cloud(expected), "{url}");
            let is_claude = matches!(&keys[0].place, CloudPlace::Claude { server }
                if server == "a.services.ai.azure.com");
            assert_eq!(is_claude, expected == Cloud::Claude);
        }
    }

    #[test]
    fn the_address_of_a_project_needs_no_models() {
        let address = "https://A.services.ai.azure.com/api/projects/Claude-One";
        for (url, user) in [
            (address, "Claude-One"),
            (address, " claude-one "),
            (address, "claude-one-resource"),
            (address, "My first project"),
            (address, ""),
            (&(address.to_string() + "/"), "claude-one"),
        ] {
            let (keys, projects) = usable(vec![entry(url, user, "key")]);
            assert!(keys.is_empty());
            let [project] = &projects[..] else {
                panic!("{url}")
            };
            assert_eq!(project.server, "a.services.ai.azure.com");
            assert_eq!(project.name, "Claude-One");
            assert_eq!(
                (project.key.as_str(), project.list),
                ("key", ModelList::Looking)
            );
        }
        for url in [
            &(address.to_string() + "/x"),
            "https://a.services.ai.azure.com/api/projects/",
            "https://a.services.ai.azure.com/api/projects/a%20b",
            "https://a.openai.azure.com/api/projects/one",
            "https://example.com/api/projects/one",
        ] {
            let (keys, projects) = usable(vec![entry(url, "", "key")]);
            assert!(keys.is_empty() && projects.is_empty(), "{url}");
        }
    }

    #[test]
    fn a_wifi_network_is_no_key_for_a_model() {
        let entries = [
            entry("wifi:", "Home network", "a pass phrase"),
            entry(" WiFi: ", "Café", "x"),
            entry("wifi:", "", "no name"),
            entry("wifi:", "open", ""),
            entry("wifi:", &"x".repeat(MAX_NETWORK_NAME + 1), "x"),
            entry("wifi:", "long", &"x".repeat(MAX_WIFI_PASSWORD + 1)),
            entry("https://wifi:", "other", "x"),
            entry("https://api.mistral.ai", "small", "key"),
        ];
        let known = networks(&entries, Joins::Pc);
        let known: Vec<_> = known
            .iter()
            .map(|it| (it.name.as_str(), it.password.as_str()))
            .collect();
        assert_eq!(known, [("Home network", "a pass phrase"), ("Café", "x")]);
        assert_eq!(usable(entries.into()).0.len(), 1);

        let many: Vec<_> = (0..100).map(|_| entry("wifi:", "a", "b")).collect();
        assert_eq!(networks(&many, Joins::Pc).len(), MAX_NETWORKS);
    }

    #[test]
    fn a_network_for_devices_is_not_one_of_the_pc() {
        let entries = [
            entry("wifi://devices", "Home", "for devices"),
            entry("wifi:", "Home", "of the PC"),
            entry(" WiFi://Devices ", "Garage", "of the garage"),
            entry("wifi://other", "Other", "x"),
            entry("wifi://devices/", "Other", "x"),
        ];
        let found = |joins| {
            let networks = networks(&entries, joins).into_iter();
            let networks = networks.map(|it| (it.name, it.password.to_string()));
            networks.collect::<Vec<_>>()
        };
        let pair = |name: &str, password: &str| (name.to_string(), password.to_string());
        assert_eq!(found(Joins::Pc), [pair("Home", "of the PC")]);
        let for_devices = [pair("Home", "for devices"), pair("Garage", "of the garage")];
        assert_eq!(found(Joins::Devices), for_devices);

        // How an EvolOS from before finds its networks and its keys.
        let known_before = |entry: &&Entry| entry.url.trim().eq_ignore_ascii_case("wifi:");
        let before: Vec<_> = entries.iter().filter(known_before).collect();
        assert_eq!(before.len(), 1);
        assert_eq!(*before[0].password, "of the PC");
        let (keys, projects) = usable(entries.into());
        assert!(keys.is_empty() && projects.is_empty());
    }

    #[test]
    fn devices_need_an_entry_only_for_another_password() {
        let network = |joins, password: &str| Network {
            joins,
            name: "Home".into(),
            password: Zeroizing::new(password.into()),
        };
        let pc = entry("wifi:", "Home", "of the PC");
        let devices = entry("wifi://devices", "Home", "for devices");
        let both = [pc, devices];
        for (entries, joins, password, expected) in [
            (&both[..], Joins::Pc, "of the PC", true),
            (&both, Joins::Pc, "for devices", false),
            (&both, Joins::Devices, "for devices", true),
            (&both, Joins::Devices, "of the PC", false),
            (&both[..1], Joins::Devices, "of the PC", true),
            (&both[1..], Joins::Pc, "for devices", false),
            (&[], Joins::Devices, "for devices", false),
        ] {
            let is_there = has(entries, &network(joins, password));
            assert_eq!(is_there, expected, "{joins:?} {password}");
        }
    }

    #[test]
    fn everything_unusable_is_left_out() {
        let mistral = "https://api.mistral.ai";
        let many: String = (0..50)
            .map(|number| alloc::format!("m{number}, "))
            .collect();
        let entries = vec![
            entry(mistral, "", "1"),
            entry(mistral, "a", ""),
            entry(mistral, "a", "two words"),
            entry(mistral, "a", "schlüssel"),
            entry(mistral, "a", &"x".repeat(MAX_TEXT + 1)),
            entry(mistral, "a b,a", "2"),
            entry(mistral, "b ü", "3"),
            entry(mistral, &"x".repeat(101), "4"),
            entry(mistral, &many, "5"),
        ];
        let (keys, _) = usable(entries);
        assert_eq!(keys.len(), MAX_CLOUD_MODELS);
        let first: Vec<_> = keys[..3]
            .iter()
            .map(|key| (key.model.name.as_str(), key.key.as_str()))
            .collect();
        assert_eq!(first, [("a", "2"), ("b", "2"), ("m0", "5")]);
    }
}
