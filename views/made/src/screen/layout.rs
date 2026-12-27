//! How wide the column of elements is, and how high its boards.

use alloc::{rc::Rc, vec::Vec};
use evolos_elements::{
    flow::At,
    font::Fonts,
    paint::Rect,
    scene::Scene,
    style::{APART, GAP, MARGIN},
};

use super::{Screen, drawing};
use crate::{
    Node, Shown,
    draw::{Action, Drawing},
    tree::has_board,
};

/// The widest useful column of elements.
const COLUMN: i32 = 760;
/// Below that, nobody recognizes anything on a board.
const LEAST_BOARD: i32 = 240;
/// The elements above and below a board change their height with its width.
const ROUNDS: usize = 6;
/// The column of elements beside a board.
const SIDE: i32 = 320;
/// How much larger a board has to be to change the order of the elements.
const LARGER: f32 = 1.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub column: i32,
    pub most_height: i32,
    /// The board that has all other elements at its left.
    pub beside: Option<usize>,
}

/// What a layout was made for.
type For = (Rc<Vec<Node>>, Rect);

#[derive(Debug, Default)]
pub struct Last(Option<(For, Layout)>);

impl Screen {
    /// A board gets all the space that the other elements leave.
    pub(super) fn layout(
        &mut self,
        fonts: &mut Fonts,
        area: Rect,
        nodes: &Rc<Vec<Node>>,
    ) -> Layout {
        let is_wide = self.source.live().is_some_and(|live| live.is_wide());
        if !nodes.iter().any(has_board) {
            let column = if is_wide { area.width } else { COLUMN };
            return Layout {
                column,
                most_height: area.height,
                beside: None,
            };
        }
        if let Some(((of, place), layout)) = &self.layout.0
            && Rc::ptr_eq(of, nodes)
            && *place == area
        {
            return *layout;
        }
        let last = self.layout.0.as_ref();
        let was_beside =
            last.is_some_and(|((_, place), last)| *place == area && last.beside.is_some());
        let layout = self.new_layout(fonts, area, nodes, (is_wide, was_beside));
        self.layout = Last(Some(((Rc::clone(nodes), area), layout)));
        layout
    }

    fn new_layout(
        &mut self,
        fonts: &mut Fonts,
        area: Rect,
        nodes: &[Node],
        (is_wide, was_beside): (bool, bool),
    ) -> Layout {
        let full = (area.width - 2 * MARGIN).max(1);
        let room = area.height - 2 * MARGIN;
        let shapes: Vec<f32> = nodes.iter().filter_map(shape).collect();
        let is_alone =
            !is_wide && shapes.len() == nodes.iter().filter(|node| has_board(node)).count();
        let column = |height: i32| {
            let widths = shapes.iter().map(|shape| (shape * height as f32) as i32);
            match widths.max().filter(|_| is_alone) {
                Some(width) => width.clamp(COLUMN.min(full), full),
                None => full,
            }
        };
        let at = |height: i32| Layout {
            column: column(height),
            most_height: height,
            beside: None,
        };
        let mut layout = at(room.max(LEAST_BOARD));
        let mut height = self.height(fonts, nodes, layout);
        for _ in 0..ROUNDS {
            let next = layout.most_height - (height - room);
            let next = at(next.clamp(LEAST_BOARD, room.max(LEAST_BOARD)));
            if height <= room || next == layout {
                break;
            }
            let less = self.height(fonts, nodes, next);
            // Something else is higher, so a small board would not help.
            if less >= height {
                break;
            }
            (layout, height) = (next, less);
        }
        let above = |shape: f32| (layout.most_height as f32).min(layout.column as f32 / shape);
        let beside = self.beside(fonts, nodes, (full, room));
        match (shapes.as_slice(), beside) {
            // A message that goes away must not move the board under the mouse.
            (&[shape], Some(beside))
                if was_beside
                    || height > room
                    || beside.most_height as f32 > LARGER * above(shape) =>
            {
                beside
            }
            _ => layout,
        }
    }

    /// The layout with the only board at the right, if everything fits.
    fn beside(
        &mut self,
        fonts: &mut Fonts,
        nodes: &[Node],
        (full, room): (i32, i32),
    ) -> Option<Layout> {
        let place = nodes.iter().position(has_board)?;
        let shape = shape(&nodes[place])?;
        let width = full - SIDE - APART;
        let height = room.min((width as f32 / shape) as i32);
        if nodes.len() == 1 || width < LEAST_BOARD || height < LEAST_BOARD {
            return None;
        }
        let layout = Layout {
            column: SIDE + APART + (height as f32 * shape) as i32,
            most_height: height,
            beside: Some(place),
        };
        (self.height(fonts, nodes, layout) <= room).then_some(layout)
    }

    fn height(&mut self, fonts: &mut Fonts, nodes: &[Node], layout: Layout) -> i32 {
        let mut scene = Scene::new(fonts, Rect::default());
        let mut boards = Vec::new();
        let at = At::new(0, 0, layout.column);
        drawing!(self, layout, boards).all(&mut scene, at, nodes, layout)
    }
}

impl Drawing<'_> {
    pub fn all(
        &mut self,
        scene: &mut Scene<Action>,
        at: At,
        nodes: &[Node],
        layout: Layout,
    ) -> i32 {
        let Some(place) = layout.beside else {
            return self.flow(scene, at, nodes);
        };
        let side = At { width: SIDE, ..at };
        let (before, after) = (&nodes[..place], &nodes[place + 1..]);
        let mut height = self.flow(scene, side, before);
        let board = At {
            x: at.x + SIDE + APART,
            width: at.width - SIDE - APART,
            ..at
        };
        let board = self.flow(scene, board, &nodes[place..=place]);
        if !after.is_empty() {
            if height > 0 {
                height += GAP;
            }
            let side = At {
                y: at.y + height,
                ..side
            };
            height += self.flow(scene, side, after);
        }
        height.max(board)
    }
}

/// The width of a board for each step of its height.
fn shape(node: &Node) -> Option<f32> {
    match &node.what {
        Shown::Board(board) if !board.is_element => Some(board.size.0 / board.size.1),
        _ => None,
    }
}
