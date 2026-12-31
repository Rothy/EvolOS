//! Changes one entry of the document and leaves every other letter as it is.
//! The document is cut into pieces, because all protected values have to be
//! hidden again, in their order.

use alloc::{borrow::ToOwned, format, string::String, vec::Vec};
use base64ct::{Base64, Encoding};
use chacha20::{ChaCha20, cipher::StreamCipher};
use core::ops::Range;
use roxmltree::Node;
use zeroize::Zeroizing;

use super::content::Book;
use crate::entries::Joins;

/// From the start of the year 1 to that of 1970, in seconds.
const BEFORE_1970: u64 = 62_135_596_800;

#[derive(Clone)]
pub enum Piece<'a> {
    Old(&'a str),
    New(String),
    /// Without its protection.
    Secret(Zeroizing<String>),
}

/// What comes instead of a part of the document.
struct Change<'a> {
    range: Range<usize>,
    pieces: Vec<Piece<'a>>,
}

impl<'a> Change<'a> {
    fn new(range: Range<usize>, pieces: impl Into<Vec<Piece<'a>>>) -> Self {
        let pieces = pieces.into();
        Change { range, pieces }
    }

    fn holds(&self, other: &Change) -> bool {
        self.range.start <= other.range.start && other.range.end <= self.range.end
    }
}

pub struct Network<'a> {
    pub joins: Joins,
    pub name: &'a str,
    pub password: &'a str,
    /// For a new entry.
    pub id: [u8; 16],
    /// In seconds since 1970, if known.
    pub date: Option<u64>,
}

impl Network<'_> {
    fn time(&self) -> Option<String> {
        let seconds = self.date?.checked_add(BEFORE_1970)?;
        Some(Base64::encode_string(&seconds.to_le_bytes()))
    }

    fn secret<'a>(&self) -> Piece<'a> {
        Piece::Secret(Zeroizing::new(self.password.into()))
    }

    /// As KeePassXC writes one.
    fn entry<'a>(&self) -> Vec<Piece<'a>> {
        let name = escaped(self.name);
        let id = Base64::encode_string(&self.id);
        let times = self.time().map(|time| {
            let names = [
                "LastModificationTime",
                "CreationTime",
                "LastAccessTime",
                "ExpiryTime",
            ];
            let times = names
                .map(|name| format!("<{name}>{time}</{name}>"))
                .concat();
            format!("<Times>{times}<Expires>False</Expires></Times>")
        });
        let start = format!(
            "<Entry><UUID>{id}</UUID><IconID>0</IconID>{}\
             <String><Key>Title</Key><Value>{name}</Value></String>\
             <String><Key>UserName</Key><Value>{name}</Value></String>\
             <String><Key>Password</Key>",
            times.unwrap_or_default()
        );
        let end = format!(
            "</String><String><Key>URL</Key><Value>{}</Value></String>\
             <String><Key>Notes</Key><Value></Value></String><History></History></Entry>",
            self.joins.address()
        );
        let mut pieces = Vec::from([Piece::New(start)]);
        pieces.extend(value(self.secret()));
        pieces.push(Piece::New(end));
        pieces
    }
}

fn value(secret: Piece) -> [Piece; 3] {
    [
        Piece::Old("<Value Protected=\"True\">"),
        secret,
        Piece::Old("</Value>"),
    ]
}

/// The document with this network in it. `None` if something in it is unusual.
pub fn with_network<'a>(book: &Book<'a>, network: &Network) -> Option<Vec<Piece<'a>>> {
    let secrets = secrets(book)?;
    let is_it = |entry: &Node| {
        let url = book.value(*entry, "URL").unwrap_or_default();
        Joins::of(url) == Some(network.joins)
            && book.value(*entry, "UserName") == Some(network.name)
    };
    let changes = match book.used().find(is_it) {
        Some(entry) => updated(book, entry, network, &secrets)?,
        None => {
            let root = child(book.document.root_element(), "Root")?;
            let group = child(root, "Group")?;
            let place = match child(group, "Group") {
                Some(inner) => inner.range().start,
                None => end_of(book, group)?,
            };
            Vec::from([Change::new(place..place, network.entry())])
        }
    };
    Some(part(book, 0..book.text.len(), &secrets, changes))
}

/// All pieces of the document as it is.
pub fn unchanged<'a>(book: &Book<'a>) -> Option<Vec<Piece<'a>>> {
    let secrets = secrets(book)?;
    Some(part(book, 0..book.text.len(), &secrets, Vec::new()))
}

