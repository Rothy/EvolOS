//! The keys for models in the cloud, as far as Setup knows about them. It never
//! sees one.

use alloc::{format, string::String, vec::Vec};
use evolos_protocol::{Cloud, KeyFileFault, KeysEvent, KeysState};

use crate::models::provider;

#[derive(Default)]
pub struct Keys {
    pub state: KeysState,
    /// The passphrase is on its way. Trying it takes some seconds.
    pub is_opening: bool,
    pub is_wrong: bool,
    /// What each provider answered last, as a status of HTTP.
    answers: Vec<(Cloud, u16)>,
}

impl Keys {
    /// Returns whether an attempt to open them is over.
    pub fn event(&mut self, event: &KeysEvent) -> bool {
        match *event {
            KeysEvent::State(state) => {
                self.state = state;
                self.is_wrong &= state == KeysState::Locked;
                return core::mem::take(&mut self.is_opening);
            }
            KeysEvent::Models(_) => {}
            KeysEvent::WrongPassphrase => self.is_wrong = true,
            KeysEvent::Answered { cloud, status } => {
                self.answers.retain(|answer| answer.0 != cloud);
                self.answers.push((cloud, status));
            }
        }
        false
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
                        "Check the user name of its entry in keys.kdbx.",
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
