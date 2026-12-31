//! Pictures made of a few lines, for any size.

use core::f32::consts::PI;
use libm::{atan2f, cosf, fabsf, hypotf, sinf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Gear,
    Power,
    Close,
    Plus,
    Minus,
    Check,
    Trash,
    Up,
    Down,
    Left,
    Right,
    Search,
    Info,
    Warning,
    Clock,
    Globe,
    Disk,
    Keyboard,
    Chip,
    Network,
    Edit,
    Folder,
    Tag,
    Chat,
    /// Turned on.
    Switch,
    /// The corners of a full screen.
    Corners,
    Cookie,
    Play,
    Pause,
    Wifi,
    /// Two arrows in a circle.
    Renew,
}

/// Every icon is described in a square of this size.
pub(crate) const GRID: f32 = 20.0;

/// Half the width of a usual line, half of a wide one, and radius of a dot.
const THIN: f32 = 1.0;
const WIDE: f32 = 1.6;
const DOT: f32 = 1.3;

/// Angles go clockwise and start at the right.
#[derive(Clone, Copy)]
enum Stroke {
    Line([f32; 4]),
    WideLine([f32; 4]),
    /// Center and radius.
    Ring([f32; 3]),
    WideRing([f32; 3]),
    Arc([f32; 3], f32, f32),
    Dot(f32, f32),
}

use Stroke::{Arc, Dot, Line, Ring, WideLine, WideRing};

impl Icon {
    pub const ALL: [Icon; 31] = [
        Icon::Gear,
        Icon::Power,
        Icon::Close,
        Icon::Plus,
        Icon::Minus,
        Icon::Check,
        Icon::Trash,
        Icon::Up,
        Icon::Down,
        Icon::Left,
        Icon::Right,
        Icon::Search,
        Icon::Info,
        Icon::Warning,
        Icon::Clock,
        Icon::Globe,
        Icon::Disk,
        Icon::Keyboard,
        Icon::Chip,
        Icon::Network,
        Icon::Edit,
        Icon::Folder,
        Icon::Tag,
        Icon::Chat,
        Icon::Switch,
        Icon::Corners,
        Icon::Cookie,
        Icon::Play,
        Icon::Pause,
        Icon::Wifi,
        Icon::Renew,
    ];

