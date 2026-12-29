//! What each section shows.

use alloc::{format, string::String, vec::Vec};
use core::mem::take;
use evolos_actions::{Call, Layout};
use evolos_elements::{
    content::Tone,
    field::Field as Words,
    flow::{At, Flow},
    icon::Icon,
    list::Entry,
    scene::{Button, Look, Scene as AnyScene},
    select::Choice,
};
use evolos_protocol::{
    Addressing, KeysState, ModelList, ModelOffer, ModelState, NetworkStage, RemoteModel, Server,
    TimeSource,
};

use crate::{
    Action, Consent, Field, Known, OwnModel, Part, Section, Setup,
    hardware::{self, MISSING, OwnDriver, THIS_PC},
    install, keys, library, memory,
    models::{self, Standing},
    network::{self, Mood},
    other_keys, size,
    state::{FEW_ZONES, Question, zone_action},
    view::layout_name,
    wifi,
};

type Scene<'a> = AnyScene<'a, Action>;

fn outlined(action: Option<Action>, label: &str) -> Button<'_, Action> {
    Button::new(action, label, Look::Outlined)
}

const USE: &str = "Use this model";
const REMOVE: &str = "Remove this model";

/// How an entry with a key has to look.
const ENTRY: [(&str, &str); 3] = [
    (
        "User name",
        "The models, such as mistral-5-nano, mistral-5-flash. A Foundry project names its own",
    ),
    ("Password", "Your key"),
    (
        "URL",
        "https://api.mistral.ai, or the address of your Foundry project",
    ),
];

fn load(offer: &ModelOffer) -> String {
    format!("Load {}", size(offer.bytes))
}

impl Setup {
    /// Returns the height.
    pub(crate) fn draw_section(&mut self, scene: &mut Scene, at: At, known: &Known) -> i32 {
        let mut flow = Flow::new(at);
        match self.section {
            Section::Keyboard => self.draw_keyboard(scene, &mut flow, known),
            Section::Zone => self.draw_zone(scene, &mut flow),
            Section::Model => {
                self.draw_own_models(scene, &mut flow, known);
                self.draw_chosen_models(scene, &mut flow);
                self.draw_cloud(scene, &mut flow);
                self.draw_other_models(scene, &mut flow);
            }
            Section::Network => {
                self.draw_network(scene, &mut flow);
                self.draw_wifi(scene, &mut flow);
                self.draw_address(scene, &mut flow);
            }
            Section::Hardware => self.draw_hardware(scene, &mut flow),
            Section::Sharing => self.draw_sharing(scene, &mut flow),
            Section::Place => self.draw_place(scene, &mut flow),
            Section::Updates => self.draw_updates(scene, &mut flow),
            Section::Power => draw_power(scene, &mut flow),
        }
        flow.height()
    }

    fn draw_keyboard(&mut self, scene: &mut Scene, flow: &mut Flow, known: &Known) {
        if !known.has_keyboard {
            let text = "Plug in a USB keyboard. Until then, everything here works with the mouse.";
            flow.add(|at| scene.alert(at, Tone::Warning, "No keyboard found", text));
        }
        const LAYOUTS: [Layout; 2] = [Layout::Us, Layout::German];
        let choices = LAYOUTS.map(|layout| {
            let action = Action::Run(Call::SetKeyboard(layout));
            Choice::new(layout_name(layout), Some(action))
        });
        let selected = LAYOUTS.iter().position(|&layout| layout == self.layout);
        flow.add(|at| scene.segments(at, "Layout", &choices, selected));
        let text = "Look at the top row of letters: it begins with QWERTY on a US keyboard and \
                    with QWERTZ on a German one.";
        flow.near(|at| scene.note(at, text));
        let words = Words {
            label: "Try it",
            placeholder: "Write anything",
            error: "",
        };
        flow.add(|at| {
            let action = Some(Action::Write(Field::Try));
            scene.field(at, &words, &mut self.trial, action)
        });
    }

