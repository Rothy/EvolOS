//! The Messages format of Anthropic. Claude speaks nothing else, also in
//! Microsoft Foundry.

use alloc::{
    string::{String, ToString},
    vec::Vec,
};
use serde::{Deserialize, de::IgnoredAny};
use serde_json::{Value, json};

use crate::speech::{Piece, Said};

/// Most tokens in an answer, with the thoughts. Every model there allows more.
const MOST_TOKENS: u32 = 32000;
/// Each one costs money and time.
const MOST_SEARCHES: u32 = 6;

pub fn question(model: &str, conversation: &[Said]) -> String {
    // It refuses messages without a word.
    let said = conversation
        .iter()
        .filter(|(_, text)| !text.trim().is_empty());
    let (rules, turns): (Vec<_>, Vec<_>) = said.partition(|(role, _)| *role == "system");
    let messages = turns
        .iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect();
    let mut question = with(model, messages);
    let rules: Vec<&str> = rules.iter().map(|(_, text)| *text).collect();
    if !rules.is_empty() {
        question["system"] = rules.join("\n\n").into();
    }
    question.to_string()
}

fn with(model: &str, messages: Vec<Value>) -> Value {
    json!({
        "model": model,
        "max_tokens": MOST_TOKENS,
        "messages": messages,
        "stream": true,
    })
}

/// A question that Claude may look up on the web, maybe with a photo.
pub fn question_with_eyes(model: &str, text: &str, photo: &[u8]) -> String {
    let mut content = Vec::new();
    if !photo.is_empty() {
        content.push(json!({
            "type": "image",
            "source": {
                "type": "base64",
                "media_type": "image/jpeg",
                "data": base64(photo),
            },
        }));
    }
    content.push(json!({ "type": "text", "text": text }));
    let mut question = with(
        model,
        [json!({ "role": "user", "content": content })].into(),
    );
    // The newer versions of this tool do not work with every host of Foundry.
    question["tools"] = json!([{
        "type": "web_search_20250305",
        "name": "web_search",
        "max_uses": MOST_SEARCHES,
    }]);
    question.to_string()
}

/// As RFC 4648 describes it in section 4.
fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let byte = |index: usize| u32::from(part.get(index).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for index in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * index) & 63) as usize];
            text.push(if index <= part.len() {
                letter.into()
            } else {
                '='
            });
        }
    }
    text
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
    /// It looks for something on the web.
    ServerToolUse,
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
                content_block: Block::Thinking | Block::RedactedThinking | Block::ServerToolUse,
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
    fn a_photo_goes_along_in_letters() {
        for (data, letters) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(data.as_bytes()), letters);
        }
        assert_eq!(base64(&[0xFB, 0xFF]), "+/8=");
        let question = question_with_eyes("claude-sonnet-5-6", "What is it?", b"foo");
        let value: Value = serde_json::from_str(&question).unwrap();
        assert_eq!(value["tools"][0]["name"], "web_search");
        let content = &value["messages"][0]["content"];
        assert_eq!(content[0]["source"]["data"], "Zm9v");
        assert_eq!(content[1]["text"], "What is it?");
        let question = question_with_eyes("claude-sonnet-5-6", "What is it?", b"");
        let value: Value = serde_json::from_str(&question).unwrap();
        assert_eq!(value["messages"][0]["content"].as_array().unwrap().len(), 1);
    }

    /// As in the documentation of Anthropic.
    #[test]
    fn an_answer_with_a_search_is_read() {
        let answer = [
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srvtoolu_1","name":"web_search","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":\"x\"}"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"web_search_tool_result","tool_use_id":"srvtoolu_1","content":[{"type":"web_search_result","title":"A","url":"https://example.com","encrypted_content":"Eq","page_age":null}]}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"text","text":"","citations":[]}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"citations_delta","citation":{"type":"web_search_result_location","url":"https://example.com","title":"A","encrypted_index":"Eo","cited_text":"b"}}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"Found"}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},"usage":{"output_tokens":5}}"#,
            r#"{"type":"message_stop"}"#,
        ]
        .map(event)
        .concat();
        assert_eq!(
            read(&answer, 100),
            ("Found".into(), vec![Piece::End(false)])
        );
        let mut stream = Stream::new(Dialect::Claude);
        assert_eq!(stream.add(answer.as_bytes())[0], Piece::Thinking);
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
