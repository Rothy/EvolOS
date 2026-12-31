//! The page of one net: its name, what comes in by itself, and a mark for each device.
//! See docs/adr/0057-the-net-of-automations.md#several-nets

use alloc::{collections::BTreeMap, string::String, string::ToString, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    editor::{Edit, Editor},
    field::Field,
    flow::{At, Flow, Scroll},
    font::{Face, Fonts},
    names::{in_order, small},
    paint::Rect,
    scene::{Button, Look},
    select::Choice,
    style::{
        BESIDE, BODY, BUTTON, GAP, LINE, MARGIN, MARK, MUTED, NEAR, RADIUS, ROW, SMALL, TITLE,
    },
};
use evolos_protocol::{AutomationRequest, Joins, MAX_JOINED, MAX_NET_NAME, MAX_NETS, Net, Tag};
use evolos_setup::key_of;

use super::{
    dials::toggle,
    state::{Page, Step},
    words,
};
use crate::{
    nets::About,
    state::{Action, Automation},
    view::{STRIP, Scene, is_seen},
};

const MOST_LETTERS: usize = 40;
const WIDTH: i32 = 760;

/// What a person does on this page. A tag has a number that says which one it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditStep {
    Name,
    Everything,
    Tagged,
    Nothing,
    Tag(u64),
    Device([u8; 16]),
    Save,
    Cancel,
    AskToRemove(bool),
    Remove,
}

/// A device as the page shows it.
struct Row {
    owner: [u8; 16],
    name: String,
    tags: Vec<Tag>,
}

pub(crate) struct NetEdit {
    /// The net that it changes, as it was.
    before: Option<(u32, Net)>,
    net: Net,
    pub name: Editor,
    pub scroll: Scroll,
    /// `None` after a change, until somebody looks.
    rows: Option<Vec<Row>>,
    pub is_asked: bool,
    sent: Option<Net>,
    is_removing: bool,
    is_new_elsewhere: bool,
    is_gone: bool,
    has_keyboard: bool,
}

const fn act(step: EditStep) -> Action {
    Action::Net(Step::Edit(step))
}

fn number_of(tag: &Tag) -> u64 {
    let text: String = small(&tag.to_string()).collect();
    key_of(&text)
}

fn joined(net: &Net) -> &[Tag] {
    match &net.joins {
        Joins::Tagged(tags) => tags,
        _ => &[],
    }
}

impl NetEdit {
    fn new(known: Option<(u32, &Net)>) -> NetEdit {
        let mut name = Editor::line(MOST_LETTERS);
        if let Some((_, net)) = known {
            name.set(&net.name);
        }
        NetEdit {
            before: known.map(|(number, net)| (number, net.clone())),
            net: known.map_or_else(
                || Net {
                    joins: Joins::Nothing,
                    ..Net::default()
                },
                |(_, net)| net.clone(),
            ),
            name,
            scroll: Scroll::default(),
            rows: None,
            is_asked: false,
            sent: None,
            is_removing: false,
            is_new_elsewhere: false,
            is_gone: false,
            has_keyboard: false,
        }
    }

    pub fn number(&self) -> Option<u32> {
        self.before.as_ref().map(|(number, _)| *number)
    }

    pub fn things_changed(&mut self) {
        self.rows = None;
    }

    /// As the person wrote it, as far as it can be saved.
    fn written(&self) -> String {
        let text = self.name.text();
        let text: String = text.chars().filter(|letter| !letter.is_control()).collect();
        let mut end = text.len().min(MAX_NET_NAME);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text[..end].trim().into()
    }

    fn is_untouched(&self) -> bool {
        match &self.before {
            Some((_, before)) => {
                before.name == self.written()
                    && before.joins == self.net.joins
                    && before.with == self.net.with
                    && before.without == self.net.without
            }
            None => {
                let has_none = self.net.with.is_empty() && self.net.without.is_empty();
                self.name.is_blank() && self.net.joins == Joins::Nothing && has_none
            }
        }
    }
}