    fn draw_zone(&mut self, scene: &mut Scene, flow: &mut Flow) {
        let zone = self.clock.zone;
        if let Some(local) = self.clock.local() {
            flow.add(|at| scene.heading(at, 1, &local.time(false)));
            let text = format!("{} in {}", local.date(), zone.city());
            flow.near(|at| scene.body(at, &text));
        } else {
            let text = "The clock appears as soon as this PC or the network tells the time.";
            flow.add(|at| scene.alert(at, Tone::Info, "The time is not known yet", text));
            flow.add(|at| scene.body(at, &zone.label()));
        }

        let words = Words {
            label: "Your city or country",
            placeholder: "",
            error: "",
        };
        flow.add(|at| {
            let action = Some(Action::Write(Field::Zone));
            scene.field(at, &words, &mut self.zone_search, action)
        });
        let found = self.found_zones();
        let shown = if self.shows_all_zones {
            found.len()
        } else {
            found.len().min(FEW_ZONES)
        };
        let rows: Vec<(String, String)> = found[..shown]
            .iter()
            .map(|zone| {
                let local = self.clock.local_in(zone);
                (
                    zone.label(),
                    local.map_or(String::new(), |local| local.time(false)),
                )
            })
            .collect();
        let entries: Vec<Entry<Action>> = found
            .iter()
            .zip(&rows)
            .map(|(found, (label, time))| Entry {
                title: label,
                detail: found.places,
                trailing: time,
                is_selected: found.name == zone.name,
                action: Some(zone_action(found)),
                ..Entry::default()
            })
            .collect();
        flow.near(|at| scene.list(at, &entries));
        if found.is_empty() && !self.zone_search.is_blank() {
            let text = "No zone has this name. Try a larger city nearby.";
            flow.near(|at| scene.note(at, text));
        } else if found.len() > shown {
            let text = format!(
                "{} more. Write more letters to find yours.",
                found.len() - shown
            );
            flow.near(|at| scene.note(at, &text));
        }
        if !self.shows_all_zones {
            let all = outlined(Some(Action::AllZones), "Show all time zones");
            flow.add(|at| scene.buttons(at, &[all]));
        }

        let text = match self.clock.source() {
            None => return,
            Some(TimeSource::Network) => "The time comes from the network.",
            Some(TimeSource::Computer) => {
                "The time comes from the clock of this PC, which may be wrong. With an internet \
                 connection, EvolOS takes the time from there."
            }
        };
        flow.apart(|at| scene.note(at, text));
        let check = self.clock.can_check().then_some(Action::CheckTime);
        flow.add(|at| scene.buttons(at, &[outlined(check, "Check the time")]));
    }

    fn draw_sharing(&self, scene: &mut Scene, flow: &mut Flow) {
        let text = "When EvolOS builds something new for you, it helps everybody. So EvolOS \
                    shares it, unless you choose something else here. People check it first.";
        flow.add(|at| scene.body(at, text));
        let text = "Only the part itself and your name at GitHub are sent, never your chat. \
                    EvolOS still asks if you are not signed in there, and if an address or a \
                    phone number may be in it. You share it under the license of EvolOS, GPL 3 \
                    or later.";
        flow.near(|at| scene.note(at, text));
        for part in Part::ALL {
            let choices = Consent::ALL
                .map(|consent| Choice::new(consent.name(), Some(Action::Share(part, consent))));
            let chosen = self.consents.of(part);
            let selected = Consent::ALL.iter().position(|&consent| consent == chosen);
            flow.add(|at| scene.segments(at, part.name(), &choices, selected));
        }
    }

