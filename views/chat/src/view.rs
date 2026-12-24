//! Arranges the elements of the chat.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use evolos_actions::{Call, Layout};
use evolos_protocol::{Addressing, CellInfo, CellState, End, RemoteModel, Speed};

use evolos_elements::{
    font::{Face, is_visible},
    layout::{plain, rich},
    paint::{Item, Rect},
    scene::{Look, Scene as AnyScene},
    style::{
        AMBER, BODY, BUTTON, EDGE, GROUND, HEADING, LINE, LIVING, MARGIN, MUTED, ON_PINK, PINK,
        RAISED, RAISED_MORE, SMALL, TEXT, TITLE, VEIL,
    },
};

use crate::{
    app::{Action, App, Author, Message, Model, Panel, Question, STARTERS},
    editor::cursor_line,
    hardware::{self, THIS_PC},
    models::{self, Standing},
    network::{self, Mood},
    wish::layout_name,
};

type Scene<'a> = AnyScene<'a, Action>;

const HEADER: i32 = 56;
const COLUMN: i32 = 760;
const PANEL: i32 = 420;
const MESSAGE_GAP: i32 = 24;
const MODEL_ROW: i32 = 60;
const CELL_ROW: i32 = 60;

impl App {
    /// On a narrow screen, the panel hides the chat.
    pub(crate) fn is_covered(&self) -> bool {
        self.panel.is_some() && self.size.0 < PANEL + 480
    }

    pub fn view(&mut self) -> Vec<Item> {
        let whole = Rect::new(0, 0, self.size.0, self.size.1);
        let mut fonts = core::mem::take(&mut self.fonts);
        let mut scene = Scene {
            fonts: &mut fonts,
            items: Vec::new(),
            hits: Vec::new(),
            clip: whole,
            focus: self.focus,
            hover: self.hover,
            pressed: self.pressed,
        };
        scene.fill(whole, 0, GROUND);

        let panel = self.panel.map(|_| {
            let wide = if self.is_covered() {
                whole.width
            } else {
                PANEL
            };
            Rect::new(whole.width - wide, HEADER, wide, whole.height - HEADER)
        });
        let free = panel.map_or(whole.width, |panel| {
            if panel.x == 0 { whole.width } else { panel.x }
        });
        let width = COLUMN.min(free - 2 * MARGIN).max(1);
        let x = ((whole.width - width) / 2)
            .min(free - MARGIN - width)
            .max(0);

        self.draw_header(&mut scene, whole);
        let bottom = self.composer_top(&mut scene, whole, width);
        let content = Rect::new(x, HEADER, width, (bottom - HEADER).max(0));
        if self.messages.is_empty() {
            self.draw_welcome(&mut scene, content);
        } else {
            self.draw_messages(&mut scene, content);
        }
        self.draw_composer(
            &mut scene,
            Rect::new(x, bottom, width, whole.height - bottom),
        );
        if let Some(panel) = panel {
            if self.is_covered() {
                scene.hits.retain(|(area, _)| area.y < HEADER);
            }
            self.draw_panel(&mut scene, panel);
        }
        if let Some(question) = self.question {
            self.draw_question(&mut scene, whole, question);
        }

        let Scene { items, hits, .. } = scene;
        self.fonts = fonts;
        self.hits = hits;
        if let Some(focus) = self.focus
            && !self.hits.iter().any(|&(_, action)| action == focus)
        {
            self.focus = None;
        }
        items
    }

    fn draw_header(&mut self, scene: &mut Scene, whole: Rect) {
        let y = (HEADER - BUTTON) / 2;
        let map = Rect::new(MARGIN, y + 5, 44, 26);
        let area = Rect::new(MARGIN - 10, y, 137, BUTTON);
        let hover = scene.active(area, 10, Action::ToggleCells);
        if hover || matches!(self.panel, Some(Panel::Cells(_) | Panel::Hardware)) {
            scene.fill(area, 10, RAISED_MORE);
        }
        draw_map(scene, &self.cells, map, 3, None);
        let place = (map.right() + 12, y + 5);
        scene.text(place, BODY, Face::Bold, TEXT, "EvolOS");

        let layout = if whole.width < 700 {
            layout_name(self.layout).to_string()
        } else {
            format!("Keyboard: {}", layout_name(self.layout))
        };
        let (network, color) = match &self.network {
            None => ("Network", MUTED),
            Some(state) => {
                let color = match network::mood(state.stage) {
                    Mood::Good => LIVING,
                    Mood::Busy => MUTED,
                    Mood::Problem => AMBER,
                };
                (network::label(state.stage), color)
            }
        };
        let buttons = [
            (Action::NewChat, "New chat"),
            (Action::ToggleNetwork, network),
            (Action::NextLayout, layout.as_str()),
            (Action::Power, "Shut down"),
        ];
        const DOT: i32 = 8;
        let widths = buttons.map(|(action, label)| {
            let dot = i32::from(action == Action::ToggleNetwork) * (DOT + 8);
            scene.button_width(label) + dot
        });
        let mut x = whole.width - MARGIN + 14 - widths.iter().sum::<i32>();
        self.draw_writer(scene, area.right() + 6, x - 12);
        for ((action, label), width) in buttons.into_iter().zip(widths) {
            if action == Action::ToggleNetwork {
                let area = Rect::new(x, y, width, BUTTON);
                let hover = scene.active(area, 10, action);
                if hover || self.panel == Some(Panel::Network) {
                    scene.fill(area, 10, RAISED_MORE);
                }
                let dot = Rect::new(x + 14, y + (BUTTON - DOT) / 2, DOT, DOT);
                scene.fill(dot, DOT / 2, color);
                let place = (dot.right() + 8, y + (BUTTON - BODY.1) / 2);
                scene.text(place, BODY, Face::Regular, TEXT, label);
            } else {
                scene.button((x, y), action, label, Look::Quiet);
            }
            x += width;
        }
        scene.fill(Rect::new(0, HEADER - 1, whole.width, 1), 0, LINE);
    }

