//! The access points nearby, as their beacons describe them.

use alloc::{collections::BTreeMap, vec::Vec};
use core::time::Duration;
use evolos_protocol::{MAX_NETWORK_NAME, MAX_NETWORKS, Safety, Station, WifiNetwork};

use crate::frames::{
    self, BEACON, CHANNEL, Frame, HT_OPERATION, MORE_RATES, NAME, OLD_STATIONS, PROBE_RESPONSE,
    RATES, RSN, RSN_MORE, VENDOR, elements, number,
};
use crate::safety::{Login, OPEN, Offer, Way, proven_elements};

/// In 500 kbit/s. The slow ones are for old stations at 2.4 GHz.
pub const OWN_RATES: [u8; 12] = [2, 4, 11, 22, 12, 18, 24, 36, 48, 72, 96, 108];
const BASIC: u8 = 0x80;
const MOST: usize = 128;
/// An access point sends about ten beacons in a second.
const KEPT: Duration = Duration::from_secs(90);

const ENCRYPTED: u16 = 0x10;
const SHORT_PREAMBLE: u16 = 0x20;
const SHORT_SLOT: u16 = 0x400;
const PROTECT: u8 = 0x02;
/// The type of the element of the old WPA.
const OLD_WPA: [u8; 4] = [0x00, 0x50, 0xf2, 1];

#[derive(Clone, Debug)]
pub struct AccessPoint {
    pub station: Station,
    pub name: Vec<u8>,
    pub signal: i8,
    pub seen: Duration,
    pub ways: Result<Vec<Way>, Safety>,
    /// Both elements that the handshake has to repeat.
    pub offered: [Vec<u8>; 2],
}

impl AccessPoint {
    fn read(frame: &Frame, channel: u8, signal: i8, now: Duration) -> Option<Self> {
        let (fixed, body) = frame.body.split_first_chunk::<12>()?;
        let abilities = number(fixed, 10)?;
        let mut offer = Offer {
            privacy: abilities & ENCRYPTED != 0,
            ..Offer::default()
        };
        let mut station = Station {
            address: frame.access_point,
            channel,
            interval: number(fixed, 8)?.max(10),
            rates: Vec::new(),
            short_preamble: abilities & SHORT_PREAMBLE != 0,
            short_slot: abilities & SHORT_SLOT != 0,
            protect: false,
            safe_farewells: false,
        };
        let mut name = None;
        for (id, content) in elements(body) {
            match (id, content) {
                (NAME, _) if content.len() <= MAX_NETWORK_NAME => name = Some(content),
                (RATES | MORE_RATES, _) => station.rates.extend(content),
                (CHANNEL, [number, ..]) | (HT_OPERATION, [number, ..]) => station.channel = *number,
                (OLD_STATIONS, [flags, ..]) => station.protect = flags & PROTECT != 0,
                (RSN, _) => offer.rsn = offer.rsn.or(Some(content)),
                (RSN_MORE, _) => offer.rsn_more = offer.rsn_more.or(Some(content)),
                (VENDOR, _) if content.starts_with(&OLD_WPA) => offer.old_wpa = true,
                _ => {}
            }
        }
        station
            .rates
            .retain(|rate| OWN_RATES.contains(&(rate & !BASIC)));
        station.rates.sort_unstable_by_key(|rate| rate & !BASIC);
        station.rates.dedup_by_key(|rate| *rate & !BASIC);
        // Some hide the name and send zeros.
        let name = name?;
        let is_hidden = name.iter().all(|it| *it == 0);
        Some(Self {
            ways: offer.ways(),
            station,
            name: if is_hidden { Vec::new() } else { name.into() },
            signal,
            seen: now,
            offered: proven_elements(body),
        })
    }

    fn safety(&self) -> Safety {
        match &self.ways {
            Ok(ways) => ways.first().map_or(Safety::Unknown, |way| way.safety()),
            Err(why) => *why,
        }
    }
}

/// What a person agreed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Open,
    Password,
    /// This network could do WPA3 before, so anything else is a trick.
    OnlyWpa3,
}

impl Wish {
    fn takes(self, way: &Way) -> bool {
        match self {
            Wish::Open => *way == OPEN,
            Wish::Password => way.login.is_some(),
            Wish::OnlyWpa3 => way.login == Some(Login::Sae),
        }
    }
}

#[derive(Default)]
pub struct Nearby(Vec<AccessPoint>);

