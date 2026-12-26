//! Soft shadows, calculated from the distance to a box.

use libm::{ceilf, fabsf, floorf, sqrtf};

use crate::paint::{Picture, Rect};

impl Picture {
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
            let same = down.max(radius - blur).min(0.0);
            let reach = half.0 - radius + same;
            let from = ceilf(center.0 - reach - 0.5) as i32;
            let to = (floorf(center.0 + reach - 0.5) as i32).saturating_add(1);
            let from = from.clamp(clip.x, clip.right());
            let to = to.clamp(from, clip.right());
            self.span(y, from, to, color, strength(same));
            for x in (clip.x..from).chain(to..clip.right()) {
                let across = fabsf(x as f32 + 0.5 - center.0) - half.0 + radius;
                self.span(y, x, x + 1, color, strength(across));
            }
        }
    }
}
