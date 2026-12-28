//! Just enough of HTTP/1.1 (RFC 9112) to fetch a file and to read an answer.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};
use evolos_protocol::{MAX_KIND, MAX_TEXT, is_cloud};

const MOST_HEAD: usize = 16 << 10;
/// Bytes in the line before a chunk, with everything that nobody needs.
const MOST_CHUNK_LINE: usize = 256;
/// Bytes in the fields after the last chunk.
const MOST_TRAILER: usize = 4 << 10;

/// An address such as `https://github.com/Rothy/EvolOS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub server: String,
    pub path: String,
}

impl Place {
    /// Only encrypted, only the usual port, nothing that could change the
    /// request, and no server that takes keys.
    pub fn parse(address: &str) -> Option<Self> {
        let rest = address.strip_prefix("https://")?;
        let (server, path) = match rest.find('/') {
            Some(slash) => rest.split_at(slash),
            None => (rest, "/"),
        };
        let is_name = |letter: u8| letter.is_ascii_alphanumeric() || b".-".contains(&letter);
        let is_good = !server.is_empty()
            && server.bytes().all(is_name)
            && path.bytes().all(|letter| letter.is_ascii_graphic());
        let path = path.split('#').next()?;
        let server = server.to_ascii_lowercase();
        (is_good && !is_cloud(server.trim_end_matches('.'))).then(|| Place {
            server,
            path: path.to_string(),
        })
    }

    /// The whole address behind one that a server gives, which can leave out
    /// what stays the same.
    fn towards(&self, address: &str) -> Option<String> {
        let Place { server, path } = self;
        let path = path.split('?').next()?;
        let address = if address.contains("://") {
            address.into()
        } else if address.starts_with("//") {
            format!("https:{address}")
        } else if address.starts_with('/') {
            format!("https://{server}{address}")
        } else if address.starts_with('?') {
            format!("https://{server}{path}{address}")
        } else {
            let (folder, _) = path.rsplit_once('/')?;
            format!("https://{server}{folder}/{address}")
        };
        let is_good =
            address.len() <= MAX_TEXT && address.bytes().all(|letter| letter.is_ascii_graphic());
        is_good.then_some(address)
    }

    /// Asks for the file without its first `start` bytes.
    pub fn request(&self, start: u64) -> String {
        let Place { server, path } = self;
        let range = match start {
            0 => String::new(),
            _ => format!("Range: bytes={start}-\r\n"),
        };
        format!(
            "GET {path} HTTP/1.1\r\nHost: {server}\r\nUser-Agent: EvolOS\r\n\
             Accept-Encoding: identity\r\n{range}Connection: close\r\n\r\n"
        )
    }
}

/// What a request for a web page carries besides the address.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Load {
    /// Empty if there is no content.
    pub kind: String,
    pub origin: String,
    pub cookies: String,
    pub content: Vec<u8>,
}

impl Load {
    pub fn has_content(&self) -> bool {
        !self.kind.is_empty()
    }

    /// `None` if a part could change the request.
    pub fn request(&self, place: &Place) -> Option<Vec<u8>> {
        let is_line = |text: &str| !text.chars().any(char::is_control);
        let is_told = self.has_content() || self.content.is_empty();
        if !(is_told && is_line(&self.kind) && is_line(&self.origin) && is_line(&self.cookies)) {
            return None;
        }
        let Place { server, path } = place;
        let method = if self.has_content() { "POST" } else { "GET" };
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {server}\r\nUser-Agent: EvolOS\r\n\
             Accept-Encoding: identity\r\n"
        );
        if !self.cookies.is_empty() {
            request += &format!("Cookie: {}\r\n", self.cookies);
        }
        if self.has_content() {
            if !self.origin.is_empty() {
                request += &format!("Origin: {}\r\n", self.origin);
            }
            let (kind, size) = (&self.kind, self.content.len());
            request += &format!("Content-Type: {kind}\r\nContent-Length: {size}\r\n");
        }
        request += "Connection: close\r\n\r\n";
        let mut request = request.into_bytes();
        request.extend_from_slice(&self.content);
        Some(request)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    /// So many bytes follow, from this place in the file to its end.
    File {
        start: u64,
        size: usize,
    },
    /// It is somewhere else.
    Moved(Place),
    Refused(u16),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Malformed;

/// Status, fields and where the body begins.
struct Start<'a> {
    status: u16,
    fields: Vec<(&'a str, &'a str)>,
    end: usize,
}

