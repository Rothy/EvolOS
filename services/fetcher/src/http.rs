//! Just enough of HTTP/1.1 (RFC 9112) to fetch a file.

use alloc::{
    format,
    string::{String, ToString},
    vec::Vec,
};

const MOST_HEAD: usize = 16 << 10;

/// An address such as `https://github.com/Rothy/EvolOS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub server: String,
    pub path: String,
}

impl Place {
    /// Only encrypted, only the usual port, and nothing that could change the
    /// request.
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
        is_good.then(|| Place {
            server: server.to_ascii_lowercase(),
            path: path.to_string(),
        })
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

/// Reads the start of an answer. Says also where the file begins. `None` if
/// more has to come first.
pub fn head(answer: &[u8]) -> Result<Option<(Head, usize)>, Malformed> {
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
    let fields: Vec<(&str, &str)> = lines
        .map(|line| line.split_once(':').ok_or(Malformed))
        .collect::<Result<_, _>>()?;
    let field = |name: &str| {
        let mut all = fields
            .iter()
            .filter(|(one, _)| one.eq_ignore_ascii_case(name));
        match (all.next(), all.next()) {
            (Some((_, value)), None) => Ok(Some(value.trim())),
            (None, _) => Ok(None),
            _ => Err(Malformed),
        }
    };
    let head = match status {
        200 | 206 => {
            let is_packed = field("content-encoding")?
                .is_some_and(|encoding| !encoding.eq_ignore_ascii_case("identity"));
            if is_packed || field("transfer-encoding")?.is_some() {
                return Err(Malformed);
            }
            let size = field("content-length")?.ok_or(Malformed)?;
            if !size.bytes().all(|digit| digit.is_ascii_digit()) {
                return Err(Malformed);
            }
            let size = size.parse().map_err(|_| Malformed)?;
            let start = match field("content-range")? {
                None if status == 200 => 0,
                Some(range) if status == 206 => rest(range, size).ok_or(Malformed)?,
                _ => return Err(Malformed),
            };
            Head::File { start, size }
        }
        301 | 302 | 303 | 307 | 308 => {
            let place = field("location")?.and_then(Place::parse);
            Head::Moved(place.ok_or(Malformed)?)
        }
        other => Head::Refused(other),
    };
    Ok(Some((head, end + END.len())))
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
        assert_eq!(head(b"HTTP/1.1 200 \xFF\r\n\r\n"), Err(Malformed));
    }
}
