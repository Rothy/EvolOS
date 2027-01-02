//! What EvolOS can do for whoever asks: a button, a written command, a model
//! or later a program outside. Every action is described once, in the form of
//! a tool of the Model Context Protocol (MCP).
//!
//! A [`Call`] is only a wish. Whoever carries it out checks who asked and
//! whether the user has to agree, see [`Call::consent`].
#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod about;
mod also;
mod camera;
mod computer;
mod devices;
mod job;
mod more;
mod named;
mod page;
mod pick;
mod plan;
mod reach;
mod rooms;
mod setting;
pub mod tree;
mod view;
mod wish;

pub use about::{about, about_briefly, about_orders, about_talking};
pub use also::{Naming, naming};
pub use camera::{CAMERA_ACTIONS, about_camera, names_camera, wanted_camera};
pub use computer::RemoteComputer;
pub use devices::{
    DEVICE_ACTIONS, DeviceFunction, FunctionName, about_devices, is_written_in, says_state,
    wanted_state,
};
pub use job::{JOBS, Job, JobId, job_wish};
pub use more::{Subject, looked_up, may_look_up};
pub use named::{Missed, Named, is_same_name, the_one};
pub use page::{PAGES, Page, PageId, page_wish};
pub use pick::{PICKS, Pick, PickId, is_name_in};
pub use plan::{
    AUTOMATION_ACTIONS, NoWish, OneDay, PlanWish, StartWish, about_automation, asks_for_answer,
    is_about_plans, is_only_once, may_be_later, may_be_plan, names_state, plan_wish, wanted_plan,
};
pub use reach::{Buttons, Reach};
pub use rooms::{
    Keeps, ROOMS_ACTIONS, RoomsWish, about_rooms, room_kind, rooms_wish, wanted_rooms,
};
pub use setting::{
    Change, Range, SETTINGS, Setting, SettingId, SettingWish, Value as SettingValue, setting_wish,
};
pub use view::{Step, VIEW_ACTIONS, about_view, view_change, view_steps};
pub use wish::{is_wish_for_change, is_wish_for_view};

use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use camera::SHOW_CAMERA;
use core::net::Ipv4Addr;
use evolos_protocol::{Address, Addressing};
use evolos_zones::{Zone, named};
use job::DO;
use more::MORE_FUNCTIONS;
use page::OPEN_PAGE;
use pick::CHOOSE;
use plan::{CHANGE_AUTOMATION, MAKE_AUTOMATION, REMOVE_AUTOMATION};
use rooms::CHANGE_ROOMS;
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::Value;
use setting::{CHANGE_SETTING, UNDO};
use view::{CHANGE_VIEW, STEPS, USE_VIEW};

/// What nearly every home network uses.
pub const USUAL_PREFIX: u8 = 24;

#[derive(Debug)]
pub struct Action {
    pub name: &'static str,
    pub description: &'static str,
    pub parameters: &'static [Parameter],
}

#[derive(Debug)]
pub struct Parameter {
    pub name: &'static str,
    pub description: &'static str,
    pub kind: Kind,
    pub required: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    Choice(&'static [Choice]),
    /// Such as 192.168.1.50, or 192.168.1.50/24 if the prefix matters.
    Ip,
    /// Another computer, such as 192.168.1.30 or 192.168.1.30:11434.
    Computer,
    Text,
    /// A text, but models also write a number, a list or `true`. Whoever reads it decides
    /// what counts.
    Loose,
    /// What to do in a view, see [`Step`].
    Steps,
    /// The name of one of the [`SETTINGS`].
    Setting,
    /// The name of one of the [`PAGES`].
    Page,
    /// The name of one of the [`JOBS`].
    Job,
    /// The name of one of the [`PICKS`].
    Pick,
    /// A [`Subject`].
    Subject,
    /// What the user said for the dialog that opens. Only some subjects have one.
    Proposal,
}

const PROPOSAL: Parameter = Parameter {
    name: "value",
    // Each subject has its own, see `Subject::proposal`.
    description: "",
    kind: Kind::Proposal,
    required: false,
};

#[derive(Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: &'static str,
    /// Who writes one of these names this choice. Models make choices up.
    words: &'static [&'static str],
}

const LAYOUTS: &[Choice] = &[
    Choice {
        value: "us",
        words: &[
            "us", "u.s", "usa", "american", "english", "qwerty", "englisch", "amerikan",
        ],
    },
    Choice {
        value: "german",
        words: &["german", "umlaut", "qwertz", "deutsch", "ä", "ö", "ü", "ß"],
    },
];

const OPEN_VIEW: &str = "open_view";

