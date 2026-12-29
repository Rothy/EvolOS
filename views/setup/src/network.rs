//! Says in words how the network is doing, and understands settings for it.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use core::net::Ipv4Addr;
use evolos_actions::USUAL_PREFIX;
use evolos_protocol::{
    Address, Addressing, FetchProblem, NetworkCard, NetworkStage, NetworkState, maker,
};

pub const EXAMPLE: &str = "set address 192.168.1.50/24 router 192.168.1.1";

/// A small file that shows whether an encrypted connection to the home of
/// EvolOS works.
pub const PROBE: &str = "https://github.com/robots.txt";

/// What came of [`PROBE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Running,
    Reached,
    Failed(FetchProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Use(Addressing),
    /// About settings, but not usable.
    Unclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Good,
    Busy,
    /// Somebody has to do something.
    Problem,
}

pub fn mood(stage: NetworkStage) -> Mood {
    use NetworkStage::*;
    match stage {
        Online => Mood::Good,
        NoCard | NoDriver | Starting | Asking | Checking => Mood::Busy,
        NoCable | NoAddress | NoRouter | RouterSilent | NamesFail | NoInternet => Mood::Problem,
    }
}

pub fn label(stage: NetworkStage) -> &'static str {
    use NetworkStage::*;
    match stage {
        NoCard | NoDriver => "No network",
        Starting | Asking | Checking => "Connecting",
        NoCable => "Not connected",
        NoAddress => "No address",
        NoRouter | RouterSilent => "No router",
        NamesFail | NoInternet => "No internet",
        Online => "Online",
    }
}

pub fn headline(state: &NetworkState) -> &'static str {
    use NetworkStage::*;
    match state.stage {
        NoCard => "This PC has no network card",
        NoDriver if state.problem.is_some() => "The network card does not start",
        NoDriver if has_driver(state) => "The network driver does not answer",
        NoDriver => "This network card needs a driver",
        Starting => "The network is starting",
        NoCable if is_wireless(state) => "This PC is not connected to a Wi-Fi network",
        NoCable => "No network cable is connected",
        Asking => "Asking your network for an address",
        NoAddress => "Your network assigned no address",
        NoRouter => "No router is known",
        RouterSilent => "The router does not answer",
        Checking => "Checking the way to the internet",
        NamesFail => "Internet names cannot be looked up",
        NoInternet => "The router has no internet",
        Online => "You are online",
    }
}

/// What a person can do about it.
pub fn advice(state: &NetworkState) -> Option<String> {
    use NetworkStage::*;
    let text = match state.stage {
        NoCard | Starting | Asking | Checking | Online => return None,
        NoDriver if has_driver(state) => "Restart its cell to try again.",
        NoDriver => {
            "Anyone can add one: the folder drivers in the EvolOS repository shows how. \
             The numbers of the card are below."
        }
        NoCable if is_wireless(state) => "Choose your network under Wi-Fi.",
        NoCable => "Plug in a cable that leads to your router.",
        NoAddress => {
            return Some(format!(
                "Check that the router is on. If your network has no DHCP, choose an address \
                 yourself and write in the chat: {EXAMPLE}"
            ));
        }
        NoRouter if state.automatic => {
            "Your network assigned an address without a router. This PC reaches only devices \
             close to it."
        }
        NoRouter => {
            return Some(format!(
                "Add the router to reach the internet. Write in the chat: {EXAMPLE}"
            ));
        }
        RouterSilent if state.automatic => "Check that the router is on, or restart it.",
        RouterSilent => {
            "Check that the router is on. If it is, the address of the router or of this PC is \
             wrong. An automatic address usually fixes that."
        }
        NamesFail if state.names.is_none() => {
            "No name server is known. Add one to the address, for example the router: dns \
             192.168.1.1"
        }
        NamesFail => "The router answers, but the name server does not. Restart the router.",
        NoInternet => {
            "This PC is set up correctly. Restart the router, or ask your internet provider."
        }
    };
    Some(text.to_string())
}

fn is_wireless(state: &NetworkState) -> bool {
    state.card.is_some_and(|card| card.wireless)
}

fn has_driver(state: &NetworkState) -> bool {
    state.card.is_some_and(|card| card.has_driver)
}

pub fn card(card: NetworkCard) -> String {
    let maker = maker(card.vendor).map_or(String::new(), |maker| format!("{maker} "));
    let kind = if card.wireless { "Wi-Fi" } else { "cable" };
    format!("{maker}{:04x}:{:04x}, {kind}", card.vendor, card.device)
}

