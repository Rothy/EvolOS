//! Arranges Setup: the sections with their values, and the open one.

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_actions::Layout;
use evolos_elements::{
    flow::{At, Flow, Scroll},
    font::{Face, Fonts},
    icon::Icon,
    layout::{Page, plain},
    paint::{Item, Rect, Shape},
    scene::{Button, Drawn, Look, Scene},
    style::{
        AMBER, BODY, BUTTON, CARD_RADIUS, GAP, GROUND, HEADING, INSET, LINE, MARGIN, MUTED, NEAR,
        RADIUS, RAISED, RAISED_MORE, ROW, SMALL, TEXT, TITLE,
    },
};
use evolos_protocol::CellInfo;

use crate::{Action, Section, Setup, hardware, map::draw_map, network};

pub(crate) const TITLE_TEXT: &str = "EvolOS Setup";
const CANNOT_SAVE: &str =
    "EvolOS cannot save anything now. What you choose here lasts until you switch this PC off.";

/// From this width on, the open section stands beside the others.
const WIDE: i32 = 900;
const OVERVIEW: i32 = 352;
const CONTENT: i32 = 640;
/// Where the values begin, beside the names of the sections.
const VALUES: i32 = 142;
/// The strip that holds the button to close.
const STRIP: i32 = 60;
const LOGO: (i32, i32) = (150, 88);

/// The language model on this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnModel<'a> {
    Starting,
    Runs(&'a str),
    Missing,
}

/// What the program around Setup knows.
pub struct Known<'a> {
    pub cells: &'a [CellInfo],
    pub model: OwnModel<'a>,
    pub has_keyboard: bool,
    /// Somebody at another computer uses mouse and keyboard here.
    pub is_operated: bool,
}

impl Section {
    fn name(self) -> &'static str {
        match self {
            Section::Keyboard => "Keyboard",
            Section::Zone => "Time zone",
            Section::Model => "Language model",
            Section::Network => "Network",
            Section::Hardware => "Hardware",
            Section::Sound => "Sound",
            Section::Sharing => "Sharing",
            Section::Parts => "Install",
            Section::Place => "Runs from",
            Section::Updates => "Updates",
            Section::Power => "Power",
        }
    }
}

impl Setup {
    pub fn view(
        &mut self,
        fonts: &mut Fonts,
        (width, height): (i32, i32),
        known: &Known,
    ) -> Vec<Item> {
        let whole = Rect::new(0, 0, width, height);
        let mut items = self.draw(fonts, whole, known);
        if take(&mut self.jumps) {
            self.scroll.top = self.open_at.min(self.scroll.limit);
            items = self.draw(fonts, whole, known);
        }
        if take(&mut self.enters)
            && let Some(stop) = self.stops.get(self.inside.clone()).and_then(|s| s.first())
        {
            let stop = *stop;
            self.focus = Some(stop.action);
            self.show(&stop);
            items = self.draw(fonts, whole, known);
        }
        if self.awaits_models && self.section == Section::Model {
            self.scroll.by(self.others_at - self.scroll.area.y);
            let found = self.models.others().first().map(|&(index, _)| index);
            let found = found.map(Action::UseModel);
            let stop = self.stops.iter().find(|stop| Some(stop.action) == found);
            if let Some(&stop) = stop {
                self.awaits_models = false;
                self.focus = Some(stop.action);
            }
            items = self.draw(fonts, whole, known);
        }
        if take(&mut self.seeks_keys) {
            self.scroll.by(self.cloud_at - self.scroll.area.y);
            items = self.draw(fonts, whole, known);
        }
        if let Some(field) = self.wifi.seeks_field.take() {
            let field = Action::Write(field);
            let stop = self.stops.iter().find(|stop| stop.action == field);
            if let Some(&stop) = stop {
                self.show(&stop);
                items = self.draw(fonts, whole, known);
            }
        }
        if let Some(Action::LookForDriver(index)) = self.focus {
            // Whoever looked for a driver and found one can load it at once.
            let load = Action::LoadDriver(index);
            if self.stops.iter().any(|stop| stop.action == load) {
                self.focus = Some(load);
                items = self.draw(fonts, whole, known);
            }
        }
        let is_there = |focus| self.stops.iter().any(|stop| stop.action == focus);
        if self.focus.is_some_and(|focus| !is_there(focus)) {
            self.focus = Some(match self.question {
                Some(_) => Action::Cancel,
                None => Action::Open(self.section),
            });
            items = self.draw(fonts, whole, known);
        }
        items
    }

