//! Turns the state into shapes. The colors come from the stain that biologists
//! use to tell the parts of a living cell apart.

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use evolos_protocol::{CellInfo, CellState, End, Speed};

use crate::{
    app::{Action, App, Author, Message, Model, Question, STARTERS},
    editor::cursor_line,
    font::{Face, Fonts, is_visible},
    layout::{BODY, Page, SMALL, Size, TITLE, plain, rich},
    paint::{Item, Rect, Shape, line_area, text_area},
};

const GROUND: u32 = 0x0F_1F1E;
const RAISED: u32 = 0x18_302D;
const RAISED_MORE: u32 = 0x21_3F3B;
const LINE: u32 = 0x2C_4A46;
const EDGE: u32 = 0x62_887F;
const TEXT: u32 = 0xE9_F1EC;
const MUTED: u32 = 0x9D_B5AE;
const PINK: u32 = 0xF2_879B;
const ON_PINK: u32 = 0x2A_1016;
const LIVING: u32 = 0x6F_D3B5;
const AMBER: u32 = 0xF2_C14E;
const VEIL: u32 = 0x60_0A1514;

const HEADER: i32 = 56;
const MARGIN: i32 = 20;
const COLUMN: i32 = 760;
const PANEL: i32 = 420;
const BUTTON: i32 = 36;
const MESSAGE_GAP: i32 = 24;

#[derive(Clone, Copy, PartialEq)]
enum Look {
    /// Only text until the pointer is above it.
    Quiet,
    Outlined,
    Filled,
    Strong,
}

struct Scene<'a> {
    fonts: &'a mut Fonts,
    items: Vec<Item>,
    hits: Vec<(Rect, Action)>,
    clip: Rect,
    focus: Option<Action>,
    hover: Option<Action>,
    pressed: Option<Action>,
}

impl Scene<'_> {
    fn add(&mut self, shape: Shape, area: Rect) {
        let visible = area.intersection(self.clip);
        if !visible.is_empty() {
            self.items.push(Item { shape, visible });
        }
    }

    fn fill(&mut self, rect: Rect, radius: i32, color: u32) {
        let border = None;
        self.add(
            Shape::Box {
                rect,
                radius,
                color,
                border,
            },
            rect,
        );
    }

    fn outline(&mut self, rect: Rect, radius: i32, color: u32, width: i32) {
        let border = Some(width);
        self.add(
            Shape::Box {
                rect,
                radius,
                color,
                border,
            },
            rect,
        );
    }

    fn line(&mut self, from: (i32, i32), to: (i32, i32), width: i32, color: u32) {
        self.add(
            Shape::Line {
                from,
                to,
                width,
                color,
            },
            line_area(from, to, width),
        );
    }

    /// Draws one line with its upper edge at `y` and returns its width.
    fn text(&mut self, (x, y): (i32, i32), size: Size, face: Face, color: u32, text: &str) -> i32 {
        let style = size.style(face);
        let width = self.fonts.width(style, text);
        let baseline = y + size.baseline();
        self.add(
            Shape::Text {
                x,
                baseline,
                style,
                color,
                text: text.to_string(),
            },
            text_area(x, baseline, style, width),
        );
        libm::ceilf(width) as i32
    }

    fn page(&mut self, page: &Page, (x, y): (i32, i32), color: u32) {
        for area in &page.boxes {
            let rect = Rect::new(x + area.x, y + area.y, area.width, area.height);
            self.fill(rect, 8, RAISED);
        }
        for piece in &page.pieces {
            let (x, baseline) = (x + piece.x, y + piece.baseline);
            let area = text_area(x, baseline, piece.style, piece.width);
            if area.intersection(self.clip).is_empty() {
                continue;
            }
            self.add(
                Shape::Text {
                    x,
                    baseline,
                    style: piece.style,
                    color,
                    text: piece.text.clone(),
                },
                area,
            );
        }
    }

    /// Text on several lines. Returns its height.
    fn paragraph(
        &mut self,
        (x, y): (i32, i32),
        size: Size,
        face: Face,
        color: u32,
        text: &str,
        width: i32,
    ) -> i32 {
        let page = plain(self.fonts, text, size, face, width);
        self.page(&page, (x, y), color);
        page.height
    }

    fn hit(&mut self, area: Rect, action: Action) {
        let area = area.intersection(self.clip);
        if !area.is_empty() {
            self.hits.push((area, action));
        }
    }

    /// Marks an area as a button and returns whether the pointer is on it.
    fn active(&mut self, rect: Rect, radius: i32, action: Action) -> bool {
        self.hit(rect, action);
        if self.focus == Some(action) {
            self.outline(rect.grown(3), radius + 3, TEXT, 2);
        }
        self.hover == Some(action) && self.pressed.is_none_or(|pressed| pressed == action)
    }

    fn button_width(&mut self, label: &str) -> i32 {
        libm::ceilf(self.fonts.width(BODY.style(Face::Regular), label)) as i32 + 28
    }

    /// Returns the width.
    fn button(&mut self, (x, y): (i32, i32), action: Action, label: &str, look: Look) -> i32 {
        let width = self.button_width(label);
        self.button_in(Rect::new(x, y, width, BUTTON), action, label, look);
        width
    }

    fn button_in(&mut self, rect: Rect, action: Action, label: &str, look: Look) {
        let hover = self.active(rect, 10, action);
        let (color, text) = match (look, hover) {
            (Look::Strong, false) => (Some(PINK), ON_PINK),
            (Look::Strong, true) => (Some(TEXT), ON_PINK),
            (Look::Filled, false) => (Some(RAISED), TEXT),
            (_, true) => (Some(RAISED_MORE), TEXT),
            (Look::Quiet | Look::Outlined, false) => (None, TEXT),
        };
        if let Some(color) = color {
            self.fill(rect, 10, color);
        }
        if look == Look::Outlined {
            self.outline(rect, 10, EDGE, 1);
        }
        let place = (rect.x + 14, rect.y + (rect.height - BODY.1) / 2);
        self.text(place, BODY, Face::Regular, text, label);
    }
}

