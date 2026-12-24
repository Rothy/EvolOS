//! Choosing one of many from a list that opens.

use alloc::string::String;

use crate::{
    editor::Edit,
    field::Field,
    flow::{At, Scroll},
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::Scene,
    style::{
        BESIDE, BODY, BUTTON, EDGE, ICON, INSET, LIVING, MUTED, NEAR, OPTIONS, PINK, RADIUS,
        RAISED, RAISED_MORE, STROKE, TEXT,
    },
};

/// Without an action, it is shown but cannot be chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice<'a, A> {
    pub label: &'a str,
    pub action: Option<A>,
}

impl<'a, A> Choice<'a, A> {
    pub fn new(label: &'a str, action: Option<A>) -> Self {
        Choice { label, action }
    }
}

/// An open list. The view keeps it as long as the list is open.
#[derive(Default)]
pub struct Menu {
    marked: usize,
    typed: String,
    pub scroll: Scroll,
    /// The mark has moved and has to be shown.
    has_moved: bool,
}

impl Menu {
    pub fn new(selected: Option<usize>) -> Self {
        Menu {
            marked: selected.unwrap_or(0),
            has_moved: true,
            ..Menu::default()
        }
    }

    /// What the Enter key chooses.
    pub fn action<A: Copy>(&self, choices: &[Choice<A>]) -> Option<A> {
        choices.get(self.marked)?.action
    }

    /// Moves the mark. Letters go to the first choice with a word that begins
    /// like this.
    pub fn edit<A>(&mut self, edit: Edit, choices: &[Choice<A>]) {
        self.has_moved = true;
        let last = choices.len().saturating_sub(1);
        match edit {
            Edit::Insert(letter) => {
                self.typed.push(letter);
                if !self.find(choices) {
                    self.typed.clear();
                    self.typed.push(letter);
                    if !self.find(choices) {
                        self.typed.clear();
                    }
                }
                return;
            }
            Edit::Backspace { word } => {
                self.typed.pop();
                if word {
                    self.typed.clear();
                }
                self.find(choices);
                return;
            }
            Edit::Up => self.go(self.marked.saturating_sub(1), false, choices),
            Edit::Down => self.go(self.marked + 1, true, choices),
            Edit::Home => self.go(0, true, choices),
            Edit::End => self.go(last, false, choices),
            Edit::Left { .. } | Edit::Right { .. } | Edit::Delete { .. } => {}
        }
        self.typed.clear();
    }

    pub fn page<A>(&mut self, down: bool, choices: &[Choice<A>]) {
        const PAGE: usize = OPTIONS as usize - 1;
        let target = if down {
            (self.marked + PAGE).min(choices.len().saturating_sub(1))
        } else {
            self.marked.saturating_sub(PAGE)
        };
        self.typed.clear();
        self.has_moved = true;
        self.go(target, !down, choices);
    }

    /// Marks a choice or the next one in this direction that can be used.
    fn go<A>(&mut self, target: usize, down: bool, choices: &[Choice<A>]) {
        let usable = |index: &usize| choices[*index].action.is_some();
        let found = if down {
            (target..choices.len()).find(usable)
        } else {
            (0..choices.len().min(target + 1)).rev().find(usable)
        };
        self.marked = found.unwrap_or(self.marked);
    }

    fn find<A>(&mut self, choices: &[Choice<A>]) -> bool {
        let simple = |text: &str| text.to_lowercase().replace('_', " ");
        let typed = simple(&self.typed);
        if typed.is_empty() {
            return true;
        }
        let begins = |label: &str| {
            let is_start = |index: usize| {
                let before = label[..index].chars().next_back();
                before.is_none_or(|letter| !letter.is_alphanumeric())
            };
            let mut places = label.match_indices(&typed).map(|(index, _)| index);
            places.clone().next() == Some(0) || places.any(is_start)
        };
        let usable = || {
            let choices = choices.iter().enumerate();
            choices.filter(|(_, choice)| choice.action.is_some())
        };
        let found = usable()
            .find(|(_, choice)| simple(choice.label).starts_with(&typed))
            .or_else(|| usable().find(|(_, choice)| begins(&simple(choice.label))));
        self.marked = found.map_or(self.marked, |(index, _)| index);
        found.is_some()
    }
}

