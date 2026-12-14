use anyhow::{Context, Result};
use datasource::controller::DatasourceProvider;
use datasource::runtime::{DatasourceGuestConfig, run_datasource_controller};
use memory_recall_runner::{RecallConfig, RecallProvider, parse_subjects, read_private_token};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

/// The Hotel enrolls this role with the `muninn.` prefix only. (`memory.`
/// is already the philote's own internal tool namespace.)
const ROLE: &str = "memory-recall-runner";

fn required(name: &str) -> Result<String> {
    std::env::var(name).with_context(|| format!("{name} is required"))
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    let guest_id: &'static str = Box::leak(
        std::env::var("PHILOTIC_MEMORY_RECALL_RUNNER_ID")
            .unwrap_or_else(|_| ROLE.to_string())
            .into_boxed_str(),
    );
    // No defaults for where or as whom: each must be set explicitly.
    let base_url = required("PHILOTIC_MEMORY_RECALL_MUNINN_URL")?;
    let vault = required("PHILOTIC_MEMORY_RECALL_VAULT")?;
    let token = read_private_token(&PathBuf::from(required(
        "PHILOTIC_MEMORY_RECALL_TOKEN_FILE",
    )?))?;
    // Unset or empty means nobody may recall.
    let subjects =
        parse_subjects(&std::env::var("PHILOTIC_MEMORY_RECALL_SUBJECTS").unwrap_or_default())?;

    let config = RecallConfig {
        base_url,
        vault,
        token,
        subjects,
    };
    info!(
        guest_id,
        role = ROLE,
        ?config,
        "memory-recall-runner starting"
    );
    let provider = Arc::new(RecallProvider::new(config)?);

    run_datasource_controller(DatasourceGuestConfig {
        guest_id,
        role: ROLE,
        providers: Box::new(move || vec![provider.clone() as Arc<dyn DatasourceProvider>]),
    })
    .await
    .context("failed to run memory-recall-runner controller")
}
