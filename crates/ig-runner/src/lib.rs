//! IntelliGraph runner guest: `ig.task.read`.
//!
//! It runs in one of two modes, never both. [`tandem`] serves v3 from the
//! Beacon Memgraph through a store runner. The rest of this page is v2, which
//! reads a local SQLite store.
//!
//! Serves one read-only task tool against an IntelliGraph SQLite store and
//! answers with the contract shape `{id, revision, status}`
//! (docs/architecture/IG_TASK_READ_MEMBRANE_CONTRACT.md).
//!
//! The Hotel admits the caller and attaches a trust context to the task's top
//! level. This runner reads only that context, never anything inside
//! `arguments`, and refuses every call that is not an OAuth resource call with
//! the `ig:task.read` scope.
//!
//! Interim (v1) record grant: until the Hotel runs the record-grant check
//! (contract section 5, row 10), the runner does it, default-deny, from a
//! root-managed grant file. The file is for UAT only, on the owner's own
//! tasks, and retires when the shared record-grant design replaces it. Every
//! refusal, whether the task is missing or not granted, returns the same
//! `not_readable` answer, so a caller cannot learn whether a task exists.
//!
//! `revision` is a count of recorded changes to the task (1 plus the
//! mutations that target it). It is shown only as that count: it does not
//! prove the answer is fresh, and a read does not have to supply it.
//!
//! When the operator configures it, the runner also serves Beacon build
//! approvals (`ig.build.pending.list`, `ig.build.approval.submit`); see
//! [`build_approval`]. They use their own scope and allowlist and never touch
//! the graph store.

use anyhow::{Context, Result};
use async_trait::async_trait;
use datasource::controller::{
    CONTRACT_ERROR_MARKER, DatasourceProvider, DatasourceTask, ProviderOutput,
};
use philotic_client::RunnerToolDescriptor;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use tracing::{info, warn};

/// Exposed, runner and action name of the one tool this runner serves.
pub const TOOL: &str = "ig.task.read";
/// Descriptor version. The Membrane projection is keyed on name and version.
/// v2: `expected_revision` became optional and `revision` became a change
/// count. A v1 advertisement promised a required revision, so the change is
/// a new version rather than a silent edit of v1.
pub const VERSION: u32 = 2;
/// The OAuth scope the issuer grants for this resource.
pub const REQUIRED_SCOPE: &str = "ig:task.read";
/// One answer for no-grant and no-such-task (contract section 5).
pub const NOT_READABLE: &str = "not_readable";
pub const REVISION_CONFLICT: &str = "revision_conflict";
const MAX_TASK_REF: usize = 200;

pub mod build_approval;
pub mod tandem;

pub fn task_read_descriptor() -> RunnerToolDescriptor {
    RunnerToolDescriptor {
        name: TOOL.into(),
        version: VERSION,
        read_only: true,
        description: "Read one IntelliGraph task you have been granted: its id, status and \
                      revision. The revision counts the task's recorded changes; it is not \
                      proof that the answer is fresh. expected_revision is optional: if you \
                      pass it and the count differs, the answer is revision_conflict."
            .into(),
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["task_ref"],
            "properties": {
                "task_ref": {"type": "string", "minLength": 1, "maxLength": MAX_TASK_REF},
                "expected_revision": {"type": "integer", "minimum": 1}
            }
        }),
    }
}

/// Arguments as the descriptor allows them. The Membrane already validated
/// them; the runner checks again because it is the last line before the store.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    task_ref: String,
    #[serde(default)]
    expected_revision: Option<u64>,
}

fn parse_input(parameters: &Value) -> Result<Input> {
    let input: Input = serde_json::from_value(parameters.clone())
        .map_err(|_| anyhow::anyhow!("{CONTRACT_ERROR_MARKER} invalid ig.task.read arguments"))?;
    anyhow::ensure!(
        !input.task_ref.is_empty()
            && input.task_ref.chars().count() <= MAX_TASK_REF
            && input.expected_revision.is_none_or(|revision| revision >= 1),
        "{CONTRACT_ERROR_MARKER} invalid ig.task.read arguments"
    );
    Ok(input)
}

/// The admitted caller, as the Hotel attested it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub subject_ref: String,
    pub client_id: String,
}

/// Accept only a Hotel-built OAuth resource trust context for this tool's
/// scope that has not expired.
pub fn caller_from_trust(trust: Option<&Value>, now: u64) -> Option<Caller> {
    caller_from_trust_for(trust, REQUIRED_SCOPE, now)
}

/// Same check for another of this runner's scopes.
pub fn caller_from_trust_for(trust: Option<&Value>, scope: &str, now: u64) -> Option<Caller> {
    let trust = trust?.as_object()?;
    if trust.get("scheme")?.as_str()? != "oauth_resource"
        || trust.get("scope")?.as_str()? != scope
        || trust.get("expires_at")?.as_u64()? <= now
    {
        return None;
    }
    let subject_ref = trust.get("subject_ref")?.as_str()?;
    let client_id = trust.get("client_id")?.as_str()?;
    let hex32 = subject_ref.len() == 32 && subject_ref.bytes().all(|b| b.is_ascii_hexdigit());
    (hex32 && !client_id.is_empty()).then(|| Caller {
        subject_ref: subject_ref.to_owned(),
        client_id: client_id.to_owned(),
    })
}