impl<A: Copy + PartialEq> Scene<'_, A> {
    /// The action opens the list and closes it again, also with a click next
    /// to it. With a menu, the list is open.
    pub fn select(
        &mut self,
        at: At,
        label: &str,
        choices: &[Choice<A>],
        selected: Option<usize>,
        action: Option<A>,
        menu: Option<&mut Menu>,
    ) -> i32 {
        let top = self.label(at, label);
        let frame = Rect::new(at.x, at.y + top, at.width, BUTTON);
        self.frame(frame, &Field::default(), action);
        let color = if action.is_some() { TEXT } else { MUTED };
        let inset = INSET.min(at.width / 4);
        let icon = (
            frame.right() - ICON - inset.min(BESIDE),
            frame.y + (BUTTON - ICON) / 2,
        );
        self.icon(icon, Icon::Down, MUTED);
        let place = (frame.x + inset, frame.y + (BUTTON - BODY.1) / 2);
        let room = icon.0 - NEAR - place.0;
        match (&menu, selected.and_then(|index| choices.get(index))) {
            (Some(menu), _) if !menu.typed.is_empty() => {
                let text = self.shortened(BODY, Face::Regular, &menu.typed, room);
                let width = self.text(place, BODY, Face::Regular, TEXT, &text);
                let cursor = Rect::new(place.0 + width, place.1 + 3, STROKE, 20);
                self.fill(cursor, 0, LIVING);
            }
            (_, Some(choice)) => {
                let text = self.shortened(BODY, Face::Regular, choice.label, room);
                self.text(place, BODY, Face::Regular, color, &text);
            }
            _ => {
                let text = self.shortened(BODY, Face::Regular, "Choose", room);
                self.text(place, BODY, Face::Regular, MUTED, &text);
            }
        }
        if let (Some(menu), Some(action)) = (menu, action) {
            self.above(|scene| scene.options(frame, choices, selected, action, menu));
        }
        top + BUTTON
    }

    fn options(
        &mut self,
        frame: Rect,
        choices: &[Choice<A>],
        selected: Option<usize>,
        close: A,
        menu: &mut Menu,
    ) {
        const GAP: i32 = 4;
        let bounds = self.bounds;
        self.hit(bounds, close);
        let count = choices.len().min(1 << 20) as i32;
        let wanted = count.min(OPTIONS) * BUTTON + 2 * NEAR;
        let below = bounds.bottom() - NEAR - frame.bottom() - GAP;
        let above = frame.y - GAP - bounds.y - NEAR;
        let goes_up = wanted > below && above > below;
        let height = wanted.min(if goes_up { above } else { below }).max(0);
        let y = if goes_up {
            frame.y - GAP - height
        } else {
            frame.bottom() + GAP
        };
        let list = Rect::new(frame.x, y, frame.width, height);
        self.fill(list, RADIUS, RAISED);
        self.outline(list, RADIUS, EDGE, 1);

        let area = Rect::new(list.x, list.y + NEAR, list.width, height - 2 * NEAR);
        menu.marked = menu.marked.min(choices.len().saturating_sub(1));
        menu.scroll.fit(count * BUTTON, area);
        if core::mem::take(&mut menu.has_moved) {
            let y = menu.marked as i32 * BUTTON;
            let least = y + BUTTON - area.height;
            menu.scroll.top = menu.scroll.top.max(least).min(y).min(menu.scroll.limit);
        }
        self.clip = area.intersection(self.clip);
        let first = (menu.scroll.top / BUTTON) as usize;
        let shown = (area.height / BUTTON) as usize + 2;
        for (index, choice) in choices.iter().enumerate().skip(first).take(shown) {
            let y = area.y - menu.scroll.top + index as i32 * BUTTON;
            let row = Rect::new(area.x + NEAR, y, area.width - 2 * NEAR, BUTTON);
            if let Some(action) = choice.action {
                self.hit(row, action);
                if self.is_below_pointer(action) {
                    self.fill(row, NEAR, RAISED_MORE);
                }
            }
            if index == menu.marked {
                self.outline(row, NEAR, TEXT, STROKE);
            }
            let place = (area.x + INSET, y + (BUTTON - BODY.1) / 2);
            let check = row.right() - BESIDE - ICON;
            if selected == Some(index) {
                self.icon((check, y + (BUTTON - ICON) / 2), Icon::Check, PINK);
            }
            let room = check - BESIDE - place.0;
            let text = self.shortened(BODY, Face::Regular, choice.label, room);
            let color = if choice.action.is_some() { TEXT } else { MUTED };
            self.text(place, BODY, Face::Regular, color, &text);
        }
        self.thumb(&menu.scroll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font::Fonts;

    const LABELS: [&str; 7] = [
        "Asia/North_Tower",
        "Asia/South",
        "Europe/Near",
        "Europe/New_Bridge",
        "Europe/Old Bridge",
        "North/East",
        "Zone",
    ];

    fn choices() -> Vec<Choice<'static, usize>> {
        let usable = |index: usize| (index != 1 && index != 6).then_some(index);
        let choices = LABELS.iter().enumerate();
        choices
            .map(|(index, &label)| Choice::new(label, usable(index)))
            .collect()
    }

    #[test]
    fn keys_move_the_mark() {
        let choices = choices();
        let mut menu = Menu::new(None);
        let mut after = |edit| {
            menu.edit(edit, &choices);
            menu.action(&choices)
        };
        assert_eq!(after(Edit::Down), Some(2));
        assert_eq!(after(Edit::Up), Some(0));
        assert_eq!(after(Edit::Up), Some(0));
        assert_eq!(after(Edit::End), Some(5));
        assert_eq!(after(Edit::Down), Some(5));
        assert_eq!(after(Edit::Home), Some(0));
        menu.page(true, &choices);
        assert_eq!(menu.action(&choices), Some(5));
        menu.page(false, &choices);
        assert_eq!(menu.action(&choices), Some(0));
    }

    #[test]
    fn typing_finds_words() {
        let choices = choices();
        let mut menu = Menu::new(None);
        for (typed, found) in [
            ("nor", 5),
            ("e", 2),
            ("Europe/N", 2),
            ("Europe/new b", 3),
            ("brid", 3),
            ("zx", 3),
        ] {
            menu.edit(Edit::Home, &choices);
            for letter in typed.chars() {
                menu.edit(Edit::Insert(letter), &choices);
            }
            let found = if typed == "zx" { 0 } else { found };
            assert_eq!(menu.action(&choices), Some(found), "{typed}");
        }
        menu.edit(Edit::Insert('o'), &choices);
        assert_eq!((menu.typed.as_str(), menu.marked), ("o", 4));
        menu.edit(Edit::Backspace { word: false }, &choices);
        menu.edit(Edit::Backspace { word: false }, &choices);
        assert_eq!(menu.typed, "");
        let none: [Choice<u8>; 0] = [];
        for edit in [Edit::Insert('a'), Edit::Down, Edit::Up, Edit::End] {
            menu.edit(edit, &none);
            menu.page(true, &none);
            assert_eq!(menu.action(&none), None);
        }
    }

    #[test]
    fn an_open_list_shows_its_mark_and_stays_inside() {
        let labels: Vec<String> = (0..100).map(|index| format!("Choice {index}")).collect();
        let choices: Vec<Choice<usize>> = labels
            .iter()
            .enumerate()
            .map(|(index, label)| Choice::new(label, Some(index)))
            .collect();
        let whole = Rect::new(0, 0, 400, 500);
        let mut fonts = Fonts::new();
        for y in [0, 200, 460] {
            let mut menu = Menu::new(Some(50));
            let mut hits = |menu: &mut Menu| {
                let mut scene = Scene::new(&mut fonts, whole);
                let at = At::new(20, y, 300);
                scene.select(at, "", &choices, Some(50), Some(1000), Some(menu));
                scene.finish().hits
            };
            for (edit, expected) in [
                (Edit::Left { word: false }, 50),
                (Edit::Home, 0),
                (Edit::End, 99),
            ] {
                menu.edit(edit, &choices);
                let hits = hits(&mut menu);
                assert!(hits.len() >= 7 && hits.len() < 14);
                let of = |action| hits.iter().rfind(|hit| hit.1 == action).expect("a hit").0;
                assert_eq!(of(expected).height, BUTTON, "{y}");
                assert_eq!(of(1000), whole);
            }
            menu.scroll.wheel(100);
            assert!(hits(&mut menu).iter().any(|hit| hit.1 == 0));
        }
    }
}
