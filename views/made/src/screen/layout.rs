//! How wide the column of elements is, and how high its boards.

use alloc::{rc::Rc, vec::Vec};
use evolos_elements::{flow::At, font::Fonts, paint::Rect, scene::Scene, style::MARGIN};

use super::{Screen, drawing};
use crate::{Node, Shown, tree::has_board};

/// The widest useful column of elements.
const COLUMN: i32 = 760;
/// Below that, nobody recognizes anything on a board.
const LEAST_BOARD: i32 = 240;
/// The elements above and below a board change their height with its width.
const ROUNDS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub column: i32,
    pub most_height: i32,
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
            };
        }
        if let Some(((of, place), layout)) = &self.layout.0
            && Rc::ptr_eq(of, nodes)
            && *place == area
        {
            return *layout;
        }
        let layout = self.new_layout(fonts, area, nodes, is_wide);
        self.layout = Last(Some(((Rc::clone(nodes), area), layout)));
        layout
    }

    fn new_layout(
        &mut self,
        fonts: &mut Fonts,
        area: Rect,
        nodes: &[Node],
        is_wide: bool,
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
        layout
    }

    fn height(&mut self, fonts: &mut Fonts, nodes: &[Node], layout: Layout) -> i32 {
        let mut scene = Scene::new(fonts, Rect::default());
        let mut boards = Vec::new();
        drawing!(self, layout, boards).flow(&mut scene, At::new(0, 0, layout.column), nodes)
    }
}

/// The width of a board for each step of its height.
fn shape(node: &Node) -> Option<f32> {
    match &node.what {
        Shown::Board(board) if !board.is_element => Some(board.size.0 / board.size.1),
        _ => None,
    }
}