pub static ACTIONS: [Action; 17] = [
    Action {
        name: "set_keyboard",
        description: "Switches the keyboard layout of this computer, also if letters are mixed up \
                      or missing",
        parameters: &[Parameter {
            name: "layout",
            description: "german has umlauts, and Y and Z the other way round",
            kind: Kind::Choice(LAYOUTS),
            required: true,
        }],
    },
    Action {
        name: "set_time_zone",
        description: "Sets the time zone of this computer",
        parameters: &[Parameter {
            name: "city",
            description: "A large city in the time zone, such as Berlin",
            kind: Kind::Text,
            required: true,
        }],
    },
    Action {
        name: "set_address",
        description: "Gives this computer a fixed address in the network",
        parameters: &[
            Parameter {
                name: "address",
                description: "The new IP address",
                kind: Kind::Ip,
                required: true,
            },
            Parameter {
                name: "router",
                description: "The IP address of the router",
                kind: Kind::Ip,
                required: false,
            },
            Parameter {
                name: "dns",
                description: "The IP address of the DNS server",
                kind: Kind::Ip,
                required: false,
            },
        ],
    },
    Action {
        name: "use_automatic_address",
        description: "Lets the network assign the address of this computer with DHCP",
        parameters: &[],
    },
    Action {
        name: "check_network",
        description: "Tests the connection to the network and the internet, also \
                      if it does not work",
        parameters: &[],
    },
    Action {
        name: "find_models",
        description: "Connects to AI models on other computers in the network, such as Ollama, or \
                      looks for them",
        parameters: &[Parameter {
            name: "computer",
            description: "The IP address of the computer, if the user names one",
            kind: Kind::Computer,
            required: false,
        }],
    },
    Action {
        name: "open_settings",
        description: "Opens the settings of this computer",
        parameters: &[],
    },
    Action {
        name: "show_hardware",
        description: "Shows the devices of this computer and their drivers",
        parameters: &[],
    },
    Action {
        name: "make_tool",
        description: "Makes a small tool on the screen that the user can use and click, such as a \
                      checklist, a timer or a calculator. Not for texts",
        parameters: &[Parameter {
            name: "what",
            description: "What the tool is for",
            kind: Kind::Text,
            required: true,
        }],
    },
    Action {
        name: OPEN_VIEW,
        description: "Opens a view that is already there",
        parameters: &[Parameter {
            name: "name",
            description: "The name of the view",
            kind: Kind::Text,
            required: true,
        }],
    },
    Action {
        name: OPEN_PAGE,
        description: "Shows a page of EvolOS",
        parameters: &[Parameter {
            name: "page",
            description: "",
            kind: Kind::Page,
            required: true,
        }],
    },
    Action {
        name: DO,
        description: "Does one of these things on this computer",
        parameters: &[
            Parameter {
                name: "what",
                description: "",
                kind: Kind::Job,
                required: true,
            },
            PROPOSAL,
        ],
    },
    Action {
        name: CHOOSE,
        description: "Does one of these with something that has a name",
        parameters: &[
            Parameter {
                name: "what",
                description: "",
                kind: Kind::Pick,
                required: true,
            },
            Parameter {
                name: "name",
                description: "Its name, as the user wrote it",
                kind: Kind::Text,
                required: true,
            },
            PROPOSAL,
        ],
    },
    Action {
        name: CHANGE_SETTING,
        description: "Changes a setting of this computer",
        parameters: &[
            Parameter {
                name: "setting",
                description: "",
                kind: Kind::Setting,
                required: true,
            },
            Parameter {
                name: "value",
                description: "The new value",
                kind: Kind::Loose,
                required: true,
            },
        ],
    },
    Action {
        name: UNDO,
        description: "Takes the last change of a setting back",
        parameters: &[],
    },
    Action {
        name: "restart",
        description: "Restarts this computer",
        parameters: &[],
    },
    Action {
        name: "shut_down",
        description: "Shuts this computer down and turns it off",
        parameters: &[],
    },
];

impl Action {
    /// In JSON, as a model reads it. The keys are in the order it learned.
    fn describe(&self) -> String {
        self.describe_for(None)
    }

