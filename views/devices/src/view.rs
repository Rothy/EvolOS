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
        MUTED, NEAR, RADIUS, RAISED, ROW, ROW_WITH_DETAIL, SMALL, TEXT,
    },
};
use evolos_protocol::{DeviceInfo, DeviceKind, MAX_FOLDERS, Standing, tags_text};

use crate::{
    Action, Devices, Field, Show, WifiAct, board,
    desk::ASKING,
    firmware::{self, Stick},
    folders::Folder,
    state::{Device, Question},
    words::{self, kind_name, right_name, right_text, since, version, wiring},
};

type Scene<'a> = AnyScene<'a, Action>;

/// From this width on, the list has columns.
const WIDE: i32 = 720;
pub(crate) const LIST: i32 = 1040;
pub(crate) const STRIP: i32 = 60;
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
        if self.question.is_none() {
            self.opener = None;
        }
        let whole = Rect::new(0, 0, width, height);
        let items = self.draw(fonts, whole);
        let is_there = |focus| self.stops.iter().any(|stop| stop.action == focus);
        if let Some(focus) = self.focus.filter(|&focus| !is_there(focus)) {
            // Whoever just used a switch stays there.
            let turned = focus.turned().filter(|&turned| is_there(turned));
            self.focus = turned.or(self.question.map(|_| Action::Cancel));
            return self.draw(fonts, whole);
        }
        items
    }

    fn draw(&mut self, fonts: &mut Fonts, whole: Rect) -> Vec<Item> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        match self.selected {
            None if self.wifi.is_open => self.draw_wifi(&mut scene, whole),
            _ if !self.has_any() => {
                draw_nothing(&mut scene, whole, [self.wifi_button(), self.unit_button()]);
            }
            _ if self.all.is_empty() => self.draw_only_plugged(&mut scene, whole),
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
        head.add(|at| self.draw_title(scene, at, "Devices"));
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
        // Without a word about the state of the devices, there is nothing to choose.
        let can_change = self.can_change();
        let shown = SHOWS.iter().position(|(show, _)| *show == self.shows);
        let kinds = KINDS.map(|(kind, name)| Choice::new(name, Some(Action::Kind(kind))));
        let kind = KINDS.iter().position(|(kind, _)| *kind == self.kind);
        head.add(|at| {
            let is_double = is_wide && can_change;
            let mut row = Row::new(at, if is_double { &[3, 2] } else { &[1] });
            if can_change {
                row.add(|at| scene.segments(at, "", &shows, shown));
            }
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
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_desk(scene, at));
            flow.add(|at| self.draw_not_taken(scene, at));
            flow.add(|at| self.draw_plugged(scene, at));
            flow.apart(|at| self.draw_rows(scene, at, is_wide));
            flow.height()
        });
        self.list = scroll;
    }

    /// Before the first device is paired, there is nothing to search.
    fn draw_only_plugged(&mut self, scene: &mut Scene, whole: Rect) {
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
        let mut scroll = take(&mut self.list);
        let area = Rect::new(0, STRIP, whole.width, whole.height - STRIP);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_title(scene, at, "Devices"));
            flow.add(|at| self.draw_desk(scene, at));
            flow.add(|at| self.draw_not_taken(scene, at));
            flow.add(|at| self.draw_plugged(scene, at));
            let text = "Paired devices appear here. You use them over your network, without the \
                        cable.";
            flow.add(|at| scene.note(at, text));
            let outside = |at: At| At::new(at.x - INSET, at.y, at.width + INSET);
            flow.add(|at| {
                let buttons = [self.wifi_button(), self.unit_button()];
                scene.buttons(outside(at), &buttons)
            });
            flow.height()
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
        let more = match self.count(self.shown()) {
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
        let can_change = self.can_change();
        let mut buttons = Vec::new();
        if can_change {
            buttons.push(ask(Action::AskFolders, folders.as_str(), Icon::Folder));
        }
        if !self.tags().is_empty() {
            buttons.push(ask(Action::AskTags, "Filter by tag", Icon::Search));
        }
        for (&label, text) in self.wanted.iter().zip(&wanted) {
            let button = Button::new(Some(Action::Tag(label)), text, Look::Outlined);
            buttons.push(button.icon(Icon::Close));
        }
        let filter = self.filter_labels();
        if let Some((label, turn, other)) = &filter {
            let end = Action::Wifi(WifiAct::EndFilter);
            let end = Button::new(Some(end), label, Look::Outlined);
            buttons.push(end.icon(Icon::Close));
            if !other.is_empty() {
                buttons.push(Button::new(Some(Action::Wifi(*turn)), other, Look::Quiet));
            }
        }
        if !more.is_empty() && can_change {
            buttons.push(ask(Action::AskMore, &more, Icon::Tag));
        }
        buttons.push(self.wifi_button());
        buttons.push(self.unit_button());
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
        let (state, color) = self.state(device);
        let line = if columns.len() > 1 {
            row.height
        } else {
            2 * 9 + BODY.1
        };
        let middle = row.y + line / 2;
        let dot = Rect::new(row.x + INSET, middle - DOT / 2, DOT, DOT);
        scene.fill(dot, DOT / 2, color);
        // Of a device that is away, a person wants to know since when.
        let is_updating = firmware::state(&info.update).is_some();
        let is_away = device.changed.is_none() && !info.is_connected && !is_updating;
        let is_away = is_away && self.can_change();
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
        let width = LIST.min(whole.width - 2 * MARGIN).max(1);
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
        let mut tags = take(&mut self.tags);
        let height = self.current().map_or(0, |device| {
            let info = &device.info;
            let mut flow = Flow::new(at);
            flow.add(|at| scene.heading(at, 1, &info.name));
            flow.near(|at| {
                let (text, color) = match self.is_asking() {
                    true => (ASKING, EDGE),
                    false => self.state(device),
                };
                scene.fill(
                    Rect::new(at.x, at.y + (BODY.1 - DOT) / 2, DOT, DOT),
                    DOT / 2,
                    color,
                );
                let shift = DOT + BESIDE;
                scene.body(At::new(at.x + shift, at.y, at.width - shift), text)
            });
            if !self.can_change() {
                self.draw_copy(scene, &mut flow, device, &mut tags);
                return flow.height() + MARGIN;
            }
            if let Some(problem) = &device.problem {
                flow.add(|at| scene.alert(at, Tone::Warning, "", problem));
            }
            if let Some(functions) = &device.changed {
                flow.add(|at| draw_changed(scene, at, functions, device.functions.is_empty()));
            }
            flow.add(|at| self.draw_tags(scene, at, device, &mut tags));
            if info.offers.functions {
                flow.apart(|at| board::draw(scene, at, device));
                if device.may_setup() {
                    flow.add(|at| {
                        let add = Some(Action::AddFunction);
                        let add = Button::new(add, "Add a connection", Look::Outlined);
                        scene.buttons(at, &[add.icon(Icon::Plus)])
                    });
                }
            }
            if info.kind == DeviceKind::Embedded {
                flow.apart(|at| self.draw_together(scene, at, device));
            }
            flow.apart(|at| {
                let weights: &[u32] = if at.width >= WIDE { &[1, 1] } else { &[1] };
                let mut row = Row::new(at, weights);
                row.add(|at| self.draw_facts(scene, at, device));
                row.add(|at| self.draw_rights(scene, at, device));
                row.height()
            });
            if info.kind == DeviceKind::Embedded {
                let stick = match self.keeps_list() {
                    true => Stick::Here,
                    false => Stick::Of(self.keeper()),
                };
                flow.apart(|at| firmware::draw(scene, at, device, &stick));
            }
            flow.apart(|at| {
                let remove = Button::new(Some(Action::Remove), "Remove device", Look::Outlined);
                scene.buttons(at, &[remove.icon(Icon::Trash)])
            });
            flow.height() + MARGIN
        });
        self.tags = tags;
        height
    }

    /// The page while the computer that keeps the list is away. It changes nothing.
    fn draw_copy(&self, scene: &mut Scene, flow: &mut Flow, device: &Device, editor: &mut Editor) {
        flow.add(|at| self.draw_desk(scene, at));
        if let Some(problem) = &device.problem {
            flow.add(|at| scene.alert(at, Tone::Warning, "", problem));
        }
        if self.edits_tags {
            // Nobody has to write them again.
            flow.add(|at| self.draw_tags(scene, at, device, editor));
        }
        let mut facts = Vec::from([("Type", String::from(kind_name(device.info.kind)))]);
        let tags = tags_text(&device.info.tags);
        if !tags.is_empty() && !self.edits_tags {
            facts.push(("Tags", tags));
        }
        facts.push(("New firmware", firmware::name(device.info.updates).into()));
        for one in &device.functions {
            facts.push((one.function.name.as_str(), wiring(&one.function)));
        }
        let facts: Vec<(&str, &str)> = facts
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        flow.add(|at| scene.facts(at, &facts));
        flow.apart(|at| self.draw_together(scene, at, device));
    }

    fn state(&self, device: &Device) -> (&'static str, u32) {
        if !self.can_change() {
            return ("Not known now", EDGE);
        }
        state(device)
    }

    fn draw_rights(&self, scene: &mut Scene, at: At, device: &Device) -> i32 {
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, "What EvolOS may do there"));
        for right in RIGHTS {
            let on = device.info.rights.has(right);
            let action = Some(Action::Allow(right, !on));
            flow.add(|at| scene.switch(at, right_name(right), on, action));
            flow.near(|at| scene.note(at, right_text(right)));
        }
        let may_setup = device.may_setup();
        flow.add(|at| {
            let name = Button::new(Some(Action::AskName), "Change the name", Look::Outlined);
            let mut buttons = Vec::from([name.icon(Icon::Edit)]);
            if may_setup && self.may(Action::AskNetwork) {
                let ask = Some(Action::AskNetwork);
                let network = Button::new(ask, "Change the Wi-Fi", Look::Outlined);
                buttons.push(network.icon(Icon::Network));
            }
            scene.buttons(at, &buttons)
        });
        if may_setup && !self.may(Action::AskNetwork) {
            let text = change_wifi_there(self.keeper().as_deref());
            flow.near(|at| scene.note(at, &text));
        }
        if device.info.rights.develop && !may_setup {
            let text = "More can be changed while the device is connected.";
            flow.near(|at| scene.note(at, text));
        }
        flow.height()
    }

    fn draw_facts(&self, scene: &mut Scene, at: At, device: &Device) -> i32 {
        let info = &device.info;
        let name = kind_name(info.kind);
        let kind = match info.chip.as_str() {
            "" => name.into(),
            chip => format!("{name}, {chip}"),
        };
        let address = info.address.map(|address| format!("{}", address.ip()));
        let mut facts = Vec::from([
            ("Type", kind),
            ("Version", version(info).into()),
            ("Last contact", since(info.last_contact, self.now)),
            ("Address", address.unwrap_or_else(|| "Not known".into())),
        ]);
        if let Some(text) = words::standing(info.standing).filter(|_| self.unit.is_some()) {
            facts.push(("Unit", text.into()));
        }
        if let Some(details) = &device.details {
            facts.extend(
                details
                    .network
                    .as_ref()
                    .filter(|_| !self.hides_wifi)
                    .map(|one| ("Wi-Fi", words::wifi(one))),
            );
            facts.push(("Running for", words::span(details.uptime_seconds.into())));
            facts.push(("Last start", words::start(details.start).into()));
            facts.push(("Memory", words::memory(details.free_memory)));
            if !details.own_name.is_empty() && details.own_name != info.name {
                facts.push(("Calls itself", details.own_name.clone()));
            }
            facts.push(("Hardware ID", words::id(details.id)));
        }
        let facts: Vec<(&str, &str)> = facts
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let mut flow = Flow::new(at);
        flow.add(|at| scene.heading(at, 3, "About this device"));
        flow.add(|at| scene.facts(at, &facts));
        flow.height()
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
        let now = tags_text(&device.info.tags);
        // A copy only knows what was there last.
        if now != self.old_tags && self.can_change() {
            // Saving replaces what somebody else wrote in the meantime.
            let text = match now.as_str() {
                "" => "Somebody has just removed the tags of this device.".into(),
                now => format!("Somebody has just changed the tags to \"{now}\"."),
            };
            flow.near(|at| scene.alert(at, Tone::Info, "", &text));
        }
        flow.add(|at| {
            let save = self.if_may(Action::SaveTags);
            let buttons = [
                Button::new(save, "Save tags", Look::Strong),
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
            flow.add(|at| self.draw_why_not(scene, at));
            if !self.draft.problem.is_empty() {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &self.draft.problem));
            }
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
                self.if_may(Action::Level(*group)).filter(|_| can),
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
        let title = match self.count(self.shown()) {
            1 => "Tag 1 device".into(),
            count => format!("Tag {count} devices"),
        };
        let mut scroll = take(&mut self.dialog);
        let mut tags = take(&mut self.tags);
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_why_not(scene, at));
            let text = "All devices in the list get these tags and keep their others. In a group, \
                        the new tag replaces the old one.";
            flow.add(|at| scene.body(at, text));
            flow.add(|at| self.draw_tags_field(scene, at, &mut tags));
            flow.add(|at| {
                let buttons = [
                    Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
                    Button::new(self.if_may(Action::Agree), "Add tags", Look::Strong),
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
            Some(Question::Unit) => return self.draw_unit(scene),
            Some(Question::Units) => return self.draw_units(scene),
            Some(Question::Allow) => return self.draw_allow(scene),
            Some(Question::Meeting) => return self.draw_meeting(scene),
            Some(Question::Manager(key)) => return self.draw_manager(scene, key),
            Some(Question::Access) => return self.draw_access_question(scene),
            Some(Question::Visits) => return self.draw_visits(scene),
            Some(Question::TakeOver) => return self.draw_take_over(scene),
            Some(Question::Changing) => return self.draw_changing(scene),
            Some(Question::RunThere(key)) => return self.draw_run_there(scene, key),
            Some(Question::MoreTags) => return self.draw_more_tags(scene),
            Some(Question::Wifi(step)) => return self.draw_wifi_dialog(scene, step),
            Some(Question::Use) => return self.draw_use_dialog(scene),
            Some(
                question @ (Question::Name
                | Question::Network
                | Question::Function(_)
                | Question::Pair(_)),
            ) => {
                return self.draw_setup(scene, question);
            }
            _ => {}
        }
        let (title, text, yes): (String, String, _) = match (self.question, self.current()) {
            (Some(Question::RemoveManager(key)), _) => {
                let (title, text) = self.remove_manager_text(key);
                (title, text, "Remove")
            }
            (Some(Question::EndUse), _) => {
                let (title, text) = self.end_use_text();
                (title, text, "End")
            }
            (Some(Question::Switch(place, on)), Some(device)) => {
                let name = device.functions.get(place).map(|one| &one.function.name);
                let name = name.map_or("", |name| name.as_str());
                let state = if on { "on" } else { "off" };
                (
                    format!("Turn {state} {name}?"),
                    "You said that this can do harm. Make sure that nobody is in danger.".into(),
                    if on { "Turn on" } else { "Turn off" },
                )
            }
            (Some(Question::Remove), Some(device)) => (
                format!("Remove {}?", device.info.name),
                self.remove_text(device),
                "Remove device",
            ),
            _ => return,
        };
        let cuts_off = match self.question {
            Some(Question::RemoveManager(key)) => self.is_operated_from(key),
            _ => false,
        };
        let about_wifi = match (self.question, self.current()) {
            (Some(Question::RemoveManager(key)), _) => self.wifi_of_manager(key),
            (Some(Question::Remove), Some(device)) => wifi_of_removed(&device.info).into(),
            _ => String::new(),
        };
        let mut scroll = take(&mut self.dialog);
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_why_not(scene, at));
            flow.add(|at| scene.body(at, &text));
            if !about_wifi.is_empty() {
                flow.add(|at| scene.body(at, &about_wifi));
            }
            if cuts_off {
                let text = "Whoever operates this computer from there is cut off at once. To come \
                            back, that EvolOS has to join the unit again, and somebody has to be \
                            here for it.";
                flow.add(|at| scene.alert(at, Tone::Warning, "", text));
            }
            flow.add(|at| {
                let buttons = [
                    Button::new(Some(Action::Cancel), "Cancel", Look::Outlined),
                    Button::new(self.if_may(Action::Agree), yes, Look::Danger),
                ];
                scene.buttons(at, &buttons)
            });
            flow.height()
        });
        self.dialog = scroll;
    }
}

