//! The only places that get something from EvolOS, and how each of them wants
//! it. Nobody can name another one.

use alloc::{format, string::String};
use core::time::Duration;
use evolos_protocol::{Cloud, CloudPlace, MAX_POST, MISTRAL_SERVER, PostPlace};

pub trait Place {
    /// Most bytes in an answer.
    const MOST_ANSWER: usize;
    /// How long it may be silent, before the answer and in it. `None` for a
    /// place that has to answer at once.
    const PATIENCE: Option<Duration>;

    /// Whether the place itself is as it should be.
    fn is_right(&self) -> bool;
    fn has_key(&self) -> bool;
    /// Server, path and fields.
    fn head(&self, key: &str) -> (&str, &'static str, String);
}

impl Place for PostPlace {
    const MOST_ANSWER: usize = MAX_POST;
    const PATIENCE: Option<Duration> = None;

    fn is_right(&self) -> bool {
        true
    }

    fn has_key(&self) -> bool {
        *self == PostPlace::Issues
    }

    fn head(&self, key: &str) -> (&str, &'static str, String) {
        const FORM: &str =
            "Content-Type: application/x-www-form-urlencoded\r\nAccept: application/json\r\n";
        match self {
            PostPlace::SignInCode => ("github.com", "/login/device/code", FORM.into()),
            PostPlace::SignInKey => ("github.com", "/login/oauth/access_token", FORM.into()),
            PostPlace::Issues => (
                "api.github.com",
                "/repos/Rothy/EvolOS/issues",
                format!(
                    "Content-Type: application/json\r\nAccept: application/vnd.github+json\r\n\
                     X-GitHub-Api-Version: 2022-11-28\r\nAuthorization: Bearer {key}\r\n"
                ),
            ),
        }
    }
}

/// The question is sent on to a model, which writes its answer piece by piece.
impl Place for CloudPlace {
    const MOST_ANSWER: usize = 16 << 20;
    /// Some models think for minutes before they say a word.
    const PATIENCE: Option<Duration> = Some(Duration::from_secs(300));

    fn is_right(&self) -> bool {
        match self {
            CloudPlace::Mistral => true,
            CloudPlace::Foundry { server } => Cloud::Foundry.has_server(server),
        }
    }

    fn has_key(&self) -> bool {
        true
    }

    fn head(&self, key: &str) -> (&str, &'static str, String) {
        const JSON: &str = "Content-Type: application/json\r\nAccept: text/event-stream\r\n";
        match self {
            CloudPlace::Mistral => (
                MISTRAL_SERVER,
                "/v1/chat/completions",
                format!("{JSON}Authorization: Bearer {key}\r\n"),
            ),
            CloudPlace::Foundry { server } => (
                server,
                "/openai/v1/chat/completions",
                format!("{JSON}api-key: {key}\r\n"),
            ),
        }
    }
}
