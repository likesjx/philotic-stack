//! Memgraph store runner (the DAO) for IntelliGraph task reads.
//!
//! It answers one internal operation, [`OPERATION`], for one caller, the
//! IntelliGraph runner. It advertises no tool, so no Membrane can bind to it,
//! and it runs one fixed query with bound parameters: callers never send
//! Cypher. See [`datasource::task_dao`] for the signed request and reply.
//!
//! A task is one node:
//!
//! ```text
//! (:IgNode {graph_id, namespace, id, kind: 'task', revision, status})
//! ```
//!
//! `revision` is an integer of 1 or more that the writer raises on every
//! change. This runner never writes and never creates schema. If two nodes
//! share an id, or a record is incomplete, it refuses instead of choosing.

use anyhow::{Result, bail, ensure};
use async_trait::async_trait;
use datasource::controller::{
    CONTRACT_ERROR_MARKER, DatasourceProvider, DatasourceTask, ProviderOutput,
};
use datasource::task_dao::{
    DaoKey, MAX_STATUS, OPERATION, ReadReply, ReadRequest, StoreBinding, TaskOutcome,
};
use neo4rs::{ConfigBuilder, Graph, query};
use std::time::Duration;
use tracing::{info, warn};

// The query text is the only thing that keeps this runner read-only. Memgraph
// accepts writes on a read-mode connection, and its Community edition has no
// per-user privileges, so neither the driver call nor the login would stop one.
/// Shorter than the controller's 20 s wait, so it hears a failure as one.
const QUERY_DEADLINE: Duration = Duration::from_secs(10);

const READ_TASK: &str = "MATCH (n:IgNode {graph_id: $graph_id, namespace: $namespace, id: $id}) \
     WHERE n.kind = 'task' \
     RETURN n.revision AS revision, n.status AS status LIMIT 2";

/// Where tasks are looked up. The binding is the runner's own.
#[async_trait]
pub trait TaskStore: Send + Sync {
    async fn task(&self, binding: &StoreBinding, id: &str) -> Result<TaskOutcome>;
}

pub struct MemgraphStore {
    graph: Graph,
}

impl MemgraphStore {
    /// Opens no connection yet; the first read does. A login is required.
    pub fn new(uri: &str, user: &str, password: &str) -> Result<Self> {
        ensure!(
            !uri.is_empty() && !user.is_empty() && !password.is_empty(),
            "Memgraph address, user and password are all required"
        );
        let config = ConfigBuilder::default()
            .uri(uri)
            .user(user)
            .password(password)
            .max_connections(2)
            .build()?;
        Ok(Self {
            graph: Graph::connect(config)?,
        })
    }

    async fn read(&self, binding: &StoreBinding, id: &str) -> Result<TaskOutcome> {
        let mut rows = self
            .graph
            .execute_read(
                query(READ_TASK)
                    .param("graph_id", binding.graph_id.as_str())
                    .param("namespace", binding.namespace.as_str())
                    .param("id", id),
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(TaskOutcome::Missing);
        };
        ensure!(
            rows.next().await?.is_none(),
            "more than one task has this id"
        );
        // A missing or mistyped property is an error, never a default.
        let revision = row.get::<i64>("revision").ok().filter(|r| *r >= 1);
        let status = row
            .get::<String>("status")
            .ok()
            .filter(|s| !s.is_empty() && s.chars().count() <= MAX_STATUS);
        let (Some(revision), Some(status)) = (revision, status) else {
            bail!("task record is incomplete");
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
    key: DaoKey,
    store: S,
}

impl<S: TaskStore> TaskReadDao<S> {
    pub fn new(binding: StoreBinding, key: DaoKey, store: S) -> Self {
        Self {
            binding,
            key,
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
        if let Err(err) = request.verify(&self.key, &self.binding, now_secs()) {
            // Nothing from an unproven request goes in the log.
            warn!(event = "ig_task_dao", outcome = "refused", "{err:#}");
            return Err(err);
        }
        let outcome = self.store.task(&self.binding, &request.task_id).await;
        info!(event = "ig_task_dao",
            outcome = match &outcome {
                Ok(TaskOutcome::Found { .. }) => "found",
                Ok(TaskOutcome::Missing) => "missing",
                Err(_) => "failed",
            },
            request_id = %request.request_id,
            task_ref = &blake3::hash(request.task_id.as_bytes()).to_hex()[..32],
            store = %self.binding.store, graph_id = %self.binding.graph_id,
            namespace = %self.binding.namespace);
        Ok(ReadReply::sign(
            &self.key,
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