    fn draw(&mut self, fonts: &mut Fonts, whole: Rect, known: &Known) -> Vec<Item> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        if whole.width >= WIDE {
            self.draw_wide(&mut scene, whole, known);
        } else {
            self.draw_narrow(&mut scene, whole, known);
        }
        self.draw_question(&mut scene);
        let Drawn { items, hits, stops } = scene.finish();
        self.hits = hits;
        self.stops = stops;
        items
    }

    fn draw_wide(&mut self, scene: &mut Scene<Action>, whole: Rect, known: &Known) {
        let split = OVERVIEW + MARGIN + ((whole.width - 1068) / 2).max(0);
        let sheet = Rect::new(split, 0, whole.width - split, whole.height);
        let at = At::new(split - OVERVIEW, 0, OVERVIEW);
        let inner = OVERVIEW - 2 * INSET;

        let note = if self.cannot_save { CANNOT_SAVE } else { "" };
        let note = plain(scene.fonts, note, SMALL, Face::Regular, inner);
        let footer = BUTTON + i32::from(self.cannot_save) * (note.height + GAP);
        let introduction = plain(scene.fonts, self.introduction(), BODY, Face::Regular, inner);
        let head = LOGO.1 + GAP + TITLE.1 + NEAR + introduction.height + GAP;
        let rows = Section::ALL.len() as i32 * ROW;
        let free = whole.height - head - rows - GAP - footer;

        let place = At::new(at.x + INSET, 0, inner);
        let mut scroll = Scroll::default();
        let (top, button);
        if free >= 2 * MARGIN {
            top = free * 2 / 5;
            button = top + head + rows + GAP;
            self.draw_overview(scene, At { y: top, ..place }, &introduction, known);
        } else {
            top = 0;
            button = whole.height - MARGIN - footer;
            let area = Rect::new(0, 0, split, button - GAP);
            scroll = take(&mut self.overview);
            scene.scroll(area, area.width, &mut scroll, |scene, at| {
                self.draw_overview(scene, At { y: at.y, ..place }, &introduction, known);
                head + rows
            });
        }
        self.overview = scroll;

        scene.fill(sheet, 0, RAISED);
        let strip = Rect {
            height: STRIP,
            ..sheet
        };
        let area = Rect::new(sheet.x, STRIP, sheet.width, sheet.height - STRIP);
        let padding = ((sheet.width - CONTENT) / 2).clamp(28, 56);
        let lead = (top - STRIP - MARGIN).max(0);
        let first = scene.stops.len();
        let mut scroll = take(&mut self.scroll);
        scene.scroll(area, area.width, &mut scroll, |scene, at| {
            let width = CONTENT.min(sheet.width - 2 * padding);
            let at = At::new(sheet.x + padding, at.y + lead, width);
            let mut flow = Flow::new(at);
            flow.add(|at| scene.heading(at, 2, self.section.name()));
            flow.add(|at| self.draw_section(scene, at, known));
            lead + flow.height()
        });
        self.scroll = scroll;
        self.inside = first..scene.stops.len();
        self.open_at = 0;

        self.draw_main_button(scene, (place.x, button));
        if self.cannot_save {
            scene.page(&note, (place.x, button + BUTTON + GAP), AMBER);
        }
        draw_close(scene, strip);
    }

    /// The logo, a few words and all sections.
    fn draw_overview(&self, scene: &mut Scene<Action>, at: At, introduction: &Page, known: &Known) {
        let logo = Rect::new(at.x, at.y, LOGO.0, LOGO.1);
        draw_map(scene, known.cells, logo, 8, None);
        let mut y = logo.bottom() + GAP;
        y += scene.heading(At { y, ..at }, 1, TITLE_TEXT) + NEAR;
        scene.page(introduction, (at.x, y), MUTED);
        y += introduction.height + GAP;
        for section in Section::ALL {
            let row = Rect::new(at.x - INSET, y, OVERVIEW, ROW);
            if section == self.section {
                // Goes on below the sheet with its content.
                let width = row.width + RADIUS;
                scene.fill(Rect { width, ..row }, RADIUS, RAISED);
            }
            self.draw_row(scene, row, section, known);
            y += ROW;
        }
    }

    fn draw_narrow(&mut self, scene: &mut Scene<Action>, whole: Rect, known: &Known) {
        let width = CONTENT.min(whole.width - 2 * MARGIN).max(1);
        let left = (whole.width - width) / 2;
        let note = if self.cannot_save { CANNOT_SAVE } else { "" };
        let note = plain(scene.fonts, note, SMALL, Face::Regular, width);
        let footer = BUTTON + i32::from(self.cannot_save) * (note.height + NEAR) + 2 * INSET;
        let footer = Rect::new(0, whole.height - footer, whole.width, footer);

        let area = Rect::new(0, STRIP, whole.width, footer.y - STRIP);
        let mut scroll = take(&mut self.scroll);
        let mut inside = 0..0;
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let start = at.y;
            let mut flow = Flow::new(at);
            flow.add(|at| {
                let color = (BODY, Face::Regular, MUTED);
                let text = self.introduction();
                scene.paragraph((at.x, at.y), color.0, color.1, color.2, text, at.width)
            });
            flow.add(|at| {
                let mut y = at.y;
                for section in Section::ALL {
                    let below = scene.items.len();
                    let top = y;
                    let row = Rect::new(at.x, y, at.width, ROW);
                    self.draw_row(scene, row, section, known);
                    y += ROW;
                    if section != self.section {
                        continue;
                    }
                    self.open_at = top - start;
                    let first = scene.stops.len();
                    let content = At::new(at.x + INSET, y + NEAR, at.width - 2 * INSET);
                    y += NEAR + self.draw_section(scene, content, known) + MARGIN;
                    inside = first..scene.stops.len();
                    let rect = Rect::new(at.x, top, at.width, y - top);
                    let visible = rect.intersection(scene.clip);
                    if !visible.is_empty() {
                        let shape = Shape::Box {
                            rect,
                            radius: CARD_RADIUS,
                            color: RAISED,
                            border: None,
                        };
                        scene.items.insert(below, Item { shape, visible });
                    }
                }
                y - at.y
            });
            flow.height()
        });
        self.scroll = scroll;
        self.inside = inside;

        scene.fill(
            Rect {
                height: 1,
                ..footer
            },
            0,
            LINE,
        );
        self.draw_main_button(scene, (left, footer.y + INSET));
        if self.cannot_save {
            let place = (left, footer.y + INSET + BUTTON + NEAR);
            scene.page(&note, place, AMBER);
        }
        let logo = Rect::new(left, (STRIP - 26) / 2, 44, 26);
        draw_map(scene, known.cells, logo, 3, None);
        let place = (logo.right() + 12, (STRIP - HEADING.1) / 2);
        scene.text(place, HEADING, Face::Bold, TEXT, TITLE_TEXT);
        scene.fill(Rect::new(0, STRIP - 1, whole.width, 1), 0, LINE);
        draw_close(scene, Rect::new(0, 0, whole.width, STRIP));
    }

    fn introduction(&self) -> &'static str {
        if self.is_finished {
            "Everything you can set, in one place."
        } else {
            "Nothing here is required. Change what you like, or start right away."
        }
    }

    fn draw_main_button(&self, scene: &mut Scene<Action>, place: (i32, i32)) {
        let label = if self.is_finished {
            "Back to the chat"
        } else {
            "Start using EvolOS"
        };
        scene.button(place, Action::Finish, label, Look::Strong);
    }

    fn draw_row(&self, scene: &mut Scene<Action>, row: Rect, section: Section, known: &Known) {
        let action = Action::Open(section);
        let inner = Rect::new(row.x, row.y + 2, row.width, row.height - 4);
        let is_open = section == self.section;
        let button = Rect {
            width: row.width - 2 * NEAR,
            ..inner
        };
        if scene.active(button, RADIUS, action) && !is_open {
            scene.fill(button, RADIUS, RAISED_MORE);
        }
        let y = row.y + (ROW - BODY.1) / 2;
        let left = row.x + INSET;
        let face = if is_open { Face::Bold } else { Face::Regular };
        scene.text((left, y), BODY, face, TEXT, section.name());
        let value = self.value(section, known);
        let room = row.width - INSET - VALUES - INSET;
        let value = scene.shortened(BODY, Face::Regular, &value, room);
        scene.text((left + VALUES, y), BODY, Face::Regular, MUTED, &value);
    }

    /// What is chosen in a section, in a few words.
    fn value(&self, section: Section, known: &Known) -> String {
        match section {
            Section::Keyboard => layout_name(self.layout).into(),
            Section::Zone => match self.clock.local() {
                Some(local) => format!("{}, {}", self.clock.zone.city(), local.time(false)),
                None => self.clock.zone.city(),
            },
            Section::Model => match (&self.models.writer, known.model) {
                (Some(model), _) => model.name.clone(),
                (None, OwnModel::Runs(name)) => name.into(),
                (None, OwnModel::Starting) => "Starting".into(),
                (None, OwnModel::Missing) => "None".into(),
            },
            Section::Network => match self.network.first() {
                Some(state) => network::label(state.stage).into(),
                None => "Starting".into(),
            },
            Section::Hardware => match self.missing_drivers() {
                None => "Looking".into(),
                Some(0) => "All of it works".into(),
                Some(count) => format!("{count} without a driver"),
            },
            Section::Sound => self.sound.summary(),
            Section::Sharing => self.consents.summary().into(),
            Section::Parts => self.parts_summary(),
            Section::Place => self.place().into(),
            Section::Updates => self.updates.summary(),
            Section::Power => String::new(),
        }
    }

    /// Devices that nobody drives, once the report is there.
    pub(crate) fn missing_drivers(&self) -> Option<usize> {
        let mut sections = hardware::sections(self.hardware.as_deref()?);
        let missing = sections.find(|(heading, _)| *heading == hardware::MISSING);
        let works = |detail| self.runs_at(detail) == Some(true);
        Some(missing.map_or(0, |(_, lines)| {
            lines.filter(|(_, detail)| !works(detail)).count()
        }))
    }
}

pub fn layout_name(layout: Layout) -> &'static str {
    match layout {
        Layout::Us => "US",
        Layout::German => "German",
    }
}

fn draw_close(scene: &mut Scene<Action>, strip: Rect) {
    let place = (strip.height - BUTTON) / 2;
    let at = At::new(strip.right() - place - BUTTON, strip.y + place, BUTTON);
    let button = Button::new(Some(Action::Close), "", Look::Quiet).icon(Icon::Close);
    scene.buttons(at, &[button]);
}
