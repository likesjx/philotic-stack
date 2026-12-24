//! `ig.task.read` v3: the Beacon Memgraph store, read through a store runner.
//!
//! Used for the public `/intelgraph/mcp` resource. This runner is the
//! controller: it holds the store binding and the record grants, and it asks
//! the store runner (the DAO, `memgraph-runner`) for one task at a time. A
//! successful answer is
//!
//! ```json
//! {"id": "task:x", "revision": 3, "status": "in_progress",
//!  "provenance": {"store": "beacon", "graph_id": "...", "namespace": "...",
//!                 "authority_revision": 2}}
//! ```
//!
//! Order of checks:
//!
//! 1. Before the store is asked: arguments, Hotel-attested caller, issuer and
//!    resource, and a record grant for this caller and task (see [`grants`]).
//! 2. After it answers: the DAO's signature, and that the reply is for exactly
//!    this request and this store.
//! 3. At release: the caller's expiry and the grant are checked again, and
//!    `authority_revision` comes from the grant as it stands at that moment.
//!
//! A refusal before the store, a missing task and a grant revoked while the
//! read was running all give the same `not_readable` answer. A reply that does
//! not match gives an error with nothing from the reply in it. There is no
//! other store to fall back to.
//!
//! Until step 3 has passed, a log line names only the request's own random id.
//! The task appears, as a hash, in the one line for an answer that is released.

use crate::{
    Caller, MAX_TASK_REF, NOT_READABLE, REQUIRED_SCOPE, REVISION_CONFLICT, TOOL, caller_from_trust,
    now_secs, parse_input, reference,
};
use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use datasource::controller::{DatasourceProvider, DatasourceTask, ProviderOutput};
use datasource::protected_file::{self, Access};
use datasource::task_dao::{
    DAO_ROLE, GrantRef, Link, OPERATION, Party, Peer, ReadReply, ReadRequest, StoreBinding,
    TaskOutcome,
};
use grants::{Authority, Grants};
use philotic_client::{
    GuestIdentity, IpcRequest, IpcResponse, PhiloticClient, RunnerToolDescriptor,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use tracing::{info, warn};

pub mod grants;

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

/// The controller's own configuration: which resource it serves, for which
/// issuer, from which graph, and which store runner it asks. Nothing here can
/// come from a caller.
///
/// The operator writes it as `root` and puts a new version in place with a
/// rename. It is read once, when the runner starts.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControllerBinding {
    pub resource: String,
    pub issuer: String,
    pub store: StoreBinding,
    pub runner: Party,
    pub store_runner: Peer,
}

/// `https://`, a plain host with an optional port, and what follows it.
fn https_parts(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let (name, port) = host.split_once(':').unwrap_or((host, "443"));
    let plain = |text: &str, also: &[u8]| {
        text.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || also.contains(&b))
    };
    let host_ok = !name.is_empty() && plain(name, b".-") && port.parse::<u16>().is_ok();
    let path_ok = path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"/._~-".contains(&b))
        && !path.split('/').any(|part| part == "." || part == "..");
    (host_ok && path_ok).then_some((host, path))
}

impl ControllerBinding {
    /// `publisher` is the user who may write it: `root`, outside tests.
    pub fn load(path: &Path, publisher: u32) -> Result<Self> {
        let raw = protected_file::read(path, Access::Published { by: publisher })
            .context("controller binding")?;
        let binding: Self = serde_json::from_str(&raw).context("parse controller binding")?;
        binding.store.validate()?;
        ensure!(
            https_parts(&binding.resource).is_some_and(|(_, path)| path == RESOURCE_PATH),
            "resource must be https, a host and exactly {RESOURCE_PATH}"
        );
        ensure!(
            https_parts(&binding.issuer).is_some(),
            "issuer must be an https origin with an optional path"
        );
        Ok(binding)
    }
}

/// How a signed request reaches the store runner and its reply comes back.
#[async_trait]
pub trait TaskDao: Send + Sync {
    async fn read(&self, request: &ReadRequest) -> Result<ReadReply>;
}

/// Through the local Hotel. Each call uses its own short-lived guest, because
/// the runner's main connection only receives new tool calls.
pub struct HotelTaskDao;

