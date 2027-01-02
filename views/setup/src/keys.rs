//! The keys for models in the cloud, as far as Setup knows about them. It never
//! sees one.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{
    Cloud, Keeping, KeyFileFault, KeysEvent, KeysState, ListProblem, ModelList, Server,
};

use crate::models::provider;

#[derive(Default)]
pub struct Keys {
    pub state: KeysState,
    /// The passphrase is on its way. Trying it takes some seconds.
    pub is_opening: bool,
    pub is_wrong: bool,
    /// What the projects say about their models.
    pub list: ModelList,
    pub keeping: Keeping,
    /// What each provider answered last, as a status of HTTP.
    answers: Vec<(Cloud, u16)>,
}

impl Keys {
    pub fn can_try(&self) -> bool {
        self.state == KeysState::Locked && !self.is_opening
    }

    /// Returns whether an attempt to open them is over.
    pub fn event(&mut self, event: &KeysEvent) -> bool {
        match *event {
            KeysEvent::State(state) => {
                self.state = state;
                // Keys that are open already can be asked for their passphrase once more.
                self.is_wrong &= state == KeysState::Locked || self.is_opening;
                return core::mem::take(&mut self.is_opening);
            }
            // The last two are about devices.
            KeysEvent::Models(_) | KeysEvent::Networks { .. } | KeysEvent::Let { .. } => {}
            KeysEvent::List(list) => self.list = list,
            KeysEvent::Keeping(keeping) => self.keeping = keeping,
            KeysEvent::WrongPassphrase => self.is_wrong = true,
            KeysEvent::Proven => {}
            KeysEvent::Answered { cloud, status } => {
                self.answers.retain(|answer| answer.0 != cloud);
                self.answers.push((cloud, status));
            }
        }
        false
    }

    /// Why a model that the user chose cannot answer, in two words.
    pub fn lacks(&self, server: Server) -> &'static str {
        match self.list {
            _ if self.state == KeysState::Locked => "Locked",
            ModelList::None => "No key",
            _ if server == Server::Cloud(Cloud::Mistral) => "No key",
            ModelList::Looking => "Looking",
            ModelList::Ready | ModelList::Failed(_) => "Not found",
        }
    }

    /// Headlines and advice about providers that refused the last question.
    pub fn refusals(&self) -> Vec<(String, &'static str)> {
        let refused = self.answers.iter().filter(|answer| answer.1 >= 400);
        refused
            .map(|&(cloud, status)| {
                let name = provider(cloud);
                match status {
                    401 | 403 => (
                        format!("{name} does not accept your key"),
                        "Check the password of its entry in keys.kdbx.",
                    ),
                    404 => (
                        format!("{name} does not know this model"),
                        "Choose another one, or check the user name of its entry in keys.kdbx.",
                    ),
                    402 | 429 => (
                        format!("Your account at {name} has reached a limit"),
                        "Wait a little, or look into your account there.",
                    ),
                    _ => (
                        format!("{name} answered with error {status}"),
                        "The next model takes over until it works again.",
                    ),
                }
            })
            .collect()
    }
}

/// Headline and advice about a project without a list of models.
pub fn explain_list(problem: ListProblem) -> (&'static str, &'static str) {
    match problem {
        ListProblem::Refused => (
            "Microsoft Foundry does not accept the key of your project",
            "Check the password of its entry in keys.kdbx.",
        ),
        ListProblem::Missing => (
            "Microsoft Foundry does not know your project",
            "Check the URL of its entry in keys.kdbx.",
        ),
        ListProblem::Unreachable => (
            "Microsoft Foundry did not send the list of your models",
            "Check your connection to the internet, then look again.",
        ),
    }
}

/// Headline and advice.
pub fn explain(fault: KeyFileFault) -> (&'static str, &'static str) {
    match fault {
        KeyFileFault::Damaged => (
            "The file with your keys is damaged",
            "Copy keys.kdbx into the folder EVOLOS again.",
        ),
        KeyFileFault::Unsupported => (
            "keys.kdbx has another format",
            "In KeePassXC, choose the format KDBX 4 in the security settings of the database.",
        ),
        KeyFileFault::TooLarge => (
            "The file with your keys is too large",
            "It can have up to 128 KB. Put only the keys for your models into it.",
        ),
        KeyFileFault::TooCostly => (
            "Opening your keys takes too much memory",
            "In KeePassXC, choose a shorter decryption time in the security settings of the \
             database.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_attempt_ends_with_the_next_state() {
        let mut keys = Keys {
            state: KeysState::Locked,
            is_opening: true,
            ..Keys::default()
        };
        assert!(!keys.event(&KeysEvent::WrongPassphrase));
        assert!(!keys.event(&KeysEvent::Models(Vec::new())));
        assert!(keys.event(&KeysEvent::State(KeysState::Locked)));
        assert!(keys.is_wrong && !keys.is_opening);
        assert!(!keys.event(&KeysEvent::State(KeysState::Open)));
        assert!(!keys.is_wrong);
    }

    #[test]
    fn a_chosen_model_says_what_it_lacks() {
        let [mistral, claude] = [Cloud::Mistral, Cloud::Claude].map(Server::Cloud);
        let mut keys = Keys::default();
        for (state, list, expected) in [
            (KeysState::Locked, ModelList::Looking, ["Locked"; 2]),
            (KeysState::NoFile, ModelList::None, ["No key"; 2]),
            (KeysState::Open, ModelList::None, ["No key"; 2]),
            (KeysState::Open, ModelList::Looking, ["No key", "Looking"]),
            (KeysState::Open, ModelList::Ready, ["No key", "Not found"]),
        ] {
            keys.event(&KeysEvent::List(list));
            keys.event(&KeysEvent::State(state));
            assert_eq!([mistral, claude].map(|server| keys.lacks(server)), expected);
        }
    }

    #[test]
    fn the_last_answer_of_each_provider_counts() {
        let mut keys = Keys::default();
        let mut titles = |cloud, status| {
            keys.event(&KeysEvent::Answered { cloud, status });
            let refusals = keys.refusals().into_iter();
            refusals.map(|(title, _)| title).collect::<Vec<_>>()
        };
        assert!(titles(Cloud::Mistral, 200).is_empty());
        let refused = "Mistral does not accept your key";
        assert_eq!(titles(Cloud::Mistral, 401), [refused]);
        let other = "Microsoft Foundry answered with error 500";
        assert_eq!(titles(Cloud::Foundry, 500), [refused, other]);
        assert_eq!(titles(Cloud::Mistral, 200), [other]);
    }
}
