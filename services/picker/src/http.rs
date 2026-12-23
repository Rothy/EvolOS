//! As much HTTP as a server for models needs. Trusts nothing it receives.

use alloc::{format, string::String, vec::Vec};
use core::{mem, net::SocketAddrV4};

const LONGEST_HEAD: usize = 16 << 10;
/// Of the line before each chunk.
const LONGEST_LINE: usize = 256;

pub fn get(server: SocketAddrV4, path: &str) -> Vec<u8> {
    format!(
        "GET {path} HTTP/1.1\r\nHost: {server}\r\nAccept: application/json\r\n\
         Connection: close\r\n\r\n"
    )
    .into_bytes()
}

pub fn post(server: SocketAddrV4, path: &str, json: &str) -> Vec<u8> {
    let length = json.len();
    format!(
        "POST {path} HTTP/1.1\r\nHost: {server}\r\nContent-Type: application/json\r\n\
         Content-Length: {length}\r\nConnection: close\r\n\r\n{json}"
    )
    .into_bytes()
}

/// The answer is not HTTP or not a success.
#[derive(Debug, PartialEq, Eq)]
pub struct Unusable;

enum Step {
    Head(Vec<u8>),
    /// Until the server ends the connection.
    Rest,
    Length(u64),
    ChunkSize(Vec<u8>),
    Chunk(u64),
    ChunkEnd,
    Over,
}

/// Reads an answer in parts of any size.
pub struct Response {
    step: Step,
}

impl Default for Response {
    fn default() -> Response {
        Response {
            step: Step::Head(Vec::new()),
        }
    }
}

impl Response {
    pub fn is_over(&self) -> bool {
        matches!(self.step, Step::Over)
    }

    /// Whether the answer is complete although the connection ended.
    pub fn may_end(&self) -> bool {
        matches!(self.step, Step::Over | Step::Rest)
    }

    /// Returns the part of the content in this data.
    pub fn add(&mut self, mut data: &[u8]) -> Result<Vec<u8>, Unusable> {
        let mut content = Vec::new();
        while !data.is_empty() {
            match &mut self.step {
                Step::Head(head) => {
                    let old = head.len();
                    head.extend_from_slice(data);
                    let from = old.saturating_sub(3);
                    let Some(end) = find(&head[from..], b"\r\n\r\n") else {
                        if head.len() > LONGEST_HEAD {
                            return Err(Unusable);
                        }
                        break;
                    };
                    let end = from + end;
                    let step = read_head(&head[..end])?;
                    data = &data[end + 4 - old..];
                    self.step = step;
                }
                Step::Rest => {
                    content.extend_from_slice(data);
                    break;
                }
                Step::Length(left) | Step::Chunk(left) => {
                    let count = data.len().min(usize::try_from(*left).unwrap_or(usize::MAX));
                    content.extend_from_slice(&data[..count]);
                    data = &data[count..];
                    *left -= count as u64;
                    if *left == 0 {
                        self.step = match self.step {
                            Step::Chunk(_) => Step::ChunkEnd,
                            _ => Step::Over,
                        };
                    }
                }
                Step::ChunkEnd => {
                    if !matches!(data[0], b'\r' | b'\n') {
                        return Err(Unusable);
                    }
                    if data[0] == b'\n' {
                        self.step = Step::ChunkSize(Vec::new());
                    }
                    data = &data[1..];
                }
                Step::ChunkSize(line) => {
                    let byte = data[0];
                    data = &data[1..];
                    if byte != b'\n' {
                        line.push(byte);
                        if line.len() > LONGEST_LINE {
                            return Err(Unusable);
                        }
                        continue;
                    }
                    self.step = match chunk_size(&mem::take(line)).ok_or(Unusable)? {
                        // Whatever follows is not content any more.
                        0 => Step::Over,
                        size => Step::Chunk(size),
                    };
                }
                Step::Over => break,
            }
        }
        Ok(content)
    }
}

fn find(data: &[u8], wanted: &[u8]) -> Option<usize> {
    data.windows(wanted.len()).position(|part| part == wanted)
}

fn chunk_size(line: &[u8]) -> Option<u64> {
    let line = core::str::from_utf8(line).ok()?;
    let size = line.split(';').next()?.trim();
    // It also takes a sign, which no size has.
    let is_plain = size.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_plain.then(|| u64::from_str_radix(size, 16).ok())?
}