impl<'a> Start<'a> {
    /// `None` if more has to come first.
    fn read(answer: &'a [u8]) -> Result<Option<Self>, Malformed> {
        const END: &[u8] = b"\r\n\r\n";
        let Some(end) = answer.windows(END.len()).position(|part| part == END) else {
            return if answer.len() > MOST_HEAD {
                Err(Malformed)
            } else {
                Ok(None)
            };
        };
        let text = core::str::from_utf8(&answer[..end]).map_err(|_| Malformed)?;
        let mut lines = text.split("\r\n");
        let status = lines.next().and_then(status).ok_or(Malformed)?;
        let fields = lines
            .map(|line| line.split_once(':').ok_or(Malformed))
            .collect::<Result<_, _>>()?;
        let end = end + END.len();
        Ok(Some(Start {
            status,
            fields,
            end,
        }))
    }

    fn field(&self, name: &str) -> Result<Option<&'a str>, Malformed> {
        let mut all = self
            .fields
            .iter()
            .filter(|(one, _)| one.eq_ignore_ascii_case(name));
        match (all.next(), all.next()) {
            (Some((_, value)), None) => Ok(Some(value.trim())),
            (None, _) => Ok(None),
            _ => Err(Malformed),
        }
    }

    /// Nobody asked for a packed answer.
    fn is_packed(&self) -> Result<bool, Malformed> {
        let encoding = self.field("content-encoding")?;
        Ok(encoding.is_some_and(|encoding| !encoding.eq_ignore_ascii_case("identity")))
    }

    fn size(&self) -> Result<Option<usize>, Malformed> {
        let Some(size) = self.field("content-length")? else {
            return Ok(None);
        };
        if !size.bytes().all(|digit| digit.is_ascii_digit()) {
            return Err(Malformed);
        }
        size.parse().map(Some).map_err(|_| Malformed)
    }

    /// How the body comes, with at most so many bytes. `None` if the server did
    /// not say how much follows.
    fn body(&self, most: usize) -> Result<Option<Body>, Malformed> {
        if self.is_packed()? {
            return Err(Malformed);
        }
        match (self.size()?, self.field("transfer-encoding")?) {
            (Some(size), None) if size <= most => Ok(Some(Body::Sized { left: size })),
            (None, Some(coding)) if coding.eq_ignore_ascii_case("chunked") => {
                Ok(Some(Body::Chunked(Chunks::new(most))))
            }
            (None, None) if self.status == 204 => Ok(Some(Body::Sized { left: 0 })),
            (None, None) => Ok(None),
            _ => Err(Malformed),
        }
    }
}

/// Reads the start of an answer. Says also where the file begins. `None` if
/// more has to come first.
pub fn head(answer: &[u8]) -> Result<Option<(Head, usize)>, Malformed> {
    let Some(start) = Start::read(answer)? else {
        return Ok(None);
    };
    let head = match start.status {
        200 | 206 => {
            if start.is_packed()? || start.field("transfer-encoding")?.is_some() {
                return Err(Malformed);
            }
            let size = start.size()?.ok_or(Malformed)?;
            let first = match start.field("content-range")? {
                None if start.status == 200 => 0,
                Some(range) if start.status == 206 => rest(range, size).ok_or(Malformed)?,
                _ => return Err(Malformed),
            };
            Head::File { start: first, size }
        }
        301 | 302 | 303 | 307 | 308 => {
            let place = start.field("location")?.and_then(Place::parse);
            Head::Moved(place.ok_or(Malformed)?)
        }
        other => Head::Refused(other),
    };
    Ok(Some((head, start.end)))
}

/// Reads the start of an answer that matters whatever its status is. Says also
/// how the body comes and where it begins. `None` if more has to come first.
///
/// The server has to say how much follows. An answer that just ends would look
/// the same as one that was cut.
pub fn answer(answer: &[u8], most: usize) -> Result<Option<(u16, Body, usize)>, Malformed> {
    let Some(start) = Start::read(answer)? else {
        return Ok(None);
    };
    let body = start.body(most)?.ok_or(Malformed)?;
    Ok(Some((start.status, body, start.end)))
}

