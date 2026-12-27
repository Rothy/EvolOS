//! Soft shadows, calculated from the distance to a box.

use alloc::vec::Vec;
use core::ops::DerefMut;
use libm::{ceilf, fabsf, floorf, sqrtf};

use crate::paint::{Picture, Rect};

impl<P: DerefMut<Target = [u32]>> Picture<P> {
    pub(crate) fn draw_shadow(
        &mut self,
        clip: Rect,
        rect: Rect,
        radius: i32,
        blur: i32,
        color: u32,
    ) {
        let blur = blur.max(0);
        let clip = clip.intersection(rect.grown(blur));
        let blur = (blur as f32).max(0.5);
        let half = (rect.width as f32 / 2.0, rect.height as f32 / 2.0);
        let center = (rect.x as f32 + half.0, rect.y as f32 + half.1);
        let radius = (radius.max(0) as f32 + blur).min(half.0).min(half.1);
        // Rows between the round corners have the same sides.
        let level = (radius - blur).min(0.0);
        let mut sides: Vec<u32> = Vec::new();
        let mut was_level = false;
        for y in clip.y..clip.bottom() {
            let down = fabsf(y as f32 + 0.5 - center.1) - half.1 + radius;
            let strength = |across: f32| {
                let beyond = (across.max(0.0), down.max(0.0));
                let outside =
                    sqrtf(beyond.0 * beyond.0 + beyond.1 * beyond.1) + across.max(down).min(0.0);
                let part = ((blur - outside + radius) / (2.0 * blur)).clamp(0.0, 1.0);
                (part * part * (3.0 - 2.0 * part) * 255.0 + 0.5) as u32
            };
            // In the middle, only the height matters.
            let same = down.max(level).min(0.0);
            let reach = half.0 - radius + same;
            // Farther out, but still completely dark.
            let dark = radius - blur;
            let reach = if dark > 0.0 && down < dark {
                let down = down.max(0.0);
                reach.max(half.0 - radius + sqrtf(dark * dark - down * down) - 0.01)
            } else {
                reach
            };
            // Even farther out, there is nothing left of it.
            let light = radius + blur;
            let beyond = down.max(0.0).min(light);
            let end = half.0 - radius + sqrtf(light * light - beyond * beyond) + 0.01;
            let left = (floorf(center.0 - end - 0.5) as i32).clamp(clip.x, clip.right());
            let right = (ceilf(center.0 + end - 0.5) as i32).saturating_add(1);
            let right = right.clamp(left, clip.right());
            let from = ceilf(center.0 - reach - 0.5) as i32;
            let to = (floorf(center.0 + reach - 0.5) as i32).saturating_add(1);
            let from = from.clamp(left, right);
            let to = to.clamp(from, right);
            self.span(y, from, to, color, strength(same));
            let columns = (left..from).chain(to..right);
            let is_level = down <= level;
            if !(is_level && was_level) {
                sides.clear();
                sides.extend(columns.clone().map(|x| {
                    let across = fabsf(x as f32 + 0.5 - center.0) - half.0 + radius;
                    strength(across)
                }));
            }
            was_level = is_level;
            for (x, &strength) in columns.zip(&sides) {
                self.span(y, x, x + 1, color, strength);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How dark a pixel is if it is calculated alone.
    fn strength(rect: Rect, radius: i32, blur: i32, (x, y): (i32, i32)) -> u32 {
        let blur = (blur as f32).max(0.5);
        let half = (rect.width as f32 / 2.0, rect.height as f32 / 2.0);
        let radius = (radius as f32 + blur).min(half.0).min(half.1);
        let across = fabsf(x as f32 + 0.5 - rect.x as f32 - half.0) - half.0 + radius;
        let down = fabsf(y as f32 + 0.5 - rect.y as f32 - half.1) - half.1 + radius;
        let beyond = (across.max(0.0), down.max(0.0));
        let outside = sqrtf(beyond.0 * beyond.0 + beyond.1 * beyond.1) + across.max(down).min(0.0);
        let part = ((blur - outside + radius) / (2.0 * blur)).clamp(0.0, 1.0);
        (part * part * (3.0 - 2.0 * part) * 255.0 + 0.5) as u32
    }

    #[test]
    fn leaving_out_the_same_pixels_is_only_faster() {
        for (width, height) in [(1, 1), (7, 40), (40, 7), (50, 44)] {
            for radius in [0, 3, 12, 25] {
                for blur in [0, 1, 6, 14] {
                    let rect = Rect::new(18, 17, width, height);
                    let mut picture = Picture::new(90, 80);
                    picture.draw_shadow(picture.whole(), rect, radius, blur, 0xFF);
                    for (index, pixel) in picture.pixels.iter().enumerate() {
                        let place = (index as i32 % 90, index as i32 / 90);
                        let is_inside = rect.grown(blur).contains(place);
                        let slow = strength(rect, radius, blur, place);
                        let slow = if is_inside { slow } else { 0 };
                        assert_eq!(*pixel, slow, "{rect:?} {radius} {blur} {place:?}");
                    }
                }
            }
        }
    }
}
