//! What a person does with mouse and keyboard at another computer of the unit, and what
//! became of it: docs/adr/0073-operate-another-evolos.md
//!
//! [`Hand`] and [`Missed`] travel between two EvolOS that can have different versions, and
//! [`Key`] with them. So their bytes stay, and new variants come at the end. A new
//! [`Hand`] needs a new level, see [`crate::LEVEL_OF_HANDS`], because the other computer
//! never answers one that it cannot read.

use serde::{Deserialize, Serialize};

use crate::{Key, keys};

/// One thing that the person did. All places are points of the screen that is shown. They
/// come from another computer, so each can be outside of it.
///
/// Each one has a number on its way, 1 for the first one of a session and one more for
/// each. The numbers never change on the way, from the view of the person to the window
/// that takes it. The answer is the number of the last one that is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hand {
    /// It went down or repeats. There is no message for a key that comes up, so none can
    /// stay down.
    Key(Key),
    /// Where the pointer is, and whether the left button is down. As long as it is down,
    /// this comes again after half a second without a movement. So a press that never left,
    /// or that was refused, takes all of these with it until the button is up. Otherwise one
    /// of them would be a click that nobody made.
    Pointer { x: u32, y: u32, pressed: bool },
    /// Positive numbers scroll up. It is for the place of the last pointer, so a movement
    /// that still waits goes first.
    Wheel(i32),
    /// The button is up again, and what it was held for does not happen: the view is
    /// covered, or nobody knows any more whether it is still down. After it, `pressed` does
    /// nothing until the button was up once. That holds for whoever says it, and for
    /// everybody on the way.
    LetGo,
}

/// Why nothing came of a [`Hand`].
///
/// After it, no letter counts until another click or aimed key worked. Otherwise a password
/// could end up in clear text in the field that had the focus before. The view of the person
/// takes care of that: before a click or an aimed key has its answer, nothing that writes
/// leaves. So everybody on the way, and the window, take each letter that arrives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Missed {
    /// A click: what is there now is not what the person saw there.
    Click,
    /// A key that answers or chooses something, see [`Key::is_aimed`]. What it would do now
    /// is not what the person saw.
    Key,
    /// Somebody at that computer uses its mouse or keyboard, and goes first.
    HandThere,
}

/// How the mouse and the keyboard of a person get on at another computer. The view says it
/// with [`crate::FromView::Hands`], and the window says it to the person.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hands {
    /// Everything arrives.
    #[default]
    Fine,
    /// The oldest one has no answer for a second. Clicks and aimed keys are not sent, and
    /// neither are letters after one of these. All other letters wait, together with a space
    /// or a Tab between them.
    Slow,
    /// See [`Missed::HandThere`]. It stays until nobody there does anything for a moment.
    /// [`Hands::MissedPart`] comes after it if the person has clicked or typed before.
    HandThere,
    /// The last one did nothing, for whatever reason. Nobody hears of it if it only was the
    /// second half of a double click, or the same Enter or Escape twice, and the first one
    /// worked. It comes again for each, and [`Hands::Fine`] as soon as another click or aimed
    /// key worked. Until then, no letter arrives, and neither does an aimed key before the
    /// person can have read this. A movement does not end it, or the person could never read
    /// it. Right after [`Hands::Slow`], it never left, because the connection was slow. If
    /// only the answer was late, [`Hands::Fine`] comes between.
    MissedClick,
    /// The same for an aimed key. It is not always the last key that the person pressed.
    MissedKey,
    /// Nobody can say where it goes on: somebody there was at the mouse or the keyboard, a
    /// card here covered the view, or more than one key may have done nothing. Perhaps
    /// nothing is missing. No letter arrives until a click or an aimed key worked. Right after
    /// [`Hands::Slow`], only letters are missing, because too many waited, and the next ones
    /// arrive.
    MissedPart,
}

impl Key {
    /// Whether it answers a question or chooses something, so that it counts only for what
    /// the person sees. All others write, or do no harm anywhere. They count wherever the
    /// focus is, so nobody may send them after a click or an aimed key that did nothing, see
    /// [`Missed`]. Only the window knows whether a space would press something or just
    /// write. If it writes, it is a letter like all others, or the words of a quick person
    /// would lose it.
    pub fn is_aimed(self) -> bool {
        matches!(
            self.usage,
            keys::ENTER
                | keys::KEYPAD_ENTER
                | keys::SPACE
                | keys::ESCAPE
                | keys::TAB
                | keys::RIGHT
                | keys::LEFT
                | keys::DOWN
                | keys::UP
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::encode;

    /// They are on their way to other versions.
    #[test]
    fn the_bytes_stay_as_they_are() {
        let key = Key {
            usage: keys::ENTER,
            shift: true,
            alt_graph: true,
            ..Key::default()
        };
        let pointer = Hand::Pointer {
            x: 300,
            y: 5,
            pressed: true,
        };
        let all: [(Hand, &[u8]); 4] = [
            (Hand::Key(key), &[0, 0x28, 1, 0, 0, 1, 0]),
            (pointer, &[1, 0xAC, 2, 5, 1]),
            (Hand::Wheel(-1), &[2, 1]),
            (Hand::LetGo, &[3]),
        ];
        for (hand, expected) in all {
            assert_eq!(encode(&hand), expected, "{hand:?}");
            assert_eq!(postcard::from_bytes(expected), Ok(hand));
        }
        for (number, missed) in (0..).zip([Missed::Click, Missed::Key, Missed::HandThere]) {
            assert_eq!(encode(&missed), [number], "{missed:?}");
        }
    }

    #[test]
    fn letters_count_for_no_picture() {
        let is_aimed = |usage| {
            let key = Key {
                usage,
                ..Key::default()
            };
            key.is_aimed()
        };
        let aimed = [
            keys::ENTER,
            keys::KEYPAD_ENTER,
            keys::SPACE,
            keys::ESCAPE,
            keys::TAB,
            keys::RIGHT,
            keys::LEFT,
            keys::DOWN,
            keys::UP,
        ];
        assert!((0..=u8::MAX).all(|usage| is_aimed(usage) == aimed.contains(&usage)));
        assert!(!is_aimed(keys::A) && !is_aimed(keys::DIGIT_0) && !is_aimed(keys::BACKSPACE));
    }
}
