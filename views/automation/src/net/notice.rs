//! What needs a person, on one line above the net. The page with all things has the whole
//! texts and the buttons.

use alloc::{string::String, vec::Vec};
use evolos_elements::{
    content::Tone,
    flow::At,
    font::Face,
    paint::Rect,
    scene::{Button, Look},
    style::{BESIDE, BODY, BUTTON, ICON, INSET, RADIUS, TEXT, TINT},
};
use evolos_protocol::DevicesState;

use super::{state::Step, words};
use crate::{
    groups::About,
    state::{Action, Automation},
    view::Scene,
};

impl Automation {
    /// The most urgent first.
    fn notices(&self) -> Vec<(Tone, String)> {
        let mut all: Vec<(Tone, String)> = Vec::new();
        if self.is_apart() {
            all.push((Tone::Warning, words::APART.into()));
        } else {
            match self.devices {
                DevicesState::Missing => all.push((Tone::Warning, words::MISSING.into())),
                DevicesState::Passive => all.push((Tone::Info, words::PASSIVE.into())),
                DevicesState::Active => {}
            }
        }
        if self.is_unreadable {
            all.push((Tone::Warning, words::UNREADABLE.into()));
        }
        let alerts = self.titles_of_alerts();
        all.extend(
            alerts
                .iter()
                .map(|title| (Tone::Warning, words::alert(title))),
        );
        if let Some(since) = self.net.model.away.filter(|_| alerts.is_empty()) {
            all.push((Tone::Warning, words::away(since, &self.net.clock(self.now))));
        }
        if !self.unanswered.is_empty() {
            all.push((Tone::Warning, words::UNANSWERED.into()));
        }
        let is_lost = |about| self.groups.is_not_saved(about);
        let mut groups = self.groups.all();
        if self.has_choice_aside() && is_lost(About::Choice)
            || groups.any(|(number, _)| is_lost(About::Group(number)))
        {
            all.push((Tone::Warning, words::GROUP_NOT_SAVED.into()));
        }
        let mut sensors = self.sensors.all();
        // Another net has nothing to do with it.
        if sensors.any(|(number, sensor)| {
            self.nets.has(&sensor.id.owner) && self.is_question_open(number, sensor)
        }) {
            all.push((Tone::Info, words::ASKS.into()));
        }
        let mut groups = self.groups.all();
        if groups.any(|(_, known)| self.is_group_in_net(known) && self.asks_when(known)) {
            all.push((Tone::Info, words::ASKS_GROUP.into()));
        }
        if self.nets.has_ignored || self.things.has_ignored || self.groups.has_ignored {
            all.push((Tone::Warning, words::IGNORED.into()));
        }
        all
    }

    pub(super) fn draw_notice(&self, scene: &mut Scene, at: At) -> i32 {
        let all = self.notices();
        let Some((tone, text)) = all.first() else {
            return 0;
        };
        let text = words::and_more(text, all.len() - 1);
        let action = Action::Net(Step::Notice);
        let show = Button::new(Some(action), words::SHOW, Look::Quiet);
        let width = scene.width_of(&show);
        let left = INSET + ICON + BESIDE;
        let room = at.width - left - width - 2 * BESIDE;
        let lines = scene
            .fonts
            .lines(BODY.style(Face::Regular), &text, room.max(1) as f32, 3);
        let height = (lines.len() as i32 * BODY.1).max(BUTTON - 8) + 8;
        let area = Rect::new(at.x, at.y, at.width, height);
        scene.fill(area, RADIUS, TINT | tone.color());
        let icon = (at.x + INSET, at.y + (height - ICON) / 2);
        scene.icon(icon, tone_icon(*tone), tone.color());
        let mut y = at.y + (height - lines.len() as i32 * BODY.1) / 2;
        for line in lines {
            scene.text((at.x + left, y), BODY, Face::Regular, TEXT, &line);
            y += BODY.1;
        }
        let place = Rect::new(
            area.right() - width - 4,
            at.y + (height - BUTTON) / 2,
            width,
            BUTTON,
        );
        scene.shortened_button(place, &show);
        height
    }
}

fn tone_icon(tone: Tone) -> evolos_elements::icon::Icon {
    use evolos_elements::icon::Icon;
    match tone {
        Tone::Warning => Icon::Warning,
        _ => Icon::Info,
    }
}
