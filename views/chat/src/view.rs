//! Arranges the elements of the chat.

mod alert;
pub(crate) mod cells;
mod question;

use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use evolos_protocol::{End, RemoteModel, Server, Speed};

use evolos_elements::{
    content::Align,
    flow::At,
    font::{Face, Fonts, is_visible},
    icon::Icon,
    layout::{Size, plain, rich},
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    style::{
        AMBER, BODY, BUTTON, EDGE, GAP, GROUND, LINE, LIVING, MARGIN, MUTED, NEAR, ON_PINK, PINK,
        RAISED, RAISED_MORE, SMALL, TEXT, TITLE,
    },
};
use evolos_setup::{
    Known, OwnModel, Section, clock,
    map::draw_map,
    models::described,
    network::{self, Mood},
};

pub(crate) use alert::draw_above;
use alert::draw_alert;

use crate::{
    app::{Action, App, Author, Message, Model, STARTERS, View},
    kept::menu::MENU,
    made::draw_card,
};

pub(crate) type Scene<'a> = AnyScene<'a, Action>;

pub(crate) const HEADER: i32 = 56;
pub(crate) const COLUMN: i32 = 760;
pub(crate) const PANEL: i32 = 420;
const MESSAGE_GAP: i32 = 24;
/// How wide the time is beside the chat.
const CLOCK: i32 = 240;
/// Without this much space, it is shown small below the text field.
const LEAST_CLOCK: i32 = 88;
/// Without this much space, there is only the sign of EvolOS, and the button for
/// views is only an icon.
const LEAST_WORDS: i32 = 480;

impl App {
    /// On a narrow screen, the menus hide what is behind them.
    pub(crate) fn is_covered(&self) -> bool {
        self.shown.is_some() && self.size.0 < MENU + PANEL + 480
    }

    pub fn view(&mut self) -> Vec<Item> {
        let items = self.draw();
        #[cfg(test)]
        let items = self.with_guests(items);
        items
    }

    pub(crate) fn draw(&mut self) -> Vec<Item> {
        if self.unlock.is_open() {
            let mut items = self.draw_unlock();
            let mut fonts = core::mem::take(&mut self.fonts);
            items.extend(self.draw_notice(&mut fonts));
            items.extend(self.draw_bar(&mut fonts));
            self.fonts = fonts;
            return items;
        }
        if self.is_kiosk() {
            return self.draw_kiosk();
        }
        if !self.only_looks() {
            for open in &mut self.open {
                open.content.begin_drawing();
            }
        }
        let whole = Rect::new(0, 0, self.size.0, self.size.1);
        let mut fonts = core::mem::take(&mut self.fonts);
        let places = self.places();
        let size = (places.view.width, places.view.height);
        let mut drawn = match self.view {
            View::Chat => {
                let mut scene = self.scene(&mut fonts, whole);
                self.draw_chat(&mut scene, whole);
                scene.finish()
            }
            View::Made(origin) => self.draw_made(&mut fonts, whole, origin),
            View::Setup
            | View::Devices
            | View::Automation
            | View::Tasks
            | View::Music
            | View::Workshop
            | View::Analysis => {
                let mut items = self.draw_system(&mut fonts, size);
                let mut scene = self.scene(&mut fonts, whole);
                self.draw_line(&mut scene, &places);
                let line = scene.finish();
                items.extend(line.items);
                Drawn { items, ..line }
            }
        };
        if let Some(alert) = self.alert_to_show() {
            let mut scene = self.scene(&mut fonts, whole);
            // Above the list of a view, it would hide what the alert is about.
            let place = (self.view != View::Chat).then_some(places.view);
            draw_alert(&mut scene, whole, place, &alert);
            let above = scene.finish();
            drawn.items.extend(above.items);
            drawn.hits.extend(above.hits);
            drawn.stops.extend(above.stops);
        }
        if let Some(question) = self.question {
            let mut scene = self.scene(&mut fonts, whole);
            self.draw_question(&mut scene, whole, question);
            let card = scene.finish();
            drawn.items.extend(card.items);
            (drawn.hits, drawn.stops) = (card.hits, card.stops);
        }
        drawn.items.extend(self.draw_notice(&mut fonts));
        drawn.items.extend(self.draw_bar(&mut fonts));
        self.fonts = fonts;
        (self.hits, self.stops) = (drawn.hits, drawn.stops);
        self.drawn_question = self.question;
        let is_there = |focus| self.stops.iter().any(|stop| stop.action == focus);
        self.focus = self.focus.filter(|&focus| is_there(focus));
        drawn.items
    }

