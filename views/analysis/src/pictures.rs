//! The small pictures of the photos. Memory for pictures is never given back, so
//! the next photos use it again.

use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};
use evolos_elements::pixels::Pixels;
use evolos_protocol::MAX_PHOTOS;

/// The longest edge of a small picture.
pub const EDGE: i32 = 176;

struct Picture {
    points: &'static [AtomicU32],
    size: (i32, i32),
    /// Bytes that came so far.
    bytes: usize,
    change: u32,
}

#[derive(Default)]
pub struct Pictures {
    all: Vec<Picture>,
    /// How many of them belong to photos that are there.
    pub count: usize,
}

impl Pictures {
    pub fn clear(&mut self) {
        self.count = 0;
    }

    /// Begins the picture with this number. They come in their order.
    pub fn begin(&mut self, index: usize, width: u16, height: u16) {
        if index == 0 {
            self.clear();
        }
        if index != self.count || index >= MAX_PHOTOS {
            return;
        }
        if self.all.len() == index {
            let points = (0..EDGE * EDGE).map(|_| AtomicU32::new(0));
            self.all.push(Picture {
                points: Box::leak(points.collect()),
                size: (0, 0),
                bytes: 0,
                change: 0,
            });
        }
        let picture = &mut self.all[index];
        picture.size = (i32::from(width).min(EDGE), i32::from(height).min(EDGE));
        picture.bytes = 0;
        picture.change = picture.change.wrapping_add(1);
        for point in picture.points {
            point.store(0, Ordering::Relaxed);
        }
        self.count += 1;
    }

    pub fn add(&mut self, index: usize, data: &[u8]) {
        let there = &mut self.all[..self.count];
        let Some(picture) = there.get_mut(index) else {
            return;
        };
        for byte in data {
            let shift = 16 - 8 * (picture.bytes % 3) as u32;
            let Some(point) = picture.points.get(picture.bytes / 3) else {
                return;
            };
            point.fetch_or(u32::from(*byte) << shift, Ordering::Relaxed);
            picture.bytes += 1;
        }
        picture.change = picture.change.wrapping_add(1);
    }

    pub fn get(&self, index: usize) -> Option<Pixels> {
        let picture = self.all[..self.count].get(index)?;
        let (width, height) = picture.size;
        let mut pixels = Pixels::new(picture.points, width, height)?;
        pixels.change = picture.change;
        Some(pixels)
    }
}
