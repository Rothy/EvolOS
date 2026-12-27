//! An open view on the screen, and what the user does with it.

mod layout;
mod play;
mod source;
mod words;

use alloc::{boxed::Box, collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use evolos_elements::{
    editor::{Edit, Editor},
    flow::At,
    flow::{Scroll, Stop},
    font::Fonts,
    paint::{Item, Rect},
    scene::Scene,
    select::Menu,
};
use evolos_protocol::{Key, keys};
use evolos_view_parts::{Checked, Problem};
use evolos_views::description::Value;

use crate::{
    ButtonLook, Event, Id, Live, Made, Node, Shown,
    board::{Board, draw_use},
    draw::{Action, choices, limits},
    entries,
    hand::Hand,
    tree::walk,
};
pub use play::Placed;
use source::Source;

/// The view itself allows less.
const MOST_LETTERS: usize = 10_000;

/// Keeps what the elements need between two pictures. Everything stays inside
/// of the area that `view` gets.
pub struct Screen {
    source: Source,
    /// One for each field that can be seen.
    fields: BTreeMap<Id, Editor>,
    menu: Option<(Id, Menu)>,
    scroll: Scroll,
    /// The next picture puts the focus on the first element.
    begins: bool,
    focus: Option<Action>,
    hover: Option<Action>,
    pressed: Option<Action>,
    is_down: bool,
    hits: Vec<(Rect, Action)>,
    stops: Vec<Stop<Action>>,
    boards: Vec<Placed>,
    hand: Hand,
    /// The last place that a board heard of.
    told: (i32, i32),
    layout: layout::Last,
    now: f64,
}

/// What draws the elements of a screen. Borrows only a part of it.
macro_rules! drawing {
    ($screen:ident, $layout:expr, $boards:ident) => {
        crate::draw::Drawing {
            fields: &mut $screen.fields,
            menu: &mut $screen.menu,
            is_in_card: false,
            places: crate::draw::Places::default(),
            is_in_row: false,
            card_height: 0,
            most_height: $layout.most_height,
            hand: &$screen.hand,
            boards: &mut $boards,
        }
    };
}
use drawing;

impl Screen {
    pub fn new(made: Made) -> Self {
        Screen::of(Source::Made(made))
    }

    /// Opens a view in parts.
    pub fn parts(live: Live) -> Self {
        Screen::of(Source::Live(Box::new(live)))
    }

    fn of(source: Source) -> Self {
        Screen {
            source,
            fields: BTreeMap::new(),
            menu: None,
            scroll: Scroll::default(),
            begins: true,
            focus: None,
            hover: None,
            pressed: None,
            is_down: false,
            hits: Vec::new(),
            stops: Vec::new(),
            boards: Vec::new(),
            hand: Hand::default(),
            told: (0, 0),
            layout: layout::Last::default(),
            now: 0.0,
        }
    }

    /// Replaces a view in parts by a changed one, which keeps the values that
    /// still fit. Anything else becomes the new view.
    pub fn change(&mut self, view: Checked) {
        let empty = Source::Live(Box::new(Live::new(view.clone(), self.now, 0)));
        if let Source::Live(live) = core::mem::replace(&mut self.source, empty) {
            self.source = Source::Live(Box::new(live.changed(view)));
        }
        self.hand.stop();
        self.menu = None;
        self.pressed = None;
    }

    /// What went wrong in the programs of the view when it was used last. The
    /// view goes on with the values from before.
    pub fn problem(&self) -> Option<&Problem> {
        self.source.live().and_then(Live::problem)
    }

    /// Seconds until the view wants to hear of the time again. `Some(0.0)`
    /// while something moves, then every picture needs a new one.
    pub fn rest(&self) -> Option<f64> {
        if self.hand.is_gliding() {
            return Some(0.0);
        }
        match &self.source {
            Source::Made(made) if made.needs_time() => {
                Some(1.0 - (self.now - libm::floor(self.now)))
            }
            Source::Made(_) => None,
            Source::Live(live) => live.rest(),
        }
    }

    /// The values of a view in parts as JSON, for a model that changes it.
    pub fn values_as_json(&self) -> String {
        self.source.live().map(Live::values).unwrap_or_default()
    }

    pub fn title(&self) -> &str {
        match &self.source {
            Source::Made(made) => made.title(),
            Source::Live(live) => live.title(),
        }
    }

    pub fn icon(&self) -> &str {
        match &self.source {
            Source::Made(made) => made.icon(),
            Source::Live(live) => live.icon(),
        }
    }

    /// Draws an own element alone, as it stands in the view right now, and at
    /// most as large. If it is there more than once, the one with the most to
    /// see. Returns its height, or nothing if it is not on the screen.
    pub fn draw_element<A: Copy + PartialEq>(
        &mut self,
        name: &str,
        scene: &mut Scene<A>,
        at: At,
        most_height: i32,
    ) -> Option<i32> {
        let element = self.source.live()?.element(name)?;
        let nodes = self.source.tree();
        let mut best: Option<(usize, Rc<Board>, usize)> = None;
        walk(&nodes, &mut |node| {
            let Shown::Board(board) = &node.what else {
                return;
            };
            for (place, one) in board.uses.iter().enumerate() {
                let visible = board.visible(one);
                if one.element == element && best.as_ref().is_none_or(|best| visible > best.0) {
                    best = Some((visible, Rc::clone(board), place));
                }
            }
        });
        let (_, board, place) = best?;
        let height = draw_use(scene, &board, &board.uses[place], at, most_height);
        Some(height)
    }

    /// The values of a view that is no view in parts.
    pub fn values(&self) -> Vec<Value> {
        match &self.source {
            Source::Made(made) => made.values(),
            Source::Live(_) => Vec::new(),
        }
    }

    pub fn needs_time(&self) -> bool {
        self.rest().is_some()
    }

    /// Seconds since 1970, in the time of the user, with fractions. Belongs
    /// before every event, and whenever `rest` is over.
    pub fn tick(&mut self, now: f64) {
        if now.is_finite() {
            self.now = now;
        }
        self.source.handle(Event::Time(now));
        self.hand.tick(now);
    }

    /// The user comes back to it.
    pub fn open(&mut self) {
        self.leave();
        self.begins = true;
    }

    /// The user does something elsewhere.
    pub fn leave(&mut self) {
        self.begins = false;
        self.menu = None;
        self.focus = None;
        self.hover = None;
        self.pressed = None;
        self.hand.stop();
    }

    pub fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    /// Draws everything inside of the area.
    pub fn view(&mut self, fonts: &mut Fonts, area: Rect) -> Vec<Item> {
        let nodes = self.source.tree();
        self.hand.follow(&nodes);
        self.refresh_fields(&nodes);
        let focus = self.focus;
        let place = focus.and_then(|focus| self.stop_of(focus));
        let items = self.draw(fonts, area, &nodes);
        if core::mem::take(&mut self.begins)
            && let Some(first) = self.stops.first()
            && first.area.bottom() <= area.bottom()
            && self.is_good_start(first.action)
        {
            self.focus = Some(first.action);
        }
        self.focus = self.focus.and_then(|focus| match focus {
            _ if self.stop_of(focus).is_some() => Some(focus),
            // At the end of the range, the button is gone.
            Action::More(id) | Action::Less(id) => {
                let others = [Action::Write(id), Action::Less(id), Action::More(id)];
                let mut others = others.into_iter();
                others.find(|&other| self.stop_of(other).is_some())
            }
            // The next one lies where this one was.
            Action::Thing(_) => {
                let last = self.stops.len().checked_sub(1)?;
                Some(self.stops[place?.min(last)].action)
            }
            _ => None,
        });
        if self.focus == focus {
            items
        } else {
            self.draw(fonts, area, &nodes)
        }
    }

    fn stop_of(&self, action: Action) -> Option<usize> {
        self.stops.iter().position(|stop| stop.action == action)
    }

    /// The keys of a view in parts work best without a focus.
    fn is_good_start(&self, first: Action) -> bool {
        self.source.live().is_none() || matches!(first, Action::Write(_))
    }

    fn draw(&mut self, fonts: &mut Fonts, area: Rect, nodes: &Rc<Vec<Node>>) -> Vec<Item> {
        let layout = self.layout(fonts, area, nodes);
        let mut scene = Scene::new(fonts, area);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        // New rows at the end must not move what the user looks at.
        self.scroll.follows = false;
        let mut boards = Vec::new();
        let mut drawing = drawing!(self, layout, boards);
        scene.scroll(area, layout.column, &mut self.scroll, |scene, at| {
            drawing.all(scene, at, nodes, layout)
        });
        let drawn = scene.finish();
        (self.hits, self.stops, self.boards) = (drawn.hits, drawn.stops, boards);
        let stops = &self.stops;
        let is_there = |id| stops.iter().any(|stop| stop.action == Action::Open(id));
        self.menu.take_if(|(id, _)| !is_there(*id));
        drawn.items
    }

    /// Gives every field its text. The cursor stays where it was, counted from
    /// the end.
    fn refresh_fields(&mut self, nodes: &[Node]) {
        let mut fields = BTreeMap::new();
        walk(nodes, &mut |node| {
            let (text, is_line) = match &node.what {
                Shown::Input { text, lines, .. } => (text, *lines == 1),
                Shown::Number { text, .. } => (text, true),
                _ => return,
            };
            let mut editor = self.fields.remove(&node.id).unwrap_or_else(|| {
                let mut editor = if is_line {
                    Editor::line(MOST_LETTERS)
                } else {
                    Editor::new(MOST_LETTERS)
                };
                editor.set(text);
                if !is_line {
                    editor.place(0);
                }
                editor
            });
            if editor.text() != *text {
                let after = editor.letters().len() - editor.cursor();
                editor.set(text);
                editor.place(editor.letters().len().saturating_sub(after));
            }
            fields.insert(node.id, editor);
        });
        self.fields = fields;
    }

    /// Returns whether the user began something here.
    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> bool {
        let hit = self.hit_at(place);
        self.hover = hit;
        let was_down = core::mem::replace(&mut self.is_down, button);
        if button && !was_down {
            self.pressed = hit;
            self.focus = self
                .focus
                .filter(|focus| !matches!(focus, Action::Thing(_)));
            self.grasp(place);
        } else if button {
            self.pull(place);
        }
        if button && let Some(Action::Slide(id)) = self.pressed {
            self.slide_to(id, place.0);
        }
        if !button && was_down && self.let_go(place) {
            self.pressed = None;
        } else if !button
            && was_down
            && let Some(action) = self.pressed.take()
            && hit == Some(action)
        {
            self.focus = None;
            self.act(action);
            if let Action::Write(id) = action
                && let Some(editor) = self.fields.get_mut(&id)
            {
                editor.point(fonts, place);
            }
        }
        button && !was_down && hit.is_some()
    }

    pub fn wheel(&mut self, steps: i32) {
        match &mut self.menu {
            Some((_, menu)) => menu.scroll.wheel(steps),
            None => self.scroll.wheel(steps),
        }
    }

    /// `edit` is what the key means in a text. Returns whether the key did
    /// something here.
    pub fn key(&mut self, fonts: &mut Fonts, key: Key, edit: Option<Edit>) -> bool {
        if self.menu.is_some() {
            return self.key_in_menu(key, edit);
        }
        if let Some(is_used) = self.key_with_held(key) {
            return is_used;
        }
        match (key.usage, self.focus) {
            (keys::TAB, _) => return self.step(!key.shift),
            (keys::PAGE_UP | keys::PAGE_DOWN, _) => {
                self.scroll.page(key.usage == keys::PAGE_DOWN);
            }
            (_, Some(Action::Write(id))) => return self.key_in_field(fonts, key, id, edit),
            (keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE, Some(Action::Thing(id))) => {
                self.use_thing(id, key.usage != keys::SPACE);
            }
            (keys::ENTER | keys::KEYPAD_ENTER | keys::SPACE, Some(action)) => self.act(action),
            (_, Some(Action::Slide(id))) if edit.is_some() => self.slide_by(id, edit),
            _ if self.key_of_view(key, edit) => {}
            (usage @ (keys::UP | keys::DOWN | keys::LEFT | keys::RIGHT), Some(_)) => {
                self.step(matches!(usage, keys::DOWN | keys::RIGHT));
            }
            (keys::UP, None) => self.scroll.wheel(1),
            (keys::DOWN, None) => self.scroll.wheel(-1),
            _ => return false,
        }
        true
    }

    fn key_in_menu(&mut self, key: Key, edit: Option<Edit>) -> bool {
        let Some((id, mut menu)) = self.menu.take() else {
            return false;
        };
        let options = match self.find(id) {
            Some(Shown::Choice { options, .. }) => options,
            _ => Vec::new(),
        };
        let choices = choices(id, &options);
        match (key.usage, edit) {
            (keys::ESCAPE, _) => return true,
            (keys::TAB, _) => return self.step(!key.shift),
            (keys::ENTER | keys::KEYPAD_ENTER, _) => {
                if let Some(action) = menu.action(&choices) {
                    self.act(action);
                }
                return true;
            }
            (keys::PAGE_UP | keys::PAGE_DOWN, _) => {
                menu.page(key.usage == keys::PAGE_DOWN, &choices);
            }
            (_, Some(edit)) => menu.edit(edit, &choices),
            _ => {}
        }
        self.menu = Some((id, menu));
        true
    }

    fn key_in_field(&mut self, fonts: &mut Fonts, key: Key, id: Id, edit: Option<Edit>) -> bool {
        let usage = key.usage;
        let shown = self.find(id);
        let is_number = matches!(shown, Some(Shown::Number { .. }));
        let is_long = matches!(shown, Some(Shown::Input { lines, .. }) if lines > 1);
        let is_enter = matches!(usage, keys::ENTER | keys::KEYPAD_ENTER);
        let edit = match edit {
            _ if is_enter && is_long => Edit::Insert('\n'),
            _ if (is_enter || usage == keys::ESCAPE) && self.key_of_view(key, None) => return true,
            _ if is_enter => {
                if let Some(button) = self.main_button_after(id) {
                    self.act(Action::Press(button));
                }
                return true;
            }
            Some(edit @ (Edit::Up | Edit::Down)) if !is_long => {
                match (is_number, edit) {
                    (true, Edit::Up) => self.act(Action::More(id)),
                    (true, _) => self.act(Action::Less(id)),
                    (false, _) => {
                        self.step(edit == Edit::Down);
                    }
                }
                return true;
            }
            Some(edit) => edit,
            None => return false,
        };
        if let Some(editor) = self.fields.get_mut(&id) {
            let before = editor.text();
            editor.edit(fonts, edit);
            let text = editor.text();
            if text != before {
                self.source.handle(Event::Edit(id, text));
            }
        }
        true
    }

    fn act(&mut self, action: Action) {
        match action {
            Action::Press(id) => {
                self.source.handle(Event::Press(id));
                if matches!(id.part, entries::ADD | entries::CORRECT) {
                    let button = self.focus.map(|_| action);
                    self.focus = self.first_field(id).map(Action::Write).or(button);
                }
            }
            Action::More(id) => self.source.handle(Event::More(id)),
            Action::Less(id) => self.source.handle(Event::Less(id)),
            Action::Choose(id, option) => {
                self.menu = None;
                self.source.handle(Event::Choose(id, option));
            }
            Action::Open(_) if self.menu.is_some() => self.menu = None,
            Action::Open(id) => {
                if let Some(Shown::Choice { chosen, .. }) = self.find(id) {
                    self.menu = Some((id, Menu::new(chosen)));
                }
            }
            Action::Write(_) => self.focus = Some(action),
            Action::Thing(id) => self.source.handle(Event::Press(id)),
            Action::Slide(_) | Action::Board(_) => {}
        }
    }

    /// Moves the focus. Returns false at the end, where it leaves the view.
    pub fn step(&mut self, forward: bool) -> bool {
        let mut stops = self.stops.iter();
        let focus = self.focus;
        let now = focus.and_then(|focus| stops.position(|stop| stop.action == focus));
        let next = match (now, forward) {
            (None, true) => Some(0),
            (None, false) => self.stops.len().checked_sub(1),
            (Some(now), true) => Some(now + 1),
            (Some(now), false) => now.checked_sub(1),
        };
        let Some(&stop) = next.and_then(|next| self.stops.get(next)) else {
            return false;
        };
        self.focus = Some(stop.action);
        self.scroll.show(&stop);
        if let Action::Write(id) = stop.action
            && let Some(editor) = self.fields.get_mut(&id)
        {
            editor.place(usize::MAX);
        }
        true
    }

    fn slide_to(&mut self, id: Id, x: i32) {
        let stop = self
            .stop_of(Action::Slide(id))
            .map(|stop| self.stops[stop].area);
        if let Some(Shown::Slider { value, range, .. }) = self.find(id)
            && let Some(stop) = stop
        {
            let new = limits(&range).at(stop, x);
            if new != value {
                self.source.handle(Event::Slide(id, new));
            }
        }
    }

    fn slide_by(&mut self, id: Id, edit: Option<Edit>) {
        if let Some(Shown::Slider { value, range, .. }) = self.find(id)
            && let Some(edit) = edit
        {
            let new = limits(&range).edit(value, edit);
            if new != value {
                self.source.handle(Event::Slide(id, new));
            }
        }
    }

    fn find(&mut self, id: Id) -> Option<Shown> {
        let nodes = self.source.tree();
        let mut found = None;
        walk(&nodes, &mut |node| {
            if node.id == id {
                found = Some(node.what.clone());
            }
        });
        found
    }

    /// The first field of a row that is written.
    fn first_field(&mut self, of: Id) -> Option<Id> {
        let nodes = self.source.tree();
        let mut first = None;
        walk(&nodes, &mut |node| {
            let is_field = matches!(node.what, Shown::Input { .. } | Shown::Number { .. });
            if is_field && (node.id.element, node.id.row) == (of.element, of.row) {
                first = first.or(Some(node.id));
            }
        });
        first
    }

    /// The Enter key in a field presses the next button, if it is the main one.
    fn main_button_after(&mut self, id: Id) -> Option<Id> {
        let nodes = self.source.tree();
        let (mut is_after, mut button) = (false, None);
        walk(&nodes, &mut |node| {
            is_after |= node.id == id;
            if let Shown::Button { look, .. } = node.what
                && is_after
            {
                button = button.or(Some((node.id, look)));
            }
        });
        let button = button.filter(|(_, look)| *look == ButtonLook::Main);
        button.map(|(id, _)| id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{made, open};
    use alloc::{format, string::String};
    use evolos_elements::paint::Shape;

    const EVERY_ELEMENT: &str = include_str!("../examples/every-element.json");
    const AREA: Rect = Rect::new(0, 56, 800, 500);

    struct Desk {
        screen: Screen,
        fonts: Fonts,
        area: Rect,
        items: Vec<Item>,
    }

    impl Desk {
        fn new(made: Made) -> Self {
            Desk::with(made, AREA)
        }

        fn with(made: Made, area: Rect) -> Self {
            let mut desk = Desk {
                screen: Screen::new(made),
                fonts: Fonts::new(),
                area,
                items: Vec::new(),
            };
            desk.draw();
            desk
        }

        fn draw(&mut self) {
            self.items = self.screen.view(&mut self.fonts, self.area);
        }

        fn press(&mut self, usage: u8) -> bool {
            self.key(Key {
                usage,
                ..Key::default()
            })
        }

        fn key(&mut self, key: Key) -> bool {
            let edit = match key.usage {
                keys::BACKSPACE => Some(Edit::Backspace { word: false }),
                keys::LEFT => Some(Edit::Left { word: false }),
                keys::RIGHT => Some(Edit::Right { word: false }),
                keys::UP => Some(Edit::Up),
                keys::DOWN => Some(Edit::Down),
                keys::HOME => Some(Edit::Home),
                keys::END => Some(Edit::End),
                keys::SPACE => Some(Edit::Insert(' ')),
                _ => None,
            };
            let is_used = self.screen.key(&mut self.fonts, key, edit);
            self.draw();
            is_used
        }

        fn write(&mut self, text: &str) {
            for letter in text.chars() {
                let edit = Some(Edit::Insert(letter));
                self.screen.key(&mut self.fonts, Key::default(), edit);
                self.draw();
            }
        }

        fn point(&mut self, place: (i32, i32), button: bool) {
            self.screen.point(&mut self.fonts, place, button);
            self.draw();
        }

        fn click(&mut self, action: Action) {
            let hits = &self.screen.hits;
            let hit = hits.iter().find(|hit| hit.1 == action);
            let area = hit.unwrap_or_else(|| panic!("no {action:?}")).0;
            let place = (area.x + area.width / 2, area.y + area.height / 2);
            for button in [false, true, false] {
                self.point(place, button);
            }
        }

        fn actions(&self) -> Vec<Action> {
            self.screen.stops.iter().map(|stop| stop.action).collect()
        }

        fn shows(&self, text: &str) -> bool {
            self.items
                .iter()
                .any(|item| matches!(&item.shape, Shape::Text { text: shown, .. } if shown == text))
        }

        fn focus(&self) -> Action {
            self.screen.focus.expect("something has the focus")
        }
    }

    #[test]
    fn the_longest_calculations_fit_on_the_stack_of_a_cell() {
        let work = || {
            let more = "+1".repeat(99);
            let computed: Vec<_> = (0..60)
                .map(|at| match at {
                    0 => format!(r#""c0":"1{more}""#),
                    _ => format!(r#""c{at}":"c{}{more}""#, at - 1),
                })
                .collect();
            let sum = format!("sum(rows, item.a{})", "+1".repeat(97));
            let shown = format!(r#"{{"text":"{{c59}} {{{sum}}}"}}"#);
            let button = format!(
                r#"{{"button":"B","do":"{}a = {sum}"}}"#,
                "if (a) { ".repeat(7)
            )
            .replace(&sum, &(sum.clone() + &" }".repeat(7)));
            let content = (0..7).fold(format!("{shown},{button}"), |inside, _| {
                format!(r#"{{"card":"C","content":[{inside}]}}"#)
            });
            let text = format!(
                r#"{{"title":"T","values":{{"a":1,"rows":[{{"a":3}}]}},"computed":{{{}}},"content":[{content}]}}"#,
                computed.join(",")
            );
            let mut desk = Desk::new(open(&text));
            for _ in 0..3 {
                let shown = format!("{:?}", desk.items);
                assert!(shown.contains("5941") && shown.contains("100"), "{shown}");
                desk.screen.step(true);
                desk.press(keys::ENTER);
            }
        };
        let stack = std::thread::Builder::new().stack_size(256 << 10);
        stack.spawn(work).unwrap().join().unwrap();
    }

    #[test]
    fn nothing_leaves_the_area_in_any_size() {
        let areas = [
            Rect::new(0, 56, 1920, 900),
            Rect::new(0, 56, 1024, 600),
            Rect::new(100, 56, 320, 60),
            Rect::new(0, 0, 320, 200),
            Rect::new(3, 5, 1, 1),
            Rect::new(0, 56, 0, 0),
            Rect::new(0, 56, 320, -20),
        ];
        for area in areas {
            let mut desk = Desk::with(open(EVERY_ELEMENT), area);
            for round in 0..60 {
                for item in &desk.items {
                    let visible = item.visible;
                    assert!(
                        visible.is_empty() || visible.intersection(area) == visible,
                        "{area:?}, {item:?}"
                    );
                }
                for (hit, action) in &desk.screen.hits {
                    assert_eq!(hit.intersection(area), *hit, "{action:?}");
                }
                match round % 4 {
                    0 => desk.screen.wheel(-1),
                    1 => _ = desk.press(keys::ENTER),
                    _ => _ = desk.press(keys::TAB),
                }
                desk.draw();
            }
        }
    }

    #[test]
    fn everything_works_without_a_mouse() {
        let mut desk = Desk::new(open(EVERY_ELEMENT));
        let all = desk.actions();
        assert_eq!(desk.focus(), all[0], "the first element is ready to use");
        for &action in &all[1..] {
            assert!(desk.press(keys::TAB));
            assert_eq!(desk.focus(), action);
            let stop = |stop: &&Stop<Action>| stop.action == action;
            let stop = desk.screen.stops.iter().find(stop).unwrap();
            assert_eq!(stop.area.intersection(AREA), stop.area, "it can be seen");
        }
        assert!(!desk.press(keys::TAB), "the focus leaves the view");
        let back = Key {
            usage: keys::TAB,
            shift: true,
            ..Key::default()
        };
        for _ in &all[1..] {
            assert!(desk.key(back));
        }
        assert_eq!(desk.focus(), all[0]);
        assert!(!desk.key(back));
    }

    #[test]
    fn typing_adds_a_row_and_keeps_the_focus() {
        let mut desk = Desk::with(open(EVERY_ELEMENT), Rect::new(0, 0, 1024, 2000));
        desk.press(keys::END);
        desk.write("XY");
        desk.press(keys::HOME);
        desk.write("Z");
        desk.press(keys::ENTER);
        assert!(desk.shows("ZoneXY"));
        desk.write("Next");
        desk.press(keys::BACKSPACE);
        desk.press(keys::ENTER);
        assert!(desk.shows("Nex"));
    }

    #[test]
    fn rows_are_added_and_corrected_without_a_mouse() {
        let content = r#"{"entries":"others"},{"text":"= {sum(others, item.x)}"}"#;
        let mut desk = Desk::new(made(content));
        for number in ["4", "5"] {
            desk.write(number);
            desk.press(keys::ENTER);
        }
        assert!(desk.shows("= 9") && desk.shows("X: 4"));
        assert!(matches!(desk.focus(), Action::Write(_)), "ready for more");
        while !matches!(desk.focus(), Action::Press(id) if id.part == entries::CORRECT) {
            desk.press(keys::TAB);
        }
        desk.press(keys::ENTER);
        assert!(!desk.shows("X: 4"));
        desk.press(keys::END);
        desk.write("0");
        desk.press(keys::ENTER);
        assert!(desk.shows("= 45") && desk.shows("X: 40"));
        assert!(matches!(desk.focus(), Action::Press(id) if id.part == entries::CORRECT));
    }

    #[test]
    fn a_counter_keeps_the_focus_at_the_end_of_its_range() {
        let mut desk = Desk::new(made(r#"{"counter":"a","label":"C","max":2}"#));
        desk.press(keys::TAB);
        desk.press(keys::ENTER);
        assert!(desk.shows("2"));
        assert!(matches!(desk.focus(), Action::Less(_)));
        desk.press(keys::ENTER);
        assert!(desk.shows("1"));
    }

    #[test]
    fn a_field_that_changes_a_text_keeps_the_cursor() {
        let input = r#"{"input":"word","label":"L","do":"word = upper(word)"},{"input":"word","label":"M","lines":3}"#;
        let mut desk = Desk::new(made(input));
        desk.press(keys::END);
        desk.write("abc");
        desk.press(keys::LEFT);
        desk.write("d");
        assert!(desk.shows("XABDC"));
        assert!(desk.press(keys::DOWN), "leaves a field with one line");
        desk.press(keys::ENTER);
        desk.write("end");
        assert!(desk.shows("end"));
    }

    #[test]
    fn numbers_stop_at_the_end_of_their_range() {
        let content = r#"{"number":"a","label":"N","min":0,"max":3},{"text":"= {a}"}"#;
        let mut desk = Desk::new(made(content));
        let [write, less, more] = desk.actions()[..] else {
            panic!()
        };
        desk.click(less);
        assert!(desk.shows("= 0"));
        assert_eq!(desk.actions(), [write, more], "nothing is below");
        desk.click(write);
        for _ in 0..5 {
            desk.press(keys::UP);
        }
        assert!(desk.shows("= 3"));
        desk.press(keys::BACKSPACE);
        desk.write("2");
        assert!(desk.shows("= 2"));
        desk.press(keys::TAB);
        desk.press(keys::TAB);
        desk.press(keys::ENTER);
        assert!(desk.shows("= 3"));
        assert_eq!(desk.focus(), write, "the button for more is gone");
    }

    #[test]
    fn sliders_follow_the_mouse_and_the_keys() {
        let content = r#"{"slider":"a","label":"S","min":0,"max":10},{"text":"= {a}"}"#;
        let mut desk = Desk::new(made(content));
        let area = desk.screen.hits[0].0;
        let y = area.y + area.height / 2;
        desk.point((area.x + area.width / 2, y), true);
        assert!(desk.shows("= 5"));
        desk.point((area.right() + 500, 0), true);
        assert!(desk.shows("= 10"), "also beside the slider");
        desk.point((area.x, y), false);
        desk.point((area.x, y), false);
        assert!(desk.shows("= 10"));
        desk.press(keys::TAB);
        desk.press(keys::LEFT);
        assert!(desk.shows("= 9"));
        desk.press(keys::HOME);
        assert!(desk.shows("= 0"));
    }

    #[test]
    fn a_menu_opens_and_closes() {
        let content = r#"{"choice":"word","label":"C","look":"menu","options":["x","y","z"]},{"text":"= {word}"}"#;
        let mut desk = Desk::new(made(content));
        let open = desk.focus();
        let Action::Open(id) = open else { panic!() };
        desk.press(keys::ENTER);
        desk.press(keys::DOWN);
        desk.press(keys::ENTER);
        assert!(desk.shows("= y"));
        assert!(desk.screen.menu.is_none());
        desk.click(open);
        assert!(desk.press(keys::ESCAPE));
        assert!(desk.screen.menu.is_none());
        assert!(!desk.press(keys::ESCAPE), "the program around uses it");
        desk.click(open);
        desk.click(Action::Choose(id, 2));
        assert!(desk.shows("= z"));
        desk.click(open);
        desk.click(open);
        assert!(desk.screen.menu.is_none());
    }

    #[test]
    fn a_click_begins_and_ends_at_the_same_element() {
        let mut desk = Desk::new(made(
            r#"{"button":"B","do":"a += 1"},{"text":"= {a}"},{"button":"C","do":"a = 0"}"#,
        ));
        let area = desk.screen.hits[0].0;
        let place = (area.x + 3, area.y + 3);
        desk.point(place, true);
        desk.point((0, 0), true);
        desk.point((0, 0), false);
        assert!(desk.shows("= 1"));
        desk.point(place, true);
        desk.point(place, false);
        assert!(desk.shows("= 2"));
        desk.point((0, 0), true);
        desk.point(place, false);
        assert!(desk.shows("= 2"));
        desk.press(keys::TAB);
        desk.press(keys::SPACE);
        assert!(desk.shows("= 3"));
        desk.press(keys::DOWN);
        desk.press(keys::ENTER);
        assert!(desk.shows("= 0"));
    }

    #[test]
    fn a_long_view_begins_at_the_top_and_scrolls() {
        let texts: Vec<_> = (0..60)
            .map(|number| format!(r#"{{"text":"T{number}"}}"#))
            .collect();
        let content = format!(
            r#"{},{{"button":"B","do":"a = 0"}},{{"text":"end"}}"#,
            texts.join(",")
        );
        let mut desk = Desk::new(made(&content));
        assert!(desk.shows("T0") && !desk.shows("end"));
        assert!(!desk.screen.has_focus());
        desk.screen.wheel(-500);
        desk.draw();
        assert!(desk.shows("end") && !desk.shows("T0"));
        desk.press(keys::PAGE_UP);
        assert!(!desk.shows("end"));
        desk.press(keys::TAB);
        assert!(desk.screen.has_focus() && desk.shows("B"));
    }

    #[test]
    fn rows_become_columns_only_with_enough_width() {
        let content = r#"{"row":[{"text":"one"},{"text":"two"},{"text":"three"}]}"#;
        let lines = |width| {
            let desk = Desk::with(made(content), Rect::new(0, 0, width, 600));
            let lines = desk.items.iter().filter_map(|item| match &item.shape {
                Shape::Text { baseline, .. } => Some(*baseline),
                _ => None,
            });
            let mut lines: Vec<i32> = lines.collect();
            lines.dedup();
            lines.len()
        };
        assert_eq!((lines(800), lines(300)), (1, 3));
    }

    #[test]
    fn lines_of_a_list_stand_below_each_other() {
        let desk = Desk::with(open(EVERY_ELEMENT), Rect::new(0, 0, 1024, 2000));
        let left_of = |wanted: &str| {
            let mut texts = desk.items.iter().filter_map(|item| match &item.shape {
                Shape::Text { x, text, .. } if text == wanted => Some(*x),
                _ => None,
            });
            texts.next().unwrap_or_else(|| panic!("no {wanted}"))
        };
        assert_eq!(left_of("12"), left_of("7.5"));
        assert_eq!(left_of("7.5"), left_of("-4"));
    }

    #[test]
    fn any_input_is_survived() {
        let mut desk = Desk::new(open(EVERY_ELEMENT));
        let mut seed = 1u32;
        for round in 0..3000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [a, b, c, d] = seed.to_be_bytes();
            let place = (i32::from(b) * 4, i32::from(c) * 3);
            match a % 8 {
                0 | 1 => _ = desk.screen.point(&mut desk.fonts, place, d % 2 == 0),
                2 => desk.screen.wheel(i32::from(b) - 128),
                3 => desk.write(&String::from(char::from(b))),
                4 => desk.screen.tick(f64::from(seed)),
                5 => desk.area.width = place.0,
                _ => _ = desk.press(d % 0x54),
            }
            if round % 3 == 0 {
                desk.draw();
            }
        }
    }
}