    /// The open view, if it is one of EvolOS itself.
    pub(crate) fn draw_system(&mut self, fonts: &mut Fonts, size: (i32, i32)) -> Vec<Item> {
        match self.view {
            View::Setup => {
                if self.is_at_hardware() {
                    // Sharing goes on while the list is open.
                    self.show_drivers();
                }
                let known = Known {
                    cells: &self.cells,
                    model: own_model(&self.model, &self.model_name),
                    has_keyboard: self.can_write(),
                    is_operated: self.is_operated(),
                };
                self.setup.view(fonts, size, &known)
            }
            View::Devices => {
                self.tell_page_of_networks();
                let items = self.devices.view(fonts, size);
                self.wifi_dialog_is_drawn();
                items
            }
            View::Automation => {
                self.automation.set_paired(self.paired());
                self.automation.set_runs(self.runs());
                if let Some(view) = self.automation.view_on_screens() {
                    let (shown, has_passphrase) = (self.setup.shown(view), self.has_passphrase());
                    self.automation.set_own_screen(shown, has_passphrase);
                }
                self.automation.view(fonts, size)
            }
            View::Tasks => {
                self.tasks.set_zone(self.setup.clock.zone);
                self.tasks.view(fonts, size)
            }
            View::Music => {
                self.player.set_sound(self.setup.loudness());
                self.player.view(fonts, size)
            }
            View::Workshop => {
                self.name_strong_model();
                self.workshop.view(fonts, size)
            }
            View::Analysis => {
                self.name_model_with_eyes();
                self.show_old_device_share();
                self.analysis.view(fonts, size)
            }
            View::Chat | View::Made(_) => Vec::new(),
        }
    }