/// What becomes of the Wi-Fi password on a device that a person removes. A computer has
/// no such password from EvolOS.
fn wifi_of_removed(info: &DeviceInfo) -> &'static str {
    match (info.kind, info.is_connected) {
        (DeviceKind::Computer, _) => "",
        (DeviceKind::Embedded, true) => "It also forgets your Wi-Fi.",
        (DeviceKind::Embedded, false) => {
            "It still knows your Wi-Fi password, and whoever has it can read it. If you remove it \
             while it is connected, it forgets the password."
        }
    }
}

/// The person read that a device forgets it, and that did not work.
pub fn keeps_wifi(name: &str) -> String {
    let name = words::plain(name);
    format!(
        "{name} is removed, but EvolOS did not reach it. It still knows your Wi-Fi password, and \
         whoever has it can read it."
    )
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

fn state(device: &Device) -> (&'static str, u32) {
    if let Some(state) = firmware::state(&device.info.update) {
        // Other functions are on the page too, and they can wait.
        state
    } else if device.changed.is_some() {
        let is_new = device.functions.is_empty();
        let text = ["Has other functions now", "Has new functions"][usize::from(is_new)];
        (text, AMBER)
    } else if device.info.is_connected && device.info.standing == Standing::Other {
        ("Obeys another EvolOS", AMBER)
    } else if device.info.is_connected {
        ("Connected", LIVING)
    } else if device.info.is_refused {
        ("Does not accept EvolOS any more", AMBER)
    } else {
        ("Not reached", EDGE)
    }
}

/// Another Wi-Fi needs a password, which only the computer with the list may send.
fn change_wifi_there(keeper: Option<&str>) -> String {
    match keeper {
        Some(name) => format!(
            "To give it another Wi-Fi, open its page on {name}, or plug it in here over USB."
        ),
        None => "To give it another Wi-Fi, open its page on the computer that keeps your list, or \
                 plug it in here over USB."
            .into(),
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

fn draw_nothing(scene: &mut Scene, whole: Rect, buttons: [Button<Action>; 2]) {
    let width = 480.min(whole.width - 2 * MARGIN).max(1);
    let at = At::new((whole.width - width) / 2, whole.height * 3 / 10, width);
    let text = "Connect a microcontroller with EvolOS Embedded to this PC by USB. It appears here, \
                and you can pair it.";
    let buttons = buttons.map(|button| Button {
        look: Look::Outlined,
        ..button
    });
    scene.empty(at, "No devices yet", text, &buttons);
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
