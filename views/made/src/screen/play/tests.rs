use alloc::{
    format,
    string::{String, ToString},
};
use evolos_elements::{
    flow::At,
    font::Fonts,
    paint::{Rect, Shape},
    scene::Scene,
};
use evolos_script::{Value, json};
use evolos_view_parts::{Parts, check};

use super::*;
use crate::Live;

const TASKS: &str = include_str!("../../../../../sdk/parts/examples/tasks.txt");
const SOLITAIRE: &str = include_str!("../../../../../sdk/parts/examples/solitaire.txt");
const BUDGET: &str = include_str!("../../../../../sdk/parts/examples/budget.txt");
const AREA: Rect = Rect::new(0, 56, 1366, 712);
const NOW: f64 = 1_798_124_640.0;

/// Piles that take a card with a higher number.
const CARDS: &str = r##"=== view
{"title": "Cards", "values": {"piles": [[3, 5], [4], []], "presses": 0, "name": "", "last": ""},
 "keys": {"enter": "last = 'enter'", "a": "last = 'a'", "left": "last = 'left'"},
 "content": [
  {"board": [600, 400], "content": [
   {"each": "piles", "as": "pile", "index": "p", "content": [
    {"rect": ["p * 200", 0, 180, 400], "fill": "#20403a", "drop": "put(dropped, p)"},
    {"each": "pile", "as": "card", "index": "i", "content": [
     {"rect": ["p * 200 + 10", "10 + i * 60", 160, 50], "fill": "#f0f0f0", "key": "card", "press": "presses++", "drag": "{from: p, card}"}
    ]}
   ]}
  ]},
  {"input": "name", "label": "Name", "lines": 1},
  {"text": "last {last}"}
 ]}
=== processes
// Lays a card on a pile that has no higher one.
function put(what, to) {
  if (piles[to].some(card => card >= what.card)) return;
  piles[what.from] = piles[what.from].filter(card => card !== what.card);
  piles[to].push(what.card);
}
"##;

/// A message that comes and goes with each press on the board.
const MESSAGE: &str = r##"=== view
{"title": "Message", "values": {"on": true},
 "content": [
  {"row": [{"text": "Moves"}, {"button": "New", "do": "on = on"}]},
  {"alert": "Good luck", "if": "on"},
  {"board": [1440, 984], "content": [
   {"rect": [0, 0, 1440, 984], "fill": "#20403a", "press": "on = !on"},
   {"text": "Pile", "at": [100, 100]}
  ]},
  {"note": "Lay every card on a higher one."}
 ]}
"##;

struct Table {
    screen: Screen,
    fonts: Fonts,
    area: Rect,
    texts: Vec<(String, Rect)>,
    now: f64,
}

impl Table {
    fn new(text: &str, seed: u64) -> Self {
        let checked = Parts::read(text).map_err(|problem| Vec::from([problem]));
        let checked = checked.and_then(|parts| check(&parts));
        let checked = checked.unwrap_or_else(|problems| panic!("{problems:#?}"));
        let mut table = Table {
            screen: Screen::parts(Live::new(checked, NOW, seed)),
            fonts: Fonts::new(),
            area: AREA,
            texts: Vec::new(),
            now: NOW,
        };
        table.wait(0.0);
        table
    }

    fn draw(&mut self) {
        let items = self.screen.view(&mut self.fonts, self.area);
        let texts = items.into_iter().filter_map(|item| match item.shape {
            Shape::Text { text, .. } => Some((text, item.visible)),
            _ => None,
        });
        self.texts = texts.collect();
    }

    fn wait(&mut self, seconds: f64) {
        self.now += seconds;
        self.screen.tick(self.now);
        self.draw();
    }

    fn point(&mut self, place: (i32, i32), button: bool) {
        self.screen.tick(self.now);
        self.screen.point(&mut self.fonts, place, button);
        self.draw();
    }

    fn press(&mut self, place: (i32, i32)) {
        for button in [false, true, false] {
            self.point(place, button);
        }
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) {
        self.point(from, false);
        for step in 0..=4 {
            let at = |from: i32, to: i32| from + (to - from) * step / 4;
            self.point((at(from.0, to.0), at(from.1, to.1)), true);
        }
        self.point(to, false);
    }