    pub(crate) fn scene<'a>(&self, fonts: &'a mut Fonts, whole: Rect) -> Scene<'a> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene
    }

    /// The one with the views at the left, and the one with the cells.
    pub(crate) fn menus(&self, whole: Rect) -> Option<(Rect, Rect)> {
        self.shown?;
        let (views, cells) = if self.is_covered() {
            let cells = PANEL.min(whole.width * 11 / 20);
            (whole.width - cells, cells)
        } else {
            (MENU, PANEL)
        };
        let menu = |x, width| Rect::new(x, HEADER, width, whole.height - HEADER);
        Some((menu(0, views), menu(whole.width - cells, cells)))
    }

    fn draw_chat(&mut self, scene: &mut Scene, whole: Rect) {
        scene.fill(whole, 0, GROUND);
        let menus = self.menus(whole);
        let beside = menus.filter(|_| !self.is_covered());
        let (left, free) =
            beside.map_or((0, whole.width), |(views, cells)| (views.right(), cells.x));
        let width = COLUMN.min(free - left - 2 * MARGIN).max(1);
        let x = ((whole.width - width) / 2)
            .min(free - MARGIN - width)
            .max(left);

        let room = free - MARGIN - (x + width + GAP + NEAR);
        let has_room = room >= LEAST_CLOCK;
        if has_room && !self.is_covered() {
            let room = room.min(CLOCK);
            self.draw_clock(scene, At::new(free - MARGIN - room, whole.height, room));
        }
        self.draw_header(scene, whole);
        let bottom = self.composer_top(scene, whole, width);
        let content = Rect::new(x, HEADER, width, (bottom - HEADER).max(0));
        if self.messages.is_empty() {
            self.draw_welcome(scene, content);
        } else {
            self.draw_messages(scene, content);
        }
        let composer = Rect::new(x, bottom, width, whole.height - bottom);
        self.draw_composer(scene, composer, !has_room && !self.is_covered());
        if let Some((views, cells)) = menus {
            if self.is_covered() {
                scene.hits.retain(|(area, _)| area.y < HEADER);
                scene.stops.retain(|stop| stop.area.y < HEADER);
            }
            self.draw_menu(scene, views);
            self.draw_panel(scene, cells);
        }
    }

    /// The time and the date, with their lower edge at the end of the screen.
    fn draw_clock(&self, scene: &mut Scene, at: At) {
        let Some(local) = self.setup.clock.local() else {
            return;
        };
        let (time, date) = (local.time(false), clock::date(&local));
        let mut fits = |size: Size, text: &str| {
            scene.fonts.width(size.style(Face::Regular), text) <= at.width as f32
        };
        let (size, lines) = if fits(BODY, &date) {
            (BODY, vec![date.as_str()])
        } else if fits(SMALL, &date) {
            (SMALL, vec![date.as_str()])
        } else {
            (SMALL, date.split(", ").collect())
        };
        // Drawn on nothing, it only tells its height.
        let height = Scene::new(scene.fonts, Rect::default()).clock(at, &time, Align::End);
        let mut y = at.y - NEAR - size.1 * lines.len() as i32;
        scene.clock(
            At {
                y: y - height,
                ..at
            },
            &time,
            Align::End,
        );
        for line in lines {
            let width = libm::ceilf(scene.fonts.width(size.style(Face::Regular), line)) as i32;
            let x = at.x + at.width - width;
            scene.text((x, y), size, Face::Regular, MUTED, line);
            y += size.1;
        }
    }

    /// The time at the right end of a line. Returns where it begins.
    fn draw_small_clock(&self, scene: &mut Scene, (left, right, y): (i32, i32, i32)) -> i32 {
        /// What the text on the left needs before the date has its turn.
        const LEAST: i32 = 340;
        let Some(local) = self.setup.clock.local() else {
            return right;
        };
        let mut start = right;
        for (text, face, color, least) in [
            (local.time(false), Face::Mono, TEXT, 0),
            (clock::date(&local), Face::Regular, MUTED, LEAST),
        ] {
            let width = libm::ceilf(scene.fonts.width(SMALL.style(face), &text)) as i32;
            if start - width - GAP < left + least {
                break;
            }
            scene.text((start - width, y), SMALL, face, color, &text);
            start -= width + GAP;
        }
        start
    }

    fn draw_header(&mut self, scene: &mut Scene, whole: Rect) {
        let left = self.draw_home(scene, whole.width >= LEAST_WORDS);
        let right = self.draw_state(scene, whole, true);
        let x = right - scene.button_width("New chat");
        let place = (x, (HEADER - BUTTON) / 2);
        scene.button(place, Action::NewChat, "New chat", Look::Quiet);
        self.draw_writer(scene, left + 6, x - 12);
        scene.fill(Rect::new(0, HEADER - 1, whole.width, 1), 0, LINE);
    }

    /// The button that shows the cells. Returns where it ends.
    pub(crate) fn draw_home(&self, scene: &mut Scene, has_name: bool) -> i32 {
        let y = (HEADER - BUTTON) / 2;
        let map = Rect::new(MARGIN, y + 5, 44, 26);
        let width = if has_name { 137 } else { 64 };
        let area = Rect::new(MARGIN - 10, y, width, BUTTON);
        let hover = scene.active(area, 10, Action::ToggleCells);
        if hover || self.shown.is_some() {
            scene.fill(area, 10, RAISED_MORE);
        }
        draw_map(scene, &self.cells, map, 3, None);
        if has_name {
            let place = (map.right() + 12, y + 5);
            scene.text(place, BODY, Face::Bold, TEXT, "EvolOS");
        }
        area.right()
    }

    /// The gear and the state of the network. Returns where they begin.
    pub(crate) fn draw_state(&self, scene: &mut Scene, whole: Rect, has_network: bool) -> i32 {
        let y = (HEADER - BUTTON) / 2;
        let gear = Rect::new(whole.width - MARGIN - BUTTON + 8, y, BUTTON, BUTTON);
        let button = Button::new(Some(Action::Open(Section::Keyboard)), "", Look::Quiet);
        scene.buttons(At::new(gear.x, y, BUTTON), &[button.icon(Icon::Gear)]);
        if !has_network {
            return gear.x;
        }

        let (network, color) = match self.setup.network.first() {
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

        const DOT: i32 = 8;
        let width = scene.button_width(network) + DOT + 8;
        let row = Rect::new(gear.x - 4 - width, y, width, BUTTON);
        if scene.active(row, 10, Action::Open(Section::Network)) {
            scene.fill(row, 10, RAISED_MORE);
        }
        let dot = Rect::new(row.x + 14, y + (BUTTON - DOT) / 2, DOT, DOT);
        scene.fill(dot, DOT / 2, color);
        let place = (dot.right() + 8, y + (BUTTON - BODY.1) / 2);
        scene.text(place, BODY, Face::Regular, TEXT, network);
        row.x
    }

    /// The button that names who answers.
    fn draw_writer(&self, scene: &mut Scene, left: i32, right: i32) {
        const LEAST: i32 = 80;
        if right - left < LEAST {
            return;
        }
        let name = match (&self.setup.models.writer, &self.model) {
            (Some(model), _) => &model.name,
            (None, Model::Unavailable(_)) => "No model",
            (None, _) if self.model_name.is_empty() => "Model",
            (None, _) => &self.model_name,
        };
        let room = (right - left - 28).min(300);
        let label = scene.shortened(BODY, Face::Regular, name, room);
        let place = (left, (HEADER - BUTTON) / 2);
        let action = Action::Open(Section::Model);
        scene.button(place, action, &label, Look::Quiet);
    }

    fn draw_welcome(&mut self, scene: &mut Scene, area: Rect) {
        let has_model = !matches!(self.model, Model::Unavailable(_));
        let name = if self.model_name.is_empty() {
            "a language model".to_string()
        } else {
            format!("{}, a language model", self.model_name)
        };
        let cloud_title;
        let mut title = "Your chat stays on this PC";
        let locked = self.setup.locked_model().map(described);
        let text = if let Some(writer) = &self.setup.models.writer {
            title = match self.setup.models.clouds() {
                None => "Your chat stays in your network",
                Some(names) => {
                    let word = match writer.server {
                        Server::Computer(_) => "can go",
                        Server::Cloud(_) => "goes",
                    };
                    cloud_title = format!("Your chat {word} to {names}");
                    &cloud_title
                }
            };
            let writer = described(writer);
            format!("You are talking to {writer}. If it is out of reach, another model takes over.")
        } else if let Some(locked) = locked.as_ref().filter(|_| has_model) {
            let own = match self.model_name.as_str() {
                "" => "the model on this PC",
                name => name,
            };
            format!("{locked} waits for the passphrase of your keys. Until then, {own} answers.")
        } else if has_model {
            format!(
                "You are talking to {name}. It runs in a cell of its own and reaches neither \
                 the network nor your files nor the hardware."
            )
        } else {
            "EvolOS also runs without a language model. Choose one in EvolOS Setup, for example \
             from another computer in your network."
                .to_string()
        };
        let mut starters: Vec<(Action, &str)> = if has_model {
            let starters = STARTERS.iter().enumerate();
            starters
                .map(|(index, text)| (Action::Starter(index), *text))
                .collect()
        } else {
            vec![(Action::OpenModels, "Choose a model")]
        };
        if locked.is_some() {
            starters.insert(0, (Action::OpenKeys, "Open your keys"));
        }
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

    pub(crate) fn draw_messages(&mut self, scene: &mut Scene, area: Rect) {
        const BUBBLE_X: i32 = 18;
        const BUBBLE_Y: i32 = 11;
        let bubble_limit = (area.width * 4 / 5 - 2 * BUBBLE_X).max(1);
        let last = self.messages.len() - 1;
        let answering = self.is_answering();
        let calling = answering && self.is_calling();
        let cards: Vec<_> = (0..=last).map(|index| self.card(index)).collect();
        let mut heights = Vec::with_capacity(self.messages.len());
        for (index, message) in self.messages.iter_mut().enumerate() {
            if let Some(card) = &cards[index] {
                // Drawn on nothing, it only tells its height.
                let mut nothing = Scene::new(scene.fonts, Rect::default());
                heights.push(draw_card(&mut nothing, At::new(0, 0, area.width), card));
                continue;
            }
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
                self.setup.models.writer.as_ref(),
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
        let whole = scene.clip;
        scene.clip = Rect {
            y: area.y,
            height: area.height,
            ..whole
        };
        self.scroll.fit(content, scene.clip);
        let mut y = area.y + MESSAGE_GAP - self.scroll.top;
        for (index, (message, height)) in self.messages.iter().zip(heights).enumerate() {
            let next = y + height + MESSAGE_GAP;
            if let Some(card) = &cards[index] {
                // Also outside of the screen, so that the Tab key finds it.
                draw_card(scene, At::new(area.x, y, area.width), card);
                y = next;
                continue;
            }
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
                self.setup.models.writer.as_ref(),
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
        let inner = self.room_for_text(scene, width);
        let room = ((whole.height - HEADER) / 3 / BODY.1).clamp(1, 8) as usize;
        let shown = self.editor.fit(scene.fonts, inner).min(room);
        let height = shown as i32 * BODY.1;
        whole.height - Self::STATUS - height - 2 * Self::FIELD_PADDING
    }

    /// Opens and closes the mode for views. Without a model, there is none.
    fn build_button(&self, width: i32) -> Option<Button<'static, Action>> {
        let label = if width < LEAST_WORDS {
            ""
        } else {
            "Build a view"
        };
        let (look, icon) = if self.builds {
            (Look::Filled, Icon::Close)
        } else {
            (Look::Quiet, Icon::Plus)
        };
        let has_model = !matches!(self.model, Model::Unavailable(_));
        has_model.then(|| Button::new(Some(Action::Build), label, look).icon(icon))
    }

    fn room_for_text(&self, scene: &mut Scene, width: i32) -> i32 {
        let button = self.build_button(width);
        let buttons = BUTTON + button.map_or(0, |button| scene.width_of(&button) + NEAR);
        (width - 2 * Self::FIELD_PADDING - buttons - 16).max(1)
    }

    fn draw_composer(&mut self, scene: &mut Scene, area: Rect, has_clock: bool) {
        let field = Rect {
            height: area.height - Self::STATUS,
            ..area
        };
        let height = field.height - 2 * Self::FIELD_PADDING;
        scene.fill(field, 16, RAISED);
        let edge = if self.focus.is_none() { EDGE } else { LINE };
        scene.outline(field, 16, edge, 1);
        scene.hit(field, Action::Write);

        let text = Rect {
            x: field.x + 18,
            y: field.y + Self::FIELD_PADDING,
            width: self.room_for_text(scene, area.width),
            height,
        };
        let focused = self.focus.is_none();
        let placeholder = if self.builds {
            "What do you need?"
        } else {
            "Write a message"
        };
        scene.editor(text, &mut self.editor, placeholder, focused);

        let button = Rect::new(
            field.right() - BUTTON - 7,
            field.bottom() - BUTTON - 7,
            BUTTON,
            BUTTON,
        );
        if let Some(build) = self.build_button(area.width) {
            let width = scene.width_of(&build);
            let place = At::new(button.x - NEAR - width, button.y, width);
            scene.buttons(place, &[build]);
        }
        self.draw_send(scene, button);

        let (mut status, warning) = self.status();
        let place = (field.x + 2, field.bottom() + 6);
        if has_clock {
            let line = (place.0, field.right() - 2, place.1);
            let room = self.draw_small_clock(scene, line) - place.0;
            status = scene.shortened(SMALL, Face::Regular, &status, room);
        }
        let color = if warning { AMBER } else { MUTED };
        scene.text(place, SMALL, Face::Regular, color, &status);
    }

    /// Sends what is written, or stops the answer.
    pub(crate) fn draw_send(&self, scene: &mut Scene, button: Rect) {
        let (x, y) = (button.x + button.width / 2, button.y + button.height / 2);
        if self.is_answering() {
            let hover = scene.active(button, 10, Action::Stop);
            scene.fill(button, 10, if hover { TEXT } else { PINK });
            scene.fill(Rect::new(x - 6, y - 6, 12, 12), 2, ON_PINK);
            return;
        }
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
}

/// A name with a value beside it. Returns the height.
fn draw_fact(scene: &mut Scene, (x, y): (i32, i32), width: i32, label: &str, value: &str) -> i32 {
    const LABEL: i32 = 92;
    scene.text((x, y), SMALL, Face::Regular, MUTED, label);
    let width = (width - LABEL).max(1);
    scene.paragraph((x + LABEL, y), SMALL, Face::Regular, TEXT, value, width) + 3
}

/// Why there is no word of the answer yet.
pub(crate) fn waiting(model: &Model, elsewhere: Option<&RemoteModel>) -> String {
    match (elsewhere, model) {
        (Some(model), _) => {
            let hint = match model.server {
                Server::Computer(_) => ". Loading it can take a few minutes",
                Server::Cloud(_) => "",
            };
            format!("Waiting for {}{hint}", described(model))
        }
        (None, Model::Reading { done, total }) if *total > 0 => {
            let percent = u64::from(*done) * 100 / u64::from(*total);
            format!("Reading your message, {} percent", percent.min(100))
        }
        _ => "Reading your message".into(),
    }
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
            return Some(waiting(model, elsewhere));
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
        End::Unable => parts.push("No model could answer this".to_string()),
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

fn own_model<'a>(model: &Model, name: &'a str) -> OwnModel<'a> {
    match model {
        _ if !name.is_empty() => OwnModel::Runs(name),
        Model::Away | Model::Loading(_) => OwnModel::Starting,
        _ => OwnModel::Missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use evolos_protocol::Cloud;

    #[test]
    fn a_model_that_still_loads_is_not_missing() {
        let failed = Model::Unavailable("its file is broken".into());
        let model = |model: &Model| own_model(model, "");
        assert_eq!(model(&Model::Away), OwnModel::Starting);
        assert_eq!(model(&Model::Loading(40)), OwnModel::Starting);
        assert_eq!(model(&failed), OwnModel::Missing);
        assert_eq!(own_model(&Model::Ready, "Usual"), OwnModel::Runs("Usual"));
    }

    #[test]
    fn whoever_waits_knows_for_whom() {
        let message = Message {
            author: Author::Model,
            text: String::new(),
            writer: None,
            result: None,
            page: None,
            view: None,
        };
        let reading = Model::Reading { done: 1, total: 4 };
        let note = |elsewhere| footnote(&message, Some(&reading), elsewhere, false).unwrap();
        assert_eq!(note(None), "Reading your message, 25 percent");
        let gemma = RemoteModel {
            server: Server::Computer("192.168.1.30:11434".parse().unwrap()),
            name: "gemma3:4b".into(),
        };
        let flash = RemoteModel {
            server: Server::Cloud(Cloud::Mistral),
            name: "flash".into(),
        };
        assert_eq!(note(Some(&flash)), "Waiting for flash from Mistral");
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
