//! Rows that the user adds, corrects and removes.

use alloc::{format, string::String, vec, vec::Vec};
use evolos_views::description::{
    ButtonLook, Description, Expression, Field, Icon, Range, Single, Target, Text,
};

use crate::{
    Event, Id, Made,
    calculate::{Steps, fields_of},
    single::{blank, is_true, number, read_number, text},
    state::Place,
    tree::{Node, Row, Shown, Writer, button},
    typed_number, typed_text,
};

/// The parts of a row are its fields, beginning with 1, and these buttons.
pub const ADD: u8 = 100;
pub const CORRECT: u8 = 101;
const REMOVE: u8 = 102;

/// Fields that stand beside each other.
const ACROSS: usize = 4;

const ANY_NUMBER: Range = Range {
    min: None,
    max: None,
    step: 1.0,
};

impl Writer<'_> {
    pub fn entries(&self, list: usize, empty: &Text, filter: Option<&Expression>, id: Id) -> Shown {
        let fields = fields_of(self.evaluator.view, list);
        let mut form = self.fields(fields, id, |id| {
            let text = self.made.new_text(id);
            self.take_room(128 + text.len());
            text.into()
        });
        let (look, icon) = (ButtonLook::Main, Some(Icon::Plus));
        form.push(button(id.part(ADD), "Add", look, icon));
        let mut nodes = lines(id, form);
        let rows: Vec<Row> = self
            .rows(list, filter)
            .map(|row| Row {
                key: row.key,
                content: row.entry(fields, Id { row: row.key, ..id }),
            })
            .collect();
        let empty = self.empty(rows.is_empty(), empty);
        let what = Shown::List {
            across: 1,
            rows,
            empty,
        };
        nodes.push(Node { id, what });
        Shown::Column(nodes)
    }

    /// Every field that is written, not ticked.
    fn fields(&self, fields: &[Field], id: Id, text: impl Fn(Id) -> String) -> Vec<Node> {
        let nodes = (1..).zip(fields).filter_map(|(part, field)| {
            let id = id.part(part);
            let (label, text) = (name(field), text(id));
            let what = match field.blank {
                Single::Flag(_) => return None,
                Single::Text(_) => Shown::Input {
                    label,
                    text,
                    lines: 1,
                },
                Single::Number(_) => Shown::Number {
                    label,
                    text,
                    range: ANY_NUMBER,
                },
            };
            Some(Node { id, what })
        });
        nodes.collect()
    }

    fn entry(&self, fields: &[Field], id: Id) -> Vec<Node> {
        let (_, values) = self.evaluator.row.unwrap_or_default();
        // A row takes as much room as its elements.
        self.take_room(128 * (fields.len() + 2));
        for value in values {
            if let Single::Text(text) = value {
                self.take_room(text.len());
            }
        }
        if self.made.chosen(id.part(CORRECT)) == 1 {
            let mut form = self.fields(fields, id, |id| {
                let value = values.get(usize::from(id.part) - 1).cloned();
                self.made.typed(id, value.unwrap_or_else(blank))
            });
            let (look, icon) = (ButtonLook::Main, Some(Icon::Check));
            form.push(button(id.part(CORRECT), "Done", look, icon));
            return lines(id, form);
        }

        let all = || (1..).zip(fields.iter().zip(values));
        let title = all().find(|(_, (field, _))| matches!(field.blank, Single::Text(_)));
        let mut others: Vec<String> = all()
            .filter(|(part, _)| title.is_none_or(|(at, _)| at != *part))
            .filter(|(_, (field, _))| !is_flag(field))
            .map(|(_, (field, value))| (field, text(value.clone())))
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(field, value)| format!("{}: {value}", name(field)))
            .collect();
        let title = title.map(|(_, (_, value))| text(value.clone()));
        let title = title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| core::mem::take(&mut others).join(", "));

        let flags = all().filter(|(_, (field, _))| is_flag(field));
        let mut nodes: Vec<Node> = flags
            .map(|(part, (field, value))| Node {
                id: id.part(part),
                what: Shown::Checkbox {
                    label: name(field),
                    is_on: is_true(value),
                },
            })
            .collect();
        match nodes.first_mut().map(|node| &mut node.what) {
            Some(Shown::Checkbox { label, .. }) if !title.is_empty() => *label = title,
            Some(_) => {}
            None => nodes.push(Node {
                id,
                what: Shown::Text(title),
            }),
        }
        if !others.is_empty() {
            let what = Shown::Note(others.join(", "));
            nodes.insert(1, Node { id, what });
        }
        let mut add = |part, icon| {
            nodes.push(button(id.part(part), "", ButtonLook::Normal, Some(icon)));
        };
        if !fields.iter().all(is_flag) {
            add(CORRECT, Icon::Edit);
        }
        add(REMOVE, Icon::Trash);
        vec![Node {
            id,
            what: Shown::Row(nodes),
        }]
    }
}