/// What a server says about a file of a web page.
#[derive(Debug, PartialEq, Eq)]
pub enum Found {
    File {
        /// Such as `text/html`, in small letters, or nothing.
        kind: String,
        body: Body,
    },
    /// The whole address, whatever it leads to.
    Moved {
        address: String,
        /// The request goes there as it was, with its content.
        is_same: bool,
    },
    Refused(u16),
}

/// The cookies in the start of an answer, if it is complete.
pub fn cookies(answer: &[u8]) -> Vec<String> {
    let Ok(Some(start)) = Start::read(answer) else {
        return Vec::new();
    };
    let fields = start.fields.iter();
    fields
        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, value)| value.trim().to_string())
        .collect()
}

/// Reads the start of an answer to a request for `place`. Says also where the
/// file begins. `None` if more has to come first. After a form, a page can also
/// say what was wrong with it.
pub fn found(
    answer: &[u8],
    place: &Place,
    most: usize,
    is_after_form: bool,
) -> Result<Option<(Found, usize)>, Malformed> {
    let Some(start) = Start::read(answer)? else {
        return Ok(None);
    };
    let found = match start.status {
        status if status == 200 || is_after_form && matches!(status, 201 | 400..=499) => {
            let kind = start.field("content-type")?.unwrap_or("");
            let kind = kind.split(';').next().unwrap_or("").trim();
            let is_good = kind.len() <= MAX_KIND && kind.bytes().all(|it| it.is_ascii_graphic());
            let kind = if is_good { kind } else { "" }.to_ascii_lowercase();
            let body = start.body(most)?.unwrap_or(Body::Open { room: most });
            Found::File { kind, body }
        }
        301 | 302 | 303 | 307 | 308 => {
            let address = start.field("location")?;
            let address = address.and_then(|address| place.towards(address));
            Found::Moved {
                address: address.ok_or(Malformed)?,
                is_same: matches!(start.status, 307 | 308),
            }
        }
        other => Found::Refused(other),
    };
    Ok(Some((found, start.end)))
}

/// What follows the start of an answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Body {
    Sized {
        left: usize,
    },
    Chunked(Chunks),
    /// It ends when the server says so, or when there is no more room.
    Open {
        room: usize,
    },
}

impl Body {
    /// Takes the next bytes and returns what they contain.
    pub fn read(&mut self, data: &[u8]) -> Result<Vec<u8>, Malformed> {
        match self {
            Body::Sized { left } | Body::Open { room: left } => {
                *left = left.checked_sub(data.len()).ok_or(Malformed)?;
                Ok(data.to_vec())
            }
            Body::Chunked(chunks) => chunks.read(data),
        }
    }

    pub fn is_complete(&self) -> bool {
        match self {
            Body::Sized { left } => *left == 0,
            Body::Chunked(chunks) => chunks.next == Next::End,
            Body::Open { .. } => false,
        }
    }

    pub fn ends_with_connection(&self) -> bool {
        matches!(self, Body::Open { .. })
    }
}

/// An answer in pieces, for a server that did not know its size before.
#[derive(Debug, PartialEq, Eq)]
pub struct Chunks {
    /// Bytes that may still come.
    room: usize,
    line: Vec<u8>,
    next: Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// The line with the size of the next chunk.
    Size,
    Data(usize),
    /// The empty rest of the line after a chunk.
    Break,
    /// Fields after the last chunk, with so many bytes until now.
    Trailer(usize),
    End,
}

impl Chunks {
    fn new(room: usize) -> Chunks {
        Chunks {
            room,
            line: Vec::new(),
            next: Next::Size,
        }
    }

