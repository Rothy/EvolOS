//! Shows the content of a view with the elements of EvolOS.

use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use evolos_elements::{
    content::{Align, Tone},
    editor::Editor,
    field::{Field, Limits, NumberActions},
    flow::{At, Flow, Stop},
    font::Face,
    icon,
    layout::Size,
    list::Column,
    paint::Rect,
    scene::{self, Button, Look},
    select::{Choice, Menu},
    style::{
        BADGE, BODY, BUTTON, GAP, HEADING, ICON, LEAST_COLUMN, NEAR, PINK, RADIUS, SMALL, TEXT,
    },
};

use crate::{
    AlertLook, ButtonLook, ChoiceLook, Icon, Id, Node, Range, Shown,
    board::{self, Board, Thing},
    hand::Hand,
    screen::Placed,
    tree::{Row, has_board},
};

/// The widest column beside a board.
const BESIDE: i32 = 320;
/// The largest letters beside something else, so that they are all the same.
const BIG: Size = Size(56, 0);

/// What a part of the screen does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Press(Id),
    Write(Id),
    More(Id),
    Less(Id),
    Slide(Id),
    Choose(Id, usize),
    /// Opens and closes the list of a choice.
    Open(Id),
    /// The free places of a board.
    Board(Id),
    Thing(Id),
}

type Scene<'a> = scene::Scene<'a, Action>;

/// What the elements need besides their content.
pub struct Drawing<'a> {
    pub fields: &'a mut BTreeMap<Id, Editor>,
    /// The list that is open.
    pub menu: &'a mut Option<(Id, Menu)>,
    /// A card never lies in another one.
    pub is_in_card: bool,
    pub places: Places,
    /// Something stands beside it.
    pub is_in_row: bool,
    /// The height of the highest card in a row.
    pub card_height: i32,
    /// The space for a board.
    pub most_height: i32,
    pub hand: &'a Hand,
    /// Every board that was drawn, and where.
    pub boards: &'a mut Vec<Placed>,
}

/// Makes the columns of a list stand below each other.
#[derive(Clone, Default)]
pub struct Places {
    /// What buttons and badges take in the widest line.
    reserved: i32,
    /// The width of each, or nothing if the lines are not alike.
    widths: Vec<Option<i32>>,
}

impl Places {
    fn new(scene: &mut Scene, rows: &[Row]) -> Self {
        let mut places = Places::default();
        let mut are_alike = true;
        for nodes in rows.iter().filter_map(|row| line(&row.content)) {
            places.reserved = places.reserved.max(fixed_width(scene, nodes));
            let widths: Vec<_> = nodes.iter().map(|node| own_width(scene, node)).collect();
            if places.widths.is_empty() {
                places.widths = widths;
                continue;
            }
            let mut both = places.widths.iter().zip(&widths);
            are_alike &= places.widths.len() == widths.len()
                && both.all(|(one, other)| one.is_some() == other.is_some());
            for (one, other) in places.widths.iter_mut().zip(widths) {
                *one = (*one).max(other);
            }
        }
        if !are_alike {
            places.widths.clear();
        }
        places
    }

    fn of(&self, row: &Row) -> Self {
        line(&row.content).map_or_else(Places::default, |_| self.clone())
    }
}

