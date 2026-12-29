//! A page that was read, with its place in the window. The only part that
//! knows how Blitz is used.

use std::{sync::Arc, time::Duration};

use anyrender::{AntiAliasing, ImageRenderer as _, PaintScene as _};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use blitz_dom::{
    DocGuard, DocGuardMut, Document as _, DocumentConfig, EventDriver, NodeId, NoopEventHandler,
    ScrollBehavior, ScrollLogicalPosition::Nearest,
};
use blitz_html::HtmlDocument;
use blitz_traits::{
    events::{
        BlitzKeyEvent, BlitzPointerEvent, BlitzPointerId, BlitzWheelDelta, BlitzWheelEvent,
        BlitzWheelPhase, BlitzWheelSource, DomEvent, EventDispatchSource, KeyState,
        MouseEventButtons, PointerCoords, UiEvent, UiEventData,
    },
    net::Url,
    shell::{ColorScheme, Viewport},
    time::Timestamp,
};
use keyboard_types::{Code, Key, Location, Modifiers};
use peniko::{
    Color, Fill,
    kurbo::{Rect, Stroke},
};

use crate::{
    fonts,
    reading::{in_one_line, read},
    scripts::Scripts,
    wishes::Wishes,
};

/// A bright line around a dark one can be seen on every ground.
const FOCUS: [(f64, Color); 2] = [
    (6.0, Color::WHITE),
    (3.0, Color::from_rgb8(0x1B, 0x73, 0xAC)),
];
/// An answer can make a page ask again. A page that never ends is drawn anyway.
const MOST_ROUNDS: usize = 8;
const MOST_TITLE: usize = 120;

/// Most pages have no use for the engine of the scripts, so they do not start it.
enum Html {
    Plain(Box<HtmlDocument>),
    Scripted(Box<Scripts>),
}

impl Html {
    fn look(&self) -> DocGuard<'_> {
        match self {
            Html::Plain(html) => html.inner(),
            Html::Scripted(scripts) => scripts.look(),
        }
    }

    fn change(&mut self) -> DocGuardMut<'_> {
        match self {
            Html::Plain(html) => html.inner_mut(),
            Html::Scripted(scripts) => scripts.change(),
        }
    }
}

/// A key that goes into a field.
pub struct Writing {
    key: Key,
    modifiers: Modifiers,
}

impl Writing {
    pub fn new(key: Key, shift: bool, control: bool) -> Writing {
        let mut modifiers = Modifiers::empty();
        modifiers.set(Modifiers::SHIFT, shift);
        modifiers.set(Modifiers::CONTROL, control);
        Writing { key, modifiers }
    }

    fn event(&self, state: KeyState) -> BlitzKeyEvent {
        BlitzKeyEvent {
            key: self.key.clone(),
            code: Code::Unidentified,
            modifiers: self.modifiers,
            location: Location::Standard,
            is_auto_repeating: false,
            is_composing: false,
            state,
            text: None,
        }
    }
}

pub struct Page {
    html: Html,
    address: Url,
    wishes: Arc<Wishes>,
    painter: VelloCpuImageRenderer,
    size: (u32, u32),
    /// Where the address points to, until the page is there.
    fragment: Option<String>,
    /// The focus came with a key, so it has to be seen.
    is_focus_shown: bool,
}

fn viewport((width, height): (u32, u32)) -> Viewport {
    Viewport::new(width, height, 1.0, ColorScheme::Light)
}

fn time(now: Duration) -> Timestamp {
    Timestamp::from_duration(now)
}

fn pointer(x: f32, y: f32, is_pressed: bool) -> BlitzPointerEvent {
    BlitzPointerEvent {
        id: BlitzPointerId::MOUSE,
        is_primary: true,
        coords: coords(x, y),
        button: Default::default(),
        buttons: if is_pressed {
            MouseEventButtons::Primary
        } else {
            MouseEventButtons::None
        },
        mods: Default::default(),
        details: Default::default(),
        element: Default::default(),
        active_pointers: Default::default(),
    }
}

fn coords(x: f32, y: f32) -> PointerCoords {
    PointerCoords {
        page_x: x,
        page_y: y,
        screen_x: x,
        screen_y: y,
        client_x: x,
        client_y: y,
    }
}

