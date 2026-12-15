use anyhow::{Context, Result};
use datasource::runtime::{DatasourceGuestConfig, run_datasource_controller};
use ig_runner::{GraphStore, TaskReadProvider};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

/// The Hotel enrolls this role with the `ig.` prefix only.
const ROLE: &str = "intel-graph-runner";

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    let guest_id: &'static str = Box::leak(
        std::env::var("PHILOTIC_IG_RUNNER_ID")
            .unwrap_or_else(|_| ROLE.to_string())
            .into_boxed_str(),
    );
    // No default store: the runner must be pointed at the graph explicitly.
    let store = PathBuf::from(
        std::env::var("PHILOTIC_IG_GRAPH_DB").context("PHILOTIC_IG_GRAPH_DB is required")?,
    );
    // Unset means no record grants, so every read is refused.
    let grants = std::env::var("PHILOTIC_IG_TASK_READ_GRANTS")
        .ok()
        .map(PathBuf::from);

    info!(
        guest_id,
        role = ROLE,
        store = ?store,
        grants_configured = grants.is_some(),
        "ig-runner starting"
    );

    run_datasource_controller(DatasourceGuestConfig {
        guest_id,
        role: ROLE,
        providers: Box::new(move || {
            vec![Arc::new(TaskReadProvider::new(
                GraphStore::new(store.clone()),
                grants.clone(),
            ))]
        }),
    })
    .await
    .context("failed to run ig-runner controller")
}