fn is_flag(field: &Field) -> bool {
    matches!(field.blank, Single::Flag(_))
}

/// The name of a field as a person would write it.
fn name(field: &Field) -> String {
    let name = field.name.replace('_', " ");
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}

/// Places fields and their button beside each other.
fn lines(id: Id, mut nodes: Vec<Node>) -> Vec<Node> {
    let mut lines = Vec::new();
    while !nodes.is_empty() {
        let rest = nodes.split_off(nodes.len().min(ACROSS));
        lines.push(Node {
            id,
            what: Shown::Row(nodes),
        });
        nodes = rest;
    }
    lines
}

fn index(id: Id) -> usize {
    usize::from(id.part).wrapping_sub(1)
}

impl Made {
    /// The text in a field for a new row.
    fn new_text(&self, id: Id) -> &str {
        let text = self.new_texts.iter().find(|(one, _)| *one == id);
        text.map_or("", |(_, text)| text)
    }

    fn set_new_text(&mut self, id: Id, text: String) {
        self.new_texts.retain(|(one, _)| *one != id);
        if !text.is_empty() {
            self.new_texts.push((id, text));
        }
    }

    pub(crate) fn change_entries(
        &mut self,
        view: &Description,
        (list, id): (usize, Id),
        place: Option<Place>,
        event: &Event,
        steps: &Steps,
    ) {
        let at = index(id);
        let target = Target::Item(at);
        let field = fields_of(view, list).get(at);
        let step = match event {
            Event::More(_) => 1.0,
            _ => -1.0,
        };
        let changed = |now: &Single| {
            let now = number(now);
            Single::Number(if now.is_finite() { now + step } else { step })
        };
        match (event, place, field.map(|field| &field.blank)) {
            (Event::Press(_), None, None) if id.part == ADD => self.add(view, list, id),
            (Event::Press(_), Some(place), None) if id.part == REMOVE => self.state.remove(place),
            (Event::Press(_), Some(_), None) if id.part == CORRECT => {
                self.choose(id, 1 - self.chosen(id).min(1));
            }
            (Event::Press(_), Some(_), Some(Single::Flag(_))) => {
                let is_on = is_true(&self.evaluator(place, steps).target(target));
                self.state.set(view, target, place, Single::Flag(!is_on));
            }
            (Event::More(_) | Event::Less(_), Some(_), Some(Single::Number(_))) => {
                let now = self.evaluator(place, steps).target(target);
                self.state.set(view, target, place, changed(&now));
            }
            (Event::More(_) | Event::Less(_), None, Some(Single::Number(_))) => {
                let now = Single::Text(self.new_text(id).into());
                self.set_new_text(id, text(changed(&now)));
            }
            _ => {}
        }
    }

    /// Adds a row with everything that was typed. Without anything, it waits.
    fn add(&mut self, view: &Description, list: usize, id: Id) {
        let fields = fields_of(view, list);
        let typed = |part| self.new_text(id.part(part)).trim();
        let mut parts = (1..).zip(fields);
        if !fields.iter().all(is_flag) && parts.all(|(part, _)| typed(part).is_empty()) {
            return;
        }
        let row = (1..).zip(fields).map(|(part, field)| match field.blank {
            Single::Flag(_) => field.blank.clone(),
            Single::Text(_) => Single::Text(typed(part).into()),
            Single::Number(_) => Single::Number(read_number(typed(part)).unwrap_or(0.0)),
        });
        let row = row.collect();
        if self.state.push(list, row) {
            self.new_texts
                .retain(|(one, _)| (one.element, one.row) != (id.element, id.row));
        }
    }

