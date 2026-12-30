//! The page of another computer of the unit: how it is, and what a person at this
//! one wants from it. See docs/adr/0073-operate-another-evolos.md
//!
//! What a computer says about itself comes from a stranger. It is only for people,
//! and no model gets any of it.

use alloc::{format, string::String, vec::Vec};
use core::time::Duration;
use evolos_actions::is_written_in;
use evolos_device::PublicKey;
use evolos_elements::{
    content::Tone,
    flow::{At, Flow},
    scene::{Button, Look, Scene as AnyScene},
};
use evolos_protocol::{
    Choice, DevicesRequest, LEVEL_OF_HANDS, LEVEL_OF_SCREEN, ManagerInfo, PcOrder, PcSays, PcState,
    RemoteRefusal, UpdateProblem, UpdateState, What,
};

use crate::{Action, Devices, state::Question, words::span};

type Scene<'a> = AnyScene<'a, Action>;

/// If it still answers after this time, it did not restart.
const STILL_THERE: Duration = Duration::from_secs(60);
/// After this time, a person should look there.
const TOO_LONG: Duration = Duration::from_secs(300);
/// Until the other computer says by itself what it does with a new version.
const BEGINS: Duration = Duration::from_secs(15);

pub(crate) struct Computer {
    key: PublicKey,
    /// Its last answer since the page was opened.
    says: Option<PcSays>,
    /// Why there is no newer one.
    refusal: Option<RemoteRefusal>,
    order: Option<(PcOrder, Progress)>,
}

/// How far an order is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Progress {
    Sent,
    /// The other computer does it.
    Accepted {
        since: Duration,
        /// It was out of reach since then.
        was_away: bool,
    },
    Refused(RemoteRefusal),
}

impl Computer {
    /// Whether an accepted order still explains what the page shows.
    fn goes_on(&self, order: PcOrder, since: Duration, was_away: bool, now: Duration) -> bool {
        let Some(says) = &self.says else {
            return true;
        };
        let state = says.state.as_ref();
        let elapsed = now.saturating_sub(since);
        match order {
            PcOrder::Restart => {
                let runs = state.map(|state| Duration::from_secs(state.seconds.into()));
                let is_new = runs.is_some_and(|runs| runs < elapsed);
                !was_away && !is_new && elapsed < STILL_THERE
            }
            PcOrder::Install => match state.map(|state| &state.update) {
                Some(UpdateState::Unknown) => true,
                Some(UpdateState::Available { .. } | UpdateState::Newest)
                | Some(UpdateState::Failed(_))
                | None => elapsed < BEGINS,
                Some(_) => false,
            },
        }
    }

    fn is_restarting(&self) -> bool {
        matches!(
            self.order,
            Some((PcOrder::Restart, Progress::Accepted { .. }))
        )
    }

    /// Whether an order makes sense now.
    fn can_order(&self, order: PcOrder, now: Duration) -> bool {
        let is_busy = match &self.order {
            None | Some((_, Progress::Refused(_))) => false,
            // It can be that nothing ever comes of it.
            Some((PcOrder::Install, Progress::Accepted { since, .. })) => {
                now.saturating_sub(*since) < BEGINS
            }
            Some((_, Progress::Sent | Progress::Accepted { .. })) => true,
        };
        let says = self.says.as_ref().filter(|_| self.refusal.is_none());
        says.is_some_and(|says| {
            let is_possible = order == PcOrder::Restart || install_label(says).is_some();
            says.choice.of(What::Operate) != Choice::Never && is_possible && !is_busy
        })
    }

    /// Whether its last answer lets a person here see its screen.
    fn can_see(&self) -> bool {
        let says = self.says.as_ref().filter(|_| self.refusal.is_none());
        let allows = |says: &PcSays| {
            says.level >= LEVEL_OF_SCREEN && says.choice.of(What::See) != Choice::Never
        };
        says.is_some_and(allows) && !self.is_restarting()
    }