impl Page {
    /// Runs the scripts of the page if it knows when the time was 0, since 1970.
    pub fn new(
        text: &str,
        address: Url,
        wishes: Arc<Wishes>,
        size: (u32, u32),
        now: Duration,
        scripts_since: Option<Duration>,
    ) -> Page {
        let config = DocumentConfig {
            viewport: Some(viewport(size)),
            base_url: Some(address.as_str().into()),
            net_provider: Some(wishes.clone()),
            navigation_provider: Some(wishes.clone()),
            shell_provider: Some(wishes.clone()),
            font_ctx: Some(fonts::own()),
            time_origin: time(now),
            ..Default::default()
        };
        let html = match scripts_since {
            Some(since) => Html::Scripted(Scripts::new(text, config, wishes.clone(), since).into()),
            None => Html::Plain(HtmlDocument::from_markup(text, config).into()),
        };
        Page {
            html,
            fragment: address.fragment().map(Into::into),
            address,
            wishes,
            painter: VelloCpuImageRenderer::new(size.0, size.1),
            size,
            is_focus_shown: false,
        }
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        self.html.change().set_viewport(viewport(size));
        self.painter = VelloCpuImageRenderer::new(size.0, size.1);
        self.size = size;
    }

    /// Whether the page moves without a person.
    pub fn is_moving(&self) -> bool {
        self.html.look().is_animating()
    }

    /// Whether styles are missing that would change everything.
    pub fn is_waiting(&self) -> bool {
        self.html.look().has_pending_critical_resources()
    }

    /// Finds the place of everything. Files that are there already count.
    pub fn arrange(&mut self, now: Duration) {
        match &mut self.html {
            Html::Plain(html) => _ = html.poll(None),
            Html::Scripted(scripts) => scripts.run(time(now)),
        }
        self.html.change().resolve_frame(time(now));
        for _ in 0..MOST_ROUNDS {
            if self.is_waiting() {
                return;
            }
            if let Some(fragment) = self.fragment.take() {
                self.html.change().scroll_to_fragment(&fragment);
            }
            if !self.wishes.take_changed() {
                return;
            }
            self.html.change().resolve_at_frame_time();
        }
    }

    pub fn title(&self) -> String {
        let html = self.html.look();
        let title = html.find_title_node();
        let title = in_one_line(&title.map(|node| node.text_content()).unwrap_or_default());
        title.chars().take(MOST_TITLE).collect()
    }

    /// Blitz draws no outline around a link in a line.
    fn frames(&self) -> Vec<Rect> {
        let Some(id) = self.focus().filter(|_| self.is_focus_shown) else {
            return Vec::new();
        };
        let places = self.html.look().node_client_rects(id).into_iter();
        places
            .map(|at| Rect::new(at.x, at.y, at.x + at.width, at.y + at.height).inflate(4.0, 4.0))
            .collect()
    }

    /// Four bytes for each point: red, green, blue and one that says nothing.
    pub fn draw(&mut self, picture: &mut [u8]) {
        let (width, height) = self.size;
        let frames = self.frames();
        let mut html = self.html.change();
        self.painter.reset();
        self.painter.render(
            |scene| {
                let all = Rect::new(0.0, 0.0, width.into(), height.into());
                let edges = AntiAliasing::Enabled;
                let place = Default::default();
                scene.fill(Fill::NonZero, place, Color::WHITE, None, &all, edges);
                blitz_paint::paint_scene(scene, &mut html, 1.0, width, height, 0, 0);
                for (wide, color) in FOCUS {
                    for frame in &frames {
                        scene.stroke(&Stroke::new(wide), place, color, None, frame, edges);
                    }
                }
            },
            picture,
        );
    }

    pub fn point(&mut self, x: f32, y: f32, is_pressed: bool, was_pressed: bool, now: Duration) {
        let event = pointer(x, y, is_pressed);
        self.send(UiEventData::PointerMove(event.clone()), now);
        match (was_pressed, is_pressed) {
            (false, true) => {
                self.is_focus_shown = false;
                self.send(UiEventData::PointerDown(event), now);
            }
            (true, false) => self.send(UiEventData::PointerUp(event), now),
            _ => {}
        }
    }

    pub fn leave(&mut self, now: Duration) {
        self.send(UiEventData::PointerLeave(pointer(-1.0, -1.0, false)), now);
    }

    /// Scrolls what is below the pointer, or the page if that has reached its end.
    pub fn wheel(&mut self, x: f32, y: f32, by: f64, now: Duration) {
        let event = BlitzWheelEvent {
            delta: BlitzWheelDelta::Pixels(0.0, by),
            phase: BlitzWheelPhase::default(),
            source: BlitzWheelSource::Wheel,
            coords: coords(x, y),
            buttons: MouseEventButtons::None,
            mods: Default::default(),
            element: Default::default(),
        };
        self.send(UiEventData::Wheel(event), now);
    }