    /// The button that names who answers.
    fn draw_writer(&self, scene: &mut Scene, left: i32, right: i32) {
        const ARROW: i32 = 10;
        const LEAST: i32 = 80;
        if right - left < LEAST {
            return;
        }
        let name = match (&self.models.writer, &self.model) {
            (Some(model), _) => &model.name,
            (None, Model::Unavailable(_)) => "No model",
            (None, _) if self.model_name.is_empty() => "Model",
            (None, _) => &self.model_name,
        };
        let room = (right - left - 28 - ARROW - 8).min(300);
        let label = scene.shortened(BODY, Face::Regular, name, room);
        let width = scene.button_width(&label) + ARROW + 8;
        let area = Rect::new(left, (HEADER - BUTTON) / 2, width, BUTTON);
        let hover = scene.active(area, 10, Action::ToggleModels);
        if hover || self.panel == Some(Panel::Models) {
            scene.fill(area, 10, RAISED_MORE);
        }
        let place = (area.x + 14, area.y + (BUTTON - BODY.1) / 2);
        scene.text(place, BODY, Face::Regular, TEXT, &label);
        let (x, y) = (area.right() - 14 - ARROW, area.y + BUTTON / 2 - 2);
        scene.line((x, y), (x + ARROW / 2, y + 5), 2, MUTED);
        scene.line((x + ARROW / 2, y + 5), (x + ARROW, y), 2, MUTED);
    }

    fn draw_welcome(&mut self, scene: &mut Scene, area: Rect) {
        let has_model = !matches!(self.model, Model::Unavailable(_));
        let name = if self.model_name.is_empty() {
            "a language model".to_string()
        } else {
            format!("{}, a language model", self.model_name)
        };
        let mut title = "Nothing you write leaves this PC";
        let text = if let Some(RemoteModel { server, name }) = &self.models.writer {
            title = "Nothing you write leaves your network";
            format!(
                "You are talking to {name} on {}. If it is out of reach, another model takes over.",
                server.ip()
            )
        } else if has_model {
            format!(
                "You are talking to {name}. It runs in a cell of its own and reaches neither \
                 the network nor your files nor the hardware."
            )
        } else {
            "EvolOS also runs without a language model. Put one on the stick, or use one on \
             another computer in your network."
                .to_string()
        };
        let find = (Action::Run(Call::FindModels(None)), "Find models");
        let starters: Vec<(Action, &str)> = if has_model {
            let starters = STARTERS.iter().enumerate();
            starters
                .map(|(index, text)| (Action::Starter(index), *text))
                .collect()
        } else {
            vec![find]
        };
        let title = plain(scene.fonts, title, TITLE, Face::Bold, area.width);
        let text = plain(scene.fonts, &text, BODY, Face::Regular, area.width.min(640));
        const ROW: i32 = 44;
        let height = title.height + 10 + text.height + 28 + starters.len() as i32 * (ROW + 8);
        let mut y = area.y + ((area.height - height) * 2 / 5).max(12);

        let whole = scene.clip;
        scene.clip = Rect::new(0, area.y, whole.width, area.height);
        scene.page(&title, (area.x, y), TEXT);
        y += title.height + 10;
        scene.page(&text, (area.x, y), MUTED);
        y += text.height + 28;
        for (action, label) in starters {
            let row = Rect::new(area.x, y, area.width.min(420), ROW);
            scene.button_in(row, action, label, Look::Filled);
            y += ROW + 8;
        }
        scene.clip = whole;
    }

