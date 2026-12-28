//! The Messages format of Anthropic. Claude speaks nothing else, also in
//! Microsoft Foundry.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use serde::{Deserialize, de::IgnoredAny};
use serde_json::json;

use crate::speech::{Piece, Said};

/// Most tokens in an answer, with the thoughts. Every model there allows more.
const MOST_TOKENS: u32 = 32000;

pub fn question(model: &str, conversation: &[Said]) -> String {
    // It refuses messages without a word.
    let said = conversation
        .iter()
        .filter(|(_, text)| !text.trim().is_empty());
    let (rules, turns): (Vec<_>, Vec<_>) = said.partition(|(role, _)| *role == "system");
    let messages: Vec<_> = turns
        .iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect();
    let mut question = json!({
        "model": model,
        "max_tokens": MOST_TOKENS,
        "messages": messages,
        "stream": true,
    });
    let rules: Vec<&str> = rules.iter().map(|(_, text)| *text).collect();
    if !rules.is_empty() {
        question["system"] = rules.join("\n\n").into();
    }
    question.to_string()
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Event {
    ContentBlockStart {
        content_block: Block,
    },
    ContentBlockDelta {
        delta: Delta,
    },
    MessageDelta {
        delta: Reason,
    },
    MessageStop,
    Error {
        #[serde(rename = "error")]
        _error: IgnoredAny,
    },
    /// Such as `message_start` and `ping`. More can come with time.
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Block {
    Text {
        text: String,
    },
    Thinking,
    RedactedThinking,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Delta {
    #[serde(rename = "text_delta")]
    Text { text: String },
    #[serde(rename = "thinking_delta")]
    Thinking,
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Reason {
    stop_reason: Option<String>,
}

/// What came of an answer so far.
#[derive(Default)]
pub struct Reader {
    has_ended: bool,
    is_cut: bool,
}

impl Reader {
    /// The end of an answer whose connection is over, if it is complete.
    pub fn end(&self) -> Option<Piece> {
        self.has_ended.then_some(Piece::End(self.is_cut))
    }

    /// Reads the data of one event.
    pub fn read(&mut self, data: &[u8]) -> Option<Piece> {
        let Ok(event) = serde_json::from_slice::<Event>(data) else {
            return Some(Piece::Failed);
        };
        match event {
            Event::ContentBlockStart {
                content_block: Block::Text { text },
            }
            | Event::ContentBlockDelta {
                delta: Delta::Text { text },
            } => (!text.is_empty()).then_some(Piece::Text(text)),
            Event::ContentBlockStart {
                content_block: Block::Thinking | Block::RedactedThinking,
            }
            | Event::ContentBlockDelta {
                delta: Delta::Thinking,
            } => Some(Piece::Thinking),
            Event::MessageDelta { delta } => {
                let reason = delta.stop_reason?;
                if reason == "refusal" {
                    return Some(Piece::Failed);
                }
                self.has_ended = true;
                self.is_cut =
                    ["max_tokens", "model_context_window_exceeded"].contains(&reason.as_str());
                None
            }
            Event::MessageStop => Some(Piece::End(self.is_cut)),
            Event::Error { .. } => Some(Piece::Failed),
            Event::ContentBlockStart { .. } | Event::ContentBlockDelta { .. } | Event::Other => {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::{Dialect, Stream, tests};
    use alloc::{format, vec};
    use serde_json::Value;

    fn read(answer: &str, size: usize) -> (String, Vec<Piece>) {
        tests::read(Dialect::Claude, answer, size)
    }

    fn event(data: &str) -> String {
        let value: Value = serde_json::from_str(data).unwrap();
        let name = value["type"].as_str().unwrap();
        format!("event: {name}\ndata: {data}\n\n")
    }

    /// As in the documentation of Anthropic.
    fn answer(reason: &str) -> String {
        [
            r#"{"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[],"model":"claude-opus-5-6","stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":25,"output_tokens":1}}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}"#,
            r#"{"type":"ping"}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"Hm"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"EqQB"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Grüße"}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":" to you"}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"something_new","index":1}"#,
            &format!(r#"{{"type":"message_delta","delta":{{"stop_reason":"{reason}","stop_sequence":null}},"usage":{{"output_tokens":15}}}}"#),
            r#"{"type":"message_stop"}"#,
        ]
        .map(event)
        .concat()
    }

    #[test]
    fn a_question_has_the_form_claude_wants() {
        let said = [
            ("system", "Be \"nice\"\n"),
            ("user", "Hi"),
            ("assistant", " \n"),
            ("assistant", "Hello"),
            ("user", "And?"),
        ];
        let value: Value = serde_json::from_str(&question("claude-opus-5-6", &said)).unwrap();
        let expected = json!({
            "model": "claude-opus-5-6",
            "max_tokens": MOST_TOKENS,
            "stream": true,
            "system": "Be \"nice\"\n",
            "messages": [
                { "role": "user", "content": "Hi" },
                { "role": "assistant", "content": "Hello" },
                { "role": "user", "content": "And?" },
            ],
        });
        assert_eq!(value, expected);
        let value: Value = serde_json::from_str(&question("x", &[("user", "Hi")])).unwrap();
        assert!(value.get("system").is_none());
    }

    #[test]
    fn an_answer_may_be_cut_anywhere() {
        let answer = answer("end_turn");
        for size in 1..answer.len() {
            let expected = ("Grüße to you".to_string(), vec![Piece::End(false)]);
            assert_eq!(read(&answer, size), expected, "{size}");
        }
        let mut stream = Stream::new(Dialect::Claude);
        assert_eq!(stream.end(), None);
        let start = answer.find("event: message_stop").unwrap();
        let pieces = stream.add(&answer.as_bytes()[..start]);
        assert_eq!(pieces[..2], [Piece::Thinking, Piece::Thinking]);
        assert_eq!(stream.end(), Some(Piece::End(false)));
    }

    #[test]
    fn the_reason_for_the_end_counts() {
        for (reason, end) in [
            ("stop_sequence", Piece::End(false)),
            ("max_tokens", Piece::End(true)),
            ("model_context_window_exceeded", Piece::End(true)),
            ("refusal", Piece::Failed),
        ] {
            assert_eq!(read(&answer(reason), 50).1, [end], "{reason}");
        }
    }

    #[test]
    fn errors_are_recognized() {
        let overloaded =
            r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#;
        let failed = [event(overloaded), "data: <html>\n".into()];
        for failed in failed {
            assert_eq!(read(&failed, 9).1, [Piece::Failed]);
        }
    }
}
