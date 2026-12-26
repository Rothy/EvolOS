//! Arranges the view: the list of devices with their folders, and the page of
//! the open one, with a part for everything it offers.

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_device::{Function, Right};
use evolos_elements::{
    content::Tone,
    editor::Editor,
    field::Field as TextField,
    flow::{At, Flow, Row},
    font::{Face, Fonts},
    icon::Icon,
    list::Entry,
    paint::{Item, Rect},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    select::Choice,
    style::{
        AMBER, BESIDE, BODY, BUTTON, DOT, EDGE, GAP, GROUND, ICON, INSET, LINE, LIVING, MARGIN,
        MUTED, NEAR, RADIUS, RAISED, RAISED_MORE, ROW, ROW_WITH_DETAIL, SMALL, STROKE, TEXT,
    },
};
use evolos_protocol::{DeviceKind, FunctionInfo, Harm, MAX_FOLDERS, tags_text};

use crate::{
    Action, Devices, Field, Show,
    folders::Folder,
    state::{Device, Question, is_bus, is_output},
    words::{kind_name, right_name, right_text, since, version, wiring},
};

type Scene<'a> = AnyScene<'a, Action>;

/// From this width on, the list has columns.
const WIDE: i32 = 720;
const LIST: i32 = 1040;
const CONTENT: i32 = 640;
const STRIP: i32 = 60;
/// The chip at the top of the wires.
const CHIP: i32 = 40;
/// From the left edge to the wire, and from there to the end of a branch.
const WIRE: i32 = 20;
const BRANCH: i32 = 22;
const LAMP: i32 = 12;
const SHOWS: [(Show, &str); 4] = [
    (Show::All, "All"),
    (Show::NeedsYou, "Needs you"),
    (Show::Connected, "Connected"),
    (Show::NotReached, "Not reached"),
];
const KINDS: [(Option<DeviceKind>, &str); 3] = [
    (None, "Every type"),
    (Some(DeviceKind::Computer), "EvolOS"),
    (Some(DeviceKind::Embedded), "Embedded"),
];
const RIGHTS: [Right; 3] = [Right::Observe, Right::Control, Right::Develop];

impl Devices {
    pub fn view(&mut self, fonts: &mut Fonts, (width, height): (i32, i32)) -> Vec<Item> {
        let whole = Rect::new(0, 0, width, height);
        let items = self.draw(fonts, whole);
        let is_there = |focus| self.stops.iter().any(|stop| stop.action == focus);
        if self.focus.is_some_and(|focus| !is_there(focus)) {
            self.focus = self.question.map(|_| Action::Cancel);
            return self.draw(fonts, whole);
        }
        items
    }