    fn draw_messages(&mut self, scene: &mut Scene, area: Rect) {
        const BUBBLE_X: i32 = 18;
        const BUBBLE_Y: i32 = 11;
        let bubble_limit = (area.width * 4 / 5 - 2 * BUBBLE_X).max(1);
        let last = self.messages.len() - 1;
        let answering = self.is_answering();
        let calling = answering && self.is_calling();
        let mut heights = Vec::with_capacity(self.messages.len());
        for (index, message) in self.messages.iter_mut().enumerate() {
            let limit = match message.author {
                Author::User => bubble_limit,
                _ => area.width,
            };
            let current = matches!(message.page, Some((width, _)) if width == limit);
            if !current {
                let page = match message.author {
                    Author::Model if index == last && calling => rich(scene.fonts, "", limit),
                    Author::Model => rich(scene.fonts, &message.text, limit),
                    Author::User => plain(scene.fonts, &message.text, BODY, Face::Regular, limit),
                    Author::Notice => {
                        plain(scene.fonts, &message.text, SMALL, Face::Regular, limit)
                    }
                };
                message.page = Some((limit, page));
            }
            let mut height = message.page.as_ref().map_or(0, |(_, page)| page.height);
            if message.author == Author::User {
                height += 2 * BUBBLE_Y;
            }
            if footnote(
                message,
                (index == last && answering).then_some(&self.model),
                self.models.writer.as_ref(),
                calling,
            )
            .is_some()
            {
                height += SMALL.1 + 8;
            }
            heights.push(height);
        }
        let content = heights
            .iter()
            .map(|height| height + MESSAGE_GAP)
            .sum::<i32>()
            + MESSAGE_GAP;
        self.scroll.fit(content, area.height);

        let whole = scene.clip;
        scene.clip = Rect::new(0, area.y, whole.width, area.height);
        let mut y = area.y + MESSAGE_GAP - self.scroll.top;
        for (index, (message, height)) in self.messages.iter().zip(heights).enumerate() {
            let next = y + height + MESSAGE_GAP;
            if next < area.y || y > area.bottom() {
                y = next;
                continue;
            }
            let Some((_, page)) = &message.page else {
                continue;
            };
            match message.author {
                Author::User => {
                    let width = page.width + 2 * BUBBLE_X;
                    let bubble = Rect::new(area.right() - width, y, width, height);
                    scene.fill(bubble, 18, RAISED_MORE);
                    scene.page(page, (bubble.x + BUBBLE_X, y + BUBBLE_Y), TEXT);
                }
                Author::Model => scene.page(page, (area.x, y), TEXT),
                Author::Notice => scene.page(page, (area.x, y), AMBER),
            }
            if let Some(note) = footnote(
                message,
                (index == last && answering).then_some(&self.model),
                self.models.writer.as_ref(),
                calling,
            ) {
                let place = (area.x, y + height - SMALL.1);
                scene.text(place, SMALL, Face::Regular, MUTED, &note);
            }
            y = next;
        }
        if self.scroll.top < self.scroll.limit {
            let label = "Jump to latest";
            let width = scene.button_width(label);
            let place = (
                area.x + (area.width - width) / 2,
                area.bottom() - BUTTON - 10,
            );
            let rect = Rect::new(place.0, place.1, width, BUTTON);
            scene.fill(rect, 10, GROUND);
            scene.button_in(rect, Action::Latest, label, Look::Outlined);
        }
        scene.clip = whole;
    }

    const FIELD_PADDING: i32 = 12;
    const STATUS: i32 = 34;

    fn composer_top(&mut self, scene: &mut Scene, whole: Rect, width: i32) -> i32 {
        let inner = (width - 2 * Self::FIELD_PADDING - BUTTON - 16).max(1);
        self.field.text.width = inner;
        core::mem::swap(&mut self.fonts, scene.fonts);
        let lines = self.field_lines().1;
        core::mem::swap(&mut self.fonts, scene.fonts);
        let room = ((whole.height - HEADER) / 3 / BODY.1).clamp(1, 8) as usize;
        let shown = lines.len().min(room);
        let line = cursor_line(&lines, self.editor.cursor());
        let last_start = lines.len() - shown;
        self.field.skipped = self
            .field
            .skipped
            .clamp((line + 1).saturating_sub(shown), line)
            .min(last_start);
        let height = shown as i32 * BODY.1;
        self.field.text.height = height;
        whole.height - Self::STATUS - height - 2 * Self::FIELD_PADDING
    }

    fn draw_composer(&mut self, scene: &mut Scene, area: Rect) {
        let height = self.field.text.height;
        let field = Rect::new(area.x, area.y, area.width, height + 2 * Self::FIELD_PADDING);
        scene.fill(field, 16, RAISED);
        let edge = if self.focus.is_none() { EDGE } else { LINE };
        scene.outline(field, 16, edge, 1);
        scene.hit(field, Action::Write);

        let text = Rect {
            x: field.x + 18,
            y: field.y + Self::FIELD_PADDING,
            width: self.field.text.width,
            height,
        };
        self.field.text = text;
        if self.editor.letters().is_empty() {
            let place = (text.x + 6, text.y);
            scene.text(place, BODY, Face::Regular, MUTED, "Write a message");
        }
        core::mem::swap(&mut self.fonts, scene.fonts);
        let (letters, lines) = self.field_lines();
        core::mem::swap(&mut self.fonts, scene.fonts);
        let cursor = self.editor.cursor();
        let cursor_line = cursor_line(&lines, cursor);
        let whole = scene.clip;
        scene.clip = text.grown(3).intersection(whole);
        let shown = (height / BODY.1) as usize;
        let visible = lines
            .iter()
            .enumerate()
            .skip(self.field.skipped)
            .take(shown);
        for (row, (index, line)) in visible.enumerate() {
            let y = text.y + row as i32 * BODY.1;
            let part: String = letters[line.clone()]
                .iter()
                .map(|(letter, _)| letter)
                .collect();
            scene.text((text.x, y), BODY, Face::Regular, TEXT, &part);
            if index == cursor_line && self.focus.is_none() {
                let before = letters[line.start..cursor].iter().map(|(_, width)| width);
                let x = text.x + libm::roundf(before.sum::<f32>()) as i32;
                scene.fill(Rect::new(x.min(text.right()), y + 3, 2, 20), 0, LIVING);
            }
        }
        scene.clip = whole;

        let button = Rect::new(
            field.right() - BUTTON - 7,
            field.bottom() - BUTTON - 7,
            BUTTON,
            BUTTON,
        );
        let (x, y) = (button.x + BUTTON / 2, button.y + BUTTON / 2);
        if self.is_answering() {
            let hover = scene.active(button, 10, Action::Stop);
            scene.fill(button, 10, if hover { TEXT } else { PINK });
            scene.fill(Rect::new(x - 6, y - 6, 12, 12), 2, ON_PINK);
        } else {
            let ready = self.can_send();
            let hover = ready && scene.active(button, 10, Action::Send);
            let (color, arrow) = match (ready, hover) {
                (false, _) => (RAISED_MORE, EDGE),
                (true, false) => (PINK, ON_PINK),
                (true, true) => (TEXT, ON_PINK),
            };
            scene.fill(button, 10, color);
            scene.line((x, y + 8), (x, y - 7), 2, arrow);
            scene.line((x, y - 7), (x - 6, y - 1), 2, arrow);
            scene.line((x, y - 7), (x + 6, y - 1), 2, arrow);
        }

        let (status, warning) = self.status();
        let place = (field.x + 2, field.bottom() + 6);
        let color = if warning { AMBER } else { MUTED };
        scene.text(place, SMALL, Face::Regular, color, &status);
    }

