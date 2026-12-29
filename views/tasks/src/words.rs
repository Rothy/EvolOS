//! What the view says, in plain words.

use alloc::{format, string::String};
use evolos_protocol::TaskTag;
use evolos_setup::clock::date;
use evolos_zones::Zone;

pub(crate) const INTRO: &str = "What EvolOS noticed stays here until it is done. If the reason goes away, a task closes by \
     itself.";
// The last sentence has to go as soon as a part makes tasks.
pub(crate) const NOTHING: (&str, &str) = (
    "Nothing to do",
    "What somebody has to take care of appears here and stays until it is done. So far, no part \
     of EvolOS makes tasks.",
);
pub(crate) const NO_CELL: (&str, &str) = (
    "Tasks are starting",
    "If this takes long, look at the cells. There you can start one again that has failed.",
);
pub(crate) const NOT_READ: (&str, &str) = (
    "Tasks are starting",
    "EvolOS looks for the tasks that it saved. This can take half a minute.",
);
pub(crate) const NOT_KEPT: &str =
    "EvolOS cannot save tasks now. When this PC restarts, everything new here is lost.";
pub(crate) const UNREADABLE: &str = "EvolOS cannot read the tasks that it saved before. They stay as they are. When this PC \
     restarts, everything here is lost.";
pub(crate) const STILL_THERE: &str = "EvolOS has not noticed yet that the reason is gone.";
pub(crate) const NO_TIME: &str = "Not known";

/// A later time than this comes from a damaged clock.
const LATEST: u64 = 253_402_300_799;

pub(crate) const fn tag_name(tag: TaskTag) -> &'static str {
    match tag {
        TaskTag::Automation => "Automation",
        TaskTag::Operator => "Operator",
    }
}

/// Others can write characters that change the text around them.
pub(crate) fn plain(text: &str) -> String {
    text.chars().filter(|letter| !letter.is_control()).collect()
}

/// Such as "Tuesday, 29 December 2026, 09:12".
pub(crate) fn time(seconds: Option<u64>, zone: &Zone) -> String {
    let Some(seconds) = seconds.filter(|&seconds| seconds <= LATEST) else {
        return NO_TIME.into();
    };
    let local = zone.local(seconds * 1000);
    let (date, time) = (date(&local), local.time(false));
    format!("{date} {}, {time}", local.year)
}
