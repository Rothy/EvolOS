//! The screen of another computer of the unit, for a person who looks at it from
//! here. It ends as soon as nobody sees it any more.
//! docs/adr/0073-operate-another-evolos.md

use alloc::{format, string::String};
use core::time::Duration;
use evolos_actions::Layout;
use evolos_device::PublicKey;
use evolos_elements::style::{AMBER, MUTED};
use evolos_protocol::{
    DevicesRequest, Hands, Key, RemoteAway, RemoteEnd, RemoteRefusal, RemoteSide, ToView, What,
    keys,
};

use crate::{
    app::{Action, App, Effect, View},
    hosted::Hosted,
    made::{Notice, Open, Origin},
};

/// So long the other side may need to hear a goodbye.
const GOODBYE: Duration = Duration::from_secs(1);
const LAST_PICTURE: &str = "This is the last picture.";

/// What waits until the cell of the view is ordered.
#[derive(Default)]
pub(crate) struct Afar {
    last: u32,
    wish: Option<DevicesRequest>,
}

/// One session, as the person here sees it.
pub(crate) struct Look {
    id: u32,
    to: PublicKey,
    what: What,
    /// Of the other computer, empty for the one that started the unit.
    name: String,
    state: RemoteAway,
    /// How mouse and keyboard get on there.
    hands: Hands,
    /// The connection was slow just before that.
    was_slow: bool,
    /// How the view shows it, if a person can choose.
    real_size: Option<bool>,
    /// Nobody sees it any more. It ends now, at the latest at this time.
    closes: Option<Duration>,
}

/// Of a computer. The one that started the unit has none.
#[derive(Clone, Copy)]
pub(crate) struct Name<'a>(pub &'a str);

impl Name<'_> {
    /// Both are whole sentences, so both can be translated.
    pub fn put(self, with: impl FnOnce(&str) -> String, without: &str) -> String {
        match self.0 {
            "" => without.into(),
            name => with(name),
        }
    }
}

impl Look {
    fn is_over(&self) -> bool {
        matches!(self.state, RemoteAway::Refused(_) | RemoteAway::Ended(_))
    }

    /// In place of the picture.
    pub fn notice(&self, has_picture: bool) -> Option<Notice> {
        let name = Name(&self.name);
        let waits = |title| Notice {
            title,
            text: String::new(),
            button: None,
        };
        Some(match &self.state {
            RemoteAway::Calls => waits(name.put(
                |name| format!("Calling {name}"),
                "Calling the EvolOS that started the unit",
            )),
            RemoteAway::Asks => Notice {
                text: "This page goes on as soon as there is an answer.".into(),
                ..waits(name.put(
                    |name| format!("Somebody at {name} has to agree"),
                    "Somebody there has to agree",
                ))
            },
            RemoteAway::Open(_) if has_picture => return None,
            RemoteAway::Open(_) => waits(name.put(
                |name| format!("Opening the screen of {name}"),
                "Opening the screen of the EvolOS that started the unit",
            )),
            RemoteAway::Refused(refusal) => refused(refusal, self.what, name),
            RemoteAway::Ended(_) if has_picture => return None,
            RemoteAway::Ended(end) => Notice {
                text: String::new(),
                ..ended(end, name)
            },
        })
    }

    /// Above the last picture.
    pub fn card(&self, has_picture: bool) -> Option<Notice> {
        match &self.state {
            RemoteAway::Ended(end) if has_picture => Some(ended(end, Name(&self.name))),
            _ => None,
        }
    }

    /// The line in the header. While somebody sees this computer too, Control and Escape
    /// first stop that, so another way out is named.
    pub fn line(&self, has_picture: bool, is_seen_too: bool) -> (String, u32) {
        let text = match self.state {
            RemoteAway::Ended(_) if has_picture => return (LAST_PICTURE.into(), AMBER),
            RemoteAway::Open(What::Operate) if has_picture => {
                return (self.operates(is_seen_too), MUTED);
            }
            RemoteAway::Open(What::See) if has_picture && is_seen_too => {
                "You see this screen. The arrow leads back."
            }
            RemoteAway::Open(What::See) if has_picture => {
                "You see this screen. Control + Escape leads back."
            }
            _ if is_seen_too => "The arrow leads back.",
            _ => "Control + Escape leads back.",
        };
        (text.into(), MUTED)
    }

    fn operates(&self, is_seen_too: bool) -> String {
        let name = Name(&self.name);
        if is_seen_too {
            return name.put(
                |name| format!("You operate {name}. The arrow leads back."),
                "You operate this computer. The arrow leads back.",
            );
        }
        name.put(
            |name| format!("You operate {name}. Control + Escape leads back."),
            "You operate this computer. Control + Escape leads back.",
        )
    }