    fn draw_panel(&mut self, scene: &mut Scene, area: Rect) {
        self.panel_area = area;
        let whole = scene.clip;
        scene.fill(area, 0, RAISED);
        scene.fill(Rect::new(area.x, area.y, 1, area.height), 0, LINE);
        scene.hit(area, Action::Nothing);
        scene.clip = area;
        let left = area.x + 24;
        let width = (area.width - 48).max(1);
        let start = area.y + 18 - self.panel_scroll.top;
        let mut y = start;

        let title = match self.panel {
            Some(Panel::Network) => "Network",
            Some(Panel::Models) => "Models",
            Some(Panel::Hardware) => "Hardware",
            _ => "Cells",
        };
        scene.text((left, y + 2), HEADING, Face::Bold, TEXT, title);
        let close = scene.button_width("Close");
        let place = (area.right() - 24 - close + 14, y);
        scene.button(place, Action::ClosePanel, "Close", Look::Quiet);
        y += 42;
        y = match self.panel {
            Some(Panel::Network) => self.draw_network(scene, (left, y), width),
            Some(Panel::Models) => self.draw_models(scene, (left, y), width),
            Some(Panel::Hardware) => self.draw_hardware(scene, (left, y), width),
            Some(Panel::Cells(selected)) => self.draw_cells(scene, (left, y), width, selected),
            None => y,
        };
        self.panel_scroll.fit(y + 18 - start, area.height - 18);
        scene.clip = whole;
    }