    fn draw_own_models(&mut self, scene: &mut Scene, flow: &mut Flow, known: &Known) {
        let text = match (&self.models.writer, known.model) {
            (Some(model), _) => format!("{} answers you.", models::described(model)),
            (None, OwnModel::Runs(name)) => format!(
                "{name} answers you. It runs on this PC, also without a network. You need \
                 nothing else."
            ),
            (None, OwnModel::Starting) => "The language model is starting. It runs on this PC, \
                                           also without a network. You need not wait for it."
                .into(),
            (None, OwnModel::Missing) => {
                "No language model runs. EvolOS works without one, but nobody \
                             answers what you write."
                    .into()
            }
        };
        flow.add(|at| scene.body(at, &text));
        self.draw_other_keys(scene, flow);

        let offers = self.library.offers();
        for offer in offers {
            let is_waiting = matches!(offer.state, ModelState::Waiting { .. });
            let (label, part) = match offer.state {
                ModelState::Loading { done } | ModelState::Waiting { done } => {
                    let done = done.min(offer.bytes);
                    let part = done as f64 / offer.bytes.max(1) as f64;
                    let label = format!(
                        "{} {}, {} of {}",
                        if is_waiting { "Paused" } else { "Loading" },
                        offer.name,
                        size(done),
                        size(offer.bytes)
                    );
                    (label, part)
                }
                ModelState::Checking => (format!("Checking {}", offer.name), 1.0),
                _ => continue,
            };
            flow.add(|at| scene.progress(at, &label, part));
            if is_waiting {
                let text = "Waiting for the network. Loading goes on by itself.";
                flow.near(|at| scene.note(at, text));
            }
            let stop = outlined(Some(Action::StopLoading), "Stop loading");
            flow.near(|at| scene.buttons(at, &[stop]));
        }
        if let Some(next) = self.library.next() {
            let title = format!("{} is starting", next.name);
            let text = "It answers you in a moment.";
            flow.add(|at| scene.alert(at, Tone::Info, &title, text));
        } else if let Some((offer, label)) = self.recommendation() {
            let title = format!("Recommended for this PC: {}", offer.name);
            let has = memory(self.computer.memory_mib);
            let is_possible = offer.state != ModelState::Offered || self.is_online();
            let how = if is_possible {
                ""
            } else {
                " Connect this PC to the internet to load it."
            };
            let text = format!(
                "It needs {} of memory, and this PC has {has}. Larger models answer better, but \
                 slower.{how}",
                memory(offer.memory_mib)
            );
            flow.add(|at| scene.alert(at, Tone::Info, &title, &text));
            if is_possible {
                let button = outlined(Some(Action::Recommended), &label);
                flow.near(|at| scene.buttons(at, &[button]));
            }
        }
        if offers.is_empty() {
            return;
        }

        flow.apart(|at| scene.heading(at, 3, "Models for this PC"));
        flow.near(|at| {
            let mut rows = Flow::new(at);
            for (place, offer) in offers.iter().enumerate() {
                if place > 0 {
                    rows.near(|at| scene.divider(at));
                }
                rows.near(|at| self.draw_offer(scene, at, place, offer));
            }
            rows.height()
        });
    }

    /// The model and the next step to it. Only the memory of this PC decides.
    fn recommendation(&self) -> Option<(&ModelOffer, String)> {
        let offer = self.library.recommended(self.computer.memory_mib)?;
        match offer.state {
            _ if self.library.is_loading() => None,
            ModelState::Offered if self.library.has_room(offer) => Some((offer, load(offer))),
            ModelState::OnStick => Some((offer, USE.into())),
            _ => None,
        }
    }

