//! Writes down what a person entered into a form, the way servers read it.

use std::borrow::Cow;

use blitz_traits::net::{EntryValue, FormData, Url};

const IN_PARTS: &str = "multipart/form-data";
const IN_LINES: &str = "text/plain";
const IN_PAIRS: &str = "application/x-www-form-urlencoded";

#[derive(Debug, PartialEq, Eq)]
pub struct Content {
    pub kind: String,
    pub data: Vec<u8>,
}

/// One byte for each letter, and a number for those that have none.
fn old_letters(text: &str) -> Cow<'_, [u8]> {
    let mut bytes = Vec::new();
    for letter in text.chars() {
        match u8::try_from(letter) {
            Ok(byte) => bytes.push(byte),
            Err(_) => bytes.extend(format!("&#{};", u32::from(letter)).into_bytes()),
        }
    }
    bytes.into()
}

/// Blitz always writes what a form holds as UTF-8.
pub fn use_old_letters(url: &mut Url) {
    let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let mut query = url.query_pairs_mut();
    query.clear().encoding_override(Some(&old_letters));
    query.extend_pairs(pairs);
}

/// Lines end with two letters in a form.
fn lines(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.replace('\n', "\r\n")
}

pub fn content(form: &FormData, kind: &str, has_old_letters: bool) -> Content {
    let letters = |text: &str| match has_old_letters {
        true => old_letters(text).into_owned(),
        false => text.as_bytes().to_vec(),
    };
    let pairs = form
        .iter()
        .map(|entry| (lines(&entry.name), lines(entry.value.as_ref())));
    match kind {
        IN_PARTS => in_parts(form, letters),
        IN_LINES => {
            let text: String = pairs
                .map(|(name, value)| format!("{name}={value}\r\n"))
                .collect();
            Content {
                kind: IN_LINES.into(),
                data: letters(&text),
            }
        }
        _ => {
            let mut url = Url::parse("https://form/").expect("an address");
            url.query_pairs_mut().extend_pairs(pairs);
            if has_old_letters {
                use_old_letters(&mut url);
            }
            Content {
                kind: IN_PAIRS.into(),
                data: url.query().unwrap_or("").into(),
            }
        }
    }
}

fn in_parts(form: &FormData, letters: impl Fn(&str) -> Vec<u8>) -> Content {
    let quoted = |name: &str| {
        let name = lines(name).replace('"', "%22");
        name.replace('\r', "%0D").replace('\n', "%0A")
    };
    let mut parts = Vec::new();
    for entry in form.iter() {
        let name = quoted(&entry.name);
        let (more, value) = match &entry.value {
            EntryValue::String(value) => ("", lines(value)),
            // A page cannot get files from a person yet.
            EntryValue::File(_) | EntryValue::EmptyFile => (
                "; filename=\"\"\r\nContent-Type: application/octet-stream",
                String::new(),
            ),
        };
        let head = format!("Content-Disposition: form-data; name=\"{name}\"{more}\r\n\r\n");
        parts.push(letters(&(head + &value + "\r\n")));
    }
    // The line between the parts must not be in one of them.
    let has = |line: &str| {
        let line = line.as_bytes();
        let mut parts = parts.iter();
        parts.any(|part| part.windows(line.len()).any(|place| place == line))
    };
    let mut lines = (0u32..).map(|number| format!("----evolos-form-{number}"));
    let line = lines.find(|line| !has(line)).expect("one is free");
    let mut data = Vec::new();
    for part in &parts {
        data.extend_from_slice(format!("--{line}\r\n").as_bytes());
        data.extend_from_slice(part);
    }
    data.extend_from_slice(format!("--{line}--\r\n").as_bytes());
    Content {
        kind: format!("{IN_PARTS}; boundary={line}"),
        data,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blitz_traits::net::Entry;

    fn form(entries: &[(&str, EntryValue)]) -> FormData {
        let entries = entries.iter().map(|(name, value)| Entry {
            name: String::from(*name),
            value: value.clone(),
        });
        FormData(entries.collect())
    }

    #[test]
    fn a_form_is_written_in_three_ways() {
        let form = form(&[("na me", "K\u{e4}se & Co".into()), ("b", "1\n2".into())]);
        let text = |kind, is_old| {
            let content = content(&form, kind, is_old);
            assert_eq!(content.kind, kind);
            content.data
        };
        assert_eq!(text(IN_PAIRS, false), b"na+me=K%C3%A4se+%26+Co&b=1%0D%0A2");
        assert_eq!(text(IN_PAIRS, true), b"na+me=K%E4se+%26+Co&b=1%0D%0A2");
        assert_eq!(text(IN_LINES, true), b"na me=K\xE4se & Co\r\nb=1\r\n2\r\n");
        assert_eq!(content(&form, "odd\r\nHost: x", false).kind, IN_PAIRS);
    }

    #[test]
    fn a_form_in_parts_keeps_them_apart() {
        let form = form(&[
            ("a\"\n", "----evolos-form-0".into()),
            ("file", EntryValue::EmptyFile),
        ]);
        let content = content(&form, IN_PARTS, false);
        assert_eq!(
            content.kind,
            "multipart/form-data; boundary=----evolos-form-1"
        );
        let text = "------evolos-form-1\r\n\
            Content-Disposition: form-data; name=\"a%22%0D%0A\"\r\n\r\n----evolos-form-0\r\n\
            ------evolos-form-1\r\n\
            Content-Disposition: form-data; name=\"file\"; filename=\"\"\r\n\
            Content-Type: application/octet-stream\r\n\r\n\r\n------evolos-form-1--\r\n";
        assert_eq!(String::from_utf8(content.data).unwrap(), text);
    }
}
