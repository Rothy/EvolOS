//! How a question is written for a model, and how its answer is read while it
//! is being written.

use alloc::{string::String, vec::Vec};
use evolos_protocol::{Cloud, Server};

use crate::{claude, openai};

/// Reading a line can take many times its length in memory.
const LONGEST_LINE: usize = 64 << 10;

/// One message of a conversation: who said it, and the text.
pub type Said<'a> = (&'static str, &'a str);

/// What a server understands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    OpenAi,
    Claude,
}

impl Dialect {
    pub fn of(server: Server) -> Self {
        match server {
            Server::Cloud(Cloud::Claude) => Dialect::Claude,
            Server::Computer(_) | Server::Cloud(Cloud::Mistral | Cloud::Foundry) => Dialect::OpenAi,
        }
    }

    /// With a schema, the server lets the model write only JSON of this form.
    /// Claude gets none, the instructions name the form.
    pub fn question(self, model: &str, conversation: &[Said], schema: Option<&str>) -> String {
        match self {
            Dialect::OpenAi => openai::question(model, conversation, schema),
            Dialect::Claude => claude::question(model, conversation),
        }
    }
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

/// Reads an answer while it is being written.
pub struct Stream {
    line: Vec<u8>,
    /// The rest of this line does not matter.
    skips: bool,
    reader: Reader,
}

enum Reader {
    OpenAi(openai::Reader),
    Claude(claude::Reader),
}

impl Stream {
    pub fn new(dialect: Dialect) -> Self {
        let reader = match dialect {
            Dialect::OpenAi => Reader::OpenAi(openai::Reader::default()),
            Dialect::Claude => Reader::Claude(claude::Reader::default()),
        };
        Stream {
            line: Vec::new(),
            skips: false,
            reader,
        }
    }

    /// The end of an answer whose connection is over, if it is complete.
    pub fn end(&self) -> Option<Piece> {
        match &self.reader {
            Reader::OpenAi(reader) => reader.end(),
            Reader::Claude(reader) => reader.end(),
        }
    }

    /// Nothing follows after [`Piece::End`] or [`Piece::Failed`].
    pub fn add(&mut self, data: &[u8]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        for part in data.split_inclusive(|byte| *byte == b'\n') {
            if self.skips {
                self.skips = !part.ends_with(b"\n");
                continue;
            }
            self.line.extend_from_slice(part);
            if self.line.len() > LONGEST_LINE {
                // Claude sends what it found on the web in one line.
                if matches!(self.reader, Reader::Claude(_)) {
                    self.line = Vec::new();
                    self.skips = !part.ends_with(b"\n");
                    continue;
                }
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
        match &mut self.reader {
            Reader::OpenAi(reader) => reader.read(data),
            Reader::Claude(reader) => reader.read(data),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use alloc::format;

    /// The text if the answer comes in parts of this size, and its end.
    pub fn read(dialect: Dialect, answer: &str, size: usize) -> (String, Vec<Piece>) {
        let mut stream = Stream::new(dialect);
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
    fn a_line_without_an_end_is_refused() {
        let long = "x".repeat(LONGEST_LINE + 1);
        assert_eq!(read(Dialect::OpenAi, &long, 1000).1, [Piece::Failed]);
    }

    #[test]
    fn what_claude_found_on_the_web_may_be_long() {
        let found = "x".repeat(LONGEST_LINE * 2);
        let delta = r#"{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}"#;
        let answer = format!("data: {found}\ndata: {delta}\ndata: {{\"type\":\"message_stop\"}}\n");
        for size in [1000, LONGEST_LINE, answer.len()] {
            let expected = ("Hi".into(), [Piece::End(false)].into());
            assert_eq!(read(Dialect::Claude, &answer, size), expected);
        }
    }
}