    /// Why mouse and keyboard do nothing there right now.
    fn trouble(&self) -> Option<String> {
        Some(match self.hands {
            Hands::Fine => return None,
            Hands::Slow => {
                "The connection is slow. Your last click or key has not arrived yet.".into()
            }
            Hands::HandThere => Name(&self.name).put(
                |name| format!("Somebody at {name} is using it. Your mouse and keyboard wait."),
                "Somebody there is using it. Your mouse and keyboard wait.",
            ),
            // They are true for each reason: the screen there has changed, the connection was
            // slow, or nobody there knew any more whether the button is still down.
            Hands::MissedClick => "Your last click did not count. Please click again. Until then, \
                                   nothing you type arrives."
                .into(),
            // To press it again can be wrong, because another key or letters may have come after
            // it.
            Hands::MissedKey => "A key did not count. Please click where to go on. Until then, \
                                 nothing you type arrives."
                .into(),
            // Only letters are missing, and the next ones arrive.
            Hands::MissedPart if self.was_slow => {
                "Not everything that you typed arrived. Please check the text there.".into()
            }
            // Also if nothing is missing, but somebody there may have clicked elsewhere.
            Hands::MissedPart => {
                "Please click where to go on. Until then, nothing you type arrives.".into()
            }
        })
    }

    /// The same, only while it matters. It goes into the header, or above the picture if
    /// it is too long for that.
    pub fn trouble_for(&self, has_picture: bool) -> Option<String> {
        self.trouble().filter(|_| self.is_operating(has_picture))
    }

    /// Mouse and keyboard belong to the other computer.
    fn is_operating(&self, has_picture: bool) -> bool {
        has_picture && self.state == RemoteAway::Open(What::Operate)
    }

    pub fn real_size(&self) -> Option<bool> {
        self.real_size.filter(|_| !self.is_over())
    }
}

fn refused(refusal: &RemoteRefusal, what: What, name: Name) -> Notice {
    let again = || Some((Action::OpenAgain, String::from("Try again")));
    let (title, text, button) = match refusal {
        RemoteRefusal::Never if what == What::Operate => (
            name.put(
                |name| format!("{name} cannot be operated from other computers"),
                "The other computer cannot be operated from here",
            ),
            "Somebody can change that there, in its unit.",
            again(),
        ),
        RemoteRefusal::Never => (
            name.put(
                |name| format!("{name} does not show its screen"),
                "The other computer does not show its screen",
            ),
            "Somebody can change that there, in its unit.",
            again(),
        ),
        RemoteRefusal::No => (
            name.put(
                |name| format!("Somebody at {name} said no"),
                "Somebody there said no",
            ),
            "",
            again(),
        ),
        RemoteRefusal::NoAnswer => (
            name.put(
                |name| format!("Nobody answered at {name}"),
                "Nobody answered there",
            ),
            "",
            again(),
        ),
        RemoteRefusal::Busy(other) => (
            Name(other).put(
                |other| format!("{other} is connected there already"),
                "The EvolOS that started the unit is connected there already",
            ),
            "If you take it over, that ends there.",
            Some((Action::OpenAgain, "Take it over".into())),
        ),
        RemoteRefusal::Elsewhere(other) => (
            Name(other).put(
                |other| format!("Somebody there looks at {other} now"),
                "Somebody there looks at another computer now",
            ),
            "If you take it over, that ends there.",
            Some((Action::OpenAgain, "Take it over".into())),
        ),
        RemoteRefusal::TooOld => (
            name.put(
                |name| format!("{name} needs a newer version of EvolOS"),
                "The other computer needs a newer version of EvolOS",
            ),
            "Update it there once.",
            None,
        ),
        RemoteRefusal::TooLarge => (
            name.put(
                |name| format!("The screen of {name} is too large"),
                "The screen of the other computer is too large",
            ),
            "EvolOS cannot show it here.",
            None,
        ),
        RemoteRefusal::NotNow => (
            name.put(
                |name| format!("{name} has something else to do now"),
                "The other computer has something else to do now",
            ),
            "Try again in a moment.",
            again(),
        ),
        RemoteRefusal::Unreachable => (
            name.put(
                |name| format!("{name} does not answer"),
                "The other computer does not answer",
            ),
            "Is it switched on, and in the same network?",
            again(),
        ),
    };
    Notice {
        title,
        text: text.into(),
        button,
    }
}