    /// Only with what belongs to this subject.
    fn describe_for(&self, subject: Option<Subject>) -> String {
        let proposal = subject.and_then(|subject| subject.proposal(self.name));
        let properties = self.parameters.iter().filter_map(|one| match one.kind {
            Kind::Proposal => Some(one.describe(subject, proposal?)),
            _ => Some(one.describe(subject, one.description)),
        });
        let properties: Vec<String> = properties.collect();
        let required = self.parameters.iter().filter(|one| one.required);
        let required: Vec<String> = required.map(|one| format!("\"{}\"", one.name)).collect();
        // Each question pays for it, and an empty list says nothing.
        let required = match required.is_empty() {
            true => String::new(),
            false => format!(r#", "required": [{}]"#, required.join(", ")),
        };
        format!(
            r#"{{"type": "function", "function": {{"name": "{}", "description": "{}", "parameters": {{"type": "object", "properties": {{{}}}{required}}}}}}}"#,
            self.name,
            self.description,
            properties.join(", "),
        )
    }
}

impl Parameter {
    fn describe(&self, subject: Option<Subject>, description: &str) -> String {
        let (kind, more) = match self.kind {
            Kind::Choice(choices) => {
                let values = choices.iter().map(|one| format!("\"{}\"", one.value));
                let values = values.collect::<Vec<_>>().join(", ");
                ("string", format!(", \"enum\": [{values}]"))
            }
            Kind::Steps => ("array", format!(", {STEPS}")),
            Kind::Setting => ("string", format!(", \"enum\": [{}]", setting::names())),
            Kind::Page => ("string", format!(", \"enum\": [{}]", page::names())),
            Kind::Job => ("string", format!(", \"enum\": [{}]", job::names(subject))),
            Kind::Pick => ("string", format!(", \"enum\": [{}]", pick::names(subject))),
            Kind::Subject => ("string", format!(", \"enum\": [{}]", more::names())),
            _ => ("string", String::new()),
        };
        let description = match self.kind {
            Kind::Setting => setting::descriptions(),
            Kind::Page => page::descriptions(),
            Kind::Job => job::descriptions(subject),
            Kind::Pick => pick::descriptions(subject),
            Kind::Subject => more::descriptions(),
            _ => description.into(),
        };
        format!(
            r#""{}": {{"type": "{kind}", "description": "{description}"{more}}}"#,
            self.name
        )
    }
}

/// Starts of sentences that ask for an answer and not for an action.
const QUESTIONS: &[&str] = &[
    "what",
    "whats",
    "who",
    "whose",
    "why",
    "which",
    "where",
    "how",
    "is",
    "are",
    "am",
    "was",
    "were",
    "does",
    "did",
    "do i",
    "do you",
    "do we",
    "do they",
    "tell",
    "can you tell",
    "could you tell",
    "can you explain",
    "could you explain",
    "explain",
    "describe",
    "write",
    "translate",
    "i want to know",
    "i wonder",
];

const FILLERS: &[&str] = &[
    "please", "ok", "okay", "now", "and", "then", "just", "so", "hey",
];

fn starts_with_one_of(words: &[String], starts: &[&str]) -> bool {
    starts.iter().any(|start| {
        let mut words = words.iter();
        start
            .split(' ')
            .all(|word| words.next().is_some_and(|next| next == word))
    })
}

/// The parts of a text with their words in small letters.
fn parts(text: &str, end: fn(char) -> bool) -> impl Iterator<Item = Vec<String>> {
    text.split(end)
        .flat_map(|part| part.split(". "))
        .map(words)
        .filter(|words| !words.is_empty())
}

fn words(text: &str) -> Vec<String> {
    text.replace(['\'', '’'], "")
        .split(|letter: char| !letter.is_alphanumeric() && letter != '.')
        .map(|word| word.trim_matches('.').to_lowercase())
        .filter(|word| !word.is_empty())
        .collect()
}

/// What somebody wants in few words: without those that every order can have, such as in "Open
/// the tasks, please".
fn ordered(text: &str) -> Vec<String> {
    const SMALL: [&str; 43] = [
        "please", "ok", "okay", "now", "hey", "open", "show", "go", "to", "the", "this", "my",
        "me", "all", "a", "page", "section", "settings", "bitte", "jetzt", "mal", "öffne",
        "öffnen", "zeig", "zeige", "zeigen", "geh", "zu", "zur", "zum", "mir", "mein", "meine",
        "meinen", "meinem", "der", "die", "das", "den", "dem", "alle", "ein", "eine",
    ];
    let mut words = words(&text.replace('-', " "));
    // "Wi-Fi" has one form in the phrases.
    while let Some(at) = words.windows(2).position(|two| two == ["wi", "fi"]) {
        words.splice(at..at + 2, ["wifi".into()]);
    }
    // "Settings" alone means something.
    if words.len() > 1 {
        words.retain(|word| !SMALL.contains(&word.as_str()));
    }
    words
}

fn says(words: &[String], phrases: &[&str]) -> bool {
    let is_said = |phrase: &&str| phrase.split(' ').eq(words.iter().map(String::as_str));
    !words.is_empty() && phrases.iter().any(is_said)
}

/// A longer word may have an ending, such as "deutsches".
fn has_one_of(words: &[String], names: &[&str]) -> bool {
    let is_one =
        |word: &String, one: &str| word == one || one.chars().count() > 4 && word.starts_with(one);
    let mut all = names.iter();
    all.any(|one| words.iter().any(|word| is_one(word, one)))
}

impl Choice {
    fn is_in(&self, words: &[String]) -> bool {
        has_one_of(words, self.words)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Us,
    German,
}

impl Layout {
    pub fn other(self) -> Self {
        match self {
            Layout::Us => Layout::German,
            Layout::German => Layout::Us,
        }
    }

    /// As in a call.
    pub fn value(self) -> &'static str {
        LAYOUTS[self as usize].value
    }

