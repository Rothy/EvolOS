//! Arranges the view: what is known about the device, the one thing to do now,
//! and below it the buttons, which stay while the rest scrolls.

use alloc::{format, vec::Vec};
use core::mem::take;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    font::{Face, Fonts},
    icon::Icon,
    layout::rich,
    list::Entry,
    paint::{Item, Rect, Shape},
    scene::{Button, Drawn, Look, Scene as AnyScene},
    style::{
        BESIDE, BODY, BUTTON, GAP, GROUND, ICON, INSET, LINE, LIVING, MARGIN, MUTED, NEAR, PINK,
        RADIUS, RAISED, RAISED_MORE, SMALL, STROKE, TEXT,
    },
};
use evolos_protocol::{AnalysisStep as Step, Effort, PHOTO_FOLDER, Way};

use crate::{Action, Analysis, pictures::EDGE};

pub(crate) type Scene<'a> = AnyScene<'a, Action>;

const COLUMN: i32 = 760;
const STRIP: i32 = 60;

impl Analysis {
    pub fn view(&mut self, fonts: &mut Fonts, (width, height): (i32, i32)) -> Vec<Item> {
        let whole = Rect::new(0, 0, width, height);
        let items = self.draw(fonts, whole);
        let is_there = |focus| self.stops.iter().any(|stop| stop.action == focus);
        if self.focus.is_some_and(|focus| !is_there(focus)) {
            self.focus = None;
            return self.draw(fonts, whole);
        }
        items
    }