    /// Returns the lower edge.
    fn draw_network(&self, scene: &mut Scene, (left, mut y): (i32, i32), width: i32) -> i32 {
        let Some(state) = &self.network else {
            let text = "The network is starting";
            return y + scene.paragraph((left, y), BODY, Face::Bold, TEXT, text, width);
        };
        let headline = network::headline(state);
        y += scene.paragraph((left, y), BODY, Face::Bold, TEXT, headline, width) + 4;
        if let Some(advice) = network::advice(state) {
            y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, &advice, width) + 6;
        }
        y += 8;
        if self.can_check() {
            let place = (left, y);
            let check = scene.button(place, Action::CheckNetwork, "Check again", Look::Outlined);
            if !state.automatic {
                let place = (left + check + 10, y);
                let label = "Automatic address";
                scene.button(
                    place,
                    Action::Run(Call::SetAddress(Addressing::Automatic)),
                    label,
                    Look::Outlined,
                );
            }
            y += BUTTON + 18;
        }
        let details = network::details(state);
        if !details.is_empty() {
            scene.fill(Rect::new(left, y, width, 1), 0, LINE);
            y += 14;
        }
        for (name, value) in details {
            y += draw_fact(scene, (left, y), width, name, &value);
        }
        if let Some(probe) = self.probe {
            y += draw_fact(scene, (left, y), width, "GitHub", network::probe(probe));
        }
        y
    }

    /// Returns the lower edge.
    fn draw_models(&self, scene: &mut Scene, (left, mut y): (i32, i32), width: i32) -> i32 {
        let chosen = self.models.chosen();
        let text = if chosen.is_empty() {
            "Let a stronger model on another computer in your network answer. If it is out of \
             reach, this PC takes over."
        } else {
            "The first one answers. If it is out of reach, the next one takes over."
        };
        y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, text, width) + 14;
        for (index, model, standing) in chosen {
            let remove = scene.button_width("Remove");
            let place = (left + width - remove, y + (MODEL_ROW - BUTTON) / 2);
            let row = Rect::new(left, y, width - remove - 6, MODEL_ROW);
            let ip = model.server.ip();
            let (dot, text) = match standing {
                Standing::Answers => (Some(LIVING), format!("{ip}, answers now")),
                Standing::OutOfReach => (Some(AMBER), format!("{ip}, out of reach")),
                Standing::Waits => (None, ip.to_string()),
            };
            draw_model(scene, row, Action::UseModel(index), dot, &model.name, &text);
            let remove = Action::RemoveModel(index);
            scene.button(place, remove, "Remove", Look::Quiet);
            y += MODEL_ROW + 4;
        }
        let (name, text) = match &self.model {
            Model::Unavailable(_) => ("No model", "This PC"),
            _ if self.model_name.is_empty() => ("Model", "This PC"),
            _ if self.models.writer.is_none() => (self.model_name.as_str(), "This PC, answers now"),
            _ => (self.model_name.as_str(), "This PC"),
        };
        let dot = text.ends_with("now").then_some(LIVING);
        let row = Rect::new(left, y, width, MODEL_ROW);
        draw_model(scene, row, Action::UseThisPc, dot, name, text);
        y += MODEL_ROW + 14;

        scene.fill(Rect::new(left, y, width, 1), 0, LINE);
        y += 14;
        let others = self.models.others();
        let gap = if others.is_empty() { 0 } else { 10 };
        if !others.is_empty() {
            let title = "Found in your network";
            scene.text((left, y), BODY, Face::Bold, TEXT, title);
            y += BODY.1 + 6;
        }
        for (index, model) in others {
            let row = Rect::new(left, y, width, MODEL_ROW);
            let place = model.server.ip().to_string();
            draw_model(
                scene,
                row,
                Action::UseModel(index),
                None,
                &model.name,
                &place,
            );
            y += MODEL_ROW + 4;
        }
        y += gap;
        let headline = if self.models.is_busy() {
            Some(("Looking for models".into(), ""))
        } else if self.can_find() {
            self.models.outcome.map(models::explain)
        } else {
            let text = "This PC is not connected to a network";
            Some((text.into(), "Open Network at the top right to see why."))
        };
        if let Some((headline, advice)) = headline {
            y += scene.paragraph((left, y), BODY, Face::Bold, TEXT, &headline, width) + 4;
            y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, advice, width) + 14;
        }
        if self.can_find() {
            let find = Action::Run(Call::FindModels(None));
            scene.button((left, y), find, "Find models", Look::Outlined);
            y += BUTTON + 14;
            let text = format!("Or ask one computer. Write: {}", models::EXAMPLE);
            y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, &text, width);
        }
        y
    }

    /// Returns the lower edge.
    fn draw_cells(
        &self,
        scene: &mut Scene,
        (left, mut y): (i32, i32),
        width: i32,
        selected: usize,
    ) -> i32 {
        let text = "Every part of EvolOS runs in a cell of its own and reaches only what it is \
                    connected to. If one crashes, the others go on and it starts again.";
        y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, text, width) + 14;

        let map = Rect::new(left, y, width.min(420), map_height(&self.cells));
        draw_map(scene, &self.cells, map, 9, Some(selected));
        y = map.bottom() + 16;

        if let Some(cell) = self.cells.get(selected) {
            scene.fill(Rect::new(left, y, width, 1), 0, LINE);
            y += 14;
            scene.text((left, y), BODY, Face::Bold, TEXT, &cell.name);
            let state = state_text(cell);
            let color = state_color(cell.state);
            let state_width = scene.fonts.width(SMALL.style(Face::Regular), &state) as i32;
            let place = (left + width - state_width, y + 3);
            scene.text(place, SMALL, Face::Regular, color, &state);
            y += BODY.1 + 6;
            for (label, value) in [("May", &cell.rights), ("Talks to", &cell.talks_to)] {
                y += draw_fact(scene, (left, y), width, label, value);
            }
            y += 10;
            let label = match cell.state {
                CellState::Failed | CellState::NotNeeded => "Start",
                _ => "Restart",
            };
            let button = Action::EndCell(selected);
            let mut x = left + scene.button((left, y), button, label, Look::Outlined);
            if cell.name == "chat" {
                x += 10;
                scene.button((x, y), Action::Crash, "Crash it", Look::Outlined);
            }
            y += BUTTON + 18;
        }

        let computer = &self.computer;
        let memory = format!("{} MB", computer.memory_mib);
        let processor = format!("{}, {} cores", computer.processor, computer.cores);
        scene.fill(Rect::new(left, y, width, 1), 0, LINE);
        y += 14;
        scene.text((left, y), BODY, Face::Bold, TEXT, "This PC");
        y += BODY.1 + 6;
        for (label, value) in [
            ("EvolOS", &computer.version),
            ("Processor", &processor),
            ("Memory", &memory),
            ("Screen", &computer.screen),
            ("Firmware", &computer.firmware),
            ("Secure Boot", &computer.secure_boot),
        ] {
            y += draw_fact(scene, (left, y), width, label, value);
        }
        y += 10;
        let show = Action::Run(Call::ShowHardware);
        scene.button((left, y), show, "Show hardware", Look::Outlined);
        y + BUTTON
    }

    /// Returns the lower edge.
    fn draw_hardware(&self, scene: &mut Scene, (left, mut y): (i32, i32), width: i32) -> i32 {
        let Some(report) = &self.hardware else {
            let text = "Looking for devices";
            return y + scene.paragraph((left, y), BODY, Face::Bold, TEXT, text, width);
        };
        let text = if self.is_hardware_saved {
            format!("The stick has this list too, in {}.", hardware::FILE)
        } else {
            "This list is not on the stick yet.".into()
        };
        y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, &text, width) + 14;
        for (heading, lines) in hardware::sections(report) {
            scene.fill(Rect::new(left, y, width, 1), 0, LINE);
            y += 14;
            scene.text((left, y), BODY, Face::Bold, TEXT, heading);
            y += BODY.1 + 6;
            for (name, value) in lines {
                if heading == THIS_PC {
                    y += draw_fact(scene, (left, y), width, name, value);
                } else {
                    y += scene.paragraph((left, y), BODY, Face::Regular, TEXT, name, width);
                    y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, value, width) + 8;
                }
            }
            y += 10;
        }
        y
    }

    fn draw_question(&self, scene: &mut Scene, whole: Rect, question: Question) {
        scene.hits.clear();
        scene.fill(whole, 0, VEIL);
        let width = 440.min(whole.width - 2 * MARGIN).max(1);
        let facts = match question {
            Question::Call(Call::SetAddress(Addressing::Fixed {
                address,
                router,
                names,
            })) => {
                let text =
                    |ip: Option<core::net::Ipv4Addr>| ip.map_or("none".into(), |ip| ip.to_string());
                vec![
                    ("Address", network::address(address)),
                    ("Router", text(router)),
                    ("Names", text(names)),
                ]
            }
            _ => vec![],
        };
        let height = if facts.is_empty() { 190 } else { 216 };
        let card = Rect::new(
            (whole.width - width) / 2,
            (whole.height - height) / 2,
            width,
            height,
        );
        scene.fill(card, 16, RAISED);
        scene.outline(card, 16, LINE, 1);
        let left = card.x + 24;
        let cancel = (Action::Cancel, "Cancel", Look::Outlined);
        let forgets = "The conversation is not saved.";
        let restart = (Action::Run(Call::Restart), "Restart");
        let shut_down = (Action::Run(Call::ShutDown), "Shut down", Look::Strong);
        let new_model = match question {
            Question::UseModel(index) => self.models.get(index),
            _ => None,
        };
        let title;
        let warning;
        let (title, text, buttons) = match question {
            Question::Power => (
                "Shut down or restart?",
                forgets,
                vec![shut_down, (restart.0, restart.1, Look::Outlined), cancel],
            ),
            Question::NewChat => (
                "Start a new chat?",
                forgets,
                vec![(Action::ForgetChat, "New chat", Look::Strong), cancel],
            ),
            Question::UseModel(index) => {
                let name = new_model.map_or("", |model| model.name.as_str());
                let room = width - 48 - 60;
                title = format!("Use {}?", scene.shortened(HEADING, Face::Bold, name, room));
                let server = new_model.map(|model| model.server.to_string());
                warning = format!(
                    "This chat then goes to {} in your network, without encryption.",
                    server.unwrap_or_default()
                );
                let use_it = (Action::AllowModel(index), "Use it", Look::Strong);
                (title.as_str(), warning.as_str(), vec![use_it, cancel])
            }
            Question::Call(call) => {
                let use_it = (Action::Run(call), "Use it", Look::Strong);
                let (title, text, button) = match call {
                    Call::Restart => (
                        "Restart this PC?",
                        forgets,
                        (restart.0, restart.1, Look::Strong),
                    ),
                    Call::ShutDown => ("Shut down this PC?", forgets, shut_down),
                    Call::SetAddress(Addressing::Automatic) => (
                        "Use an automatic address?",
                        "Your network then assigns it.",
                        use_it,
                    ),
                    Call::SetAddress(_) => ("Use this address?", "", use_it),
                    Call::FindModels(_) => (
                        "Look for models?",
                        "This PC then asks the computers in your network which models they have.",
                        (Action::Run(call), "Look", Look::Strong),
                    ),
                    Call::ShowHardware => ("Show the hardware?", "", use_it),
                    Call::SetKeyboard(layout) => (
                        "Switch the keyboard?",
                        match layout {
                            Layout::Us => "The layout becomes US.",
                            Layout::German => "The layout becomes German.",
                        },
                        use_it,
                    ),
                };
                (title, text, vec![button, cancel])
            }
        };
        let place = (left, card.y + 20);
        scene.text(place, HEADING, Face::Bold, TEXT, title);
        let mut y = card.y + 62;
        for (name, value) in facts {
            y += draw_fact(scene, (left, y), width - 48, name, &value);
        }
        scene.paragraph(
            (left, card.y + 62),
            BODY,
            Face::Regular,
            MUTED,
            text,
            width - 48,
        );
        let y = card.bottom() - 24 - BUTTON;
        let mut x = left;
        for (action, label, look) in buttons {
            x += scene.button((x, y), action, label, look) + 10;
        }
    }
}

