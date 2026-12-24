//! The list of models. The newest one comes from the internet, so every value
//! is checked.

use alloc::{collections::BTreeSet, string::String, vec::Vec};
use evolos_protocol::{MAX_OFFER_ABOUT, MAX_OFFER_ID, MAX_OFFER_TEXT, MAX_OFFERS, MAX_TEXT};
use serde::Deserialize;

const VERSION: u32 = 1;
/// Longest list that is read.
pub const MAX_LIST: usize = 64 << 10;
/// FAT32 cannot hold a longer file.
const MAX_BYTES: u64 = u32::MAX as u64;
/// More than any PC has.
const MAX_MEMORY_MIB: u32 = 1 << 24;
/// The only server for the files of models.
pub const SOURCE: &str = "huggingface.co";
/// What the model cell can run. Others stay hidden.
const ARCHITECTURES: &[&str] = &["qwen3"];

const BUILT_IN: &[u8] = include_bytes!("../models.json");

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub about: String,
    pub license: String,
    pub bytes: u64,
    /// The PC needs that much memory altogether.
    pub memory_mib: u32,
    pub address: String,
    pub sha256: [u8; 32],
    /// It came with this version of EvolOS.
    pub is_included: bool,
}

/// Why a list cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unusable {
    TooLong,
    /// Not JSON, or a value is missing or of another type.
    Form,
    /// Made for another version of EvolOS.
    Version,
    TooMany,
    /// A value of this model is not allowed.
    Model(usize),
}

#[derive(Deserialize)]
struct Version {
    version: u32,
}

#[derive(Deserialize)]
struct List {
    models: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    about: String,
    license: String,
    architecture: String,
    bytes: u64,
    memory_mib: u32,
    address: String,
    sha256: String,
    #[serde(default)]
    included: bool,
}

/// The list this version of EvolOS came with.
pub fn built_in() -> Vec<Model> {
    parse(BUILT_IN).expect("a test reads it")
}

/// The models EvolOS can run, the smallest first.
pub fn parse(list: &[u8]) -> Result<Vec<Model>, Unusable> {
    if list.len() > MAX_LIST {
        return Err(Unusable::TooLong);
    }
    // A later version may have other fields.
    let Version { version } = serde_json::from_slice(list).map_err(|_| Unusable::Form)?;
    if version != VERSION {
        return Err(Unusable::Version);
    }
    let List { models } = serde_json::from_slice(list).map_err(|_| Unusable::Form)?;
    if models.len() > MAX_OFFERS {
        return Err(Unusable::TooMany);
    }
    let mut ids = BTreeSet::new();
    let mut checked = Vec::new();
    for (place, entry) in models.into_iter().enumerate() {
        let is_new = ids.insert(entry.id.clone());
        let can_run = ARCHITECTURES.contains(&&*entry.architecture);
        let model = check(entry).filter(|_| is_new);
        let model = model.ok_or(Unusable::Model(place))?;
        if can_run {
            checked.push(model);
        }
    }
    checked.sort_by_key(|model| model.bytes);
    Ok(checked)
}

fn check(entry: Entry) -> Option<Model> {
    let is_text = |text: &str, longest| {
        (1..=longest).contains(&text.len()) && !text.contains(char::is_control)
    };
    let is_good = is_id(&entry.id)
        && is_text(&entry.name, MAX_OFFER_TEXT)
        && is_text(&entry.about, MAX_OFFER_ABOUT)
        && is_text(&entry.license, MAX_OFFER_TEXT)
        && (1..=MAX_BYTES).contains(&entry.bytes)
        && (1..=MAX_MEMORY_MIB).contains(&entry.memory_mib)
        && u64::from(entry.memory_mib) > entry.bytes >> 20
        && is_address(&entry.address);
    let sha256 = hash(&entry.sha256)?;
    is_good.then_some(Model {
        id: entry.id,
        name: entry.name,
        about: entry.about,
        license: entry.license,
        bytes: entry.bytes,
        memory_mib: entry.memory_mib,
        address: entry.address,
        sha256,
        is_included: entry.included,
    })
}

fn is_id(id: &str) -> bool {
    let is_allowed = |byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-');
    (1..=MAX_OFFER_ID).contains(&id.len()) && id.bytes().all(is_allowed)
}