    fn draw(&mut self, fonts: &mut Fonts, whole: Rect) -> Vec<Item> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        match self.selected {
            _ if self.all.is_empty() => draw_nothing(&mut scene, whole),
            Some(_) => self.draw_page(&mut scene, whole),
            None => self.draw_overview(&mut scene, whole),
        }
        draw_close(&mut scene, whole);
        self.draw_question(&mut scene);
        let Drawn { items, hits, stops } = scene.finish();
        self.hits = hits;
        self.stops = stops;
        items
    }

    /// The list with its search and filters, which stay while it scrolls.
    fn draw_overview(&mut self, scene: &mut Scene, whole: Rect) {
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, MARGIN, width);
        let is_wide = width >= WIDE;
        let mut search = take(&mut self.search);
        let mut head = Flow::new(at);
        head.add(|at| scene.heading(at, 1, "Devices"));
        head.add(|at| {
            let field = TextField {
                label: "",
                placeholder: "Search by name, tag, type or version",
                error: "",
            };
            let action = Some(Action::Write(Field::Search));
            scene.field(at, &field, &mut search, action)
        });
        self.search = search;
        let labels = SHOWS.map(|(show, name)| format!("{name} {}", self.count(show)));
        let mut shows: Vec<Choice<Action>> = Vec::new();
        for ((show, _), label) in SHOWS.iter().zip(&labels) {
            shows.push(Choice::new(label, Some(Action::Show(*show))));
        }
        let shown = SHOWS.iter().position(|(show, _)| *show == self.shows);
        let kinds = KINDS.map(|(kind, name)| Choice::new(name, Some(Action::Kind(kind))));
        let kind = KINDS.iter().position(|(kind, _)| *kind == self.kind);
        head.add(|at| {
            let mut row = Row::new(at, if is_wide { &[3, 2] } else { &[1] });
            row.add(|at| scene.segments(at, "", &shows, shown));
            row.add(|at| scene.segments(at, "", &kinds, kind));
            row.height()
        });
        // The labels of quiet buttons begin where everything else does.
        let outside = |at: At| At::new(at.x - INSET, at.y, at.width + INSET);
        head.add(|at| self.draw_tools(scene, outside(at)));
        if !self.path.is_empty() {
            head.near(|at| self.draw_path(scene, outside(at)));
        }
        let top = at.y + head.height() + GAP;
        // On a tiny screen, everything scrolls out of the way instead.
        let area = Rect::new(0, top, whole.width, (whole.height - top).max(ROW));
        let mut scroll = take(&mut self.list);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            self.draw_rows(scene, at, is_wide)
        });
        self.list = scroll;
    }

    /// The folders, the wanted tags and what can be done with the whole list.
    fn draw_tools(&self, scene: &mut Scene, at: At) -> i32 {
        let levels: Vec<&str> = self.levels.iter().map(|&one| self.words.get(one)).collect();
        let folders = match levels[..] {
            [] => "Folders".into(),
            _ => format!("Folders: {}", levels.join(", ")),
        };
        let more = match self.count(self.shows) {
            0 => String::new(),
            1 => "Tag this one".into(),
            count => format!("Tag these {count}"),
        };
        let wanted: Vec<String> = self
            .wanted
            .iter()
            .map(|&one| self.words.text(one))
            .collect();
        let ask = |action, label, icon| Button::new(Some(action), label, Look::Quiet).icon(icon);
        let mut buttons = Vec::from([ask(Action::AskFolders, folders.as_str(), Icon::Folder)]);
        if !self.tags().is_empty() {
            buttons.push(ask(Action::AskTags, "Filter by tag", Icon::Search));
        }
        for (&label, text) in self.wanted.iter().zip(&wanted) {
            let button = Button::new(Some(Action::Tag(label)), text, Look::Outlined);
            buttons.push(button.icon(Icon::Close));
        }
        if !more.is_empty() {
            buttons.push(ask(Action::AskMore, &more, Icon::Tag));
        }
        scene.buttons(at, &buttons)
    }

    /// The way back from the open folder.
    fn draw_path(&self, scene: &mut Scene, at: At) -> i32 {
        let first = Button::new(Some(Action::Up(0)), "All devices", Look::Quiet);
        let mut buttons = Vec::from([first]);
        for (index, &value) in self.path.iter().enumerate() {
            let depth = index + 1;
            let action = (depth < self.path.len()).then_some(Action::Up(depth));
            let button = Button::new(action, self.words.get(value), Look::Quiet);
            buttons.push(button.icon(Icon::Right));
        }
        scene.buttons(at, &buttons)
    }

    fn draw_rows(&self, scene: &mut Scene, at: At, is_wide: bool) -> i32 {
        let (folders, found) = self.listed();
        if folders.is_empty() && found.is_empty() {
            return scene.empty(at, "Nothing fits", "Change the search or the filters.", &[]);
        }
        let columns = columns(at, is_wide);
        let mut y = at.y;
        if is_wide {
            for (&(x, _), title) in columns
                .iter()
                .zip(["Name", "Tags", "Type", "Version", "State"])
            {
                scene.text((x, y), SMALL, Face::Regular, MUTED, title);
            }
            y += SMALL.1 + NEAR;
        }
        let height = if is_wide { ROW } else { ROW_WITH_DETAIL };
        for folder in folders {
            let row = Rect::new(at.x, y, at.width, ROW);
            y += ROW;
            if scene.active(row, RADIUS, Action::Folder(folder.value)) {
                scene.fill(row, RADIUS, RAISED);
            }
            if !row.intersection(scene.clip).is_empty() {
                self.draw_folder(scene, row, &folder);
            }
            scene.fill(Rect::new(row.x, row.bottom() - 1, row.width, 1), 0, LINE);
        }
        for device in found {
            let row = Rect::new(at.x, y, at.width, height);
            y += height;
            if scene.active(row, RADIUS, Action::Open(device.info.key)) {
                scene.fill(row, RADIUS, RAISED);
            }
            // With hundreds of devices, only what can be seen is worth its time.
            if !row.intersection(scene.clip).is_empty() {
                self.draw_row(scene, row, device, &columns);
            }
            scene.fill(Rect::new(row.x, row.bottom() - 1, row.width, 1), 0, LINE);
        }
        y - at.y
    }

    fn draw_folder(&self, scene: &mut Scene, row: Rect, folder: &Folder) {
        let color = if folder.needs_you { AMBER } else { MUTED };
        let place = (row.x + INSET - (ICON - DOT) / 2, row.y + (ROW - ICON) / 2);
        scene.icon(place, Icon::Folder, color);
        let count = match folder.count {
            1 => "1 device".into(),
            count => format!("{count} devices"),
        };
        let y = row.y + (ROW - BODY.1) / 2;
        let end = row.right() - INSET - text_width(scene, &count);
        scene.text((end, y), BODY, Face::Regular, MUTED, &count);
        let left = row.x + INSET + DOT + BESIDE;
        let name = self.words.get(folder.value);
        let name = scene.shortened(BODY, Face::Bold, name, end - BESIDE - left);
        scene.text((left, y), BODY, Face::Bold, TEXT, &name);
    }

    fn draw_row(&self, scene: &mut Scene, row: Rect, device: &Device, columns: &[(i32, i32)]) {
        let info = &device.info;
        let (state, color) = state(device);
        let line = if columns.len() > 1 {
            row.height
        } else {
            2 * 9 + BODY.1
        };
        let middle = row.y + line / 2;
        let dot = Rect::new(row.x + INSET, middle - DOT / 2, DOT, DOT);
        scene.fill(dot, DOT / 2, color);
        // Of a device that is away, a person wants to know since when.
        let is_away = device.changed.is_none() && !info.is_connected;
        let state = match info.last_contact {
            Some(_) if is_away && !info.is_refused => {
                let ago = since(info.last_contact, self.now).to_lowercase();
                format!("Last seen {ago}")
            }
            _ => state.into(),
        };
        let tags = self.short_tags(device);
        let kind = kind_name(info.kind);
        let texts = [&info.name, &tags, kind, version(info), &state];
        for (place, (&(x, width), text)) in columns.iter().zip(texts).enumerate() {
            let is_name = place == 0;
            let color = if is_name { TEXT } else { MUTED };
            let text = scene.shortened(BODY, Face::Regular, text, width);
            scene.text((x, middle - BODY.1 / 2), BODY, Face::Regular, color, &text);
        }
        if let [(x, width)] = *columns {
            let text = format!("{}, {}", kind_name(info.kind), state);
            let text = scene.shortened(SMALL, Face::Regular, &text, width);
            scene.text((x, row.y + 9 + BODY.1), SMALL, Face::Regular, MUTED, &text);
        }
    }

    fn draw_page(&mut self, scene: &mut Scene, whole: Rect) {
        let width = CONTENT.min(whole.width - 2 * MARGIN).max(1);
        let back = Button::new(Some(Action::Back), "All devices", Look::Quiet).icon(Icon::Left);
        let place = At::new(
            (whole.width - width) / 2 - INSET,
            (STRIP - BUTTON) / 2,
            width,
        );
        scene.buttons(At::new(place.x.max(0), place.y, width), &[back]);
        let area = Rect::new(0, STRIP, whole.width, whole.height - STRIP);
        let mut scroll = take(&mut self.scroll);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            self.draw_device(scene, at)
        });
        self.scroll = scroll;
    }

    fn draw_device(&mut self, scene: &mut Scene, at: At) -> i32 {
        let mut about = take(&mut self.about);
        let mut tags = take(&mut self.tags);
        let height = self.current().map_or(0, |device| {
            let info = &device.info;
            let mut flow = Flow::new(at);
            flow.add(|at| scene.heading(at, 1, &info.name));
            if let Some(problem) = &device.problem {
                flow.add(|at| scene.alert(at, Tone::Warning, "", problem));
            }
            if let Some(functions) = &device.changed {
                flow.add(|at| draw_changed(scene, at, functions, device.functions.is_empty()));
            }
            flow.add(|at| {
                let name = kind_name(info.kind);
                let kind = match info.chip.as_str() {
                    "" => name.into(),
                    chip => format!("{name}, {chip}"),
                };
                let contact = since(info.last_contact, self.now);
                let address = info.address.map(|address| format!("{}", address.ip()));
                let address = address.as_deref().unwrap_or("Not known");
                let facts = [
                    ("State", state(device).0),
                    ("Type", &kind),
                    ("Version", version(info)),
                    ("Last contact", &contact),
                    ("Address", address),
                ];
                scene.facts(at, &facts)
            });
            flow.add(|at| self.draw_tags(scene, at, device, &mut tags));
            flow.apart(|at| scene.heading(at, 3, "What this EvolOS may do there"));
            for right in RIGHTS {
                let on = info.rights.has(right);
                let action = Some(Action::Allow(right, !on));
                flow.add(|at| scene.switch(at, right_name(right), on, action));
                flow.near(|at| scene.note(at, right_text(right)));
            }
            if info.offers.functions {
                flow.apart(|at| scene.heading(at, 3, "What is connected to it"));
                flow.add(|at| self.draw_wires(scene, at, device, &mut about));
            }
            flow.apart(|at| {
                let remove = Button::new(Some(Action::Remove), "Remove device", Look::Outlined);
                scene.buttons(at, &[remove.icon(Icon::Trash)])
            });
            flow.height() + MARGIN
        });
        self.about = about;
        self.tags = tags;
        height
    }

    fn draw_tags(&self, scene: &mut Scene, at: At, device: &Device, editor: &mut Editor) -> i32 {
        let mut flow = Flow::new(at);
        if !self.edits_tags {
            let text = match tags_text(&device.info.tags) {
                text if text.is_empty() => "Add tags".into(),
                text => text,
            };
            let button = Button::new(Some(Action::EditTags), &text, Look::Outlined);
            flow.add(|at| scene.buttons(at, &[button.icon(Icon::Tag)]));
            return flow.height();
        }
        flow.add(|at| self.draw_tags_field(scene, at, editor));
        flow.add(|at| {
            let buttons = [
                Button::new(Some(Action::SaveTags), "Save tags", Look::Strong),
                Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
            ];
            scene.buttons(at, &buttons)
        });
        flow.height()
    }

    fn draw_tags_field(&self, scene: &mut Scene, at: At, editor: &mut Editor) -> i32 {
        let mut flow = Flow::new(at);
        let field = TextField {
            label: "Tags",
            placeholder: "Place: Berlin, Room: Lab, important",
            error: &self.tags_problem,
        };
        flow.add(|at| scene.field(at, &field, editor, Some(Action::Write(Field::Tags))));
        let text =
            "Separate tags with commas. Groups such as \"Place: Berlin\" can become folders.";
        flow.near(|at| scene.note(at, text));
        flow.height()
    }

    /// The chip, and below it a wire with a branch for each function.
    fn draw_wires(
        &self,
        scene: &mut Scene,
        at: At,
        device: &Device,
        about: &mut evolos_elements::editor::Editor,
    ) -> i32 {
        let info = &device.info;
        let label = match info.chip.as_str() {
            "" => "Not known yet",
            chip => chip,
        };
        let label = scene.shortened(BODY, Face::Regular, label, at.width - 64);
        let words = text_width(scene, &label);
        let chip = Rect::new(at.x, at.y, words + 2 * INSET + 28, CHIP);
        scene.fill(chip, 6, RAISED_MORE);
        scene.outline(chip, 6, EDGE, 1);
        scene.icon((chip.x + 10, chip.y + 10), Icon::Chip, MUTED);
        let place = (chip.x + 38, chip.y + (CHIP - BODY.1) / 2);
        scene.text(place, BODY, Face::Regular, TEXT, &label);

        let wire = at.x + WIRE;
        let mut y = chip.bottom();
        if device.functions.is_empty() {
            let text = if device.changed.is_some() {
                "Nothing here is accepted yet."
            } else {
                "Nothing is described yet."
            };
            let place = At::new(at.x, y + GAP, at.width);
            return CHIP + GAP + scene.note(place, text);
        }
        let mut last = y;
        for (place, function) in device.functions.iter().enumerate() {
            let left = wire + BRANCH + LAMP + 12;
            let inner = At::new(left, y + GAP, at.x + at.width - left);
            let middle = inner.y + BUTTON / 2;
            let (color, is_on) = match function.on {
                Some(true) => (LIVING, true),
                Some(false) => (EDGE, false),
                None if is_bus(&function.function) => (EDGE, false),
                None => (AMBER, false),
            };
            scene.line((wire, middle), (wire + BRANCH, middle), STROKE, color);
            let lamp = Rect::new(wire + BRANCH, middle - LAMP / 2, LAMP, LAMP);
            if is_on {
                scene.fill(lamp, LAMP / 2, color);
            } else {
                scene.outline(lamp, LAMP / 2, color, STROKE);
            }
            last = middle;
            y = inner.y + self.draw_function(scene, inner, device, (place, function), about);
        }
        scene.line((wire, chip.bottom()), (wire, last), STROKE, EDGE);
        y - at.y
    }

    fn draw_function(
        &self,
        scene: &mut Scene,
        at: At,
        device: &Device,
        (place, info): (usize, &FunctionInfo),
        about: &mut Editor,
    ) -> i32 {
        let is_open = self.details == Some(place);
        let is_fine = device.info.is_connected && device.changed.is_none();
        let mut right = at.x + at.width;
        if is_output(&info.function) {
            let on = info.on != Some(true);
            let label = if on { "Turn on" } else { "Turn off" };
            let may = is_fine && device.info.rights.control;
            let action = may.then_some(Action::Switch(place, on));
            let button = Button::new(action, label, Look::Outlined);
            let width = scene.width_of(&button);
            right -= width;
            scene.buttons(At::new(right, at.y, width), &[button]);
        }
        let state = match info.on {
            Some(true) => "On",
            Some(false) => "Off",
            // Many parts are there, and each has values of its own.
            None if is_bus(&info.function) => "",
            None => "Not known",
        };
        let y = at.y + (BUTTON - BODY.1) / 2;
        let width = text_width(scene, state);
        right -= width + INSET;
        let color = if info.on == Some(true) { LIVING } else { MUTED };
        scene.text((right, y), BODY, Face::Regular, color, state);

        let room = (right - INSET - at.x).max(0);
        let name = Rect::new(at.x - 8, at.y, room, BUTTON);
        if scene.active(name, RADIUS, Action::Details(place)) {
            scene.fill(name, RADIUS, RAISED_MORE);
        }
        let text = scene.shortened(BODY, Face::Bold, &info.function.name, room - 16);
        scene.text((at.x, y), BODY, Face::Bold, TEXT, &text);

        let mut flow = Flow::new(At {
            y: at.y + BUTTON,
            ..at
        });
        if !is_open {
            flow.near(|at| scene.note(at, &said(info)));
            return BUTTON + flow.height();
        }
        flow.near(|at| scene.note(at, &wiring(&info.function)));
        flow.add(|at| {
            let field = TextField {
                label: "What is connected here?",
                placeholder: "For example: lamp at the gate",
                error: "",
            };
            scene.field(at, &field, about, Some(Action::Write(Field::About)))
        });
        if is_output(&info.function) {
            let choices = [
                Choice::new("Harmless", Some(Action::Harm(Harm::Harmless))),
                Choice::new("Can do harm", Some(Action::Harm(Harm::Possible))),
            ];
            let selected = match info.said.harm {
                Harm::Unknown => None,
                Harm::Harmless => Some(0),
                Harm::Possible => Some(1),
            };
            let label = "What if it is switched on by mistake?";
            flow.add(|at| scene.segments(at, label, &choices, selected));
            let text = "Motors, heaters and locks can do harm. EvolOS asks you each time before \
                        it switches them.";
            flow.near(|at| scene.note(at, text));
        }
        flow.add(|at| {
            let save = Button::new(Some(Action::Save), "Save", Look::Outlined);
            scene.buttons(at, &[save])
        });
        BUTTON + flow.height() + NEAR
    }

    /// The groups or tags to choose from. Each choice counts at once.
    fn draw_choice(
        &mut self,
        scene: &mut Scene,
        title: &str,
        text: &str,
        entries: &[Entry<Action>],
    ) {
        let mut scroll = take(&mut self.dialog);
        scene.dialog(title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.body(at, text));
            flow.add(|at| scene.list(at, entries));
            flow.add(|at| {
                let done = Button::new(Some(Action::Cancel), "Done", Look::Strong);
                scene.buttons(at, &[done])
            });
            flow.height()
        });
        self.dialog = scroll;
    }

    fn draw_folder_choice(&mut self, scene: &mut Scene) {
        let mut rows = Vec::new();
        for (group, count) in self.groups() {
            let level = self.levels.iter().position(|&one| one == group);
            let trailing = match level {
                Some(level) => format!("Level {}", level + 1),
                None => format!("{count}"),
            };
            rows.push((group, String::from(self.words.get(group)), level, trailing));
        }
        let is_full = self.levels.len() >= MAX_FOLDERS;
        let entry = |(group, title, level, trailing): &'_ (_, String, Option<usize>, String)| {
            let can = level.is_some() || !is_full;
            (
                can.then_some(Action::Level(*group)),
                title.clone(),
                level.is_some(),
                trailing.clone(),
            )
        };
        let rows: Vec<_> = rows.iter().map(entry).collect();
        let entries: Vec<Entry<Action>> = rows
            .iter()
            .map(|(action, title, is_selected, trailing)| Entry {
                title,
                trailing,
                is_selected: *is_selected,
                action: *action,
                ..Entry::default()
            })
            .collect();
        let text = "Choose up to three groups, the outer folder first. No device has to move for \
                    this.";
        self.draw_choice(scene, "Folders", text, &entries);
    }

    fn draw_tag_choice(&mut self, scene: &mut Scene) {
        let rows: Vec<(Action, String, bool, String)> = self
            .tags()
            .into_iter()
            .map(|(label, count)| {
                let is_wanted = self.wanted.contains(&label);
                let title = self.words.text(label);
                (Action::Tag(label), title, is_wanted, format!("{count}"))
            })
            .collect();
        let entries: Vec<Entry<Action>> = rows
            .iter()
            .map(|(action, title, is_selected, trailing)| Entry {
                title,
                trailing,
                is_selected: *is_selected,
                action: Some(*action),
                ..Entry::default()
            })
            .collect();
        let text = "The list shows only devices with the tags you choose.";
        self.draw_choice(scene, "Filter by tag", text, &entries);
    }

    fn draw_more_tags(&mut self, scene: &mut Scene) {
        let title = match self.count(self.shows) {
            1 => "Tag 1 device".into(),
            count => format!("Tag {count} devices"),
        };
        let mut scroll = take(&mut self.dialog);
        let mut tags = take(&mut self.tags);
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            let text = "All devices in the list get these tags and keep their others. In a group, \
                        the new tag replaces the old one.";
            flow.add(|at| scene.body(at, text));
            flow.add(|at| self.draw_tags_field(scene, at, &mut tags));
            flow.add(|at| {
                let buttons = [
                    Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
                    Button::new(Some(Action::Agree), "Add tags", Look::Strong),
                ];
                scene.buttons(at, &buttons)
            });
            flow.height()
        });
        self.tags = tags;
        self.dialog = scroll;
    }

    fn draw_question(&mut self, scene: &mut Scene) {
        match self.question {
            Some(Question::Folders) => return self.draw_folder_choice(scene),
            Some(Question::Tags) => return self.draw_tag_choice(scene),
            Some(Question::MoreTags) => return self.draw_more_tags(scene),
            _ => {}
        }
        let (Some(question), Some(device)) = (self.question, self.current()) else {
            return;
        };
        let (title, text, yes): (String, String, _) = match question {
            Question::Switch(place, on) => {
                let name = device.functions.get(place).map(|one| &one.function.name);
                let name = name.map_or("", |name| name.as_str());
                let state = if on { "on" } else { "off" };
                (
                    format!("Turn {state} {name}?"),
                    "You said that this can do harm. Make sure that nobody is in danger.".into(),
                    if on { "Turn on" } else { "Turn off" },
                )
            }
            Question::Folders | Question::Tags | Question::MoreTags => return,
            Question::Remove => (
                format!("Remove {}?", device.info.name),
                "EvolOS forgets this device and cannot use it any more. The device still knows \
                 this EvolOS until you remove it there with a cable."
                    .into(),
                "Remove device",
            ),
        };
        let mut scroll = take(&mut self.dialog);
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.body(at, &text));
            flow.add(|at| {
                let buttons = [
                    Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
                    Button::new(Some(Action::Agree), yes, Look::Danger),
                ];
                scene.buttons(at, &buttons)
            });
            flow.height()
        });
        self.dialog = scroll;
    }
}

