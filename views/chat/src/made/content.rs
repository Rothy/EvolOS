//! What an open view shows: drawn by the chat, or by a cell of its own.

use alloc::{
    boxed::Box,
    string::{String, ToString},
    vec::Vec,
};
use evolos_actions::Layout;
use evolos_elements::{
    flow::At,
    font::Fonts,
    paint::{Item, Rect},
    scene::Scene,
};
use evolos_made::Screen;
use evolos_protocol::Key;
use evolos_setup::keyboard;
use evolos_views::description::Value;

use crate::hosted::Hosted;

pub(crate) enum Content {
    Here(Box<Screen>),
    Cell(Box<Hosted>),
}

impl Content {
    pub fn title(&self) -> &str {
        match self {
            Content::Here(screen) => screen.title(),
            Content::Cell(view) => &view.title,
        }
    }

    pub fn icon(&self) -> &str {
        match self {
            Content::Here(screen) => screen.icon(),
            Content::Cell(view) => &view.icon,
        }
    }

    pub fn problem(&self) -> Option<String> {
        match self {
            Content::Here(screen) => screen.problem().map(ToString::to_string),
            Content::Cell(view) => (!view.problem.is_empty()).then(|| view.problem.clone()),
        }
    }

    pub fn values(&self) -> Vec<Value> {
        match self {
            Content::Here(screen) => screen.values(),
            Content::Cell(_) => Vec::new(),
        }
    }

    pub fn draw_element<A: Copy + PartialEq>(
        &mut self,
        name: &str,
        scene: &mut Scene<A>,
        at: At,
        most: i32,
    ) -> Option<i32> {
        match self {
            Content::Here(screen) => screen.draw_element(name, scene, at, most),
            Content::Cell(_) => None,
        }
    }

    pub fn view(&mut self, fonts: &mut Fonts, area: Rect) -> Vec<Item> {
        match self {
            Content::Here(screen) => screen.view(fonts, area),
            Content::Cell(view) => view.view(area),
        }
    }

    /// What it shows, for a model.
    pub fn in_words(&mut self) -> String {
        match self {
            Content::Here(screen) => screen.in_words(),
            Content::Cell(_) => String::new(),
        }
    }

    pub fn use_element(&mut self, name: &str, value: Option<&str>) -> Result<String, String> {
        match self {
            Content::Here(screen) => screen.use_element(name, value),
            Content::Cell(_) => Err("This view can only be read.".into()),
        }
    }

    pub fn open(&mut self) {
        if let Content::Here(screen) = self {
            screen.open();
        }
    }

    pub fn leave(&mut self) {
        match self {
            Content::Here(screen) => screen.leave(),
            Content::Cell(view) => view.leave(),
        }
    }

    /// Returns whether the button went down in it.
    pub fn point(&mut self, fonts: &mut Fonts, place: (i32, i32), button: bool) -> bool {
        match self {
            Content::Here(screen) => screen.point(fonts, place, button),
            Content::Cell(view) => view.point(place, button),
        }
    }

    pub fn wheel(&mut self, steps: i32) {
        match self {
            Content::Here(screen) => screen.wheel(steps),
            Content::Cell(view) => view.wheel(steps),
        }
    }

    pub fn key(&mut self, fonts: &mut Fonts, key: Key, layout: Layout) -> bool {
        match self {
            Content::Here(screen) => screen.key(fonts, key, keyboard::edit(layout, key)),
            Content::Cell(view) => view.key(key, keyboard::letter(layout, key)),
        }
    }

    /// Returns whether the focus is still in it.
    pub fn step(&mut self, forward: bool) -> bool {
        match self {
            Content::Here(screen) => screen.step(forward),
            Content::Cell(view) => view.step(forward),
        }
    }
}