    /// The layout that the user wants, if a model chose this one. Without a
    /// name in the question, it is the one that is not in use. Who names only
    /// the one in use may want to get rid of it, so then the model decides.
    pub fn as_meant_in(self, question: &str, current: Self) -> Self {
        let words = words(question);
        let is_named = |layout: Self| LAYOUTS[layout as usize].is_in(&words);
        match (is_named(self), is_named(self.other())) {
            (true, _) => self,
            (false, true) if self == current => self.other(),
            (false, true) if self.other() == current => self,
            (false, true) => self.other(),
            (false, false) => current.other(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    SetKeyboard(Layout),
    /// Without one, the user chooses it from the list.
    SetTimeZone(Option<&'static Zone>),
    SetAddress(Addressing),
    CheckNetwork,
    /// In the whole network, or on this computer.
    FindModels(Option<RemoteComputer>),
    OpenSettings,
    ShowHardware,
    /// A view for what the user wrote.
    MakeTool,
    /// The one that [`argument_name`] finds in the answer.
    OpenView,
    /// Does the steps that [`view_steps`] finds in the answer.
    UseView,
    /// Builds the open view anew, see [`view_change`].
    ChangeView,
    /// Shows an automation that nobody has agreed to yet, see [`plan_wish`].
    MakeAutomation,
    /// The same in place of the selected one.
    ChangeAutomation,
    /// Asks whether the selected one shall go.
    RemoveAutomation,
    /// Changes the open view of the rooms, see [`rooms_wish`].
    ChangeRooms,
    ShowDevices,
    ReadDevice(DeviceFunction),
    SwitchDevice(DeviceFunction, bool),
    ShowCamera,
    OpenPage(PageId),
    Do(JobId),
    /// With what [`argument_name`] finds in the answer.
    Choose(PickId),
    Set(SettingId, Change),
    /// Takes the last change of a setting back.
    Undo,
    Restart,
    ShutDown,
}

/// When the user has to agree on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Consent {
    Never,
    /// If somebody else than the user asked.
    ForOthers,
    Always,
}

impl Call {
    /// The [`Action`] behind it.
    pub fn name(&self) -> &'static str {
        match self {
            Call::SetKeyboard(_) => "set_keyboard",
            Call::SetTimeZone(_) => "set_time_zone",
            Call::SetAddress(Addressing::Automatic) => "use_automatic_address",
            Call::SetAddress(_) => "set_address",
            Call::CheckNetwork => "check_network",
            Call::FindModels(_) => "find_models",
            Call::OpenSettings => "open_settings",
            Call::ShowHardware => "show_hardware",
            Call::MakeTool => "make_tool",
            Call::OpenView => OPEN_VIEW,
            Call::UseView => USE_VIEW,
            Call::ChangeView => CHANGE_VIEW,
            Call::MakeAutomation => MAKE_AUTOMATION,
            Call::ChangeAutomation => CHANGE_AUTOMATION,
            Call::RemoveAutomation => REMOVE_AUTOMATION,
            Call::ChangeRooms => CHANGE_ROOMS,
            Call::ShowDevices => "show_devices",
            Call::ReadDevice(_) => "read_device",
            Call::SwitchDevice(..) => "switch_device",
            Call::ShowCamera => SHOW_CAMERA,
            Call::OpenPage(_) => OPEN_PAGE,
            Call::Do(_) => DO,
            Call::Choose(_) => CHOOSE,
            Call::Set(..) => CHANGE_SETTING,
            Call::Undo => UNDO,
            Call::Restart => "restart",
            Call::ShutDown => "shut_down",
        }
    }

    pub fn consent(&self) -> Consent {
        match self {
            Call::SetTimeZone(None)
            | Call::CheckNetwork
            | Call::OpenSettings
            | Call::ShowHardware
            | Call::MakeTool
            | Call::OpenView
            | Call::OpenPage(_)
            // What happens in a view stays in it.
            | Call::UseView
            | Call::ChangeView
            // They change nothing. The person decides about them in the view.
            | Call::MakeAutomation
            | Call::ChangeAutomation
            | Call::RemoveAutomation
            | Call::ChangeRooms
            | Call::ShowDevices
            | Call::ReadDevice(_) => Consent::Never,
            Call::SetKeyboard(_)
            | Call::SetTimeZone(Some(_))
            | Call::SetAddress(Addressing::Automatic)
            | Call::FindModels(_)
            | Call::SwitchDevice(..)
            | Call::ShowCamera
            | Call::Set(..)
            | Call::Undo => Consent::ForOthers,
            Call::Do(id) => id.job().consent,
            Call::Choose(id) => id.pick().consent,
            Call::SetAddress(_) | Call::Restart | Call::ShutDown => Consent::Always,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Answer {
    Words,
    Call(Call),
    /// Tries to be a call, but names something that does not exist.
    Unusable,
}

/// How models mark a call that they learned to make.
pub const MARK: &str = "<tool_call>";
pub const END_MARK: &str = "</tool_call>";

/// How a call without a mark begins, without spaces.
const START: &str = "{\"name\":\"";

/// Reads the answer of a model. It has to begin with a call, so that an
/// example inside a text does nothing. After a marked call, nothing counts.
pub fn read(answer: &str) -> Answer {
    match written(answer) {
        None => Answer::Words,
        Some(written) => {
            let call = written.and_then(|written| written.call());
            call.map_or(Answer::Unusable, Answer::Call)
        }
    }
}

/// The name in an answer: of the view that a model wants to open, or of what it chose.
pub fn argument_name(answer: &str) -> Option<String> {
    let written = written(answer)??;
    written.argument("name").map(String::from)
}

/// What the dialog that opens should have in its field, if a model wrote it.
pub fn argument_proposal(answer: &str) -> Option<String> {
    let written = written(answer)??;
    written.argument(PROPOSAL.name).map(String::from)
}

/// None if the answer is for reading, and nothing in it if it is broken.
fn written(answer: &str) -> Option<Option<Written>> {
    let text = unwrapped(answer);
    match text.strip_prefix(MARK) {
        Some(marked) => match marked.split_once(END_MARK) {
            // Small models sometimes write only the name.
            Some((call, _)) => Some(Some(Written::read(call).unwrap_or_else(|| Written {
                name: call.trim().into(),
                arguments: BTreeMap::new(),
            }))),
            None => Some(Written::read(marked)),
        },
        None => names_action(text).then(|| Written::read(text)),
    }
}

/// Whether an action has this name.
pub fn is_action(name: &str) -> bool {
    all().any(|action| action.name == name)
}

/// Also the ones that a model learns only with a device, a camera, an open view or
/// automations.
fn all() -> impl Iterator<Item = &'static Action> {
    let more = DEVICE_ACTIONS.iter().chain(&CAMERA_ACTIONS);
    let more = more.chain(&VIEW_ACTIONS).chain(&AUTOMATION_ACTIONS);
    let more = more.chain(&ROOMS_ACTIONS);
    ACTIONS.iter().chain(more).chain([&MORE_FUNCTIONS])
}

/// JSON that somebody wanted to read does not name an action.
fn names_action(text: &str) -> bool {
    let start = compact(text);
    let name = start
        .strip_prefix(START)
        .and_then(|rest| rest.split_once('"'));
    name.is_some_and(|(name, _)| all().any(|action| action.name == name))
}

/// Whether an answer that is still being written looks like a call so far.
pub fn may_be_call(start: &str) -> bool {
    let mut names = all().map(|action| action.name);
    !unwrapped(start).is_empty()
        && (fits(MARK, unwrapped(start)) || names.any(|name| fits_name(start, name)))
}

/// Whether one of them is the start of the other.
fn fits(whole: &str, text: &str) -> bool {
    whole.starts_with(text) || text.starts_with(whole)
}

fn fits_name(start: &str, name: &str) -> bool {
    fits(&format!("{START}{name}\""), &compact(start))
}

/// The same for a call of only this action.
fn may_begin_with(start: &str, name: &str) -> bool {
    let text = unwrapped(start);
    let call = text.strip_prefix(MARK).unwrap_or(text);
    !text.is_empty() && (MARK.starts_with(text) || fits_name(call, name))
}

/// The start of a text without spaces, long enough for every name.
fn compact(text: &str) -> String {
    let letters = unwrapped(text)
        .chars()
        .filter(|letter| !letter.is_whitespace());
    letters.take(64).collect()
}

/// Models like to put a call into a block of code.
fn unwrapped(text: &str) -> &str {
    let text = text.trim_matches(|letter: char| letter == '`' || letter.is_whitespace());
    text.strip_prefix("json").unwrap_or(text).trim_start()
}

#[derive(Deserialize)]
struct Written {
    name: String,
    #[serde(default, alias = "parameters", deserialize_with = "arguments")]
    arguments: Arguments,
}

type Arguments = BTreeMap<String, Value>;

/// Many models learned to write the arguments as a text with JSON in it.
fn arguments<'de, D: Deserializer<'de>>(source: D) -> Result<Arguments, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Either {
        Object(Arguments),
        Text(String),
    }
    match Either::deserialize(source)? {
        Either::Object(arguments) => Ok(arguments),
        Either::Text(text) => serde_json::from_str(&text).map_err(D::Error::custom),
    }
}

impl Written {
    fn read(text: &str) -> Option<Written> {
        serde_json::from_str(text).ok()
    }

    fn call(&self) -> Option<Call> {
        let action = all().find(|action| action.name == self.name)?;
        let is_known = |(name, value): (&String, &Value)| {
            let parameter = action.parameters.iter().find(|one| one.name == name);
            parameter.is_some_and(|one| {
                let is_free = matches!(one.kind, Kind::Steps | Kind::Loose | Kind::Proposal);
                is_free || value.is_string() || value.is_null()
            })
        };
        if !self.arguments.iter().all(is_known) {
            return None;
        }
        match action.name {
            "set_keyboard" => match self.argument("layout")?.to_lowercase().as_str() {
                "us" => Some(Call::SetKeyboard(Layout::Us)),
                "german" => Some(Call::SetKeyboard(Layout::German)),
                _ => None,
            },
            "set_time_zone" => Some(Call::SetTimeZone(self.argument("city").and_then(named))),
            "set_address" => self.address().map(Call::SetAddress),
            "use_automatic_address" => Some(Call::SetAddress(Addressing::Automatic)),
            "check_network" => Some(Call::CheckNetwork),
            // Without an address, it can be anywhere in the network.
            "find_models" => {
                let computer = self.argument("computer");
                Some(Call::FindModels(
                    computer.and_then(|text| text.parse().ok()),
                ))
            }
            "open_settings" => Some(Call::OpenSettings),
            "show_hardware" => Some(Call::ShowHardware),
            "make_tool" => Some(Call::MakeTool),
            OPEN_VIEW => self.argument("name").map(|_| Call::OpenView),
            USE_VIEW => self.steps().map(|_| Call::UseView),
            CHANGE_VIEW => self.argument("how").map(|_| Call::ChangeView),
            // What is missing in them can be asked for, see `plan_wish`.
            MAKE_AUTOMATION => Some(Call::MakeAutomation),
            CHANGE_AUTOMATION => Some(Call::ChangeAutomation),
            REMOVE_AUTOMATION => Some(Call::RemoveAutomation),
            CHANGE_ROOMS => Some(Call::ChangeRooms),
            "show_devices" => Some(Call::ShowDevices),
            "read_device" => self.function().map(Call::ReadDevice),
            "switch_device" => match self.argument("state")?.to_lowercase().as_str() {
                "on" => Some(Call::SwitchDevice(self.function()?, true)),
                "off" => Some(Call::SwitchDevice(self.function()?, false)),
                _ => None,
            },
            SHOW_CAMERA => Some(Call::ShowCamera),
            OPEN_PAGE => page::called(self.argument("page")?).map(Call::OpenPage),
            DO => job::called(self.argument("what")?).map(Call::Do),
            CHOOSE => {
                self.argument("name")?;
                pick::called(self.argument("what")?).map(Call::Choose)
            }
            CHANGE_SETTING => {
                let (id, change) =
                    setting::called(self.argument("setting")?, self.arguments.get("value"))?;
                Some(Call::Set(id, change))
            }
            UNDO => Some(Call::Undo),
            "restart" => Some(Call::Restart),
            "shut_down" => Some(Call::ShutDown),
            _ => None,
        }
    }

    fn argument(&self, name: &str) -> Option<&str> {
        let argument = self.arguments.get(name)?.as_str()?;
        (!argument.is_empty()).then_some(argument)
    }

    fn steps(&self) -> Option<Vec<Step>> {
        view::read_steps(self.arguments.get("steps")?)
    }

    fn function(&self) -> Option<DeviceFunction> {
        let name = FunctionName::new(self.argument("function")?)?;
        Some(DeviceFunction { device: None, name })
    }

    fn address(&self) -> Option<Addressing> {
        let text = self.argument("address")?;
        let (ip, prefix) = match text.split_once('/') {
            Some((ip, prefix)) => (ip, prefix.parse().ok()?),
            None => (text, USUAL_PREFIX),
        };
        let optional = |name: &str| match self.argument(name) {
            None => Some(None),
            Some(text) => text.parse::<Ipv4Addr>().ok().map(Some),
        };
        let router = optional("router")?;
        let addressing = Addressing::Fixed {
            address: Address {
                ip: ip.parse().ok()?,
                prefix,
            },
            router,
            names: optional("dns")?.or(router),
        };
        addressing.is_usable().then_some(addressing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed(router: Option<[u8; 4]>, names: Option<[u8; 4]>) -> Answer {
        Answer::Call(Call::SetAddress(Addressing::Fixed {
            address: Address {
                ip: [192, 168, 1, 50].into(),
                prefix: 24,
            },
            router: router.map(Into::into),
            names: names.map(Into::into),
        }))
    }

    #[test]
    fn every_action_can_be_called() {
        let router = Some([192, 168, 1, 1]);
        let calls = [
            (
                r#"{"layout": "German"}"#,
                Answer::Call(Call::SetKeyboard(Layout::German)),
            ),
            (
                r#"{"city": "Berlin"}"#,
                Answer::Call(Call::SetTimeZone(named("Europe/Berlin"))),
            ),
            (
                r#"{"address": "192.168.1.50", "router": "192.168.1.1"}"#,
                fixed(router, router),
            ),
            ("{}", Answer::Call(Call::SetAddress(Addressing::Automatic))),
            ("{}", Answer::Call(Call::CheckNetwork)),
            (
                r#"{"computer": "192.168.1.30"}"#,
                Answer::Call(Call::FindModels(Some("192.168.1.30".parse().unwrap()))),
            ),
            ("{}", Answer::Call(Call::OpenSettings)),
            ("{}", Answer::Call(Call::ShowHardware)),
            (r#"{"what": "Pizza"}"#, Answer::Call(Call::MakeTool)),
            (r#"{"name": "Amazon"}"#, Answer::Call(Call::OpenView)),
            (
                r#"{"page": "tasks"}"#,
                Answer::Call(Call::OpenPage(PageId::Tasks)),
            ),
            (
                r#"{"what": "next_song"}"#,
                Answer::Call(Call::Do(JobId::NextSong)),
            ),
            (
                r#"{"what": "play_song", "name": "Blue in Green"}"#,
                Answer::Call(Call::Choose(PickId::PlaySong)),
            ),
            (
                r#"{"setting": "volume", "value": "louder"}"#,
                Answer::Call(Call::Set(SettingId::Volume, Change::More)),
            ),
            ("{}", Answer::Call(Call::Undo)),
            ("{}", Answer::Call(Call::Restart)),
            ("{}", Answer::Call(Call::ShutDown)),
        ];
        assert_eq!(calls.len(), ACTIONS.len());
        for ((arguments, expected), action) in calls.into_iter().zip(&ACTIONS) {
            let name = action.name;
            let text = format!(r#"{{"name": "{name}", "arguments": {arguments}}}"#);
            assert_eq!(read(&text), expected, "{text}");
            assert!(matches!(expected, Answer::Call(call) if call.name() == name));
        }
    }

    #[test]
    fn a_view_needs_a_name() {
        let call = r#"{"name": "open_view", "arguments": {"name": "Amazon prices"}}"#;
        for answer in [call.into(), format!("{MARK}{call}{END_MARK}")] {
            assert_eq!(argument_name(&answer).as_deref(), Some("Amazon prices"));
        }
        for arguments in ["{}", r#"{"name": ""}"#, r#"{"name": null}"#] {
            let answer = format!(r#"{{"name": "open_view", "arguments": {arguments}}}"#);
            assert_eq!(read(&answer), Answer::Unusable, "{answer}");
            assert_eq!(argument_name(&answer), None);
        }
        assert_eq!(argument_name("Amazon is a shop"), None);
    }

    #[test]
    fn a_model_says_what_a_dialog_should_have() {
        for arguments in [
            r#"{"what": "rename_device", "name": "lamp", "value": "Terrace"}"#,
            r#"{"what": "rename_device", "name": "lamp"}"#,
            // Nobody reads a list, but the dialog still opens.
            r#"{"what": "rename_device", "name": "lamp", "value": ["Terrace"]}"#,
        ] {
            let answer = format!(r#"{{"name": "{CHOOSE}", "arguments": {arguments}}}"#);
            assert_eq!(
                read(&answer),
                Answer::Call(Call::Choose(PickId::RenameDevice))
            );
            let is_text = arguments.contains(r#""Terrace"}"#);
            let wanted = is_text.then_some("Terrace");
            assert_eq!(argument_proposal(&answer).as_deref(), wanted);
        }
        // Once, where it is good for something.
        let count = |text: &str| text.matches(r#""value": {"type""#).count();
        for (subject, function) in [
            (Subject::Devices, CHOOSE),
            (Subject::DeviceParts, CHOOSE),
            (Subject::DeviceGroups, DO),
        ] {
            let text = subject.functions();
            assert!(text.contains(subject.proposal(function).unwrap()));
            assert_eq!(count(&text), 1, "{subject:?}");
        }
        assert_eq!(count(&Subject::Music.functions()), 0);
    }

    #[test]
    fn every_action_is_described_in_json() {
        let read = |action: &Action| {
            let text: serde_json::Value = serde_json::from_str(&action.describe()).unwrap();
            assert_eq!(text["type"], "function");
            text["function"].clone()
        };
        for action in &ACTIONS {
            let text = read(action);
            assert_eq!(text["name"], action.name);
            assert_eq!(text["description"], action.description);
            let schema = &text["parameters"];
            assert_eq!(schema["type"], "object");
            let properties = schema["properties"].as_object().unwrap();
            // Only the subjects that have something to fill in say it.
            let parameters = action.parameters.iter();
            let parameters = parameters.filter(|one| one.kind != Kind::Proposal);
            assert_eq!(properties.len(), parameters.clone().count());
            let required = schema["required"].as_array().cloned().unwrap_or_default();
            for parameter in parameters {
                let property = &properties[parameter.name];
                assert_eq!(property["type"], "string");
                let is_list = matches!(
                    parameter.kind,
                    Kind::Setting | Kind::Page | Kind::Job | Kind::Pick
                );
                if !is_list {
                    assert_eq!(property["description"], parameter.description);
                }
                let is_required = required.contains(&parameter.name.into());
                assert_eq!(is_required, parameter.required);
            }
        }
        let layout = &read(&ACTIONS[0])["parameters"]["properties"]["layout"];
        assert_eq!(layout["enum"], serde_json::json!(["us", "german"]));
        let change = ACTIONS.iter().find(|one| one.name == CHANGE_SETTING);
        let setting = &read(change.unwrap())["parameters"]["properties"]["setting"];
        for (place, one) in SETTINGS.iter().enumerate() {
            assert_eq!(setting["enum"][place], one.name);
            let description = setting["description"].as_str().unwrap();
            assert!(description.contains(one.description));
        }
    }

    #[test]
    fn values_are_read_with_care() {
        let router = Some([192, 168, 1, 1]);
        for (arguments, expected) in [
            (r#"{"address": "192.168.1.50/24"}"#, fixed(None, None)),
            (
                r#"{"address": "192.168.1.50", "router": "192.168.1.1", "dns": ""}"#,
                fixed(router, router),
            ),
            (
                r#"{"address": "192.168.1.50", "router": "192.168.1.1", "dns": "9.9.9.9"}"#,
                fixed(router, Some([9, 9, 9, 9])),
            ),
            (
                r#"{"address": "192.168.1.50", "router": null}"#,
                fixed(None, None),
            ),
            (r#"{"address": "192.168.1.500"}"#, Answer::Unusable),
            (r#"{"address": "192.168.1.255"}"#, Answer::Unusable),
            (r#"{"address": "192.168.1.50/x"}"#, Answer::Unusable),
            (
                r#"{"address": "192.168.1.50", "router": "10.0.0.1"}"#,
                Answer::Unusable,
            ),
            (r#"{"router": "192.168.1.1"}"#, Answer::Unusable),
            (
                r#"{"address": "192.168.1.50", "force": "yes"}"#,
                Answer::Unusable,
            ),
        ] {
            let text = format!(r#"{{"name": "set_address", "arguments": {arguments}}}"#);
            assert_eq!(read(&text), expected, "{text}");
        }
    }

    #[test]
    fn models_are_searched_everywhere_or_on_one_computer() {
        let read = |arguments: &str| {
            read(&format!(
                r#"{{"name": "find_models", "arguments": {arguments}}}"#
            ))
        };
        let everywhere = Answer::Call(Call::FindModels(None));
        for arguments in ["{}", r#"{"computer": null}"#] {
            assert_eq!(read(arguments), everywhere);
        }
        for computer in ["", "my server", "ollama.com", "192.168.1"] {
            let arguments = format!(r#"{{"computer": "{computer}"}}"#);
            assert_eq!(read(&arguments), everywhere, "{computer}");
        }
    }

    #[test]
    fn an_unknown_city_opens_the_list_of_zones() {
        for city in [r#""Atlantis""#, "null", r#""""#] {
            let text = format!(r#"{{"name": "set_time_zone", "arguments": {{"city": {city}}}}}"#);
            assert_eq!(read(&text), Answer::Call(Call::SetTimeZone(None)), "{city}");
        }
    }

    #[test]
    fn only_a_call_at_the_start_counts() {
        let call = r#"{"name": "restart", "arguments": {}}"#;
        let marked = format!("<tool_call>\n{call}\n</tool_call>");
        for text in [
            call.to_string(),
            format!("```json\n{call}\n```"),
            format!("`{call}`"),
            format!("\n{call}\n"),
            r#"{"name": "restart"}"#.into(),
            r#"{"name": "restart", "parameters": {}}"#.into(),
            marked.clone(),
            format!("<tool_call>{call}"),
            format!("{marked}\n{}", marked.replace("restart", "shut_down")),
            format!("{marked}\nI restart it now."),
            "<tool_call>\nrestart\n</tool_call>".into(),
        ] {
            assert_eq!(read(&text), Answer::Call(Call::Restart), "{text}");
        }
        for text in [
            "",
            "You can restart it.",
            &format!("For example: {call}"),
            &format!("For example: {marked}"),
            "json is a format",
            "{",
            "{}",
            r#"{"name": "Kim", "age": 40}"#,
            r#"{"name": "erase_disk", "arguments": {}}"#,
            &"{\"x\":".repeat(100_000),
        ] {
            assert_eq!(read(text), Answer::Words);
        }
        for text in [
            "<tool_call>",
            "<tool_call>restart",
            "<tool_call>set_keyboard</tool_call>",
            "<tool_call>erase_disk</tool_call>",
            r#"<tool_call>{"name": "erase_disk", "arguments": {}}"#,
            &format!("{call} and {call}"),
            r#"{"name": "set_keyboard", "arguments": {"layout": "klingon"}}"#,
            r#"{"name": "set_keyboard", "arguments": {}}"#,
            r#"{"name": "set_keyboard", "arguments": "german"}"#,
            r#"{"name": "set_keyboard", "arguments": {"layout": 1}}"#,
            r#"{"name": "restart", "arguments": {"when": "now"}}"#,
            &format!("<tool_call>{}", "{\"x\":".repeat(100_000)),
        ] {
            assert_eq!(read(text), Answer::Unusable);
        }
    }

    #[test]
    fn a_call_is_recognized_while_it_is_written() {
        for text in [
            "{",
            "```json\n{\"na",
            " {",
            "<tool",
            "<tool_call>\n{",
            r#"{"name": "set"#,
            r#"{"name": "restart", "arg"#,
        ] {
            assert!(may_be_call(text), "{text}");
        }
        for text in [
            "",
            "`",
            "Yes",
            "json",
            "<b>",
            r#"{"age"#,
            r#"{"name": "Kim"#,
        ] {
            assert!(!may_be_call(text), "{text}");
        }
    }

    #[test]
    fn the_question_decides_about_the_layout() {
        for current in [Layout::Us, Layout::German] {
            for chosen in [Layout::Us, Layout::German] {
                let meant = |question| chosen.as_meant_in(question, current);
                let named = |layout| if layout == current { chosen } else { layout };
                for text in ["I need UMLAUTS!", "Deutsches Layout", "I can't type ä"] {
                    assert_eq!(meant(text), named(Layout::German), "{text}");
                }
                for text in ["the U.S. layout", "Eine englische Tastatur", "Set it to US"] {
                    assert_eq!(meant(text), named(Layout::Us), "{text}");
                }
                for text in ["Keyboard umschalten", "Change the keyboard"] {
                    assert_eq!(meant(text), current.other(), "{text}");
                }
                assert_eq!(meant("Not US but German"), chosen);
            }
        }
        let text = r#"{"name": "set_keyboard", "arguments": "{ \"layout\": \"german\"}"}"#;
        assert_eq!(read(text), Answer::Call(Call::SetKeyboard(Layout::German)));
        let text = r#"<tool_call>{"name": "restart", "arguments": "{}"}</tool_call>"#;
        assert_eq!(read(text), Answer::Call(Call::Restart));
        for layout in [Layout::Us, Layout::German] {
            let value = layout.value();
            let text =
                format!(r#"{{"name": "set_keyboard", "arguments": {{"layout": "{value}"}}}}"#);
            assert_eq!(read(&text), Answer::Call(Call::SetKeyboard(layout)));
        }
    }

    #[test]
    fn dangerous_calls_need_consent() {
        assert_eq!(Call::Restart.consent(), Consent::Always);
        assert_eq!(Call::ShutDown.consent(), Consent::Always);
        let automatic = Call::SetAddress(Addressing::Automatic);
        assert_eq!(automatic.consent(), Consent::ForOthers);
        assert_eq!(Call::FindModels(None).consent(), Consent::ForOthers);
        let zone = Call::SetTimeZone(named("UTC"));
        assert_eq!(zone.consent(), Consent::ForOthers);
        let layout = Call::SetKeyboard(Layout::German);
        assert_eq!(layout.consent(), Consent::ForOthers);
        assert_eq!(Call::CheckNetwork.consent(), Consent::Never);
    }
}
