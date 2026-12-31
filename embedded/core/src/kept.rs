//! What survives without power. Each thing has two slots, and a new version
//! replaces the older one. A power cut leaves at least one.

use evolos_device::frame::checksum;
use serde::{Serialize, de::DeserializeOwned};

use crate::Board;

pub const SLOTS: usize = 16;
/// A multiple of four, as flash memory needs it.
pub const MAX_KEPT: usize = 608;

const MAGIC: &[u8; 4] = b"EvE1";
const HEAD: usize = 12;

/// The first of two slots.
#[derive(Clone, Copy)]
pub enum Place {
    Description = 0,
    Network = 2,
    Name = 4,
    /// The private key of the device.
    Key = 6,
    Owners = 8,
    Publishers = 10,
    Rules = 12,
    /// Permits and targets.
    Neighbors = 14,
}

struct Slot<T> {
    counter: u32,
    content: T,
}

/// `Err` means that there is something, but nothing that can be used.
pub fn load<T: DeserializeOwned>(board: &mut impl Board, place: Place) -> Result<Option<T>, ()> {
    Ok(load_with::<T, ()>(board, place)?.map(|(content, _)| content))
}

/// Also what [`save_with`] put behind it, if there is something.
pub fn load_with<T: DeserializeOwned, U: DeserializeOwned + Default>(
    board: &mut impl Board,
    place: Place,
) -> Result<Option<(T, U)>, ()> {
    let mut data = [0; MAX_KEPT];
    let mut newest: Option<Slot<(T, U)>> = None;
    let mut blank = true;
    for slot in place as usize..place as usize + 2 {
        if !board.load(slot, &mut data) {
            blank = false;
            continue;
        }
        blank &= data.iter().all(|&byte| byte == 0xFF);
        if let Some(found) = read(&data)
            && newest
                .as_ref()
                .is_none_or(|newest| is_newer(found.counter, newest.counter))
        {
            newest = Some(found);
        }
    }
    match newest {
        Some(slot) => Ok(Some(slot.content)),
        None if blank => Ok(None),
        None => Err(()),
    }
}

pub fn save<T: Serialize + DeserializeOwned>(
    board: &mut impl Board,
    place: Place,
    content: &T,
) -> bool {
    save_with(board, place, content, &())
}

/// `more` goes behind the content, where a firmware that does not know it sees
/// nothing. So it can still read the content after going back.
pub fn save_with<T: Serialize + DeserializeOwned>(
    board: &mut impl Board,
    place: Place,
    content: &T,
    more: &impl Serialize,
) -> bool {
    let mut data = [0; MAX_KEPT];
    let first = place as usize;
    let counters = [first, first + 1].map(|slot| {
        let found = board
            .load(slot, &mut data)
            .then(|| read::<T, ()>(&data))
            .flatten();
        found.map(|slot| slot.counter)
    });
    let (slot, counter) = match counters {
        [Some(first), Some(second)] if is_newer(first, second) => (1, first.wrapping_add(1)),
        [Some(_), Some(second)] => (0, second.wrapping_add(1)),
        [Some(first), None] => (1, first.wrapping_add(1)),
        [None, Some(second)] => (0, second.wrapping_add(1)),
        [None, None] => (0, 0),
    };
    let slot = first + slot;
    if !write(counter, content, more, &mut data) || !board.save(slot, &data) {
        return false;
    }
    let mut back = [0; MAX_KEPT];
    board.load(slot, &mut back) && back == data
}

/// Also replaces the older version, so that nothing of it is left. Needed for
/// secrets, and for what must not come back when the newer one gets damaged.
pub fn save_only<T: Serialize + DeserializeOwned>(
    board: &mut impl Board,
    place: Place,
    content: &T,
) -> bool {
    save_only_with(board, place, content, &())
}

pub fn save_only_with<T: Serialize + DeserializeOwned>(
    board: &mut impl Board,
    place: Place,
    content: &T,
    more: &impl Serialize,
) -> bool {
    (0..2).all(|_| save_with(board, place, content, more))
}

fn is_newer(counter: u32, than: u32) -> bool {
    counter.wrapping_sub(than) as i32 > 0
}

fn write(
    counter: u32,
    content: &impl Serialize,
    more: &impl Serialize,
    data: &mut [u8; MAX_KEPT],
) -> bool {
    data.fill(0);
    let Ok(used) = postcard::to_slice(content, &mut data[HEAD..MAX_KEPT - 4]) else {
        return false;
    };
    let length = used.len() as u32;
    let end = HEAD + used.len();
    if postcard::to_slice(more, &mut data[end..MAX_KEPT - 4]).is_err() {
        return false;
    }
    data[..4].copy_from_slice(MAGIC);
    data[4..8].copy_from_slice(&counter.to_le_bytes());
    data[8..HEAD].copy_from_slice(&length.to_le_bytes());
    let sum = checksum(&data[..MAX_KEPT - 4]);
    data[MAX_KEPT - 4..].copy_from_slice(&sum.to_le_bytes());
    true
}

fn read<T: DeserializeOwned, U: DeserializeOwned + Default>(
    data: &[u8; MAX_KEPT],
) -> Option<Slot<(T, U)>> {
    let (checked, sum) = data.split_last_chunk::<4>()?;
    if !checked.starts_with(MAGIC) || checksum(checked).to_le_bytes() != *sum {
        return None;
    }
    let number = |at: usize| {
        Some(u32::from_le_bytes(
            checked.get(at..at + 4)?.try_into().ok()?,
        ))
    };
    let end = HEAD.checked_add(number(8)? as usize)?;
    match postcard::take_from_bytes(checked.get(HEAD..end)?) {
        Ok((content, [])) => Some(Slot {
            counter: number(4)?,
            content: (
                content,
                // Only zeros if nothing was put there, which means nothing too.
                postcard::take_from_bytes(&checked[end..])
                    .map(|(more, _)| more)
                    .unwrap_or_default(),
            ),
        }),
        _ => None,
    }
}
