//! Stateful engine session owning slots, command execution, undo/redo history, debug logs, and events.

use std::any::{Any, TypeId};
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::registry::{
    BeforeCommand, CommandInfo, CommandRegistry, CommandSpec, Install, SlotInit, Table, always_enabled, parse_params,
};
use crate::{CommandInvocation, CommandOutput, CommandSource, EngineError, EngineEvent, Result};

const DEFAULT_MAX_HISTORY: usize = 100;
const MAX_DEBUG_LOGS: usize = 200;

/// Recorded command entry for deterministic replay.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JournalEntry {
    pub seq: u64,
    pub source: CommandSource,
    pub invocation: CommandInvocation,
}

/// Recorded debug trace entry emitted whenever a command runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DebugLogEntry {
    pub seq: u64,
    pub source: CommandSource,
    pub command_id: String,
    pub params: Value,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub duration_us: u64,
    pub cli_equivalent: String,
}

/// Summary of one history state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntryInfo {
    pub id: u64,
    pub label: String,
    pub is_current: bool,
}

#[derive(Clone)]
struct SlotSnapshot {
    type_id: TypeId,
    data: Arc<dyn Any + Send + Sync>,
}

#[derive(Clone)]
struct HistoryState {
    id: u64,
    label: String,
    snapshots: Vec<SlotSnapshot>,
}

/// Engine session: single control entry point for CLI, automation, and any UI shell.
pub struct Session {
    registry: CommandRegistry,
    slots: BTreeMap<TypeId, Box<dyn Any + Send + Sync>>,
    slot_meta: Vec<SlotInit>,
    before_commands: Vec<BeforeCommand>,
    undo: VecDeque<HistoryState>,
    redo: Vec<HistoryState>,
    current_history: HistoryState,
    max_history: usize,
    next_history_id: u64,
    journal: Vec<JournalEntry>,
    next_seq: u64,
    debug_enabled: bool,
    stderr_logging: bool,
    debug_logs: VecDeque<DebugLogEntry>,
    next_debug_seq: u64,
    revision: u64,
    events: Vec<EngineEvent>,
}

impl Session {
    /// Builds a session with the core table plus all tables/slots from `install`.
    pub fn from_install(mut install: Install) -> Self {
        install.add_table(core_table());
        let init_hooks = std::mem::take(&mut install.init_hooks);
        let registry = CommandRegistry::from_install(&install);
        let mut slots = BTreeMap::new();
        for meta in &install.slots {
            slots.insert(meta.type_id, (meta.init)());
        }
        let initial_snaps = capture_snapshots(&slots, &install.slots);
        let stderr_logging = std::env::var("PHOTON_IMAGE_VIEWER_DEBUG_LOG").is_ok_and(|v| v == "1" || v == "true");
        let mut session = Self {
            registry,
            slots,
            slot_meta: install.slots,
            before_commands: install.before_commands,
            undo: VecDeque::new(),
            redo: Vec::new(),
            current_history: HistoryState { id: 1, label: "Initial".to_string(), snapshots: initial_snaps },
            max_history: DEFAULT_MAX_HISTORY,
            next_history_id: 2,
            journal: Vec::new(),
            next_seq: 1,
            debug_enabled: true,
            stderr_logging,
            debug_logs: VecDeque::new(),
            next_debug_seq: 1,
            revision: 1,
            events: Vec::new(),
        };
        for hook in init_hooks {
            let _ = hook(&mut session);
        }
        session
    }

    pub fn registry(&self) -> &CommandRegistry {
        &self.registry
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Advances the session revision counter when background tasks mutate a slot outside `execute`.
    pub fn bump_revision(&mut self) -> u64 {
        self.revision = self.revision.saturating_add(1);
        self.revision
    }

    pub fn set_stderr_logging(&mut self, enabled: bool) {
        self.stderr_logging = enabled;
    }

    /// Lists all commands along with their live `enabled` status in this session.
    pub fn command_infos(&self) -> Vec<CommandInfo> {
        self.registry
            .specs()
            .map(|spec| {
                let (enabled, disabled_reason) = match (spec.enabled)(self) {
                    Ok(()) => (true, None),
                    Err(reason) => (false, Some(reason)),
                };
                CommandInfo {
                    id: spec.id.to_string(),
                    label: spec.label.to_string(),
                    summary: spec.summary.to_string(),
                    params_schema: spec.params_schema.clone(),
                    journal: spec.journal,
                    undoable: spec.undoable,
                    enabled,
                    disabled_reason,
                }
            })
            .collect()
    }

    /// Immutable access to a registered module slot.
    pub fn slot<T: 'static>(&self) -> Result<&T> {
        self.slots
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
            .ok_or(EngineError::MissingSlot(std::any::type_name::<T>()))
    }

