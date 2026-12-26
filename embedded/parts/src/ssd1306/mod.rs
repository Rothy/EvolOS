//! The SSD1306, a small screen with 128 times 64 dots.
//!
//! The commands are in the package `ssd1306`. Here is only what it shows.

use core::fmt::Write;

use ::ssd1306::{I2CDisplayInterface, Ssd1306, mode::BufferedGraphicsMode, prelude::*};
use embedded_graphics::{
    mono_font::{
        MonoTextStyle,
        iso_8859_1::{FONT_6X10, FONT_10X20},
    },
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};
use embedded_hal::i2c::I2c;
use heapless::{String, Vec};

use crate::{Gone, Value};

pub const ADDRESS: u8 = 0x3C;

/// Shown when nothing else is.
const NAME: &str = "EvolOS";
const WIDTH: i32 = 128;
/// So many letters of the small font fit.
const LETTERS: usize = 21;
const LINES: usize = 2;

/// All of the screen: a title and the first values.
#[derive(PartialEq, Eq)]
pub struct Picture {
    title: String<{ 2 * LETTERS }>,
    lines: Vec<String<16>, LINES>,
}

impl Picture {
    pub fn new<'a>(title: &str, values: impl Iterator<Item = &'a Value>) -> Self {
        let mut lines = Vec::new();
        for value in values.take(LINES) {
            let mut line = String::new();
            // Longer than any real value.
            let _ = write!(line, "{value}");
            let _ = lines.push(line);
        }
        let title = if title.is_empty() { NAME } else { title };
        if lines.is_empty() && title != NAME {
            let _ = lines.push(NAME.try_into().unwrap_or_default());
        }
        Self {
            title: title.chars().take(LETTERS).collect(),
            lines,
        }
    }
}

type Screen<B> =
    Ssd1306<I2CInterface<B>, DisplaySize128x64, BufferedGraphicsMode<DisplaySize128x64>>;

/// Needs 1 KB of the stack, but keeps nothing.
fn screen<B: I2c>(bus: B) -> Screen<B> {
    let bus = I2CDisplayInterface::new_custom_address(bus, ADDRESS);
    Ssd1306::new(bus, DisplaySize128x64, DisplayRotation::Rotate0).into_buffered_graphics_mode()
}

pub fn start(bus: &mut impl I2c) -> Result<(), Gone> {
    screen(bus).init().map_err(|_| Gone)
}

/// Whether the picture arrived.
pub fn show(bus: &mut impl I2c, picture: &Picture) -> bool {
    let mut screen = screen(bus);
    // Marks every dot as new, because nobody knows what is there.
    screen.clear_buffer();
    draw(&mut screen, picture).is_ok() && screen.flush().is_ok()
}

fn draw<D: DrawTarget<Color = BinaryColor>>(to: &mut D, picture: &Picture) -> Result<(), D::Error> {
    let centered = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let large = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let middle = WIDTH / 2;
    Text::with_text_style(&picture.title, Point::new(middle, 1), small, centered).draw(to)?;
    Line::new(Point::new(0, 13), Point::new(WIDTH - 1, 13))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(to)?;
    let first = if picture.lines.len() == 1 { 29 } else { 18 };
    for (line, top) in picture.lines.iter().zip((first..).step_by(23)) {
        Text::with_text_style(line, Point::new(middle, top), large, centered).draw(to)?;
    }
    Ok(())
}
