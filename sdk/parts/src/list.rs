//! The parts one by one, for people who look at them, share them or use them
//! again.

use alloc::{collections::BTreeSet, format, string::String, vec::Vec};

use crate::{
    Parts,
    check::read,
    json::{pretty, tidy},
    reader::Reader,
    things::own_element,
    view::view,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    View,
    Element,
    Process,
    Ability,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: Kind,
    pub name: String,
    /// What it does, in the words of its author. Can be empty.
    pub about: String,
    pub text: String,
    /// The places in the list of the parts that it uses itself.
    pub needs: Vec<usize>,
}

/// The view first, then elements, processes and abilities. Each function is a
/// process of its own.
pub fn list(parts: &Parts) -> Vec<Part> {
    let parts = &Parts {
        view: tidy(&parts.view),
        elements: parts
            .elements
            .iter()
            .map(|(name, text)| (name.clone(), tidy(text)))
            .collect(),
        ..parts.clone()
    };
    let read = read(parts, &mut Vec::new());
    let mut list = Vec::new();
    // The names that each one uses, and its elements.
    let mut uses: Vec<(BTreeSet<String>, BTreeSet<usize>)> = Vec::new();

    let mut reader = Reader::new(&read.names, "view");
    let title = match &read.view {
        Some(json) => view(&mut reader, json).title,
        None => String::new(),
    };
    uses.push((reader.uses, reader.used_elements));
    list.push(Part {
        kind: Kind::View,
        name: title,
        about: String::new(),
        text: pretty(&parts.view),
        needs: Vec::new(),
    });

    for ((name, text), (json, signature)) in parts
        .elements
        .iter()
        .zip(read.elements.iter().zip(&read.names.elements))
    {
        let mut reader = Reader::new(&read.names, "");
        reader.is_element = true;
        if let Some(json) = json {
            own_element(&mut reader, json, signature);
        }
        uses.push((reader.uses, reader.used_elements));
        list.push(Part {
            kind: Kind::Element,
            name: name.clone(),
            about: String::new(),
            text: pretty(text),
            needs: Vec::new(),
        });
    }

    let processes = read.program.as_ref().map(|program| program.parts());
    for process in processes.unwrap_or_default() {
        uses.push((process.names.iter().cloned().collect(), BTreeSet::new()));
        list.push(Part {
            kind: Kind::Process,
            name: process.name.clone(),
            about: process.comment.trim().into(),
            text: process.text.trim().into(),
            needs: Vec::new(),
        });
    }
    if processes.is_none() && !parts.processes.trim().is_empty() {
        list.push(Part {
            kind: Kind::Process,
            name: "processes".into(),
            about: String::new(),
            text: parts.processes.trim().into(),
            needs: Vec::new(),
        });
    }
    for ability in &parts.abilities {
        list.push(Part {
            kind: Kind::Ability,
            name: ability.clone(),
            about: String::new(),
            text: String::new(),
            needs: Vec::new(),
        });
    }

    for (place, (names, elements)) in uses.into_iter().enumerate() {
        let needed = |(other, part): (usize, &Part)| {
            let is_needed = match part.kind {
                Kind::View => false,
                Kind::Element => elements.contains(&(other - 1)),
                Kind::Process | Kind::Ability => names.contains(&part.name),
            };
            (is_needed && other != place).then_some(other)
        };
        list[place].needs = list.iter().enumerate().filter_map(needed).collect();
    }
    list
}

/// The chosen parts and all that they need, directly or not, in order.
pub fn with_needs(list: &[Part], chosen: &[usize]) -> Vec<usize> {
    let mut all = BTreeSet::new();
    let mut open: Vec<usize> = chosen.to_vec();
    while let Some(place) = open.pop() {
        if let Some(part) = list.get(place)
            && all.insert(place)
        {
            open.extend(&part.needs);
        }
    }
    all.into_iter().collect()
}

/// Puts parts together again. Without the view it is empty.
pub fn together<'a>(list: impl IntoIterator<Item = &'a Part>) -> Parts {
    let mut parts = Parts::default();
    for part in list {
        let text = part.text.trim();
        match part.kind {
            Kind::View => parts.view = text.into(),
            Kind::Element => parts.elements.push((part.name.clone(), text.into())),
            Kind::Ability => parts.abilities.push(part.name.clone()),
            Kind::Process => {
                if !parts.processes.is_empty() {
                    parts.processes.push_str("\n\n");
                }
                for line in part.about.lines() {
                    parts.processes += &format!("// {}\n", line.trim());
                }
                parts.processes.push_str(text);
            }
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check;

    fn example() -> Vec<Part> {
        list(&Parts::read(include_str!("../examples/solitaire.txt")).unwrap())
    }

    fn place(list: &[Part], name: &str) -> usize {
        list.iter().position(|part| part.name == name).expect(name)
    }

    #[test]
    fn every_part_says_what_it_is_and_needs() {
        let list = example();
        assert_eq!(
            (list[0].kind, &*list[0].name),
            (Kind::View, "Klondike Solitaire")
        );
        assert_eq!((list[1].kind, &*list[1].name), (Kind::Element, "card"));
        let red = &list[place(&list, "suitColor")];
        assert_eq!(red.kind, Kind::Process);
        assert_eq!(red.about, "Liefert die Textfarbe einer Karte.");
        assert!(red.text.starts_with("function suitColor") && red.text.ends_with('}'));
        assert_eq!(red.needs, [place(&list, "isRedCard")]);
        assert_eq!(list[place(&list, "tick")].needs, [place(&list, "time")]);
        assert_eq!(list.last().unwrap().kind, Kind::Ability);
    }

    #[test]
    fn a_choice_brings_what_it_needs() {
        let list = example();
        let all = with_needs(&list, &[0]);
        assert_eq!(all, (0..list.len()).collect::<Vec<_>>());
        let symbol = place(&list, "suitSymbol");
        assert_eq!(
            with_needs(&list, &[symbol]),
            [place(&list, "SUITS"), symbol]
        );
        assert!(with_needs(&list, &[999]).is_empty());
    }

    #[test]
    fn the_parts_come_together_again() {
        let parts = together(&example());
        check(&parts).unwrap();
        assert_eq!(list(&parts), example());
    }

    #[test]
    fn broken_parts_can_be_seen_too() {
        let parts = Parts::read("=== view\n{no\n=== processes\nfunction (").unwrap();
        let list = list(&parts);
        assert_eq!(list.len(), 2);
        assert_eq!(list[1].text, "function (");
    }
}