#[async_trait]
impl TaskDao for HotelTaskDao {
    async fn read(&self, request: &ReadRequest) -> Result<ReadReply> {
        // Always this Hotel and one named guest, so the Hotel never goes
        // looking for the role on another node.
        let node = request.audience.hotel.clone();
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
                    target_guest_id: Some(request.audience.guest.clone()),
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
    resource: String,
    issuer: String,
    store: StoreBinding,
    link: Link,
    grants: Grants,
    dao: Arc<dyn TaskDao>,
    clock: fn() -> u64,
}

impl TandemReadProvider {
    /// `key_file` holds this runner's own signing key.
    pub fn new(
        binding: ControllerBinding,
        key_file: &Path,
        grants: Grants,
        dao: Arc<dyn TaskDao>,
    ) -> Result<Self> {
        Ok(Self {
            link: Link::load(binding.runner, key_file, binding.store_runner)?,
            resource: binding.resource,
            issuer: binding.issuer,
            store: binding.store,
            grants,
            dao,
            clock: now_secs,
        })
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// The caller and the grant that lets it read this task right now, or why
    /// not.
    fn authorize(
        &self,
        task: &DatasourceTask,
        task_id: &str,
    ) -> std::result::Result<(Caller, Authority), &'static str> {
        let now = (self.clock)();
        let caller = caller_from_trust(task.trust.as_ref(), now).ok_or("caller")?;
        let attested = |field: &str| task.trust.as_ref().and_then(|t| t[field].as_str());
        if attested("issuer") != Some(self.issuer.as_str()) {
            return Err("issuer");
        }
        if attested("resource") != Some(self.resource.as_str()) {
            return Err("resource");
        }
        match self.grants.authority(&caller, &self.store, task_id, now) {
            Ok(Some(authority)) => Ok((caller, authority)),
            Ok(None) => Err("grant"),
            Err(err) => {
                warn!(event = "ig_task_read", "record grants unavailable: {err:#}");
                Err("grants_unavailable")
            }
        }
    }

    pub async fn answer(&self, task: &DatasourceTask) -> Result<Value> {
        ensure!(task.kind.as_str() == TOOL, "ig runner serves only {TOOL}");
        let input = parse_input(&task.parameters)?;
        let request_id = uuid::Uuid::new_v4().to_string();
        // A refusal is logged under its own random id. It never names the task
        // or the caller, not even as a hash.
        let not_readable = |why: &str| {
            info!(event = "ig_task_read", version = VERSION, outcome = "not_readable",
                reason = why, %request_id);
            json!({"error": NOT_READABLE})
        };

        let (_, authority) = match self.authorize(task, &input.task_ref) {
            Ok(allowed) => allowed,
            Err(why) => return Ok(not_readable(why)),
        };

        let store = &self.store;
        let turn_ref = task.turn_id.as_deref().map(reference).unwrap_or_default();
        let request = ReadRequest::sign(
            &self.link,
            store,
            &request_id,
            &input.task_ref,
            GrantRef {
                generation: authority.generation,
                revision: authority.revision,
                turn_ref: turn_ref.clone(),
            },
            (self.clock)(),
        );
        let outcome = self
            .dao
            .read(&request)
            .await
            .and_then(|reply| reply.accept(&self.link, &request, (self.clock)()))
            .inspect_err(|err| {
                warn!(event = "ig_task_read", version = VERSION, outcome = "withheld",
                    %request_id, "{err:#}");
            })?;

        // The read took time. Only authority that still stands releases it.
        let (caller, authority) = match self.authorize(task, &input.task_ref) {
            Ok(allowed) => allowed,
            Err(_) => return Ok(not_readable("revoked")),
        };
        let authority_revision = authority.revision;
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
            %request_id, %turn_ref, scope = REQUIRED_SCOPE,
            task_ref = %reference(&input.task_ref),
            caller_ref = %caller.subject_ref,
            client_id = %caller.client_id,
            store = %store.store, graph_id = %store.graph_id, namespace = %store.namespace,
            authority_generation = authority.generation, authority_revision, revision);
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
