//! The format of OpenAI, which nearly every server for models speaks.

use alloc::{
    borrow::ToOwned,
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::MAX_MODEL_NAME;
use serde::{Deserialize, de::IgnoredAny};
use serde_json::json;

pub const MODELS: &str = "/v1/models";
pub const CHAT: &str = "/v1/chat/completions";

const MOST_MODELS: usize = 32;
/// Reading a line can take many times its length in memory.
const LONGEST_LINE: usize = 64 << 10;

/// Names of models that can chat, or `None` if this is no list of models.
pub fn models(answer: &[u8]) -> Option<Vec<String>> {
    #[derive(Deserialize)]
    struct List {
        data: Vec<Entry>,
    }
    #[derive(Deserialize)]
    struct Entry {
        id: String,
    }
    let list: List = serde_json::from_slice(answer).ok()?;
    let names = list.data.into_iter().map(|entry| entry.id);
    let is_usable = |name: &String| {
        let length = 1..=MAX_MODEL_NAME;
        length.contains(&name.len())
            && !name.contains(char::is_control)
            // They turn text into numbers and cannot answer.
            && !name.to_lowercase().contains("embed")
    };
    Some(names.filter(is_usable).take(MOST_MODELS).collect())
}

/// One message of a conversation: who said it, and the text.
pub type Said<'a> = (&'static str, &'a str);

/// With a schema, the server lets the model write only JSON of this form.
pub fn question(model: &str, conversation: &[Said], schema: Option<&str>) -> String {
    let messages: Vec<_> = conversation
        .iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect();
    let text = json!({ "model": model, "messages": messages, "stream": true }).to_string();
    let Some(schema) = schema else {
        return text;
    };
    // The schema stays text, because its parts would lose their order.
    let start = text.strip_suffix('}').unwrap_or(&text);
    format!(
        r#"{start},"response_format":{{"type":"json_schema","json_schema":{{"name":"view","strict":true,"schema":{schema}}}}}}}"#
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    /// The model thinks. Nobody sees what.
    Thinking,
    /// The answer is over. `true` if it became too long for the server.
    End(bool),
    Failed,
}

#[derive(Deserialize)]
struct Event {
    #[serde(default)]
    choices: Vec<Choice>,
    error: Option<IgnoredAny>,
}

#[derive(Deserialize)]
struct Choice {
    #[serde(default)]
    delta: Delta,
    finish_reason: Option<String>,
}

#[derive(Default, Deserialize)]
struct Delta {
    content: Option<Content>,
    reasoning: Option<IgnoredAny>,
    reasoning_content: Option<IgnoredAny>,
}

/// Models of Mistral that think send lists instead of text.
#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
    Text(String),
    Parts(Vec<Part>),
}

#[derive(Deserialize)]
struct Part {
    #[serde(rename = "type")]
    kind: String,
    text: Option<String>,
}

impl Content {
    fn has_thoughts(&self) -> bool {
        matches!(self, Content::Parts(parts) if parts.iter().any(|part| part.kind == "thinking"))
    }

    fn text(self) -> String {
        let parts = match self {
            Content::Text(text) => return text,
            Content::Parts(parts) => parts,
        };
        let texts = parts.into_iter().filter(|part| part.kind == "text");
        texts.filter_map(|part| part.text).collect()
    }
}

/// Reads an answer while it is being written.
#[derive(Default)]
pub struct Stream {
    line: Vec<u8>,
    thoughts: Thoughts,
    has_ended: bool,
    is_cut: bool,
}

impl Stream {
    /// The end of an answer whose connection is over, if it is complete.
    pub fn end(&self) -> Option<Piece> {
        self.has_ended.then_some(Piece::End(self.is_cut))
    }

    /// Nothing follows after [`Piece::End`] or [`Piece::Failed`].
    pub fn add(&mut self, data: &[u8]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for part in data.split_inclusive(|byte| *byte == b'\n') {
            self.line.extend_from_slice(part);
            if self.line.len() > LONGEST_LINE {
                pieces.push(Piece::Failed);
                return pieces;
            }
            if part.ends_with(b"\n") {
                let line = core::mem::take(&mut self.line);
                pieces.extend(self.read(&line));
                if matches!(pieces.last(), Some(Piece::End(_) | Piece::Failed)) {
                    return pieces;
                }
            }
        }
        pieces
    }

    fn read(&mut self, line: &[u8]) -> Option<Piece> {
        let line = line.trim_ascii();
        // Everything else are empty lines, comments and names of events.
        let data = line.strip_prefix(b"data:")?.trim_ascii();
        if data == b"[DONE]" {
            return Some(Piece::End(self.is_cut));
        }
        let Ok(event) = serde_json::from_slice::<Event>(data) else {
            return Some(Piece::Failed);
        };
        if event.error.is_some() {
            return Some(Piece::Failed);
        }
        let choice = event.choices.into_iter().next()?;
        self.has_ended |= choice.finish_reason.is_some();
        self.is_cut |= choice.finish_reason.as_deref() == Some("length");
        let Delta {
            content,
            reasoning,
            reasoning_content,
        } = choice.delta;
        let thinks = reasoning.is_some()
            || reasoning_content.is_some()
            || content.as_ref().is_some_and(Content::has_thoughts);
        let content = content.map(Content::text).unwrap_or_default();
        let text = self.thoughts.leave_out(&content);
        if !text.is_empty() {
            return Some(Piece::Text(text));
        }
        let thinks = thinks || matches!(self.thoughts, Thoughts::Thinking(_));
        thinks.then_some(Piece::Thinking)
    }
}

/// Some servers put what a model thinks in front of its answer.
#[derive(Default)]
enum Thoughts {
    #[default]
    Unknown,
    /// The text so far, which is not over yet.
    Start(String),
    Thinking(String),
    /// Between the thoughts and the answer.
    Space,
    Over,
}

impl Thoughts {
    fn leave_out(&mut self, text: &str) -> String {
        const BEGIN: &str = "<think>";
        const END: &str = "</think>";
        let start = match self {
            Thoughts::Over => return text.to_owned(),
            Thoughts::Unknown => String::new(),
            Thoughts::Start(start) | Thoughts::Thinking(start) => core::mem::take(start),
            Thoughts::Space => {
                let text = text.trim_start();
                if !text.is_empty() {
                    *self = Thoughts::Over;
                }
                return text.to_owned();
            }
        };
        let is_thinking = matches!(self, Thoughts::Thinking(_));
        let all = start + text;
        if !is_thinking {
            let trimmed = all.trim_start();
            if BEGIN.starts_with(trimmed) && trimmed != BEGIN {
                *self = Thoughts::Start(trimmed.to_owned());
                return String::new();
            }
            if !trimmed.starts_with(BEGIN) {
                *self = Thoughts::Over;
                return trimmed.to_owned();
            }
        }
        if let Some((_, answer)) = all.split_once(END) {
            *self = Thoughts::Space;
            let answer = answer.to_owned();
            return self.leave_out(&answer);
        }
        // Only the last letters can be the start of the end.
        let mut keep = all.len().saturating_sub(END.len());
        while !all.is_char_boundary(keep) {
            keep -= 1;
        }
        *self = Thoughts::Thinking(all[keep..].to_string());
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn event(text: &str) -> String {
        let delta = json!({ "choices": [{ "index": 0, "delta": { "content": text } }] });
        format!("data: {delta}\n\n")
    }

    /// The text if the answer comes in parts of this size, and its end.
    fn read(answer: &str, size: usize) -> (String, Vec<Piece>) {
        let mut stream = Stream::default();
        let mut text = String::new();
        let mut rest = Vec::new();
        for part in answer.as_bytes().chunks(size) {
            for piece in stream.add(part) {
                match piece {
                    Piece::Text(more) => text += &more,
                    Piece::Thinking => {}
                    other => rest.push(other),
                }
            }
        }
        (text, rest)
    }

    #[test]
    fn the_list_of_ollama_is_understood() {
        let list = br#"{"object":"list","data":[
            {"id":"gemma3:4b","object":"model","created":1,"owned_by":"library"},
            {"id":"nomic-embed-text:latest"},{"id":""},{"id":"a\nb"},{"id":"qwen3:30b"}]}"#;
        assert_eq!(models(list).unwrap(), ["gemma3:4b", "qwen3:30b"]);
        assert_eq!(models(br#"{"data":[]}"#), Some(vec![]));
        let long = json!({ "data": [{ "id": "x".repeat(MAX_MODEL_NAME + 1) }] });
        assert_eq!(models(long.to_string().as_bytes()), Some(vec![]));
        for other in ["", "<html>", "[]", "{}", r#"{"data":[1]}"#] {
            assert_eq!(models(other.as_bytes()), None, "{other}");
        }
        let many = json!({ "data": vec![json!({ "id": "x" }); 1000] });
        let names = models(many.to_string().as_bytes()).unwrap();
        assert_eq!(names.len(), MOST_MODELS);
    }

    #[test]
    fn a_question_is_valid_json() {
        let said = [("system", "Be \"nice\"\n"), ("user", "Hi")];
        let text = question("gemma3:4b", &said, None);
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["model"], "gemma3:4b");
        assert_eq!(value["stream"], true);
        assert_eq!(value["messages"][0]["content"], "Be \"nice\"\n");
        assert_eq!(value["messages"][1]["role"], "user");
        assert!(value.get("response_format").is_none());
    }

    #[test]
    fn a_schema_keeps_its_order() {
        let schema = r#"{"z":1,"a":2}"#;
        let text = question("x", &[("user", "Hi")], Some(schema));
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["messages"][0]["content"], "Hi");
        let format = &value["response_format"];
        assert_eq!(format["type"], "json_schema");
        assert_eq!(format["json_schema"]["schema"]["a"], 2);
        assert!(text.contains(schema));
    }

    #[test]
    fn an_answer_may_be_cut_anywhere() {
        let answer = format!(
            ": hello\n\ndata: {}\r\n\r\n{}{}{}data: [DONE]\n\n",
            r#"{"choices":[{"delta":{"role":"assistant","content":""}}]}"#,
            event("Grüße"),
            event(" to you"),
            r#"data: {"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"total_tokens":9}}
"#,
        );
        for size in 1..answer.len() {
            let expected = ("Grüße to you".to_string(), vec![Piece::End(false)]);
            assert_eq!(read(&answer, size), expected, "{size}");
        }
    }

    #[test]
    fn a_cut_answer_and_errors_are_recognized() {
        let cut = r#"data: {"choices":[{"delta":{"content":"a"},"finish_reason":"length"}]}
data: [DONE]
"#;
        assert_eq!(read(cut, 9), ("a".into(), vec![Piece::End(true)]));
        for failed in [
            "data: {\"error\":{\"message\":\"no memory\"}}\n",
            "data: <html>\n",
            &"x".repeat(LONGEST_LINE + 1),
        ] {
            assert_eq!(read(failed, usize::MAX).1, [Piece::Failed]);
        }
        let quiet =
            "data: {\"choices\":[]}\ndata: {\"choices\":[{\"delta\":{\"reasoning\":\"x\"}}]}\n";
        assert_eq!(read(quiet, 7), (String::new(), vec![]));
    }

    #[test]
    fn a_model_that_thinks_shows_it() {
        let delta = |delta: serde_json::Value| {
            let event = json!({ "choices": [{ "delta": delta }] });
            format!(
                "data: {event}
"
            )
        };
        for thought in [
            json!({ "reasoning": "Hm" }),
            json!({ "content": "", "reasoning_content": "Hm" }),
            json!({ "content": [{ "type": "thinking", "thinking": [] }] }),
            json!({ "content": "<think>Hm" }),
        ] {
            let pieces = Stream::default().add(delta(thought.clone()).as_bytes());
            assert_eq!(pieces, [Piece::Thinking], "{thought}");
        }
        for other in [
            json!({ "content": "", "reasoning": null }),
            json!({ "role": "assistant" }),
        ] {
            let pieces = Stream::default().add(delta(other.clone()).as_bytes());
            assert_eq!(pieces, [], "{other}");
        }
    }

    #[test]
    fn nothing_counts_after_the_end_or_an_error() {
        for (last, end) in [
            ("data: [DONE]\n", Piece::End(false)),
            ("data: {\"error\":1}\n", Piece::Failed),
        ] {
            let answer = event("a") + last + &event("b") + "data: [DONE]\n";
            assert_eq!(read(&answer, usize::MAX), ("a".into(), vec![end]));
        }
    }

    #[test]
    fn endless_space_is_not_kept() {
        let mut stream = Stream::default();
        for _ in 0..1000 {
            assert_eq!(stream.add(event("  \n ").as_bytes()), []);
        }
        assert!(matches!(&stream.thoughts, Thoughts::Start(text) if text.is_empty()));
        let answer = stream.add(event(" Yes").as_bytes());
        assert_eq!(answer, [Piece::Text("Yes".into())]);
    }

    /// As `mistral-5-nano` sent it on 2026-12-26, without what nobody reads.
    #[test]
    fn thoughts_in_lists_are_left_out() {
        let deltas = [
            r#"{"role":"assistant","content":""}"#,
            r#"{"content":[{"type":"thinking","thinking":[{"type":"text","text":"I need respond to"}]}]}"#,
            r#"{"content":[{"type":"thinking","thinking":[{"type":"text","text":". Ensure no extra."}]},{"type":"text","text":"Hi there"}]}"#,
            r#"{"content":", friend!"}"#,
            r#"{"content":null}"#,
            r#"{"content":[{"type":"reference","reference_ids":[1]}]}"#,
        ];
        let events = deltas.map(|delta| {
            let event = format!(r#"{{"index":0,"delta":{delta},"finish_reason":null}}"#);
            format!("data: {{\"choices\":[{event}],\"p\":\"abc\"}}\n\n")
        });
        let answer = events.concat() + "data: [DONE]\n\n";
        let expected = ("Hi there, friend!".into(), vec![Piece::End(false)]);
        assert_eq!(read(&answer, 60), expected);
        let other = r#"data: {"choices":[{"delta":{"content":7}}]}"#.to_owned() + "\n";
        assert_eq!(read(&other, 60).1, [Piece::Failed]);
    }

    #[test]
    fn thoughts_are_left_out() {
        for (text, expected) in [
            ("<think>Hm, ä 1 < 2</think>\n\nYes", "Yes"),
            (
                "\n<think>\n\n</think>\n\nYes, a <think> tag",
                "Yes, a <think> tag",
            ),
            ("Yes <think>no</think>", "Yes <think>no</think>"),
            ("<thinking is hard>", "<thinking is hard>"),
            ("\nYes", "Yes"),
            ("<think>never ends", ""),
        ] {
            for size in 1..=text.len() {
                let letters: Vec<char> = text.chars().collect();
                let parts = letters
                    .chunks(size)
                    .map(|part| part.iter().collect::<String>());
                let answer: String = parts.map(|part| event(&part)).collect();
                assert_eq!(read(&answer, 50).0, expected, "{size}");
            }
        }
    }
}