/// A model with its place, to choose it.
fn draw_model(
    scene: &mut Scene,
    row: Rect,
    action: Action,
    dot: Option<u32>,
    name: &str,
    place: &str,
) {
    const DOT: i32 = 8;
    let hover = scene.active(row, 10, action);
    scene.fill(row, 10, if hover { RAISED_MORE } else { GROUND });
    let (x, y) = (row.x + 14, row.y + 7);
    let mark = Rect::new(x, y + (BODY.1 - DOT) / 2, DOT, DOT);
    match dot {
        Some(color) => scene.fill(mark, DOT / 2, color),
        None => scene.outline(mark, DOT / 2, EDGE, 1),
    }
    let left = mark.right() + 10;
    let room = (row.right() - 14 - left).max(0);
    let name = scene.shortened(BODY, Face::Regular, name, room);
    scene.text((left, y), BODY, Face::Regular, TEXT, &name);
    scene.text((left, y + BODY.1), SMALL, Face::Regular, MUTED, place);
}

/// A name with a value beside it. Returns the height.
fn draw_fact(scene: &mut Scene, (x, y): (i32, i32), width: i32, label: &str, value: &str) -> i32 {
    const LABEL: i32 = 92;
    scene.text((x, y), SMALL, Face::Regular, MUTED, label);
    let width = (width - LABEL).max(1);
    scene.paragraph((x + LABEL, y), SMALL, Face::Regular, TEXT, value, width) + 3
}

