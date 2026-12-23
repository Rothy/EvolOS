//! The kernel log. Goes to the serial port and, until a cell takes over the
//! screen, to the screen as well.

use core::{
    cell::UnsafeCell,
    fmt::{self, Write},
};

use crate::cpu::{port_read, port_write};

const SERIAL: u16 = 0x3F8;
/// Bytes the port takes at once.
const SERIAL_QUEUE: usize = 16;
const BUFFER: usize = 64 << 10;
/// Spleen 8x16 in PSF1 format: a header of four bytes, then 16 bytes per glyph.
static FONT: &[u8] = include_bytes!("../assets/spleen-8x16.psfu");
const GLYPH_WIDTH: usize = 8;
const GLYPH_HEIGHT: usize = 16;

#[derive(Clone, Copy)]
pub struct Screen {
    pub address: u64,
    pub width: usize,
    pub height: usize,
    /// Pixels from one line to the next.
    pub stride: usize,
    pub blue_first: bool,
}

impl Screen {
    pub fn bytes(&self) -> u64 {
        (self.stride * self.height * 4) as u64
    }

    fn fill_rows(&self, first: usize, count: usize) {
        for y in first..(first + count).min(self.height) {
            for x in 0..self.width {
                self.set(x, y, 0);
            }
        }
    }

    fn set(&self, x: usize, y: usize, color: u32) {
        // SAFETY: The callers stay inside of the screen.
        unsafe {
            (self.address as *mut u32)
                .add(y * self.stride + x)
                .write_volatile(color)
        }
    }

    fn glyph(&self, column: usize, row: usize, letter: u8, color: u32) {
        let glyph = &FONT[4 + usize::from(letter) * GLYPH_HEIGHT..][..GLYPH_HEIGHT];
        for (y, line) in glyph.iter().enumerate() {
            for x in 0..GLYPH_WIDTH {
                let color = if line >> (7 - x) & 1 != 0 { color } else { 0 };
                self.set(column * GLYPH_WIDTH + x, row * GLYPH_HEIGHT + y, color);
            }
        }
    }
}

struct Console {
    serial: bool,
    screen: Option<Screen>,
    visible: bool,
    column: usize,
    row: usize,
    color: u32,
    /// Writing must no longer wait for the port.
    buffered: bool,
    waiting: [u8; BUFFER],
    first: usize,
    count: usize,
    lost: usize,
}

struct Shared(UnsafeCell<Console>);

// SAFETY: Used like the heap: before the kernel lock exists or while holding
// it. A panic ignores that, because nothing continues after it.
unsafe impl Sync for Shared {}

static CONSOLE: Shared = Shared(UnsafeCell::new(Console {
    serial: false,
    screen: None,
    visible: false,
    column: 0,
    row: 0,
    color: 0x00C0_C0C0,
    buffered: false,
    waiting: [0; BUFFER],
    first: 0,
    count: 0,
    lost: 0,
}));

fn console() -> &'static mut Console {
    // SAFETY: See `Sync` above.
    unsafe { &mut *CONSOLE.0.get() }
}

fn serial_is_ready() -> bool {
    port_read(SERIAL + 5, 1) & 0x20 != 0
}

impl Console {
    fn columns(&self) -> usize {
        self.screen.map_or(0, |screen| screen.width / GLYPH_WIDTH)
    }

    fn new_line(&mut self) {
        let Some(screen) = self.screen else { return };
        self.column = 0;
        self.row += 1;
        // Starting again at the top avoids slow copying inside of screen memory.
        if self.row >= screen.height / GLYPH_HEIGHT {
            self.row = 0;
        }
        screen.fill_rows(self.row * GLYPH_HEIGHT, 2 * GLYPH_HEIGHT);
    }

    fn serial_byte(&mut self, byte: u8) {
        if !self.buffered {
            for _ in 0..100_000 {
                if serial_is_ready() {
                    break;
                }
            }
            port_write(SERIAL, 1, byte.into());
        } else if self.count < BUFFER {
            self.waiting[(self.first + self.count) % BUFFER] = byte;
            self.count += 1;
        } else {
            self.lost += 1;
        }
    }

