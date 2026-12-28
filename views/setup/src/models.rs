//! Models that do not run on this PC: which ones are known, which ones the user chose
//! and who answers. The model on this PC always comes last.

use alloc::{format, string::String, vec, vec::Vec};
use core::net::SocketAddrV4;
use evolos_actions::RemoteComputer;
use evolos_protocol::{
    Cloud, MAX_CHOSEN, MODEL_PORTS, ModelsEvent, ModelsRequest, NetworkRequest, RemoteModel, Server,
};

use crate::Effect;

pub const EXAMPLE: &str = "find models at 192.168.1.30";

/// More than anybody reads, and a limit for servers that make models up.
const MOST: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    /// In the whole network, or on this computer.
    Find(Option<RemoteComputer>),
    /// About a computer, but not usable.
    Unclear,
}

/// Why a search is over without a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Nothing(Option<RemoteComputer>),
    /// A server works but is empty.
    Empty(SocketAddrV4),
}

/// How a chosen model is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Answers,
    OutOfReach,
    /// Takes over if those before it are out of reach.
    Waits,
    /// Its key is not open.
    Locked,
}

#[derive(Default)]
pub struct Models {
    /// What a search found, and the models in the cloud. Contains everything
    /// the user chose.
    known: Vec<RemoteModel>,
    /// The best one first.
    chosen: Vec<RemoteModel>,
    /// The user agreed that a chat goes there.
    approved: Vec<Server>,
    /// Models in the cloud whose keys are open.
    open: Vec<RemoteModel>,
    /// Who writes the next answer. `None` is the model on this PC.
    pub writer: Option<RemoteModel>,
    /// The program that asks other models is there.
    pub is_connected: bool,
    is_searching: bool,
    /// Servers on the computer the user named that have not answered yet.
    asked: Vec<SocketAddrV4>,
    computer: Option<RemoteComputer>,
    pub outcome: Option<Outcome>,
}

impl Models {
    pub fn get(&self, index: usize) -> Option<&RemoteModel> {
        self.known.get(index)
    }

    pub fn is_busy(&self) -> bool {
        self.is_searching || !self.asked.is_empty()
    }

    pub fn has_chosen(&self) -> bool {
        !self.chosen.is_empty()
    }

    pub fn list(&self) -> &[RemoteModel] {
        &self.chosen
    }

    /// Puts a model at the end that the user chose before the last restart.
    pub fn restore(&mut self, model: RemoteModel) -> Vec<Effect> {
        if self.chosen.len() == MAX_CHOSEN || self.chosen.contains(&model) {
            return vec![];
        }
        if !self.known.contains(&model) {
            self.known.push(model.clone());
        }
        let server = model.server;
        if !self.approved.contains(&server) {
            self.approved.push(server);
        }
        self.chosen.push(model);
        allow(server).into_iter().chain([self.tell()]).collect()
    }

    /// With their numbers, the best one first.
    pub fn chosen(&self) -> Vec<(usize, &RemoteModel, Standing)> {
        let writer = self
            .chosen
            .iter()
            .position(|one| Some(one) == self.writer.as_ref());
        let standing = |place: usize, model| match writer {
            _ if is_cloud(model) && !self.open.contains(model) => Standing::Locked,
            Some(writer) if place == writer => Standing::Answers,
            Some(writer) if place > writer => Standing::Waits,
            _ => Standing::OutOfReach,
        };
        self.chosen
            .iter()
            .enumerate()
            .filter_map(|(place, model)| {
                let index = self.known.iter().position(|one| one == model)?;
                Some((index, model, standing(place, model)))
            })
            .collect()
    }

    /// Found in the network, but not chosen.
    pub fn others(&self) -> Vec<(usize, &RemoteModel)> {
        self.not_chosen(|model| !is_cloud(model))
    }

    /// Those in the cloud that can answer, but are not chosen.
    pub fn in_the_cloud(&self) -> Vec<(usize, &RemoteModel)> {
        self.not_chosen(|model| self.open.contains(model))
    }

