//! The style of the whole computer: every color, font size and shared measure.
//! The colors come from the stain that biologists use to tell the parts of a
//! living cell apart.

use crate::layout::Size;

pub const GROUND: u32 = 0x0F_1F1E;
pub const RAISED: u32 = 0x18_302D;
pub const RAISED_MORE: u32 = 0x21_3F3B;
pub const LINE: u32 = 0x2C_4A46;
pub const EDGE: u32 = 0x62_887F;
pub const TEXT: u32 = 0xE9_F1EC;
pub const MUTED: u32 = 0x9D_B5AE;
pub const PINK: u32 = 0xF2_879B;
pub const ON_PINK: u32 = 0x2A_1016;
pub const LIVING: u32 = 0x6F_D3B5;
pub const AMBER: u32 = 0xF2_C14E;
pub const VEIL: u32 = 0x60_0A1514;

pub const SMALL: Size = Size(14, 21);
pub const BODY: Size = Size(17, 26);
pub const HEADING: Size = Size(22, 32);
pub const TITLE: Size = Size(30, 38);

pub const MARGIN: i32 = 20;
pub const BUTTON: i32 = 36;