    fn read(&mut self, mut data: &[u8]) -> Result<Vec<u8>, Malformed> {
        let mut content = Vec::new();
        while let Some((&letter, rest)) = data.split_first() {
            if let Next::Data(left) = self.next {
                let (part, rest) = data.split_at(left.min(data.len()));
                content.extend_from_slice(part);
                data = rest;
                self.next = match left - part.len() {
                    0 => Next::Break,
                    left => Next::Data(left),
                };
                continue;
            }
            if self.next == Next::End {
                return Err(Malformed);
            }
            data = rest;
            self.line.push(letter);
            if self.line.ends_with(b"\r\n") {
                let line = core::mem::take(&mut self.line);
                self.next = self.after(&line[..line.len() - 2])?;
            } else if self.line.len() > self.longest_line() {
                return Err(Malformed);
            }
        }
        Ok(content)
    }

    fn longest_line(&self) -> usize {
        match self.next {
            Next::Size => MOST_CHUNK_LINE,
            Next::Trailer(before) => MOST_TRAILER - before,
            _ => 1,
        }
    }

    fn after(&mut self, line: &[u8]) -> Result<Next, Malformed> {
        // A lone end of line is a way to hide something from somebody.
        if line.iter().any(|letter| b"\r\n".contains(letter)) {
            return Err(Malformed);
        }
        match self.next {
            Next::Size => {
                let digits = line.split(|&letter| letter == b';').next();
                let size = digits.and_then(hexadecimal).ok_or(Malformed)?;
                self.room = self.room.checked_sub(size).ok_or(Malformed)?;
                Ok(match size {
                    0 => Next::Trailer(0),
                    size => Next::Data(size),
                })
            }
            Next::Break if line.is_empty() => Ok(Next::Size),
            Next::Trailer(_) if line.is_empty() => Ok(Next::End),
            Next::Trailer(before) => {
                let bytes = before + line.len();
                if bytes > MOST_TRAILER {
                    return Err(Malformed);
                }
                Ok(Next::Trailer(bytes))
            }
            _ => Err(Malformed),
        }
    }
}

fn hexadecimal(digits: &[u8]) -> Option<usize> {
    let digits = digits.trim_ascii_end();
    let is_number = (1..=8).contains(&digits.len()) && digits.iter().all(u8::is_ascii_hexdigit);
    let digits = core::str::from_utf8(digits).ok().filter(|_| is_number)?;
    usize::from_str_radix(digits, 16).ok()
}

/// Where the last `size` bytes of a file begin, from "bytes 5-9/10".
fn rest(range: &str, size: usize) -> Option<u64> {
    let (range, whole) = range.strip_prefix("bytes ")?.split_once('/')?;
    let (start, last) = range.split_once('-')?;
    let number = |text: &str| {
        let is_number = text.bytes().all(|digit| digit.is_ascii_digit());
        is_number.then(|| text.parse::<u64>().ok()).flatten()
    };
    let (start, last, whole) = (number(start)?, number(last)?, number(whole)?);
    let is_rest = last.checked_add(1)? == whole && start.checked_add(size as u64)? == whole;
    is_rest.then_some(start)
}

