//! The menu with the views. What a person uses goes down from the top, and what
//! sets up EvolOS stays at the bottom.

use super::{Kept, SETUP};
use crate::{
    app::{Action, App},
    view::Scene,
};
use alloc::{string::String, vec::Vec};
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
const SIDE: i32 = 24;
const DISC: i32 = 64;
const PICTURE: Size = Size(30, 38);
const LETTERS: Size = Size(24, 32);
const SIGN: i32 = 30;
const ENTRY: i32 = DISC + 3 * NEAR + SMALL.1;
const COLORS: [u32; 4] = [LIVING, AMBER, BLUE, PINK];

/// What the menu shows as one round picture with a name.
struct Entry<'a> {
    action: Action,
    name: &'a str,
    color: u32,
    picture: Picture<'a>,
}

enum Picture<'a> {
    Icon(Icon),
    Emoji(&'a str),
    Letters(String),
}

/// Before the views of the user, so their places never move.
const FIRST: [Entry; 4] = [
    Entry {
        action: Action::OpenChat,
        name: "Chat",
        color: LIVING,
        picture: Picture::Icon(Icon::Chat),
    },
    Entry {
        action: Action::OpenTasks,
        name: "Tasks",
        color: EDGE,
        picture: Picture::Icon(Icon::Check),
    },
    Entry {
        action: Action::OpenMusic,
        name: "Music",
        color: EDGE,
        picture: Picture::Icon(Icon::Play),
    },
    Entry {
        action: Action::OpenUpcycling,
        name: "Upcycling",
        color: EDGE,
        picture: Picture::Icon(Icon::Renew),
    },
];
/// From the left. New ones come behind the others.
const TO_SET_UP: [Entry; 3] = [
    Entry {
        action: Action::OpenKept(SETUP),
        name: "Setup",
        color: EDGE,
        picture: Picture::Icon(Icon::Gear),
    },
    Entry {
        action: Action::OpenDevices,
        name: "Devices",
        color: EDGE,
        picture: Picture::Icon(Icon::Chip),
    },
    Entry {
        action: Action::OpenAutomation,
        name: "Automation",
        color: EDGE,
        picture: Picture::Icon(Icon::Switch),
    },
];

impl App {
    pub(crate) fn draw_menu(&mut self, scene: &mut Scene, area: Rect) {
        scene.fill(area, 0, RAISED);
        scene.fill(Rect::new(area.right() - 1, area.y, 1, area.height), 0, LINE);
        scene.hit(area, Action::Nothing);
        let width = area.width - 2 * SIDE;
        let to_set_up = self.installed(TO_SET_UP);
        let foot = height_of(to_set_up.len(), width) + 2 * GAP;
        // On a tiny screen, all of it scrolls.
        let has_foot = foot <= area.height / 2;
        let foot = if has_foot { foot } else { 0 };
        let above = Rect::new(area.x, area.y, area.width, area.height - foot);
        let mut scroll = core::mem::take(&mut self.menu_scroll);
        scene.scroll(above, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_views(scene, at));
            if !has_foot {
                flow.apart(|at| draw_entries(scene, at, &to_set_up));
            }
            flow.height()
        });
        self.menu_scroll = scroll;
        if has_foot {
            scene.fill(Rect::new(area.x, above.bottom(), above.width, 1), 0, LINE);
            let at = At::new(area.x + SIDE, above.bottom() + GAP, width);
            draw_entries(scene, at, &to_set_up);
        }
    }

    /// Without the parts of EvolOS that are not installed.
    fn installed<'a, const N: usize>(&self, entries: [Entry<'a>; N]) -> Vec<Entry<'a>> {
        let entries = entries.into_iter();
        entries
            .filter(|entry| self.has_part_for(entry.action))
            .collect()
    }

    fn draw_views(&self, scene: &mut Scene, at: At) -> i32 {
        let rooms = self.rooms_in_menu();
        let views = self.kept.sorted(self.setup.clock.on_the_wall());
        let has_none = views.is_empty() && rooms.is_empty();
        let rooms = rooms.iter().map(|(number, name)| Entry {
            action: Action::OpenRooms(*number),
            name,
            // As a room with light in it.
            color: AMBER,
            picture: Picture::Letters(initials(name)),
        });
        let own = rooms.chain(views.into_iter().map(entry));
        let entries: Vec<Entry> = self.installed(FIRST).into_iter().chain(own).collect();
        let mut flow = Flow::new(at);
        flow.add(|at| {
            scene.text((at.x, at.y + 2), HEADING, Face::Bold, TEXT, "Views");
            HEADING.1 + 4
        });
        flow.add(|at| draw_entries(scene, at, &entries));
        if has_none {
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

fn entry(view: &Kept) -> Entry<'_> {
    Entry {
        action: Action::OpenKept(view.id),
        name: &view.name,
        color: color(view),
        picture: match view.icon.is_empty() {
            true => Picture::Letters(initials(&view.name)),
            false => Picture::Emoji(&view.icon),
        },
    }
}

fn columns(width: i32) -> i32 {
    (width / LEAST_COLUMN).max(1)
}

fn height_of(entries: usize, width: i32) -> i32 {
    let rows = entries.div_ceil(columns(width) as usize) as i32;
    rows * (ENTRY + GAP) - GAP
}

fn draw_entries(scene: &mut Scene, at: At, entries: &[Entry]) -> i32 {
    let columns = columns(at.width);
    let width = at.width / columns;
    for (index, entry) in entries.iter().enumerate() {
        let (row, column) = (index as i32 / columns, index as i32 % columns);
        let place = (at.x + column * width, at.y + row * (ENTRY + GAP));
        draw_entry(scene, Rect::new(place.0, place.1, width, ENTRY), entry);
    }
    height_of(entries.len(), at.width)
}

fn draw_entry(scene: &mut Scene, area: Rect, entry: &Entry) {
    let inner = area.grown(-2);
    if scene.active(inner, CARD_RADIUS, entry.action) {
        scene.fill(inner, CARD_RADIUS, RAISED_MORE);
    }
    let middle = area.x + area.width / 2;
    let disc = Rect::new(middle - DISC / 2, area.y + NEAR, DISC, DISC);
    let color = entry.color;
    scene.fill(disc, DISC / 2, color | TINT);
    scene.outline(disc, DISC / 2, color, 2);
    match &entry.picture {
        Picture::Icon(icon) => {
            let inset = (DISC - SIGN) / 2;
            scene.draw(Shape::Icon {
                icon: *icon,
                rect: Rect::new(disc.x + inset, disc.y + inset, SIGN, SIGN),
                color: TEXT,
            });
        }
        Picture::Emoji(emoji) => draw_middle(scene, disc, PICTURE, Face::Regular, color, emoji),
        Picture::Letters(letters) => draw_middle(scene, disc, LETTERS, Face::Bold, color, letters),
    }
    let name = scene.shortened(SMALL, Face::Regular, entry.name, area.width - 2 * NEAR);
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
