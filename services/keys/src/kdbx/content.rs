//! What is inside of an open file: a second head and a document in XML.
//! Sources: <https://keepass.info/help/kb/kdbx.html> and the file KDBX_XML.xsd
//! that is linked there.

use alloc::{collections::BTreeMap, string::String, vec::Vec};
use base64ct::{Base64, Encoding};
use chacha20::{
    ChaCha20,
    cipher::{KeyIvInit, StreamCipher},
};
use evolos_protocol::KeyFileFault;
use miniz_oxide::inflate::{TINFLStatus, decompress_to_vec_with_limit};
use roxmltree::{Document, Node, ParsingOptions};
use sha2::{Digest, Sha512};
use zeroize::Zeroizing;

use super::{Entry, Reader};

/// Most bytes in the unpacked content.
const MOST_CONTENT: usize = 2 << 20;
const MOST_NODES: u32 = 50_000;
/// The inner stream that all programs use since version 4.
pub const CHACHA20: [u8; 4] = [3, 0, 0, 0];

/// Source: RFC 1952. The tags of the blocks have proven that nothing is
/// damaged, so the checksum at the end does not matter.
pub fn unpack(data: &[u8]) -> Result<Zeroizing<Vec<u8>>, KeyFileFault> {
    let packed = packed(data).ok_or(KeyFileFault::Damaged)?;
    let plain = decompress_to_vec_with_limit(packed, MOST_CONTENT);
    plain
        .map(Zeroizing::new)
        .map_err(|error| match error.status {
            TINFLStatus::HasMoreOutput => KeyFileFault::TooLarge,
            _ => KeyFileFault::Damaged,
        })
}

fn packed(data: &[u8]) -> Option<&[u8]> {
    const HAS_CHECKSUM: u8 = 1 << 1;
    const HAS_MORE: u8 = 1 << 2;
    const HAS_NAME: u8 = 1 << 3;
    const HAS_COMMENT: u8 = 1 << 4;
    let mut rest = Reader(data);
    let [0x1F, 0x8B, 8, flags, ..] = *rest.take(10)? else {
        return None;
    };
    if flags & HAS_MORE != 0 {
        let size = rest.take(2)?;
        rest.take(u16::from_le_bytes(size.try_into().ok()?).into())?;
    }
    for text in [HAS_NAME, HAS_COMMENT] {
        if flags & text != 0 {
            while rest.take(1)? != [0] {}
        }
    }
    if flags & HAS_CHECKSUM != 0 {
        rest.take(2)?;
    }
    Some(rest.0)
}

pub fn read(data: &[u8]) -> Result<Vec<Entry>, KeyFileFault> {
    Ok(Content::read(data)?.book()?.entries())
}

/// The unpacked content.
pub struct Content<'a> {
    /// The second head, with its end.
    pub fields: &'a [u8],
    head: Head<'a>,
    text: &'a str,
}

impl<'a> Content<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self, KeyFileFault> {
        let mut rest = Reader(data);
        let head = Head::read(&mut rest).ok_or(KeyFileFault::Damaged)?;
        if head.kind != CHACHA20 {
            return Err(KeyFileFault::Unsupported);
        }
        Ok(Content {
            fields: &data[..data.len() - rest.0.len()],
            head,
            text: str::from_utf8(rest.0).map_err(|_| KeyFileFault::Damaged)?,
        })
    }

    /// One stream of bytes hides all protected values, in the order in which
    /// they are in the document.
    pub fn stream(&self) -> ChaCha20 {
        let both = Zeroizing::new(<[u8; 64]>::from(Sha512::digest(self.head.key)));
        let (key, nonce) = both.split_at(32);
        ChaCha20::new_from_slices(key, &nonce[..12]).expect("the sizes are right")
    }

    pub fn book(&self) -> Result<Book<'a>, KeyFileFault> {
        let options = ParsingOptions {
            nodes_limit: MOST_NODES,
            ..ParsingOptions::default()
        };
        let document = Document::parse_with_options(self.text, options);
        let document = document.map_err(|error| match error {
            roxmltree::Error::NodesLimitReached => KeyFileFault::TooLarge,
            _ => KeyFileFault::Damaged,
        })?;
        Ok(Book {
            text: self.text,
            hidden: hidden(&document, self.stream()).ok_or(KeyFileFault::Damaged)?,
            document,
        })
    }
}

