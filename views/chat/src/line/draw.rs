//! Draws the line and the conversation above it.

use alloc::string::String;
use evolos_elements::{
    flow::{At, Stop},
    font::Face,
    icon::Icon,
    paint::Rect,
    scene::{Button, Look},
    style::{
        AMBER, BESIDE, BODY, BUTTON, EDGE, GROUND, ICON, INSET, LINE, LIVING, MARGIN, MUTED, NEAR,
        RADIUS, RAISED, SMALL,
    },
};

use super::Places;
use crate::{
    app::{Action, App, View},
    automation::SAY_MORE,
    made::Origin,
    view::{COLUMN, Scene},
};

/// Below this width, there are only icons.
const NARROW: i32 = 640;
/// How many lines of text it shows while the conversation is open.
const MOST_ROWS: i32 = 5;
/// Around the button that sends.
const RIM: i32 = 4;

impl App {
    pub(crate) fn draw_line(&mut self, scene: &mut Scene, places: &Places) {
        let Some(mine) = places.line else {
            return;
        };
        scene.hit(mine, Action::Nothing);
        scene.fill(mine, 0, GROUND);
        let edge = if places.is_column {
            Rect { width: 1, ..mine }
        } else {
            Rect { height: 1, ..mine }
        };
        let covers = self.line.is_open && !places.is_column;
        scene.fill(edge, 0, if covers { EDGE } else { LINE });

        let is_narrow = mine.width < NARROW;
        let margin = if is_narrow { BESIDE } else { MARGIN };
        let width = COLUMN.min(mine.width - 2 * margin).max(1);
        let left = mine.x + (mine.width - width) / 2;
        let (is_open, changes) = (self.line.is_open, self.line.changes);
        let is_focused = self.focus == Some(Action::Write);
        let (status, is_warning) = self.status();
        let color = if is_warning { AMBER } else { MUTED };
        let small = |scene: &mut Scene, place, width| {
            scene.paragraph(place, SMALL, Face::Regular, color, &status, width)
        };
        let mut bottom = mine.bottom() - BESIDE;
        if is_open {
            bottom -= scene.measure(|scene| small(scene, (left, 0), width));
            small(scene, (left, bottom), width);
            bottom -= NEAR;
        }

        let toggle = if is_open {
            Button::new(Some(Action::ToggleLine), "", Look::Quiet).icon(Icon::Close)
        } else {
            let label = if is_narrow { "" } else { "Chat" };
            Button::new(Some(Action::ToggleLine), label, Look::Quiet).icon(Icon::Chat)
        };
        let toggle_width = scene.width_of(&toggle);
        let field_width = (width - toggle_width - NEAR).max(1);
        let before = INSET + if changes { ICON + NEAR } else { 0 };
        let text_width = (field_width - before - BUTTON - NEAR).max(1);
        let rows = if is_open {
            let room = (mine.height / 3 / BODY.1).clamp(1, MOST_ROWS);
            let rows = self.editor.fit(scene.fonts, text_width);
            i32::try_from(rows).unwrap_or(room).clamp(1, room)
        } else {
            1
        };
        let height = BUTTON + (rows - 1) * BODY.1;
        let field = Rect::new(left, bottom - height, field_width, height);
        scene.fill(field, RADIUS, RAISED);
        let edge = if is_focused { EDGE } else { LINE };
        scene.outline(field, RADIUS, edge, 1);
        scene.hit(field, Action::Write);
        scene.stops.push(Stop {
            action: Action::Write,
            area: field,
            clip: scene.clip,
        });
        if changes {
            let place = (field.x + INSET, field.y + (BUTTON - ICON) / 2);
            scene.icon(place, Icon::Edit, LIVING);
        }
        let text = Rect::new(
            field.x + before,
            field.y + (BUTTON - BODY.1) / 2,
            text_width,
            rows * BODY.1,
        );
        let is_camera = matches!(self.view, View::Made(Origin::Camera | Origin::Remote(_)));
        let of_net = self.words_that_fit(scene, text_width);
        let placeholder = if changes {
            "What should change?"
        } else if let Some(words) = &of_net {
            words
        } else if self.is_analysis_asking() {
            "Write your answer"
        } else if self.view == View::Analysis {
            "Say something about your device"
        } else if is_camera {
            "Write a message"
        } else {
            "Ask about this view"
        };
        scene.editor(text, &mut self.editor, placeholder, is_focused);
        let button = BUTTON - 2 * RIM;
        let place = (field.right() - RIM - button, field.bottom() - RIM - button);
        self.draw_send(scene, Rect::new(place.0, place.1, button, button));
        let place = At::new(field.right() + NEAR, field.bottom() - BUTTON, toggle_width);
        scene.buttons(place, &[toggle]);

        if is_open {
            let around = Rect {
                y: mine.y + 1,
                height: (field.y - BESIDE - mine.y - 1).max(0),
                ..mine
            };
            let area = Rect::new(left, around.y, width, around.height);
            scene.within(around, |scene| self.draw_conversation(scene, area));
        } else if self.hint.is_some() || is_focused {
            // Where the words go, or what became of them.
            let inner = width - 2 * INSET;
            let height = scene.measure(|scene| small(scene, (0, 0), inner)) + 2 * NEAR;
            // The buttons at the lower edge of these views stay free.
            let foot = match self.view {
                View::Analysis => self.analysis.foot,
                View::Automation => self.automation.foot(),
                _ => 0,
            };
            let y = (mine.y - foot - NEAR - height).max(places.view.y);
            let card = Rect::new(left, y, width, height);
            scene.hit(card, Action::Nothing);
            scene.fill(card, RADIUS, RAISED);
            scene.outline(card, RADIUS, EDGE, 1);
            small(scene, (card.x + INSET, card.y + NEAR), inner);
        }
    }

    /// In the view of Automation, the empty line says what can be done with the net.
    fn words_that_fit(&self, scene: &mut Scene, width: i32) -> Option<String> {
        let is_there = self.view == View::Automation;
        let mut words = is_there.then(|| self.words_for_net())?;
        let style = BODY.style(Face::Regular);
        words.find(|words| scene.fonts.width(style, words) <= width as f32)
    }

    fn draw_conversation(&mut self, scene: &mut Scene, area: Rect) {
        if !self.messages.is_empty() {
            return self.draw_messages(scene, area);
        }
        let text = if self.view == View::Made(Origin::Camera) {
            "The AI does not see the picture of the camera."
        } else if self.is_afar() {
            "The AI does not see the screen of another computer."
        } else if self.view == View::Automation {
            SAY_MORE
        } else if let View::Made(_) = self.view {
            "Ask about this view, or press Change and say what should be different."
        } else {
            "Ask about what you see here, or say which view you need."
        };
        let place = (area.x, area.y + BESIDE);
        scene.paragraph(place, BODY, Face::Regular, MUTED, text, area.width);
    }
}
