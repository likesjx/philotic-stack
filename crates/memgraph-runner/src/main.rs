use anyhow::{Context, Result};
use datasource::controller::DatasourceProvider;
use datasource::runtime::{DatasourceGuestConfig, run_datasource_controller};
use datasource::task_dao::{DAO_ROLE, DaoKey, StoreBinding, read_private_file};
use memgraph_runner::{MemgraphStore, TaskReadDao};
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
    let binding = StoreBinding::load(&PathBuf::from(need("PHILOTIC_MEMGRAPH_RUNNER_BINDING")?))?;
    let key = DaoKey::load(&PathBuf::from(need("PHILOTIC_IG_DAO_KEY_FILE")?))?;
    let password = read_private_file(&PathBuf::from(need("PHILOTIC_MEMGRAPH_PASSWORD_FILE")?))?;
    let store = MemgraphStore::new(
        &need("PHILOTIC_MEMGRAPH_URI")?,
        &need("PHILOTIC_MEMGRAPH_USER")?,
        &password,
    )?;
    drop(password);

    info!(guest_id, role = DAO_ROLE, store = %binding.store, graph_id = %binding.graph_id,
        namespace = %binding.namespace, "memgraph-runner starting");

    let dao: Arc<dyn DatasourceProvider> = Arc::new(TaskReadDao::new(binding, key, store));
    run_datasource_controller(DatasourceGuestConfig {
        guest_id,
        role: DAO_ROLE,
        providers: Box::new(move || vec![Arc::clone(&dao)]),
    })
    .await
    .context("failed to run memgraph-runner controller")
}