/// The document, and what its protected values are, by the number of their
/// element.
pub struct Book<'a> {
    pub text: &'a str,
    pub document: Document<'a>,
    pub hidden: Hidden,
}

type Hidden = BTreeMap<u32, Zeroizing<String>>;

impl<'a> Book<'a> {
    fn entries(&self) -> Vec<Entry> {
        let text = |entry, name| self.value(entry, name).unwrap_or_default();
        self.used()
            .map(|entry| Entry {
                user: text(entry, "UserName").into(),
                url: text(entry, "URL").into(),
                password: Zeroizing::new(text(entry, "Password").into()),
            })
            .collect()
    }

    /// The entries that are not in the recycle bin, and no older versions of
    /// others.
    pub fn used(&self) -> impl Iterator<Item = Node<'_, 'a>> {
        let bin = recycle_bin(&self.document);
        let all = self.document.descendants();
        all.filter(move |node| node.has_tag_name("Entry") && is_in_use(*node, bin))
    }

    /// The field of an entry with this name.
    pub fn string<'n>(&self, entry: Node<'n, 'a>, name: &str) -> Option<Node<'n, 'a>> {
        let mut fields = entry.children().filter(|it| it.has_tag_name("String"));
        fields.find(|field| text_of(*field, "Key") == name)
    }

    pub fn value<'n>(&'n self, entry: Node<'n, 'a>, name: &str) -> Option<&'n str> {
        let field = self.string(entry, name)?;
        let value = field.children().find(|it| it.has_tag_name("Value"))?;
        let hidden = self.hidden.get(&value.id().get());
        let hidden = hidden.map(|text| text.as_str());
        Some(hidden.or(value.text()).unwrap_or_default())
    }
}

#[derive(Default)]
struct Head<'a> {
    kind: &'a [u8],
    key: &'a [u8],
}

impl<'a> Head<'a> {
    fn read(rest: &mut Reader<'a>) -> Option<Self> {
        let mut head = Head::default();
        loop {
            match rest.field()? {
                (0, _) => return Some(head),
                (1, kind) => head.kind = kind,
                (2, key) => head.key = key,
                _ => {}
            }
        }
    }
}

/// Reads also those that nobody needs, because the stream goes through all.
fn hidden(document: &Document, mut stream: ChaCha20) -> Option<Hidden> {
    let mut hidden = BTreeMap::new();
    for node in document.descendants() {
        if node.attribute("Protected") == Some("True") {
            let mut plain = Base64::decode_vec(node.text().unwrap_or_default()).ok()?;
            stream.apply_keystream(&mut plain);
            hidden.insert(
                node.id().get(),
                Zeroizing::new(String::from_utf8(plain).ok()?),
            );
        }
    }
    Some(hidden)
}

/// Not in the recycle bin, and not an older version of another entry.
fn is_in_use(entry: Node, bin: Option<&str>) -> bool {
    let is_binned = |group: Node| Some(text_of(group, "UUID")) == bin;
    entry.parent().is_some_and(|it| it.has_tag_name("Group")) && !entry.ancestors().any(is_binned)
}

fn recycle_bin<'a>(document: &'a Document) -> Option<&'a str> {
    let meta = document
        .root_element()
        .children()
        .find(|it| it.has_tag_name("Meta"))?;
    let is_used = text_of(meta, "RecycleBinEnabled") == "True";
    Some(text_of(meta, "RecycleBinUUID")).filter(|id| is_used && !id.is_empty())
}

fn text_of<'a>(node: Node<'a, '_>, name: &str) -> &'a str {
    let mut children = node.children();
    let child = children.find(|it| it.has_tag_name(name));
    child.and_then(|it| it.text()).unwrap_or_default()
}