    fn strokes(self) -> &'static [Stroke] {
        match self {
            Icon::Gear => &[
                WideRing([10.0, 10.0, 4.9]),
                WideLine([10.0, 2.6, 10.0, 4.5]),
                WideLine([10.0, 15.5, 10.0, 17.4]),
                WideLine([2.6, 10.0, 4.5, 10.0]),
                WideLine([15.5, 10.0, 17.4, 10.0]),
                WideLine([4.8, 4.8, 6.1, 6.1]),
                WideLine([13.9, 13.9, 15.2, 15.2]),
                WideLine([15.2, 4.8, 13.9, 6.1]),
                WideLine([6.1, 13.9, 4.8, 15.2]),
            ],
            Icon::Power => &[
                Arc([10.0, 11.0, 7.0], -0.9, 4.04),
                Line([10.0, 2.0, 10.0, 10.0]),
            ],
            Icon::Close => &[Line([5.0, 5.0, 15.0, 15.0]), Line([15.0, 5.0, 5.0, 15.0])],
            Icon::Plus => &[Line([10.0, 4.0, 10.0, 16.0]), Line([4.0, 10.0, 16.0, 10.0])],
            Icon::Minus => &[Line([4.0, 10.0, 16.0, 10.0])],
            Icon::Check => &[Line([4.0, 10.5, 8.0, 14.5]), Line([8.0, 14.5, 16.0, 6.0])],
            Icon::Trash => &[
                Line([3.0, 5.0, 17.0, 5.0]),
                Line([8.0, 2.0, 12.0, 2.0]),
                Line([5.0, 5.0, 6.0, 18.0]),
                Line([6.0, 18.0, 14.0, 18.0]),
                Line([14.0, 18.0, 15.0, 5.0]),
                Line([10.0, 9.0, 10.0, 14.0]),
            ],
            Icon::Up => &[Line([5.0, 12.5, 10.0, 7.5]), Line([10.0, 7.5, 15.0, 12.5])],
            Icon::Down => &[Line([5.0, 7.5, 10.0, 12.5]), Line([10.0, 12.5, 15.0, 7.5])],
            Icon::Left => &[Line([12.5, 5.0, 7.5, 10.0]), Line([7.5, 10.0, 12.5, 15.0])],
            Icon::Right => &[Line([7.5, 5.0, 12.5, 10.0]), Line([12.5, 10.0, 7.5, 15.0])],
            Icon::Search => &[Ring([8.5, 8.5, 5.5]), Line([12.6, 12.6, 17.0, 17.0])],
            Icon::Info => &[
                Ring([10.0, 10.0, 8.0]),
                Dot(10.0, 6.4),
                Line([10.0, 10.0, 10.0, 14.0]),
            ],
            Icon::Warning => &[
                Line([10.0, 2.6, 18.2, 17.0]),
                Line([18.2, 17.0, 1.8, 17.0]),
                Line([1.8, 17.0, 10.0, 2.6]),
                Line([10.0, 8.0, 10.0, 11.0]),
                Dot(10.0, 14.0),
            ],
            Icon::Clock => &[
                Ring([10.0, 10.0, 8.0]),
                Line([10.0, 5.5, 10.0, 10.0]),
                Line([10.0, 10.0, 13.2, 12.0]),
            ],
            Icon::Globe => &[
                Ring([10.0, 10.0, 8.0]),
                Line([2.0, 10.0, 18.0, 10.0]),
                Arc([2.2, 10.0, 11.18], -0.797, 0.797),
                Arc([17.8, 10.0, 11.18], 2.345, 3.938),
            ],
            Icon::Disk => &[
                Line([5.0, 4.0, 15.0, 4.0]),
                Line([15.0, 4.0, 18.0, 10.0]),
                Line([5.0, 4.0, 2.0, 10.0]),
                Line([2.0, 10.0, 18.0, 10.0]),
                Line([2.0, 10.0, 2.0, 16.0]),
                Line([18.0, 10.0, 18.0, 16.0]),
                Line([2.0, 16.0, 18.0, 16.0]),
                Dot(14.5, 13.0),
            ],
            Icon::Keyboard => &[
                Line([2.0, 4.0, 18.0, 4.0]),
                Line([18.0, 4.0, 18.0, 16.0]),
                Line([18.0, 16.0, 2.0, 16.0]),
                Line([2.0, 16.0, 2.0, 4.0]),
                Dot(6.0, 8.0),
                Dot(10.0, 8.0),
                Dot(14.0, 8.0),
                Line([7.0, 12.0, 13.0, 12.0]),
            ],
            Icon::Chip => &[
                Line([5.0, 5.0, 15.0, 5.0]),
                Line([15.0, 5.0, 15.0, 15.0]),
                Line([15.0, 15.0, 5.0, 15.0]),
                Line([5.0, 15.0, 5.0, 5.0]),
                Dot(10.0, 10.0),
                Line([8.0, 2.0, 8.0, 5.0]),
                Line([12.0, 2.0, 12.0, 5.0]),
                Line([8.0, 15.0, 8.0, 18.0]),
                Line([12.0, 15.0, 12.0, 18.0]),
                Line([2.0, 8.0, 5.0, 8.0]),
                Line([2.0, 12.0, 5.0, 12.0]),
                Line([15.0, 8.0, 18.0, 8.0]),
                Line([15.0, 12.0, 18.0, 12.0]),
            ],
            Icon::Edit => &[
                Line([14.0, 2.5, 17.5, 6.0]),
                Line([17.5, 6.0, 6.5, 17.0]),
                Line([6.5, 17.0, 2.5, 17.5]),
                Line([2.5, 17.5, 3.0, 13.5]),
                Line([3.0, 13.5, 14.0, 2.5]),
                Line([11.5, 5.0, 15.0, 8.5]),
            ],
            Icon::Folder => &[
                Line([2.0, 4.0, 8.0, 4.0]),
                Line([8.0, 4.0, 10.0, 6.5]),
                Line([10.0, 6.5, 18.0, 6.5]),
                Line([18.0, 6.5, 18.0, 16.0]),
                Line([18.0, 16.0, 2.0, 16.0]),
                Line([2.0, 16.0, 2.0, 4.0]),
            ],
            Icon::Tag => &[
                Line([3.0, 3.0, 10.0, 3.0]),
                Line([10.0, 3.0, 17.5, 10.5]),
                Line([17.5, 10.5, 10.5, 17.5]),
                Line([10.5, 17.5, 3.0, 10.0]),
                Line([3.0, 10.0, 3.0, 3.0]),
                Dot(7.0, 7.0),
            ],
            Icon::Cookie => &[
                Ring([10.0, 10.0, 8.0]),
                Dot(7.0, 7.4),
                Dot(12.6, 6.8),
                Dot(7.4, 12.8),
                Dot(12.8, 12.4),
            ],
            Icon::Play => &[
                WideLine([6.0, 4.0, 15.5, 10.0]),
                WideLine([15.5, 10.0, 6.0, 16.0]),
                WideLine([6.0, 16.0, 6.0, 4.0]),
            ],
            Icon::Pause => &[
                WideLine([6.5, 4.5, 6.5, 15.5]),
                WideLine([13.5, 4.5, 13.5, 15.5]),
            ],
            Icon::Wifi => &[
                Dot(10.0, 15.6),
                Arc([10.0, 15.6, 4.6], -2.356, -0.785),
                Arc([10.0, 15.6, 8.4], -2.356, -0.785),
                Arc([10.0, 15.6, 12.2], -2.356, -0.785),
            ],
            Icon::Renew => &[
                Arc([10.0, 10.0, 7.6], 3.3, 5.878),
                Line([17.0, 7.0, 17.0, 2.6]),
                Line([17.0, 7.0, 12.6, 7.0]),
                Arc([10.0, 10.0, 7.6], 0.16, 2.737),
                Line([3.0, 13.0, 3.0, 17.4]),
                Line([3.0, 13.0, 7.4, 13.0]),
            ],
            Icon::Switch => &[
                Line([6.5, 5.0, 13.5, 5.0]),
                Line([6.5, 15.0, 13.5, 15.0]),
                Arc([6.5, 10.0, 5.0], 1.571, 4.712),
                Arc([13.5, 10.0, 5.0], -1.571, 1.571),
                WideRing([13.5, 10.0, 1.0]),
            ],
            Icon::Corners => &[
                Line([3.0, 8.0, 3.0, 3.0]),
                Line([3.0, 3.0, 8.0, 3.0]),
                Line([12.0, 3.0, 17.0, 3.0]),
                Line([17.0, 3.0, 17.0, 8.0]),
                Line([17.0, 12.0, 17.0, 17.0]),
                Line([17.0, 17.0, 12.0, 17.0]),
                Line([8.0, 17.0, 3.0, 17.0]),
                Line([3.0, 17.0, 3.0, 12.0]),
            ],
            Icon::Chat => &[
                Line([3.0, 3.0, 17.0, 3.0]),
                Line([17.0, 3.0, 17.0, 14.0]),
                Line([17.0, 14.0, 9.5, 14.0]),
                Line([9.5, 14.0, 5.5, 17.5]),
                Line([5.5, 17.5, 5.5, 14.0]),
                Line([5.5, 14.0, 3.0, 14.0]),
                Line([3.0, 14.0, 3.0, 3.0]),
            ],
            Icon::Network => &[
                Ring([10.0, 4.0, 2.0]),
                Ring([4.0, 16.0, 2.0]),
                Ring([16.0, 16.0, 2.0]),
                Line([10.0, 6.0, 10.0, 10.0]),
                Line([4.0, 10.0, 16.0, 10.0]),
                Line([4.0, 10.0, 4.0, 14.0]),
                Line([16.0, 10.0, 16.0, 14.0]),
            ],
        }
    }

    /// From a place on the grid to the drawing. Negative inside of a stroke.
    pub(crate) fn distance(self, place: (f32, f32)) -> f32 {
        let distances = self.strokes().iter().map(|stroke| stroke.distance(place));
        distances.fold(f32::MAX, f32::min)
    }
}

