//! Emojis whose color belongs to them.

/// Circles, squares and hearts exist in several colors, so the color says what
/// is meant. Black has to be visible on black.
const COLORS: [(&str, u32); 12] = [
    ("🔴🟥🔺🔻❌❎⭕❗❓‼🌹🍎🍓🍒🚨🛑💋", 0xE5_3935),
    ("🟠🟧🧡🔶🔸🔥🍊🥕🏀🎃🦊", 0xF5_8A1F),
    ("🟡🟨💛⭐🌟✨⚡🏆🥇🪙🔔🌞🌙🍋🍌👑🔑🧀", 0xF5_C518),
    ("🟢🟩💚✅🌱🌲🌳🌴🌵🌿🍀🍏🍐🥝🐸🐍🥦", 0x43_A047),
    ("🔵🟦💙🔷🔹💧🌊💎🫐🐳🐬🌀", 0x3F_8EF0),
    ("🟣🟪💜🍇🍆🔮", 0x9C_5BD6),
    ("🟤🟫🤎🍫🥔🐻", 0x9A_6440),
    ("⚫⬛🖤", 0x4A_4A4A),
    ("⚪⬜🤍", 0xF4_F4F4),
    ("🌸🩷🌷🌺💗💖💕🐷🧠", 0xF2_7CA5),
    ("🩵🧊", 0x6C_CFF6),
    ("🩶🪨", 0x9E_9E9E),
];
const RED: u32 = COLORS[0].1;

/// After a letter that exists as text and as a picture.
pub const AS_PICTURE: char = '\u{FE0F}';

/// `next` tells whether a heart is meant as a picture.
pub fn color(letter: char, next: Option<char>) -> Option<u32> {
    if letter < '‼' {
        return None;
    }
    if letter == '❤' {
        return (next == Some(AS_PICTURE)).then_some(RED);
    }
    let mut colors = COLORS.iter();
    let found = colors.find(|(letters, _)| letters.contains(letter));
    found.map(|(_, color)| *color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbols;

    #[test]
    fn a_color_belongs_to_one_symbol_that_exists() {
        for letter in COLORS.iter().flat_map(|(letters, _)| letters.chars()) {
            assert!(symbols::index(letter).is_some(), "{letter}");
            let counts = COLORS
                .iter()
                .map(|(letters, _)| letters.matches(letter).count());
            assert_eq!(counts.sum::<usize>(), 1, "{letter}");
        }
    }

    #[test]
    fn only_pictures_have_a_color() {
        for letter in "A7♥♦♠★●■❤✓←".chars() {
            assert_eq!(color(letter, None), None, "{letter}");
        }
        assert_eq!(color('❤', Some(AS_PICTURE)), color('🔴', None));
        assert_ne!(color('🔵', None), color('🟢', None));
    }
}