/// The small line below an answer.
fn footnote(
    message: &Message,
    answering: Option<&Model>,
    elsewhere: Option<&RemoteModel>,
    calling: bool,
) -> Option<String> {
    if message.author != Author::Model {
        return None;
    }
    if let Some(model) = answering {
        if calling {
            return Some("Working on it".into());
        }
        if message.text.is_empty() {
            return Some(match (elsewhere, model) {
                (Some(RemoteModel { server, name }), _) => format!(
                    "Waiting for {name} on {}. Loading it can take a few minutes",
                    server.ip()
                ),
                (None, Model::Reading { done, total }) if *total > 0 => {
                    let percent = u64::from(*done) * 100 / u64::from(*total);
                    format!("Reading your message, {} percent", percent.min(100))
                }
                _ => "Reading your message".into(),
            });
        }
    }
    let (end, speed) = message.result?;
    let mut parts: Vec<String> = message.writer.iter().cloned().collect();
    match end {
        End::Finished if !is_visible(&message.text) => parts.push("Empty answer".to_string()),
        End::Finished => {}
        End::TooLong => parts.push("Stopped, because the answer became too long".to_string()),
        End::Stopped => parts.push("Stopped".to_string()),
        End::Interrupted => parts.push("Interrupted. Ask again to continue".to_string()),
        End::Full => parts.push("Ended here, because the chat is full".to_string()),
    }
    parts.extend(words_per_second(speed));
    (!parts.is_empty()).then(|| parts.join(". "))
}

/// In milliseconds. A server may send a short answer in one piece.
const SHORTEST_MEASUREMENT: u32 = 200;

fn words_per_second(speed: Speed) -> Option<String> {
    if speed.milliseconds < SHORTEST_MEASUREMENT || speed.tokens < 5 {
        return None;
    }
    let tenths = u64::from(speed.tokens) * 10_000 / u64::from(speed.milliseconds);
    Some(format!("{}.{} tokens per second", tenths / 10, tenths % 10))
}

fn state_text(cell: &CellInfo) -> String {
    let state = match cell.state {
        CellState::Running => "Running",
        CellState::Restarting => "Starting again",
        CellState::Failed => "Failed",
        CellState::NotNeeded => "Not needed on this PC",
    };
    match cell.restarts {
        0 => state.into(),
        1 => format!("{state}, restarted once"),
        count => format!("{state}, restarted {count} times"),
    }
}

fn state_color(state: CellState) -> u32 {
    match state {
        CellState::Running => LIVING,
        CellState::Restarting | CellState::Failed => AMBER,
        CellState::NotNeeded => MUTED,
    }
}

fn neighbours<'a>(cells: &'a [CellInfo], cell: &'a CellInfo) -> impl Iterator<Item = usize> + 'a {
    cell.talks_to
        .split(", ")
        .filter_map(|name| cells.iter().position(|cell| cell.name == name))
}

/// Places the chat on the left and every other cell in a column by its
/// distance from it, in parts of a thousand. Cells stay close to their
/// neighbours, so that the lines rarely cross.
fn places(cells: &[CellInfo]) -> Vec<(i32, i32)> {
    let mut found: Vec<(usize, usize)> = cells
        .iter()
        .position(|cell| cell.name == "chat")
        .map(|chat| (chat, 0))
        .into_iter()
        .collect();
    let mut done = 0;
    while let Some(&(index, column)) = found.get(done) {
        for next in neighbours(cells, &cells[index]) {
            if found.iter().all(|&(other, _)| other != next) {
                found.push((next, column + 1));
            }
        }
        done += 1;
    }
    let last = found.last().map_or(0, |&(_, column)| column + 1);
    for index in 0..cells.len() {
        if found.iter().all(|&(other, _)| other != index) {
            found.push((index, last));
        }
    }
    let count = found.last().map_or(1, |&(_, column)| column + 1) as i32;
    let mut places = vec![(0, 0); cells.len()];
    for (order, &(index, column)) in found.iter().enumerate() {
        let same = |found: &[(usize, usize)]| found.iter().filter(|cell| cell.1 == column).count();
        let (row, rows) = (same(&found[..order]) as i32, same(&found) as i32);
        places[index] = (
            (column as i32 * 2 + 1) * 500 / count,
            (row * 2 + 1) * 500 / rows,
        );
    }
    places
}