    fn draw_offer(&self, scene: &mut Scene, at: At, place: usize, offer: &ModelOffer) -> i32 {
        let fits = self.has_memory(offer) || offer.state == ModelState::Running;
        let needs = memory(offer.memory_mib);
        let has = memory(self.computer.memory_mib);
        let too_large = format!("Needs {needs} of memory, this PC has {has}");
        let badge = match offer.state {
            ModelState::Offered => None,
            ModelState::Loading { .. } => Some((Tone::Info, "Loading")),
            ModelState::Checking => Some((Tone::Info, "Checking")),
            ModelState::OnStick => Some((Tone::Plain, "Loaded")),
            ModelState::Next => Some((Tone::Info, "Starting")),
            ModelState::Running => Some((Tone::Success, "Running")),
            ModelState::Failed(_) => Some((Tone::Danger, "Failed")),
            ModelState::Outdated { .. } => Some((Tone::Warning, "Outdated")),
            ModelState::Waiting { .. } => Some((Tone::Warning, "Waiting")),
        };
        let size = size(offer.bytes);
        let is_open = self.shown.as_ref() == Some(&offer.id);
        let entry = Entry {
            title: &offer.name,
            detail: match (is_open, fits) {
                (true, _) => "",
                (_, true) => &offer.about,
                (_, false) => &too_large,
            },
            trailing: &size,
            badge,
            action: Some(Action::Show(place)),
            ..Entry::default()
        };
        let mut flow = Flow::new(at);
        flow.add(|at| scene.list(at, &[entry]));
        if !is_open {
            return flow.height();
        }

        const INDENT: i32 = 14;
        let inner = |at: At| At::new(at.x + INDENT, at.y, at.width - 2 * INDENT);
        if let ModelState::Failed(problem) = offer.state {
            let (title, text) = library::explain(problem, offer);
            flow.near(|at| scene.alert(inner(at), Tone::Danger, title, &text));
        }
        if let ModelState::Outdated { .. } = offer.state {
            let title = "There is a newer file of this model";
            let text = "The old one still works. Loading the new one replaces it.";
            flow.near(|at| scene.alert(inner(at), Tone::Info, title, text));
        }
        let facts = [
            ("Memory", needs.as_str()),
            ("License", offer.license.as_str()),
            ("Source", offer.source.as_str()),
        ];
        flow.near(|at| scene.body(inner(at), &offer.about));
        flow.near(|at| scene.facts(inner(at), &facts));

        let label = load(offer);
        let mut buttons = Vec::new();
        let mut why_not = None;
        match offer.state {
            state if library::is_unusable(state) => {
                buttons.push(outlined(Some(Action::Remove(place)), REMOVE));
            }
            ModelState::Offered | ModelState::Failed(_) => {
                why_not = self.why_not(offer);
                let action = self.can_load(offer).then_some(Action::Load(place));
                buttons.push(outlined(action, &label));
            }
            ModelState::OnStick | ModelState::Outdated { .. } => {
                if let ModelState::Outdated { .. } = offer.state {
                    why_not = self.why_not(offer);
                    let action = self.can_load(offer).then_some(Action::Load(place));
                    buttons.push(outlined(action, &label));
                } else if !fits {
                    why_not = Some(format!("{too_large}."));
                }
                let next = fits.then_some(Action::Next(place));
                buttons.push(outlined(next, USE));
                if !offer.is_included {
                    buttons.push(outlined(Some(Action::Remove(place)), REMOVE));
                }
            }
            _ => {}
        }
        if let Some(text) = why_not {
            flow.add(|at| scene.note(inner(at), &text));
        }
        flow.add(|at| scene.buttons(inner(at), &buttons));
        flow.near(|_| 1);
        flow.height()
    }

    /// Why a model cannot be loaded now.
    fn why_not(&self, offer: &ModelOffer) -> Option<String> {
        if !self.has_memory(offer) {
            let (needs, has) = (memory(offer.memory_mib), memory(self.computer.memory_mib));
            return Some(format!("It needs {needs} of memory. This PC has {has}."));
        }
        if self.library.is_loading() {
            return Some("Another model is loading. This one can follow.".into());
        }
        if !self.library.has_room(offer) {
            let room = self.library.room().map_or(String::new(), size);
            let needs = size(offer.bytes);
            return Some(format!(
                "It needs {needs} of room, but only {room} are free."
            ));
        }
        let text = "Connect this PC to the internet to load it.";
        (!self.is_online()).then(|| text.into())
    }