    /// The same with mouse and keyboard.
    fn can_operate(&self) -> bool {
        let says = self.says.as_ref().filter(|_| self.refusal.is_none());
        let allows = |says: &PcSays| {
            says.level >= LEVEL_OF_HANDS && says.choice.of(What::Operate) != Choice::Never
        };
        says.is_some_and(allows) && !self.is_restarting()
    }

    /// What its last answer allows.
    fn operate(&self) -> Option<Choice> {
        let says = self.says.as_ref()?;
        Some(says.choice.of(What::Operate))
    }
}

impl Devices {
    /// Whether the page of another computer is open. A model must not read it.
    pub fn shows_computer(&self) -> bool {
        self.open_computer().is_some()
    }

    pub(crate) fn open_computer(&self) -> Option<PublicKey> {
        match self.question {
            Some(Question::Manager(key)) => Some(key),
            _ => None,
        }
    }

    /// The other computer of the unit whose name is in the text, if it is only one.
    pub fn computer_in(&self, text: &str) -> Option<PublicKey> {
        let managers = self.unit.iter().flat_map(|unit| &unit.managers);
        let is_meant = |one: &&ManagerInfo| {
            !one.is_me && !one.name.is_empty() && is_written_in(&one.name, text)
        };
        let mut named = managers.filter(is_meant);
        let first = named.next()?;
        named.next().is_none().then_some(first.key)
    }

    /// The computer whose page is open, if a person here may see its screen, and its
    /// name.
    pub fn screen_to_see(&self) -> Option<(PublicKey, &str)> {
        self.open_if(Computer::can_see)
    }

    /// The same, if a person here may use mouse and keyboard there.
    pub fn screen_to_operate(&self) -> Option<(PublicKey, &str)> {
        self.open_if(Computer::can_operate)
    }

    fn open_if(&self, allows: impl Fn(&Computer) -> bool) -> Option<(PublicKey, &str)> {
        let key = self.open_computer()?;
        let computer = self.computers.iter().find(|one| one.key == key)?;
        let one = self.manager(|one| one.key == key)?;
        allows(computer).then_some((key, &one.name))
    }

    fn computer(&mut self, key: PublicKey) -> Option<&mut Computer> {
        self.computers.iter_mut().find(|one| one.key == key)
    }

    pub(crate) fn ask_manager(&mut self, key: PublicKey) {
        if self.manager(|one| one.key == key && !one.is_me).is_none() {
            return;
        }
        // What it said some time ago is old. An order can still be on its way.
        let old = self.computers.iter().position(|one| one.key == key);
        let order = old.and_then(|place| self.computers.swap_remove(place).order);
        let is_over = |(_, progress): &(_, _)| matches!(progress, Progress::Refused(_));
        self.computers.push(Computer {
            key,
            says: None,
            refusal: None,
            order: order.filter(|order| !is_over(order)),
        });
        self.ask(Question::Manager(key));
    }

    pub(crate) fn forget_computers(&mut self) {
        let managers = self.unit.as_ref().map_or(&[][..], |unit| &unit.managers);
        let is_there = |key| managers.iter().any(|one| one.key == key && !one.is_me);
        self.computers.retain(|one| is_there(one.key));
    }

    pub(crate) fn show_computer(&mut self, key: PublicKey, says: Result<PcSays, RemoteRefusal>) {
        let now = self.now;
        let Some(computer) = self.computer(key) else {
            return;
        };
        match says {
            Ok(says) => (computer.says, computer.refusal) = (Some(says), None),
            Err(refusal) => {
                if let Some((_, Progress::Accepted { was_away, .. })) = &mut computer.order {
                    *was_away |= refusal == RemoteRefusal::Unreachable;
                }
                computer.refusal = Some(refusal);
                return;
            }
        }
        let is_over = match computer.order {
            Some((order, Progress::Accepted { since, was_away })) => {
                !computer.goes_on(order, since, was_away, now)
            }
            // Somebody there has changed the choice since then.
            Some((_, Progress::Refused(RemoteRefusal::Never))) => {
                computer.operate() != Some(Choice::Never)
            }
            _ => false,
        };
        if is_over {
            computer.order = None;
        }
    }

