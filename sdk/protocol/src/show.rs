//! What the display tells the cell `remote` while a manager of the unit sees this
//! screen: docs/adr/0073-operate-another-evolos.md

use serde::{Deserialize, Serialize};

use crate::{Area, Hand, Missed};

/// Width and height of the sign that ends a session with a click. The display draws it
/// in the lower right corner, above everything. Whoever draws the window leaves this
/// corner free during a session, because a click there never reaches the window.
pub const SIGN_SIZE: (u32, u32) = (68, 28);

/// What a person could answer now: a view, with the dialog or the question in it.
/// Whoever draws the window counts them, and says each new one with
/// [`crate::WindowRequest::Scene`].
///
/// It travels with the picture to another EvolOS, which can have another version. So
/// its bytes stay.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    /// Another one for each change. The first one is the time in milliseconds, so a
    /// chat that starts again repeats none. 0: nobody has said anything yet.
    pub number: u64,
    /// A card that came by itself, not because of what the person did.
    pub asks: bool,
}

/// From the display, on [`crate::Service::Show`] or [`crate::Service::Operate`]. The first
/// message means that the frame and the sign are on the screen. The channel closes as soon as a
/// person here stops the session. Then `remote` says no more to anybody and waits for its
/// end, which comes from the manager: only that one knows whether a person stopped it.
///
/// If `remote` does not read, the display joins what it did not say yet: one area
/// around all, with the newest scene, and the newest count. So nothing gets lost, and
/// nobody waits here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShowEvent {
    /// Comes first, with the memory of the copy, which can only be read: 0x00RRGGBB
    /// for each point, line after line without gaps. Frame, sign and pointer are never
    /// in it. A [`ShowEvent::Drawn`] for all of it follows at once.
    Screen { width: u32, height: u32 },
    /// This part of the copy is new. It can be even newer by the time it is read, and
    /// then another one follows. A new scene without a new point has an area of one.
    Drawn { area: Area, scene: Scene },
    /// Where the pointer is now. It never comes without a mouse here, unless somebody far
    /// away moves the pointer.
    Pointer { x: u32, y: u32 },
    /// Comes in place of `Screen`, and nothing follows: there is no memory for a copy.
    TooLarge,
    /// Every [`ShowRequest::Hand`] up to this number is done, or was dropped here. The
    /// window decides that, and not the display: if the window hangs, the person far away
    /// has to notice it. It never comes before the answer to an older one.
    Took {
        count: u32,
        /// One of them since the last answer did nothing.
        missed: Option<Missed>,
    },
    /// Somebody at this computer uses its mouse or keyboard now, or has stopped for a
    /// moment. Until then, everything from far away is dropped, and a button that was held
    /// there is let go. It begins with `false`, which nobody says.
    HandHere(bool),
}

/// From the cell `remote`, only on [`crate::Service::Operate`]. Another EvolOS said it, so
/// anything can be in it. It can never stop a session or count as a hand here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShowRequest {
    /// It gets one answer, [`ShowEvent::Took`] with this number or a later one. All of it
    /// is explained at [`crate::WindowEvent::Far`], where it arrives as it is.
    Hand {
        count: u32,
        scene: u64,
        moved: bool,
        hand: Hand,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::encode;

    /// The number that comes back has to be the same, also from another version.
    #[test]
    fn the_bytes_of_a_scene_stay_as_they_are() {
        let scene = Scene {
            number: 300,
            asks: true,
        };
        assert_eq!(encode(&scene), [0xAC, 2, 1]);
        assert_eq!(encode(&Scene::default()), [0, 0]);
        assert_eq!(postcard::from_bytes(&[0xAC, 2, 1]), Ok(scene));
    }
}