    /// Mutable access to a registered module slot.
    pub fn slot_mut<T: 'static>(&mut self) -> Result<&mut T> {
        self.slots
            .get_mut(&TypeId::of::<T>())
            .and_then(|b| b.downcast_mut::<T>())
            .ok_or(EngineError::MissingSlot(std::any::type_name::<T>()))
    }

    pub fn journal(&self) -> &[JournalEntry] {
        &self.journal
    }

    pub fn debug_logs(&self) -> &VecDeque<DebugLogEntry> {
        &self.debug_logs
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Returns `(undo_count, redo_count)` for memory/history accounting.
    pub fn history_depth(&self) -> (usize, usize) {
        (self.undo.len(), self.redo.len())
    }

    /// Drops all undo and redo snapshots while preserving the current session state.
    /// Returns the number of dropped history states.
    pub fn clear_history(&mut self) -> usize {
        let cleared = self.undo.len().saturating_add(self.redo.len());
        self.undo.clear();
        self.redo.clear();
        self.current_history.snapshots = capture_snapshots(&self.slots, &self.slot_meta);
        self.revision = self.revision.saturating_add(1);
        self.events.push(EngineEvent::HistoryChanged {
            label: self.current_history.label.clone(),
            can_undo: false,
            can_redo: false,
            revision: self.revision,
        });
        cleared
    }

    pub fn drain_events(&mut self) -> Vec<EngineEvent> {
        std::mem::take(&mut self.events)
    }

    pub fn history_entries(&self) -> Vec<HistoryEntryInfo> {
        let mut out = Vec::with_capacity(self.undo.len() + 1 + self.redo.len());
        for s in &self.undo {
            out.push(HistoryEntryInfo { id: s.id, label: s.label.clone(), is_current: false });
        }
        out.push(HistoryEntryInfo {
            id: self.current_history.id,
            label: self.current_history.label.clone(),
            is_current: true,
        });
        for s in self.redo.iter().rev() {
            out.push(HistoryEntryInfo { id: s.id, label: s.label.clone(), is_current: false });
        }
        out
    }

    /// Executes a command with [`CommandSource::Internal`].
    pub fn execute(&mut self, cmd: CommandInvocation) -> Result<CommandOutput> {
        self.execute_from(CommandSource::Internal, cmd)
    }

    /// Executes a command from an explicit [`CommandSource`], recording debug logs, history, and journal.
    pub fn execute_from(&mut self, source: CommandSource, cmd: CommandInvocation) -> Result<CommandOutput> {
        let start = Instant::now();
        let outcome = self.run_checked(&source, &cmd);
        let duration_us = u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);

        if self.debug_enabled && cmd.id != "engine.debug.logs" {
            self.record_debug_log(source, &cmd, &outcome, duration_us);
        }

        outcome
    }

    fn run_checked(&mut self, source: &CommandSource, cmd: &CommandInvocation) -> Result<CommandOutput> {
        let spec = self.registry.find(&cmd.id).cloned().ok_or_else(|| EngineError::UnknownCommand(cmd.id.clone()))?;

        if let Err(reason) = (spec.enabled)(self) {
            return Err(EngineError::Disabled { command: cmd.id.clone(), reason });
        }

        for index in 0..self.before_commands.len() {
            let before = self.before_commands[index];
            before(self, &spec)?;
        }
        let data = (spec.run)(self, &cmd.params)?;

        if spec.undoable {
            self.record_history(spec.label);
        } else if spec.journal {
            self.revision = self.revision.saturating_add(1);
        }

        let journal_seq = if spec.journal {
            let seq = self.next_seq;
            self.next_seq = self.next_seq.saturating_add(1);
            self.journal.push(JournalEntry { seq, source: source.clone(), invocation: cmd.clone() });
            Some(seq)
        } else {
            None
        };

        self.events.push(EngineEvent::CommandExecuted {
            command_id: cmd.id.clone(),
            journal_seq,
            revision: self.revision,
        });
        Ok(CommandOutput { command_id: cmd.id.clone(), data })
    }

    fn record_debug_log(
        &mut self,
        source: CommandSource,
        cmd: &CommandInvocation,
        outcome: &Result<CommandOutput>,
        duration_us: u64,
    ) {
        let seq = self.next_debug_seq;
        self.next_debug_seq = self.next_debug_seq.saturating_add(1);
        let (ok, error) = match outcome {
            Ok(_) => (true, None),
            Err(e) => (false, Some(e.to_string())),
        };
        let cli_equivalent = cmd.to_cli_string();
        if self.stderr_logging {
            let status = error.as_deref().unwrap_or("ok");
            eprintln!("[photon-image-viewer][#{seq}] source={source:?} cmd={} ({duration_us}us) -> {status}", cmd.id);
        }
        if self.debug_logs.len() >= MAX_DEBUG_LOGS {
            let _ = self.debug_logs.pop_front();
        }
        self.debug_logs.push_back(DebugLogEntry {
            seq,
            source,
            command_id: cmd.id.clone(),
            params: cmd.params.clone(),
            ok,
            error,
            duration_us,
            cli_equivalent,
        });
        self.events.push(EngineEvent::DebugLogged { seq, command_id: cmd.id.clone() });
    }

    /// Executes a sequence of commands in order, stopping on the first error.
    pub fn execute_batch(&mut self, commands: &[CommandInvocation]) -> Result<Vec<CommandOutput>> {
        self.execute_batch_from(CommandSource::Internal, commands)
    }

    pub fn execute_batch_from(
        &mut self,
        source: CommandSource,
        commands: &[CommandInvocation],
    ) -> Result<Vec<CommandOutput>> {
        let mut out = Vec::with_capacity(commands.len());
        for cmd in commands {
            out.push(self.execute_from(source.clone(), cmd.clone())?);
        }
        Ok(out)
    }

    pub fn undo(&mut self) -> Result<()> {
        let prev = self.undo.pop_back().ok_or(EngineError::HistoryEmpty("undo"))?;
        let cur = std::mem::replace(&mut self.current_history, prev);
        self.redo.push(cur);
        restore_snapshots(&mut self.slots, &self.slot_meta, &self.current_history.snapshots);
        self.revision = self.revision.saturating_add(1);
        self.events.push(EngineEvent::HistoryChanged {
            label: self.current_history.label.clone(),
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            revision: self.revision,
        });
        Ok(())
    }

    pub fn redo(&mut self) -> Result<()> {
        let next = self.redo.pop().ok_or(EngineError::HistoryEmpty("redo"))?;
        let cur = std::mem::replace(&mut self.current_history, next);
        self.undo.push_back(cur);
        restore_snapshots(&mut self.slots, &self.slot_meta, &self.current_history.snapshots);
        self.revision = self.revision.saturating_add(1);
        self.events.push(EngineEvent::HistoryChanged {
            label: self.current_history.label.clone(),
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            revision: self.revision,
        });
        Ok(())
    }

    fn record_history(&mut self, label: &str) {
        let snapshots = capture_snapshots(&self.slots, &self.slot_meta);
        let next = HistoryState { id: self.next_history_id, label: label.to_string(), snapshots };
        self.next_history_id = self.next_history_id.saturating_add(1);
        let prev = std::mem::replace(&mut self.current_history, next);
        self.undo.push_back(prev);
        self.redo.clear();
        while self.undo.len() > self.max_history {
            let _ = self.undo.pop_front();
        }
        self.revision = self.revision.saturating_add(1);
        self.events.push(EngineEvent::HistoryChanged {
            label: self.current_history.label.clone(),
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
            revision: self.revision,
        });
    }
}

