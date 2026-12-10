pub mod audit;
pub mod code;
pub mod docs;
pub mod git;

use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use chrono::Utc;

use crate::engine::GraphEngine;

/// Configuration for a full workspace scan.
pub struct ScanConfig {
    pub rust_roots: Vec<String>,
    pub doc_roots: Vec<String>,
    pub git_repo: String,
    pub worktree: String,
}

/// Aggregate results from a full scan.
#[derive(serde::Serialize)]
pub struct ScanResult {
    pub crates: usize,
    pub modules: usize,
    pub types: usize,
    pub functions: usize,
    pub tests: usize,
    pub snippets: usize,
    pub docs: usize,
    pub commits: usize,
    pub branches: usize,
    pub duration_ms: u64,
}

/// Run all scanners against the workspace.
pub fn full_scan(root: &Path, config: &ScanConfig, engine: &mut GraphEngine) -> Result<ScanResult> {
    let start = Instant::now();

    // Scans are destructive (delete + reinsert); hold embeddings aside so
    // semantic-search state survives nodes being recreated (DEF-066).
    let embedding_snapshot = engine.snapshot_embeddings().unwrap_or_default();

    // Clear existing data for this worktree before re-scanning
    engine.clear_worktree(&config.worktree)?;

    // 1. Scan Rust code
    let mut total_crates = 0;
    let mut total_modules = 0;
    let mut total_types = 0;
    let mut total_functions = 0;
    let mut total_tests = 0;
    let mut total_snippets = 0;

    for rust_root in &config.rust_roots {
        let scan_path = root.join(rust_root);
        if !scan_path.exists() {
            continue;
        }
        let metrics = code::scan_rust_workspace(&scan_path, engine, &config.worktree)?;
        total_crates += metrics.crates_found;
        total_modules += metrics.modules_found;
        total_types += metrics.types_found;
        total_functions += metrics.functions_found;
        total_tests += metrics.tests_found;
        total_snippets += metrics.snippets_stored;
    }

    // 2. Scan docs
    let docs_count = docs::scan_docs(root, engine)?;

    // 3. Scan git
    let git_path = root.join(&config.git_repo);
    git::scan_git(&git_path, engine)?;

    let commits = engine
        .query_nodes(Some(crate::schema::NodeKind::Commit), None)?
        .len();
    let branches = engine
        .query_nodes(Some(crate::schema::NodeKind::Branch), None)?
        .len();

    let duration = start.elapsed();

    // 4. Create top-level system node for C4 context diagrams
    {
        use crate::schema::*;
        let now = Utc::now();
        let system_name = root
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "PhiloticStack".to_string());
        let system_id = format!("system:{}", system_name);

        engine.upsert_node(&Node {
            id: system_id.clone(),
            kind: NodeKind::Component,
            name: system_name.clone(),
            properties: serde_json::json!({
                "system": true,
                "crates": total_crates,
                "modules": total_modules,
                "types": total_types,
                "functions": total_functions,
                "tests": total_tests,
                "docs": docs_count,
            }),
            file_path: Some(root.display().to_string()),
            worktree: config.worktree.clone(),
            created_at: now,
            updated_at: now,
            embedding: None,
            embedding_model: None,
            embedding_dims: None,
            embedding_updated: None,
            embedding_hash: None,
        })?;

        // Link system to all crates
        let crates = engine.query_nodes(Some(NodeKind::Crate), None)?;
        for c in &crates {
            engine.upsert_edge(&Edge {
                source_id: system_id.clone(),
                target_id: c.id.clone(),
                relation: EdgeRelation::Contains,
                properties: serde_json::json!({}),
                worktree: config.worktree.clone(),
            })?;
        }

        // Link system to all domains
        let domains = engine.query_nodes(Some(NodeKind::Domain), None)?;
        for d in &domains {
            engine.upsert_edge(&Edge {
                source_id: system_id.clone(),
                target_id: d.id.clone(),
                relation: EdgeRelation::Governs,
                properties: serde_json::json!({}),
                worktree: String::new(),
            })?;
        }
    }

    // 5. Auto-embed proposals (best effort, don't fail scan if this errors)
    // This runs synchronously for simplicity; could be made async in future
    if let Ok(proposals) = engine.query_nodes(Some(crate::schema::NodeKind::Proposal), None) {
        let unembedded: Vec<_> = proposals
            .into_iter()
            .filter(|n| n.embedding.is_none())
            .collect();
        if !unembedded.is_empty() {
            // Note: We can't actually do the embedding here without async runtime
            // and the ONNX client. For now, we log that there are unembedded nodes.
            // A background task or manual batch embed should be used.
            scan_warn!(
                "[scan] Found {} unembedded proposals. Run: graph_embed_batch with kind=proposal",
                unembedded.len()
            );
        }
    }

    let result = ScanResult {
        crates: total_crates,
        modules: total_modules,
        types: total_types,
        functions: total_functions,
        tests: total_tests,
        snippets: total_snippets,
        docs: docs_count,
        commits,
        branches,
        duration_ms: duration.as_millis() as u64,
    };

    let restored = engine.restore_embeddings(&embedding_snapshot).unwrap_or(0);
    if restored > 0 {
        scan_warn!("[scan] restored {} embeddings across rescan", restored);
    }

    // Record scan completion so freshness is observable (surfaced as last_scan in /api/status)
    let _ = engine.record_mutation(&crate::schema::Mutation {
        id: uuid::Uuid::new_v4().to_string(),
        timestamp: Utc::now(),
        agent: None,
        session: None,
        action: "full_scan".to_string(),
        target_node: Some("system:scan".to_string()),
        from_value: None,
        to_value: None,
        reason: None,
        details: serde_json::to_value(&result).unwrap_or(serde_json::Value::Null),
    });

    Ok(result)
}

