//! What a view consists of, and what of it the user gives away.

use alloc::{
    string::{String, ToString},
    vec,
    vec::Vec,
};
use evolos_protocol::MAX_ISSUE;
use evolos_setup::{Consent, Consents, Part as Setting};
use evolos_view_parts::{Kind, Parts, list, shareable, together, with_needs};

/// Letters of the issue that are always there, and for each part.
const HEAD: usize = 600;
const AROUND: usize = 80;
const NO_VIEW: &str = "=== view\n\n";

/// A part, exactly as others will see it.
pub(super) struct Part {
    pub kind: Kind,
    pub name: String,
    pub about: String,
    /// Empty for an ability, which only has a name.
    pub text: String,
    pub looks_personal: bool,
}

/// A view in the question.
pub(super) struct Offer {
    pub message: usize,
    pub title: String,
    pub parts: Vec<Part>,
    /// Nobody can take a view apart that is one JSON object.
    is_whole: bool,
    list: Vec<evolos_view_parts::Part>,
    /// What the user chose, without what that needs.
    chosen: Vec<bool>,
}

pub(super) fn setting(kind: Kind) -> Setting {
    match kind {
        Kind::View => Setting::View,
        Kind::Element => Setting::Element,
        Kind::Process => Setting::Logic,
        Kind::Ability => Setting::Ability,
    }
}

impl Offer {
    pub fn whole(message: usize, title: String, view: evolos_views::Shareable) -> Offer {
        let part = evolos_view_parts::Part {
            kind: Kind::View,
            name: title.clone(),
            about: String::new(),
            text: view.text,
            needs: Vec::new(),
        };
        let mut offer = Offer::new(message, title, vec![part]);
        offer.is_whole = true;
        offer.parts[0].looks_personal = view.looks_personal;
        offer
    }

    pub fn in_parts(message: usize, title: String, parts: &Parts) -> Offer {
        let mut list = list(parts);
        for part in &mut list {
            part.about = shareable(&part.about).text;
            part.text = shareable(&part.text).text;
        }
        Offer::new(message, title, list)
    }

    fn new(message: usize, title: String, list: Vec<evolos_view_parts::Part>) -> Offer {
        let parts = list.iter().map(|part| {
            let text = match part.kind {
                Kind::Process => together([part]).processes,
                _ => part.text.clone(),
            };
            Part {
                kind: part.kind,
                name: part.name.clone(),
                about: part.about.clone(),
                looks_personal: shareable(&text).looks_personal,
                text,
            }
        });
        Offer {
            message,
            title,
            parts: parts.collect(),
            is_whole: false,
            chosen: (0..list.len()).map(|place| place == 0).collect(),
            list,
        }
    }

    /// The places of all parts that are sent.
    pub fn sent(&self) -> Vec<usize> {
        let chosen = self.chosen.iter().enumerate();
        let chosen: Vec<usize> = chosen.filter_map(|(at, &is)| is.then_some(at)).collect();
        with_needs(&self.list, &chosen)
    }

    pub fn is_chosen(&self, part: usize) -> bool {
        self.chosen.get(part) == Some(&true)
    }

    /// The first part that this one needs and that is never shared, perhaps the
    /// part itself.
    pub fn blocked(&self, part: usize, consents: &Consents) -> Option<Kind> {
        let needed = with_needs(&self.list, &[part]).into_iter();
        let mut kinds = needed.map(|place| self.list[place].kind);
        kinds.find(|&kind| consents.of(setting(kind)) == Consent::Never)
    }

    /// Takes a part, or leaves it out.
    pub fn choose(&mut self, part: usize, consents: &Consents) {
        let is_possible = self.blocked(part, consents).is_none();
        if let Some(chosen) = self.chosen.get_mut(part) {
            *chosen = !*chosen && is_possible;
        }
    }

    pub fn choose_all(&mut self, consents: &Consents) {
        let is_chosen = self.chosen.contains(&true);
        self.chosen.fill(false);
        if !is_chosen {
            self.choose(0, consents);
        }
    }

    /// Nothing that is never shared stays chosen.
    pub fn allow(&mut self, consents: &Consents) {
        for part in 0..self.chosen.len() {
            if self.blocked(part, consents).is_some() {
                self.chosen[part] = false;
            }
        }
    }

    pub fn is_always_shared(&self, consents: &Consents) -> bool {
        let sent = self.sent();
        !sent.is_empty()
            && sent.into_iter().all(|place| {
                let part = &self.parts[place];
                consents.of(setting(part.kind)) == Consent::Always && !part.looks_personal
            })
    }

    pub fn is_too_long(&self) -> bool {
        let letters = self.text().chars().count();
        letters + HEAD + AROUND * self.sent().len() > MAX_ISSUE
    }

    #[cfg(test)]
    pub fn lengthen(&mut self, name: &str, length: usize) {
        let part = self.list.iter_mut().find(|part| part.name == name);
        part.unwrap().text = "x".repeat(length);
    }

    /// What the sharing cell gets.
    pub fn text(&self) -> String {
        if self.is_whole {
            return self.parts[0].text.clone();
        }
        let sent = self.sent();
        let text = together(sent.iter().map(|&place| &self.list[place])).write();
        match text.strip_prefix(NO_VIEW) {
            Some(rest) => rest.to_string(),
            None => text,
        }
    }
}
