//! Whether the picture below a click from far away changed all of a sudden, after the
//! person saw it: docs/adr/0073-operate-another-evolos.md
//!
//! A list that moves up is such a change. A video, a clock, and a button that becomes
//! brighter below the pointer are not, or nobody could click them.

use alloc::{vec, vec::Vec};
use core::{mem::take, time::Duration};

/// What did not change for so long was calm.
const CALM: Duration = Duration::from_secs(1);
/// Whoever has not moved the pointer for so long before the change did not cause it.
const RESTED: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Default)]
struct Tile {
    /// The last time that somebody said that there may be something new.
    drawn: Duration,
    /// The last time that something was new.
    changed: Duration,
    /// Something new came all of a sudden, and is in no picture that has left.
    waits: bool,
    /// The last picture that brought something like that.
    sudden: Option<u32>,
}

/// For all tiles of a screen.
pub struct Moved {
    tiles: Vec<Tile>,
    pointer: Option<Pointer>,
}

struct Pointer {
    place: (u32, u32),
    tile: usize,
    since: Duration,
}

impl Moved {
    pub fn new(tiles: usize) -> Moved {
        Moved {
            tiles: vec![Tile::default(); tiles],
            pointer: None,
        }
    }

    /// The pointer from far away is here now. Returns whether it came to another tile.
    pub fn point(&mut self, place: (u32, u32), tile: usize, now: Duration) -> bool {
        let last = self.pointer.as_ref();
        if last.is_some_and(|last| last.place == place) {
            return false;
        }
        let is_new = last.is_none_or(|last| last.tile != tile);
        let since = now;
        self.pointer = Some(Pointer { place, tile, since });
        is_new
    }

    /// The tile with the pointer from far away.
    pub fn watched(&self) -> Option<usize> {
        self.pointer.as_ref().map(|pointer| pointer.tile)
    }

    pub fn drawn(&mut self, tile: usize, now: Duration) {
        self.tiles[tile].drawn = now;
    }

    pub fn last_drawn(&self, tile: usize) -> Duration {
        self.tiles[tile].drawn
    }

    /// There is something new since this time.
    pub fn changed(&mut self, tile: usize, at: Duration) {
        let pointer = self.pointer.as_ref().filter(|it| it.tile == tile);
        let has_rested = pointer.is_some_and(|it| it.since + RESTED <= at);
        let tile = &mut self.tiles[tile];
        if has_rested && tile.changed + CALM <= at {
            tile.waits = true;
        }
        tile.changed = at;
    }

    /// The tile as it is now leaves with the picture with this number.
    pub fn leaves(&mut self, tile: usize, number: u32) {
        let tile = &mut self.tiles[tile];
        if take(&mut tile.waits) {
            tile.sudden = Some(number);
        }
    }

    /// The other side has the tile as it is now, so it changed back.
    pub fn is_back(&mut self, tile: usize) {
        self.tiles[tile].waits = false;
    }

    /// Whether it changed all of a sudden after the picture with this number.
    pub fn since(&self, tile: usize, picture: u32) -> bool {
        let Tile { waits, sudden, .. } = self.tiles[tile];
        waits || sudden.is_some_and(|number| is_newer(number, picture))
    }
}

/// The numbers of pictures go on at 0 at some time.
pub fn is_newer(one: u32, other: u32) -> bool {
    one != other && one.wrapping_sub(other) <= u32::MAX / 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// The pointer came to tile 1 at this time, and nothing has changed for long.
    fn pointed(ms: u64) -> Moved {
        let mut moved = Moved::new(3);
        assert!(moved.point((70, 5), 1, at(ms)));
        assert!(!moved.point((70, 5), 1, at(ms + 100)), "it did not move");
        moved
    }

    #[test]
    fn only_a_sudden_change_below_a_calm_pointer_counts() {
        let mut moved = pointed(5000);
        moved.changed(1, at(5299));
        assert!(!moved.since(1, 7), "the pointer has just come");
        let mut moved = pointed(5000);
        moved.changed(1, at(5300));
        assert!(moved.since(1, 7) && !moved.since(0, 7));
        // It leaves with the next picture. Whoever has seen that one knows it.
        moved.leaves(1, 8);
        assert!(moved.since(1, 7) && !moved.since(1, 8) && !moved.since(1, 9));
        moved.leaves(1, 9);
        assert!(!moved.since(1, 8), "only the first one had it");
        // Somewhere else, nobody clicks by mistake.
        moved.changed(2, at(9000));
        assert!(!moved.since(2, 7));
    }

    #[test]
    fn what_changes_all_the_time_never_counts() {
        let mut moved = pointed(1000);
        for frame in 0..100 {
            moved.changed(1, at(900 + frame * 990));
            assert!(!moved.since(1, 0), "{frame}");
        }
        // After a pause, it was calm.
        moved.changed(1, at(900 + 99 * 990 + 1000));
        assert!(moved.since(1, 0));
        // What moves on afterwards does not hide that it began.
        moved.changed(1, at(900 + 99 * 990 + 1040));
        assert!(moved.since(1, 0));
    }

    #[test]
    fn a_small_movement_does_not_hide_a_change_before_it() {
        let mut moved = pointed(1000);
        moved.changed(1, at(2000));
        assert!(!moved.point((71, 5), 1, at(2050)));
        assert!(moved.since(1, 3));
    }

    #[test]
    fn what_changes_back_in_time_was_nothing() {
        let mut moved = pointed(1000);
        moved.changed(1, at(2000));
        moved.leaves(1, 4);
        moved.changed(1, at(4000));
        assert!(moved.since(1, 4));
        moved.is_back(1);
        assert!(
            !moved.since(1, 4) && moved.since(1, 3),
            "but not the first one"
        );
    }

    #[test]
    fn numbers_go_on_after_the_last_one() {
        assert!(is_newer(2, 1) && !is_newer(1, 1) && !is_newer(1, 2));
        assert!(is_newer(0, u32::MAX) && !is_newer(u32::MAX, 0));
    }
}