/// A new password. The entry as it was goes into its history.
fn updated<'a>(
    book: &Book<'a>,
    entry: Node<'_, 'a>,
    network: &Network,
    secrets: &[Change<'a>],
) -> Option<Vec<Change<'a>>> {
    let string = book.string(entry, "Password")?;
    let old = child(string, "Value")?;
    if old.children().any(|node| node.is_element()) {
        return None;
    }
    let mut changes = Vec::from([Change::new(old.range(), value(network.secret()))]);
    let changed = child(entry, "Times").and_then(|times| child(times, "LastModificationTime"));
    if let (Some(time), Some(changed)) = (network.time(), changed) {
        let mut inside = changed.children();
        let text = inside.next()?;
        if !text.is_text() || inside.next().is_some() {
            return None;
        }
        changes.push(Change::new(text.range(), [Piece::New(time)]));
    }

    let whole = entry.range();
    let history = child(entry, "History");
    let gap = history.map_or(whole.end..whole.end, |history| history.range());
    let mut before = part(book, whole.start..gap.start, secrets, Vec::new());
    before.extend(part(book, gap.end..whole.end, secrets, Vec::new()));
    let is_empty = history.is_some() && book.text[gap.clone()].ends_with("/>");
    let place = match history {
        Some(_) if is_empty => gap,
        Some(history) => {
            let end = end_of(book, history)?;
            end..end
        }
        None => {
            let end = end_of(book, entry)?;
            end..end
        }
    };
    if history.is_none() || is_empty {
        before.insert(0, Piece::Old("<History>"));
        before.push(Piece::Old("</History>"));
    }
    changes.push(Change::new(place, before));
    Some(changes)
}

/// Where the closing tag starts.
fn end_of(book: &Book, node: Node) -> Option<usize> {
    let range = node.range();
    Some(range.start + book.text[range].rfind("</")?)
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children().find(|it| it.has_tag_name(name))
}

/// Where the protected values are, and what they are. `None` if one of them is
/// not written as usual.
fn secrets<'a>(book: &Book<'a>) -> Option<Vec<Change<'a>>> {
    let mut secrets = Vec::new();
    for node in book.document.descendants() {
        match node.attribute("Protected") {
            None | Some("False") => continue,
            Some("True") => {}
            Some(_) => return None,
        }
        let mut inside = node.children();
        let Some(text) = inside.next() else {
            continue;
        };
        let range = text.range();
        let source = book.text;
        let is_plain = text.is_text()
            && text.text() == Some(&source[range.clone()])
            && source[..range.start].ends_with('>')
            && source[range.end..].starts_with("</");
        if !is_plain || inside.next().is_some() {
            return None;
        }
        let secret = book.hidden.get(&node.id().get())?.clone();
        secrets.push(Change::new(range, [Piece::Secret(secret)]));
    }
    Some(secrets)
}

/// The pieces of a part of the document, with changes that do not overlap.
fn part<'a>(
    book: &Book<'a>,
    range: Range<usize>,
    secrets: &[Change<'a>],
    mut changes: Vec<Change<'a>>,
) -> Vec<Piece<'a>> {
    let kept: Vec<_> = secrets
        .iter()
        .filter(|secret| range.start <= secret.range.start && secret.range.end <= range.end)
        .filter(|secret| !changes.iter().any(|change| change.holds(secret)))
        .map(|secret| Change::new(secret.range.clone(), secret.pieces.clone()))
        .collect();
    changes.extend(kept);
    changes.sort_by_key(|change| (change.range.start, change.range.end));
    let mut pieces = Vec::new();
    let mut place = range.start;
    for change in changes {
        pieces.push(Piece::Old(&book.text[place..change.range.start]));
        pieces.extend(change.pieces);
        place = change.range.end;
    }
    pieces.push(Piece::Old(&book.text[place..range.end]));
    pieces
}

/// Hides the secrets again. Without a stream, they stay readable, to compare
/// two documents.
pub fn joined(pieces: &[Piece], mut stream: Option<ChaCha20>) -> Zeroizing<Vec<u8>> {
    let room = pieces.iter().map(|piece| match piece {
        Piece::Old(text) => text.len(),
        Piece::New(text) => text.len(),
        Piece::Secret(text) => text.len().div_ceil(3) * 4,
    });
    // It must not grow, because that would leave a copy behind.
    let mut all = Zeroizing::new(Vec::with_capacity(room.sum()));
    for piece in pieces {
        match (piece, &mut stream) {
            (Piece::Old(text), _) => all.extend(text.as_bytes()),
            (Piece::New(text), _) => all.extend(text.as_bytes()),
            (Piece::Secret(text), None) => all.extend(text.as_bytes()),
            (Piece::Secret(text), Some(stream)) => {
                let mut bytes = Zeroizing::new(text.as_bytes().to_owned());
                stream.apply_keystream(&mut bytes);
                all.extend(Base64::encode_string(&bytes).as_bytes());
            }
        }
    }
    all
}

fn escaped(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            _ => safe.push(letter),
        }
    }
    safe
}
