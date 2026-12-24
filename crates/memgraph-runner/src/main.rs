use anyhow::{Context, Result};
use datasource::controller::DatasourceProvider;
use datasource::protected_file::{self, Access};
use datasource::runtime::{DatasourceGuestConfig, run_datasource_controller};
use datasource::task_dao::{DAO_ROLE, Link};
use memgraph_runner::{DaoBinding, MemgraphStore, TaskReadDao};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    let guest_id: &'static str = Box::leak(
        std::env::var("PHILOTIC_MEMGRAPH_RUNNER_ID")
            .unwrap_or_else(|_| DAO_ROLE.to_string())
            .into_boxed_str(),
    );
    // Nothing has a default: a half-configured runner must not start. Secrets
    // come from private files, because a guest's environment is stored in the
    // Hotel's database.
    let need = |key: &str| std::env::var(key).with_context(|| format!("{key} is required"));
    let file = |key: &str| need(key).map(PathBuf::from);
    let binding = DaoBinding::load(
        &file("PHILOTIC_MEMGRAPH_RUNNER_BINDING")?,
        protected_file::ROOT,
    )?;
    let link = Link::load(
        binding.runner,
        &file("PHILOTIC_MEMGRAPH_RUNNER_SIGNING_KEY_FILE")?,
        binding.controller,
    )?;
    link.ensure_started_as(guest_id, std::env::var("PHILOTIC_NODE_ID").ok().as_deref())?;
    let binding = binding.store;
    let password = protected_file::read(&file("PHILOTIC_MEMGRAPH_PASSWORD_FILE")?, Access::Secret)
        .context("Memgraph password file")?;
    let store = MemgraphStore::new(
        &need("PHILOTIC_MEMGRAPH_URI")?,
        &need("PHILOTIC_MEMGRAPH_USER")?,
        password.trim(),
    )?;
    drop(password);

    info!(guest_id, role = DAO_ROLE, store = %binding.store, graph_id = %binding.graph_id,
        namespace = %binding.namespace, "memgraph-runner starting");

    let dao: Arc<dyn DatasourceProvider> = Arc::new(TaskReadDao::new(binding, link, store));
    run_datasource_controller(DatasourceGuestConfig {
        guest_id,
        role: DAO_ROLE,
        providers: Box::new(move || vec![Arc::clone(&dao)]),
    })
    .await
    .context("failed to run memgraph-runner controller")
}
