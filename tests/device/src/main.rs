//! A device for the boot test. `tests/qemu/fake_device.py` gives it an address
//! and carries the bytes, one line for each step:
//!
//! ```text
//! key                      its public key
//! own KEY RIGHTS           what `cable owners add` does
//! data CONNECTION BYTES    bytes from the network
//! cable BYTES              bytes from USB
//! wifi ADDRESS...          gives the device these in any Wi-Fi it joins
//! network NAME PASSWORD ADDRESS...
//!                          the same, but only in this Wi-Fi and with this password
//! login                    which Wi-Fi it has, with the password, or `none`
//! pin NUMBER               what the board does with a pin
//! trust KEY                what `cable publishers add` does
//! pack VERSION             a new firmware, signed by somebody it does not know
//! bare                     takes everything off the board, so that it is a new
//!                          ESP32-C3 at the cable. Returns the file for it
//! apply PIN MILLIVOLTS     holds a pin at this voltage
//! window open|closed       moves the magnet at the contact
//! temperature THOUSANDTHS  a thermometer on the bus measures this
//! firmware                 the version that runs
//! permits                  which devices may use what here
//! targets                  which outputs of other devices it uses
//! rule OUTPUT              a rule wants this output on
//! call                     where its rules want something, and what to send there
//! hear [BYTES]             the answer. Returns what to send next, or `done`
//! ```
//!
//! It has a garden light, a light sensor and a screen. With the argument `thermometer`, it
//! has only that, so it measures and can switch nothing. With `window`, it has a contact at
//! a window too.

use std::{
    collections::BTreeMap,
    env,
    io::{BufRead, stdin},
    net::IpAddr,
};

use evolos_cable::{key, rights};
use evolos_device::{
    Access, Function, Kind, NetworkProblem, Owner, Publisher, Pull, Reply, Request, Rule, TIMES,
    When,
};
use evolos_fake_device::{
    BareBoard, FakeDevice, LIGHT_SENSOR, Place, SCREEN, THERMOMETER, firmware_file, signed,
};

const LIGHT: u8 = 8;
const WINDOW: u8 = 4;
/// What a new board gets.
const CHIP: &str = "ESP32-C3";
const VERSION: &str = "0.9.0";

/// The only Wi-Fi around the device.
struct Wifi {
    /// Name and password. Without them, it takes everybody.
    login: Option<(String, String)>,
    addresses: Vec<IpAddr>,
}

impl Wifi {
    fn new(login: Option<(&str, &str)>, addresses: &[&str]) -> Self {
        let addresses = addresses.iter().map(|address| address.parse());
        Self {
            login: login.map(|(name, password)| (name.into(), password.into())),
            addresses: addresses.collect::<Result<_, _>>().expect("addresses"),
        }
    }

    fn refuses(&self, access: &Access) -> Option<NetworkProblem> {
        let (name, password) = self.login.as_ref()?;
        if *name != access.name.as_str() {
            return Some(NetworkProblem::NotFound);
        }
        (*password != access.password.0.as_str()).then_some(NetworkProblem::Password)
    }
}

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
    let window = Function {
        name: "window".try_into().expect("a short name"),
        pin: WINDOW,
        // The usual contact is closed while its magnet is near, and leads to the ground.
        kind: Kind::Input {
            active_low: true,
            pull: Pull::Up,
        },
    };
    let has = |part: &str| env::args().skip(1).any(|word| word == part);
    let is_thermometer = has("thermometer");
    let mut functions = vec![bus];
    if !is_thermometer {
        functions.insert(0, light);
    }
    if has("window") {
        functions.push(window);
    }
    let mut device = FakeDevice::new(&functions);
    device.board.force(WINDOW, false);
    if is_thermometer {
        device.board.plug(THERMOMETER);
    } else {
        device.board.plug(LIGHT_SENSOR);
        device.board.plug(SCREEN);
    }
    let mut wifi: Option<Wifi> = None;
    let mut joined = device.node.network().0;
    let mut places: BTreeMap<String, Place> = BTreeMap::new();
    let mut bare: Option<BareBoard> = None;
    // More than one piece of the memory.
    let firmware: Vec<u8> = (0..100_000).map(|byte| (byte / 3) as u8).collect();
    for line in stdin().lock().lines().map_while(Result::ok) {
        device.node.work();
        device.node.run();
        if device.start_if_wanted() {
            places.clear();
        }
        let (turn, access) = device.node.network();
        if turn != joined
            && let (Some(access), Some(wifi)) = (&access, &wifi)
        {
            // It is asked again and again, as often as a real one tries.
            if let Some(problem) = wifi.refuses(access) {
                device.node.network_failed(turn, problem);
            } else {
                let addresses = wifi.addresses.iter().copied().collect();
                device.node.network_connected(turn, &addresses, -50);
                joined = turn;
            }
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
            ["cable", bytes] => {
                let bytes = read_hex(bytes);
                let answer = bare.as_mut().map(|bare| bare.arrived(&bytes, &firmware));
                if let Some(Some(answer)) = answer {
                    write_hex(&answer)
                } else {
                    if bare.take().is_some() {
                        device.board.set_chip(CHIP);
                        device.board.set_firmware(VERSION);
                    }
                    write_hex(&device.arrived_by_cable(&bytes))
                }
            }
            ["bare"] => {
                bare = Some(BareBoard::default());
                write_hex(&signed(CHIP, VERSION, 1, &firmware))
            }
            ["apply", pin, millivolts] => {
                let pin = pin.parse().expect("a pin");
                let millivolts = millivolts.parse().expect("millivolts");
                device.board.apply(pin, millivolts);
                "done".into()
            }
            ["window", place] => {
                device.board.force(WINDOW, place == "open");
                "done".into()
            }
            ["temperature", degrees] => {
                device.board.unplug(THERMOMETER);
                device.board.plug(THERMOMETER);
                device.board.warm(degrees.parse().expect("a number"));
                "done".into()
            }
            ["wifi", ref places @ ..] => {
                wifi = Some(Wifi::new(None, places));
                "done".into()
            }
            ["network", name, password, ref places @ ..] => {
                wifi = Some(Wifi::new(Some((name, password)), places));
                "done".into()
            }
            ["login"] => match device.node.network().1 {
                Some(access) => format!("{} {}", access.name, access.password.0),
                None => "none".into(),
            },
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