/// Left edge and width of each column. Without enough width there is only one.
fn columns(at: At, is_wide: bool) -> Vec<(i32, i32)> {
    const SHARES: [i32; 5] = [30, 26, 12, 10, 22];
    let left = at.x + INSET + DOT + BESIDE;
    let whole = (at.width - 2 * INSET - DOT - BESIDE).max(1);
    if !is_wide {
        return Vec::from([(left, whole)]);
    }
    let mut x = left;
    let column = |share| {
        let width = whole * share / 100;
        x += width;
        (x - width, width - BESIDE)
    };
    SHARES.into_iter().map(column).collect()
}

/// What a person said, which the device cannot know.
fn said(info: &FunctionInfo) -> String {
    let about = info.said.about.as_str();
    let harm = match info.said.harm {
        Harm::Possible => "can do harm",
        Harm::Harmless | Harm::Unknown => "",
    };
    match (about, harm) {
        ("", "") => "Say what is connected here".into(),
        ("", harm) => format!("You said: {harm}"),
        (about, "") => format!("You said: {about}"),
        (about, harm) => format!("You said: {about}, {harm}"),
    }
}

fn state(device: &Device) -> (&'static str, u32) {
    if device.changed.is_some() {
        let is_new = device.functions.is_empty();
        let text = ["Has other functions now", "Has new functions"][usize::from(is_new)];
        (text, AMBER)
    } else if device.info.is_connected {
        ("Connected", LIVING)
    } else if device.info.is_refused {
        ("Does not accept this EvolOS", AMBER)
    } else {
        ("Not reached", EDGE)
    }
}

