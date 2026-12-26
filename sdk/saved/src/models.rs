//! Which language models are on the stick, and which one runs. Each has a line
//! in the settings, next to those of the programs.

use alloc::{
    format,
    string::{String, ToString},
};

/// The id of the model the user chose. Without it, the one that came with
/// EvolOS runs.
pub const CHOICE: &str = "model";
/// The model that comes with EvolOS. Older sticks have the second one, or both.
pub const INCLUDED_MODELS: [&str; 2] = ["MODEL.GGU", "MODEL.NRM"];
/// Most files of models on the stick.
pub const MAX_MODELS: u8 = 8;
const FILE: &str = "storage.file.";

/// Name of the boot module with the chosen model, whatever file it comes from.
pub const CHOSEN_MODULE: &str = "CHOSEN.GGU";
/// The firmware keeps a little of the memory for itself.
const KEPT_MIB: u64 = 128;

/// Only a file that is complete and checked has a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFile {
    /// From 1 to [`MAX_MODELS`].
    pub slot: u8,
    pub id: String,
    pub bytes: u32,
    /// The PC needs that much memory altogether.
    pub memory_mib: u32,
}

/// The file in [`crate::FOLDER`].
pub fn model_name(slot: u8) -> String {
    format!("MODEL{slot}.GGU")
}

impl ModelFile {
    pub fn setting(&self) -> (String, String) {
        let ModelFile {
            slot,
            id,
            bytes,
            memory_mib,
        } = self;
        (
            format!("{FILE}{slot}"),
            format!("{id} {bytes} {memory_mib}"),
        )
    }

    /// Whether a PC with so many bytes of memory can run it.
    pub fn fits(&self, memory: u64) -> bool {
        (memory >> 20) + KEPT_MIB >= self.memory_mib.into() && memory / 4 * 3 >= self.bytes.into()
    }

    /// `None` for other settings.
    pub fn read(name: &str, value: &str) -> Option<Self> {
        let slot = name.strip_prefix(FILE)?.parse().ok()?;
        let mut parts = value.split(' ');
        let file = ModelFile {
            slot,
            id: parts.next()?.to_string(),
            bytes: parts.next()?.parse().ok()?,
            memory_mib: parts.next()?.parse().ok()?,
        };
        let is_good = (1..=MAX_MODELS).contains(&slot) && !file.id.is_empty() && file.bytes > 0;
        (is_good && parts.next().is_none()).then_some(file)
    }
}

/// The id the user chose, and its file if it is on the stick.
pub fn chosen(content: &[u8]) -> Option<(String, Option<ModelFile>)> {
    let text = core::str::from_utf8(content).ok()?;
    let settings = || text.lines().filter_map(|line| line.split_once(' '));
    let (_, id) = settings().find(|(name, id)| *name == CHOICE && !id.is_empty())?;
    let mut files = settings().filter_map(|(name, value)| ModelFile::read(name, value));
    Some((id.to_string(), files.find(|file| file.id == id)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file() -> ModelFile {
        ModelFile {
            slot: 3,
            id: "a-1.5".into(),
            bytes: u32::MAX,
            memory_mib: 6000,
        }
    }

    #[test]
    fn a_file_survives_the_way() {
        let (name, value) = file().setting();
        assert_eq!(ModelFile::read(&name, &value), Some(file()));
        assert_eq!(model_name(3), "MODEL3.GGU");
    }

    #[test]
    fn broken_lines_are_no_files() {
        for (name, value) in [
            ("storage.file.0", "a 1 1"),
            ("storage.file.9", "a 1 1"),
            ("storage.file.", "a 1 1"),
            ("storage.file.1", "a 1"),
            ("storage.file.1", "a 1 1 1"),
            ("storage.file.1", " 1 1"),
            ("storage.file.1", "a 0 1"),
            ("storage.file.1", "a 4294967296 1"),
            ("storage.file.1", "a -1 1"),
            ("model.1", "a 1 1"),
        ] {
            assert_eq!(ModelFile::read(name, value), None, "{name} {value}");
        }
    }

    #[test]
    fn a_model_needs_enough_memory() {
        let file = |bytes, memory_mib| ModelFile {
            bytes,
            memory_mib,
            ..file()
        };
        let nearly_4_gib = (4 << 30) - (100 << 20);
        assert!(file(2 << 30, 4096).fits(nearly_4_gib));
        assert!(!file(2 << 30, 4200).fits(nearly_4_gib));
        assert!(!file(2 << 30, u32::MAX).fits(nearly_4_gib));
        // The record could be wrong.
        assert!(!file(3 << 30, 1).fits(nearly_4_gib));
        assert!(!file(1, 129).fits(0));
        assert!(file(u32::MAX, u32::MAX).fits(u64::MAX));
    }

    #[test]
    fn the_choice_is_found() {
        let line = |(name, value): (String, String)| format!("{name} {value}\n");
        let files = line(file().setting());
        let choose = |id: &str| format!("a b\nmodel {id}\nmodel.1 x\n{files}");
        let found = |content: &str| chosen(content.as_bytes());
        assert_eq!(found(&files), None);
        assert_eq!(found(&choose("")), None);
        assert_eq!(
            found(&choose("a-1.5")),
            Some(("a-1.5".into(), Some(file())))
        );
        assert_eq!(found(&choose("other")), Some(("other".into(), None)));
        assert_eq!(chosen(b"model \xFF"), None);
    }
}
