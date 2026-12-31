//! Elements of a view that are shown alone, somewhere else than the view.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    flow::At,
    paint::{Rect, Shape},
    scene::Scene,
    style::GROUND,
};
use evolos_protocol::{MAX_VIEW, ToView, ViewKind};

use super::Hosted;

/// For all of them together, in one message and in one picture.
const MOST_LETTERS: usize = 800;
const MOST_POINTS: i32 = 2_000_000;
/// The cell leaves less than this between two of them.
const BETWEEN: i32 = 16;

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Wanted {
    names: Vec<String>,
    width: i32,
    /// The highest that one of them may be.
    most: i32,
}

impl Wanted {
    fn height(&self) -> i32 {
        let count = self.names.len() as i32;
        count.saturating_mul(self.most.saturating_add(BETWEEN))
    }

    fn add(&mut self, name: &str, width: i32, most: i32) {
        if self.names.iter().any(|it| it == name) {
            return;
        }
        let letters: usize = self.names.iter().map(|name| name.len() + 2).sum();
        let mut next = self.clone();
        (next.width, next.most) = (width, most);
        next.names.push(name.into());
        let has_room = letters + name.len() <= MOST_LETTERS
            && next.height() <= MAX_VIEW as i32
            && next.height().saturating_mul(width) <= MOST_POINTS;
        if has_room {
            *self = next;
        }
    }
}

#[derive(Default)]
pub(super) struct Elements {
    /// What the last drawing asked for, until the cell knows.
    wanted: Option<Wanted>,
    shown: Wanted,
    /// Where they are in the picture: name, start and height.
    places: Vec<(String, i32, i32)>,
}

impl Elements {
    pub fn are_shown(&self) -> bool {
        !self.shown.names.is_empty()
    }

    pub fn place(&mut self, name: String, y: u32, height: u32) {
        if self.shown.names.contains(&name) {
            let number = |value: u32| value.min(MAX_VIEW) as i32;
            self.places.retain(|(known, ..)| *known != name);
            self.places.push((name, number(y), number(height)));
        }
    }
}

impl Hosted {
    /// Whatever is not asked for in this drawing is no longer needed.
    pub fn begin_drawing(&mut self) {
        self.elements.wanted = Some(Wanted::default());
    }

    /// For a drawing that nobody sees. [`Hosted::restore_wanted`] belongs after it.
    pub fn keep_wanted(&mut self) -> Option<Wanted> {
        self.elements.wanted.take()
    }

    pub fn restore_wanted(&mut self, wanted: Option<Wanted>) {
        self.elements.wanted = wanted;
    }

    /// Draws an own element of the view alone, at most this high, and returns
    /// its height. Nothing until its cell has drawn it.
    pub fn draw_element<A: Copy + PartialEq>(
        &mut self,
        name: &str,
        scene: &mut Scene<A>,
        at: At,
        most: i32,
    ) -> Option<i32> {
        if self.kind != ViewKind::Made || self.is_over() || at.width <= 0 || most <= 0 {
            return None;
        }
        let wanted = self.elements.wanted.get_or_insert_default();
        wanted.add(name, at.width, most);
        if self.elements.shown.width != at.width {
            return None;
        }
        let mut places = self.elements.places.iter();
        let &(_, y, height) = places.find(|(known, ..)| known == name)?;
        let mut pixels = self.picture?;
        pixels.change = self.changes;
        let height = height.min(most);
        let place = (at.x, at.y - y);
        scene.within(Rect::new(at.x, at.y, at.width, height), |scene| {
            scene.draw(Shape::Picture { place, pixels });
        });
        Some(height)
    }

    /// Tells the cell what the last drawing asked for.
    pub(super) fn show_elements(&mut self) {
        let Some(wanted) = self.elements.wanted.take() else {
            return;
        };
        if wanted == self.elements.shown {
            if self.elements.are_shown() && core::mem::take(&mut self.is_new) {
                self.tell(ToView::Shown);
            }
            return;
        }
        self.picture = None;
        self.is_new = false;
        self.elements.places.clear();
        self.tell(ToView::Parts {
            names: wanted.names.clone(),
            height: wanted.most as u32,
            ground: GROUND,
        });
        self.area = Rect::new(0, 0, wanted.width, wanted.height());
        if !wanted.names.is_empty() {
            self.tell(ToView::Size {
                width: self.area.width as u32,
                height: self.area.height as u32,
            });
        }
        self.elements.shown = wanted;
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::memory, *};
    use alloc::{format, vec};
    use core::time::Duration;
    use evolos_elements::font::Fonts;
    use evolos_protocol::{Area, FromView};

    fn draws(view: &mut Hosted, names: &[String]) -> Vec<Option<i32>> {
        view.begin_drawing();
        let mut fonts = Fonts::new();
        let mut scene = Scene::<()>::new(&mut fonts, Rect::new(0, 0, 200, 9000));
        let mut draw = |name| view.draw_element(name, &mut scene, At::new(7, 50, 100), 40);
        names.iter().map(|name| draw(name)).collect()
    }

    fn running() -> Hosted {
        let mut view = Hosted::new(ViewKind::Made, "", false);
        view.start(1, Duration::ZERO);
        view.take_messages();
        view
    }

    #[test]
    fn an_element_comes_from_the_picture_of_the_cell() {
        let mut view = running();
        let names = ["dot".into(), "line".into()];
        assert_eq!(draws(&mut view, &names), [None, None]);
        view.show_elements();
        let told = view.take_messages();
        let [
            ToView::Parts { names: asked, .. },
            ToView::Size { width, height },
        ] = &told[..]
        else {
            panic!("{told:?}")
        };
        assert_eq!((&asked[..], *width, *height), (&names[..], 100, 112));
        for (name, y) in [("dot", 0), ("line", 48), ("other", 0)] {
            let (name, height) = (name.into(), 900);
            view.event(FromView::Part { name, y, height });
        }
        view.give_memory(memory(100, 112));
        view.set_visible(true);
        let area = Area {
            x: 0,
            y: 0,
            width: 100,
            height: 112,
        };
        view.event(FromView::Drawn {
            width: 100,
            height: 112,
            area,
        });
        view.take_messages();
        assert_eq!(draws(&mut view, &names), [Some(40), Some(40)]);
        view.show_elements();
        assert_eq!(view.take_messages(), [ToView::Shown]);

        assert_eq!(draws(&mut view, &[]), []);
        view.show_elements();
        let told = view.take_messages();
        assert!(matches!(&told[..], [ToView::Parts { names, .. }] if names.is_empty()));
        view.view(Rect::new(0, 0, 10, 10));
        let expected = ToView::Size {
            width: 10,
            height: 10,
        };
        assert_eq!(view.take_messages(), [expected]);
    }

    #[test]
    fn many_elements_fit_into_one_message() {
        let mut view = running();
        let names: Vec<String> = (0..64).map(|i| format!("{i:040}")).collect();
        assert_eq!(draws(&mut view, &names), vec![None; 64]);
        view.show_elements();
        let told = view.take_messages();
        let ToView::Parts { names, .. } = &told[0] else {
            panic!("{told:?}")
        };
        assert!(names.len() > 10 && names.concat().len() <= MOST_LETTERS);
    }
}