pub fn address(address: Address) -> String {
    format!("{}/{}", address.ip, address.prefix)
}

pub fn hardware_address(bytes: [u8; 6]) -> String {
    bytes.map(|byte| format!("{byte:02x}")).join(":")
}

/// Names and values for the user and for the model.
pub fn details(state: &NetworkState) -> Vec<(&'static str, String)> {
    let mut details = Vec::new();
    let problem = state.problem.as_ref();
    details.extend(problem.map(|problem| ("Problem", format!("The card {problem}"))));
    if let Some(ip) = state.address {
        let origin = if state.automatic {
            "automatic"
        } else {
            "set by you"
        };
        details.push(("Address", format!("{}, {origin}", address(ip))));
    }
    details.extend(state.router.map(|ip| ("Router", ip.to_string())));
    details.extend(state.names.map(|ip| ("Names", ip.to_string())));
    details.extend(state.card.map(|known| ("Card", card(known))));
    let hardware = state.hardware_address.map(hardware_address);
    details.extend(hardware.map(|text| ("Card address", text)));
    details
}

pub fn probe(probe: Probe) -> &'static str {
    match probe {
        Probe::Running => "checking",
        // Whoever refuses has proved who they are.
        Probe::Reached | Probe::Failed(FetchProblem::Refused(_)) => "reached, encrypted",
        Probe::Failed(
            FetchProblem::Address | FetchProblem::Unreachable | FetchProblem::Offline,
        ) => "out of reach",
        Probe::Failed(FetchProblem::Random) => "this processor is too old for encryption",
        Probe::Failed(FetchProblem::Date) => "the clock of this PC is wrong",
        Probe::Failed(FetchProblem::Identity) => "somebody else answered",
        Probe::Failed(FetchProblem::Broken) => "the connection broke",
    }
}

/// Whether a question may need [`facts`].
pub fn is_meant(question: &str) -> bool {
    const TOPICS: [&str; 15] = [
        "network", "networks", "internet", "online", "offline", "wifi", "wi-fi", "wlan", "lan",
        "router", "gateway", "dhcp", "dns", "ip", "ethernet",
    ];
    let words: Vec<String> = words(question).collect();
    words
        .iter()
        .any(|word| TOPICS.contains(&word.as_str()) || ip(word).is_some())
        // Alone, it is also what you do with a judge or a problem.
        || words.windows(2).any(|pair| pair == ["my", "address"])
}

/// What the model needs to answer a question about the network.
pub fn facts(state: Option<&NetworkState>) -> String {
    let mut facts = String::from("Facts about the network of this PC, measured right now:\n");
    match state {
        None => facts.push_str("The network is starting.\n"),
        Some(state) => {
            facts += &format!("{}.\n", headline(state));
            if let Some(advice) = advice(state) {
                facts += &format!("Advice: {advice}\n");
            }
            for (name, value) in details(state) {
                facts += &format!("{name}: {value}\n");
            }
        }
    }
    facts += "Whatever I ask about the network of this PC, answer it in one or two short sentences \
              and only from these facts.\n";
    facts
}

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|letter: char| letter.is_whitespace() || ",;:=`*\"'()".contains(letter))
        .map(|word| word.trim_matches(['.', '!', '?']).to_lowercase())
        .filter(|word| !word.is_empty())
}

fn ip(word: &str) -> Option<Ipv4Addr> {
    let (ip, _) = word.split_once('/').unwrap_or((word, ""));
    ip.parse().ok()
}

/// Understands "set address 192.168.1.50/24 router 192.168.1.1" and "use an
/// automatic address", but nothing else that is said about addresses.
pub fn wish(text: &str) -> Option<Wish> {
    const EXTRA: [&str; 18] = [
        "please", "set", "use", "change", "the", "my", "to", "a", "an", "and", "with", "as", "ip",
        "network", "static", "fixed", "is", "server",
    ];
    let mut all = words(text).skip_while(|word| word == "please").peekable();
    if !matches!(all.peek()?.as_str(), "set" | "use" | "change") {
        return None;
    }
    let words: Vec<String> = all.filter(|word| !EXTRA.contains(&word.as_str())).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words[..] {
        ["dhcp"] | ["automatic", "address"] | ["address", "automatic" | "automatically"] => {
            return Some(Wish::Use(Addressing::Automatic));
        }
        [
            "address" | "router" | "gateway" | "dns" | "names" | "mask" | "netmask",
            ..,
        ] => {}
        [first, ..] if ip(first).is_some() => {}
        _ => return None,
    }
    if !words.iter().any(|word| word.contains(char::is_numeric)) {
        return None;
    }
    let settings = settings(&words).filter(Addressing::is_usable);
    Some(settings.map_or(Wish::Unclear, Wish::Use))
}

