//! `ig.task.read` v3: the Beacon Memgraph store, read through a store runner.
//!
//! Used for the public `/intelgraph/mcp` resource. This runner is the
//! controller: it holds the store binding and the record grants, and it asks
//! the store runner (the DAO, `memgraph-runner`) for one task at a time. A
//! successful answer is
//!
//! ```json
//! {"id": "task:x", "revision": 3, "status": "open",
//!  "provenance": {"store": "beacon", "graph_id": "...", "namespace": "...",
//!                 "authority_revision": 2}}
//! ```
//!
//! Order of checks:
//!
//! 1. Before the store is asked: arguments, Hotel-attested caller, resource,
//!    and a record grant for this caller, task and store binding.
//! 2. After it answers: the DAO's signature, binding, request id and task id.
//! 3. At release: the caller's expiry and the grant are checked again, and
//!    `authority_revision` comes from the grant as it stands at that moment.
//!
//! A refusal before the store, a missing task and a grant revoked while the
//! read was running all give the same `not_readable` answer. A reply that does
//! not match gives an error with nothing from the reply in it. There is no
//! other store to fall back to.

use crate::{
    Caller, MAX_TASK_REF, NOT_READABLE, REQUIRED_SCOPE, REVISION_CONFLICT, TOOL, caller_from_trust,
    now_secs, parse_input, reference,
};
use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use datasource::controller::{DatasourceProvider, DatasourceTask, ProviderOutput};
use datasource::task_dao::{
    DAO_ROLE, DaoKey, OPERATION, ReadReply, ReadRequest, StoreBinding, TaskOutcome,
};
use philotic_client::{
    GuestIdentity, IpcRequest, IpcResponse, PhiloticClient, RunnerToolDescriptor,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

/// v3: answers carry `provenance`. A new version, because the Hotel and the
/// Membrane key a tool's contract on its name and version.
pub const VERSION: u32 = 3;
/// The one public resource path this store is served on.
const RESOURCE_PATH: &str = "/intelgraph/mcp";
/// Longer than the store runner's own query deadline, and well inside the
/// datasource runtime's 75 s.
const DAO_DEADLINE: Duration = Duration::from_secs(20);

pub fn descriptor() -> RunnerToolDescriptor {
    RunnerToolDescriptor {
        name: TOOL.into(),
        version: VERSION,
        read_only: true,
        description: "Read one IntelliGraph task you have been granted: its id, status and \
                      revision, and provenance naming the store, graph, namespace and the \
                      revision of the grant that allowed the read. expected_revision is \
                      optional: if you pass it and the task's revision differs, the answer is \
                      revision_conflict."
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

/// The controller's own configuration: which resource it serves, from which
/// graph. Nothing here can come from a caller.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerBinding {
    pub resource: String,
    pub store: StoreBinding,
}

impl ControllerBinding {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path).context("read controller binding")?;
        let binding: Self = serde_json::from_str(&raw).context("parse controller binding")?;
        binding.store.validate()?;
        ensure!(
            binding.resource.starts_with("https://") && binding.resource.ends_with(RESOURCE_PATH),
            "resource must be an https address ending in {RESOURCE_PATH}"
        );
        Ok(binding)
    }
}

/// This subject, through this client, may read these tasks in this one graph
/// until `expires_at`. `revision` goes up whenever the grant changes.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreGrant {
    pub subject_ref: String,
    pub client_id: String,
    pub store: StoreBinding,
    pub task_refs: Vec<String>,
    pub revision: u64,
    pub expires_at: u64,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoreGrants {
    grants: Vec<StoreGrant>,
}

impl StoreGrants {
    /// An unreadable or malformed file grants nothing.
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .context("read grant file")
            .and_then(|raw| serde_json::from_str(&raw).context("parse grant file"))
            .unwrap_or_else(|err| {
                warn!(event = "ig_task_read", "record grants unavailable: {err:#}");
                Self::default()
            })
    }

    /// Revision of the grant that allows this read now, if one does.
    fn authority(
        &self,
        caller: &Caller,
        store: &StoreBinding,
        task: &str,
        now: u64,
    ) -> Option<u64> {
        self.grants
            .iter()
            .filter(|grant| {
                grant.subject_ref == caller.subject_ref
                    && grant.client_id == caller.client_id
                    && grant.store == *store
                    && grant.revision >= 1
                    && now < grant.expires_at
                    && grant.task_refs.iter().any(|granted| granted == task)
            })
            .map(|grant| grant.revision)
            .max()
    }
}

/// How a signed request reaches the store runner and its reply comes back.
#[async_trait]
pub trait TaskDao: Send + Sync {
    async fn read(&self, request: &ReadRequest) -> Result<ReadReply>;
}

/// Through the local Hotel. Each call uses its own short-lived guest, because
/// the runner's main connection only receives new tool calls.
pub struct HotelTaskDao {
    /// Guest id of the store runner. Always named, so the Hotel never goes
    /// looking for the role on another node.
    pub guest_id: String,
}

