//! Installing EvolOS on a disk, after a person chose it and agreed.

use serde::{Deserialize, Serialize};

/// The installer reports how far it is. The last message is `Done` or `Failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallEvent {
    Progress { percent: u8 },
    Done,
    Failed(InstallProblem),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InstallProblem {
    /// What EvolOS started from cannot be read, or it changed meanwhile.
    Source,
    /// The files do not fit twice. Nothing was changed.
    TooSmall,
    /// The disk is gone, or it does not keep what was written.
    Disk,
}