    /// All models that do not run on this PC and may answer.
    fn draw_chosen_models(&self, scene: &mut Scene, flow: &mut Flow) {
        let chosen = self.models.chosen();
        if chosen.is_empty() {
            return;
        }
        flow.apart(|at| scene.heading(at, 3, "Who answers"));
        let text = "The first one answers. If it is out of reach, the next one takes over, and \
                    this PC at the end.";
        flow.near(|at| scene.note(at, text));
        let places = chosen
            .iter()
            .map(|(_, model, _)| models::place(model.server));
        let places: Vec<String> = places.collect();
        let entries: Vec<Entry<Action>> = chosen
            .iter()
            .zip(&places)
            .map(|(&(index, model, standing), place)| Entry {
                title: &model.name,
                detail: place,
                badge: match standing {
                    Standing::Answers => Some((Tone::Success, "Answers now")),
                    Standing::OutOfReach => Some((Tone::Warning, "Out of reach")),
                    Standing::Locked => Some((Tone::Warning, self.keys.lacks(model.server))),
                    Standing::Waits => None,
                },
                button: Some(outlined(Some(Action::RemoveModel(index)), "Remove")),
                action: Some(Action::UseModel(index)),
                ..Entry::default()
            })
            .collect();
        flow.near(|at| scene.list(at, &entries));
        let only = outlined(Some(Action::UseThisPc), "Let only this PC answer");
        flow.near(|at| scene.buttons(at, &[only]));
    }

    fn draw_cloud(&mut self, scene: &mut Scene, flow: &mut Flow) {
        flow.apart(|at| {
            self.cloud_at = at.y;
            scene.heading(at, 3, "In the cloud")
        });
        let text = "Models from Mistral and Microsoft Foundry answer with your own key.";
        flow.near(|at| scene.note(at, text));
        for (title, text) in self.keys.refusals() {
            flow.add(|at| scene.alert(at, Tone::Warning, &title, text));
        }
        match self.keys.state {
            KeysState::Unknown => {
                flow.add(|at| scene.note(at, "Looking for your keys."));
            }
            KeysState::NoFile => {
                let text = if self.runs_inside() {
                    "Make a database named keys.kdbx with KeePassXC on another PC and save it in \
                     the folder EVOLOS of a stick. Then plug in the stick here. Add an entry for \
                     each provider:"
                } else {
                    "Make a database named keys.kdbx with KeePassXC on another PC and save it in \
                     the folder EVOLOS. Add an entry for each provider:"
                };
                flow.add(|at| scene.body(at, text));
                flow.add(|at| scene.facts(at, &ENTRY));
            }
            KeysState::Unusable(fault) => {
                let (title, text) = keys::explain(fault);
                flow.add(|at| scene.alert(at, Tone::Warning, title, text));
            }
            KeysState::Locked => self.draw_lock(scene, flow),
            KeysState::Open => self.draw_open_models(scene, flow),
        }
    }

    fn draw_lock(&mut self, scene: &mut Scene, flow: &mut Flow) {
        if self.keys.is_opening {
            let text = "This takes a few seconds.";
            flow.add(|at| scene.alert(at, Tone::Info, "Opening your keys", text));
            return;
        }
        let error = if self.keys.is_wrong {
            "That passphrase does not open keys.kdbx."
        } else {
            ""
        };
        let words = Words {
            label: "Passphrase of your keys",
            placeholder: "",
            error,
        };
        flow.add(|at| {
            let mut passphrase = take(&mut self.passphrase);
            let action = Some(Action::Write(Field::Passphrase));
            let height = scene.field(at, &words, &mut passphrase, action);
            self.passphrase = passphrase;
            height
        });
        let open = self.can_unlock().then_some(Action::Unlock);
        flow.near(|at| scene.buttons(at, &[outlined(open, "Open your keys")]));
    }

