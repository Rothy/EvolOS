//! A device for the boot test. `tests/qemu/fake_device.py` gives it an address
//! and carries the bytes, one line for each step:
//!
//! ```text
//! key                      its public key
//! own KEY RIGHTS           what `cable owners add` does
//! data CONNECTION BYTES    bytes from the network
//! cable BYTES              bytes from USB
//! wifi ADDRESS...          gives the device these in any Wi-Fi it joins
//! pin NUMBER               what the board does with a pin
//! trust KEY                what `cable publishers add` does
//! pack VERSION             a new firmware, signed by somebody it does not know
//! firmware                 the version that runs
//! permits                  which devices may use what here
//! targets                  which outputs of other devices it uses
//! rule OUTPUT              a rule wants this output on
//! call                     where its rules want something, and what to send there
//! hear [BYTES]             the answer. Returns what to send next, or `done`
//! ```

use std::{
    collections::BTreeMap,
    io::{BufRead, stdin},
    net::IpAddr,
};

use evolos_cable::{key, rights};
use evolos_device::{Function, Kind, Owner, Publisher, Reply, Request, Rule, TIMES, When};
use evolos_fake_device::{FakeDevice, LIGHT_SENSOR, Place, SCREEN, firmware_file};

const LIGHT: u8 = 8;

fn main() {
    let light = Function {
        name: "garden light".try_into().expect("a short name"),
        pin: LIGHT,
        kind: Kind::Output {
            active_low: false,
            safe: false,
        },
    };
    let bus = Function {
        name: "parts".try_into().expect("a short name"),
        pin: 6,
        kind: Kind::Bus { clock: 7 },
    };
    let mut device = FakeDevice::new(&[light, bus]);
    device.board.plug(LIGHT_SENSOR);
    device.board.plug(SCREEN);
    let mut addresses: Vec<IpAddr> = Vec::new();
    let mut joined = device.node.network().0;
    let mut places: BTreeMap<String, Place> = BTreeMap::new();
    for line in stdin().lock().lines().map_while(Result::ok) {
        device.node.work();
        device.node.run();
        if device.start_if_wanted() {
            places.clear();
        }
        let (turn, access) = device.node.network();
        if turn != joined && access.is_some() && !addresses.is_empty() {
            let addresses = addresses.iter().copied().collect();
            device.node.network_connected(&addresses, -50);
            joined = turn;
        }
        let words: Vec<&str> = line.split(' ').collect();
        let answer = match words[..] {
            ["key"] => device.key().to_string(),
            ["own", owner, allowed] => {
                device.over_cable(Request::AddOwner(Owner {
                    key: key(owner).expect("a key"),
                    name: "EvolOS".try_into().expect("a short name"),
                    rights: rights(allowed).expect("rights"),
                }));
                "done".into()
            }
            ["data", connection, bytes] => {
                let place = places.entry(connection.into()).or_default();
                match device.arrived(place, &read_hex(bytes)) {
                    Some(answer) => write_hex(&answer),
                    None => {
                        places.remove(connection);
                        "close".into()
                    }
                }
            }
            ["cable", bytes] => write_hex(&device.arrived_by_cable(&read_hex(bytes))),
            ["wifi", ref places @ ..] => {
                let places = places.iter().map(|place| place.parse());
                addresses = places.collect::<Result<_, _>>().expect("addresses");
                "done".into()
            }
            ["pin", number] => match device.board.pin(number.parse().expect("a pin")) {
                Some(true) => "high".into(),
                Some(false) => "low".into(),
                None => "free".into(),
            },
            ["trust", publisher] => {
                device.over_cable(Request::Trust(Publisher {
                    key: key(publisher).expect("a key"),
                    name: "EvolOS".try_into().expect("a short name"),
                }));
                "done".into()
            }
            ["pack", version] => write_hex(&firmware_file(version, 1)),
            ["firmware"] => device.board.firmware().into(),
            ["permits"] => match device.over_cable(Request::Permits) {
                Reply::Permits(all) => listed(
                    all.iter()
                        .map(|one| format!("{} {}", one.key, one.function)),
                ),
                other => panic!("{other:?}"),
            },
            ["targets"] => match device.over_cable(Request::Targets) {
                Reply::Targets(all) => listed(all.iter().map(|one| {
                    let places: Vec<_> = one.places().map(|place| place.to_string()).collect();
                    let (places, function) = (places.join(","), &one.function);
                    format!("{} {places} {function} as {}", one.key, one.name)
                })),
                other => panic!("{other:?}"),
            },
            ["rule", ref output @ ..] => {
                device.over_cable(Request::SetRule(Rule {
                    output: output.join(" ").as_str().try_into().expect("a short name"),
                    runs: true,
                    when: When::Repeat {
                        on: *TIMES.end(),
                        off: *TIMES.start(),
                    },
                    longest: None,
                }));
                "done".into()
            }
            ["call"] => match device.call() {
                Some((places, first)) => {
                    let places: Vec<_> = places.iter().map(IpAddr::to_string).collect();
                    format!("{} {}", places.join(","), write_hex(&first))
                }
                None => "quiet".into(),
            },
            ["hear", ref bytes @ ..] => {
                let bytes = bytes.first().map(|bytes| read_hex(bytes));
                let next = device.hear(bytes.as_deref());
                next.map_or("done".into(), |next| write_hex(&next))
            }
            _ => panic!("unknown line: {line}"),
        };
        println!("{answer}");
    }
}

fn listed(all: impl Iterator<Item = String>) -> String {
    all.collect::<Vec<_>>().join("; ")
}

fn write_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn read_hex(text: &str) -> Vec<u8> {
    let pairs = (0..text.len()).step_by(2);
    let bytes = pairs.map(|at| u8::from_str_radix(&text[at..at + 2], 16));
    bytes.collect::<Result<_, _>>().expect("bytes")
}