/// One exact version of a file, such as
/// `https://huggingface.co/owner/name/resolve/<40 digits>/file.gguf`.
fn is_address(address: &str) -> bool {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"._-".contains(&byte);
    let is_name = |part: &str| !part.starts_with('.') && part.bytes().all(is_allowed);
    let place = address.strip_prefix("https://");
    let place = place.and_then(|place| place.strip_prefix(SOURCE)?.strip_prefix('/'));
    let parts: Vec<&str> = place.unwrap_or_default().split('/').collect();
    let [owner, name, "resolve", version, file] = parts[..] else {
        return false;
    };
    address.len() <= MAX_TEXT
        && [owner, name, file].into_iter().all(is_name)
        && ![owner, name].contains(&"")
        && file.ends_with(".gguf")
        && version.len() == 40
        && version.bytes().all(is_digit)
}

fn hash(text: &str) -> Option<[u8; 32]> {
    let mut hash = [0; 32];
    if text.len() != 2 * hash.len() || !text.bytes().all(is_digit) {
        return None;
    }
    for (index, byte) in hash.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * index..2 * index + 2], 16).ok()?;
    }
    Some(hash)
}

fn is_digit(byte: u8) -> bool {
    matches!(byte, b'0'..=b'9' | b'a'..=b'f')
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use alloc::format;
    use serde_json::{Value, json};

    const VERSION_OF_FILE: &str = "0123456789abcdef0123456789abcdef01234567";

    pub fn entry(id: &str, bytes: u64) -> Value {
        json!({
            "id": id,
            "name": "A model",
            "about": "It answers.",
            "license": "Apache-2.0",
            "architecture": "qwen3",
            "bytes": bytes,
            "memory_mib": 6000,
            "address": format!("https://huggingface.co/a/b/resolve/{VERSION_OF_FILE}/{id}.gguf"),
            "sha256": "ab".repeat(32),
        })
    }

    pub fn list(models: &[Value]) -> Vec<u8> {
        json!({"version": 1, "models": models}).to_string().into()
    }

    #[test]
    fn the_built_in_list_is_right() {
        let models = built_in();
        let ids: Vec<&str> = models.iter().map(|model| &*model.id).collect();
        assert_eq!(ids, ["qwen3-0.6b", "qwen3-1.7b", "qwen3-4b"]);
        let mut included = models.iter().filter(|model| model.is_included);
        let (included, more) = (included.next().unwrap(), included.next());
        assert_eq!((&*included.id, more), ("qwen3-1.7b", None));
        assert!(models.iter().all(|model| model.license == "Apache-2.0"));

        // The tool that puts it onto the stick names the same file.
        let tool = include_str!("../../../tools/model.py");
        let address: Vec<&str> = included.address.split('/').collect();
        let hash: String = included.sha256.map(|byte| format!("{byte:02x}")).concat();
        for value in [&address[..5].join("/"), address[6], address[7], &hash] {
            assert!(tool.contains(&format!("\"{value}\"")), "{value}");
        }
    }

    #[test]
    fn a_list_from_the_future_can_be_read() {
        let mut first = entry("b", 2000);
        first["stars"] = json!([1, {"a": null}]);
        let mut other = entry("c", 10);
        other["architecture"] = json!("something-new");
        let mut list: Value =
            serde_json::from_slice(&list(&[first, other, entry("a", 1000)])).unwrap();
        list["news"] = json!("text");
        let models = parse(list.to_string().as_bytes()).unwrap();
        let found: Vec<_> = models.iter().map(|it| (&*it.id, it.bytes)).collect();
        assert_eq!(found, [("a", 1000), ("b", 2000)]);
        assert_eq!(models[0].sha256, [0xAB; 32]);
        assert!(!models[0].is_included);

        let later = br#"{"version": 2, "models": "elsewhere"}"#;
        assert_eq!(parse(later), Err(Unusable::Version));
    }

    #[test]
    fn wrong_values_are_refused() {
        let on = |server: &str| format!("https://{server}/a/b/resolve/{VERSION_OF_FILE}/c.gguf");
        let at = |path: &str| json!(format!("https://huggingface.co/{path}"));
        let name = "x".repeat(MAX_OFFER_TEXT + 1);
        for (field, value) in [
            ("id", json!("")),
            ("id", json!("A")),
            ("id", json!("a b")),
            ("id", json!("../a")),
            ("id", json!("a".repeat(MAX_OFFER_ID + 1))),
            ("name", json!("")),
            ("name", json!(name)),
            ("name", json!("a\nb")),
            ("about", json!("x".repeat(MAX_OFFER_ABOUT + 1))),
            ("license", json!(name)),
            ("bytes", json!(0)),
            ("bytes", json!(1_u64 << 32)),
            ("bytes", json!(u64::MAX)),
            ("memory_mib", json!(0)),
            ("memory_mib", json!(u32::MAX)),
            ("sha256", json!("")),
            ("sha256", json!("ab".repeat(31))),
            ("sha256", json!("ab".repeat(33))),
            ("sha256", json!("AB".repeat(32))),
            ("sha256", json!("+1".repeat(32))),
            ("sha256", json!("é".repeat(32))),
            ("address", json!("")),
            ("address", json!(on("example.com"))),
            ("address", json!(on("huggingface.co.example.com"))),
            ("address", json!(on("huggingface.co@example.com"))),
            ("address", json!(on("huggingface.co:444"))),
            (
                "address",
                json!(on("huggingface.co").replace("https", "http")),
            ),
            ("address", at("a/b/resolve/main/c.gguf")),
            (
                "address",
                at(&format!("a/b/resolve/{VERSION_OF_FILE}/c.exe")),
            ),
            (
                "address",
                at(&format!("a/b/resolve/{VERSION_OF_FILE}/d/c.gguf")),
            ),
            (
                "address",
                at(&format!("a/../resolve/{VERSION_OF_FILE}/c.gguf")),
            ),
            (
                "address",
                at(&format!("/b/resolve/{VERSION_OF_FILE}/c.gguf")),
            ),
            (
                "address",
                at(&format!("a/b/resolve/{VERSION_OF_FILE}/c.gguf?d.gguf")),
            ),
            (
                "address",
                at(&format!("a/b/resolve/{VERSION_OF_FILE}/c\r\n.gguf")),
            ),
            (
                "address",
                at(&format!(
                    "a/b/resolve/{VERSION_OF_FILE}/{}.gguf",
                    "c".repeat(MAX_TEXT)
                )),
            ),
        ] {
            let mut wrong = entry("b", 2000);
            wrong[field] = value;
            let result = parse(&list(&[entry("a", 1000), wrong.clone()]));
            assert_eq!(result, Err(Unusable::Model(1)), "{wrong}");
        }
        let twice = list(&[entry("a", 1), entry("b", 1), entry("a", 2)]);
        assert_eq!(parse(&twice), Err(Unusable::Model(2)));
        let mut needs_nothing = entry("a", 3 << 30);
        needs_nothing["memory_mib"] = json!(2048);
        assert_eq!(parse(&list(&[needs_nothing])), Err(Unusable::Model(0)));
    }

    #[test]
    fn wrong_types_are_refused() {
        for (field, value) in [
            ("id", json!(1)),
            ("name", json!(null)),
            ("about", json!(["a"])),
            ("license", json!({})),
            ("architecture", json!(3)),
            ("bytes", json!("1000")),
            ("bytes", json!(-1)),
            ("bytes", json!(1.5)),
            ("memory_mib", json!(1_u64 << 32)),
            ("address", json!(false)),
            ("sha256", json!([1, 2])),
            ("included", json!("yes")),
        ] {
            let mut wrong = entry("a", 1000);
            wrong[field] = value;
            let result = parse(&list(&[wrong.clone()]));
            assert_eq!(result, Err(Unusable::Form), "{wrong}");
            if field != "included" {
                wrong.as_object_mut().unwrap().remove(field);
                assert_eq!(parse(&list(&[wrong])), Err(Unusable::Form));
            }
        }
        for wrong in [
            "",
            "{",
            "[]",
            "null",
            "{}",
            r#"{"version": 1}"#,
            r#"{"version": "1", "models": []}"#,
            r#"{"version": 1, "models": {}}"#,
            r#"{"version": 1, "models": []} more"#,
            "<html></html>",
        ] {
            assert_eq!(parse(wrong.as_bytes()), Err(Unusable::Form), "{wrong}");
        }
        assert_eq!(parse(b"\xFF\xFE"), Err(Unusable::Form));
        assert_eq!(parse(&[b'['; MAX_LIST]), Err(Unusable::Form));
    }

    #[test]
    fn a_list_has_limits() {
        let entries: Vec<Value> = (0..=MAX_OFFERS)
            .map(|number| entry(&format!("m{number}"), 1000))
            .collect();
        assert_eq!(parse(&list(&entries)), Err(Unusable::TooMany));
        assert_eq!(parse(&list(&entries[1..])).unwrap().len(), MAX_OFFERS);
        let mut long = list(&entries[1..]);
        long.resize(MAX_LIST, b' ');
        assert!(parse(&long).is_ok());
        long.push(b' ');
        assert_eq!(parse(&long), Err(Unusable::TooLong));
        assert_eq!(parse(&list(&[])).unwrap(), []);
    }
}