    fn not_chosen(&self, fits: impl Fn(&RemoteModel) -> bool) -> Vec<(usize, &RemoteModel)> {
        let models = self.known.iter().enumerate();
        models
            .filter(|(_, model)| fits(model) && !self.chosen.contains(model))
            .collect()
    }

    pub fn has_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// These can answer now. Returns whether the numbers of the models mean
    /// others.
    pub fn opened(&mut self, open: Vec<RemoteModel>) -> bool {
        if self.open == open {
            return false;
        }
        self.known
            .retain(|model| !is_cloud(model) || self.chosen.contains(model));
        for model in &open {
            if !self.known.contains(model) {
                self.known.push(model.clone());
            }
        }
        self.open = open;
        true
    }

    /// The model that should answer first, if it waits for its key.
    pub fn waits_for_key(&self) -> Option<&RemoteModel> {
        let first = self.chosen.first()?;
        (is_cloud(first) && !self.open.contains(first)).then_some(first)
    }

    pub fn find(&mut self, computer: Option<RemoteComputer>) -> Vec<Effect> {
        self.known
            .retain(|model| is_cloud(model) || self.chosen.contains(model));
        self.outcome = None;
        self.computer = computer;
        let Some(computer) = computer else {
            self.is_searching = true;
            return vec![Effect::Network(NetworkRequest::Search)];
        };
        let ports = computer
            .port
            .map_or(MODEL_PORTS.to_vec(), |port| vec![port]);
        self.asked = ports
            .into_iter()
            .map(|port| SocketAddrV4::new(computer.ip, port))
            .collect();
        let allow = |&server| Effect::Network(NetworkRequest::Allow(server));
        let ask = |&server| Effect::Models(ModelsRequest::Ask(server));
        let servers = self.asked.iter();
        servers.clone().map(allow).chain(servers.map(ask)).collect()
    }

    pub fn event(&mut self, event: ModelsEvent) {
        match event {
            ModelsEvent::Found(model) => {
                let found = self.known.iter().filter(|model| !is_cloud(model));
                if found.count() < MOST && !self.known.contains(&model) {
                    self.known.push(model);
                    self.outcome = None;
                }
                return;
            }
            ModelsEvent::Server { server, answers } => {
                let place = Server::Computer(server);
                let is_empty = self.known.iter().all(|model| model.server != place);
                if answers && is_empty {
                    self.outcome = Some(Outcome::Empty(server));
                }
                let before = self.asked.len();
                self.asked.retain(|&one| one != server);
                if self.asked.len() == before {
                    return;
                }
            }
            ModelsEvent::Searched => self.is_searching = false,
        }
        let is_wanted = |model: &RemoteModel| match model.server {
            Server::Computer(server) => self
                .computer
                .is_none_or(|computer| computer.ip == *server.ip()),
            Server::Cloud(_) => false,
        };
        if self.is_busy() {
        } else if self.known.iter().any(is_wanted) {
            self.outcome = None;
        } else {
            self.outcome.get_or_insert(Outcome::Nothing(self.computer));
        }
    }

    /// Whether the user still has to agree that a chat goes there.
    pub fn needs_consent(&self, index: usize) -> bool {
        self.get(index)
            .is_some_and(|model| !self.approved.contains(&model.server))
    }

    /// Puts a model in front, to which the user agreed.
    pub fn choose(&mut self, index: usize) -> Vec<Effect> {
        let Some(model) = self.get(index).cloned() else {
            return vec![];
        };
        if self.needs_consent(index) {
            self.approved.push(model.server);
        }
        let server = model.server;
        self.chosen.retain(|one| *one != model);
        self.chosen.insert(0, model);
        self.chosen.truncate(MAX_CHOSEN);
        allow(server).into_iter().chain([self.tell()]).collect()
    }

    pub fn remove(&mut self, index: usize) -> Vec<Effect> {
        let model = self.known.get(index);
        self.chosen.retain(|one| Some(one) != model);
        vec![self.tell()]
    }