/// One record grant: this subject, through this client, may read these tasks
/// until `expires_at` (unix seconds).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordGrant {
    pub subject_ref: String,
    pub client_id: String,
    pub task_refs: Vec<String>,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantFile {
    pub grants: Vec<RecordGrant>,
}

impl GrantFile {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path).context("read grant file")?;
        serde_json::from_str(&raw).context("parse grant file")
    }

    pub fn allows(&self, caller: &Caller, task_ref: &str, now: u64) -> bool {
        self.grants.iter().any(|grant| {
            grant.subject_ref == caller.subject_ref
                && grant.client_id == caller.client_id
                && now < grant.expires_at
                && grant.task_refs.iter().any(|granted| granted == task_ref)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRecord {
    pub id: String,
    pub revision: u64,
    pub status: String,
}

/// Read-only view of the IntelliGraph SQLite store.
#[derive(Debug, Clone)]
pub struct GraphStore {
    path: PathBuf,
}

impl GraphStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// One task node by exact id. Revision v1 is 1 plus the number of
    /// recorded mutations that target the node: a change count, not a
    /// freshness proof. (A shared revision design is pending.)
    pub fn read_task(&self, id: &str) -> Result<Option<TaskRecord>> {
        use rusqlite::{OpenFlags, OptionalExtension};
        let conn = rusqlite::Connection::open_with_flags(
            &self.path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .context("open graph store read-only")?;
        conn.pragma_update(None, "query_only", "ON")?;
        // One read transaction, so the node and its change count come from the
        // same snapshot of the store, whatever the caller passed.
        let tx = conn.unchecked_transaction()?;
        let row: Option<String> = tx
            .query_row(
                "SELECT properties FROM nodes WHERE id = ?1 AND kind = 'task'",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(properties) = row else {
            return Ok(None);
        };
        let mutations: u64 = tx.query_row(
            "SELECT COUNT(*) FROM mutations WHERE target_node = ?1",
            [id],
            |row| row.get(0),
        )?;
        tx.finish()?;
        let status = serde_json::from_str::<Value>(&properties)
            .ok()
            .and_then(|p| p.get("status").and_then(Value::as_str).map(str::to_owned))
            .unwrap_or_else(|| "unknown".into());
        Ok(Some(TaskRecord {
            id: id.to_owned(),
            revision: mutations.saturating_add(1),
            status,
        }))
    }
}

/// Opaque ref for telemetry: never log a task ref or subject in clear.
pub(crate) fn reference(value: &str) -> String {
    blake3::hash(value.as_bytes()).to_hex()[..32].to_owned()
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct TaskReadProvider {
    store: GraphStore,
    grants: Option<PathBuf>,
    clock: fn() -> u64,
}

impl TaskReadProvider {
    /// `grants` unset means no record grants: every call is not readable.
    pub fn new(store: GraphStore, grants: Option<PathBuf>) -> Self {
        Self {
            store,
            grants,
            clock: now_secs,
        }
    }

    #[cfg(test)]
    fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// The whole decision, in contract order: caller, record grant, existence,
    /// then revision. Revision conflict is reported only after the grant, and
    /// only when the caller passed an expected revision.
    pub fn answer(&self, task: &DatasourceTask) -> Result<Value> {
        anyhow::ensure!(task.kind.as_str() == TOOL, "ig runner serves only {TOOL}");
        let input = parse_input(&task.parameters)?;
        let now = (self.clock)();
        let task_ref = reference(&input.task_ref);
        let not_readable = |why: &str| {
            info!(event = "ig_task_read", outcome = "not_readable", reason = why, %task_ref);
            json!({"error": NOT_READABLE})
        };
        let Some(caller) = caller_from_trust(task.trust.as_ref(), now) else {
            return Ok(not_readable("caller"));
        };
        let grants = match &self.grants {
            Some(path) => GrantFile::load(path).unwrap_or_else(|err| {
                warn!(event = "ig_task_read", "record grants unavailable: {err:#}");
                GrantFile::default()
            }),
            None => GrantFile::default(),
        };
        if !grants.allows(&caller, &input.task_ref, now) {
            return Ok(not_readable("grant"));
        }
        let Some(record) = self.store.read_task(&input.task_ref)? else {
            return Ok(not_readable("missing"));
        };
        if input
            .expected_revision
            .is_some_and(|expected| expected != record.revision)
        {
            info!(event = "ig_task_read", outcome = "revision_conflict", %task_ref);
            return Ok(json!({"error": REVISION_CONFLICT, "current_revision": record.revision}));
        }
        info!(event = "ig_task_read", outcome = "ok", %task_ref);
        Ok(json!({"id": record.id, "revision": record.revision, "status": record.status}))
    }
}

#[async_trait]
impl DatasourceProvider for TaskReadProvider {
    fn id(&self) -> &str {
        "intel-graph-task-read"
    }

    fn tool_descriptors(&self) -> Vec<RunnerToolDescriptor> {
        vec![task_read_descriptor()]
    }

    fn supports(&self, task: &DatasourceTask) -> bool {
        task.kind.as_str() == TOOL
    }

    async fn invoke(&self, task: &DatasourceTask) -> Result<ProviderOutput> {
        let provider = TaskReadProvider {
            store: self.store.clone(),
            grants: self.grants.clone(),
            clock: self.clock,
        };
        let task = task.clone();
        let answer = tokio::task::spawn_blocking(move || provider.answer(&task))
            .await
            .context("ig.task.read worker")??;
        Ok(ProviderOutput::ResultSet(answer))
    }
}

#[cfg(test)]
mod tests;
