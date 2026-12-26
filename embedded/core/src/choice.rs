//! Which of the two places for the firmware starts, as the bootloader reads it.
//!
//! There are two entries. The bootloader takes the one with the higher number
//! unless its firmware failed, and the number also says which place is meant.
//! The rules follow `bootloader_utility.c` and `bootloader_common_loader.c` in
//! ESP-IDF 6.1.1, so do not change them alone.

pub type Entry = [u8; 32];

const UNUSED: u32 = u32::MAX;

/// What the bootloader does with a firmware.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum State {
    /// Starts once and becomes [`State::Trial`].
    New = 0,
    /// Fails if it starts again before it is [`State::Good`].
    Trial = 1,
    Good = 2,
    /// Gave up itself.
    GaveUp = 3,
    /// Started again during the trial.
    Failed = 4,
}

impl State {
    fn read(value: u32) -> Option<Self> {
        [
            Self::New,
            Self::Trial,
            Self::Good,
            Self::GaveUp,
            Self::Failed,
        ]
        .into_iter()
        .find(|state| *state as u32 == value)
    }
}

fn word(entry: &Entry, at: usize) -> u32 {
    let mut bytes = [0; 4];
    bytes.copy_from_slice(&entry[at..at + 4]);
    u32::from_le_bytes(bytes)
}

fn number(entry: &Entry) -> Option<u32> {
    let number = word(entry, 0);
    (number != UNUSED && number != 0 && word(entry, 28) == sum(number)).then_some(number)
}

/// `None` also means that nobody ever said something about this firmware.
pub fn state(entry: &Entry) -> Option<State> {
    number(entry)?;
    State::read(word(entry, 24))
}

/// The place that an entry means, 0 or 1.
fn place(number: u32) -> usize {
    (number as usize - 1) % 2
}

pub fn place_of(entry: &Entry) -> Option<usize> {
    number(entry).map(place)
}

/// The index of the entry that the bootloader follows.
pub fn active(entries: &[Entry; 2]) -> Option<usize> {
    let usable = |entry| match state(entry) {
        Some(State::GaveUp | State::Failed) => None,
        _ => number(entry),
    };
    match (usable(&entries[0]), usable(&entries[1])) {
        (Some(first), Some(second)) => Some(usize::from(second > first)),
        (Some(_), None) => Some(0),
        (None, Some(_)) => Some(1),
        (None, None) => None,
    }
}

/// Whether an entry was written after another one.
pub fn is_newer(entry: &Entry, than: &Entry) -> bool {
    number(entry) > number(than)
}

/// The entry that starts the other place than `running` once, and the index
/// where to put it. The entry of the running firmware stays, because the
/// bootloader needs it to go back.
pub fn other(entries: &[Entry; 2], running: usize) -> Option<(usize, Entry)> {
    let active = active(entries)?;
    // The bootloader starts another place than the active one if the firmware
    // there is damaged.
    let kept = [active, 1 - active]
        .into_iter()
        .find(|&index| place_of(&entries[index]) == Some(running))?;
    let highest = entries.iter().filter_map(number).max()?;
    let next = highest.checked_add(1)?;
    let next = if place(next) == running {
        next.checked_add(1)?
    } else {
        next
    };
    (next != UNUSED).then(|| (1 - kept, entry(next, State::New)))
}

/// The same entry with another state.
pub fn with(entry_: &Entry, state: State) -> Option<Entry> {
    number(entry_).map(|number| entry(number, state))
}

fn entry(number: u32, state: State) -> Entry {
    let mut entry = [0xFF; 32];
    entry[..4].copy_from_slice(&number.to_le_bytes());
    entry[24..28].copy_from_slice(&(state as u32).to_le_bytes());
    entry[28..].copy_from_slice(&sum(number).to_le_bytes());
    entry
}

/// CRC-32, but the bootloader starts it with zero.
fn sum(number: u32) -> u32 {
    !number.to_le_bytes().iter().fold(0, |sum, &byte| {
        (0..8).fold(sum ^ u32::from(byte), |sum: u32, _| {
            (sum >> 1) ^ ((sum & 1) * 0xEDB8_8320)
        })
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const BLANK: Entry = [0xFF; 32];

    /// What the bootloader does at each start. Returns the place that starts.
    pub fn boot(entries: &mut [Entry; 2]) -> usize {
        for entry in entries.iter_mut() {
            if state(entry) == Some(State::Trial) {
                *entry = with(entry, State::Failed).unwrap();
            }
        }
        let Some(active) = active(entries) else {
            entries[0] = entry(1, State::Good);
            return 0;
        };
        if state(&entries[active]) == Some(State::New) {
            entries[active] = with(&entries[active], State::Trial).unwrap();
        }
        place(number(&entries[active]).unwrap())
    }

    /// The values are from the tests of `esp-bootloader-esp-idf`.
    #[test]
    fn the_checksum_is_the_one_of_the_bootloader() {
        assert_eq!(sum(1), 0x4743_989A);
        assert_eq!(sum(2), 0x55F6_3774);
    }

    #[test]
    fn a_good_update_stays_and_a_bad_one_goes_back() {
        // Every order of good and bad updates, eight in a row.
        for pattern in 0..256u32 {
            let mut entries = [BLANK; 2];
            let mut running = boot(&mut entries);
            assert_eq!(running, 0);
            for turn in 0..8 {
                let (index, new) = other(&entries, running).unwrap();
                assert_ne!(Some(index), active(&entries), "the way back is gone");
                entries[index] = new;
                assert_eq!(boot(&mut entries), 1 - running);
                if pattern >> turn & 1 == 1 {
                    entries[index] = with(&entries[index], State::Good).unwrap();
                    running = 1 - running;
                }
                assert_eq!(boot(&mut entries), running, "{pattern:08b} {turn}");
                assert_eq!(boot(&mut entries), running);
            }
        }
    }

    #[test]
    fn a_power_cut_while_writing_an_entry_never_starts_something_untested() {
        for written in 0..32 {
            let mut entries = [BLANK; 2];
            let running = boot(&mut entries);
            let (index, new) = other(&entries, running).unwrap();
            entries[index] = BLANK;
            entries[index][..written].copy_from_slice(&new[..written]);
            assert_eq!(boot(&mut entries), running, "{written}");
            // The same while the new one is called good.
            entries[index] = with(&new, State::Trial).unwrap();
            let good = with(&new, State::Good).unwrap();
            entries[index] = BLANK;
            entries[index][..written].copy_from_slice(&good[..written]);
            assert_eq!(boot(&mut entries), running, "{written}");
        }
    }

    #[test]
    fn without_a_known_running_firmware_nothing_is_chosen() {
        assert_eq!(other(&[BLANK; 2], 0), None);
        let mut entries = [BLANK; 2];
        boot(&mut entries);
        assert_eq!(other(&entries, 1), None);
    }
}
