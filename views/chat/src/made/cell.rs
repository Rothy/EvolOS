//! What the cell of a made view asks for: only its description.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{FromView, MAX_TEXT, ToView};
use evolos_views::{check, description::Value};

use crate::{app::App, hosted::Hosted};

impl App {
    /// It can be anything, and at any time.
    pub(crate) fn made_event(&mut self, serial: u32, event: FromView) {
        let FromView::Load { id, address } = event else {
            return;
        };
        let mut open = self.open.iter();
        let Some(index) = open.position(|open| open.content.serial == serial) else {
            return;
        };
        let origin = self.open[index].origin;
        let can_load = address.is_empty() && self.open[index].content.takes_description();
        let text = self.source(origin).filter(|_| can_load);
        let text = text.map(|(text, _)| Vec::from(text));
        let view = &mut self.open[index].content;
        let Some(text) = text else {
            return view.tell(ToView::Failed { id });
        };
        for data in text.chunks(MAX_TEXT) {
            let data = data.into();
            view.tell(ToView::Data { id, data });
        }
        view.tell(ToView::Done { id });
    }
}

/// The values that the view told last, if they make sense.
pub(super) fn values(view: &Hosted) -> Vec<Value> {
    check(view.description()).map_or(Vec::new(), |view| view.values)
}

/// What the menu and the header show.
pub(super) fn names(ready: &evolos_made::Ready) -> (String, String) {
    match ready {
        evolos_made::Ready::Json(view) => (view.title.clone(), view.icon.clone()),
        evolos_made::Ready::Parts(view) => (view.title().into(), view.view().icon.clone()),
    }
}