/// Leaves every cell of the fullest column room for its name.
fn map_height(cells: &[CellInfo]) -> i32 {
    let places = places(cells);
    let rows = |column| places.iter().filter(|place| place.0 == column).count();
    let most = places.iter().map(|place| rows(place.0)).max();
    most.unwrap_or(0) as i32 * CELL_ROW
}

/// The living picture of the system: a dot for each cell and a line for each
/// channel. With `selected`, it has names and can be used.
fn draw_map(
    scene: &mut Scene,
    cells: &[CellInfo],
    area: Rect,
    radius: i32,
    selected: Option<usize>,
) {
    let large = selected.is_some();
    let places: Vec<(i32, i32)> = places(cells)
        .into_iter()
        .map(|(x, y)| {
            (
                area.x + area.width * x / 1000,
                area.y + area.height * y / 1000,
            )
        })
        .collect();
    let runs = |cell: &CellInfo| cell.state == CellState::Running;
    let mut marked = vec![false; cells.len()];
    if large {
        for (index, &(x, y)) in places.iter().enumerate() {
            let area = Rect::new(x - 44, y - radius - 8, 88, 2 * radius + 40);
            let hover = scene.active(area, 10, Action::SelectCell(index));
            marked[index] = hover || selected == Some(index);
            if marked[index] {
                scene.fill(area, 10, RAISED_MORE);
            }
        }
    }
    for (index, cell) in cells.iter().enumerate() {
        for other in neighbours(cells, cell).filter(|&other| other > index) {
            if large || runs(cell) && runs(&cells[other]) {
                let connected = runs(cell) && runs(&cells[other]);
                let color = if connected { EDGE } else { LINE };
                let width = if large { 2 } else { 1 };
                scene.line(places[index], places[other], width, color);
            }
        }
    }
    for (index, (cell, &(x, y))) in cells.iter().zip(&places).enumerate() {
        let dot = Rect::new(x - radius, y - radius, 2 * radius, 2 * radius);
        if large {
            let name = scene.fonts.width(SMALL.style(Face::Regular), &cell.name) as i32;
            let place = (x - name / 2, y + radius + 6);
            let ground = if marked[index] { RAISED_MORE } else { RAISED };
            let label = Rect::new(place.0 - 2, place.1, name + 4, SMALL.1);
            scene.fill(label, 0, ground);
            scene.text(place, SMALL, Face::Regular, TEXT, &cell.name);
        }
        let color = state_color(cell.state);
        if runs(cell) {
            scene.fill(dot, radius, color);
        } else if large {
            let ground = if marked[index] { RAISED_MORE } else { RAISED };
            scene.fill(dot, radius, ground);
            scene.outline(dot, radius, color, 2);
        } else if cell.state == CellState::Failed {
            scene.outline(dot, radius, color, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(name: &str, talks_to: &str) -> CellInfo {
        CellInfo {
            name: name.into(),
            state: CellState::Running,
            restarts: 0,
            rights: "none".into(),
            talks_to: talks_to.into(),
        }
    }

    #[test]
    fn the_map_follows_the_connections() {
        let cells = [
            cell("display", "ps2, usb, chat"),
            cell("ps2", "display"),
            cell("usb", "display"),
            cell("chat", "display, model, network"),
            cell("model", "chat"),
            cell("alone", "none"),
            cell("network", "chat, card"),
            cell("card", "network"),
        ];
        let places = places(&cells);
        let columns: Vec<i32> = places.iter().map(|place| place.0).collect();
        assert_eq!(columns, [375, 625, 625, 125, 375, 875, 375, 625]);
        assert!(places[2].1 < places[7].1, "next to its neighbour");
        for (index, place) in places.iter().enumerate() {
            assert!(!places[..index].contains(place));
        }
        assert_eq!(map_height(&cells), 3 * CELL_ROW);
        assert!(super::places(&[]).is_empty());
    }

    #[test]
    fn whoever_waits_knows_for_whom() {
        let message = Message {
            author: Author::Model,
            text: String::new(),
            writer: None,
            result: None,
            page: None,
        };
        let reading = Model::Reading { done: 1, total: 4 };
        let note = |elsewhere| footnote(&message, Some(&reading), elsewhere, false).unwrap();
        assert_eq!(note(None), "Reading your message, 25 percent");
        let gemma = RemoteModel {
            server: "192.168.1.30:11434".parse().unwrap(),
            name: "gemma3:4b".into(),
        };
        assert_eq!(
            note(Some(&gemma)),
            "Waiting for gemma3:4b on 192.168.1.30. Loading it can take a few minutes"
        );
    }

    #[test]
    fn the_speed_is_only_shown_if_it_means_something() {
        let speed = |tokens, milliseconds| {
            words_per_second(Speed {
                tokens,
                milliseconds,
            })
        };
        assert_eq!(speed(21, 2000).unwrap(), "10.5 tokens per second");
        assert_eq!(speed(2, 100), None);
        assert_eq!(speed(50, 0), None);
        assert_eq!(speed(30, 8), None, "all of it came at once");
    }
}
