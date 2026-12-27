//! Decides whether a list describes a newer version by somebody we trust. No
//! other cell decides that.

use alloc::vec::Vec;
use evolos_release::{List, NAMESPACE, PublicKey, Refusal, Shape, open};

/// The people who may sign. Builds for tests know somebody else instead, and
/// `tools/release.py` refuses to publish those.
pub fn trusted() -> Vec<PublicKey> {
    let file = include_str!("../update-keys.pub");
    read(option_env!("EVOLOS_TEST_UPDATE_KEY").unwrap_or(file))
}

fn read(file: &str) -> Vec<PublicKey> {
    file.lines().filter_map(PublicKey::read).collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not signed by one of them, or changed afterwards.
    Signature(Refusal),
    /// Signed, but this version of EvolOS cannot use it.
    Unusable,
    /// It is this version or an older one.
    NotNewer,
}

/// Returns the list and its text without the signature.
pub fn check<'a>(
    data: &'a [u8],
    trusted: &[PublicKey],
    running: u32,
) -> Result<(List, &'a str), Refused> {
    let text = open(data, NAMESPACE, trusted).map_err(Refused::Signature)?;
    let list = List::read(text).ok_or(Refused::Unusable)?;
    Shape::new(&list).ok_or(Refused::Unusable)?;
    if list.number <= running {
        return Err(Refused::NotNewer);
    }
    Ok((list, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = include_str!("../tests/key.pub");
    /// Number 5, signed with the key above, whose private half is gone.
    const SIGNED: &[u8] = include_bytes!("../tests/signed.txt");
    /// Signed with the same key, but no version of EvolOS.
    const NO_VERSION: &[u8] = include_bytes!("../tests/no-version.txt");

    #[test]
    fn a_newer_version_by_a_known_person_is_accepted() {
        let (list, text) = check(SIGNED, &read(KEY), 4).unwrap();
        assert_eq!((list.number, list.files.len()), (5, 3));
        assert_eq!(List::read(text), Some(list));
    }

    #[test]
    fn an_older_version_is_refused_although_it_is_signed() {
        for running in [5, 6, u32::MAX] {
            let refused = check(SIGNED, &read(KEY), running);
            assert_eq!(refused, Err(Refused::NotNewer));
        }
    }

    #[test]
    fn without_a_key_nothing_is_accepted() {
        let nobody = read("# ssh-ed25519 later\n\n");
        assert!(nobody.is_empty());
        let refused = check(SIGNED, &nobody, 0);
        assert_eq!(refused, Err(Refused::Signature(Refusal::Stranger)));
    }

    #[test]
    fn a_changed_list_is_refused() {
        let mut changed = SIGNED.to_vec();
        let place = changed.windows(6).position(|word| word == b"number");
        changed[place.unwrap() + 7] = b'9';
        let refused = check(&changed, &read(KEY), 0);
        assert_eq!(refused, Err(Refused::Signature(Refusal::Changed)));
    }

    #[test]
    fn a_list_without_a_kernel_is_no_version() {
        let refused = check(NO_VERSION, &read(KEY), 0);
        assert_eq!(refused, Err(Refused::Unusable));
    }

    #[test]
    fn the_file_with_the_keys_can_be_read() {
        let file = include_str!("../update-keys.pub");
        let lines = file.lines().filter(|line| !line.starts_with('#'));
        assert_eq!(read(file).len(), lines.count());
    }
}