impl Automation {
    pub(super) fn begin_net(&mut self, number: Option<u32>) {
        let known = number.and_then(|number| Some((number, self.nets.get(number)?)));
        if known.is_none() && self.nets.len() >= MAX_NETS {
            return;
        }
        let is_same = |edit: &NetEdit| edit.number() == known.map(|(number, _)| number);
        let has_begun = self.net.edit.as_ref();
        if !has_begun.is_some_and(|edit| is_same(edit) && !edit.is_untouched()) {
            let edit = NetEdit::new(known);
            self.net.edit = Some(edit);
            self.nets.forget_failure(About::Net);
        }
        self.net.page = Page::Devices;
        self.hover = None;
        if self.focus.is_some() {
            self.go(Some(act(EditStep::Name)));
        }
    }

    /// What the net is called if the person writes nothing.
    fn suggested(&self, edit: &NetEdit) -> String {
        if let [one] = joined(&edit.net) {
            return one.value.clone();
        }
        let is_free = |name: &String| self.nets.all().all(|(_, net)| net.name != *name);
        let mut names = (self.nets.len() + 1..).map(words::net_with_number);
        names.find(is_free).unwrap_or_default()
    }

    /// The net as it would be saved.
    fn net_of(&self, edit: &NetEdit) -> Net {
        let mut net = edit.net.clone();
        net.name = edit.written();
        if net.name.is_empty() {
            net.name = self.suggested(edit);
        }
        net
    }

