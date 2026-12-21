use anyhow::{Context, Result, ensure};
use datasource::controller::DatasourceProvider;
use datasource::runtime::{DatasourceGuestConfig, run_datasource_controller};
use memory_recall_runner::{
    RecallConfig, RecallProvider, parse_agent_tokens, parse_subjects, read_private_token,
    remember::RememberProvider,
};
use std::path::PathBuf;
use std::sync::Arc;
use tracing::info;

/// The Hotel enrolls this role with the `muninn.` prefix, read-only tools
/// only. (`memory.` is already the philote's own internal tool namespace.)
const ROLE: &str = "memory-recall-runner";
/// The one role the Hotel lets publish a write tool, `muninn.remember` only.
const REMEMBER_ROLE: &str = "memory-remember-runner";

fn required(name: &str) -> Result<String> {
    std::env::var(name).with_context(|| format!("{name} is required"))
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    // `recall` (default) serves muninn.recall; `remember` serves only the
    // write tool, to one fixed vault or, in self mode, to each agent's own
    // vault, under its own role.
    let remember = match std::env::var("PHILOTIC_MEMORY_RUNNER_MODE").as_deref() {
        Err(_) | Ok("recall") => false,
        Ok("remember") => true,
        Ok(_) => anyhow::bail!("PHILOTIC_MEMORY_RUNNER_MODE must be recall or remember"),
    };
    let role = if remember { REMEMBER_ROLE } else { ROLE };

    let guest_id: &'static str = Box::leak(
        std::env::var("PHILOTIC_MEMORY_RECALL_RUNNER_ID")
            .unwrap_or_else(|_| role.to_string())
            .into_boxed_str(),
    );
    // No defaults for where or as whom: each must be set explicitly.
    let base_url = required("PHILOTIC_MEMORY_RECALL_MUNINN_URL")?;
    // Unset or empty means nobody may recall.
    let subjects =
        parse_subjects(&std::env::var("PHILOTIC_MEMORY_RECALL_SUBJECTS").unwrap_or_default())?;
    // Unset or empty: the fixed vault serves every caller. Set: self mode,
    // each listed agent reads only `self_agent-<agent>` with its own key.
    // Only an absent variable means unset: a non-Unicode value fails startup
    // rather than silently falling back to the shared vault.
    let agent_tokens = parse_agent_tokens(&match std::env::var(
        "PHILOTIC_MEMORY_RECALL_AGENT_VAULTS",
    ) {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(std::env::VarError::NotUnicode(_)) => {
            anyhow::bail!("PHILOTIC_MEMORY_RECALL_AGENT_VAULTS is not valid Unicode")
        }
    })?;
    // A runner serves one fixed vault or, in self mode, only agent vaults:
    // never both, so a self-mode runner holds no shared key at all.
    let (vault, token) = if agent_tokens.is_empty() {
        let vault = required("PHILOTIC_MEMORY_RECALL_VAULT")?;
        let token = read_private_token(&PathBuf::from(required(
            "PHILOTIC_MEMORY_RECALL_TOKEN_FILE",
        )?))?;
        (vault, token)
    } else {
        ensure!(
            std::env::var_os("PHILOTIC_MEMORY_RECALL_VAULT").is_none()
                && std::env::var_os("PHILOTIC_MEMORY_RECALL_TOKEN_FILE").is_none(),
            "self mode takes no fixed vault or token file"
        );
        // Never read in self mode.
        (
            "self_agent".to_owned(),
            zeroize::Zeroizing::new(String::new()),
        )
    };

    let config = RecallConfig {
        base_url,
        vault,
        token,
        subjects,
        agent_tokens,
    };
    info!(guest_id, role, ?config, "memory runner starting");
    let provider: Arc<dyn DatasourceProvider> = if remember {
        Arc::new(RememberProvider::new(config)?)
    } else {
        Arc::new(RecallProvider::new(config)?)
    };

    run_datasource_controller(DatasourceGuestConfig {
        guest_id,
        role,
        providers: Box::new(move || vec![provider.clone()]),
    })
    .await
    .context("failed to run memory-recall-runner controller")
}
