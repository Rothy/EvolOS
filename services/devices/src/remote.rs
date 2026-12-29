//! What managers of the unit may do at this computer, what they want, and what a
//! person here wants from another one:
//! docs/adr/0073-operate-another-evolos.md
//!
//! Not built yet. The scene in QEMU waits for these lines in the log, with `{:?}` of
//! the order and the refusal, and never with a name or a key:
//!
//! | Where | Line |
//! |---|---|
//! | The computer that is asked | `remote: a manager wants Restart` |
//! | | `remote: the chat gets a question` |
//! | | `remote: agreed to Restart`, or `remote: refused: Never` |
//! | | `remote: the chat does not answer, so this computer restarts without it` |
//! | The one that asks | `remote: another computer has version 0.8.0, failed cells: 1`, only if it is new |
//! | | `remote: Restart was accepted`, or `remote: refused: Never` |
