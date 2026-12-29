//! The window and the core talk in lines of text over the core's own input and
//! output. No network port is opened, so nothing else can connect.
//!
//! The window sends a request on one line. The core answers with lines of
//! `kind text`, ending with `done`.

pub mod link;

/// First line from the core, followed by the Linux distribution's name.
pub const READY: &str = "aria-core-ready";

/// Reports Claude Code's sign-in. Answers with [`STATUS`], [`IGNORED`] or [`MISSING`].
pub const CLAUDE_STATUS: &str = "claude-status";
/// Asks Claude for one short reply. Answers with [`OUT`], [`ERR`], [`EXIT`] or [`TIMEOUT`].
pub const CLAUDE_TEST: &str = "claude-test";

pub const STATUS: &str = "status";
pub const IGNORED: &str = "ignored";
pub const MISSING: &str = "missing";
pub const OUT: &str = "out";
pub const ERR: &str = "err";
pub const EXIT: &str = "exit";
pub const TIMEOUT: &str = "timeout";
pub const DONE: &str = "done";
