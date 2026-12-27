//! What stands in place of a view that has nothing to show.

use alloc::{format, string::String};
use evolos_elements::{
    font::Face,
    paint::Rect,
    scene::Look,
    style::{BODY, BUTTON, GAP, GROUND, HEADING, MARGIN, MUTED, TEXT},
};

use super::open::Open;
use crate::{
    app::Action,
    view::Scene,
    web::{Failure, State, site},
};

/// Longer lines are hard to read.
const WIDTH: i32 = 480;

pub(super) struct Notice {
    pub title: String,
    pub text: String,
    pub button: Option<(Action, String)>,
}

impl Open {
    pub(super) fn notice(&self) -> Option<Notice> {
        let view = self.hosted()?;
        if view.is_over() {
            return Some(Notice {
                title: "This view has stopped".into(),
                text: "The rest of EvolOS keeps running.".into(),
                button: Some((Action::OpenAgain, "Open again".into())),
            });
        }
        let page = self.page.as_ref()?;
        let name = page.site();
        let State::Failed(failure) = &page.state else {
            return (!view.has_picture()).then(|| Notice {
                title: format!("Opening {name}"),
                text: String::new(),
                button: None,
            });
        };
        let mut title = format!("{name} did not open");
        let button = match failure {
            Failure::Moved(address) => {
                let other = site(address).unwrap_or(address);
                title = format!("{name} leads to {other}");
                Some((Action::FollowMove, format!("Open {other}")))
            }
            Failure::NoPage => None,
            _ => Some((Action::OpenAgain, "Try again".into())),
        };
        Some(Notice {
            title,
            text: page.reason(failure),
            button,
        })
    }
}

pub(super) fn draw(scene: &mut Scene, area: Rect, notice: &Notice) {
    scene.fill(area, 0, GROUND);
    let width = WIDTH.min(area.width - 2 * MARGIN).max(1);
    let draw = |scene: &mut Scene, y: i32| {
        let x = area.x + (area.width - width) / 2;
        let (title, text) = (&notice.title, &notice.text);
        let mut end = y + scene.paragraph((x, y), HEADING, Face::Bold, TEXT, title, width);
        if !text.is_empty() {
            end += GAP / 2;
            end += scene.paragraph((x, end), BODY, Face::Regular, MUTED, text, width);
        }
        if let Some((action, label)) = &notice.button {
            end += GAP;
            scene.button((x, end), *action, label, Look::Strong);
            end += BUTTON;
        }
        end - y
    };
    let height = scene.measure(|scene| draw(scene, 0));
    draw(scene, area.y + ((area.height - height) / 2).max(MARGIN));
}
