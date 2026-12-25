//! Understands what GitHub answers.

use alloc::string::String;
use core::time::Duration;
use evolos_protocol::{FetchProblem, MAX_TEXT, SharingProblem};
use serde::Deserialize;

const SECOND: Duration = Duration::from_secs(1);
/// If GitHub does not say it.
const USUAL_INTERVAL: u64 = 5;
const USUAL_CODE: u64 = 900;
/// Longer than a code of GitHub, with room to change it.
const LONGEST_CODE: usize = 16;
/// A key is never used longer than this, whatever GitHub says.
const LONGEST_KEY: u64 = 8 * 60 * 60;

pub const BROKEN: SharingProblem = SharingProblem::Connection(FetchProblem::Broken);

/// Proves to GitHub who sends something. Cannot be printed on purpose.
pub struct Key {
    pub text: String,
    pub lasts: Duration,
}

pub struct Code {
    /// Only for GitHub, to ask for the key.
    pub device: String,
    /// What the person enters.
    pub user: String,
    pub lasts: Duration,
    pub interval: Duration,
}

pub enum KeyAnswer {
    Key(Key),
    /// The person has not entered the code yet. A new interval if GitHub wants
    /// one.
    Wait(Option<Duration>),
}

pub struct Published {
    pub number: u32,
    pub by: String,
}

type Answered<T> = Result<T, SharingProblem>;

#[derive(Deserialize)]
struct Fields {
    error: Option<String>,
    device_code: Option<String>,
    user_code: Option<String>,
    access_token: Option<String>,
    expires_in: Option<u64>,
    interval: Option<u64>,
    number: Option<u32>,
    user: Option<User>,
}

#[derive(Deserialize)]
struct User {
    login: String,
}

fn fields(answer: &[u8]) -> Answered<Fields> {
    serde_json::from_slice(answer).map_err(|_| BROKEN)
}

fn is_good(status: u16) -> bool {
    (200..300).contains(&status)
}

/// GitHub also refuses to sign somebody in with a status that says "good".
fn refused(status: u16) -> SharingProblem {
    SharingProblem::Refused(if is_good(status) { 400 } else { status })
}

fn is_code(text: &str) -> bool {
    let is_usual =
        |letter: u8| letter.is_ascii_uppercase() || letter.is_ascii_digit() || letter == b'-';
    !text.is_empty() && text.len() <= LONGEST_CODE && text.bytes().all(is_usual)
}

/// Goes into a header or a form, so it has only what is meant for them.
fn is_secret(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_TEXT / 2 && text.bytes().all(|it| it.is_ascii_graphic())
}

fn is_name(text: &str) -> bool {
    !text.is_empty() && text.len() <= 100 && text.bytes().all(|it| it.is_ascii_graphic())
}

fn interval(seconds: u64) -> Duration {
    SECOND * seconds.clamp(USUAL_INTERVAL, 60) as u32
}

pub fn code(status: u16, answer: &[u8]) -> Answered<Code> {
    let fields = fields(answer);
    if !is_good(status) || fields.as_ref().is_ok_and(|it| it.error.is_some()) {
        return Err(refused(status));
    }
    let fields = fields?;
    let device = fields.device_code.filter(|text| is_secret(text));
    let user = fields.user_code.filter(|text| is_code(text));
    let seconds = fields.expires_in.unwrap_or(USUAL_CODE).clamp(60, 3600);
    Ok(Code {
        device: device.ok_or(BROKEN)?,
        user: user.ok_or(BROKEN)?,
        lasts: SECOND * seconds as u32,
        interval: interval(fields.interval.unwrap_or(USUAL_INTERVAL)),
    })
}

/// `before` is how long to wait between two questions until now.
pub fn key(status: u16, answer: &[u8], before: Duration) -> Answered<KeyAnswer> {
    if status >= 500 {
        return Err(BROKEN);
    }
    let fields = fields(answer);
    if let Ok(fields) = &fields
        && let Some(error) = &fields.error
    {
        let slower = fields.interval.unwrap_or(before.as_secs() + USUAL_INTERVAL);
        return match error.as_str() {
            "authorization_pending" => Ok(KeyAnswer::Wait(None)),
            "slow_down" => Ok(KeyAnswer::Wait(Some(interval(slower).max(before)))),
            "expired_token" => Err(SharingProblem::TooLate),
            "access_denied" => Err(SharingProblem::Denied),
            _ => Err(refused(status)),
        };
    }
    if !is_good(status) {
        return Err(refused(status));
    }
    let fields = fields?;
    let text = fields.access_token.filter(|text| is_secret(text));
    let seconds = fields.expires_in.unwrap_or(LONGEST_KEY);
    let seconds = seconds.clamp(60, LONGEST_KEY);
    Ok(KeyAnswer::Key(Key {
        text: text.ok_or(BROKEN)?,
        lasts: SECOND * seconds as u32,
    }))
}

pub fn published(status: u16, answer: &[u8]) -> Answered<Published> {
    match status {
        201 => {}
        401 => return Err(SharingProblem::SignedOut),
        500.. => return Err(SharingProblem::Unconfirmed),
        _ => return Err(refused(status)),
    }
    let understood = fields(answer).ok().and_then(|fields| {
        let by = fields.user.map(|user| user.login);
        Some(Published {
            number: fields.number?,
            by: by.filter(|name| is_name(name))?,
        })
    });
    understood.ok_or(SharingProblem::Unconfirmed)
}
