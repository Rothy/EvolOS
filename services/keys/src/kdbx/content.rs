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
const CHACHA20: [u8; 4] = [3, 0, 0, 0];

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
    let mut rest = Reader(data);
    let head = Head::read(&mut rest).ok_or(KeyFileFault::Damaged)?;
    if head.kind != CHACHA20 {
        return Err(KeyFileFault::Unsupported);
    }
    let text = str::from_utf8(rest.0).map_err(|_| KeyFileFault::Damaged)?;
    let options = ParsingOptions {
        nodes_limit: MOST_NODES,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options).map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => KeyFileFault::TooLarge,
        _ => KeyFileFault::Damaged,
    })?;
    entries(&document, head.stream()).ok_or(KeyFileFault::Damaged)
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

    fn stream(&self) -> ChaCha20 {
        let both = Zeroizing::new(<[u8; 64]>::from(Sha512::digest(self.key)));
        let (key, nonce) = both.split_at(32);
        ChaCha20::new_from_slices(key, &nonce[..12]).expect("the sizes are right")
    }
}

/// One stream of bytes hides all protected values, in the order in which they
/// are in the document. So also those are read that nobody needs.
fn entries(document: &Document, mut stream: ChaCha20) -> Option<Vec<Entry>> {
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
    let bin = recycle_bin(document);
    let value = |entry: Node, name| {
        let mut fields = entry.children().filter(|it| it.has_tag_name("String"));
        let field = fields.find(|field| text_of(*field, "Key") == name);
        let value = field.and_then(|it| it.children().find(|it| it.has_tag_name("Value")));
        let text = value.map(|it| match hidden.get(&it.id().get()) {
            Some(text) => text.clone(),
            None => Zeroizing::new(it.text().unwrap_or_default().into()),
        });
        text.unwrap_or_default()
    };
    let entries = document
        .descendants()
        .filter(|node| node.has_tag_name("Entry") && is_in_use(*node, bin));
    Some(
        entries
            .map(|entry| Entry {
                user: value(entry, "UserName").as_str().into(),
                url: value(entry, "URL").as_str().into(),
                password: value(entry, "Password"),
            })
            .collect(),
    )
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