    fn draw_open_models(&self, scene: &mut Scene, flow: &mut Flow) {
        let models = self.models.in_the_cloud();
        if !models.is_empty() {
            flow.near(|at| draw_found(scene, at, &models));
        } else if self.models.has_open() {
            flow.add(|at| scene.note(at, "All models with a key are in your list."));
        }
        let news = match self.keys.list {
            ModelList::Looking => {
                let title = "Looking for your models in Microsoft Foundry";
                Some((Tone::Info, title, "This takes a moment."))
            }
            ModelList::Failed(problem) => {
                let (title, text) = keys::explain_list(problem);
                Some((Tone::Warning, title, text))
            }
            _ if self.models.has_open() => None,
            ModelList::Ready => {
                let title = "Your Foundry project has no model for a chat yet";
                Some((Tone::Info, title, "Deploy one there, then look again."))
            }
            ModelList::None => {
                let title = "No entry in keys.kdbx names a model";
                let text = "Each entry for a provider needs these fields:";
                Some((Tone::Warning, title, text))
            }
        };
        if let Some((tone, title, text)) = news {
            flow.add(|at| scene.alert(at, tone, title, text));
        }
        if self.can_look() {
            let look = [outlined(Some(Action::LookAgain), "Look again")];
            flow.add(|at| scene.buttons(at, &look));
        } else if self.keys.list == ModelList::None && !self.models.has_open() {
            flow.add(|at| scene.facts(at, &ENTRY));
        }
    }

    fn draw_other_models(&mut self, scene: &mut Scene, flow: &mut Flow) {
        flow.apart(|at| {
            self.others_at = at.y;
            scene.heading(at, 3, "On other computers in your network")
        });
        let text = "A stronger model on another computer can answer.";
        flow.near(|at| scene.note(at, text));
        let others = self.models.others();
        if !others.is_empty() {
            flow.add(|at| scene.note(at, "Found in your network"));
            flow.near(|at| draw_found(scene, at, &others));
        }

        let can_find = self.can_find();
        let news = if self.models.is_busy() {
            Some(("Looking for models".into(), ""))
        } else if !self.has_address() {
            let text = "The section Network says why.";
            Some(("This PC is not connected to a network".into(), text))
        } else if !self.models.is_connected {
            Some(("The search is starting".into(), ""))
        } else {
            self.models.outcome.map(models::explain)
        };
        if let Some((title, text)) = news {
            flow.add(|at| scene.alert(at, Tone::Info, &title, text));
        }
        let find = can_find.then_some(Action::Run(Call::FindModels(None)));
        flow.add(|at| scene.buttons(at, &[outlined(find, "Find models")]));

        let error = if self.is_computer_wrong {
            "Write an address in your network, like 192.168.1.30."
        } else {
            ""
        };
        let words = Words {
            label: "Or ask one computer",
            placeholder: "192.168.1.30",
            error,
        };
        flow.add(|at| {
            let mut remote = take(&mut self.remote);
            let action = can_find.then_some(Action::Write(Field::Computer));
            let height = scene.field(at, &words, &mut remote, action);
            self.remote = remote;
            height
        });
        let ask = can_find && !self.remote.is_blank();
        let ask = ask.then_some(Action::FindOnComputer);
        flow.near(|at| scene.buttons(at, &[outlined(ask, "Ask it")]));
    }

    fn draw_network(&self, scene: &mut Scene, flow: &mut Flow) {
        let Some(state) = self.network.first() else {
            flow.add(|at| scene.body(at, "The network is starting."));
            return;
        };
        let tone = match network::mood(state.stage) {
            _ if state.problem.is_some() => Tone::Warning,
            Mood::Good => Tone::Success,
            Mood::Busy => Tone::Info,
            Mood::Problem => Tone::Warning,
        };
        let advice = network::together(&self.network).map(String::from);
        let advice = advice
            .or_else(|| network::advice(state))
            .unwrap_or_default();
        flow.add(|at| scene.alert(at, tone, network::headline(state), &advice));
    }