    /// Moves the page down, or up with a negative number.
    pub fn scroll(&mut self, by: f64) {
        self.html.change().scroll_viewport_by_has_changed(0.0, -by);
        self.wishes.changed();
    }

    fn send(&mut self, event: UiEventData, now: Duration) {
        let now = time(now);
        let event = UiEvent::new(event, now);
        match &mut self.html {
            Html::Plain(html) => html.handle_ui_event(event),
            Html::Scripted(scripts) => scripts.take_input(event, now),
        }
    }

    /// Chooses the next thing that a key can reach. False after the last one.
    pub fn move_focus(&mut self, is_back: bool) -> bool {
        let mut stops = Vec::new();
        let html = self.html.change();
        html.visit(|id, node| {
            if node.is_focussable() {
                stops.push(id);
            }
        });
        stops.retain(|id| {
            let places = html.node_client_rects(*id);
            places.iter().any(|at| at.width > 0.0 && at.height > 0.0)
        });
        drop(html);
        let place = self
            .focus()
            .and_then(|now| stops.iter().position(|id| *id == now));
        let next = match (place, is_back) {
            (Some(place), true) => place.checked_sub(1),
            (Some(place), false) => Some(place + 1),
            (None, true) => stops.len().checked_sub(1),
            (None, false) => Some(0),
        };
        let Some(next) = next.and_then(|next| stops.get(next)) else {
            self.leave_focus();
            return false;
        };
        let mut html = self.html.change();
        html.set_focus_to(*next);
        html.scroll_into_view(*next, ScrollBehavior::Instant, Nearest, Nearest);
        drop(html);
        self.is_focus_shown = true;
        self.wishes.changed();
        true
    }

    /// Blitz names the whole page if nothing is chosen.
    fn focus(&self) -> Option<NodeId> {
        let html = self.html.look();
        let all = html.try_root_element().map(|root| root.id);
        html.get_focussed_node_id().filter(|id| Some(*id) != all)
    }

    /// Whether keys go into a field.
    pub fn is_writing(&self) -> bool {
        let html = self.html.look();
        let field = html.get_focussed_node_id().and_then(|id| html.get_node(id));
        let field = field.and_then(|node| node.element_data());
        field.is_some_and(|field| field.text_input_data().is_some())
    }

    /// Nobody tells when a key goes up, so it does at once.
    pub fn write(&mut self, writing: Writing, now: Duration) {
        self.send(UiEventData::KeyDown(writing.event(KeyState::Pressed)), now);
        self.send(UiEventData::KeyUp(writing.event(KeyState::Released)), now);
        self.wishes.changed();
    }

    /// Whether something was chosen before.
    pub fn leave_focus(&mut self) -> bool {
        let had_focus = self.focus().is_some();
        self.html.change().clear_focus();
        had_focus
    }

    /// Presses what the keys have chosen, like a pointer would.
    pub fn press(&mut self, now: Duration) -> bool {
        let Some(id) = self.focus() else {
            return false;
        };
        let click = match self.html.look().get_node(id) {
            Some(node) => node.synthetic_click_event(Default::default()),
            None => return false,
        };
        let event = DomEvent::new(id, click, EventDispatchSource::UserAgent, time(now));
        match &mut self.html {
            Html::Plain(html) => {
                EventDriver::new(&mut ***html, NoopEventHandler).handle_dom_event(event);
            }
            Html::Scripted(scripts) => scripts.take_click(event, time(now)),
        }
        self.wishes.changed();
        true
    }

    /// The text, and the links with their texts.
    pub fn content(&self) -> (String, Vec<(String, String)>) {
        let html = self.html.look();
        let content = read(&html, &self.address);
        (content.text, content.links)
    }

    /// When a script wants to run again.
    pub fn next_script(&self) -> Option<Duration> {
        match &self.html {
            Html::Plain(_) => None,
            Html::Scripted(scripts) => scripts.next().map(Timestamp::since_origin),
        }
    }

    /// Whether the scripts have reached a limit and will not run again.
    pub fn has_stopped_scripts(&self) -> bool {
        matches!(&self.html, Html::Scripted(scripts) if scripts.is_stopped())
    }
}
