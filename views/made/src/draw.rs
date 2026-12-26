//! Shows the content of a view with the elements of EvolOS.

use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};
use evolos_elements::{
    content::{Align, Tone},
    editor::Editor,
    field::{Field, Limits, NumberActions},
    flow::{At, Flow, Stop},
    font::Face,
    icon,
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
    /// What buttons and marks take in the widest line of a list, so that its
    /// columns stand below each other.
    pub reserved: i32,
    /// The space for a board.
    pub most_height: i32,
    pub hand: &'a Hand,
    /// Every board that was drawn, and where.
    pub boards: &'a mut Vec<Placed>,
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
            Shown::Big(text) => scene.clock(at, text, Align::Start),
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
                let height = scene.card(at, title, |scene, at| self.flow(scene, at, content));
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

    /// Buttons keep their width, everything else shares what is left. Without
    /// enough width, the elements go below each other.
    fn row(&mut self, scene: &mut Scene, at: At, nodes: &[Node]) -> i32 {
        let widths: Vec<_> = nodes.iter().map(|node| own_width(scene, node)).collect();
        let wide = widths.iter().filter(|width| width.is_none()).count() as i32;
        let boards = nodes.iter().filter(|node| has_board(node)).count() as i32;
        let fixed = fixed_width(scene, nodes);
        let reserved = core::mem::take(&mut self.reserved).max(fixed);
        let left = at.width - reserved;
        if left < wide * LEAST_COLUMN || nodes.iter().all(is_button) {
            return self.flow(scene, at, nodes);
        }
        let is_labelled = nodes.iter().any(has_label);
        let has_control = nodes.iter().any(|node| first_line(node) == Some(BUTTON));
        let last_wide = widths.iter().rposition(Option::is_none);
        // A board needs the space more than a text beside it.
        let beside = (left / wide.max(1)).min(BESIDE);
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
            height = height.max(down + self.node(scene, at, node));
            x += width + GAP;
        }
        height
    }

    fn list(&mut self, scene: &mut Scene, at: At, across: i32, rows: &[Row]) -> i32 {
        /// A button with an icon fits into it.
        const LEAST: i32 = BUTTON + NEAR;
        let mut flow = Flow::new(at);
        if across <= 1 {
            let lines = rows.iter().filter_map(|row| line(&row.content));
            let reserved = lines.map(|nodes| fixed_width(scene, nodes)).max();
            for (index, row) in rows.iter().enumerate() {
                if index > 0 {
                    flow.near(|at| scene.divider(at));
                }
                self.reserved = line(&row.content).and(reserved).unwrap_or(0);
                flow.near(|at| self.flow(scene, at, &row.content));
            }
            return flow.height();
        }
        let is_wide = at.width / across - GAP >= LEAST_COLUMN;
        let gap = if is_wide { GAP } else { NEAR };
        let across = across.min((at.width + gap) / (LEAST + gap)).max(1);
        let width = (at.width - gap * (across - 1)) / across;
        for line in rows.chunks(across as usize) {
            let draw = |at: At| {
                let mut height = 0;
                for (column, row) in (0..).zip(line) {
                    let at = At::new(at.x + column * (width + gap), at.y, width);
                    height = height.max(self.place(scene, at, &row.content));
                }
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

/// Numbers stand at the right, below each other.
fn align(rows: &[Vec<String>], column: usize) -> Align {
    let mut cells = rows.iter().filter_map(|row| row.get(column));
    if cells.all(|cell| cell.is_empty() || cell == "-" || cell.parse::<f64>().is_ok()) {
        Align::End
    } else {
        Align::Start
    }
}
