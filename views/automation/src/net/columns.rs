//! Places one selected node with its neighbors: what starts it on the left, what
//! follows on the right. The same net always gives the same picture.

use alloc::vec::Vec;
use evolos_elements::{
    paint::Rect,
    style::{BESIDE, MARGIN, ROW_WITH_DETAIL, SMALL},
};

use super::model::Net;

/// With less width, the words between the columns have no room.
pub(super) const LEAST: i32 = 940;
const WIDEST: i32 = 320;
const MIDDLE: i32 = 164;
/// An action above the line and an addition below it.
const WORDS: i32 = 2 * SMALL.1 + 6;
const BETWEEN: i32 = 14;
/// From the last word to the end of a gap, where the lines come together.
const FAN: i32 = 44;

/// Whether what follows leads back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Loop {
    /// It is the selected node itself.
    Itself,
    /// It also starts the selected node.
    Back,
}

/// A neighbor with all connections between it and the selected node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Neighbor {
    pub node: u32,
    pub links: Vec<u32>,
    pub leads_back: Option<Loop>,
}

pub(super) struct Placed {
    pub neighbor: Neighbor,
    pub area: Rect,
    /// One for each connection.
    pub words: Vec<Rect>,
}

pub(super) struct Columns {
    pub left: Vec<Placed>,
    pub middle: Rect,
    pub right: Vec<Placed>,
    pub height: i32,
    /// Where the outer columns begin, also without any node.
    pub edges: (i32, i32),
}

/// Where the picture begins, how wide it is, and which part of it can be seen.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub shown: Rect,
}

/// The neighbors in their order, one step to each side. The list uses it too.
pub(super) fn neighbors(net: &Net, selected: u32) -> [Vec<Neighbor>; 2] {
    let links = net.links();
    let to = net.links_to(selected).iter();
    // What leads to itself is on the right only.
    let to = to.map(|&link| (links[link as usize].from, link));
    let left = sorted(net, to.filter(|(from, _)| *from != selected).collect());
    let from = net.links_from(selected).iter();
    let from = from.map(|&link| (links[link as usize].to, link));
    let mut right = sorted(net, from.collect());
    for one in &mut right {
        one.leads_back = if one.node == selected {
            Some(Loop::Itself)
        } else {
            let is_left = left.iter().any(|left| left.node == one.node);
            is_left.then_some(Loop::Back)
        };
    }
    [left, right]
}

fn sorted(net: &Net, mut ends: Vec<(u32, u32)>) -> Vec<Neighbor> {
    ends.sort_by(|one, two| net.compare(one.0, two.0).then(one.1.cmp(&two.1)));
    let mut all: Vec<Neighbor> = Vec::new();
    for (node, link) in ends {
        match all.last_mut() {
            Some(last) if last.node == node => last.links.push(link),
            _ => all.push(Neighbor {
                node,
                links: Vec::from([link]),
                leads_back: None,
            }),
        }
    }
    all
}

pub(super) fn arrange(net: &Net, selected: u32, frame: Frame) -> Columns {
    let gap = (frame.width * 2 / 11).clamp(140, 230);
    let width = ((frame.width - 2 * gap) / 3).clamp(1, WIDEST);
    let x = frame.x + (frame.width - 3 * width - 2 * gap) / 2;
    let [left, right] = neighbors(net, selected);
    let tall = height(&left).max(height(&right)).max(MIDDLE);
    // What fits stands in the middle of what can be seen.
    let all = tall.max(frame.shown.height - 2 * MARGIN);
    let column = |side: Vec<Neighbor>, x: i32, words: i32| {
        let mut y = frame.y + (all - height(&side)) / 2;
        let mut placed = Vec::new();
        for neighbor in side {
            let area = Rect::new(x, y, width, height_of(&neighbor));
            y += area.height + BETWEEN;
            let lines = neighbor.links.len() as i32;
            let above = (area.height - lines * WORDS) / 2;
            let words = (0..lines)
                .map(|line| {
                    let y = area.y + above + line * WORDS;
                    Rect::new(words, y, gap - FAN - BESIDE, WORDS)
                })
                .collect();
            placed.push(Placed {
                neighbor,
                area,
                words,
            });
        }
        placed
    };
    // The selected one stays in sight while its neighbors are scrolled.
    let middle = frame.shown.y + (frame.shown.height - MIDDLE) / 2;
    let middle = middle.clamp(frame.y, frame.y + all - MIDDLE);
    Columns {
        left: column(left, x, x + width + BESIDE),
        middle: Rect::new(x + width + gap, middle, width, MIDDLE),
        right: column(right, x + 2 * (width + gap), x + 2 * width + gap + FAN),
        height: all,
        edges: (x, x + 2 * (width + gap)),
    }
}

fn height(side: &[Neighbor]) -> i32 {
    let gaps = BETWEEN * (side.len() as i32 - 1).max(0);
    side.iter().map(height_of).sum::<i32>() + gaps
}

fn height_of(one: &Neighbor) -> i32 {
    ROW_WITH_DETAIL.max(one.links.len() as i32 * WORDS + BESIDE)
}
