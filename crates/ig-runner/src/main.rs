use anyhow::{Context, Result};
use datasource::controller::DatasourceProvider;
use datasource::runtime::{DatasourceGuestConfig, run_datasource_controller};
use ig_runner::build_approval::{BuildApprovalConfig, BuildApprovalProvider};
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

    // Beacon build approvals are opt-in: served only when the incoming
    // folder is configured, and then every other path must be set too.
    let build_approval = match std::env::var("PHILOTIC_IG_BUILD_INCOMING") {
        Ok(incoming) => {
            let need = |key: &str| std::env::var(key).with_context(|| format!("{key} is required"));
            let host = std::fs::read_to_string(need("PHILOTIC_IG_BUILD_HOST_FILE")?)
                .context("read approval host file")?
                .trim()
                .to_owned();
            anyhow::ensure!(
                ig_runner::build_approval::is_ident(&host),
                "approval host file holds an invalid name"
            );
            Some(BuildApprovalConfig {
                incoming: PathBuf::from(incoming),
                signers: PathBuf::from(need("PHILOTIC_IG_BUILD_SIGNERS")?),
                host,
                approvers: PathBuf::from(need("PHILOTIC_IG_BUILD_APPROVERS")?),
                db: PathBuf::from(need("PHILOTIC_IG_BUILD_DB")?),
                ssh_keygen: PathBuf::from(
                    std::env::var("PHILOTIC_IG_SSH_KEYGEN")
                        .unwrap_or_else(|_| "/usr/bin/ssh-keygen".into()),
                ),
            })
        }
        Err(_) => None,
    };

    info!(
        guest_id,
        build_approvals = build_approval.is_some(),
        role = ROLE,
        store = ?store,
        grants_configured = grants.is_some(),
        "ig-runner starting"
    );

    run_datasource_controller(DatasourceGuestConfig {
        guest_id,
        role: ROLE,
        providers: Box::new(move || {
            let mut providers: Vec<Arc<dyn DatasourceProvider>> = vec![Arc::new(
                TaskReadProvider::new(GraphStore::new(store.clone()), grants.clone()),
            )];
            if let Some(cfg) = &build_approval {
                providers.push(Arc::new(BuildApprovalProvider::new(cfg.clone())));
            }
            providers
        }),
    })
    .await
    .context("failed to run ig-runner controller")
}