impl Drawing<'_> {
    /// Elements below each other. Buttons that follow each other share a line.
    pub fn flow(&mut self, scene: &mut Scene, at: At, nodes: &[Node]) -> i32 {
        let mut flow = Flow::new(at);
        let mut before: Option<&Shown> = None;
        let mut rest = nodes;
        while let Some(node) = rest.first() {
            let buttons: Vec<_> = rest.iter().map_while(button).collect();
            let count = buttons.len().max(1);
            let is_near = matches!(before, Some(Shown::Heading(_)))
                || matches!(node.what, Shown::Note(_))
                || is_mark(&node.what) && before.is_some_and(is_mark);
            let is_new_part = matches!(node.what, Shown::Heading(_)) && !self.is_in_card;
            let draw = |at| {
                if buttons.is_empty() {
                    self.node(scene, at, node)
                } else {
                    scene.buttons(at, &buttons)
                }
            };
            if is_near {
                flow.near(draw);
            } else if is_new_part {
                flow.apart(draw);
            } else {
                flow.add(draw);
            }
            before = Some(&rest[count - 1].what);
            rest = &rest[count..];
        }
        flow.height()
    }

    fn node(&mut self, scene: &mut Scene, at: At, node: &Node) -> i32 {
        let id = node.id;
        match &node.what {
            Shown::Heading(text) => scene.heading(at, 2 + u8::from(self.is_in_card), text),
            Shown::Text(text) => scene.body(at, text),
            Shown::Note(text) => scene.note(at, text),
            Shown::Big(text) => {
                let mut width = at.width;
                if self.is_in_row {
                    let most = scene.fonts.width(BIG.style(Face::Mono), text);
                    width = width.min(most as i32 + 1);
                }
                scene.clock(At { width, ..at }, text, Align::Start)
            }
            Shown::Badge(text) => scene.badge(at, Tone::Plain, text),
            Shown::Alert { text, look } => {
                let tone = match look {
                    AlertLook::Info => Tone::Info,
                    AlertLook::Good => Tone::Success,
                    AlertLook::Warning => Tone::Warning,
                    AlertLook::Error => Tone::Danger,
                };
                scene.alert(at, tone, "", text)
            }
            Shown::Facts(facts) => {
                let facts = facts.iter();
                let facts: Vec<_> = facts.map(|(name, value)| (&**name, &**value)).collect();
                scene.facts(at, &facts)
            }
            Shown::Progress(part) => scene.progress(at, "", (*part).into()),
            Shown::Divider => scene.divider(at),
            Shown::Input { label, lines, .. } => {
                let Some(editor) = self.fields.get_mut(&id) else {
                    return 0;
                };
                let action = Some(Action::Write(id));
                scene.long_field(at, &named(label), (*lines).into(), editor, action)
            }
            Shown::Number { label, range, .. } => {
                let Some(editor) = self.fields.get_mut(&id) else {
                    return 0;
                };
                let actions = NumberActions {
                    less: Action::Less(id),
                    write: Action::Write(id),
                    more: Action::More(id),
                };
                scene.number(at, &named(label), editor, limits(range), Some(actions))
            }
            Shown::Counter {
                label,
                text,
                value,
                range,
            } => {
                let less = range.min.is_none_or(|min| *value > min);
                let more = range.max.is_none_or(|max| *value < max);
                let less = less.then_some(Action::Less(id));
                let more = more.then_some(Action::More(id));
                scene.counter(at, label, text, less, more)
            }
            Shown::Slider {
                label,
                text,
                value,
                range,
            } => {
                let action = Some(Action::Slide(id));
                scene.slider(at, label, *value, limits(range), text, action)
            }
            Shown::Checkbox { label, is_on } => {
                scene.checkbox(at, label, *is_on, Some(Action::Press(id)))
            }
            Shown::Switch { label, is_on } => {
                scene.switch(at, label, *is_on, Some(Action::Press(id)))
            }
            Shown::Choice {
                label,
                options,
                chosen,
                look,
            } => {
                let options = choices(id, options);
                match look {
                    ChoiceLook::Buttons => scene.segments(at, label, &options, *chosen),
                    ChoiceLook::Radio => scene.radio(at, label, &options, *chosen),
                    ChoiceLook::Menu => {
                        let menu = self.menu.as_mut().filter(|(open, _)| *open == id);
                        let menu = menu.map(|(_, menu)| menu);
                        let open = Some(Action::Open(id));
                        scene.select(at, label, &options, *chosen, open, menu)
                    }
                }
            }
            Shown::Button { .. } => scene.buttons(at, button(node).as_slice()),
            Shown::List { rows, empty, .. } if rows.is_empty() => scene.note(at, empty),
            Shown::List { across, rows, .. } => self.list(scene, at, (*across).into(), rows),
            Shown::Table { rows, empty, .. } if rows.is_empty() && !empty.is_empty() => {
                scene.note(at, empty)
            }
            Shown::Table { titles, rows, .. } => {
                let columns: Vec<_> = titles
                    .iter()
                    .enumerate()
                    .map(|(index, title)| Column {
                        title,
                        align: align(rows, index),
                        weight: 1,
                    })
                    .collect();
                scene.table(at, &columns, rows)
            }
            Shown::Chart { bars, empty } if bars.is_empty() => scene.note(at, empty),
            Shown::Chart { bars, .. } => {
                let bars: Vec<_> = bars.iter().map(|bar| (&*bar.label, bar.amount)).collect();
                scene.chart(at, &bars, "")
            }
            Shown::Row(content) => self.row(scene, at, content),
            Shown::Column(content) => self.flow(scene, at, content),
            Shown::Card { title, content } if self.is_in_card => {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.heading(at, 3, title));
                flow.near(|at| self.flow(scene, at, content));
                flow.height()
            }
            Shown::Card { title, content } => {
                self.is_in_card = true;
                let least = core::mem::take(&mut self.card_height);
                let height = scene.card(at, title, |scene, inner| {
                    let above = inner.y - at.y;
                    let below = inner.x - at.x;
                    let height = self.flow(scene, inner, content);
                    height.max(least - above - below)
                });
                self.is_in_card = false;
                height
            }
            Shown::Section {
                title,
                is_open,
                content,
            } => scene.section(at, title, *is_open, Some(Action::Press(id)), |scene, at| {
                self.flow(scene, at, content)
            }),
            Shown::Tabs {
                titles,
                chosen,
                content,
            } => {
                let mut flow = Flow::new(at);
                flow.add(|at| scene.tabs(at, &choices(id, titles), *chosen));
                flow.add(|at| self.flow(scene, at, content));
                flow.height()
            }
            Shown::Board(board) => self.board(scene, at, id, board),
        }
    }

    fn board(&mut self, scene: &mut Scene, at: At, id: Id, board: &Rc<Board>) -> i32 {
        let spot = board::spot(board, at, self.most_height);
        if !scene.clip.is_empty() {
            let moved = self.hand.moved(id, board, spot.scale);
            board::draw(scene, board, spot, &moved);
            if board.hears_pointer || board.things.iter().any(Thing::is_usable) {
                scene.hit(spot.rect, Action::Board(id));
            }
            for thing in board.things.iter().filter(|thing| thing.is_usable()) {
                scene.stops.push(Stop {
                    action: Action::Thing(thing.id),
                    area: spot.area(thing.bounds, (0.0, 0.0)),
                    clip: scene.clip,
                });
            }
            self.marks(scene, id, board, spot);
            self.boards.retain(|placed| placed.id != id);
            self.boards.push(Placed {
                id,
                board: Rc::clone(board),
                spot,
            });
        }
        spot.rect.height
    }

    /// Shows what the keys mean on a board.
    fn marks(&self, scene: &mut Scene, id: Id, board: &Board, spot: board::Spot) {
        let held = self.hand.held.as_ref().filter(|held| held.board == id);
        let (thing, color, width) = match (held, scene.focus) {
            (Some(held), _) => match held.place() {
                Some(place) => (place, PINK, 3),
                None => return,
            },
            (None, Some(Action::Thing(id))) => (id, TEXT, 2),
            _ => return,
        };
        if let Some(thing) = board.find(thing) {
            let area = spot.area(thing.bounds, (0.0, 0.0)).grown(3);
            scene.outline(area, RADIUS, color, width);
        }
    }

    /// Buttons and badges keep their width, everything else shares what is left.
    /// Without enough width, the elements go below each other.
    fn row(&mut self, scene: &mut Scene, at: At, nodes: &[Node]) -> i32 {
        let places = core::mem::take(&mut self.places);
        let widths = if places.widths.len() == nodes.len() {
            places.widths
        } else {
            nodes.iter().map(|node| own_width(scene, node)).collect()
        };
        let wide = widths.iter().filter(|width| width.is_none()).count() as i32;
        let boards = nodes.iter().filter(|node| has_board(node)).count() as i32;
        let fixed = GAP * (nodes.len() as i32 - 1) + widths.iter().flatten().sum::<i32>();
        let reserved = places.reserved.max(fixed);
        let left = at.width - reserved;
        let is_narrow = left < wide * LEAST_COLUMN;
        if nodes.iter().all(is_button) || is_narrow && fixed == GAP * (nodes.len() as i32 - 1) {
            return self.flow(scene, at, nodes);
        }
        if is_narrow {
            return self.lines(scene, at, nodes, &widths);
        }
        let is_labelled = nodes.iter().any(has_label);
        let has_control = nodes.iter().any(|node| first_line(node) == Some(BUTTON));
        let last_wide = widths.iter().rposition(Option::is_none);
        // A board needs the space more than a text beside it.
        let beside = (left / wide.max(1)).min(BESIDE);
        let was_in_row = self.is_in_row;
        self.is_in_row |= wide > 1;
        let cards = nodes.iter().filter(|node| self.is_card(node)).count() as i32;
        let card_height = if cards == wide {
            self.tallest(scene, left / wide.max(1), nodes)
        } else {
            0
        };
        let (mut x, mut height) = (at.x, 0);
        for (index, (node, width)) in nodes.iter().zip(widths).enumerate() {
            let rest = if Some(index) == last_wide {
                reserved - fixed
            } else {
                0
            };
            let width = width.unwrap_or_else(|| match boards {
                0 => left / wide + rest,
                _ if has_board(node) => (left - (wide - boards) * beside) / boards,
                _ => beside,
            });
            // Texts stand on the same line as the controls beside them.
            let down = match first_line(node) {
                Some(line) if has_control && !has_label(node) => {
                    (BUTTON - line) / 2 + i32::from(is_labelled) * (SMALL.1 + NEAR)
                }
                _ => 0,
            };
            let at = At::new(x, at.y + down, width);
            self.card_height = card_height;
            height = height.max(down + self.node(scene, at, node));
            x += width + GAP;
        }
        self.card_height = 0;
        self.is_in_row = was_in_row;
        height
    }

    /// The height of the highest card, if there are several.
    fn tallest<'a>(
        &mut self,
        scene: &mut Scene,
        width: i32,
        nodes: impl IntoIterator<Item = &'a Node>,
    ) -> i32 {
        let nodes = nodes.into_iter().filter(|node| self.is_card(node));
        let cards: Vec<_> = nodes.collect();
        if cards.len() < 2 || scene.clip.is_empty() {
            return 0;
        }
        let at = At::new(0, 0, width);
        let heights = cards.into_iter();
        let heights = heights.map(|card| scene.measure(|scene| self.node(scene, at, card)));
        heights.max().unwrap_or(0)
    }

    fn is_card(&self, node: &Node) -> bool {
        !self.is_in_card && matches!(node.what, Shown::Card { .. })
    }

    /// The elements of a row that is too narrow, as many in a line as fit.
    fn lines(&mut self, scene: &mut Scene, at: At, nodes: &[Node], widths: &[Option<i32>]) -> i32 {
        let mut flow = Flow::new(at);
        let mut begin = 0;
        while begin < nodes.len() {
            let mut left = at.width + GAP;
            let fitting = widths[begin..].iter().take_while(|width| {
                left -= width.unwrap_or(LEAST_COLUMN) + GAP;
                left >= 0
            });
            let end = begin + fitting.count().max(1);
            let line = &nodes[begin..end];
            let is_near = begin > 0 && line.iter().all(is_small);
            let draw = |at| match line {
                [node] => self.node(scene, at, node),
                _ => self.row(scene, at, line),
            };
            if is_near {
                flow.near(draw);
            } else {
                flow.add(draw);
            }
            begin = end;
        }
        flow.height()
    }

    fn list(&mut self, scene: &mut Scene, at: At, across: i32, rows: &[Row]) -> i32 {
        /// A button with an icon fits into it.
        const LEAST: i32 = BUTTON + NEAR;
        let mut flow = Flow::new(at);
        let places = Places::new(scene, rows);
        if across <= 1 {
            for (index, row) in rows.iter().enumerate() {
                if index > 0 {
                    flow.near(|at| scene.divider(at));
                }
                self.places = places.of(row);
                flow.near(|at| self.flow(scene, at, &row.content));
            }
            return flow.height();
        }
        let grow = rows.iter().filter_map(|row| line(&row.content));
        let grow = grow.map(|nodes| {
            let nodes = nodes.iter();
            nodes
                .filter(|node| own_width(scene, node).is_none())
                .count()
        });
        let needed = grow.max().map(|grow| {
            let widths = places.widths.iter().flatten().sum::<i32>();
            let gaps = GAP * (places.widths.len() as i32 - 1);
            places.reserved.max(gaps + widths) + grow as i32 * LEAST_COLUMN
        });
        let across = match needed.filter(|&needed| needed <= at.width) {
            Some(needed) => across.min((at.width + GAP) / (needed + GAP)),
            None => across,
        };
        let is_wide = at.width / across - GAP >= LEAST_COLUMN;
        let gap = if is_wide { GAP } else { NEAR };
        let across = across.min((at.width + gap) / (LEAST + gap)).max(1);
        let width = (at.width - gap * (across - 1)) / across;
        for line in rows.chunks(across as usize) {
            let draw = |at: At| {
                let mut height = 0;
                let alone = line.iter().filter_map(|row| match row.content.as_slice() {
                    [node] => Some(node),
                    _ => None,
                });
                let card_height = self.tallest(scene, width, alone);
                for (column, row) in (0..).zip(line) {
                    self.card_height = card_height;
                    self.places = places.of(row);
                    let at = At::new(at.x + column * (width + gap), at.y, width);
                    height = height.max(self.place(scene, at, &row.content));
                }
                self.card_height = 0;
                height
            };
            if is_wide {
                flow.add(draw);
            } else {
                flow.near(draw);
            }
        }
        flow.height()
    }

    /// One place of a list with more than one across. A button alone fills it.
    fn place(&mut self, scene: &mut Scene, at: At, content: &[Node]) -> i32 {
        let [node] = content else {
            return self.flow(scene, at, content);
        };
        let Some(button) = button(node) else {
            return self.flow(scene, at, content);
        };
        scene.shortened_button(Rect::new(at.x, at.y, at.width, BUTTON), &button);
        BUTTON
    }
}

