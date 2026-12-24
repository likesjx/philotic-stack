use anyhow::{Context, Result};
use datasource::controller::DatasourceProvider;
use datasource::runtime::{DatasourceGuestConfig, run_datasource_controller};
use datasource::task_dao::{DAO_ROLE, DaoKey};
use ig_runner::build_approval::{BuildApprovalConfig, BuildApprovalProvider};
use ig_runner::tandem::{ControllerBinding, HotelTaskDao, TandemReadProvider};
use ig_runner::{GraphStore, TaskReadProvider};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

/// The Hotel enrolls this role with the `ig.` prefix only.
const ROLE: &str = "intel-graph-runner";

/// One store, chosen explicitly. Naming both is refused, so a runner set up
/// for Beacon can never answer from a SQLite graph.
fn task_read_provider(
    graph_db: Option<PathBuf>,
    grants: Option<PathBuf>,
    binding: Option<PathBuf>,
    key: Option<PathBuf>,
    dao_guest: Option<String>,
) -> Result<Arc<dyn DatasourceProvider>> {
    Ok(match (graph_db, binding) {
        (Some(_), Some(_)) => {
            anyhow::bail!("set PHILOTIC_IG_GRAPH_DB or PHILOTIC_IG_STORE_BINDING, not both")
        }
        (None, None) => {
            anyhow::bail!("PHILOTIC_IG_GRAPH_DB or PHILOTIC_IG_STORE_BINDING is required")
        }
        // Unset grants mean no record grants, so every read is refused.
        (Some(db), None) => Arc::new(TaskReadProvider::new(GraphStore::new(db), grants)),
        (None, Some(binding)) => Arc::new(TandemReadProvider::new(
            ControllerBinding::load(&binding)?,
            DaoKey::load(&key.context("PHILOTIC_IG_DAO_KEY_FILE is required")?)?,
            grants.context("PHILOTIC_IG_TASK_READ_GRANTS is required")?,
            Arc::new(HotelTaskDao {
                guest_id: dao_guest.unwrap_or_else(|| DAO_ROLE.into()),
            }),
        )),
    })
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    let guest_id: &'static str = Box::leak(
        std::env::var("PHILOTIC_IG_RUNNER_ID")
            .unwrap_or_else(|_| ROLE.to_string())
            .into_boxed_str(),
    );
    let path = |key: &str| std::env::var(key).ok().map(PathBuf::from);
    let task_read = task_read_provider(
        path("PHILOTIC_IG_GRAPH_DB"),
        path("PHILOTIC_IG_TASK_READ_GRANTS"),
        path("PHILOTIC_IG_STORE_BINDING"),
        path("PHILOTIC_IG_DAO_KEY_FILE"),
        std::env::var("PHILOTIC_IG_DAO_GUEST").ok(),
    )?;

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
        task_read_version = task_read.tool_descriptors()[0].version,
        "ig-runner starting"
    );

    run_datasource_controller(DatasourceGuestConfig {
        guest_id,
        role: ROLE,
        providers: Box::new(move || {
            let mut providers = vec![Arc::clone(&task_read)];
            if let Some(cfg) = &build_approval {
                providers.push(Arc::new(BuildApprovalProvider::new(cfg.clone())));
            }
            providers
        }),
    })
    .await
    .context("failed to run ig-runner controller")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runner_serves_exactly_one_store() {
        let some = || Some(PathBuf::from("/nonexistent"));
        assert!(task_read_provider(None, some(), None, some(), None).is_err());
        assert!(task_read_provider(some(), some(), some(), some(), None).is_err());
        let sqlite = task_read_provider(some(), None, None, None, None).unwrap();
        assert_eq!(sqlite.tool_descriptors()[0].version, 2);
    }
}