impl Nearby {
    pub fn hear(&mut self, frame: &Frame, channel: u8, signal: i8, now: Duration) {
        if !matches!(frame.kind, BEACON | PROBE_RESPONSE) {
            return;
        }
        let Some(mut new) = AccessPoint::read(frame, channel, signal, now) else {
            return;
        };
        self.forget_old(now);
        let known = self
            .0
            .iter()
            .position(|it| it.station.address == new.station.address);
        if let Some(index) = known {
            let old = self.0.swap_remove(index);
            if new.name.is_empty() {
                new.name = old.name;
            }
            // Neighbor channels hear it as well, but weaker.
            if new.station.channel != channel {
                new.signal = old.signal.max(signal);
            }
        }
        if self.0.len() == MOST {
            let weakest = (0..MOST).min_by_key(|index| self.0[*index].signal);
            self.0.swap_remove(weakest.unwrap_or_default());
        }
        self.0.push(new);
    }

    pub fn forget_old(&mut self, now: Duration) {
        self.0.retain(|it| it.seen + KEPT > now);
    }

    /// Each network once, the strongest first. A name that nobody can read
    /// stays out.
    pub fn networks(&self, is_known: impl Fn(&str) -> bool) -> Vec<WifiNetwork> {
        let mut best: BTreeMap<&str, (Safety, i8)> = BTreeMap::new();
        for access_point in &self.0 {
            let Some(name) = readable(&access_point.name) else {
                continue;
            };
            let this = (access_point.safety(), access_point.signal);
            let entry = best.entry(name).or_insert(this);
            if (this.0, -i16::from(this.1)) < (entry.0, -i16::from(entry.1)) {
                *entry = this;
            }
        }
        let mut networks: Vec<WifiNetwork> = best
            .into_iter()
            .map(|(name, (safety, signal))| WifiNetwork {
                known: is_known(name),
                name: name.into(),
                signal,
                safety,
            })
            .collect();
        networks.sort_by_key(|it| core::cmp::Reverse(it.signal));
        networks.truncate(MAX_NETWORKS);
        networks
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.iter().any(|it| it.name == name.as_bytes())
    }

    /// WPA3 first, then the strongest.
    pub fn best(&self, name: &str, wish: Wish, without: &[[u8; 6]]) -> Option<(AccessPoint, Way)> {
        self.0
            .iter()
            .filter(|it| it.name == name.as_bytes() && !without.contains(&it.station.address))
            .filter_map(|it| {
                let ways = it.ways.as_ref().ok()?;
                Some((it, *ways.iter().find(|way| wish.takes(way))?))
            })
            .max_by_key(|(it, way)| (way.login == Some(Login::Sae), it.signal))
            .map(|(it, way)| (it.clone(), way))
    }
}

pub fn readable(name: &[u8]) -> Option<&str> {
    let name = core::str::from_utf8(name).ok()?;
    (!name.trim().is_empty() && !name.contains(char::is_control)).then_some(name)
}

