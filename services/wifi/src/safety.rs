//! What an access point offers to protect a network, as IEEE 802.11-2020 has
//! it in 9.4.2.24, and what EvolOS takes of it.

use alloc::vec::Vec;
use evolos_protocol::Safety;

use crate::frames::{self, RSN, RSN_MORE, element};

/// The first bytes of everything that the standard itself names.
const STANDARD: [u8; 3] = [0x00, 0x0f, 0xac];
const TKIP: u8 = 2;
const CCMP: u8 = 4;
/// Proves farewells to all with AES-CMAC.
const BIP: u8 = 6;
const WEP: [u8; 2] = [1, 5];
const COMPANY: [u8; 6] = [1, 3, 5, 11, 12, 13];
const NEEDS_SAFE_FAREWELLS: u16 = 0x40;
const HAS_SAFE_FAREWELLS: u16 = 0x80;
/// In [`RSN_MORE`]: the point of a password comes without a loop.
const HASH: u8 = 0x20;

/// How to prove that one knows the password. The number is from the standard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Login {
    /// WPA2.
    Password = 2,
    /// WPA2 with a newer hash.
    PasswordSha256 = 6,
    /// WPA3.
    Sae = 8,
}

/// The way into a network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    /// Nothing if the network is open.
    pub login: Option<Login>,
    /// Farewells and the like are protected as well.
    pub safe_farewells: bool,
    /// The point of the password comes without a loop.
    pub by_hash: bool,
}

pub const OPEN: Way = Way {
    login: None,
    safe_farewells: false,
    by_hash: false,
};

impl Way {
    pub fn safety(self) -> Safety {
        match self.login {
            None => Safety::Open,
            Some(Login::Sae) => Safety::Wpa3,
            Some(_) => Safety::Wpa2,
        }
    }

    /// Tells the access point what this PC chose.
    pub fn elements(self) -> Vec<u8> {
        let Some(login) = self.login else {
            return Vec::new();
        };
        let [a, b, c] = STANDARD;
        let mut content = Vec::from([1, 0, a, b, c, CCMP, 1, 0, a, b, c, CCMP, 1, 0]);
        content.extend([a, b, c, login as u8]);
        if self.safe_farewells {
            content.extend(HAS_SAFE_FAREWELLS.to_le_bytes());
            content.extend([0, 0, a, b, c, BIP]);
        } else {
            content.extend([0, 0]);
        }
        let mut elements = element(RSN, &content);
        if self.by_hash {
            elements.extend(element(RSN_MORE, &[HASH]));
        }
        elements
    }
}

/// What a beacon says about safety.
#[derive(Default)]
pub struct Offer<'a> {
    pub rsn: Option<&'a [u8]>,
    pub rsn_more: Option<&'a [u8]>,
    /// The element of the old WPA is there.
    pub old_wpa: bool,
    /// Data is encrypted somehow.
    pub privacy: bool,
}

impl Offer<'_> {
    /// All ways into the network that EvolOS takes, the best first, or why it
    /// takes none.
    pub fn ways(&self) -> Result<Vec<Way>, Safety> {
        let Some(rsn) = self.rsn else {
            return match self.old_wpa || self.privacy {
                true => Err(Safety::Broken),
                false => Ok(Vec::from([OPEN])),
            };
        };
        let rsn = Rsn::read(rsn).ok_or(Safety::Unknown)?;
        let is_broken = |suite: [u8; 4]| {
            suite[..3] == STANDARD && (suite[3] == TKIP || WEP.contains(&suite[3]))
        };
        if is_broken(rsn.group) || rsn.pairwise.iter().all(|it| is_broken(*it)) {
            return Err(Safety::Broken);
        }
        if !is(rsn.group, CCMP) || !rsn.pairwise.iter().any(|it| is(*it, CCMP)) {
            return Err(Safety::Unknown);
        }
        let safe_farewells = rsn.abilities & HAS_SAFE_FAREWELLS != 0 && is(rsn.farewells, BIP);
        let needs_them = rsn.abilities & NEEDS_SAFE_FAREWELLS != 0;
        let by_hash = self
            .rsn_more
            .is_some_and(|it| it.first().is_some_and(|it| it & HASH != 0));
        let ways: Vec<Way> = [Login::Sae, Login::PasswordSha256, Login::Password]
            .into_iter()
            .filter(|login| rsn.logins.iter().any(|it| is(*it, *login as u8)))
            .filter(|login| safe_farewells || !(needs_them || *login == Login::Sae))
            .map(|login| Way {
                login: Some(login),
                safe_farewells,
                by_hash: by_hash && login == Login::Sae,
            })
            .collect();
        let is_company = |suite: &[u8; 4]| suite[..3] == STANDARD && COMPANY.contains(&suite[3]);
        match ways.is_empty() {
            false => Ok(ways),
            true if rsn.logins.iter().any(is_company) => Err(Safety::Company),
            true => Err(Safety::Unknown),
        }
    }
}

