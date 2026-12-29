//! The analysis of an old device, next to the views. Only its cell knows what the
//! text means.

use super::Views;
use alloc::{format, string::String, vec::Vec};

/// Another version gets another number and is left alone.
const VERSION: &str = "evolos analysis 1\n\n";

pub(super) struct KeptAnalysis {
    text: String,
    pub place: Option<u8>,
    pub is_saved: bool,
}

impl Views {
    pub(crate) fn analysis(&self) -> Option<&str> {
        self.analysis.as_ref().map(|it| &it.text[..])
    }

    /// Replaces the last one. Without any text, there is none any more.
    pub(crate) fn keep_analysis(&mut self, text: String) {
        let old = self.analysis.take();
        if text.is_empty() {
            self.freed.extend(old.and_then(|old| old.place));
            return;
        }
        let place = match old {
            Some(old) => old.place,
            None if self.has_room() => None,
            None => self.make_room(None),
        };
        self.analysis = Some(KeptAnalysis {
            text,
            place,
            is_saved: false,
        });
    }

    pub(super) fn analysis_arrived(&mut self, place: u8, text: String) {
        if self.freed.contains(&place) {
            return;
        }
        match &mut self.analysis {
            Some(newer) => newer.place = Some(place),
            None => {
                self.analysis = Some(KeptAnalysis {
                    text,
                    place: Some(place),
                    is_saved: true,
                });
            }
        }
    }
}

pub(super) fn write(kept: &KeptAnalysis) -> Vec<u8> {
    format!("{VERSION}{}", kept.text).into_bytes()
}

pub(super) fn read(data: &[u8]) -> Option<String> {
    let text = core::str::from_utf8(data).ok()?;
    text.strip_prefix(VERSION).map(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::{ViewsEvent, ViewsRequest};
    use std::vec;

    fn from(stick: &[Vec<u8>]) -> Views {
        let mut views = Views::default();
        views.connected();
        for (place, data) in (0..).zip(stick) {
            let (data, last) = (data.clone(), true);
            if !data.is_empty() {
                views.event(ViewsEvent::Content { place, data, last });
            }
        }
        views.event(ViewsEvent::AllSent);
        views
    }

    fn save(views: &mut Views, stick: &mut [Vec<u8>]) {
        let mut parts = Vec::new();
        for ViewsRequest::Save { place, data, last } in views.take_requests() {
            parts.extend(data);
            if last {
                stick[usize::from(place)] = core::mem::take(&mut parts);
            }
        }
    }

    #[test]
    fn one_analysis_stays_until_it_is_forgotten() {
        let mut stick = vec![Vec::new(); 4];
        let mut views = from(&stick);
        views.keep_analysis("first".into());
        save(&mut views, &mut stick);
        views.keep_analysis("second ü".repeat(500));
        save(&mut views, &mut stick);
        assert_eq!(stick.iter().filter(|it| !it.is_empty()).count(), 1);
        let mut views = from(&stick);
        assert_eq!(views.analysis(), Some(&*"second ü".repeat(500)));
        assert!(views.foreign.is_empty());
        assert_eq!(views.sorted(None).len(), 0, "it is no view");

        views.keep_analysis(String::new());
        save(&mut views, &mut stick);
        assert!(stick.iter().all(Vec::is_empty));
        assert_eq!(from(&stick).analysis(), None);
    }

    #[test]
    fn a_newer_analysis_wins_against_the_stick() {
        let mut stick = vec![Vec::new(); 4];
        let mut views = from(&stick);
        views.keep_analysis("old".into());
        save(&mut views, &mut stick);
        let mut views = Views::default();
        views.connected();
        views.keep_analysis("new".into());
        let (data, last) = (stick[0].clone(), true);
        views.event(ViewsEvent::Content {
            place: 0,
            data,
            last,
        });
        views.event(ViewsEvent::AllSent);
        save(&mut views, &mut stick);
        assert_eq!(from(&stick).analysis(), Some("new"));
        assert_eq!(stick.iter().filter(|it| !it.is_empty()).count(), 1);
    }
}