/// The elements of a row that is alone in its place.
fn line(content: &[Node]) -> Option<&[Node]> {
    match content {
        [
            Node {
                what: Shown::Row(nodes),
                ..
            },
        ] => Some(nodes),
        _ => None,
    }
}

/// The gaps of a row, and the elements that do not grow.
fn fixed_width(scene: &mut Scene, nodes: &[Node]) -> i32 {
    let gaps = GAP * (nodes.len() as i32 - 1);
    let widths = nodes.iter().filter_map(|node| own_width(scene, node));
    gaps + widths.sum::<i32>()
}

fn named(label: &str) -> Field<'_> {
    Field {
        label,
        ..Field::default()
    }
}

pub fn limits(range: &Range) -> Limits {
    Limits {
        least: range.min.unwrap_or(f64::NEG_INFINITY),
        most: range.max.unwrap_or(f64::INFINITY),
        step: range.step,
    }
}

pub fn choices(id: Id, labels: &[String]) -> Vec<Choice<'_, Action>> {
    let labels = labels.iter().enumerate();
    labels
        .map(|(index, label)| Choice::new(label, Some(Action::Choose(id, index))))
        .collect()
}

fn is_mark(what: &Shown) -> bool {
    matches!(what, Shown::Checkbox { .. } | Shown::Switch { .. })
}