    fn next_waiting(&mut self) -> Option<u8> {
        self.count = self.count.checked_sub(1)?;
        let byte = self.waiting[self.first];
        self.first = (self.first + 1) % BUFFER;
        Some(byte)
    }
}

impl Write for Console {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for letter in text.chars() {
            let byte = if letter == '\n' || matches!(letter, ' '..='~') {
                letter as u8
            } else {
                b'?'
            };
            if self.serial {
                if byte == b'\n' {
                    self.serial_byte(b'\r');
                }
                self.serial_byte(byte);
            }
            let Some(screen) = self.screen.filter(|_| self.visible) else {
                continue;
            };
            if byte == b'\n' {
                self.new_line();
                continue;
            }
            if self.column >= self.columns() {
                self.new_line();
            }
            screen.glyph(self.column, self.row, byte, self.color);
            self.column += 1;
        }
        Ok(())
    }
}

pub fn init(screen: Option<Screen>) {
    let console = console();
    // A port that does not exist does not remember a value.
    port_write(SERIAL + 7, 1, 0x5A);
    console.serial = port_read(SERIAL + 7, 1) == 0x5A;
    if console.serial {
        for (register, value) in [(1, 0), (3, 0x80), (0, 1), (1, 0), (3, 3), (2, 7), (4, 3)] {
            port_write(SERIAL + register, 1, value);
        }
    }
    console.screen = screen;
    console.visible = screen.is_some();
    if let Some(screen) = screen {
        screen.fill_rows(0, screen.height);
    }
}

/// The port is slow. From now on [`drain`] writes to it.
pub fn buffer() {
    console().buffered = true;
}

/// Gives the port as much as it takes without waiting.
pub fn drain() {
    let console = console();
    if console.count == 0 || !serial_is_ready() {
        return;
    }
    for _ in 0..SERIAL_QUEUE {
        let Some(byte) = console.next_waiting() else {
            break;
        };
        port_write(SERIAL, 1, byte.into());
    }
    if console.count == 0 && console.lost > 0 {
        let lost = core::mem::take(&mut console.lost);
        println!("{lost} bytes of the log are missing here");
    }
}

/// Writes everything that waits and goes back to writing directly.
pub fn flush() {
    let console = console();
    console.buffered = false;
    while let Some(byte) = console.next_waiting() {
        console.serial_byte(byte);
    }
}

/// The kernel cannot reach the screen without the firmware.
pub fn forget_screen() {
    let console = console();
    console.screen = None;
    console.visible = false;
}

/// A cell draws from now on.
pub fn hide() {
    console().visible = false;
}

pub fn show_panic() {
    flush();
    let console = console();
    console.visible = console.screen.is_some();
    console.color = 0x00FF_FFFF;
    console.column = 0;
    console.row = 0;
    if let Some(screen) = console.screen {
        screen.fill_rows(0, 8 * GLYPH_HEIGHT);
    }
}

pub fn print(arguments: fmt::Arguments) {
    let _ = console().write_fmt(arguments);
}

/// Shows a changing value at the bottom of the screen only.
pub fn status(arguments: fmt::Arguments) {
    let console = console();
    let Some(screen) = console.screen else { return };
    let (serial, row, column) = (console.serial, console.row, console.column);
    console.serial = false;
    console.row = screen.height / GLYPH_HEIGHT - 1;
    console.column = 0;
    screen.fill_rows(console.row * GLYPH_HEIGHT, GLYPH_HEIGHT);
    let _ = console.write_fmt(arguments);
    (console.serial, console.row, console.column) = (serial, row, column);
}

macro_rules! println {
    ($($part:tt)*) => {
        $crate::console::print(format_args!("{}\n", format_args!($($part)*)))
    };
}
pub(crate) use println;