fn ended(end: &RemoteEnd, name: Name) -> Notice {
    let title = match end {
        RemoteEnd::Closed => "The connection is closed".into(),
        RemoteEnd::StoppedThere => name.put(
            |name| format!("Somebody at {name} stopped it"),
            "Somebody there stopped it",
        ),
        RemoteEnd::Replaced(other) => Name(other).put(
            |other| format!("{other} took over"),
            "The EvolOS that started the unit took over",
        ),
        RemoteEnd::Choice => name.put(
            // It can still be possible after a question there, and whoever operated that
            // computer can have done it.
            |name| format!("What others may do at {name} has changed"),
            "What others may do there has changed",
        ),
        RemoteEnd::Unit => name.put(
            |name| format!("{name} is not in your unit any more"),
            "The other computer is not in your unit any more",
        ),
        RemoteEnd::Line => "The connection ended".into(),
        RemoteEnd::Fault => "Something did not work, so the connection ended".into(),
    };
    let can_return = *end != RemoteEnd::Unit;
    Notice {
        title,
        text: LAST_PICTURE.into(),
        button: can_return.then(|| (Action::OpenAgain, "Connect again".into())),
    }
}

/// At most [`evolos_protocol::MAX_LAYOUT`] bytes.
const fn layout_name(layout: Layout) -> &'static str {
    match layout {
        Layout::Us => "us",
        Layout::German => "german",
    }
}

/// `None` if this version does not know it.
pub(crate) fn layout_of(name: &str) -> Option<Layout> {
    let all = [Layout::Us, Layout::German];
    all.into_iter().find(|&layout| layout_name(layout) == name)
}

impl App {
    pub(crate) fn is_afar(&self) -> bool {
        matches!(self.view, View::Made(Origin::Remote(_)))
    }

    /// From the page of the other computer.
    pub(crate) fn see_screen(&mut self) {
        let wanted = self.devices.screen_to_see();
        if let Some((to, name)) = wanted.map(|(key, name)| (key, String::from(name))) {
            self.open_screen(to, name, What::See, false);
        }
    }

    /// The same, with mouse and keyboard.
    pub(crate) fn operate_screen(&mut self) {
        let wanted = self.devices.screen_to_operate();
        if let Some((to, name)) = wanted.map(|(key, name)| (key, String::from(name))) {
            self.open_screen(to, name, What::Operate, false);
        }
    }

    fn open_screen(&mut self, to: PublicKey, name: String, what: What, instead: bool) {
        self.leave_screens();
        let now = self.now.as_millis() as u32;
        let id = self.afar.last.wrapping_add(1).max(now);
        self.afar.last = id;
        self.afar.wish = Some(DevicesRequest::OpenRemote {
            id,
            to,
            what,
            layout: layout_name(self.layout()).into(),
            instead,
        });
        let title = Name(&name).put(|name| name.into(), "The EvolOS that started the unit");
        let look = Look {
            id,
            to,
            what,
            name,
            state: RemoteAway::Calls,
            hands: Hands::Fine,
            was_slow: false,
            real_size: None,
            closes: None,
        };
        self.push_view(Open::afar(Origin::Remote(id), Hosted::remote(&title), look));
        self.show(View::Made(Origin::Remote(id)));
    }

    /// The cell of the view has to be ordered first, so that both sides of the session
    /// find each other.
    pub(crate) fn ask_for_screen(&mut self) {
        let wish = self.afar.wish.take();
        self.effects.extend(wish.map(Effect::Devices));
    }

    /// After a refusal or an end, in a new view.
    pub(crate) fn connect_again(&mut self) {
        let look = self.open.last().and_then(|open| open.look.as_ref());
        let Some(look) = look.filter(|look| look.is_over()) else {
            return;
        };
        let instead = matches!(
            look.state,
            RemoteAway::Refused(RemoteRefusal::Busy(_) | RemoteRefusal::Elsewhere(_))
        );
        let (to, name, what) = (look.to, look.name.clone(), look.what);
        self.open_screen(to, name, what, instead);
    }

    /// Nobody sees another screen any more. What still runs says goodbye first.
    pub(crate) fn leave_screens(&mut self) {
        let mut says_goodbye = false;
        let (until, unsent) = (self.now + GOODBYE, self.afar.wish.take().is_some());
        let last = self.afar.last;
        self.open.retain_mut(|open| {
            let Some(look) = &mut open.look else {
                return true;
            };
            if look.is_over() || unsent && look.id == last {
                return false;
            }
            if look.closes.is_none() {
                look.closes = Some(until);
                says_goodbye = true;
            }
            true
        });
        // The last one is what a person sees, and nobody sees these any more.
        let is_seen = |open: &Open| open.look.as_ref().is_none_or(|look| look.closes.is_none());
        self.open.sort_by_key(is_seen);
        if says_goodbye {
            let close = DevicesRequest::CloseRemote(RemoteSide::Looker);
            self.effects.push(Effect::Devices(close));
        }
    }

    fn looks(&mut self) -> impl Iterator<Item = (&mut Hosted, &mut Look)> {
        let all = self.open.iter_mut();
        all.filter_map(|open| Some((&mut open.content, open.look.as_mut()?)))
    }