fn is_small(node: &Node) -> bool {
    matches!(node.what, Shown::Badge(_) | Shown::Note(_))
}

fn is_button(node: &Node) -> bool {
    matches!(node.what, Shown::Button { .. })
}

fn button(node: &Node) -> Option<Button<'_, Action>> {
    let Shown::Button { label, look, icon } = &node.what else {
        return None;
    };
    let look = match look {
        ButtonLook::Normal => Look::Outlined,
        ButtonLook::Main => Look::Strong,
        ButtonLook::Danger => Look::Danger,
    };
    let button = Button::new(Some(Action::Press(node.id)), label, look);
    let icon = match icon {
        None => return Some(button),
        Some(Icon::Plus) => icon::Icon::Plus,
        Some(Icon::Minus) => icon::Icon::Minus,
        Some(Icon::Check) => icon::Icon::Check,
        Some(Icon::Trash) => icon::Icon::Trash,
        Some(Icon::Close) => icon::Icon::Close,
        Some(Icon::Up) => icon::Icon::Up,
        Some(Icon::Down) => icon::Icon::Down,
        Some(Icon::Left) => icon::Icon::Left,
        Some(Icon::Right) => icon::Icon::Right,
        Some(Icon::Search) => icon::Icon::Search,
        Some(Icon::Clock) => icon::Icon::Clock,
        Some(Icon::Edit) => icon::Icon::Edit,
    };
    Some(button.icon(icon))
}

