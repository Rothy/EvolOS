//! The only places that get something from EvolOS, and how each of them wants
//! it. Nobody can name another one.

use alloc::{borrow::Cow, format, string::String};
use core::time::Duration;
use evolos_protocol::{
    Cloud, CloudPlace, MAX_POST, MAX_POST_WITH_PHOTO, MISTRAL_SERVER, PostPlace, is_project,
};

pub trait Place {
    /// Most bytes in an answer.
    const MOST_ANSWER: usize;
    /// How long it may be silent, before the answer and in it. `None` for a
    /// place that has to answer at once.
    const PATIENCE: Option<Duration>;

    /// Whether the place itself is as it should be.
    fn is_right(&self) -> bool;
    fn has_key(&self) -> bool;
    /// Whether it gives something out and gets nothing but the key.
    fn only_answers(&self) -> bool {
        false
    }
    /// Most bytes that it gets.
    fn most_question(&self) -> usize {
        MAX_POST
    }
    /// Server, path and fields.
    fn head(&self, key: &str) -> (&str, Cow<'static, str>, String);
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

    fn head(&self, key: &str) -> (&str, Cow<'static, str>, String) {
        const FORM: &str =
            "Content-Type: application/x-www-form-urlencoded\r\nAccept: application/json\r\n";
        match self {
            PostPlace::SignInCode => ("github.com", "/login/device/code".into(), FORM.into()),
            PostPlace::SignInKey => (
                "github.com",
                "/login/oauth/access_token".into(),
                FORM.into(),
            ),
            PostPlace::Issues => (
                "api.github.com",
                "/repos/Rothy/EvolOS/issues".into(),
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
            CloudPlace::Claude { server } => Cloud::Claude.has_server(server),
            CloudPlace::Models { server, project } => {
                Cloud::Claude.has_server(server) && is_project(project)
            }
        }
    }

    fn has_key(&self) -> bool {
        true
    }

    fn only_answers(&self) -> bool {
        matches!(self, CloudPlace::Models { .. })
    }

    fn most_question(&self) -> usize {
        match self {
            CloudPlace::Models { .. } => 0,
            CloudPlace::Claude { .. } => MAX_POST_WITH_PHOTO,
            _ => MAX_POST,
        }
    }

    fn head(&self, key: &str) -> (&str, Cow<'static, str>, String) {
        const JSON: &str = "Content-Type: application/json\r\nAccept: text/event-stream\r\n";
        match self {
            CloudPlace::Mistral => (
                MISTRAL_SERVER,
                "/v1/chat/completions".into(),
                format!("{JSON}Authorization: Bearer {key}\r\n"),
            ),
            CloudPlace::Foundry { server } => (
                server,
                "/openai/v1/chat/completions".into(),
                format!("{JSON}api-key: {key}\r\n"),
            ),
            CloudPlace::Claude { server } => (
                server,
                "/anthropic/v1/messages".into(),
                format!("{JSON}x-api-key: {key}\r\nanthropic-version: 2023-06-01\r\n"),
            ),
            CloudPlace::Models { server, project } => (
                server,
                format!("/api/projects/{project}/deployments?api-version=v1").into(),
                format!("Accept: application/json\r\napi-key: {key}\r\n"),
            ),
        }
    }
}