    pub fn only_this_pc(&mut self) -> Vec<Effect> {
        self.chosen.clear();
        vec![self.tell()]
    }

    fn tell(&self) -> Effect {
        Effect::Models(ModelsRequest::Use(self.chosen.clone()))
    }

    /// What a new program that asks other models has to know.
    pub fn connected(&mut self) -> Vec<Effect> {
        self.lost();
        self.is_connected = true;
        let news = self.has_chosen().then(|| self.tell());
        news.into_iter().collect()
    }

    pub fn lost(&mut self) {
        self.is_connected = false;
        self.is_searching = false;
        self.asked.clear();
    }

    /// What a new network has to know.
    pub fn network_connected(&self) -> Vec<Effect> {
        self.approved.iter().copied().filter_map(allow).collect()
    }

    pub fn network_lost(&mut self) {
        self.is_searching = false;
    }

    /// Everybody in the cloud who may get the chat, also if somebody else
    /// answers at the moment.
    pub fn clouds(&self) -> Option<String> {
        let may_answer = self.chosen.iter().filter(|model| self.open.contains(model));
        let mut names: Vec<&str> = Vec::new();
        for model in self.writer.iter().chain(may_answer) {
            if let Server::Cloud(cloud) = model.server
                && !names.contains(&provider(cloud))
            {
                names.push(provider(cloud));
            }
        }
        (!names.is_empty()).then(|| names.join(" or "))
    }

    /// Who writes, if that is worth a word.
    pub fn signature(&self) -> Option<String> {
        match &self.writer {
            Some(model) => Some(described(model)),
            None => self.has_chosen().then(|| "This PC".into()),
        }
    }
}

fn is_cloud(model: &RemoteModel) -> bool {
    matches!(model.server, Server::Cloud(_))
}

/// The cloud needs no permission of the network.
fn allow(server: Server) -> Option<Effect> {
    match server {
        Server::Computer(server) => Some(Effect::Network(NetworkRequest::Allow(server))),
        Server::Cloud(_) => None,
    }
}

pub fn provider(cloud: Cloud) -> &'static str {
    match cloud {
        Cloud::Mistral => "Mistral",
        Cloud::Foundry => "Microsoft Foundry",
        // Anthropic runs it there and gets the chat.
        Cloud::Claude => "Anthropic in Microsoft Foundry",
    }
}

pub fn place(server: Server) -> String {
    match server {
        Server::Computer(server) => format!("{}", server.ip()),
        Server::Cloud(cloud) => provider(cloud).into(),
    }
}

/// A model and who runs it.
pub fn described(model: &RemoteModel) -> String {
    let RemoteModel { server, name } = model;
    let word = match server {
        Server::Computer(_) => "on",
        Server::Cloud(_) => "from",
    };
    format!("{name} {word} {}", place(*server))
}

/// Headline and advice.
pub fn explain(outcome: Outcome) -> (String, &'static str) {
    const ADVICE: &str = "The program there has to accept other computers. In Ollama, set \
                          OLLAMA_HOST to 0.0.0.0. In LM Studio, turn on Serve on Local Network.";
    match outcome {
        Outcome::Nothing(None) => ("No models found".into(), ADVICE),
        Outcome::Nothing(Some(computer)) => (format!("No models found on {computer}"), ADVICE),
        Outcome::Empty(server) => (
            format!("{} has no models yet", server.ip()),
            "Download one there, then search again.",
        ),
    }
}

/// Understands "find models", "search for models on 192.168.1.30" and "connect
/// to 192.168.1.30:11434", but nothing else that is said about models.
pub fn wish(text: &str) -> Option<Wish> {
    const EXTRA: [&str; 11] = [
        "please", "for", "at", "on", "in", "to", "the", "my", "local", "network", "server",
    ];
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| word.trim_matches(['.', '!', ',', ':']).to_lowercase())
        .filter(|word| !EXTRA.contains(&word.as_str()))
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let place = match words[..] {
        ["find" | "search" | "scan", "models"] => return Some(Wish::Find(None)),
        ["find" | "search" | "scan", "models", place] | ["connect", place] => place,
        _ => return None,
    };
    if !place.contains(char::is_numeric) {
        return None;
    }
    let computer = place.parse().ok();
    Some(computer.map_or(Wish::Unclear, |computer| Wish::Find(Some(computer))))
}