/// The width of an element that does not grow with its place.
fn own_width(scene: &mut Scene, node: &Node) -> Option<i32> {
    match &node.what {
        Shown::Button { label, icon, .. } => Some(match (icon, label.as_str()) {
            (Some(_), "") => BUTTON,
            (Some(_), label) => scene.button_width(label) + ICON + NEAR,
            (None, label) => scene.button_width(label),
        }),
        Shown::Badge(text) => {
            let width = scene.fonts.width(SMALL.style(Face::Regular), text);
            Some((width as i32 + BADGE).min(2 * LEAST_COLUMN))
        }
        Shown::Board(board) if board.is_element => Some(board.size.0 as i32),
        _ => None,
    }
}

fn has_label(node: &Node) -> bool {
    match &node.what {
        Shown::Input { label, .. }
        | Shown::Number { label, .. }
        | Shown::Slider { label, .. }
        | Shown::Choice { label, .. } => !label.trim().is_empty(),
        _ => false,
    }
}

/// The height of the first line of an element that has one.
fn first_line(node: &Node) -> Option<i32> {
    match node.what {
        Shown::Button { .. }
        | Shown::Input { .. }
        | Shown::Number { .. }
        | Shown::Counter { .. }
        | Shown::Slider { .. }
        | Shown::Checkbox { .. }
        | Shown::Switch { .. }
        | Shown::Choice { .. } => Some(BUTTON),
        Shown::Heading(_) => Some(HEADING.1),
        Shown::Text(_) => Some(BODY.1),
        Shown::Note(_) => Some(SMALL.1),
        Shown::Badge(_) => Some(BADGE),
        _ => None,
    }
}

/// Whether it is a number, also one with a unit or a currency.
fn is_amount(cell: &str) -> bool {
    /// "km/h" and a space.
    const LONGEST: usize = 5;
    let number = cell.trim_start_matches(|letter: char| "-+€$£ ".contains(letter));
    let unit = number.trim_start_matches(|letter: char| letter.is_ascii_digit() || letter == '.');
    let number = &number[..number.len() - unit.len()];
    number.parse::<f64>().is_ok()
        && unit.chars().count() <= LONGEST
        && !unit.contains(|letter: char| letter.is_ascii_digit())
}

/// Numbers stand at the right, below each other.
fn align(rows: &[Vec<String>], column: usize) -> Align {
    let mut cells = rows.iter().filter_map(|row| row.get(column));
    if cells.all(|cell| cell.is_empty() || cell == "-" || is_amount(cell)) {
        Align::End
    } else {
        Align::Start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_have_units() {
        for amount in ["12", "-3.5", "1187.00 €", "$5", "84 %", "3 km/h"] {
            assert!(is_amount(amount), "{amount}");
        }
        for other in ["Rent", "24.12.2026", "10:30", "2 rooms", "€", "3 of 4"] {
            assert!(!is_amount(other), "{other}");
        }
    }
}
