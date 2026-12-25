//! Domain-agnostic engine kernel (`L0`).
//!
//! Provides the [`Session`] runtime, [`CommandRegistry`], [`Install`] module assembly, typed
//! per-session state [`Slot`](registry::SlotInit)s, generic snapshot-based undo/redo history,
//! debug execution logging with [`CommandSource`], and a deterministic [`JournalEntry`] log.

pub mod apischema;
pub mod registry;
pub mod session;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use registry::{CommandRegistry, CommandSpec, Install, SlotInit, Table};
pub use session::{DebugLogEntry, HistoryEntryInfo, JournalEntry, Session};

/// Origin of a command invocation for auditability and debug logging.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandSource {
    #[default]
    Internal,
    Cli,
    Rpc,
    Gui {
        window_id: String,
        control_id: String,
    },
}

/// Serializable command invocation dispatched to [`Session::execute`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandInvocation {
    pub id: String,
    #[serde(default)]
    pub params: Value,
}

impl CommandInvocation {
    pub fn new(id: impl Into<String>, params: Value) -> Self {
        Self { id: id.into(), params }
    }

    /// Formats this invocation as a reproducible `photon-image-viewer-cli run` command.
    pub fn to_cli_string(&self) -> String {
        let json = serde_json::to_string(&self.params).unwrap_or_else(|_| "{}".to_string());
        format!("photon-image-viewer-cli run {} --params '{}'", self.id, json)
    }
}

/// Structured output returned by every command execution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandOutput {
    pub command_id: String,
    pub data: Value,
}

/// Events emitted by the engine whenever commands or history mutate session state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EngineEvent {
    CommandExecuted { command_id: String, journal_seq: Option<u64>, revision: u64 },
    HistoryChanged { label: String, can_undo: bool, can_redo: bool, revision: u64 },
    DebugLogged { seq: u64, command_id: String },
}

/// Errors produced during command validation or execution.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("unknown command: {0}")]
    UnknownCommand(String),
    #[error("command `{command}` is disabled: {reason}")]
    Disabled { command: String, reason: String },
    #[error("invalid parameters for `{command}`: {message}")]
    InvalidParams { command: String, message: String },
    #[error("slot `{0}` is not registered in this session")]
    MissingSlot(&'static str),
    #[error("nothing to {0}")]
    HistoryEmpty(&'static str),
    #[error("{0}")]
    Failed(String),
}

pub type Result<T> = std::result::Result<T, EngineError>;