    /// Reads what was typed into a row. The fields for a new one keep it.
    pub(crate) fn edit_entries(
        &mut self,
        view: &Description,
        (list, id): (usize, Id),
        place: Option<Place>,
        typed: &str,
    ) -> Option<(Target, String, Single)> {
        let field = fields_of(view, list).get(index(id))?;
        let (typed, new) = match field.blank {
            Single::Text(_) => typed_text(typed, 1),
            Single::Number(_) => typed_number(typed, &ANY_NUMBER),
            Single::Flag(_) => return None,
        };
        if place.is_none() {
            self.set_new_text(id, typed);
            return None;
        }
        Some((Target::Item(index(id)), typed, new))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::made;

    /// Fields, texts and checkboxes with their ids, from top to bottom.
    fn seen(made: &Made) -> Vec<(Id, String)> {
        let mut seen = Vec::new();
        crate::tree::walk(&made.tree(), &mut |node| {
            let text = match &node.what {
                Shown::Input { label, text, .. } | Shown::Number { label, text, .. } => {
                    format!("{label}={text}")
                }
                Shown::Text(text) | Shown::Note(text) => text.clone(),
                Shown::Checkbox { label, is_on } => format!("{label}? {is_on}"),
                Shown::Button { label, icon, .. } => format!("[{label}{icon:?}]"),
                Shown::List { empty, .. } if !empty.is_empty() => empty.clone(),
                _ => return,
            };
            seen.push((node.id, text));
        });
        seen
    }

    fn texts(made: &Made) -> Vec<String> {
        seen(made).into_iter().map(|(_, text)| text).collect()
    }

    fn id_of(made: &Made, text: &str) -> Id {
        let seen = seen(made);
        let found = seen.iter().find(|(_, one)| one == text);
        found.unwrap_or_else(|| panic!("no {text} in {seen:?}")).0
    }

    fn press(made: &mut Made, text: &str) {
        let id = id_of(made, text);
        made.handle(Event::Press(id));
    }

    fn write(made: &mut Made, field: &str, text: &str) {
        let id = id_of(made, field);
        made.handle(Event::Edit(id, text.into()));
    }

    const ROWS: &str = r#"{"entries":"rows"},{"text":"{count(rows, item.done)} of {count(rows)}, {sum(rows, item.size)}"}"#;

    #[test]
    fn the_types_of_the_fields_decide_what_is_shown() {
        assert_eq!(
            texts(&made(ROWS)),
            [
                "Name=",
                "Size=",
                "[AddSome(Plus)]",
                "one? false",
                "Size: 1",
                "[Some(Edit)]",
                "[Some(Trash)]",
                "two? true",
                "Size: 2",
                "[Some(Edit)]",
                "[Some(Trash)]",
                "three? false",
                "Size: 3",
                "[Some(Edit)]",
                "[Some(Trash)]",
                "1 of 3, 6"
            ]
        );
        let mut numbers = made(r#"{"entries":"others","empty":"none"}"#);
        assert_eq!(texts(&numbers), ["X=", "[AddSome(Plus)]", "none"]);
        write(&mut numbers, "X=", "4");
        press(&mut numbers, "[AddSome(Plus)]");
        let row = ["X: 4", "[Some(Edit)]", "[Some(Trash)]"];
        assert_eq!(texts(&numbers)[2..], row);
    }

    #[test]
    fn a_new_row_takes_what_was_typed() {
        let mut made = made(ROWS);
        press(&mut made, "[AddSome(Plus)]");
        assert_eq!(texts(&made).len(), 16, "nothing was typed");
        write(&mut made, "Name=", " four ");
        write(&mut made, "Size=", "x2,5");
        press(&mut made, "[AddSome(Plus)]");
        let now = texts(&made);
        assert_eq!(now[..2], ["Name=", "Size="]);
        assert_eq!(now[15..17], ["four? false", "Size: 2.5"]);
        assert_eq!(now.last().unwrap(), "1 of 4, 8.5");
        let size = id_of(&made, "Size=");
        for event in [Event::Less(size), Event::More(size), Event::More(size)] {
            made.handle(event);
        }
        press(&mut made, "[AddSome(Plus)]");
        assert_eq!(
            texts(&made)[19],
            "Size: 1? false",
            "a row without a name shows the rest"
        );
    }

    #[test]
    fn rows_are_ticked_corrected_and_removed() {
        let mut made = made(ROWS);
        press(&mut made, "one? false");
        assert_eq!(texts(&made).last().unwrap(), "2 of 3, 6");
        press(&mut made, "[Some(Edit)]");
        write(&mut made, "Name=one", "first");
        write(&mut made, "Size=1", "10.");
        assert_eq!(
            texts(&made)[3..6],
            ["Name=first", "Size=10.", "[DoneSome(Check)]"]
        );
        press(&mut made, "[DoneSome(Check)]");
        assert_eq!(texts(&made)[3..5], ["first? true", "Size: 10"]);
        press(&mut made, "[Some(Trash)]");
        assert_eq!(texts(&made)[3], "two? true");
        assert_eq!(texts(&made).last().unwrap(), "1 of 2, 5");
    }

    #[test]
    fn hidden_rows_cannot_be_changed() {
        let mut made = made(
            r#"{"entries":"rows","if":"!item.done","empty":"none"},{"button":"B","do":"rows.setAll({done: true})"},{"text":"{count(rows)}"}"#,
        );
        assert!(!texts(&made).contains(&"two? true".into()));
        let trash = id_of(&made, "[Some(Trash)]");
        press(&mut made, "[BNone]");
        assert!(texts(&made).contains(&"none".into()));
        made.handle(Event::Press(trash));
        assert_eq!(texts(&made).last().unwrap(), "3");
    }
}