fn status(line: &str) -> Option<u16> {
    let rest = line.strip_prefix("HTTP/1.1 ")?;
    let digits = rest.split(' ').next()?;
    let is_status = digits.len() == 3 && digits.bytes().all(|digit| digit.is_ascii_digit());
    is_status.then(|| digits.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_read_with_care() {
        let place = Place::parse("https://GitHub.com/a/b?c=%20d#e").unwrap();
        assert_eq!(
            (&*place.server, &*place.path),
            ("github.com", "/a/b?c=%20d")
        );
        assert_eq!(Place::parse("https://github.com").unwrap().path, "/");
        for bad in [
            "http://github.com/",
            "https://",
            "https:///a",
            "https://github.com:444/",
            "https://user@github.com/",
            "https://github.com/a b",
            "https://github.com/a\r\nHost: x",
            "https://github.com?a",
            "/a",
            "",
        ] {
            assert_eq!(Place::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_start_of_an_answer_says_what_follows() {
        let answer = b"HTTP/1.1 200 OK\r\ncontent-LENGTH: 5\r\nX: y\r\n\r\nhello";
        let (found, start) = head(answer).unwrap().unwrap();
        assert_eq!(&answer[start..], b"hello");
        assert_eq!(found, Head::File { start: 0, size: 5 });
        for end in 0..start {
            assert_eq!(head(&answer[..end]), Ok(None));
        }
        let moved = b"HTTP/1.1 302 Found\r\nLocation: https://a.b/c\r\n\r\n";
        let place = Place::parse("https://a.b/c").unwrap();
        assert_eq!(head(moved).unwrap().unwrap().0, Head::Moved(place));
        let missing = b"HTTP/1.1 404 Not Found\r\n\r\n";
        assert_eq!(head(missing).unwrap().unwrap().0, Head::Refused(404));
    }

    #[test]
    fn only_the_end_of_a_file_is_a_rest() {
        assert_eq!(rest("bytes 5-9/10", 5), Some(5));
        assert_eq!(rest("bytes 0-9/10", 10), Some(0));
        for (range, size) in [
            ("bytes 5-8/10", 4),
            ("bytes 5-9/10", 4),
            ("bytes 5-9/*", 5),
            ("bytes */10", 5),
            ("bytes +5-9/10", 5),
            ("bytes -9/10", 10),
            ("bytes 9-5/10", 5),
            ("items 5-9/10", 5),
            ("bytes 0-18446744073709551615/0", 0),
            ("", 0),
        ] {
            assert_eq!(rest(range, size), None, "{range}");
        }
    }

    #[test]
    fn a_strange_answer_is_refused() {
        for bad in [
            "HTTP/1.1 200 OK\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: +5\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 99999999999999999999999\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Encoding: gzip\r\n\r\n",
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 5\r\n\r\n",
            "HTTP/1.1 206 Partial Content\r\nContent-Length: 5\r\nContent-Range: bytes 0-4/9\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nContent-Range: bytes 5-9/10\r\n\r\n",
            "HTTP/1.1 302 Found\r\nLocation: http://a.b/c\r\n\r\n",
            "HTTP/1.1 302 Found\r\n\r\n",
            "HTTP/1.1 200 OK\r\nnothing\r\n\r\n",
            "HTTP/1.1 2000 OK\r\n\r\n",
            "SSH-2.0\r\n\r\n",
            "\r\n\r\n",
        ] {
            assert_eq!(head(bad.as_bytes()), Err(Malformed), "{bad}");
        }
        assert_eq!(head(&[b'a'; MOST_HEAD + 1]), Err(Malformed));
        assert_eq!(answer(&[b'a'; MOST_HEAD + 1], 9), Err(Malformed));
        assert_eq!(head(b"HTTP/1.1 200 \xFF\r\n\r\n"), Err(Malformed));
    }

    #[test]
    fn a_file_of_a_page_says_what_it_is_or_where() {
        let place = Place::parse("https://a.b/c/d?e=/f").unwrap();
        let read = |fields: &str| {
            let answer = format!("HTTP/1.1 {fields}\r\n\r\n");
            let found = found(answer.as_bytes(), &place, 9, false)?.ok_or(Malformed)?;
            assert_eq!(found.1, answer.len());
            Ok(found.0)
        };
        for (fields, kind, body) in [
            (
                "200 OK\r\nContent-Type: Text/HTML; charset=utf-8\r\nContent-Length: 9",
                "text/html",
                Body::Sized { left: 9 },
            ),
            ("200 OK", "", Body::Open { room: 9 }),
            ("200 OK\r\nContent-Type: a b", "", Body::Open { room: 9 }),
            (
                "200 OK\r\nTransfer-Encoding: chunked",
                "",
                Body::Chunked(Chunks::new(9)),
            ),
        ] {
            let kind = kind.into();
            assert_eq!(read(fields), Ok(Found::File { kind, body }), "{fields}");
        }
        for (location, address) in [
            ("https://x.y", "https://x.y"),
            ("http://a.b/", "http://a.b/"),
            ("//x.y/z", "https://x.y/z"),
            ("/z", "https://a.b/z"),
            ("z?i", "https://a.b/c/z?i"),
            ("?z", "https://a.b/c/d?z"),
        ] {
            let moved = Found::Moved {
                address: address.into(),
                is_same: false,
            };
            let fields = format!("301 Moved\r\nLocation: {location}");
            assert_eq!(read(&fields), Ok(moved), "{location}");
        }
        assert_eq!(read("404 Not Found"), Ok(Found::Refused(404)));
        for fields in [
            "200 OK\r\nContent-Length: 10",
            "200 OK\r\nContent-Encoding: br",
            "302 Found",
            "302 Found\r\nLocation: a b",
            &format!("302 Found\r\nLocation: /{}", "x".repeat(MAX_TEXT)),
        ] {
            assert_eq!(read(fields), Err(Malformed), "{fields}");
        }
    }

    /// Reads pieces of one size.
    fn read(whole: &[u8], step: usize) -> Result<(u16, Vec<u8>, bool), Malformed> {
        let (status, mut body, start) = answer(whole, 100)?.ok_or(Malformed)?;
        let mut content = Vec::new();
        for part in whole[start..].chunks(step) {
            content.extend(body.read(part)?);
        }
        Ok((status, content, body.is_complete()))
    }

    #[test]
    fn an_answer_says_how_its_body_comes() {
        for (whole, expected) in [
            ("404 No\r\nContent-Length: 2\r\n\r\nhi", (404, "hi", true)),
            ("200 OK\r\nContent-Length: 3\r\n\r\nhi", (200, "hi", false)),
            ("204 OK\r\n\r\n", (204, "", true)),
            (
                "302 Found\r\nLocation: https://a.b/\r\nContent-Length: 0\r\n\r\n",
                (302, "", true),
            ),
            (
                "200 OK\r\nTransfer-Encoding: Chunked\r\n\r\n\
                 5\r\nhello\r\n00B ;a=\"b\"\r\n big\r\nworld\r\n0\r\n\r\n",
                (200, "hello big\r\nworld", true),
            ),
            (
                "422 No\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\n0;y\r\nA: b\r\nC: d\r\n\r\n",
                (422, "x", true),
            ),
            (
                "200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1\r\nx\r\n0\r\n",
                (200, "x", false),
            ),
        ] {
            let whole = format!("HTTP/1.1 {whole}");
            for step in 1..whole.len() {
                let (status, content, is_complete) = read(whole.as_bytes(), step).unwrap();
                let content = String::from_utf8(content).unwrap();
                assert_eq!((status, &*content, is_complete), expected, "{whole}");
            }
        }
    }

    #[test]
    fn a_strange_body_is_refused() {
        let zeros = "0".repeat(9);
        let long = "x".repeat(MOST_CHUNK_LINE);
        let trailer = format!("A: {long}\r\n").repeat(MOST_TRAILER / MOST_CHUNK_LINE);
        for body in [
            "",
            "Content-Length: 101\r\n\r\n",
            "Content-Length: -1\r\n\r\n",
            "Content-Length: 1\r\n\r\nxy",
            "Content-Length: 5\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "Content-Length: 5\r\nContent-Encoding: gzip\r\n\r\nhello",
            "Transfer-Encoding: gzip, chunked\r\n\r\n0\r\n\r\n",
            "Transfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
            "chunked\r\n",
            "chunked;a=b\r\n",
            "chunked-1\r\nx",
            "chunked+1\r\nx",
            "chunked0x1\r\nx",
            "chunked1\nx\r\n",
            "chunked1\r\nxy\r\n",
            "chunked1\r\nx\n0\r\n\r\n",
            "chunked1;a\rb\r\nx",
            "chunked1;a\nb\r\nx",
            "chunked65\r\n",
            "chunkedffffffff\r\n",
            "chunked0\r\n\r\nx",
            &format!("chunked63\r\n{}\r\n2\r\n", "x".repeat(99)),
            &format!("chunked{zeros}\r\n"),
            &format!("chunked1;{long}\r\nx"),
            &format!("chunked0\r\n{trailer}"),
        ] {
            let whole = match body.strip_prefix("chunked") {
                Some(chunks) => format!("Transfer-Encoding: chunked\r\n\r\n{chunks}"),
                None => body.into(),
            };
            let whole = match whole.is_empty() {
                true => "HTTP/1.1 200 OK\r\n\r\n".into(),
                false => format!("HTTP/1.1 200 OK\r\n{whole}"),
            };
            for step in [1, 7, whole.len()] {
                assert_eq!(read(whole.as_bytes(), step), Err(Malformed), "{whole}");
            }
        }
    }
}
