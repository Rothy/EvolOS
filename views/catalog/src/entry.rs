//! A ready-made view, in one JSON object or in parts.
//!
//! In the catalog, a view in parts has its files next to what is said about it:
//!
//! ```json
//! {
//!   "about": "Keeps the score of a game for two",
//!   "words": ["score", "points", "Punkte"],
//!   "files": {"view.json": "…", "elements/flag.json": "…", "processes.js": "…"}
//! }
//! ```

use alloc::{
    borrow::ToOwned,
    collections::BTreeMap,
    string::{String, ToString},
    vec::Vec,
};
use evolos_view_parts::Parts;
use evolos_views::{Choice, Filled, Ready, check_about, offers::Offer};
use serde::Deserialize;

pub enum Found {
    InOne(Ready),
    InParts(InParts),
}

/// A model that chooses it has nothing to fill in.
pub struct InParts {
    id: String,
    about: String,
    words: Vec<String>,
    parts: Parts,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    about: String,
    words: Vec<String>,
    files: BTreeMap<String, String>,
}

impl InParts {
    /// Reads an entry of the catalog. Says why it cannot be used.
    pub fn read(id: &str, text: &str) -> Result<InParts, String> {
        let entry: Entry = serde_json::from_str(text).map_err(|error| error.to_string())?;
        check_about(&entry.about, &entry.words)?;
        let files = entry.files.iter();
        let files = files.map(|(path, text)| (path.as_str(), text.as_str()));
        let parts = Parts::from_files(files).map_err(|problem| problem.to_string())?;
        match evolos_view_parts::check(&parts) {
            Ok(checked) => Ok(InParts {
                id: id.to_owned(),
                about: entry.about,
                words: entry.words,
                parts: checked.parts().clone(),
            }),
            Err(problems) => {
                let problems = problems.iter().map(ToString::to_string);
                Err(problems.collect::<Vec<_>>().join("; "))
            }
        }
    }

    pub fn parts(&self) -> &Parts {
        &self.parts
    }
}

impl Found {
    pub(crate) fn read(id: &str, text: &str, is_in_parts: bool) -> Result<Found, String> {
        if is_in_parts {
            InParts::read(id, text).map(Found::InParts)
        } else {
            Ready::read(id, text).map(Found::InOne)
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Found::InOne(ready) => &ready.id,
            Found::InParts(it) => &it.id,
        }
    }

    pub fn about(&self) -> &str {
        match self {
            Found::InOne(ready) => &ready.about,
            Found::InParts(it) => &it.about,
        }
    }

    pub fn words(&self) -> &[String] {
        match self {
            Found::InOne(ready) => &ready.words,
            Found::InParts(it) => &it.words,
        }
    }

    pub fn offer(&self) -> Offer {
        match self {
            Found::InOne(ready) => ready.offer(),
            Found::InParts(it) => Offer {
                id: it.id.clone(),
                about: it.about.clone(),
                words: it.words.join(", "),
                fields: Vec::new(),
            },
        }
    }

    /// What does not fit stays as it is.
    pub fn filled(&self, choice: &Choice) -> Filled {
        match self {
            Found::InOne(ready) => ready.filled(choice),
            Found::InParts(it) => Filled {
                description: it.parts.write(),
                adjusted: Vec::new(),
            },
        }
    }

    /// The same entry, the way the user has it open now.
    pub fn with(self, description: &str) -> Found {
        match self {
            Found::InOne(ready) => Found::InOne(ready.with(description)),
            Found::InParts(it) => Found::InParts(InParts {
                parts: Parts::read(description).unwrap_or(it.parts),
                ..it
            }),
        }
    }
}