fn is(suite: [u8; 4], number: u8) -> bool {
    suite[..3] == STANDARD && suite[3] == number
}

struct Rsn {
    group: [u8; 4],
    pairwise: Vec<[u8; 4]>,
    logins: Vec<[u8; 4]>,
    abilities: u16,
    farewells: [u8; 4],
}

impl Rsn {
    /// The element may end after each part. Then the standard says what holds.
    fn read(mut data: &[u8]) -> Option<Self> {
        let [a, b, c] = STANDARD;
        let mut rsn = Rsn {
            group: [a, b, c, CCMP],
            pairwise: Vec::from([[a, b, c, CCMP]]),
            logins: Vec::from([[a, b, c, 1]]),
            abilities: 0,
            farewells: [a, b, c, BIP],
        };
        if take(&mut data)? != [1, 0] {
            return None;
        }
        if !data.is_empty() {
            rsn.group = take(&mut data)?;
        }
        for list in [&mut rsn.pairwise, &mut rsn.logins] {
            if !data.is_empty() {
                *list = take_all(&mut data)?;
            }
        }
        if !data.is_empty() {
            rsn.abilities = u16::from_le_bytes(take(&mut data)?);
        }
        if !data.is_empty() {
            let names = u16::from_le_bytes(take(&mut data)?);
            for _ in 0..names {
                take::<16>(&mut data)?;
            }
        }
        if !data.is_empty() {
            rsn.farewells = take(&mut data)?;
        }
        Some(rsn)
    }
}

fn take<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
    let (taken, rest) = data.split_first_chunk::<N>()?;
    *data = rest;
    Some(*taken)
}

fn take_all(data: &mut &[u8]) -> Option<Vec<[u8; 4]>> {
    let count = u16::from_le_bytes(take(data)?);
    (0..count).map(|_| take(data)).collect()
}

