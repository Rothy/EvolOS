//! The description in the memory that survives without power. It has two slots,
//! and a new one replaces the older one. A power cut leaves at least one.

use evolos_device::{Functions, frame::checksum};

use crate::Board;

pub const SLOTS: usize = 2;
/// A multiple of four, as flash memory needs it.
pub const MAX_KEPT: usize = 608;

const MAGIC: &[u8; 4] = b"EvE1";
const HEAD: usize = 12;

struct Slot {
    counter: u32,
    functions: Functions,
}

/// `Err` means that there is something, but nothing that can be used.
pub fn load(board: &mut impl Board) -> Result<Option<Functions>, ()> {
    let mut data = [0; MAX_KEPT];
    let mut newest: Option<Slot> = None;
    let mut blank = true;
    for slot in 0..SLOTS {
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
        Some(slot) => Ok(Some(slot.functions)),
        None if blank => Ok(None),
        None => Err(()),
    }
}

pub fn save(board: &mut impl Board, functions: &Functions) -> bool {
    let mut data = [0; MAX_KEPT];
    let counters = [0, 1].map(|slot| {
        board
            .load(slot, &mut data)
            .then(|| read(&data))
            .flatten()
            .map(|slot| slot.counter)
    });
    let (slot, counter) = match counters {
        [Some(first), Some(second)] if is_newer(first, second) => (1, first.wrapping_add(1)),
        [Some(_), Some(second)] => (0, second.wrapping_add(1)),
        [Some(first), None] => (1, first.wrapping_add(1)),
        [None, Some(second)] => (0, second.wrapping_add(1)),
        [None, None] => (0, 0),
    };
    if !write(counter, functions, &mut data) || !board.save(slot, &data) {
        return false;
    }
    let mut back = [0; MAX_KEPT];
    board.load(slot, &mut back) && back == data
}

fn is_newer(counter: u32, than: u32) -> bool {
    counter.wrapping_sub(than) as i32 > 0
}

fn write(counter: u32, functions: &Functions, data: &mut [u8; MAX_KEPT]) -> bool {
    data.fill(0);
    let Ok(used) = postcard::to_slice(functions, &mut data[HEAD..MAX_KEPT - 4]) else {
        return false;
    };
    let length = used.len() as u32;
    data[..4].copy_from_slice(MAGIC);
    data[4..8].copy_from_slice(&counter.to_le_bytes());
    data[8..HEAD].copy_from_slice(&length.to_le_bytes());
    let sum = checksum(&data[..MAX_KEPT - 4]);
    data[MAX_KEPT - 4..].copy_from_slice(&sum.to_le_bytes());
    true
}

fn read(data: &[u8; MAX_KEPT]) -> Option<Slot> {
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
        Ok((functions, [])) => Some(Slot {
            counter: number(4)?,
            functions,
        }),
        _ => None,
    }
}