impl Stroke {
    fn distance(self, (x, y): (f32, f32)) -> f32 {
        let to_ring = |[across, down, radius]: [f32; 3]| {
            let to_center = hypotf(x - across, y - down);
            fabsf(to_center - radius)
        };
        match self {
            Line(ends) => to_line((x, y), ends) - THIN,
            WideLine(ends) => to_line((x, y), ends) - WIDE,
            Ring(ring) => to_ring(ring) - THIN,
            WideRing(ring) => to_ring(ring) - WIDE,
            Dot(across, down) => hypotf(x - across, y - down) - DOT,
            Arc(ring, from, to) => {
                let [across, down, radius] = ring;
                let mut angle = atan2f(y - down, x - across);
                if angle < from {
                    angle += 2.0 * PI;
                }
                if angle <= to {
                    return to_ring(ring) - THIN;
                }
                let to_end = |angle: f32| {
                    let end = (across + radius * cosf(angle), down + radius * sinf(angle));
                    hypotf(x - end.0, y - end.1)
                };
                to_end(from).min(to_end(to)) - THIN
            }
        }
    }
}

fn to_line((x, y): (f32, f32), [left, top, right, bottom]: [f32; 4]) -> f32 {
    let (across, down) = (right - left, bottom - top);
    let length = across * across + down * down;
    let part = (((x - left) * across + (y - top) * down) / length).clamp(0.0, 1.0);
    hypotf(x - left - part * across, y - top - part * down)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_differ_and_stay_on_their_grid() {
        let dots = |icon: Icon| -> Vec<(i32, i32)> {
            (0..24 * 24)
                .map(|index| (index % 24 - 2, index / 24 - 2))
                .filter(|&(x, y)| icon.distance((x as f32 + 0.5, y as f32 + 0.5)) < 0.0)
                .collect()
        };
        for (index, icon) in Icon::ALL.into_iter().enumerate() {
            let drawn = dots(icon);
            assert!(drawn.len() > 10, "{icon:?}");
            let inside = |&(x, y): &(i32, i32)| (0..20).contains(&x) && (0..20).contains(&y);
            assert!(drawn.iter().all(inside), "{icon:?}");
            let mut others = Icon::ALL[..index].iter();
            assert!(others.all(|&other| dots(other) != drawn), "{icon:?}");
        }
    }
}