    fn draw(&mut self, fonts: &mut Fonts, whole: Rect) -> Vec<Item> {
        let mut scene = Scene::new(fonts, whole);
        (scene.focus, scene.hover, scene.pressed) = (self.focus, self.hover, self.pressed);
        scene.fill(whole, 0, GROUND);
        let buttons = self.buttons();
        let width = COLUMN.min(whole.width - 2 * MARGIN).max(1);
        let left = (whole.width - width) / 2;
        let foot = scene.measure(|scene| scene.buttons(At::new(left, 0, width), &buttons));
        let foot = foot + 2 * GAP;
        // On a tiny screen, the buttons scroll with the rest.
        let has_foot = foot <= whole.height / 3;
        self.foot = if has_foot { foot } else { 0 };
        let bottom = whole.height - self.foot;
        let area = Rect::new(0, STRIP, whole.width, (bottom - STRIP).max(1));
        let mut scroll = take(&mut self.scroll);
        scene.scroll(area, width, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| self.draw_page(scene, at));
            if !has_foot {
                flow.add(|at| scene.buttons(at, &buttons));
            }
            flow.height()
        });
        self.scroll = scroll;
        if has_foot {
            scene.fill(Rect::new(0, bottom, whole.width, 1), 0, LINE);
            scene.buttons(At::new(left, bottom + GAP, width), &buttons);
        }
        let place = (STRIP - BUTTON) / 2;
        let at = At::new(whole.width - place - BUTTON, place, BUTTON);
        let close = Button::new(Some(Action::Close), "", Look::Quiet).icon(Icon::Close);
        scene.buttons(at, &[close]);
        let Drawn { items, hits, stops } = scene.finish();
        self.hits = hits;
        self.stops = stops;
        items
    }

    /// Whether the page has this button now.
    pub(crate) fn offers(&self, action: Action) -> bool {
        self.buttons().iter().any(|one| one.action == Some(action))
    }

    fn buttons(&self) -> Vec<Button<'static, Action>> {
        let strong = |action, label| Button::new(Some(action), label, Look::Strong);
        let other = |action, label| Button::new(Some(action), label, Look::Outlined);
        let quiet = |action, label| Button::new(Some(action), label, Look::Quiet);
        if self.has_two() {
            let keep = strong(Action::Keep, "Go on with the old one");
            let replace = other(Action::Replace, "Begin the new one");
            // While the model is asked, its answer belongs to the old one.
            return match self.state.step {
                Step::Thinking => Vec::from([keep]),
                _ => Vec::from([keep, replace]),
            };
        }
        if self.model.is_empty() && self.state.step != Step::Thinking {
            return Vec::from([strong(Action::ChooseModel, "Choose a model")]);
        }
        let another = quiet(Action::Clear, "Another device");
        match self.state.step {
            Step::Empty if self.wish.is_empty() => Vec::from([other(Action::Close, "Close")]),
            Step::Empty => Vec::from([strong(Action::Begin, "Find out")]),
            Step::Thinking => Vec::from([other(Action::Stop, "Stop")]),
            Step::Photo => Vec::from([
                other(Action::Look, "Look for new photos"),
                quiet(Action::CannotShow, "I cannot take this photo"),
                another,
            ]),
            Step::Choice | Step::Question => Vec::from([another]),
            Step::Task => Vec::from([
                strong(Action::Done, "Done"),
                other(Action::DidNotWork, "It did not work"),
                another,
            ]),
            Step::Measure | Step::Listen => {
                let mut all = self.helper_buttons();
                all.push(another);
                all
            }
            Step::Usb => {
                let mut all = self.usb_buttons();
                all.push(another);
                all
            }
            Step::End => Vec::from([strong(Action::Close, "Close"), another]),
            Step::Failed => Vec::from([strong(Action::Again, "Try again"), another]),
        }
    }

    fn draw_page(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        if self.has_two() {
            flow.add(|at| scene.heading(at, 1, "One device at a time"));
            let text = format!(
                "EvolOS is still busy with this device: {}. If you begin a new one, everything \
                 about the old one is gone.",
                self.state.name
            );
            flow.add(|at| scene.body(at, &text));
            return flow.height();
        }
        let step = self.state.step;
        if step == Step::Empty {
            self.draw_start(scene, &mut flow);
            return flow.height();
        }
        flow.add(|at| scene.heading(at, 1, &self.state.name));
        flow.near(|at| scene.body(at, &self.said));
        flow.add(|at| self.draw_findings(scene, at));
        flow.apart(|at| self.draw_now(scene, at));
        flow.apart(|at| self.draw_details(scene, at));
        flow.add(|at| self.draw_sharing(scene, at));
        flow.height()
    }

    fn draw_start(&self, scene: &mut Scene, flow: &mut Flow) {
        flow.add(|at| scene.heading(at, 1, "A second life for old devices"));
        if self.model.is_empty() {
            let text = "This needs a model that sees photos and searches the web. So far, that is \
                        Claude in the cloud.";
            flow.add(|at| scene.alert(at, Tone::Info, "No such model is chosen", text));
            return;
        }
        if self.wish.is_empty() {
            let text = "Which device do you have? Write its name below, the way it stands on it.";
            flow.add(|at| scene.body(at, text));
        } else {
            flow.add(|at| scene.heading(at, 2, &self.wish));
        }
        let text = format!(
            "{} looks for it on the web. Then it asks you for photos, shows what the device can \
             become, and leads you there.",
            self.model
        );
        flow.add(|at| scene.body(at, &text));
        let text = format!(
            "What you write here and the photos you select go over the internet to {}.",
            self.model
        );
        flow.near(|at| scene.note(at, &text));
        if self.sharing.is_possible {
            let label = "Share the results with everybody";
            let action = Some(Action::WantToShare);
            flow.apart(|at| scene.checkbox(at, label, self.wants_to_share(), action));
            let text = "The next person with this device does not have to begin again. You read \
                        everything before it is sent. Your photos are not part of it.";
            flow.near(|at| scene.note(at, text));
        }
    }

    /// What is confirmed, and what a photo still has to show.
    fn draw_findings(&self, scene: &mut Scene, at: At) -> i32 {
        const HEIGHT: i32 = SMALL.1 + 2 * NEAR;
        let (mut x, mut y) = (at.x, at.y);
        for finding in &self.findings {
            let (color, ground) = match finding.is_confirmed {
                true => (LIVING, RAISED),
                false => (MUTED, GROUND),
            };
            let most = at.width - ICON - NEAR - 2 * BESIDE;
            let text = scene.shortened(SMALL, Face::Regular, &finding.text, most);
            let letters = scene.fonts.width(SMALL.style(Face::Regular), &text) as i32 + 1;
            let width = letters + ICON + NEAR + 2 * BESIDE;
            if x > at.x && x + width > at.x + at.width {
                (x, y) = (at.x, y + HEIGHT + NEAR);
            }
            let chip = Rect::new(x, y, width, HEIGHT);
            scene.fill(chip, HEIGHT / 2, ground);
            scene.outline(chip, HEIGHT / 2, LINE, 1);
            let icon = match finding.is_confirmed {
                true => Icon::Check,
                false => Icon::Search,
            };
            scene.icon((x + BESIDE, y + (HEIGHT - ICON) / 2), icon, color);
            let place = (x + BESIDE + ICON + NEAR, y + NEAR);
            let color = if finding.is_confirmed { TEXT } else { MUTED };
            scene.text(place, SMALL, Face::Regular, color, &text);
            x += width + NEAR;
        }
        if self.findings.is_empty() {
            0
        } else {
            y + HEIGHT - at.y
        }
    }

    /// The one thing that happens now.
    fn draw_now(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        match self.state.step {
            Step::Empty => {}
            Step::Thinking => {
                let (title, text) = match (self.has_begun, self.shown) {
                    (_, Some(_)) => ("Looking at your photo", "This takes a moment."),
                    (true, None) => ("Thinking about it", "This takes a moment."),
                    (false, None) => (
                        "Looking for your device on the web",
                        "This can take a few minutes. You can do something else meanwhile.",
                    ),
                };
                flow.add(|at| scene.heading(at, 2, title));
                flow.near(|at| scene.body(at, text));
                if let Some(index) = self.shown {
                    let tile = |at: At| Rect::new(at.x, at.y, EDGE, EDGE);
                    flow.add(|at| self.draw_picture(scene, tile(at), index));
                }
            }
            Step::Photo => {
                flow.add(|at| scene.heading(at, 2, "A photo, please"));
                flow.near(|at| scene.body(at, &self.task));
                flow.add(|at| self.draw_safety(scene, at));
                flow.add(|at| scene.alert(at, Tone::Warning, "", &self.problem));
                self.draw_photos(scene, &mut flow);
                flow.near(|at| scene.note(at, "If words are enough, write them below."));
            }
            Step::Choice => {
                flow.add(|at| scene.heading(at, 2, "What it can become"));
                flow.near(|at| scene.body(at, &self.task));
                flow.add(|at| self.draw_ways(scene, at));
            }
            Step::Task => {
                flow.add(|at| scene.heading(at, 2, "Your turn"));
                flow.near(|at| scene.body(at, &self.task));
                flow.add(|at| self.draw_safety(scene, at));
                let text = "If something looks different, write it below.";
                flow.add(|at| scene.note(at, text));
            }
            Step::Question => {
                flow.add(|at| scene.heading(at, 2, "A question for you"));
                flow.near(|at| scene.body(at, &self.task));
                flow.add(|at| scene.note(at, "Write your answer below and press Enter."));
                flow.add(|at| self.draw_safety(scene, at));
            }
            Step::Measure | Step::Listen => self.draw_helper(scene, &mut flow),
            Step::Usb => self.draw_usb(scene, &mut flow),
            Step::End => flow.add(|at| scene.heading(at, 2, "That was it")),
            Step::Failed => {
                flow.add(|at| scene.alert(at, Tone::Warning, "", &self.problem));
            }
        }
        flow.height()
    }

    /// No model decides whether a person reads this.
    fn draw_safety(&self, scene: &mut Scene, at: At) -> i32 {
        if self.state.stays_closed {
            let text = "There is dangerous voltage or a dangerous battery inside. Photos from \
                        outside are enough.";
            return scene.alert(at, Tone::Warning, "Do not open it", text);
        }
        let text = "Unplug the device before you open or touch it. Never open anything that has \
                    mains voltage inside.";
        scene.alert(at, Tone::Info, "", text)
    }

    fn draw_photos(&self, scene: &mut Scene, flow: &mut Flow) {
        let folder = format!("EVOLOS\\{PHOTO_FOLDER}");
        if self.pictures.count == 0 {
            let text = match self.state.is_looking {
                true => "EvolOS looks for photos on the stick.".into(),
                false => format!(
                    "Take it with your phone. Copy it as a JPEG to the folder {folder} on the \
                     stick of EvolOS, and plug the stick in again."
                ),
            };
            flow.add(|at| scene.body(at, &text));
            return;
        }
        flow.add(|at| self.draw_tiles(scene, at));
        if self.state.is_looking {
            flow.near(|at| scene.note(at, "More photos are coming."));
        }
        let text = format!(
            "Select the photo that fits. It goes to {}, without its place and its time. The \
             photos are in {folder} on the stick.",
            self.model
        );
        flow.near(|at| scene.note(at, &text));
    }

    fn draw_tiles(&self, scene: &mut Scene, at: At) -> i32 {
        let columns = ((at.width + GAP) / (EDGE + GAP)).max(1);
        let mut height = 0;
        for index in 0..self.pictures.count as i32 {
            let (column, row) = (index % columns, index / columns);
            let y = row * (EDGE + GAP);
            let tile = Rect::new(at.x + column * (EDGE + GAP), at.y + y, EDGE, EDGE);
            let action = Action::Show(index as u8);
            let hover = scene.active(tile, RADIUS, action);
            self.draw_picture(scene, tile, index as u8);
            if hover {
                scene.outline(tile, RADIUS, PINK, STROKE);
            }
            height = y + EDGE;
        }
        height
    }

    fn draw_picture(&self, scene: &mut Scene, tile: Rect, index: u8) -> i32 {
        scene.fill(tile, RADIUS, RAISED_MORE);
        if let Some(pixels) = self.pictures.get(index.into()) {
            let (width, height) = pixels.size();
            let (x, y) = ((tile.width - width) / 2, (tile.height - height) / 2);
            let place = (tile.x + x, tile.y + y);
            scene.draw(Shape::Picture { place, pixels });
        }
        tile.height
    }

    fn draw_ways(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        for (index, way) in self.ways.iter().enumerate() {
            flow.add(|at| draw_way(scene, at, way, Action::Choose(index as u8)));
        }
        flow.height()
    }

    fn draw_sharing(&self, scene: &mut Scene, at: At) -> i32 {
        let mut flow = Flow::new(at);
        if let Some(label) = self.sharing.button {
            let button = Button::new(Some(Action::Share), label, Look::Outlined);
            flow.add(|at| scene.buttons(at, &[button]));
        }
        flow.near(|at| scene.note(at, self.sharing.note.as_deref().unwrap_or_default()));
        flow.height()
    }

    /// For those who want to know what the model found, and where.
    fn draw_details(&self, scene: &mut Scene, at: At) -> i32 {
        if self.notes.is_empty() {
            return 0;
        }
        let action = Some(Action::Details);
        scene.section(at, "Details", self.has_details, action, |scene, at| {
            let page = rich(scene.fonts, &self.notes, at.width);
            scene.page(&page, (at.x, at.y), TEXT);
            page.height
        })
    }
}

/// The whole card is the button.
fn draw_way(scene: &mut Scene, at: At, way: &Way, action: Action) -> i32 {
    let effort = match way.effort {
        Effort::Hour => "About an hour",
        Effort::Evening => "An evening",
        Effort::Weekend => "A weekend",
        Effort::Project => "New ground",
    };
    let entry = Entry {
        title: &way.title,
        badge: Some((Tone::Info, effort)),
        ..Entry::default()
    };
    let inset = INSET.min(at.width / 8);
    let draw = |scene: &mut Scene| {
        let title = scene.list(at, &[entry]);
        let place = (at.x + inset, at.y + title);
        let width = at.width - 2 * inset;
        let text = scene.paragraph(place, BODY, Face::Regular, MUTED, &way.text, width);
        title + text + INSET
    };
    let height = scene.measure(draw);
    let card = Rect::new(at.x, at.y, at.width, height);
    let color = match scene.active(card, RADIUS, action) {
        true => RAISED_MORE,
        false => RAISED,
    };
    scene.fill(card, RADIUS, color);
    draw(scene)
}