    pub(crate) fn order_computer(&mut self, order: PcOrder) {
        let now = self.now;
        let Some(to) = self.open_computer() else {
            return;
        };
        if let Some(computer) = self.computer(to).filter(|one| one.can_order(order, now)) {
            computer.order = Some((order, Progress::Sent));
            self.effects.push(DevicesRequest::OrderPc { to, order });
        }
    }

    pub(crate) fn show_ordered(
        &mut self,
        to: PublicKey,
        order: PcOrder,
        result: Result<(), RemoteRefusal>,
    ) {
        let since = self.now;
        let Some(computer) = self.computer(to) else {
            return;
        };
        if computer.order == Some((order, Progress::Sent)) {
            let progress = match result {
                Ok(()) => Progress::Accepted {
                    since,
                    was_away: false,
                },
                Err(refusal) => Progress::Refused(refusal),
            };
            computer.order = Some((order, progress));
        }
    }

    /// How the computer is, and what a person can do there from here.
    pub(crate) fn draw_computer(&self, scene: &mut Scene, at: At, one: &ManagerInfo) -> i32 {
        let Some(computer) = self.computers.iter().find(|it| it.key == one.key) else {
            return 0;
        };
        let name = Name(&one.name);
        let mut flow = Flow::new(at);
        if computer.is_restarting() {
            let (tone, text) = self.restarting(computer, name);
            flow.add(|at| scene.alert(at, tone, "", &text));
            return flow.height();
        }
        let says = match (&computer.says, &computer.refusal) {
            (_, Some(refusal)) => {
                let (tone, text) = not_told(refusal, name);
                flow.add(|at| scene.alert(at, tone, "", &text));
                None
            }
            (None, None) => {
                flow.add(|at| scene.note(at, "Asking this computer how it is."));
                None
            }
            (Some(says), None) => {
                flow.add(|at| scene.body(at, &described(says)));
                Some(says)
            }
        };
        let operate = says.map(|says| says.choice.of(What::Operate));
        if let Some((tone, text)) = news(computer, operate, name, self.now) {
            flow.add(|at| scene.alert(at, tone, "", &text));
        } else if let Some((is_note, text)) = says.and_then(allowed) {
            flow.add(|at| match is_note {
                true => scene.note(at, text),
                false => scene.alert(at, Tone::Info, "", text),
            });
        }
        let can_see = computer.can_see();
        if let Some(says) = says.filter(|_| can_see || operate != Some(Choice::Never)) {
            let can_order = |order| computer.can_order(order, self.now);
            let can_operate = computer.can_operate();
            let screen = Screen {
                can_see,
                can_operate,
            };
            flow.add(|at| draw_orders(scene, at, says, name, screen, can_order));
            if says.level < LEVEL_OF_SCREEN && says.choice.of(What::See) != Choice::Never {
                let text = name.put(
                    |name| {
                        format!(
                            "You can also see the screen of {name} once it has a newer version of \
                             EvolOS."
                        )
                    },
                    "You can also see the screen of this computer once it has a newer version of \
                     EvolOS.",
                );
                flow.near(|at| scene.note(at, &text));
            } else if says.level < LEVEL_OF_HANDS && operate != Some(Choice::Never) {
                let text = name.put(
                    |name| {
                        format!(
                            "You can also use mouse and keyboard of {name} from here once it has a \
                             newer version of EvolOS."
                        )
                    },
                    "You can also use mouse and keyboard of this computer from here once it has a \
                     newer version of EvolOS.",
                );
                flow.near(|at| scene.note(at, &text));
            }
        }
        flow.height()
    }