    fn draw_address(&self, scene: &mut Scene, flow: &mut Flow) {
        if self.network.is_empty() {
            return;
        }
        let has_several = self.network.len() > 1;
        for (place, state) in self.network.iter().enumerate() {
            let mut facts = Vec::new();
            if has_several {
                let title = network::title(state);
                flow.apart(|at| scene.heading(at, 3, &title));
                facts.push(("State", network::state(state)));
                let is_preferred = place == 0 && state.stage == NetworkStage::Online;
                facts.extend(is_preferred.then_some(("Preferred", "Yes, for new connections")));
            }
            let mut details = network::details(state);
            // The title has it.
            details.retain(|(name, _)| !(has_several && *name == "Speed"));
            facts.extend(details.iter().map(|(name, value)| (*name, value.as_str())));
            let probe = self.probe.filter(|_| place == 0);
            facts.extend(probe.map(|probe| ("GitHub", network::probe(probe))));
            flow.add(|at| scene.facts(at, &facts));
        }
        if !self.can_check() {
            return;
        }
        let automatic = Action::Run(Call::SetAddress(Addressing::Automatic));
        let mut buttons = Vec::from([outlined(Some(Action::CheckNetwork), "Check again")]);
        if self.network.iter().any(|line| !line.automatic) {
            buttons.push(outlined(Some(automatic), "Automatic address"));
        }
        flow.add(|at| scene.buttons(at, &buttons));
        let text = format!(
            "For an address of your own, write in the chat: {}",
            network::EXAMPLE
        );
        flow.add(|at| scene.note(at, &text));
    }

    fn draw_hardware(&self, scene: &mut Scene, flow: &mut Flow) {
        let Some(report) = &self.hardware else {
            flow.add(|at| scene.body(at, "EvolOS is looking for devices."));
            return;
        };
        let text = match self.missing_drivers() {
            None | Some(0) => "Every device that needs a driver has one.",
            Some(1) => "One device does not work yet, because it has no driver.",
            Some(_) => "Some devices do not work yet, because they have no driver.",
        };
        flow.add(|at| scene.body(at, text));
        let text = if self.is_hardware_saved {
            format!("This list is saved in {}.", hardware::FILE)
        } else {
            "This list is not saved yet.".into()
        };
        flow.near(|at| scene.note(at, &text));
        for (heading, lines) in hardware::sections(report) {
            let lines: Vec<(&str, &str)> = lines.collect();
            flow.apart(|at| scene.heading(at, 3, heading));
            if heading == THIS_PC {
                flow.near(|at| scene.facts(at, &lines));
                continue;
            }
            if heading == MISSING {
                self.draw_missing(scene, flow, &lines);
                continue;
            }
            // Of all devices with a driver, only a camera waits for a person.
            let open = |(index, _)| outlined(Some(Action::Driver(index)), "Open camera");
            let entry = |&(title, detail)| Entry {
                title,
                detail,
                button: self.undriven_at(detail).map(open),
                ..Entry::default()
            };
            let entries: Vec<Entry<Action>> = lines.iter().map(entry).collect();
            flow.near(|at| scene.list(at, &entries));
        }
    }