fn settings(words: &[&str]) -> Option<Addressing> {
    let (mut own, mut prefix, mut router, mut names) = (None, None, None, None);
    let mut words = words.iter().copied();
    while let Some(word) = words.next() {
        let (name, value) = match ip(word) {
            Some(_) if own.is_some() => ("router", word),
            Some(_) => ("address", word),
            None => (word, words.next()?),
        };
        let old = match name {
            "address" => {
                if let Some((_, bits)) = value.split_once('/') {
                    prefix = Some(bits.parse().ok()?);
                }
                own.replace(ip(value)?)
            }
            "router" | "gateway" => router.replace(value.parse().ok()?),
            "dns" | "names" => names.replace(value.parse().ok()?),
            "mask" | "netmask" => {
                let mask = value.parse::<Ipv4Addr>().ok()?.to_bits();
                if mask.leading_ones() + mask.trailing_zeros() != 32 {
                    return None;
                }
                prefix = Some(mask.leading_ones() as u8);
                None
            }
            _ => return None,
        };
        if old.is_some() {
            return None;
        }
    }
    Some(Addressing::Fixed {
        address: Address {
            ip: own?,
            prefix: prefix.unwrap_or(USUAL_PREFIX),
        },
        router,
        names: names.or(router),
    })
}

/// Models invent addresses. Leaves out an invented name server, because the
/// router usually is one, and refuses everything else that neither the question
/// nor the network contains.
pub fn without_inventions(
    addressing: Addressing,
    question: &str,
    state: Option<&NetworkState>,
) -> Option<Addressing> {
    let Addressing::Fixed {
        address,
        router,
        names,
    } = addressing
    else {
        return Some(addressing);
    };
    let mut known: Vec<Ipv4Addr> = words(question).filter_map(|word| ip(&word)).collect();
    if let Some(state) = state {
        known.extend(state.address.map(|address| address.ip));
        known.extend(state.router);
        known.extend(state.names);
    }
    let is_known = |ip: &Ipv4Addr| known.contains(ip);
    (is_known(&address.ip) && router.as_ref().is_none_or(is_known)).then(|| Addressing::Fixed {
        address,
        router,
        names: names.filter(is_known).or(router),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn online() -> NetworkState {
        NetworkState {
            stage: NetworkStage::Online,
            card: Some(NetworkCard {
                vendor: 0x1AF4,
                device: 0x1041,
                wireless: false,
                has_driver: true,
            }),
            hardware_address: Some([0x52, 0x54, 0, 0x12, 0x34, 0x56]),
            automatic: true,
            address: Some(Address {
                ip: Ipv4Addr::new(192, 168, 1, 50),
                prefix: 24,
            }),
            router: Some(Ipv4Addr::new(192, 168, 1, 1)),
            names: Some(Ipv4Addr::new(192, 168, 1, 1)),
            problem: None,
        }
    }

    pub fn fixed(ip: [u8; 4], prefix: u8, router: Option<[u8; 4]>, names: Option<[u8; 4]>) -> Wish {
        Wish::Use(Addressing::Fixed {
            address: Address {
                ip: ip.into(),
                prefix,
            },
            router: router.map(Into::into),
            names: names.map(Into::into),
        })
    }

    #[test]
    fn a_wireless_card_asks_for_no_cable() {
        let mut state = online();
        state.stage = NetworkStage::NoCable;
        assert!(headline(&state).contains("cable") && advice(&state).unwrap().contains("cable"));
        state.card.as_mut().unwrap().wireless = true;
        for text in [headline(&state), &advice(&state).unwrap()] {
            assert!(!text.contains("cable"), "{text}");
        }
    }

    const OWN: [u8; 4] = [192, 168, 1, 50];
    const ROUTER: [u8; 4] = [192, 168, 1, 1];

    #[test]
    fn settings_are_understood() {
        let usual = fixed(OWN, 24, Some(ROUTER), Some(ROUTER));
        for text in [
            EXAMPLE,
            "Set address 192.168.1.50 router 192.168.1.1.",
            "Please set my IP address to 192.168.1.50/24, gateway 192.168.1.1!",
            "use 192.168.1.50 with the router 192.168.1.1",
            "set address 192.168.1.50 192.168.1.1",
            "set address=192.168.1.50 mask=255.255.255.0 router=192.168.1.1",
        ] {
            assert_eq!(wish(text), Some(usual), "{text}");
        }
        assert_eq!(
            wish("set address 192.168.1.50/16 dns 9.9.9.9 router 192.168.1.1"),
            Some(fixed(OWN, 16, Some(ROUTER), Some([9, 9, 9, 9])))
        );
        assert_eq!(
            wish("set address 192.168.1.50"),
            Some(fixed(OWN, 24, None, None))
        );
        for text in [
            "use dhcp",
            "Set automatic address",
            "please set the address to automatic",
        ] {
            assert_eq!(wish(text), Some(Wish::Use(Addressing::Automatic)), "{text}");
        }
    }

    #[test]
    fn unusable_settings_are_refused() {
        for text in [
            "set address 192.168.1.500",
            "set address 192.168.1.50/33",
            "set address 192.168.1.50/x",
            "set address 192.168.1.255",
            "set address 192.168.1.50 router 10.0.0.1",
            "set address 192.168.1.50 router",
            "set address 192.168.1.50 router 192.168.1.1/24",
            "set address 192.168.1.50 address 192.168.1.51",
            "set address 192.168.1.50 mask 255.0.255.0",
            "set address 192.168.1.50 because I like it",
            "set dns 9.9.9.9",
        ] {
            assert_eq!(wish(text), Some(Wish::Unclear), "{text}");
        }
    }

    #[test]
    fn other_texts_belong_to_the_model() {
        for text in [
            "",
            "please",
            "set",
            "Set the table for 4 people",
            "What is my address?",
            "How do I set address 192.168.1.50?",
            "Do not set address 192.168.1.50",
            "Set the address of the letter",
            "use an example",
        ] {
            assert_eq!(wish(text), None, "{text}");
        }
    }

    #[test]
    fn invented_addresses_are_recognized() {
        let addressing = |names| match fixed(OWN, 24, Some(ROUTER), Some(names)) {
            Wish::Use(addressing) => addressing,
            Wish::Unclear => unreachable!(),
        };
        let wanted = addressing(ROUTER);
        let question = "Could I have the address 192.168.1.50/24, the router is 192.168.1.1";
        for (question, state) in [(question, None), ("Keep my address", Some(&online()))] {
            let read = without_inventions(wanted, question, state);
            assert_eq!(read, Some(wanted));
            let invented = addressing([8, 8, 8, 8]);
            assert_eq!(without_inventions(invented, question, state), Some(wanted));
        }
        let automatic = Addressing::Automatic;
        assert_eq!(without_inventions(automatic, "", None), Some(automatic));
        for question in ["Fix my network", "Use 192.168.1.50", "Use 192.168.1.5"] {
            assert_eq!(without_inventions(wanted, question, None), None);
        }
    }

    #[test]
    fn only_questions_about_the_network_get_facts() {
        for text in [
            "Am I online?",
            "Why is there no internet",
            "What is my IP?",
            "I want 192.168.1.50/24",
            "Is my address automatic?",
        ] {
            assert!(is_meant(text), "{text}");
        }
        for text in [
            "Tell me a story",
            "What is a ship?",
            "Version 1.2.3",
            "How do I address a judge?",
        ] {
            assert!(!is_meant(text), "{text}");
        }
    }

    #[test]
    fn every_state_has_words() {
        use NetworkStage::*;
        for stage in [
            NoCard,
            NoDriver,
            Starting,
            NoCable,
            Asking,
            NoAddress,
            NoRouter,
            RouterSilent,
            Checking,
            NamesFail,
            NoInternet,
            Online,
        ] {
            for automatic in [true, false] {
                let state = NetworkState {
                    stage,
                    automatic,
                    ..online()
                };
                assert!(!headline(&state).is_empty() && !label(stage).is_empty());
                assert_eq!(advice(&state).is_some(), {
                    mood(stage) == Mood::Problem || stage == NoDriver
                });
                let facts = facts(Some(&state));
                assert!(facts.len() <= evolos_protocol::MAX_TEXT, "{}", facts.len());
            }
        }
        let failed = NetworkState {
            stage: NoDriver,
            problem: Some("does not answer".into()),
            ..online()
        };
        assert_eq!(headline(&failed), "The network card does not start");
        assert_eq!(
            details(&failed)[0],
            ("Problem", "The card does not answer".into())
        );
        assert!(facts(Some(&online())).contains("Router: 192.168.1.1\n"));
        assert_eq!(
            details(&online())[3..],
            [
                ("Card", "VirtIO 1af4:1041, cable".into()),
                ("Card address", "52:54:00:12:34:56".into()),
            ]
        );
    }
}