/// The two elements of a beacon that the handshake has to repeat.
pub fn proven_elements(body: &[u8]) -> [Vec<u8>; 2] {
    [RSN, RSN_MORE].map(|wanted| {
        let mut all = frames::elements(body);
        let found = all.find(|(id, _)| *id == wanted);
        found.map(|(_, content)| content.into()).unwrap_or_default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: Offer = Offer {
        rsn: None,
        rsn_more: None,
        old_wpa: false,
        privacy: false,
    };

    fn rsn(group: u8, pairwise: &[u8], logins: &[u8], abilities: u16) -> Vec<u8> {
        let mut data = vec![1, 0, 0, 0x0f, 0xac, group];
        for list in [pairwise, logins] {
            data.extend([list.len() as u8, 0]);
            list.iter().for_each(|it| data.extend([0, 0x0f, 0xac, *it]));
        }
        data.extend(abilities.to_le_bytes());
        data
    }

    fn ways(rsn: &[u8]) -> Result<Vec<Way>, Safety> {
        let rsn = Some(rsn);
        Offer { rsn, ..EMPTY }.ways()
    }

    fn logins(rsn: &[u8]) -> Vec<Login> {
        let ways = ways(rsn).unwrap();
        ways.iter().filter_map(|it| it.login).collect()
    }

    #[test]
    fn networks_without_new_protection_are_open_or_broken() {
        assert_eq!(EMPTY.ways(), Ok(vec![OPEN]));
        let wep = Offer {
            privacy: true,
            ..EMPTY
        };
        let old_wpa = Offer {
            old_wpa: true,
            privacy: true,
            ..EMPTY
        };
        assert_eq!(wep.ways(), Err(Safety::Broken));
        assert_eq!(old_wpa.ways(), Err(Safety::Broken));
    }

    #[test]
    fn the_best_way_comes_first() {
        assert_eq!(logins(&rsn(4, &[4], &[2], 0)), [Login::Password]);
        let both = rsn(4, &[4], &[2, 6, 8], 0x80);
        let all = [Login::Sae, Login::PasswordSha256, Login::Password];
        assert_eq!(logins(&both), all);
        assert_eq!(ways(&both).unwrap()[0].safety(), Safety::Wpa3);
        assert!(ways(&both).unwrap().iter().all(|it| it.safe_farewells));
    }

    #[test]
    fn wpa3_needs_safe_farewells() {
        assert_eq!(logins(&rsn(4, &[4], &[2, 8], 0)), [Login::Password]);
        assert_eq!(ways(&rsn(4, &[4], &[8], 0)), Err(Safety::Unknown));
        let mut other = rsn(4, &[4], &[2, 8], 0xc0);
        other.extend([0, 0, 0, 0x0f, 0xac, 12]);
        assert_eq!(ways(&other), Err(Safety::Unknown), "another cipher");
    }

    #[test]
    fn broken_ciphers_are_refused() {
        assert_eq!(ways(&rsn(2, &[2], &[2], 0)), Err(Safety::Broken));
        assert_eq!(ways(&rsn(2, &[4, 2], &[2], 0)), Err(Safety::Broken));
        assert_eq!(ways(&rsn(5, &[4], &[2], 0)), Err(Safety::Broken));
        assert_eq!(logins(&rsn(4, &[2, 4], &[2], 0)), [Login::Password]);
        assert_eq!(ways(&rsn(9, &[9], &[2], 0)), Err(Safety::Unknown));
    }

    #[test]
    fn a_company_asks_for_a_user() {
        assert_eq!(ways(&rsn(4, &[4], &[1], 0)), Err(Safety::Company));
        assert_eq!(ways(&[1, 0]), Err(Safety::Company), "the default");
        assert_eq!(ways(&rsn(4, &[4], &[18], 0x80)), Err(Safety::Unknown));
    }

    #[test]
    fn a_cut_element_is_unknown() {
        let mut full = rsn(4, &[4], &[2], 0x80);
        full.extend([1, 0]);
        full.extend([7; 16]);
        full.extend([0, 0x0f, 0xac, BIP]);
        assert_eq!(logins(&full), [Login::Password]);
        let fine = [2, 6, 12, 18, 20, 38, 42];
        for length in 0..full.len() {
            let is_cut = ways(&full[..length]) == Err(Safety::Unknown);
            assert_eq!(is_cut, !fine.contains(&length), "{length}");
        }
        assert_eq!(ways(&[1, 0, 0, 15, 172, 4, 255, 255]), Err(Safety::Unknown));
        assert_eq!(ways(&[2, 0]), Err(Safety::Unknown));
    }

    #[test]
    fn the_answer_can_be_read_again() {
        let way = Way {
            login: Some(Login::Sae),
            safe_farewells: true,
            by_hash: true,
        };
        let elements = way.elements();
        let [rsn, rsn_more] = proven_elements(&elements);
        let offer = Offer {
            rsn: Some(&rsn),
            rsn_more: Some(&rsn_more),
            ..EMPTY
        };
        assert_eq!(offer.ways(), Ok(vec![way]));
        assert!(OPEN.elements().is_empty());
    }
}