    fn key(&mut self, usage: u8) -> bool {
        let edit = (usage == keys::SPACE).then_some(Edit::Insert(' '));
        let key = Key {
            usage,
            ..Key::default()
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

    fn press_text(&mut self, text: &str) {
        let shown = self.texts.iter().find(|(shown, _)| shown == text);
        let (_, area) = shown.unwrap_or_else(|| panic!("no {text} in {:?}", self.texts));
        self.press((area.x + area.width / 2, area.y + area.height / 2));
    }

    fn shows(&self, text: &str) -> bool {
        self.texts.iter().any(|(shown, _)| shown == text)
    }

    fn value(&self, name: &str) -> Value {
        let values = json::read(&self.screen.values_as_json()).unwrap();
        values.get(name).unwrap().value()
    }

    fn text(&self, name: &str) -> String {
        json::Json::of(&self.value(name)).write(false)
    }

    /// How many entries each list of a list has.
    fn counts(&self, name: &str) -> Vec<usize> {
        let count = |value: Value| value.as_list().map_or(0, |list| list.len());
        let lists = self.value(name);
        let lists = lists.as_list().unwrap().items();
        lists.into_iter().map(count).collect()
    }

    fn board(&self) -> Placed {
        self.screen.boards[0].clone()
    }

    fn area_of(&self, thing: Id) -> Rect {
        let Placed { board, spot, .. } = self.board();
        spot.area(board.find(thing).unwrap().bounds, (0.0, 0.0))
    }

    /// A place near the upper left corner, where nothing covers it.
    fn corner(&self, thing: Id) -> (i32, i32) {
        let area = self.area_of(thing);
        let place = (area.x + 12, area.y + 8);
        assert_eq!(self.screen.hit_at(place), Some(Action::Thing(thing)));
        place
    }

    fn draggable(&self) -> Vec<Id> {
        let board = self.board().board;
        let things = board.things.iter().filter(|thing| thing.is_draggable);
        things.map(|thing| thing.id).collect()
    }

    fn offers(&mut self, thing: Id) -> Vec<Id> {
        self.screen.source.live_mut().unwrap().offers(thing)
    }

    fn drag_onto(&mut self, thing: Id, place: Id) {
        let (from, to) = (self.area_of(thing), self.area_of(place));
        let grip = self.corner(thing);
        self.drag(grip, (grip.0 + to.x - from.x, grip.1 + to.y - from.y));
    }

    /// Something that can be dragged, and a place that takes it.
    fn a_move(&mut self) -> Option<(Id, Id)> {
        let mut draggable = self.draggable().into_iter();
        draggable.find_map(|thing| Some((thing, *self.offers(thing).first()?)))
    }

    #[track_caller]
    fn is_well(&self) {
        assert_eq!(self.screen.problem(), None);
    }
}

/// A game in which something can be moved right after the cards were dealt.
fn game() -> (Table, Id, Id) {
    let mut games = (1..40).map(|seed| Table::new(SOLITAIRE, seed));
    let game = games.find_map(|mut table| {
        let (thing, place) = table.a_move()?;
        Some((table, thing, place))
    });
    game.expect("almost every game begins with a move")
}

#[test]
fn cards_are_dealt_drawn_and_taken_back() {
    let mut table = Table::new(SOLITAIRE, 3);
    table.is_well();
    assert_eq!(table.counts("tableau"), [1, 2, 3, 4, 5, 6, 7]);
    assert!(table.shows("24 Karten"));
    assert!(table.key(keys::SPACE), "the key belongs to the view");
    assert!(table.shows("23 Karten") && table.shows("1 abgelegt"));
    let Placed { board, spot, .. } = table.board();
    let stock = board.at((60.0, 80.0), 0.0).unwrap();
    let area = spot.area(stock.bounds, (0.0, 0.0));
    table.press((area.x + 20, area.y + 20));
    assert!(table.shows("22 Karten") && table.shows("2 abgelegt"));
    table.press_text("Rückgängig");
    assert!(table.shows("23 Karten"));
    table.write("u");
    assert!(table.shows("24 Karten"));
    let elapsed = table.value("elapsed").number();
    for _ in 0..3 {
        table.wait(1.0);
    }
    assert_eq!(table.value("elapsed").number(), elapsed + 3.0);
    table.is_well();
}

#[test]
fn a_legal_move_by_drag_stays_and_can_be_undone() {
    let (mut table, thing, place) = game();
    let before = (table.text("tableau"), table.text("foundations"));
    table.drag_onto(thing, place);
    table.is_well();
    let after = (table.text("tableau"), table.text("foundations"));
    assert_ne!(before, after);
    assert_eq!(table.screen.rest(), Some(0.0), "it glides to its place");
    table.wait(0.0);
    table.wait(0.2);
    assert_ne!(table.screen.rest(), Some(0.0));
    table.write("u");
    assert_eq!(before.0, table.text("tableau"));
}

#[test]
fn an_illegal_move_glides_back() {
    let mut table = Table::new(SOLITAIRE, 5);
    let before = table.screen.values_as_json();
    let thing = table.draggable()[0];
    let offers = table.offers(thing);
    assert_eq!(table.screen.values_as_json(), before, "a look is no move");
    let Placed { id, board, .. } = table.board();
    let left = board.find(thing).unwrap().bounds.left;
    let mut places = board.things.iter().rev();
    let place = places
        .find(|place| place.has_drop && place.bounds.left != left && !offers.contains(&place.id));
    table.drag_onto(thing, place.unwrap().id);
    assert_eq!(table.screen.values_as_json(), before);
    assert_eq!(table.screen.rest(), Some(0.0), "it is on its way back");
    table.wait(0.0);
    let far = |table: &Table| {
        let moved = table.screen.hand.moved(id, &board, 1.0);
        moved.first().map_or(0.0, |moved| moved.by.0.abs())
    };
    let first = far(&table);
    table.wait(0.05);
    assert!(first > far(&table) && far(&table) > 0.0);
    table.wait(0.15);
    assert!(!table.screen.hand.is_gliding());
    table.is_well();
}

#[test]
fn two_presses_move_as_well() {
    let (mut table, thing, place) = game();
    let before = table.text("tableau");
    let grip = table.corner(thing);
    table.press(grip);
    assert_eq!(table.text("tableau"), before, "it is only selected");
    let area = table.area_of(place);
    table.press((area.x + area.width / 2, area.bottom() - 8));
    assert_ne!(table.text("tableau"), before);
    table.is_well();
}

/// A whole game: `d` draws, and otherwise a card goes from the first pile to
/// the second. `w` is the waste, `f` a foundation.
const GAME: (u64, &str) = (
    15,
    "
        36 32 d wf 4f d d w4 w4 d d 04 w5 d d w0 50 d d wf 4f 1f 1f d wf 4f 54 65 36 63 56 51 54
        4f 2f d wf 53 d d wf d d wf d w5 65 46 4f w4 64 60 w6 wf d 36 63 6f d d wf d w0 4f 2f 4f
        4f d wf d w3 d wf 5f d wf wf wf wf 4f 4f 41 3f wf 4f 3f 2f 0f 3f 3f 0f 3f 2f 5f 5f 5f 0f
        3f 1f 1f 5f 0f 0f 3f
    ",
);

/// The pile on which something lies, by its place on the board.
fn pile(table: &Table, thing: Id) -> char {
    let bounds = table.board().board.find(thing).unwrap().bounds;
    let middle = (bounds.left + bounds.right) / 2.0;
    match (bounds.top > 200.0, middle > 600.0) {
        (true, _) => char::from(b'0' + ((middle - 30.0) / 165.0) as u8),
        (false, true) => 'f',
        (false, false) => 'w',
    }
}

#[test]
fn a_whole_game_can_be_won() {
    let mut table = Table::new(SOLITAIRE, GAME.0);
    for step in GAME.1.split_whitespace() {
        if step == "d" {
            assert!(table.key(keys::SPACE));
        } else {
            let [from, to] = [step.chars().next(), step.chars().last()];
            let mut things = table.draggable();
            things.retain(|&thing| Some(pile(&table, thing)) == from);
            let found = things.into_iter().find_map(|thing| {
                let mut places = table.offers(thing).into_iter();
                let place = places.find(|&place| Some(pile(&table, place)) == to)?;
                Some((thing, place))
            });
            let (thing, place) = found.unwrap_or_else(|| panic!("nobody offers {step}"));
            table.drag_onto(thing, place);
            table.wait(0.0);
            table.wait(0.2);
        }
        table.is_well();
    }
    assert!(table.value("won").truthy());
    assert_eq!(table.counts("foundations"), [13; 4]);
    assert_eq!(table.draggable(), []);
    table.wait(1.0);
    table.is_well();
}

#[test]
fn a_task_is_added_and_dragged_to_another_column() {
    let mut table = Table::new(TASKS, 1);
    if !table.screen.has_focus() {
        table.key(keys::TAB);
    }
    table.write("Call Anna");
    assert!(table.key(keys::ENTER));
    table.is_well();
    assert!(table.text("tasks").contains("Call Anna"));
    assert_eq!(table.text("draft"), r#""""#);
    let thing = table.draggable()[0];
    let board = table.board().board;
    let right = board.find(thing).unwrap().bounds.right;
    let mut columns = board.things.iter().filter(|thing| thing.has_drop);
    let other = columns.find(|column| column.bounds.left > right).unwrap();
    let before = table.text("tasks");
    table.drag_onto(thing, other.id);
    assert_ne!(table.text("tasks"), before);
    table.is_well();
}

#[test]
fn a_dragged_thing_lies_on_top_and_follows_the_pointer() {
    let mut table = Table::new(CARDS, 1);
    let grip = table.corner(table.draggable()[0]);
    table.point(grip, true);
    table.point((grip.0 + 4, grip.1), true);
    assert!(!table.screen.hand.held.as_ref().unwrap().is_moving());
    table.point((grip.0 + 40, grip.1 + 30), true);
    let Placed { id, board, spot } = table.board();
    let moved = table.screen.hand.moved(id, &board, spot.scale);
    let last = moved.last().unwrap();
    assert!(last.is_lifted);
    assert!((last.by.0 * spot.scale - 40.0).abs() < 0.1);
    assert!((last.by.1 * spot.scale - 30.0).abs() < 0.1);
    assert!(table.key(keys::ESCAPE), "Escape lays it back");
    table.point((grip.0 + 400, grip.1), false);
    assert_eq!(table.text("piles"), "[[3,5],[4],[]]");
    assert_eq!(table.text("presses"), "0");
}

#[test]
fn a_restless_press_is_still_a_press() {
    let mut table = Table::new(CARDS, 1);
    let grip = table.corner(table.draggable()[0]);
    table.drag(grip, (grip.0 + 3, grip.1 + 3));
    assert_eq!(table.text("presses"), "1");
    table.drag(grip, (grip.0 + 8, grip.1));
    assert_eq!(table.text("presses"), "2");
    table.wait(1.0);
    table.wait(1.0);
    table.drag(grip, (grip.0 + 60, grip.1));
    assert_eq!(table.text("presses"), "2");
}

#[test]
fn everything_can_be_moved_with_the_keys() {
    let mut table = Table::new(CARDS, 1);
    let card = table.draggable()[1];
    while table.screen.focus != Some(Action::Thing(card)) {
        assert!(table.key(keys::TAB));
    }
    assert!(table.key(keys::ENTER));
    let held = table.screen.hand.held.clone().expect("it is picked up");
    assert_eq!(table.text("last"), r#""""#, "the key belonged to the card");
    let Grip::Keys { places, .. } = &held.grip else {
        panic!("the keys hold it");
    };
    assert_eq!(places.len(), 2, "its own pile is no offer");
    assert!(table.key(keys::TAB) && table.key(keys::ENTER));
    assert_eq!(table.text("piles"), "[[3],[4],[5]]");
    assert_eq!(
        table.screen.focus,
        Some(Action::Thing(card)),
        "it goes along"
    );
    assert!(table.key(keys::ENTER) && table.key(keys::ESCAPE));
    assert!(table.screen.hand.held.is_none());
    assert_eq!(table.text("piles"), "[[3],[4],[5]]");
    assert!(table.key(keys::SPACE));
    assert_eq!(table.text("presses"), "1", "Space presses");
    table.is_well();
}

#[test]
fn keys_belong_to_a_field_first_and_then_to_the_view() {
    let mut table = Table::new(CARDS, 1);
    table.screen.leave();
    table.write("a");
    assert_eq!(table.text("last"), r#""a""#);
    assert!(table.key(keys::LEFT) && table.shows("last left"));
    while !matches!(table.screen.focus, Some(Action::Write(_))) {
        assert!(table.key(keys::TAB));
    }
    table.write("a");
    assert_eq!(table.text("name"), r#""a""#);
    assert!(table.shows("last left"));
    assert!(table.key(keys::ENTER) && table.shows("last enter"));
}

#[test]
fn a_form_works_without_a_board() {
    let mut table = Table::new(BUDGET, 1);
    table.is_well();
    assert!(table.shows("1187.00 €"));
    while !matches!(table.screen.focus, Some(Action::Write(_))) {
        assert!(table.key(keys::TAB));
    }
    table.write("Tea");
    table.press_text("Add bill");
    assert!(table.shows("Tea") && table.shows("1212.00 €"));
    table.press_text("Groups");
    assert!(table.shows("135.00 €") && !table.shows("Tea"));
    table.press_text("Settings");
    table.press_text("Delete all bills");
    table.press_text("Bills");
    assert!(table.shows("No bill has this name."));
    table.is_well();
}

#[test]
fn an_own_element_is_drawn_alone() {
    let mut table = Table::new(SOLITAIRE, 1);
    let mut draw = |name: &str| {
        let mut scene: Scene<()> = Scene::new(&mut table.fonts, Rect::new(0, 0, 300, 300));
        let at = At::new(10, 10, 200);
        let height = table.screen.draw_element(name, &mut scene, at, 77);
        (height, scene.finish().items.len())
    };
    let (height, items) = draw("card");
    assert!(height == Some(77) && items > 3);
    assert_eq!(draw("car"), (None, 0));
}

fn next(seed: &mut u32) -> [u8; 4] {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    seed.to_be_bytes()
}

/// Everything a user can do, in no order.
fn use_wildly(table: &mut Table, seed: &mut u32, turns: usize) {
    for turn in 0..turns {
        let [a, b, c, d] = next(seed);
        let place = (i32::from(b) * 6, i32::from(c) * 3);
        match a % 12 {
            0..=4 => _ = table.screen.point(&mut table.fonts, place, d % 3 > 0),
            5 => table.screen.wheel(i32::from(b) - 128),
            6 => table.write(&String::from(char::from(b))),
            7 => table.wait(f64::from(b) / 100.0),
            8 => table.area.width = place.0,
            9 => table.area.height = place.1,
            _ => _ = table.key(d % 0x54),
        }
        if turn % 3 == 0 {
            table.draw();
        }
    }
}

#[test]
fn any_input_is_survived() {
    let mut seed = 1;
    for example in [TASKS, SOLITAIRE, BUDGET, CARDS] {
        use_wildly(&mut Table::new(example, 1), &mut seed, 300);
    }
}

#[test]
fn damaged_views_are_refused_or_survived() {
    const INSTEAD: [&str; 15] = [
        "", "0", "-1", "1e300", "null", "[]", "\"", "{", "}", "(", ")", "0 / 0", "''", "\n", "ü",
    ];
    let mut seed = 9;
    let mut below = |most: usize| u32::from_be_bytes(next(&mut seed)) as usize / 256 % most;
    let mut opened = 0;
    for turn in 0..160 {
        let example = [CARDS, BUDGET, TASKS, CARDS][turn % 4];
        let letters: Vec<char> = example.chars().collect();
        let from = below(letters.len());
        let to = (from + below(6)).min(letters.len());
        let mut text = String::new();
        text.extend(&letters[..from]);
        text.push_str(INSTEAD[below(INSTEAD.len())]);
        text.extend(&letters[to..]);
        let parts = Parts::read(&text).ok();
        let Some(checked) = parts.and_then(|parts| check(&parts).ok()) else {
            continue;
        };
        opened += 1;
        if turn % 8 == 0 {
            _ = Live::trial(&checked);
        }
        use_wildly(&mut Table::new(&text, 1), &mut (turn as u32), 25);
    }
    assert!(opened > 20, "{opened} are too few");
}

#[test]
fn views_fit_on_the_stack_of_a_cell() {
    let work = || {
        let inside = (0..5).fold(r#"{"text": "{deep(20)}"}"#.to_string(), |inside, _| {
            format!(r#"{{"panel": "P", "content": [{inside}]}}"#)
        });
        let text = format!(
            "=== view\n{{\"title\": \"T\", \"content\": [{inside}]}}\n=== processes\n\
             // Counts.\nfunction deep(n) {{ return n > 0 ? 1 + deep(n - 1) : 0; }}\n"
        );
        let checked = check(&Parts::read(&text).unwrap()).unwrap();
        assert_eq!(Live::trial(&checked), Ok(()));
        assert!(Table::new(&text, 1).shows("20"));
        let mut table = Table::new(SOLITAIRE, 1);
        table.key(keys::SPACE);
        table.is_well();
    };
    let stack = std::thread::Builder::new().stack_size(256 << 10);
    stack.spawn(work).unwrap().join().unwrap();
}

#[test]
fn a_message_that_goes_away_does_not_move_the_board() {
    let mut table = Table::new(MESSAGE, 1);
    table.area = Rect::new(0, 56, 1920, 1024);
    table.draw();
    let pile = |table: &Table| {
        table
            .texts
            .iter()
            .find(|(text, _)| text == "Pile")
            .unwrap()
            .1
    };
    let before = pile(&table);
    for _ in 0..3 {
        table.press((before.x + 200, before.y + 200));
        assert_eq!(pile(&table), before);
    }
}