fn capture_snapshots(slots: &BTreeMap<TypeId, Box<dyn Any + Send + Sync>>, meta: &[SlotInit]) -> Vec<SlotSnapshot> {
    let mut out = Vec::new();
    for m in meta {
        if let Some(clone_fn) = m.clone_snapshot
            && let Some(slot) = slots.get(&m.type_id)
        {
            out.push(SlotSnapshot { type_id: m.type_id, data: clone_fn(slot.as_ref()) });
        }
    }
    out
}

fn restore_snapshots(
    slots: &mut BTreeMap<TypeId, Box<dyn Any + Send + Sync>>,
    meta: &[SlotInit],
    snaps: &[SlotSnapshot],
) {
    for snap in snaps {
        if let Some(m) = meta.iter().find(|m| m.type_id == snap.type_id)
            && let Some(restore_fn) = &m.restore_snapshot
            && let Some(slot) = slots.get_mut(&snap.type_id)
        {
            restore_fn(slot.as_mut(), snap.data.as_ref());
        }
    }
}

/// Core kernel commands present in every session.
pub fn core_table() -> Table {
    ("engine-core", || {
        let mut specs = base_core_specs();
        specs.extend(debug_core_specs());
        specs
    })
}

fn base_core_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "engine.commands",
            label: "List Commands",
            summary: "List all registered commands with live enablement status",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |session, _| Ok(serde_json::to_value(session.command_infos()).unwrap_or(Value::Null)),
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "engine.history.undo",
            label: "Undo",
            summary: "Undo the last undoable command",
            params_schema: json!({ "type": "object" }),
            enabled: |s| {
                if s.can_undo() { Ok(()) } else { Err("nothing to undo".to_string()) }
            },
            run: |session, _| {
                session.undo()?;
                Ok(json!({ "can_undo": session.can_undo(), "can_redo": session.can_redo() }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "engine.history.redo",
            label: "Redo",
            summary: "Redo the previously undone command",
            params_schema: json!({ "type": "object" }),
            enabled: |s| {
                if s.can_redo() { Ok(()) } else { Err("nothing to redo".to_string()) }
            },
            run: |session, _| {
                session.redo()?;
                Ok(json!({ "can_undo": session.can_undo(), "can_redo": session.can_redo() }))
            },
            journal: true,
            undoable: false,
        },
        CommandSpec {
            id: "engine.history.list",
            label: "List History",
            summary: "Return all history states in chronological order",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |session, _| Ok(serde_json::to_value(session.history_entries()).unwrap_or(Value::Null)),
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "engine.journal",
            label: "Export Journal",
            summary: "Return all journaled command invocations",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |session, _| Ok(serde_json::to_value(session.journal()).unwrap_or(Value::Null)),
            journal: false,
            undoable: false,
        },
    ]
}

