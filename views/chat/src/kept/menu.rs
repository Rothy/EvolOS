//! The menu with the views. A view looks like a cell, because it runs in one.

use super::{Kept, SETUP};
use crate::{
    app::{Action, App},
    view::Scene,
};
use alloc::string::String;
use evolos_elements::{
    emoji,
    flow::{At, Flow},
    font::Face,
    icon::Icon,
    layout::Size,
    paint::{Rect, Shape},
    style::{
        AMBER, BLUE, CARD_RADIUS, EDGE, GAP, HEADING, LINE, LIVING, MUTED, NEAR, PINK, RAISED,
        RAISED_MORE, SMALL, TEXT, TINT,
    },
};

/// Three columns on a large screen.
pub(crate) const MENU: i32 = 376;
const LEAST_COLUMN: i32 = 100;
const DISC: i32 = 64;
const PICTURE: Size = Size(30, 38);
const LETTERS: Size = Size(24, 32);
const GEAR: i32 = 30;
const COLORS: [u32; 4] = [LIVING, AMBER, BLUE, PINK];

impl App {
    pub(crate) fn draw_menu(&mut self, scene: &mut Scene, area: Rect) {
        scene.fill(area, 0, RAISED);
        scene.fill(Rect::new(area.right() - 1, area.y, 1, area.height), 0, LINE);
        scene.hit(area, Action::Nothing);
        let mut scroll = core::mem::take(&mut self.menu_scroll);
        scene.scroll(area, area.width - 48, &mut scroll, |scene, at| {
            self.draw_views(scene, at)
        });
        self.menu_scroll = scroll;
    }

    fn draw_views(&self, scene: &mut Scene, at: At) -> i32 {
        let views = self.kept.sorted(self.setup.clock.on_the_wall());
        let mut flow = Flow::new(at);
        flow.add(|at| {
            scene.text((at.x, at.y + 2), HEADING, Face::Bold, TEXT, "Views");
            HEADING.1 + 4
        });
        flow.add(|at| {
            let columns = (at.width / LEAST_COLUMN).max(1);
            let (width, height) = (at.width / columns, DISC + 3 * NEAR + SMALL.1);
            for (index, view) in views.iter().enumerate() {
                let (row, column) = (index as i32 / columns, index as i32 % columns);
                let place = (at.x + column * width, at.y + row * (height + GAP));
                draw_view(scene, Rect::new(place.0, place.1, width, height), view);
            }
            (views.len() as i32 + columns - 1) / columns * (height + GAP) - GAP
        });
        if views.len() == 1 {
            flow.add(|at| {
                let text = "Write what you need, such as \u{201c}a timer for tea\u{201d}. EvolOS \
                            builds it, and you find it here again.";
                let place = (at.x, at.y);
                scene.paragraph(place, SMALL, Face::Regular, MUTED, text, at.width)
            });
        }
        flow.height()
    }
}

fn draw_view(scene: &mut Scene, area: Rect, view: &Kept) {
    let inner = area.grown(-2);
    if scene.active(inner, CARD_RADIUS, Action::OpenKept(view.id)) {
        scene.fill(inner, CARD_RADIUS, RAISED_MORE);
    }
    let middle = area.x + area.width / 2;
    let disc = Rect::new(middle - DISC / 2, area.y + NEAR, DISC, DISC);
    let color = color(view);
    scene.fill(disc, DISC / 2, color | TINT);
    scene.outline(disc, DISC / 2, color, 2);
    if view.id == SETUP {
        let inset = (DISC - GEAR) / 2;
        scene.draw(Shape::Icon {
            icon: Icon::Gear,
            rect: Rect::new(disc.x + inset, disc.y + inset, GEAR, GEAR),
            color: TEXT,
        });
    } else if view.icon.is_empty() {
        let letters = initials(&view.name);
        draw_middle(scene, disc, LETTERS, Face::Bold, color, &letters);
    } else {
        draw_middle(scene, disc, PICTURE, Face::Regular, color, &view.icon);
    }
    let name = scene.shortened(SMALL, Face::Regular, &view.name, area.width - 2 * NEAR);
    let width = scene.fonts.width(SMALL.style(Face::Regular), &name) as i32;
    let place = (middle - width / 2, disc.bottom() + NEAR);
    scene.text(place, SMALL, Face::Regular, TEXT, &name);
}

/// The letters themselves are in the middle, not the line they stand on.
fn draw_middle(scene: &mut Scene, disc: Rect, size: Size, face: Face, color: u32, text: &str) {
    let style = size.style(face);
    let width = scene.fonts.width(style, text) as i32;
    let Some(first) = text.chars().next() else {
        return;
    };
    let glyph = scene.fonts.glyph(style, first);
    let baseline = disc.y + (disc.height - glyph.height) / 2 + glyph.top;
    let place = (
        disc.x + (disc.width - width) / 2,
        baseline - size.baseline(),
    );
    scene.text(place, size, face, color, text);
}

fn color(view: &Kept) -> u32 {
    if view.id == SETUP {
        return EDGE;
    }
    let mut letters = view.icon.chars();
    let own = letters
        .next()
        .and_then(|letter| emoji::color(letter, letters.next()));
    own.unwrap_or_else(|| {
        let sum = view.name.bytes().fold(0, |sum: usize, byte| {
            sum.wrapping_mul(31).wrapping_add(byte.into())
        });
        COLORS[sum % COLORS.len()]
    })
}

fn initials(name: &str) -> String {
    let words = name.split(|letter: char| !letter.is_alphanumeric());
    let letters = words.filter_map(|word| word.chars().next());
    letters.take(2).flat_map(char::to_uppercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_without_a_picture_shows_letters() {
        for (name, letters) in [
            ("Solitaire", "S"),
            ("tea timer 2", "TT"),
            ("Öl & Gas", "ÖG"),
            ("?", ""),
        ] {
            assert_eq!(initials(name), letters);
        }
    }
}
