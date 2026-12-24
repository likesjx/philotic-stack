//! Memgraph store runner (the DAO) for IntelliGraph task reads.
//!
//! It answers one internal operation, [`OPERATION`], for one caller, the
//! IntelliGraph runner. It advertises no tool, so no Membrane can bind to it,
//! and it runs one fixed query with bound parameters: callers never send
//! Cypher. See [`datasource::task_dao`] for the signed request and reply.
//!
//! # Record (read model v1)
//!
//! A task is one node. This is the projection this read needs, not the
//! ontology:
//!
//! ```text
//! (:IgNode {graph_id, namespace, id, kind, revision, status})
//! ```
//!
//! - **Key:** `(graph_id, namespace, id)`, nothing else. `kind` is not part of
//!   it: one id names one node, whatever its kind. A node whose `kind` is not
//!   `task` is not a task, so it reads as missing.
//! - **Uniqueness:** the graph must hold this constraint. The runner looks for
//!   it before every read, refuses without it, and never creates it.
//!
//!   ```text
//!   CREATE CONSTRAINT ON (n:IgNode)
//!     ASSERT n.graph_id, n.namespace, n.id IS UNIQUE;
//!   ```
//!
//! - **`revision`:** an integer of 1 or more. The writer raises it by one in
//!   the same transaction as any change to the node.
//! - **`status`:** one of `ig.task.lifecycle/1`: `pending`, `in_progress`,
//!   `completed`, `deferred` or `blocked` (see [`TaskLifecycle`]). The writer
//!   stores that form; this runner never converts another one.
//!
//! Two nodes under one key, or a record that breaks a rule, is refused instead
//! of choosing or repairing.
//!
//! # Logs
//!
//! The runner cannot know whether its answer will be released, so it logs the
//! request's random id and what kind of outcome it had, never the task.

use ansible_mesh_core::task_lifecycle::TaskLifecycle;
use anyhow::{Context, Result, bail, ensure};
use async_trait::async_trait;
use datasource::controller::{
    CONTRACT_ERROR_MARKER, DatasourceProvider, DatasourceTask, ProviderOutput,
};
use datasource::protected_file::{self, Access};
use datasource::task_dao::{
    Link, OPERATION, Party, Peer, ReadReply, ReadRequest, SeenRequests, StoreBinding, TaskOutcome,
};
use neo4rs::{ConfigBuilder, Graph, query};
use serde::Deserialize;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use tracing::{info, warn};

// The query text is the only thing that keeps this runner read-only. Memgraph
// accepts writes on a read-mode connection, and its Community edition has no
// per-user privileges, so neither the driver call nor the login would stop one.
/// Shorter than the controller's 20 s wait, so it hears a failure as one.
const QUERY_DEADLINE: Duration = Duration::from_secs(10);

const READ_TASK: &str = "MATCH (n:IgNode {graph_id: $graph_id, namespace: $namespace, id: $id}) \
     RETURN n.kind AS kind, n.revision AS revision, n.status AS status LIMIT 2";
const READ_CONSTRAINTS: &str = "SHOW CONSTRAINT INFO";
const KEY: [&str; 3] = ["graph_id", "id", "namespace"];

/// This runner's own configuration: its store, who it is, and the one
/// controller it answers.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DaoBinding {
    pub store: StoreBinding,
    pub runner: Party,
    pub controller: Peer,
}

impl DaoBinding {
    /// `publisher` is the user who may write it: `root`, outside tests.
    pub fn load(path: &Path, publisher: u32) -> Result<Self> {
        let raw = protected_file::read(path, Access::Published { by: publisher })
            .context("store runner binding")?;
        let binding: Self = serde_json::from_str(&raw).context("parse store runner binding")?;
        binding.store.validate()?;
        Ok(binding)
    }
}

/// Where tasks are looked up. The binding is the runner's own.
#[async_trait]
pub trait TaskStore: Send + Sync {
    async fn task(&self, binding: &StoreBinding, id: &str) -> Result<TaskOutcome>;
}

pub struct MemgraphStore {
    graph: Graph,
}

/// `host:port` with a loopback address, optionally after `bolt://`. A name such
/// as `localhost` is refused, because something else decides where it points.
fn loopback(uri: &str) -> Result<SocketAddr> {
    uri.strip_prefix("bolt://")
        .unwrap_or(uri)
        .parse::<SocketAddr>()
        .ok()
        .filter(|address| address.ip().is_loopback() && address.port() != 0)
        .context("Memgraph address must be a loopback IP address and port")
}

/// What went wrong, without the driver's text: that can quote a value.
fn driver_error(err: neo4rs::Error) -> anyhow::Error {
    use neo4rs::Error;
    anyhow::anyhow!(match err {
        Error::IOError { .. } | Error::ConnectionError => {
            "Memgraph is not reachable"
        }
        Error::AuthenticationError(_) => "Memgraph refused the login",
        _ => "Memgraph could not run the read",
    })
}