fn draw_changed(scene: &mut Scene, at: At, functions: &[Function], is_new: bool) -> i32 {
    let mut flow = Flow::new(at);
    let (title, text) = if is_new {
        (
            "This device has functions you have not seen yet",
            "EvolOS uses them once you have looked at them.",
        )
    } else {
        (
            "This device has other functions now",
            "Somebody changed them, for example with a cable. EvolOS does nothing with this \
             device until you have looked at them.",
        )
    };
    flow.add(|at| scene.alert(at, Tone::Warning, title, text));
    for function in functions {
        flow.near(|at| {
            let text = format!("{}: {}", function.name, wiring(function));
            scene.body(at, &text)
        });
    }
    if functions.is_empty() {
        flow.near(|at| scene.body(at, "It has none any more."));
    }
    flow.add(|at| {
        let accept = Button::new(Some(Action::Accept), "Use these functions", Look::Strong);
        scene.buttons(at, &[accept])
    });
    flow.height() + GAP
}

fn draw_nothing(scene: &mut Scene, whole: Rect) {
    let width = 480.min(whole.width - 2 * MARGIN).max(1);
    let at = At::new((whole.width - width) / 2, whole.height * 3 / 10, width);
    let text = "Once a device is paired with this EvolOS, it appears here.";
    scene.empty(at, "No devices yet", text, &[]);
}

fn draw_close(scene: &mut Scene, whole: Rect) {
    let place = (STRIP - BUTTON) / 2;
    let at = At::new(whole.width - place - BUTTON, place, BUTTON);
    let button = Button::new(Some(Action::Close), "", Look::Quiet).icon(Icon::Close);
    scene.buttons(at, &[button]);
}

fn text_width(scene: &mut Scene, text: &str) -> i32 {
    scene.fonts.width(BODY.style(Face::Regular), text) as i32 + 1
}