/// The rates of both sides, as the element for the access point.
pub fn rate_elements(station: &Station) -> Vec<u8> {
    let (first, more) = station.rates.split_at(station.rates.len().min(8));
    let mut elements = frames::element(RATES, first);
    if !more.is_empty() {
        elements.extend(frames::element(MORE_RATES, more));
    }
    elements
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frames::{element, write};

    const NOW: Duration = Duration::from_secs(1000);

    fn beacon(address: u8, name: &[u8], abilities: u16, more: &[u8]) -> Vec<u8> {
        let mut body = vec![0; 8];
        body.extend(100_u16.to_le_bytes());
        body.extend(abilities.to_le_bytes());
        body.extend(element(NAME, name));
        body.extend(element(RATES, &[0x82, 0x84, 0x8b, 0x96, 0xff]));
        body.extend(element(CHANNEL, &[6]));
        body.extend(element(OLD_STATIONS, &[3]));
        body.extend(element(MORE_RATES, &[12, 0x98, 36, 108]));
        body.extend(more);
        write(BEACON, [address; 6], [address; 6], false, &body)
    }

    fn protected(login: Login) -> Vec<u8> {
        Way {
            login: Some(login),
            safe_farewells: login == Login::Sae,
            by_hash: false,
        }
        .elements()
    }

    fn hear(nearby: &mut Nearby, beacon: &[u8], signal: i8) {
        nearby.hear(&Frame::read(beacon).unwrap(), 6, signal, NOW);
    }

    #[test]
    fn a_beacon_describes_its_access_point() {
        let mut nearby = Nearby::default();
        let abilities = ENCRYPTED | SHORT_SLOT;
        hear(
            &mut nearby,
            &beacon(1, b"Home", abilities, &protected(Login::Password)),
            -50,
        );
        let (found, way) = nearby.best("Home", Wish::Password, &[]).unwrap();
        assert_eq!(way.login, Some(Login::Password));
        let expected = Station {
            address: [1; 6],
            channel: 6,
            interval: 100,
            rates: vec![0x82, 0x84, 0x8b, 12, 0x96, 0x98, 36, 108],
            short_preamble: false,
            short_slot: true,
            protect: true,
            safe_farewells: false,
        };
        assert_eq!(found.station, expected);
        assert_eq!(rate_elements(&expected), element(RATES, &expected.rates));
    }

    #[test]
    fn each_network_is_there_once() {
        let mut nearby = Nearby::default();
        let safe = protected(Login::Sae);
        hear(&mut nearby, &beacon(1, b"Home", ENCRYPTED, &safe), -70);
        hear(&mut nearby, &beacon(2, b"Home", ENCRYPTED, &safe), -40);
        hear(&mut nearby, &beacon(3, b"Home", 0, &[]), -10);
        hear(&mut nearby, &beacon(4, b"Old", ENCRYPTED, &[]), -30);
        hear(&mut nearby, &beacon(5, b"\0\0\0", ENCRYPTED, &safe), -20);
        hear(&mut nearby, &beacon(6, b"\xff\xfe", ENCRYPTED, &safe), -20);
        hear(&mut nearby, &beacon(7, b"a\x1b[2J", 0, &[]), -20);
        let network = |name: &str, signal, safety, known| WifiNetwork {
            name: name.into(),
            signal,
            safety,
            known,
        };
        assert_eq!(
            nearby.networks(|name| name == "Home"),
            [
                network("Old", -30, Safety::Broken, false),
                network("Home", -40, Safety::Wpa3, true),
            ]
        );
    }

    #[test]
    fn nobody_can_replace_a_safe_network_by_a_weaker_one() {
        let mut nearby = Nearby::default();
        hear(
            &mut nearby,
            &beacon(1, b"Home", ENCRYPTED, &protected(Login::Sae)),
            -80,
        );
        hear(
            &mut nearby,
            &beacon(2, b"Home", ENCRYPTED, &protected(Login::Password)),
            -20,
        );
        hear(&mut nearby, &beacon(3, b"Home", 0, &[]), -10);
        let best = |wish, without: &[[u8; 6]]| {
            let best = nearby.best("Home", wish, without);
            best.map(|(it, _)| it.station.address[0])
        };
        assert_eq!(best(Wish::Password, &[]), Some(1));
        assert_eq!(best(Wish::Password, &[[1; 6]]), Some(2));
        assert_eq!(best(Wish::OnlyWpa3, &[[1; 6]]), None);
        assert_eq!(best(Wish::Open, &[]), Some(3));
    }

    #[test]
    fn a_hidden_network_keeps_the_name_it_told() {
        let mut nearby = Nearby::default();
        hear(&mut nearby, &beacon(1, b"Home", 0, &[]), -50);
        hear(&mut nearby, &beacon(1, b"", 0, &[]), -51);
        assert!(nearby.has("Home"));
        assert_eq!(nearby.0.len(), 1);
    }

    #[test]
    fn the_list_has_an_end() {
        let mut nearby = Nearby::default();
        for index in 0..=255 {
            let signal = -(i16::from(index) / 4) as i8 - 20;
            hear(
                &mut nearby,
                &beacon(index, &[b'a', b'0' + index % 64], 0, &[]),
                signal,
            );
        }
        assert_eq!(nearby.0.len(), MOST);
        assert!(nearby.networks(|_| false).len() <= MAX_NETWORKS);
        nearby.forget_old(NOW + KEPT);
        assert!(nearby.0.is_empty());
    }

    #[test]
    fn a_cut_beacon_does_no_harm() {
        let beacon = beacon(1, b"Home", ENCRYPTED, &protected(Login::Sae));
        for length in 24..beacon.len() {
            let frame = Frame::read(&beacon[..length]).unwrap();
            Nearby::default().hear(&frame, 6, -50, NOW);
        }
    }
}