/// Models invent addresses. Only one that the question contains counts,
/// otherwise the whole network is searched.
pub fn without_inventions(
    computer: Option<RemoteComputer>,
    question: &str,
) -> Option<RemoteComputer> {
    let ip = computer?.ip;
    question
        .split_whitespace()
        .filter_map(|word| word.trim_matches(['.', '!', '?', ',', ':']).parse().ok())
        .find(|named: &RemoteComputer| named.ip == ip)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn model(server: &str, name: &str) -> RemoteModel {
        RemoteModel {
            server: Server::Computer(server.parse().unwrap()),
            name: name.into(),
        }
    }

    pub fn cloud(cloud: Cloud, name: &str) -> RemoteModel {
        RemoteModel {
            server: Server::Cloud(cloud),
            name: name.into(),
        }
    }

    fn found(server: &str, name: &str) -> ModelsEvent {
        ModelsEvent::Found(model(server, name))
    }

    fn answered(server: &str, answers: bool) -> ModelsEvent {
        let server = server.parse().unwrap();
        ModelsEvent::Server { server, answers }
    }

    const OLLAMA: &str = "192.168.1.30:11434";
    const STUDIO: &str = "192.168.1.40:1234";

    fn with_three() -> Models {
        let mut models = Models::default();
        models.connected();
        models.find(None);
        for (server, name) in [(OLLAMA, "a"), (OLLAMA, "b"), (STUDIO, "c")] {
            models.event(found(server, name));
        }
        models.event(ModelsEvent::Searched);
        models
    }

    fn names(models: &Models) -> Vec<(&str, Standing)> {
        let chosen = models.chosen().into_iter();
        chosen
            .map(|(_, model, standing)| (model.name.as_str(), standing))
            .collect()
    }

    #[test]
    fn wishes_are_understood() {
        let on = |text: &str| Some(Wish::Find(Some(text.parse().unwrap())));
        for (text, expected) in [
            ("Find models", Some(Wish::Find(None))),
            ("search for models in my network.", Some(Wish::Find(None))),
            (EXAMPLE, on("192.168.1.30")),
            ("connect to 192.168.1.30:8080!", on("192.168.1.30:8080")),
            (
                "Find models at http://192.168.1.30:11434/",
                on("192.168.1.30:11434"),
            ),
            ("find models at 192.168.1.300", Some(Wish::Unclear)),
            ("find models at 203.0.113.7", Some(Wish::Unclear)),
            ("connect the dots", None),
            ("find models for my dress", None),
            ("models", None),
            ("", None),
        ] {
            assert_eq!(wish(text), expected, "{text}");
        }
    }

    #[test]
    fn a_search_ends_with_models_or_a_reason() {
        let mut models = Models::default();
        let search = Effect::Network(NetworkRequest::Search);
        assert_eq!(models.find(None), [search]);
        assert!(models.is_busy());
        models.event(ModelsEvent::Searched);
        assert!(!models.is_busy());
        assert_eq!(models.outcome, Some(Outcome::Nothing(None)));

        models.find(None);
        assert_eq!(models.outcome, None);
        models.event(answered(OLLAMA, true));
        models.event(ModelsEvent::Searched);
        let empty = Outcome::Empty(OLLAMA.parse().unwrap());
        assert_eq!(models.outcome, Some(empty));

        models.find(None);
        models.event(answered(OLLAMA, true));
        for _ in 0..2 {
            models.event(found(STUDIO, "c"));
        }
        models.event(answered(STUDIO, true));
        models.event(ModelsEvent::Searched);
        assert_eq!((models.outcome, models.others().len()), (None, 1));
        models.find(None);
        models.event(ModelsEvent::Searched);
        models.event(found("192.168.1.30:11434", "late"));
        assert_eq!((models.outcome, models.others().len()), (None, 1));
        models.find(None);
        assert!(models.others().is_empty(), "it may be gone");
    }

    #[test]
    fn one_computer_is_asked_at_every_usual_port() {
        let computer = "192.168.1.30".parse().unwrap();
        let mut models = Models::default();
        let effects = models.find(Some(computer));
        assert_eq!(effects.len(), 2 * MODEL_PORTS.len());
        let server = OLLAMA.parse().unwrap();
        assert_eq!(effects[0], Effect::Network(NetworkRequest::Allow(server)));
        let ask = Effect::Models(ModelsRequest::Ask(server));
        assert!(effects.contains(&ask));
        for port in MODEL_PORTS {
            assert!(models.is_busy() && models.outcome.is_none());
            models.event(answered(&format!("192.168.1.30:{port}"), false));
        }
        assert!(!models.is_busy());
        assert_eq!(models.outcome, Some(Outcome::Nothing(Some(computer))));

        let effects = models.find(Some(STUDIO.parse().unwrap()));
        assert_eq!(effects.len(), 2);
        models.event(answered(OLLAMA, false));
        assert!(models.is_busy(), "that was another one");
        models.event(found(STUDIO, "c"));
        models.event(answered(STUDIO, true));
        assert_eq!((models.is_busy(), models.outcome), (false, None));
    }

    #[test]
    fn the_last_choice_comes_first() {
        let mut models = with_three();
        assert!(models.needs_consent(0));
        let effects = models.choose(0);
        let allow = Effect::Network(NetworkRequest::Allow(OLLAMA.parse().unwrap()));
        let list = vec![model(OLLAMA, "a")];
        assert_eq!(effects, [allow, Effect::Models(ModelsRequest::Use(list))]);
        assert!(!models.needs_consent(1), "once for each server");
        assert!(models.needs_consent(2));
        models.choose(2);
        models.writer = Some(model(OLLAMA, "a"));
        let expected = [("c", Standing::OutOfReach), ("a", Standing::Answers)];
        assert_eq!(names(&models), expected);
        models.choose(0);
        let expected = [("a", Standing::Answers), ("c", Standing::Waits)];
        assert_eq!(names(&models), expected);
        models.writer = None;
        assert!(
            models
                .chosen()
                .iter()
                .all(|one| one.2 == Standing::OutOfReach)
        );
        assert_eq!(models.signature().unwrap(), "This PC");
        models.find(None);
        assert_eq!(models.chosen().len(), 2, "a search takes nothing away");
        let index = models.chosen()[0].0;
        models.remove(index);
        assert_eq!(names(&models), [("c", Standing::OutOfReach)]);
        let effects = models.only_this_pc();
        assert_eq!(effects, [Effect::Models(ModelsRequest::Use(vec![]))]);
        assert_eq!(models.signature(), None);
    }

    #[test]
    fn new_cells_hear_what_the_user_chose() {
        let mut models = with_three();
        assert_eq!(models.connected(), []);
        assert_eq!(models.network_connected(), []);
        models.choose(2);
        let list = vec![model(STUDIO, "c")];
        let using = Effect::Models(ModelsRequest::Use(list));
        assert_eq!(models.connected(), [using]);
        let allow = Effect::Network(NetworkRequest::Allow(STUDIO.parse().unwrap()));
        assert_eq!(models.network_connected(), [allow]);
        models.find(None);
        models.network_lost();
        assert!(!models.is_busy());
        models.find(Some("192.168.1.30".parse().unwrap()));
        models.lost();
        assert!(!models.is_busy() && !models.is_connected);
    }

    #[test]
    fn every_cloud_that_may_get_the_chat_has_a_name() {
        let mut models = with_three();
        let flash = cloud(Cloud::Mistral, "flash");
        let nano = cloud(Cloud::Mistral, "nano");
        let mine = cloud(Cloud::Foundry, "mine");
        models.opened(vec![flash.clone(), nano, mine]);
        assert_eq!(models.clouds(), None, "nothing is chosen");
        models.choose(3);
        models.choose(0);
        models.writer = Some(model(OLLAMA, "a"));
        assert_eq!(models.clouds().unwrap(), "Mistral");
        models.choose(5);
        models.choose(4);
        models.writer = Some(flash);
        assert_eq!(models.clouds().unwrap(), "Mistral or Microsoft Foundry");
        models.opened(vec![]);
        assert_eq!(models.clouds().unwrap(), "Mistral", "it still writes");
        models.only_this_pc();
        models.writer = None;
        assert_eq!(models.clouds(), None);
    }

    #[test]
    fn models_in_the_cloud_come_and_go_with_their_keys() {
        let mut models = with_three();
        let flash = cloud(Cloud::Mistral, "flash");
        let mine = cloud(Cloud::Foundry, "mine");
        assert!(models.opened(vec![flash.clone(), mine.clone()]));
        assert!(!models.opened(vec![flash.clone(), mine.clone()]));
        assert_eq!(models.in_the_cloud(), [(3, &flash), (4, &mine)]);
        assert_eq!(models.others().len(), 3);
        assert!(models.needs_consent(3));
        let using = |list: &[&RemoteModel]| {
            let list = list.iter().copied().cloned().collect();
            Effect::Models(ModelsRequest::Use(list))
        };
        assert_eq!(models.choose(3), [using(&[&flash])], "nothing to allow");
        assert!(models.needs_consent(4), "each provider is asked about");
        assert_eq!(models.network_connected(), []);
        models.writer = Some(flash.clone());
        assert_eq!(models.signature().unwrap(), "flash from Mistral");
        assert_eq!(names(&models), [("flash", Standing::Answers)]);
        models.find(None);
        models.event(ModelsEvent::Searched);
        assert_eq!(models.outcome, Some(Outcome::Nothing(None)));
        assert_eq!(
            models.in_the_cloud(),
            [(1, &mine)],
            "a search changes nothing"
        );

        assert_eq!(models.waits_for_key(), None);
        assert!(models.opened(vec![]));
        assert!(models.in_the_cloud().is_empty());
        assert_eq!(names(&models), [("flash", Standing::Locked)]);
        assert_eq!(models.waits_for_key(), Some(&flash));

        let mut models = Models::default();
        assert_eq!(models.restore(flash.clone()), [using(&[&flash])]);
        assert_eq!(models.clouds(), None, "its key is not open");
        models.opened(vec![flash]);
        assert!(models.in_the_cloud().is_empty());
        assert_eq!(names(&models), [("flash", Standing::OutOfReach)]);
        for number in 0..1000 {
            models.event(found(OLLAMA, &format!("{number}")));
        }
        models.opened(vec![mine]);
        assert_eq!(models.in_the_cloud().len(), 1, "there is always room");
    }

    #[test]
    fn nonsense_does_no_harm() {
        let mut models = Models::default();
        for number in 0..1000 {
            models.event(found(OLLAMA, &format!("{number}")));
        }
        assert_eq!(models.others().len(), MOST);
        assert!(models.choose(usize::MAX).is_empty());
        models.remove(usize::MAX);
        for index in 0..10 {
            models.choose(index);
        }
        assert_eq!(models.chosen().len(), MAX_CHOSEN);
    }

    #[test]
    fn invented_computers_do_not_count() {
        let computer = Some("192.168.1.30:80".parse().unwrap());
        let named = without_inventions(computer, "Is Ollama on 192.168.1.30:11434?");
        assert_eq!(named, Some(OLLAMA.parse().unwrap()));
        assert_eq!(without_inventions(computer, "Find models"), None);
        assert_eq!(without_inventions(None, "Look at 192.168.1.30"), None);
    }
}