    fn restarting(&self, computer: &Computer, name: Name) -> (Tone, String) {
        let since = match computer.order {
            Some((_, Progress::Accepted { since, .. })) => since,
            _ => self.now,
        };
        if computer.refusal.is_some() && self.now.saturating_sub(since) >= TOO_LONG {
            let text = name.put(
                |name| {
                    format!(
                        "{name} has not come back after its restart. Somebody has to look at it there."
                    )
                },
                "This computer has not come back after its restart. Somebody has to look at it there.",
            );
            return (Tone::Warning, text);
        }
        let text = name.put(
            |name| format!("{name} restarts. This page goes on as soon as it answers again."),
            "This computer restarts. This page goes on as soon as it answers again.",
        );
        (Tone::Info, text)
    }
}

const NO_ACCESS: &str =
    "This computer allows no access. Somebody can change that there, in its unit.";

/// What its choice means for a person here, and whether that is only a note.
fn allowed(says: &PcSays) -> Option<(bool, &'static str)> {
    let shows = says.level >= LEVEL_OF_SCREEN;
    let has_hands = says.level >= LEVEL_OF_HANDS;
    let see = shows.then_some(says.choice.of(What::See));
    Some(match (says.choice.of(What::Operate), see) {
        (Choice::Never, Some(Choice::Ask)) => (
            true,
            "Somebody there has to agree before you see the screen. Nobody can operate this \
             computer from here.",
        ),
        (Choice::Never, Some(Choice::Always)) => (
            true,
            "You can see the screen of this computer, but not operate it. Somebody can change that \
             there, in its unit.",
        ),
        (Choice::Never, _) => (false, NO_ACCESS),
        (Choice::Ask, Some(Choice::Ask)) if has_hands => (
            true,
            "Somebody there has to agree to each order, and before you see or operate this \
             computer.",
        ),
        (Choice::Ask, Some(_)) if has_hands => (
            true,
            "Somebody there has to agree to each order, and before you operate this computer.",
        ),
        (Choice::Ask, Some(Choice::Ask)) => (
            true,
            "Somebody there has to agree to each order, and before you see the screen.",
        ),
        (Choice::Ask, _) => (true, "Somebody there has to agree to each order."),
        (Choice::Always, _) => return None,
    })
}

/// Of the other computer. The one that started the unit has none.
#[derive(Clone, Copy)]
struct Name<'a>(&'a str);

impl Name<'_> {
    /// Both are whole sentences, so both can be translated.
    fn put(self, with: impl FnOnce(&str) -> String, without: &str) -> String {
        match self.0 {
            "" => without.into(),
            name => with(name),
        }
    }
}

/// What a person here can do with the screen of the other computer.
#[derive(Clone, Copy)]
struct Screen {
    can_see: bool,
    can_operate: bool,
}

fn draw_orders(
    scene: &mut Scene,
    at: At,
    says: &PcSays,
    name: Name,
    screen: Screen,
    can_order: impl Fn(PcOrder) -> bool,
) -> i32 {
    let mut flow = Flow::new(at);
    let see = Button::new(Some(Action::SeeScreen), "See the screen", Look::Outlined);
    if says.choice.of(What::Operate) == Choice::Never {
        return scene.buttons(at, &[see]);
    }
    let state = says.state.as_ref();
    let comes_back = state.is_none_or(|state| state.comes_back);
    if !comes_back {
        let text = name.put(
            |name| {
                format!(
                    "{name} uses Wi-Fi. After a restart, you cannot reach it until somebody \
                     there connects it again."
                )
            },
            "This computer uses Wi-Fi. After a restart, you cannot reach it until somebody there \
             connects it again.",
        );
        flow.add(|at| scene.alert(at, Tone::Warning, "", &text));
    }
    // One that takes over by itself needs no restart.
    let is_ready = state.is_some_and(|state| matches!(state.update, UpdateState::NextStart { .. }));
    let install = install_label(says);
    flow.add(|at| {
        let action = |order| can_order(order).then_some(Action::Order(order));
        let mut buttons = Vec::new();
        if screen.can_operate {
            buttons.push(Button::new(
                Some(Action::Operate),
                "Operate",
                Look::Outlined,
            ));
        }
        if screen.can_see {
            buttons.push(see);
        }
        if let Some(label) = &install {
            buttons.push(Button::new(action(PcOrder::Install), label, Look::Outlined));
        }
        let label = if comes_back {
            "Restart"
        } else {
            "Restart anyway"
        };
        let look = if is_ready {
            Look::Strong
        } else {
            Look::Outlined
        };
        buttons.push(Button::new(action(PcOrder::Restart), label, look));
        scene.buttons(at, &buttons)
    });
    flow.height()
}