fn read_head(head: &[u8]) -> Result<Step, Unusable> {
    let head = String::from_utf8_lossy(head);
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let is_http = first.next().is_some_and(|name| name.starts_with("HTTP/1."));
    let status = first.next().unwrap_or_default();
    if !is_http {
        return Err(Unusable);
    }
    if status.len() == 3 && status.starts_with('1') {
        return Ok(Step::Head(Vec::new()));
    }
    if status != "200" {
        return Err(Unusable);
    }
    let mut step = Step::Rest;
    for (name, value) in lines.filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if !value.eq_ignore_ascii_case("chunked") {
                return Err(Unusable);
            }
            return Ok(Step::ChunkSize(Vec::new()));
        }
        if name.eq_ignore_ascii_case("content-length") {
            step = match value.parse().map_err(|_| Unusable)? {
                0 => Step::Over,
                length => Step::Length(length),
            };
        }
    }
    Ok(step)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHUNKED: &str = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                           5\r\nHello\r\nA;x=y\r\n, you\r\nall\r\n0\r\n\r\n";

    /// The content if the data comes in parts of this size, and whether it is
    /// complete.
    fn read(answer: &str, size: usize) -> Result<(String, bool), Unusable> {
        let mut response = Response::default();
        let mut content = Vec::new();
        for part in answer.as_bytes().chunks(size) {
            content.extend(response.add(part)?);
        }
        Ok((String::from_utf8(content).unwrap(), response.is_over()))
    }

    #[test]
    fn questions_name_the_server_and_the_length() {
        let server = "192.168.1.30:11434".parse().unwrap();
        let question = String::from_utf8(get(server, "/v1/models")).unwrap();
        assert!(question.starts_with("GET /v1/models HTTP/1.1\r\nHost: 192.168.1.30:11434\r\n"));
        assert!(question.ends_with("\r\n\r\n"));
        let question = String::from_utf8(post(server, "/x", "{\"a\":\"ä\"}")).unwrap();
        assert!(question.contains("\r\nContent-Length: 10\r\n"));
        assert!(question.ends_with("\r\n\r\n{\"a\":\"ä\"}"));
    }

    #[test]
    fn answers_may_be_cut_anywhere() {
        let length = "HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nHello and more";
        let first = "HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nHi";
        let rest = "HTTP/1.0 200 OK\r\nServer: x\r\n\r\nHello";
        let empty = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
        for size in 1..=CHUNKED.len() {
            for (answer, content, is_over) in [
                (CHUNKED, "Hello, you\r\nall", true),
                (length, "Hello", true),
                (first, "Hi", true),
                (rest, "Hello", false),
                (empty, "", true),
            ] {
                assert_eq!(read(answer, size), Ok((content.into(), is_over)), "{size}");
            }
        }
    }

    #[test]
    fn only_an_answer_without_length_may_simply_end() {
        for (answer, may_end) in [
            ("HTTP/1.1 200 OK\r\n\r\nHel", true),
            ("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nHel", false),
            (&CHUNKED[..60], false),
            (CHUNKED, true),
            ("HTTP/1.1 20", false),
            ("", false),
        ] {
            let mut response = Response::default();
            response.add(answer.as_bytes()).unwrap();
            assert_eq!(response.may_end(), may_end, "{answer}");
        }
    }

    #[test]
    fn everything_else_is_refused() {
        let long = format!("HTTP/1.1 200 OK\r\nX: {}", "x".repeat(LONGEST_HEAD));
        let chunk = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        for answer in [
            "SSH-2.0-OpenSSH\r\n\r\n",
            "HTTP/1.1 404 Not Found\r\n\r\n",
            "HTTP/1.1 302 Found\r\nLocation: http://203.0.113.7\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
            &long,
            &format!("{chunk}xyz\r\n"),
            &format!("{chunk}-5\r\n"),
            &format!("{chunk}+5\r\n"),
            &format!("{chunk}FFFFFFFFFFFFFFFFFF\r\n"),
            &format!("{chunk}1\r\nabc"),
            &format!("{chunk}{}", "0".repeat(1000)),
        ] {
            assert_eq!(read(answer, 700), Err(Unusable), "{answer}");
        }
    }

    #[test]
    fn a_huge_length_does_no_harm() {
        let answer = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\nabc", u64::MAX);
        assert_eq!(read(&answer, 9), Ok(("abc".into(), false)));
    }
}