    fn draw_missing(&self, scene: &mut Scene, flow: &mut Flow, lines: &[(&str, &str)]) {
        let limits = self
            .hardware
            .as_deref()
            .is_some_and(hardware::limits_devices);
        let text = if limits {
            "EvolOS can build a driver together with you for USB devices and for some PCI devices. \
             Drivers for all others come with updates."
        } else {
            "EvolOS can build a driver together with you for USB devices. For PCI devices, turn on \
             Intel VT-d in the firmware of this PC, because they can reach all memory without it. \
             Drivers for all others come with updates."
        };
        flow.near(|at| scene.note(at, text));
        let entry = |&(title, detail)| {
            let device = self.undriven_at(detail);
            let own = device.and_then(|(_, device)| device.own_driver);
            let badge = match own {
                Some(OwnDriver::Runs) => (Tone::Success, "Your driver"),
                _ => (Tone::Warning, "No driver"),
            };
            let label = match own {
                Some(_) => "Show your driver",
                None => "Build a driver",
            };
            Entry {
                title,
                detail,
                badge: Some(badge),
                button: device.map(|(index, _)| outlined(Some(Action::Driver(index)), label)),
                ..Entry::default()
            }
        };
        let entries: Vec<Entry<Action>> = lines.iter().map(entry).collect();
        flow.near(|at| scene.list(at, &entries));
    }

    /// Lies above everything else.
    pub(crate) fn draw_question(&mut self, scene: &mut Scene) {
        let (title, text, button, look) = match &self.question {
            None => return,
            Some(Question::Load(id)) => {
                let Some(offer) = self.library.get(id) else {
                    return;
                };
                let text = format!(
                    "{} are loaded from {} and stay after a restart. You can go on working \
                     and stop at any time.",
                    size(offer.bytes),
                    offer.source
                );
                (
                    format!("Load {}?", offer.name),
                    text,
                    load(offer),
                    Look::Strong,
                )
            }
            Some(Question::UseModel(index)) => {
                let Some(model) = self.models.get(*index) else {
                    return;
                };
                let text = match model.server {
                    Server::Computer(server) => format!(
                        "This chat then goes to {server} in your network, without encryption."
                    ),
                    Server::Cloud(cloud) => {
                        let name = models::provider(cloud);
                        format!(
                            "This chat then goes over the internet to {name}, encrypted. {name} \
                             may charge your account for it."
                        )
                    }
                };
                let title = format!("Use {}?", model.name);
                (title, text, "Use it".into(), Look::Strong)
            }
            Some(Question::Install(disk)) => {
                let (title, text) = self.install_question(disk);
                (title, text, install::AGREE.into(), Look::Danger)
            }
            Some(Question::CopyKeys(_)) => {
                let title = "Copy the keys of the stick?".into();
                let text = self.keys_question().into();
                (title, text, other_keys::COPY.into(), Look::Strong)
            }
            Some(Question::OpenNetwork(name)) => wifi::open_question(name),
        };
        let mut scroll = take(&mut self.dialog);
        scene.dialog(&title, &mut scroll, |scene, at| {
            let mut flow = Flow::new(at);
            flow.add(|at| scene.body(at, &text));
            let agree = Button::new(Some(Action::Agree), &button, look);
            let buttons = [agree, outlined(Some(Action::Cancel), "Cancel")];
            flow.add(|at| scene.buttons(at, &buttons));
            flow.height()
        });
        self.dialog = scroll;
    }
}

/// Models that can be chosen, with their numbers.
fn draw_found(scene: &mut Scene, at: At, models: &[(usize, &RemoteModel)]) -> i32 {
    let places = models.iter().map(|(_, model)| models::place(model.server));
    let places: Vec<String> = places.collect();
    let entries: Vec<Entry<Action>> = models
        .iter()
        .zip(&places)
        .map(|(&(index, model), place)| Entry {
            title: &model.name,
            detail: place,
            button: Some(outlined(Some(Action::UseModel(index)), "Use")),
            ..Entry::default()
        })
        .collect();
    scene.list(at, &entries)
}

fn draw_power(scene: &mut Scene, flow: &mut Flow) {
    let button = |call, label| outlined(Some(Action::Run(call)), label);
    let buttons = [
        button(Call::ShutDown, "Shut down").icon(Icon::Power),
        button(Call::Restart, "Restart"),
    ];
    flow.add(|at| scene.buttons(at, &buttons));
    let text = "The conversation is not saved.";
    flow.add(|at| scene.note(at, text));
}