/// What the button says, `None` if there is nothing to install now.
fn install_label(says: &PcSays) -> Option<String> {
    const LOOK: &str = "Look for a new version and install it";
    match says.state.as_ref().map(|state| &state.update) {
        Some(UpdateState::Available { version, .. }) => Some(format!("Install {version}")),
        Some(UpdateState::Unknown | UpdateState::Newest | UpdateState::Failed(_)) | None => {
            Some(LOOK.into())
        }
        Some(_) => None,
    }
}

/// Why it does not say how it is.
fn not_told(refusal: &RemoteRefusal, name: Name) -> (Tone, String) {
    match refusal {
        RemoteRefusal::TooOld => (Tone::Info, too_old(name)),
        RemoteRefusal::Unreachable => {
            let text = "Not reached yet. Is it switched on, and in the same network?";
            (Tone::Info, text.into())
        }
        _ => (Tone::Info, busy(name)),
    }
}

fn too_old(name: Name) -> String {
    name.put(
        |name| format!("{name} needs a newer version of EvolOS for this. Update it there once."),
        "This computer needs a newer version of EvolOS for this. Update it there once.",
    )
}

fn busy(name: Name) -> String {
    name.put(
        |name| format!("{name} has something else to do now. Try again in a moment."),
        "This computer has something else to do now. Try again in a moment.",
    )
}

/// What became of the last order.
fn news(
    computer: &Computer,
    operate: Option<Choice>,
    name: Name,
    now: Duration,
) -> Option<(Tone, String)> {
    let (order, progress) = computer.order.as_ref()?;
    Some(match progress {
        Progress::Sent if operate == Some(Choice::Ask) => {
            let text = name.put(
                |name| format!("Somebody at {name} has to agree."),
                "Somebody there has to agree.",
            );
            (Tone::Info, text)
        }
        Progress::Sent => (Tone::Info, "The order is on its way.".into()),
        Progress::Accepted { since, .. } => {
            let text = if now.saturating_sub(*since) < BEGINS {
                "It has the order. What becomes of it appears here."
            } else {
                "It does not say yet what became of the order. Somebody may have turned off new \
                 versions there, in Setup."
            };
            (Tone::Info, text.into())
        }
        Progress::Refused(refusal) => (Tone::Warning, refused(refusal, *order, name)),
    })
}

fn refused(refusal: &RemoteRefusal, order: PcOrder, name: Name) -> String {
    match refusal {
        RemoteRefusal::Never => NO_ACCESS.into(),
        RemoteRefusal::No => name.put(
            |name| format!("Somebody at {name} said no."),
            "Somebody there said no.",
        ),
        RemoteRefusal::NoAnswer => name.put(
            |name| format!("Nobody answered at {name}."),
            "Nobody answered there.",
        ),
        RemoteRefusal::TooOld => too_old(name),
        RemoteRefusal::Busy(_)
        | RemoteRefusal::Elsewhere(_)
        | RemoteRefusal::TooLarge
        | RemoteRefusal::NotNow => busy(name),
        RemoteRefusal::Unreachable => match order {
            PcOrder::Restart => "The connection ended before the answer, so nobody knows whether \
                                 it restarts. You see here how long it has been running."
                .into(),
            PcOrder::Install => "The connection ended before the answer, so nobody knows whether \
                                 it installs the new version. You see here how far it is."
                .into(),
        },
    }
}

