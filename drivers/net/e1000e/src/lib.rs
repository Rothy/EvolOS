//! Driver logic for the network cards of Intel, without the hardware.
//! `SOURCES.md` names the source of every constant.
#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod card;
pub mod chipset;
#[cfg(test)]
mod fake;
pub mod i82574;
pub mod phy;
pub mod registers;
pub mod ring;

/// Cards that start in the same way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    /// A card of its own, for example the 82574L.
    Card,
    /// Part of a chipset of the generations 100 and 200, for example the
    /// I219-V.
    Chipset100,
    /// Part of a chipset of the generations 300 and 400.
    Chipset300,
}

impl Family {
    pub fn of(device: u16) -> Option<Family> {
        Some(match device {
            0x10D3 | 0x10F6 => Family::Card,
            0x156F | 0x1570 | 0x15B7..=0x15B9 | 0x15D6..=0x15D8 | 0x15E3 | 0x0D53 | 0x0D55 => {
                Family::Chipset100
            }
            0x15BB..=0x15BE | 0x15DF..=0x15E2 | 0x0D4C..=0x0D4F => Family::Chipset300,
            _ => return None,
        })
    }

    pub fn is_chipset(self) -> bool {
        self != Family::Card
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_id_in_the_manifest_has_a_family() {
        let ids: Vec<u16> = include_str!("../driver.toml")
            .lines()
            .filter_map(|line| line.strip_prefix("device = \"")?.strip_suffix('"'))
            .map(|id| u16::from_str_radix(id, 16).unwrap())
            .collect();
        assert_eq!(ids.len(), 25);
        assert!(ids.iter().all(|id| Family::of(*id).is_some()));
        let known = (0..=u16::MAX).filter(|id| Family::of(*id).is_some());
        assert_eq!(known.count(), ids.len());
    }

    #[test]
    fn families_are_told_apart() {
        assert_eq!(Family::of(0x10D3), Some(Family::Card));
        assert_eq!(Family::of(0x15B8), Some(Family::Chipset100));
        assert_eq!(Family::of(0x15BE), Some(Family::Chipset300));
        assert_eq!(Family::of(0x100E), None);
    }
}
