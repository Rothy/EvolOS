//! The style of the whole computer: every color, font size and shared measure.
//! The colors come from the stain that biologists use to tell the parts of a
//! living cell apart.

use crate::layout::Size;

pub const GROUND: u32 = 0x0F_1F1E;
pub const RAISED: u32 = 0x18_302D;
pub const RAISED_MORE: u32 = 0x21_3F3B;
pub const LINE: u32 = 0x2C_4A46;
/// Around what can be used. Too dark for text.
pub const EDGE: u32 = 0x62_887F;
pub const TEXT: u32 = 0xE9_F1EC;
pub const MUTED: u32 = 0x9D_B5AE;
/// What is chosen, and the next step.
pub const PINK: u32 = 0xF2_879B;
pub const ON_PINK: u32 = 0x2A_1016;
pub const LIVING: u32 = 0x6F_D3B5;
pub const AMBER: u32 = 0xF2_C14E;
pub const RED: u32 = 0xFF_8A70;
pub const BLUE: u32 = 0x9C_C2F5;
/// A lamp that is on, and the room that it lights up.
pub const WARM: u32 = 0xFF_D27A;
pub const WARM_GROUND: u32 = 0x3A_3423;
pub const VEIL: u32 = 0x60_0A1514;
/// Lifts large text off the background.
pub const SHADE: u32 = 0xC8_0A1514;
/// Added to a color, only a breath of it stays.
pub const TINT: u32 = 0xE000_0000;

pub const SMALL: Size = Size(14, 21);
pub const BODY: Size = Size(17, 26);
pub const HEADING: Size = Size(22, 32);
pub const TITLE: Size = Size(30, 38);
/// Font size of a clock with enough space.
pub const CLOCK: u16 = 128;

pub const MARGIN: i32 = 20;
/// Height of most things that can be used.
pub const BUTTON: i32 = 36;
pub const RADIUS: i32 = 10;
pub const CARD_RADIUS: i32 = 16;
/// From the edge of a button, field or row to its text.
pub const INSET: i32 = 14;

/// Between two that belong together.
pub const NEAR: i32 = 6;
/// Between things on one line.
pub const BESIDE: i32 = 10;
/// Between two elements.
pub const GAP: i32 = 16;
/// Between two subjects.
pub const APART: i32 = 36;
/// Narrower columns go below each other.
pub const LEAST_COLUMN: i32 = 120;

pub const ICON: i32 = 20;
/// A checkbox or a radio button.
pub const MARK: i32 = 20;
pub const SWITCH: (i32, i32) = (38, 22);
pub const KNOB: i32 = 18;
/// Thickness of a slider or a progress bar.
pub const TRACK: i32 = 6;
pub const BADGE: i32 = 24;
pub const DOT: i32 = 8;
/// Lines that show the focus, a cursor or a choice.
pub const STROKE: i32 = 2;
/// Width of a field for a number.
pub const NUMBER: i32 = 220;

pub const ROW: i32 = 44;
pub const ROW_WITH_DETAIL: i32 = 64;
pub const TABLE_ROW: i32 = 38;
pub const BAR: i32 = 16;
pub const BAR_ROW: i32 = 32;
/// Options that an open list shows at once.
pub const OPTIONS: i32 = 8;
pub const SCROLLBAR: i32 = 4;

pub const DIALOG: i32 = 440;
pub const TOAST: i32 = 480;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::mix;

    fn light(color: u32) -> f64 {
        let part = |shift: u32| {
            let part = f64::from(color >> shift & 0xFF) / 255.0;
            if part <= 0.04045 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }

    fn contrast(one: u32, other: u32) -> f64 {
        let (one, other) = (light(one) + 0.05, light(other) + 0.05);
        one.max(other) / one.min(other)
    }

    #[test]
    fn all_text_can_be_read() {
        const COLORS: [u32; 6] = [MUTED, PINK, LIVING, AMBER, RED, BLUE];
        for ground in [GROUND, RAISED, RAISED_MORE] {
            assert!(contrast(TEXT, ground) >= 7.0);
            for color in COLORS {
                assert!(contrast(color, ground) >= 4.5, "{color:06X} {ground:06X}");
                let tinted = mix(ground, TINT | color, 255);
                assert!(contrast(TEXT, tinted) >= 7.0, "{color:06X} {ground:06X}");
            }
        }
        for ground in [PINK, RED, TEXT] {
            assert!(contrast(ON_PINK, ground) >= 4.5, "{ground:06X}");
        }
    }

    #[test]
    fn a_lit_room_can_be_read() {
        for color in [TEXT, MUTED, RED] {
            assert!(contrast(color, WARM_GROUND) >= 4.5, "{color:06X}");
        }
        assert!(contrast(WARM, GROUND) >= 3.0);
    }

    #[test]
    fn the_edge_of_a_field_can_be_seen() {
        assert!(contrast(EDGE, GROUND) >= 3.0 && contrast(EDGE, RAISED) >= 3.0);
    }
}