    fn why_not_net(&self, edit: &NetEdit) -> Option<&'static str> {
        if !self.may_change_groups() {
            return Some(words::NETS_NOT_NOW);
        }
        if edit.number().is_none() && self.nets.len() >= MAX_NETS {
            return Some(words::NO_MORE_NETS);
        }
        match &edit.net.joins {
            Joins::Tagged(tags) if tags.is_empty() => return Some(words::CHOOSE_TAG),
            _ => {}
        }
        (!self.net_of(edit).is_good()).then_some(words::NETS_NOT_NOW)
    }

    pub(super) fn edit_step(&mut self, step: EditStep) {
        let is_saving = self.nets.is_saving(About::Net);
        let had_focus = self.focus.is_some();
        if self.net.edit.is_none() || is_saving && step != EditStep::Cancel {
            return;
        }
        let next = match step {
            EditStep::Save => return self.save_net(),
            EditStep::Remove => return self.remove_net(),
            EditStep::Cancel => {
                let edit = self.net.edit.as_mut();
                if edit.is_some_and(|edit| take(&mut edit.is_asked)) {
                    act(EditStep::AskToRemove(true))
                } else {
                    // What was sent still happens.
                    return self.end_edit(None);
                }
            }
            EditStep::Name => {
                self.go(Some(act(step)));
                return;
            }
            EditStep::AskToRemove(is_asked) => {
                if let Some(edit) = &mut self.net.edit {
                    edit.is_asked = is_asked && edit.before.is_some();
                }
                act(EditStep::AskToRemove(!is_asked))
            }
            EditStep::Device(owner) => {
                let tags = self.nets.tags_of(&owner).to_vec();
                if let Some(edit) = &mut self.net.edit {
                    let is_in = edit.net.has(&owner, &tags);
                    edit.net.put(owner, !is_in, &tags);
                }
                act(step)
            }
            EditStep::Everything | EditStep::Nothing | EditStep::Tagged => {
                if let Some(edit) = &mut self.net.edit {
                    let joins = match step {
                        EditStep::Everything => Joins::Everything,
                        EditStep::Nothing => Joins::Nothing,
                        _ => Joins::Tagged(joined(&edit.net).to_vec()),
                    };
                    edit.net.joins = joins;
                }
                act(step)
            }
            EditStep::Tag(number) => {
                let known = self.all_tags();
                if let Some(edit) = &mut self.net.edit
                    && let Joins::Tagged(tags) = &mut edit.net.joins
                {
                    match tags.iter().position(|tag| number_of(tag) == number) {
                        Some(place) => _ = tags.remove(place),
                        None if tags.len() < MAX_JOINED => {
                            let mut known = known.into_iter();
                            tags.extend(known.find(|tag| number_of(tag) == number));
                        }
                        None => {}
                    }
                }
                act(step)
            }
        };
        if had_focus {
            self.go(Some(next));
        }
    }

    fn save_net(&mut self) {
        let Some(edit) = &self.net.edit else {
            return;
        };
        if self.why_not_net(edit).is_some() {
            return;
        }
        let (net, number) = (self.net_of(edit), edit.number());
        let is_same = edit
            .before
            .as_ref()
            .is_some_and(|(_, before)| *before == net);
        if is_same && !edit.is_new_elsewhere {
            return self.end_edit(number);
        }
        let id = self.next_id();
        let requests = self.nets.save(id, number, &net, self.now);
        self.effects.extend(requests);
        let has_keyboard = self.focus.is_some();
        if let Some(edit) = &mut self.net.edit {
            (edit.sent, edit.has_keyboard) = (Some(net), has_keyboard);
            edit.is_removing = false;
        }
    }

    fn remove_net(&mut self) {
        let id = self.next_id();
        let has_keyboard = self.focus.is_some();
        let Some(edit) = self.net.edit.as_mut().filter(|edit| edit.is_asked) else {
            return;
        };
        let Some((number, _)) = edit.before else {
            return;
        };
        (edit.is_removing, edit.has_keyboard) = (true, has_keyboard);
        self.nets.begin(id, About::Net, self.now);
        self.effects
            .push(AutomationRequest::RemoveNet { id, number });
    }

    /// Back to the net.
    fn end_edit(&mut self, number: Option<u32>) {
        let edit = self.net.edit.take();
        let had_keyboard = edit.is_some_and(|edit| edit.has_keyboard) || self.focus.is_some();
        self.nets.forget_failure(About::Net);
        self.net.page = Page::Net;
        self.net.changed();
        self.hover = None;
        if let Some(number) = number {
            self.step(Step::Net(number));
        }
        if had_keyboard {
            self.go(Some(Action::Net(Step::Devices)));
        }
    }

    pub(crate) fn net_answered(&mut self, is_saved: bool) {
        let Some(edit) = &mut self.net.edit else {
            return;
        };
        if is_saved {
            let sent = edit.sent.take();
            let own = edit.number();
            let all = self
                .nets
                .all()
                .filter(|(_, net)| Some(*net) == sent.as_ref());
            let number = own.or(all.map(|(number, _)| number).last());
            return self.end_edit(number);
        }
        let step = if edit.is_removing {
            EditStep::AskToRemove(false)
        } else {
            EditStep::Save
        };
        if take(&mut edit.has_keyboard) && self.focus.is_none() {
            self.go(Some(act(step)));
        }
    }

    /// After the news about a net were taken: whether they say something about the page.
    pub(crate) fn follow_net(&mut self, number: u32) {
        let is_saving = self.nets.is_saving(About::Net);
        let (Some(edit), Some(net)) = (&mut self.net.edit, self.nets.get(number)) else {
            return;
        };
        if edit.sent.as_ref() == Some(net) {
            // While it is saved, the answer comes next. Otherwise it was lost.
            let is_it = edit.number().is_none_or(|own| own == number);
            if is_it && !is_saving {
                self.end_edit(Some(number));
            }
            return;
        }
        let Some((own, before)) = &edit.before else {
            return;
        };
        if *own != number || before == net {
            return;
        }
        if edit.is_untouched() {
            let scroll = take(&mut edit.scroll);
            *edit = NetEdit {
                scroll,
                ..NetEdit::new(Some((number, net)))
            };
        } else {
            edit.is_new_elsewhere = true;
            edit.before = Some((number, net.clone()));
        }
    }

    pub(crate) fn follow_gone_net_page(&mut self, number: u32) {
        let Some(edit) = self.net.edit.as_mut() else {
            return;
        };
        if edit.number() != Some(number) {
            return;
        }
        if edit.is_removing {
            return self.end_edit(None);
        }
        edit.before = None;
        (edit.is_gone, edit.is_new_elsewhere, edit.is_asked) = (true, false, false);
    }

    pub(super) fn edit_name_of_net(&mut self, fonts: &mut Fonts, edit: Edit) {
        let is_saving = self.nets.is_saving(About::Net);
        if let Some(page) = self.net.edit.as_mut().filter(|_| !is_saving) {
            page.name.edit(fonts, edit);
        }
    }

    pub(super) fn about_edit(&self, step: EditStep) -> u64 {
        let Some(edit) = &self.net.edit else {
            return 0;
        };
        let of = (edit.number(), edit.is_asked);
        match step {
            EditStep::Device(owner) => {
                let is_in = edit.net.has(&owner, self.nets.tags_of(&owner));
                key_of(&(of, is_in, self.nets.device(&owner).map(|one| &one.name)))
            }
            EditStep::Tag(number) => {
                let mut tags = joined(&edit.net).iter();
                key_of(&(of, tags.any(|tag| number_of(tag) == number)))
            }
            EditStep::Save | EditStep::AskToRemove(_) | EditStep::Remove => {
                let before = edit.before.as_ref().map(|(_, net)| net);
                let plans = edit
                    .number()
                    .map(|number| self.nets.plans_of(number).count());
                key_of(&(of, before, plans))
            }
            _ => key_of(&of),
        }
    }

    /// Each tag once, however it is written.
    fn all_tags(&self) -> Vec<Tag> {
        let edit = self.net.edit.as_ref();
        let own = edit.map_or(&[][..], |edit| joined(&edit.net)).iter();
        let of_devices = self.nets.devices().flat_map(|device| &device.tags);
        let mut all: BTreeMap<u64, &Tag> = BTreeMap::new();
        for tag in own.chain(of_devices) {
            all.entry(number_of(tag)).or_insert(tag);
        }
        let mut all: Vec<Tag> = all.into_values().cloned().collect();
        all.sort_by_cached_key(ToString::to_string);
        all
    }

    /// Those that device management tells of, and those with anything in this view.
    fn rows_of_devices(&self) -> Vec<Row> {
        let mut all: BTreeMap<[u8; 16], Row> = BTreeMap::new();
        for device in self.nets.devices() {
            all.insert(
                device.owner,
                Row {
                    owner: device.owner,
                    name: device.name.clone(),
                    tags: device.tags.clone(),
                },
            );
        }
        let things = self
            .things
            .with_ids()
            .map(|(id, _, one)| (id.owner, one.from()));
        let sensors = self
            .sensors
            .all()
            .map(|(_, one)| (one.id.owner, one.from.as_str()));
        for (owner, name) in things.chain(sensors) {
            all.entry(owner).or_insert_with(|| Row {
                owner,
                name: name.into(),
                tags: Vec::new(),
            });
        }
        let mut all: Vec<Row> = all.into_values().collect();
        all.sort_by(|one, two| {
            in_order(&one.name, &two.name).then_with(|| one.owner.cmp(&two.owner))
        });
        all
    }

    pub(super) fn draw_devices(&mut self, scene: &mut Scene, whole: Rect) {
        let Some(mut edit) = self.net.edit.take() else {
            self.net.page = Page::Net;
            return;
        };
        if edit.rows.is_none() {
            edit.rows = Some(self.rows_of_devices());
        }
        let width = WIDTH.min(whole.width - 2 * MARGIN).max(1);
        let at = At::new((whole.width - width) / 2, MARGIN, width);
        let title = match &edit.before {
            Some(_) => words::DEVICES,
            None => words::NEW_NET,
        };
        // Not below the button that closes the view.
        let room = (whole.width - STRIP - at.x).min(width);
        let head = scene
            .heading(At::new(at.x, at.y, room), 1, title)
            .max(TITLE.1);
        let top = at.y + head + NEAR;
        let end = scene.measure(|scene| self.draw_edit_end(scene, at, &edit));
        let bottom = (whole.height - MARGIN - end).max(top + ROW);
        let area = Rect::new(0, top, whole.width, bottom - GAP - top);
        let mut scroll = take(&mut edit.scroll);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            self.draw_net_page(scene, at, &mut edit)
        });
        edit.scroll = scroll;
        scene.fill(Rect::new(0, bottom - GAP, whole.width, 1), 0, LINE);
        self.draw_edit_end(scene, At { y: bottom, ..at }, &edit);
        self.net.edit = Some(edit);
    }

    fn draw_net_page(&self, scene: &mut Scene, at: At, edit: &mut NetEdit) -> i32 {
        let is_saving = self.nets.is_saving(About::Net);
        let may = |step| (!is_saving).then_some(act(step));
        let suggested = self.suggested(edit);
        let mut flow = Flow::new(at);
        flow.add(|at| {
            let field = Field {
                label: words::NAME,
                placeholder: &suggested,
                ..Field::default()
            };
            let at = At::new(at.x, at.y, at.width.min(420));
            scene.field(at, &field, &mut edit.name, may(EditStep::Name))
        });
        let choices = [
            (EditStep::Everything, words::ALL_JOINS),
            (EditStep::Tagged, words::TAGGED_JOINS),
            (EditStep::Nothing, words::NONE_JOINS),
        ]
        .map(|(step, label)| Choice::new(label, may(step)));
        let selected = match &edit.net.joins {
            Joins::Everything => 0,
            Joins::Tagged(_) => 1,
            Joins::Nothing => 2,
        };
        flow.add(|at| scene.segments(at, words::WHAT_COMES_IN, &choices, Some(selected)));
        if let Joins::Tagged(tags) = &edit.net.joins {
            let all = self.all_tags_of(tags);
            if all.is_empty() {
                flow.near(|at| scene.note(at, words::NO_TAGS));
            } else {
                flow.add(|at| draw_tags(scene, at, &all, tags, is_saving));
            }
            if tags.len() >= MAX_JOINED {
                flow.near(|at| scene.note(at, words::TOO_MANY_TAGS));
            }
        }
        if edit.net.joins != Joins::Nothing {
            flow.near(|at| scene.note(at, words::LATER));
        }
        flow.add(|at| scene.heading(at, 2, words::THE_DEVICES));
        let rows = edit.rows.as_deref().unwrap_or_default();
        if rows.is_empty() {
            flow.near(|at| scene.note(at, words::NO_DEVICES));
        }
        flow.near(|at| {
            let mut y = at.y;
            for row in rows {
                let area = Rect::new(at.x, y, at.width, ROW);
                draw_device(
                    scene,
                    area,
                    &edit.net,
                    row,
                    may(EditStep::Device(row.owner)),
                );
                y += ROW;
            }
            y - at.y
        });
        flow.height()
    }

    /// The page is taken out while it is drawn, so its own tags come with it.
    fn all_tags_of(&self, own: &[Tag]) -> Vec<Tag> {
        let mut all = self.all_tags();
        for tag in own {
            if !all.iter().any(|one| number_of(one) == number_of(tag)) {
                all.push(tag.clone());
            }
        }
        all.sort_by_cached_key(ToString::to_string);
        all
    }

    fn draw_edit_end(&self, scene: &mut Scene, at: At, edit: &NetEdit) -> i32 {
        let is_saving = self.nets.is_saving(About::Net);
        let not_saved = self.nets.is_not_saved(About::Net);
        let mut flow = Flow::new(at);
        for (is_true, text) in [
            (edit.is_new_elsewhere, words::NET_CHANGED_ELSEWHERE),
            (edit.is_gone, words::NET_REMOVED_ELSEWHERE),
            (not_saved && !edit.is_removing, words::NET_NOT_SAVED),
            (not_saved && edit.is_removing, words::NET_NOT_REMOVED),
        ] {
            if is_true {
                flow.near(|at| scene.alert(at, Tone::Warning, "", text));
            }
        }
        let may = |step| (!is_saving).then_some(act(step));
        if let Some((number, net)) = edit.before.as_ref().filter(|_| edit.is_asked) {
            let count = self.nets.plans_of(*number).count();
            flow.near(|at| scene.heading(at, 3, &words::remove_net(&net.name)));
            flow.near(|at| scene.body(at, &words::goes_with_net(count)));
            let buttons = [
                Button::new(
                    may(EditStep::AskToRemove(false)),
                    words::KEEP,
                    Look::Outlined,
                ),
                Button::new(may(EditStep::Remove), words::REMOVE_NET, Look::Danger),
            ];
            flow.near(|at| scene.buttons(at, &buttons));
            return flow.height();
        }
        let why_not = self.why_not_net(edit);
        let save = may(EditStep::Save).filter(|_| why_not.is_none());
        let mut buttons = Vec::from([
            Button::new(save, words::SAVE, Look::Strong),
            Button::new(may(EditStep::Cancel), words::CANCEL, Look::Outlined),
        ]);
        // The last one stays.
        if edit.before.is_some() && self.nets.len() > 1 {
            let ask = may(EditStep::AskToRemove(true));
            buttons.push(Button::new(ask, words::REMOVE_NET, Look::Quiet));
        }
        flow.near(|at| scene.buttons(at, &buttons));
        let note = if is_saving {
            words::SAVING
        } else {
            why_not.unwrap_or_default()
        };
        flow.near(|at| scene.note(at, note));
        flow.height()
    }
}

