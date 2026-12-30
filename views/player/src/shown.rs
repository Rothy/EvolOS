//! What the list shows of the files: sorted, by folder, and what fits the
//! search.

use alloc::{string::String, vec::Vec};
use core::ops::Range;
use evolos_elements::names::{has_letters, in_order, same_letters, small};
use evolos_protocol::OwnFile;

/// Files of the same folder.
pub(crate) struct Group {
    pub places: Range<usize>,
}

/// Without the ending, which says nothing about the music.
pub(crate) fn title(file: &OwnFile) -> &str {
    file.name
        .rsplit_once('.')
        .map_or(file.name.as_str(), |(name, _)| name)
}

/// A stick that was unplugged for a moment gets new numbers.
pub(crate) fn is_same(one: &OwnFile, two: &OwnFile) -> bool {
    (&one.folder, &one.name, one.bytes) == (&two.folder, &two.name, two.bytes)
}

pub(crate) fn sort(files: &mut [OwnFile]) {
    let by = |one: &str, two: &str| in_order(one, two).then_with(|| same_letters(one, two));
    files.sort_by(|one, two| {
        let folders = by(&one.folder, &two.folder).then_with(|| one.folder.cmp(&two.folder));
        folders
            .then_with(|| by(title(one), title(two)))
            .then_with(|| one.number.cmp(&two.number))
    });
}

/// The places of the files that have every word of the search.
pub(crate) fn found(files: &[OwnFile], search: &str) -> Vec<usize> {
    let search: String = small(search).collect();
    let words: Vec<&str> = search.split_whitespace().collect();
    let fits = |file: &OwnFile| {
        let is_in = |word: &&str| has_letters(title(file), word) || has_letters(&file.folder, word);
        words.iter().all(is_in)
    };
    let all = files.iter().enumerate();
    all.filter(|(_, file)| fits(file))
        .map(|(place, _)| place)
        .collect()
}

/// `places` are those of `files`, in order.
pub(crate) fn groups(files: &[OwnFile], places: &[usize]) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (index, &place) in places.iter().enumerate() {
        let is_new = index == 0 || files[place].folder != files[places[index - 1]].folder;
        match groups.last_mut() {
            Some(group) if !is_new => group.places.end = index + 1,
            _ => groups.push(Group {
                places: index..index + 1,
            }),
        }
    }
    groups
}