/// A `git` command that reads a repository without writing to it.
///
/// Every Git call the scanner and the scan audit make goes through this, so
/// the settings do not depend on the caller's environment:
///
/// - every inherited `GIT_*` variable is removed, so nothing can point Git at
///   another repository, index, object store or config (`GIT_DIR`,
///   `GIT_INDEX_FILE`, `GIT_CONFIG_PARAMETERS` and the rest);
/// - `--no-optional-locks` and `GIT_OPTIONAL_LOCKS=0`, so a status or diff
///   never refreshes and rewrites the index;
/// - `core.fsmonitor=false`, so no fsmonitor hook or daemon is started;
/// - `GIT_TERMINAL_PROMPT=0`, so Git never waits on a prompt.
pub(crate) fn read_only_git() -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(&key);
        }
    }
    cmd.env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false"]);
    cmd
}

thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static WITHHELD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Print a scanner warning to stderr, or count it without printing while a
/// [`QuietScan`] is active on this thread.
pub(crate) fn warn(args: std::fmt::Arguments<'_>) {
    if QUIET.with(|q| q.get()) {
        WITHHELD.with(|w| w.set(w.get() + 1));
    } else {
        eprintln!("{args}");
    }
}

/// Scanner warnings, which can name files, nodes and domains. Routed through
/// [`warn`] so the scan audit can keep them off stderr.
macro_rules! scan_warn {
    ($($arg:tt)*) => { $crate::scanner::warn(format_args!($($arg)*)) };
}
pub(crate) use scan_warn;

/// While alive, scanner warnings on this thread are counted instead of
/// printed, `tracing` events on this thread go to a subscriber that only
/// counts them (so a caller's own subscriber never sees them), and a panic
/// on this thread prints nothing: the process's panic hook is wrapped once so
/// it skips threads that are quiet. Used by the scan audit so nothing it
/// reads reaches stderr or a log unredacted.
pub(crate) struct QuietScan {
    was_quiet: bool,
    withheld_before: usize,
    _tracing: tracing::dispatcher::DefaultGuard,
}

/// A `tracing` subscriber that records nothing and counts each event as a
/// withheld warning.
struct WithholdEvents;

impl tracing::Subscriber for WithholdEvents {
    fn register_callsite(
        &self,
        _: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::always()
    }
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn max_level_hint(&self) -> Option<tracing::level_filters::LevelFilter> {
        Some(tracing::level_filters::LevelFilter::TRACE)
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, _: &tracing::Event<'_>) {
        WITHHELD.with(|w| w.set(w.get() + 1));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

impl QuietScan {
    pub(crate) fn new() -> Self {
        static WRAP_HOOK: std::sync::Once = std::sync::Once::new();
        WRAP_HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if !QUIET.with(|q| q.get()) {
                    previous(info);
                }
            }));
        });
        Self {
            was_quiet: QUIET.with(|q| q.replace(true)),
            withheld_before: WITHHELD.with(|w| w.get()),
            _tracing: tracing::dispatcher::set_default(&tracing::Dispatch::new(WithholdEvents)),
        }
    }

    /// Warnings withheld on this thread since this guard was made.
    pub(crate) fn withheld(&self) -> usize {
        WITHHELD.with(|w| w.get()) - self.withheld_before
    }
}

impl Drop for QuietScan {
    fn drop(&mut self) {
        QUIET.with(|q| q.set(self.was_quiet));
    }
}
