//! Rows that are shown one after the other.

use alloc::{format, string::String, vec, vec::Vec};
use evolos_views::description::{ButtonLook, Expression, Icon, Text};

use crate::{
    Id, Made,
    calculate::Steps,
    tree::{Node, Shown, Writer, button},
};

const PREVIOUS: u8 = 1;
const REVEAL: u8 = 2;
const NEXT: u8 = 3;

impl Writer<'_> {
    pub fn slides(
        &self,
        (list, filter): (usize, Option<&Expression>),
        (front, back): (&Text, Option<&Text>),
        empty: &Text,
        id: Id,
    ) -> Shown {
        let rows: Vec<Self> = self.rows(list, filter).collect();
        let at = self.made.chosen(id).min(rows.len().saturating_sub(1));
        let Some(row) = rows.get(at) else {
            return Shown::Note(self.evaluator.text(empty));
        };
        let node = |what| Node { id, what };
        let mut nodes = vec![
            node(Shown::Note(format!("{} of {}", at + 1, rows.len()))),
            node(Shown::Heading(row.evaluator.text(front))),
        ];
        let is_revealed = self.made.chosen(id.part(REVEAL)) == 1;
        if is_revealed && let Some(back) = back {
            nodes.push(node(Shown::Text(row.evaluator.text(back))));
        }
        let mut add =
            |part, label, look, icon| nodes.push(button(id.part(part), label, look, icon));
        if rows.len() > 1 {
            add(PREVIOUS, "Back", ButtonLook::Normal, Some(Icon::Left));
            add(NEXT, "Next", ButtonLook::Normal, Some(Icon::Right));
        }
        if back.is_some() {
            let label = if is_revealed { "Hide" } else { "Show" };
            add(REVEAL, label, ButtonLook::Main, None);
        }
        Shown::Card {
            title: String::new(),
            content: nodes,
        }
    }
}

impl Made {
    pub(crate) fn press_slides(
        &mut self,
        list: usize,
        filter: Option<&Expression>,
        id: Id,
        steps: &Steps,
    ) {
        let writer = Writer {
            made: self,
            evaluator: self.evaluator(None, steps),
            key: 0,
        };
        let count = writer.rows(list, filter).count();
        let whole = id.part(0);
        let at = self.chosen(whole).min(count.saturating_sub(1));
        let new = match id.part {
            REVEAL => return self.choose(id, 1 - self.chosen(id).min(1)),
            PREVIOUS => at.checked_sub(1).unwrap_or(count.saturating_sub(1)),
            NEXT if at + 1 < count => at + 1,
            NEXT => 0,
            _ => return,
        };
        self.choose(whole, new);
        self.choose(id.part(REVEAL), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, tests::made};

    fn press(made: &mut Made, part: u8) {
        made.handle(Event::Press(Id {
            element: 0,
            row: 0,
            part,
        }));
    }

    /// The texts and labels of the slide.
    fn seen(made: &Made) -> Vec<String> {
        let tree = made.tree();
        let nodes = match &tree[0].what {
            Shown::Card { content, .. } => content.iter().collect(),
            _ => vec![&tree[0]],
        };
        let text = |node: &Node| match &node.what {
            Shown::Note(text) | Shown::Heading(text) | Shown::Text(text) => text.clone(),
            Shown::Button { label, .. } => label.clone(),
            other => panic!("{other:?}"),
        };
        nodes.into_iter().map(text).collect()
    }

    #[test]
    fn one_row_after_the_other_and_around() {
        let mut made = made(r#"{"slides":"rows","front":"{item.name}","back":"{item.size}!"}"#);
        assert_eq!(seen(&made), ["1 of 3", "one", "Back", "Next", "Show"]);
        press(&mut made, REVEAL);
        assert_eq!(seen(&made), ["1 of 3", "one", "1!", "Back", "Next", "Hide"]);
        press(&mut made, NEXT);
        assert_eq!(seen(&made)[..3], ["2 of 3", "two", "Back"], "hidden again");
        for (part, expected) in [
            (NEXT, "three"),
            (NEXT, "one"),
            (PREVIOUS, "three"),
            (PREVIOUS, "two"),
        ] {
            press(&mut made, part);
            assert_eq!(seen(&made)[1], expected);
        }
    }

    #[test]
    fn it_follows_the_list() {
        let mut made = made(
            r#"{"slides":"rows","if":"!item.done","front":"{item.name}","empty":"none"},{"button":"B","do":"rows.remove(item.size > 1)"},{"button":"C","do":"rows.clear()"}"#,
        );
        press(&mut made, NEXT);
        assert_eq!(seen(&made), ["2 of 2", "three", "Back", "Next"]);
        let button = |element| Id {
            element,
            row: 0,
            part: 0,
        };
        made.handle(Event::Press(button(1)));
        assert_eq!(seen(&made), ["1 of 1", "one"]);
        made.handle(Event::Press(button(2)));
        for part in 0..5 {
            press(&mut made, part);
            assert_eq!(seen(&made), ["none"]);
        }
    }
}