    /// How far it is, as the cell `devices` says.
    pub(crate) fn screen_news(&mut self, id: u32, state: RemoteAway) {
        for (view, look) in self.looks() {
            if look.id != id || look.is_over() {
                continue;
            }
            look.state = match state {
                RemoteAway::Refused(refusal) => RemoteAway::Refused(refusal.heard()),
                RemoteAway::Ended(end) => RemoteAway::Ended(end.heard()),
                state => state,
            };
            if !view.has_picture() && look.is_over() {
                view.end();
            }
            break;
        }
        self.open.retain(|open| !open.is_left());
    }

    /// The cell `devices` is gone, and every session with it.
    pub(crate) fn screens_lost(&mut self) {
        self.afar.wish = None;
        for (_, look) in self.looks().filter(|(_, look)| !look.is_over()) {
            look.state = RemoteAway::Ended(RemoteEnd::Fault);
        }
        self.open.retain(|open| !open.is_left());
    }

    /// A view that hangs or fell over ends its session. Nobody waits for ever for a
    /// goodbye.
    pub(crate) fn watch_screens(&mut self) {
        let now = self.now;
        self.open.retain(|open| {
            let closes = open.look.as_ref().and_then(|look| look.closes);
            closes.is_none_or(|until| now < until)
        });
        let mut has_failed = false;
        for (view, look) in self.looks() {
            if view.is_over() && !look.is_over() && look.closes.is_none() {
                look.state = RemoteAway::Ended(RemoteEnd::Fault);
                has_failed = true;
            }
        }
        if has_failed {
            let close = DevicesRequest::CloseRemote(RemoteSide::Looker);
            self.effects.push(Effect::Devices(close));
        }
    }

    pub(crate) fn rest_of_screens(&self) -> Option<Duration> {
        let looks = self.open.iter().filter_map(|open| open.look.as_ref());
        let closes = looks.filter_map(|look| look.closes).min()?;
        Some(closes.saturating_sub(self.now))
    }

    pub(crate) fn real_size_is(&mut self, serial: u32, real_size: Option<bool>) {
        let look = self.looks().find(|(view, _)| view.serial == serial);
        if let Some((_, look)) = look {
            look.real_size = real_size;
        }
    }

    /// How mouse and keyboard get on there, for the line above the view.
    pub(crate) fn hands_are(&mut self, serial: u32, hands: Hands) {
        let look = self.looks().find(|(view, _)| view.serial == serial);
        if let Some((_, look)) = look {
            look.was_slow = look.hands == Hands::Slow;
            look.hands = hands;
        }
    }

    /// While a person operates another computer, every key belongs to it, also those that
    /// do something here otherwise. The text field below keeps its own.
    pub(crate) fn goes_there(&mut self, key: Key) -> bool {
        let open = self.open.last().filter(|_| self.focus.is_none());
        let look = open.and_then(|open| Some((&open.content, open.look.as_ref()?)));
        let is_operating = look.is_some_and(|(view, look)| look.is_operating(view.has_picture()));
        is_operating && self.on_screen(|view| view.key_there(key)).is_some()
    }

    pub(crate) fn toggle_real_size(&mut self) {
        self.focus = None;
        if let Some((view, look)) = self.looks().last()
            && let Some(is_real) = look.real_size()
        {
            view.tell(ToView::RealSize(!is_real));
        }
    }

    /// The way out that always works, also while the keyboard belongs to the other
    /// computer.
    pub(crate) fn leads_back(&mut self, key: Key) -> bool {
        let is_way_out = key.usage == keys::ESCAPE && key.control;
        let leads = is_way_out && self.is_afar() && self.question.is_none();
        if leads {
            self.act(Action::BackToChat);
        }
        leads
    }

    /// Whether the user wants the screen of a computer that the text names. Its page
    /// has the button, so nothing begins by mistake.
    pub(crate) fn asks_for_screen(&self, text: &str) -> Option<PublicKey> {
        let plain = text.trim().to_lowercase();
        let begins = [
            "operate ",
            "see the screen of ",
            "show the screen of ",
            "show me the screen of ",
        ];
        let is_order = begins.iter().any(|begin| plain.starts_with(begin));
        self.devices.computer_in(text).filter(|_| is_order)
    }

    pub(crate) fn show_computer(&mut self, key: PublicKey) {
        self.show_unit();
        self.devices
            .act(evolos_devices_view::Action::AskManager(key));
    }
}

impl Open {
    /// Nobody sees it any more, and the other side heard the goodbye.
    fn is_left(&self) -> bool {
        let look = self.look.as_ref();
        look.is_some_and(|look| look.is_over() && look.closes.is_some())
    }
}

#[cfg(test)]
pub(crate) mod tests;
