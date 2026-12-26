//! A device for the boot test. `tests/qemu/fake_device.py` gives it an address
//! and carries the bytes, one line for each step:
//!
//! ```text
//! key                      its public key
//! own KEY RIGHTS           what `cable owners add` does
//! data CONNECTION BYTES    bytes from the network
//! pin NUMBER               what the board does with a pin
//! ```

use std::{
    collections::BTreeMap,
    io::{BufRead, stdin},
};

use evolos_cable::{key, rights};
use evolos_device::{Function, Kind, Owner, Request};
use evolos_fake_device::{FakeDevice, Place};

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
    let mut device = FakeDevice::new(&[light]);
    let mut places: BTreeMap<String, Place> = BTreeMap::new();
    for line in stdin().lock().lines().map_while(Result::ok) {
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
                    Some(answer) => answer.iter().map(|byte| format!("{byte:02x}")).collect(),
                    None => {
                        places.remove(connection);
                        "close".into()
                    }
                }
            }
            ["pin", number] => match device.board.pin(number.parse().expect("a pin")) {
                Some(true) => "high".into(),
                Some(false) => "low".into(),
                None => "free".into(),
            },
            _ => panic!("unknown line: {line}"),
        };
        println!("{answer}");
    }
}

fn read_hex(text: &str) -> Vec<u8> {
    let pairs = (0..text.len()).step_by(2);
    let bytes = pairs.map(|at| u8::from_str_radix(&text[at..at + 2], 16));
    bytes.collect::<Result<_, _>>().expect("bytes")
}