#[async_trait]
impl TaskDao for HotelTaskDao {
    async fn read(&self, request: &ReadRequest) -> Result<ReadReply> {
        let node = std::env::var("PHILOTIC_NODE_ID").unwrap_or_else(|_| "local-aiua-01".into());
        let role = "intel-graph-dao-reply";
        let guest_id = format!("{role}-{}", request.request_id);
        tokio::time::timeout(DAO_DEADLINE, async {
            let mut client = PhiloticClient::connect(GuestIdentity {
                guest_id: guest_id.clone(),
                role: role.into(),
                supported_tools: Vec::new(),
            })
            .await?;
            let sent = client
                .send_request(IpcRequest::EmitTask {
                    target_node: node.clone(),
                    target_role: DAO_ROLE.into(),
                    target_guest_id: Some(self.guest_id.clone()),
                    task_json: json!({
                        "action": "execute_tool",
                        "tool_name": OPERATION,
                        "arguments": request,
                        "reply_to": node,
                        "reply_role": role,
                        "reply_guest_id": guest_id,
                    })
                    .to_string(),
                })
                .await?;
            ensure!(
                matches!(sent, IpcResponse::Standard { ok: true, .. }),
                "hotel did not accept the store request"
            );
            loop {
                let IpcResponse::InboundTask { task_json, .. } = client.recv_task().await? else {
                    continue; // Hotel-wide broadcasts.
                };
                let mut reply: Value = serde_json::from_str(&task_json)?;
                if reply["action"] != "datasource_response" {
                    continue;
                }
                ensure!(
                    reply["result"]["status"] == "success",
                    "store runner could not read the task"
                );
                // No detail: a parse error can quote what the reply held.
                return serde_json::from_value(reply["result"]["data"].take())
                    .map_err(|_| anyhow::anyhow!("store runner reply has the wrong shape"));
            }
        })
        .await
        .context("store runner did not answer in time")?
    }
}

pub struct TandemReadProvider {
    binding: ControllerBinding,
    key: DaoKey,
    grants: PathBuf,
    dao: Arc<dyn TaskDao>,
    clock: fn() -> u64,
}

impl TandemReadProvider {
    pub fn new(
        binding: ControllerBinding,
        key: DaoKey,
        grants: PathBuf,
        dao: Arc<dyn TaskDao>,
    ) -> Self {
        Self {
            binding,
            key,
            grants,
            dao,
            clock: now_secs,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// The caller and the revision of the grant that lets it read this task
    /// right now, or why not.
    fn authorize(
        &self,
        task: &DatasourceTask,
        task_id: &str,
    ) -> std::result::Result<(Caller, u64), &'static str> {
        let now = (self.clock)();
        let caller = caller_from_trust(task.trust.as_ref(), now).ok_or("caller")?;
        let resource = task.trust.as_ref().and_then(|t| t["resource"].as_str());
        if resource != Some(self.binding.resource.as_str()) {
            return Err("resource");
        }
        StoreGrants::load(&self.grants)
            .authority(&caller, &self.binding.store, task_id, now)
            .map(|revision| (caller, revision))
            .ok_or("grant")
    }

    pub async fn answer(&self, task: &DatasourceTask) -> Result<Value> {
        ensure!(task.kind.as_str() == TOOL, "ig runner serves only {TOOL}");
        let input = parse_input(&task.parameters)?;
        let turn_ref = task.turn_id.as_deref().map(reference).unwrap_or_default();
        // A refusal names the call it belongs to, never the task, not even as
        // a hash.
        let not_readable = |why: &str| {
            info!(event = "ig_task_read", version = VERSION, outcome = "not_readable",
                reason = why, %turn_ref, scope = REQUIRED_SCOPE);
            json!({"error": NOT_READABLE})
        };

        if let Err(why) = self.authorize(task, &input.task_ref) {
            return Ok(not_readable(why));
        }

        let store = &self.binding.store;
        let request_id = uuid::Uuid::new_v4().to_string();
        let request = ReadRequest::sign(
            &self.key,
            store,
            &request_id,
            &input.task_ref,
            (self.clock)(),
        );
        let outcome = self
            .dao
            .read(&request)
            .await
            .and_then(|reply| reply.accept(&self.key, &request))
            .inspect_err(|err| {
                warn!(event = "ig_task_read", version = VERSION, outcome = "withheld",
                    %turn_ref, %request_id, "{err:#}");
            })?;

        // The read took time. Only authority that still stands releases it.
        let (caller, authority_revision) = match self.authorize(task, &input.task_ref) {
            Ok(authority) => authority,
            Err(_) => return Ok(not_readable("revoked")),
        };
        let TaskOutcome::Found { revision, status } = outcome else {
            return Ok(not_readable("missing"));
        };

        let provenance = json!({
            "store": store.store,
            "graph_id": store.graph_id,
            "namespace": store.namespace,
            "authority_revision": authority_revision,
        });
        let conflict = input
            .expected_revision
            .is_some_and(|expected| expected != revision);
        info!(event = "ig_task_read", version = VERSION,
            outcome = if conflict { "revision_conflict" } else { "ok" },
            %turn_ref, %request_id,
            task_ref = %reference(&input.task_ref),
            caller_ref = %caller.subject_ref,
            client_id = %caller.client_id,
            store = %store.store, graph_id = %store.graph_id, namespace = %store.namespace,
            authority_revision, revision);
        if conflict {
            return Ok(
                json!({"error": REVISION_CONFLICT, "current_revision": revision,
                "provenance": provenance}),
            );
        }
        Ok(
            json!({"id": input.task_ref, "revision": revision, "status": status,
            "provenance": provenance}),
        )
    }
}

#[async_trait]
impl DatasourceProvider for TandemReadProvider {
    fn id(&self) -> &str {
        "intel-graph-task-read"
    }

    fn tool_descriptors(&self) -> Vec<RunnerToolDescriptor> {
        vec![descriptor()]
    }

    fn supports(&self, task: &DatasourceTask) -> bool {
        task.kind.as_str() == TOOL
    }

    async fn invoke(&self, task: &DatasourceTask) -> Result<ProviderOutput> {
        self.answer(task).await.map(ProviderOutput::ResultSet)
    }
}

#[cfg(test)]
mod tests;
