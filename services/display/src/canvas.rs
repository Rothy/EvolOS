//! Puts the window, the sign and the pointer on the screen, and the window alone into
//! the copy for others.

use alloc::{vec, vec::Vec};
use evolos_protocol::{Area, Screen};

use crate::{
    compose::{draw_pointer, pointer_area, swap_colors},
    sign::Sign,
};

/// Shown until the first program draws something.
const BACKGROUND: u32 = 0x0F_1F1E;

/// A picture in memory, point after point.
pub trait Points {
    fn read(&self, start: usize, line: &mut [u32]);
    fn write(&mut self, start: usize, line: &[u32]);
}

/// Memory that this cell has mapped.
pub struct Mapped {
    start: *mut u32,
    points: usize,
}

impl Mapped {
    /// # Safety
    /// This many points belong to the memory, and it stays until the cell ends. No
    /// reference to it may exist. Other cells may draw there at the same time, which
    /// only affects what is visible.
    pub unsafe fn new(start: *mut u32, points: usize) -> Mapped {
        Mapped { start, points }
    }

    fn place(&self, start: usize, length: usize) -> *mut u32 {
        assert!(start <= self.points && length <= self.points - start);
        // SAFETY: Checked to be inside.
        unsafe { self.start.add(start) }
    }
}

impl Points for Mapped {
    fn read(&self, start: usize, line: &mut [u32]) {
        // SAFETY: `place` checked it, and the line is memory of this cell alone.
        unsafe {
            let source = self.place(start, line.len());
            core::ptr::copy_nonoverlapping(source, line.as_mut_ptr(), line.len());
        }
    }

    fn write(&mut self, start: usize, line: &[u32]) {
        // SAFETY: As above.
        unsafe {
            let target = self.place(start, line.len());
            core::ptr::copy_nonoverlapping(line.as_ptr(), target, line.len());
        }
    }
}

pub struct Canvas<P, C> {
    screen: Screen,
    pixels: P,
    window: P,
    line: Vec<u32>,
    pointer: Option<(u32, u32)>,
    /// Only while it is there does anything get into the copy.
    sign: Option<Sign>,
    /// Whoever looks may also use mouse and keyboard, and the sign says so.
    is_operated: bool,
    /// Memory that was mapped once comes back only with the end of this cell. So the
    /// first one stays for all who look later, and is empty in between.
    copy: Option<C>,
}

impl<P: Points, C: Points> Canvas<P, C> {
    pub fn new(screen: Screen, pixels: P, window: P) -> Canvas<P, C> {
        let mut canvas = Canvas {
            screen,
            pixels,
            window,
            line: vec![BACKGROUND; screen.width as usize],
            pointer: None,
            sign: None,
            is_operated: false,
            copy: None,
        };
        for y in 0..screen.height {
            canvas.window.write(canvas.start(0, y), &canvas.line);
        }
        canvas.repaint(canvas.whole());
        canvas
    }

    pub fn whole(&self) -> Area {
        Area {
            x: 0,
            y: 0,
            width: self.screen.width,
            height: self.screen.height,
        }
    }

    pub fn sign(&self) -> Option<Sign> {
        self.sign
    }

    pub fn pointer(&self) -> Option<(u32, u32)> {
        self.pointer
    }

    /// This part of the window is new, for whoever sits here and for whoever looks
    /// from elsewhere. Returns what of it is on the screen.
    pub fn show(&mut self, area: Area) -> Area {
        let area = self.on_screen(area);
        self.copy(area);
        self.repaint(area);
        area
    }

    pub fn move_pointer(&mut self, pointer: Option<(u32, u32)>) {
        let last = core::mem::replace(&mut self.pointer, pointer);
        for place in [last, pointer].into_iter().flatten() {
            self.repaint(pointer_area(place));
        }
    }

    /// The only way to a copy. First the sign is on the screen, and then the first
    /// point is in the copy. `make` gets the number of points, and only the first time.
    /// `None` if it has no memory for them, and then nothing stays. `is_operated`: not
    /// only seen.
    pub fn share(
        &mut self,
        is_operated: bool,
        make: impl FnOnce(usize) -> Option<C>,
    ) -> Option<&C> {
        let (width, height) = (self.screen.width, self.screen.height);
        let sign = Sign { width, height };
        self.is_operated = is_operated;
        self.sign = Some(sign);
        self.repaint_all(sign);
        if self.copy.is_none() {
            self.copy = make(width as usize * height as usize);
        }
        if self.copy.is_none() {
            self.sign = None;
            self.repaint_all(sign);
        }
        self.copy(self.whole());
        self.copy.as_ref()
    }

    /// First the copy is empty, and then the sign goes.
    pub fn stop_sharing(&mut self) {
        let Some(sign) = self.sign.take() else {
            return;
        };
        self.line.fill(0);
        for y in 0..self.screen.height {
            let start = self.start(0, y);
            if let Some(copy) = &mut self.copy {
                copy.write(start, &self.line);
            }
        }
        self.repaint_all(sign);
    }

    /// Nothing at all has no place, because it could be anywhere.
    fn on_screen(&self, area: Area) -> Area {
        let area = area.intersection(self.whole());
        if area.is_empty() {
            Area::default()
        } else {
            area
        }
    }

    fn start(&self, x: u32, y: u32) -> usize {
        y as usize * self.screen.width as usize + x as usize
    }

    /// Puts a part of the window into the copy, if somebody looks.
    fn copy(&mut self, area: Area) {
        let (Some(_), Some(copy)) = (self.sign, &mut self.copy) else {
            return;
        };
        let line = &mut self.line[..area.width as usize];
        for y in area.y..area.bottom() {
            let start = y as usize * self.screen.width as usize + area.x as usize;
            self.window.read(start, line);
            copy.write(start, line);
        }
    }

    fn repaint_all(&mut self, sign: Sign) {
        sign.areas().into_iter().for_each(|area| self.repaint(area));
    }

    /// Draws a part of the screen again, with everything that is on top of the window.
    fn repaint(&mut self, area: Area) {
        let area = self.on_screen(area);
        for y in area.y..area.bottom() {
            let start = self.start(area.x, y);
            let line = &mut self.line[..area.width as usize];
            self.window.read(start, line);
            if let Some(sign) = self.sign {
                sign.draw(self.is_operated, area.x, y, line);
            }
            if let Some(pointer) = self.pointer {
                draw_pointer(pointer, area.x, y, line);
            }
            if !self.screen.blue_first {
                swap_colors(line);
            }
            let start = y as usize * self.screen.stride as usize + area.x as usize;
            self.pixels.write(start, line);
        }
    }
}