/// How it is, in a few sentences.
fn described(says: &PcSays) -> String {
    let version = &says.version;
    let Some(state) = &says.state else {
        return format!(
            "Version {version}. This computer does not say how it is. It may still be starting, its \
             chat may hang, or its version may be very different from the one here."
        );
    };
    let time = span(state.seconds.into());
    let begin = format!("Version {version}, running for {time}.");
    let mut all = Vec::from([begin, parts(state)]);
    all.extend(updated(&state.update));
    all.join(" ")
}

fn parts(state: &PcState) -> String {
    let mut names: Vec<&str> = Vec::new();
    for name in state.failed.iter().map(|name| part(name)) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    match names[..] {
        [] => "All parts work.".into(),
        [one] => format!("One part does not work: {one}."),
        _ => format!("Some parts do not work: {}.", names.join(", ")),
    }
}

/// What the cell does, for people. Its name comes from a stranger.
fn part(cell: &str) -> &'static str {
    match cell {
        "display" => "screen",
        "chat" => "chat",
        "model" => "language model",
        "picker" => "models on other computers",
        "network" => "network",
        "fetcher" => "downloads",
        "clock" => "clock",
        "storage" => "saving",
        "library" => "list of models",
        "sharing" => "sharing",
        "keys" => "keys",
        "devices" => "devices",
        "automate" => "Automation",
        "workshop" => "workshop for drivers",
        "analysis" => "view for old devices",
        "updates" => "updates",
        "web" => "web pages",
        "wifi" => "Wi-Fi",
        "camera" => "camera",
        "remote" => "showing its screen to other computers",
        "install" => "installation",
        "driver 1" | "driver 2" | "driver 3" | "driver 4" => "a driver",
        "view 1" | "view 2" | "view 3" | "view 4" => "an open view",
        _ => "another part",
    }
}

fn updated(update: &UpdateState) -> Option<String> {
    Some(match update {
        UpdateState::Unknown => return None,
        UpdateState::NoKey => "New versions reach it only with a stick.".into(),
        UpdateState::NoRoom => "Its stick has no room for a new version.".into(),
        UpdateState::Checking => "It looks for a new version now.".into(),
        UpdateState::Newest => "It has the newest version.".into(),
        UpdateState::Available { version, .. } => format!("There is a new version, {version}."),
        UpdateState::Loading {
            version,
            is_waiting: true,
            ..
        } => format!("Version {version} goes on loading once the network there works."),
        UpdateState::Loading {
            version,
            done,
            bytes,
            ..
        } => {
            let (done, bytes) = (u128::from(*done), u128::from((*bytes).max(1)));
            let percent = (done * 100 / bytes).min(100);
            format!("Version {version} is loading, {percent} percent.")
        }
        UpdateState::NextStart { version } => {
            format!("Version {version} is ready and starts with the next restart.")
        }
        UpdateState::TakesOver { version } => format!(
            "Version {version} is ready. It takes over without a restart as soon as nobody there \
             would lose anything."
        ),
        UpdateState::OnTrial { version } => format!(
            "Version {version} runs for the first time. If it does not work, the one before comes \
             back."
        ),
        UpdateState::Failed(problem) => failed(problem),
    })
}

fn failed(problem: &UpdateProblem) -> String {
    match problem {
        UpdateProblem::Offline => {
            "It cannot look for a new version, because it is not connected to the internet.".into()
        }
        UpdateProblem::Unreachable => {
            "It did not reach the place with the new versions. Try again later.".into()
        }
        UpdateProblem::Clock => {
            "Its clock is wrong, so it cannot check a new version. Set the time there first.".into()
        }
        UpdateProblem::Signature => {
            "The new version is not genuine, so it did not install it.".into()
        }
        UpdateProblem::Unusable => {
            "It cannot install the new version by itself. This needs a stick.".into()
        }
        UpdateProblem::WrongFile => "A file of the new version arrived damaged. Try again.".into(),
        UpdateProblem::Stick => "It could not save the new version.".into(),
        UpdateProblem::DidNotWork { version } => {
            format!("Version {version} did not work there, so the one before is back.")
        }
    }
}