impl App {
    /// On a narrow screen, the cells hide the chat.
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
            draw_question(&mut scene, whole, question);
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
        if hover || self.panel.is_some() {
            scene.fill(area, 10, RAISED_MORE);
        }
        draw_map(scene, &self.cells, map, 3, None);
        let place = (map.right() + 12, y + 5);
        scene.text(place, BODY, Face::Bold, TEXT, "EvolOS");

        let layout = if whole.width < 700 {
            self.layout.name().to_string()
        } else {
            format!("Keyboard: {}", self.layout.name())
        };
        let buttons = [
            (Action::NewChat, "New chat"),
            (Action::NextLayout, layout.as_str()),
            (Action::Power, "Shut down"),
        ];
        let widths = buttons.map(|(_, label)| scene.button_width(label));
        let mut x = whole.width - MARGIN + 14 - widths.iter().sum::<i32>();
        for ((action, label), width) in buttons.into_iter().zip(widths) {
            scene.button((x, y), action, label, Look::Quiet);
            x += width;
        }
        scene.fill(Rect::new(0, HEADER - 1, whole.width, 1), 0, LINE);
    }

    fn draw_welcome(&mut self, scene: &mut Scene, area: Rect) {
        let has_model = !matches!(self.model, Model::Unavailable(_));
        let name = if self.model_name.is_empty() {
            "a language model".to_string()
        } else {
            format!("{}, a language model", self.model_name)
        };
        let text = if has_model {
            format!(
                "You are talking to {name}. It runs in a cell of its own, without a network, \
                 without your files and without access to the hardware."
            )
        } else {
            "EvolOS also runs without a language model. Put one on the stick to talk to it here."
                .to_string()
        };
        let starters: &[&str] = if has_model { &STARTERS } else { &[] };
        let title = "Nothing you write leaves this PC";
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
        for (index, starter) in starters.iter().enumerate() {
            let row = Rect::new(area.x, y, area.width.min(420), ROW);
            scene.button_in(row, Action::Starter(index), starter, Look::Filled);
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
        let mut heights = Vec::with_capacity(self.messages.len());
        for (index, message) in self.messages.iter_mut().enumerate() {
            let limit = match message.author {
                Author::User => bubble_limit,
                _ => area.width,
            };
            let current = matches!(message.page, Some((width, _)) if width == limit);
            if !current {
                let page = match message.author {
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
            if footnote(message, index == last && answering, &self.model).is_some() {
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
            if let Some(note) = footnote(message, index == last && answering, &self.model) {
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

        scene.text((left, y + 2), Size(22, 32), Face::Bold, TEXT, "Cells");
        let close = scene.button_width("Close");
        let place = (area.right() - 24 - close + 14, y);
        scene.button(place, Action::CloseCells, "Close", Look::Quiet);
        y += 42;
        let text = "Every part of EvolOS runs in a cell of its own and reaches only what it is \
                    connected to. If one crashes, the others go on and it starts again.";
        y += scene.paragraph((left, y), SMALL, Face::Regular, MUTED, text, width) + 14;

        let map = Rect::new(left, y, width.min(420), 170);
        let selected = self.panel.unwrap_or(0);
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
        self.panel_scroll.fit(y + 18 - start, area.height - 18);
        scene.clip = whole;
    }
}

/// A name with a value beside it. Returns the height.
fn draw_fact(scene: &mut Scene, (x, y): (i32, i32), width: i32, label: &str, value: &str) -> i32 {
    const LABEL: i32 = 92;
    scene.text((x, y), SMALL, Face::Regular, MUTED, label);
    let width = (width - LABEL).max(1);
    scene.paragraph((x + LABEL, y), SMALL, Face::Regular, TEXT, value, width) + 3
}

fn draw_question(scene: &mut Scene, whole: Rect, question: Question) {
    scene.hits.clear();
    scene.fill(whole, 0, VEIL);
    let width = 440.min(whole.width - 2 * MARGIN).max(1);
    let card = Rect::new(
        (whole.width - width) / 2,
        (whole.height - 190) / 2,
        width,
        190,
    );
    scene.fill(card, 16, RAISED);
    scene.outline(card, 16, LINE, 1);
    let left = card.x + 24;
    let cancel = (Action::Cancel, "Cancel", Look::Outlined);
    let (title, buttons) = match question {
        Question::Power => (
            "Shut down or restart?",
            vec![
                (Action::ShutDown, "Shut down", Look::Strong),
                (Action::Restart, "Restart", Look::Outlined),
                cancel,
            ],
        ),
        Question::NewChat => (
            "Start a new chat?",
            vec![(Action::ForgetChat, "New chat", Look::Strong), cancel],
        ),
    };
    let place = (left, card.y + 20);
    scene.text(place, Size(22, 32), Face::Bold, TEXT, title);
    let text = "The conversation is not saved.";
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

/// The small line below an answer.
fn footnote(message: &Message, waiting: bool, model: &Model) -> Option<String> {
    if message.author != Author::Model {
        return None;
    }
    if waiting && message.text.is_empty() {
        return Some(match model {
            Model::Reading { done, total } if *total > 0 => {
                let percent = u64::from(*done) * 100 / u64::from(*total);
                format!("Reading your message, {} percent", percent.min(100))
            }
            _ => "Reading your message".into(),
        });
    }
    let (end, speed) = message.result?;
    let mut parts = vec![];
    match end {
        End::Finished if !is_visible(&message.text) => parts.push("Empty answer".to_string()),
        End::Finished => {}
        End::TooLong => parts.push("Stopped, because the answer became too long".to_string()),
        End::Stopped => parts.push("Stopped".to_string()),
        End::Full => parts.push("Ended here, because the chat is full".to_string()),
    }
    parts.extend(words_per_second(speed));
    (!parts.is_empty()).then(|| parts.join(". "))
}

fn words_per_second(speed: Speed) -> Option<String> {
    if speed.milliseconds == 0 || speed.tokens < 5 {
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
/// distance from it, in parts of a thousand.
fn places(cells: &[CellInfo]) -> Vec<(i32, i32)> {
    let mut columns: Vec<Option<usize>> = cells
        .iter()
        .map(|cell| (cell.name == "chat").then_some(0))
        .collect();
    for distance in 0..cells.len() {
        for index in 0..cells.len() {
            if columns[index] == Some(distance) {
                for next in neighbours(cells, &cells[index]) {
                    columns[next].get_or_insert(distance + 1);
                }
            }
        }
    }
    let last = columns.iter().flatten().max().map_or(0, |last| last + 1);
    let columns: Vec<usize> = columns
        .into_iter()
        .map(|column| column.unwrap_or(last))
        .collect();
    let count = columns.iter().max().map_or(1, |last| last + 1) as i32;
    (0..cells.len())
        .map(|index| {
            let column = columns[index];
            let same = |cells: &[usize]| cells.iter().filter(|&&other| other == column).count();
            let (row, rows) = (same(&columns[..index]) as i32, same(&columns) as i32);
            (
                (column as i32 * 2 + 1) * 500 / count,
                (row * 2 + 1) * 500 / rows,
            )
        })
        .collect()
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
            cell("chat", "display, model"),
            cell("model", "chat"),
            cell("alone", "none"),
        ];
        let places = places(&cells);
        let columns: Vec<i32> = places.iter().map(|place| place.0).collect();
        assert_eq!(columns, [375, 625, 625, 125, 375, 875]);
        for (index, place) in places.iter().enumerate() {
            assert!(!places[..index].contains(place));
        }
        assert!(super::places(&[]).is_empty());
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
    }
}