impl MemgraphStore {
    /// Opens no connection yet; the first read does. A login is required.
    pub fn new(uri: &str, user: &str, password: &str) -> Result<Self> {
        ensure!(
            !user.is_empty() && !password.is_empty(),
            "Memgraph user and password are both required"
        );
        let config = ConfigBuilder::default()
            .uri(format!("bolt://{}", loopback(uri)?))
            .user(user)
            .password(password)
            .max_connections(2)
            .build()?;
        Ok(Self {
            graph: Graph::connect(config)?,
        })
    }

    /// Without the constraint, "one node per key" is only a hope. It can be
    /// dropped while this runner is up, so the answer is never remembered.
    /// Memgraph does not run this in one transaction with the read; what may
    /// happen in between is caught by the read itself, which sees any second
    /// node under the key.
    async fn require_unique_key(&self) -> Result<()> {
        let mut rows = self
            .graph
            .execute_read(query(READ_CONSTRAINTS))
            .await
            .map_err(driver_error)?;
        while let Some(row) = rows.next().await.map_err(driver_error)? {
            let text = |name: &str| row.get::<String>(name).unwrap_or_default();
            let mut properties = row.get::<Vec<String>>("properties").unwrap_or_default();
            properties.sort();
            if text("constraint type") == "unique" && text("label") == "IgNode" && properties == KEY
            {
                return Ok(());
            }
        }
        bail!("the graph has no uniqueness constraint on the task key")
    }

    async fn read(&self, binding: &StoreBinding, id: &str) -> Result<TaskOutcome> {
        self.require_unique_key().await?;
        let mut rows = self
            .graph
            .execute_read(
                query(READ_TASK)
                    .param("graph_id", binding.graph_id.as_str())
                    .param("namespace", binding.namespace.as_str())
                    .param("id", id),
            )
            .await
            .map_err(driver_error)?;
        let Some(row) = rows.next().await.map_err(driver_error)? else {
            return Ok(TaskOutcome::Missing);
        };
        ensure!(
            rows.next().await.map_err(driver_error)?.is_none(),
            "more than one record has this key"
        );
        // A missing or mistyped property is an error, never a default.
        let kind = row.get::<String>("kind").ok();
        let kind = kind.context("record has no kind")?;
        if kind != "task" {
            return Ok(TaskOutcome::Missing);
        }
        let revision = row.get::<i64>("revision").ok().filter(|r| *r >= 1);
        let status = row.get::<String>("status").ok();
        let status = status.and_then(|status| status.parse::<TaskLifecycle>().ok());
        let (Some(revision), Some(status)) = (revision, status) else {
            bail!("task record is not valid");
        };
        Ok(TaskOutcome::Found {
            revision: revision.unsigned_abs(),
            status,
        })
    }
}

#[async_trait]
impl TaskStore for MemgraphStore {
    async fn task(&self, binding: &StoreBinding, id: &str) -> Result<TaskOutcome> {
        tokio::time::timeout(QUERY_DEADLINE, self.read(binding, id))
            .await
            .map_err(|_| anyhow::anyhow!("Memgraph did not answer in time"))?
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct TaskReadDao<S> {
    binding: StoreBinding,
    link: Link,
    seen: SeenRequests,
    store: S,
}

impl<S: TaskStore> TaskReadDao<S> {
    pub fn new(binding: StoreBinding, link: Link, store: S) -> Self {
        Self {
            binding,
            link,
            seen: SeenRequests::new(now_secs()),
            store,
        }
    }

    pub async fn answer(&self, task: &DatasourceTask) -> Result<ReadReply> {
        ensure!(
            task.kind.as_str() == OPERATION,
            "memgraph runner serves only {OPERATION}"
        );
        // The error text stays fixed: a parse error can quote the input.
        let request: ReadRequest = serde_json::from_value(task.parameters.clone())
            .map_err(|_| anyhow::anyhow!("{CONTRACT_ERROR_MARKER} invalid store request"))?;
        if let Err(err) = request.admit(&self.link, &self.binding, &self.seen, now_secs()) {
            // Nothing from an unproven request goes in the log.
            warn!(event = "ig_task_dao", outcome = "refused", "{err:#}");
            return Err(err);
        }
        let outcome = self.store.task(&self.binding, &request.task_id).await;
        let request_id = &request.request_id;
        match &outcome {
            Ok(outcome) => {
                let outcome = match outcome {
                    TaskOutcome::Found { .. } => "found",
                    TaskOutcome::Missing => "missing",
                };
                info!(event = "ig_task_dao", outcome, %request_id);
            }
            Err(err) => warn!(event = "ig_task_dao", outcome = "failed", %request_id, "{err:#}"),
        }
        Ok(ReadReply::sign(
            &self.link,
            &self.binding,
            &request,
            outcome?,
        ))
    }
}

#[async_trait]
impl<S: TaskStore> DatasourceProvider for TaskReadDao<S> {
    fn id(&self) -> &str {
        "memgraph-task-read"
    }

    fn supports(&self, task: &DatasourceTask) -> bool {
        task.kind.as_str() == OPERATION
    }

    async fn invoke(&self, task: &DatasourceTask) -> Result<ProviderOutput> {
        Ok(ProviderOutput::ResultSet(serde_json::to_value(
            self.answer(task).await?,
        )?))
    }
}

#[cfg(test)]
mod tests;
