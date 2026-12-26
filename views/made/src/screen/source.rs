//! Where a screen gets its content from.

use alloc::{boxed::Box, rc::Rc, vec::Vec};

use crate::{Event, Live, Made, Node};

#[derive(Debug)]
pub enum Source {
    Made(Made),
    Live(Box<Live>),
}

impl Source {
    pub fn tree(&mut self) -> Rc<Vec<Node>> {
        match self {
            Source::Made(made) => Rc::new(made.tree()),
            Source::Live(live) => live.nodes(),
        }
    }

    pub fn handle(&mut self, event: Event) {
        match self {
            Source::Made(made) => made.handle(event),
            Source::Live(live) => live.handle(&event),
        }
    }

    pub fn live(&self) -> Option<&Live> {
        match self {
            Source::Made(_) => None,
            Source::Live(live) => Some(live),
        }
    }

    pub fn live_mut(&mut self) -> Option<&mut Live> {
        match self {
            Source::Made(_) => None,
            Source::Live(live) => Some(live),
        }
    }
}