fn draw_tags(scene: &mut Scene, at: At, all: &[Tag], chosen: &[Tag], is_saving: bool) -> i32 {
    let (mut x, mut y) = (at.x, at.y);
    for tag in all {
        let label = tag.to_string();
        let width = scene.button_width(&label).min(at.width);
        if x > at.x && x + width > at.x + at.width {
            (x, y) = (at.x, y + BUTTON + NEAR);
        }
        let area = Rect::new(x, y, width, BUTTON);
        x += width + NEAR;
        let number = number_of(tag);
        let is_on = chosen.iter().any(|one| number_of(one) == number);
        if is_saving {
            let look = if is_on { Look::Filled } else { Look::Outlined };
            scene.shortened_button(area, &Button::new(None, &label, look));
        } else {
            toggle(scene, area, &label, is_on, act(EditStep::Tag(number)));
        }
    }
    y + BUTTON - at.y
}

fn draw_device(scene: &mut Scene, area: Rect, net: &Net, row: &Row, action: Option<Action>) {
    if !is_seen(scene, area) {
        // The keyboard also reaches what is scrolled away.
        if let Some(action) = action {
            scene.active(area, RADIUS, action);
        }
        return;
    }
    let is_in = net.has(&row.owner, &row.tags);
    let how = if net.with.contains(&row.owner) {
        words::BY_HAND
    } else if net.without.contains(&row.owner) {
        words::LEFT_OUT
    } else if is_in {
        words::BY_ITSELF
    } else {
        words::NOT_IN
    };
    if let Some(action) = action {
        scene.hit(area, action);
    }
    let style = SMALL.style(Face::Regular);
    let own = scene.fonts.width(style, how) as i32 + 1;
    let y = area.y + (ROW - BODY.1) / 2 + BODY.baseline() - SMALL.baseline();
    let right = area.right() - own;
    scene.text((right, y), SMALL, Face::Regular, MUTED, how);
    let left = MARK + BESIDE;
    let room = right - area.x - left - GAP;
    let name = scene.shortened(BODY, Face::Regular, &row.name, room * 3 / 5);
    let at = At::new(area.x, area.y + (ROW - BUTTON) / 2, room + left);
    scene.checkbox(at, &name, is_in, action);
    let name = scene.fonts.width(BODY.style(Face::Regular), &name) as i32 + 1;
    let tags: Vec<String> = row.tags.iter().map(ToString::to_string).collect();
    let x = area.x + left + name + GAP;
    let tags = scene.shortened(SMALL, Face::Regular, &tags.join(", "), right - GAP - x);
    scene.text((x, y), SMALL, Face::Regular, MUTED, &tags);
    scene.fill(Rect::new(area.x, area.bottom() - 1, area.width, 1), 0, LINE);
}