fn debug_core_specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "engine.debug.logs",
            label: "Debug Logs",
            summary: "Return recorded command debug trace entries",
            params_schema: json!({ "type": "object" }),
            enabled: always_enabled,
            run: |session, _| Ok(serde_json::to_value(session.debug_logs()).unwrap_or(Value::Null)),
            journal: false,
            undoable: false,
        },
        CommandSpec {
            id: "engine.debug.set",
            label: "Configure Debug Logging",
            summary: "Enable/disable debug log recording, stderr output, or clear logs",
            params_schema: json!({
                "type": "object",
                "properties": {
                    "enabled": { "type": "boolean" },
                    "stderr": { "type": "boolean" },
                    "clear": { "type": "boolean" }
                }
            }),
            enabled: always_enabled,
            run: |session, params| {
                #[derive(Deserialize)]
                struct P {
                    enabled: Option<bool>,
                    stderr: Option<bool>,
                    clear: Option<bool>,
                }
                let p: P = parse_params("engine.debug.set", params)?;
                if let Some(enabled) = p.enabled {
                    session.debug_enabled = enabled;
                }
                if let Some(stderr) = p.stderr {
                    session.stderr_logging = stderr;
                }
                if p.clear.unwrap_or(false) {
                    session.debug_logs.clear();
                }
                Ok(json!({
                    "enabled": session.debug_enabled,
                    "stderr": session.stderr_logging,
                    "log_count": session.debug_logs.len()
                }))
            },
            journal: false,
            undoable: false,
        },
    ]
}
