//! Mouse and keyboard of somebody who operates this computer from another one:
//! docs/adr/0073-operate-another-evolos.md

use alloc::collections::VecDeque;
use evolos_protocol::{Hand, Missed, WindowRequest};

use crate::app::App;

#[derive(Default)]
pub(crate) struct Hands {
    /// What is done and has no answer yet. The display counts the answers.
    took: VecDeque<(u32, Option<Missed>)>,
}

impl App {
    /// `WindowEvent::Far`. A click or an aimed key counts only if it still does what the
    /// person saw in the scene with this number. It does nothing yet.
    pub(crate) fn far(&mut self, count: u32, _scene: u64, _moved: bool, _hand: Hand) {
        self.hands.took.push_back((count, None));
    }

    /// For the display, after each event of the window. It never waits for the picture.
    pub fn take_took(&mut self) -> Option<WindowRequest> {
        let (count, missed) = self.hands.took.pop_front()?;
        Some(WindowRequest::Took { count, missed })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::started;
    use evolos_protocol::WindowEvent;

    #[test]
    fn each_one_gets_an_answer_and_only_once() {
        let mut app = started();
        assert_eq!(app.take_took(), None);
        // The display lets go by itself with the last number.
        for hand in [Hand::Wheel(1), Hand::LetGo] {
            app.window(WindowEvent::Far {
                count: 7,
                scene: 0,
                moved: false,
                hand,
            });
        }
        let missed = None;
        let took = WindowRequest::Took { count: 7, missed };
        assert_eq!(app.take_took(), Some(took));
        assert_eq!(app.take_took(), Some(took));
        assert_eq!(app.take_took(), None);
    }
}
