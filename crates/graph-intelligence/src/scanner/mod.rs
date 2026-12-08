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
    /// Doc-scan nodes whose source file or row is gone: kept, flagged
    /// `source_missing`. A doc scan never deletes a node.
    pub ledger_marked_missing: usize,
    /// Ids not written because another source holds them (an earlier file or
    /// row in this scan, or the file the node is bound to).
    pub id_collisions: Vec<String>,
    /// `id.field` kept as stored because it was changed in the graph since
    /// the scan last wrote it.
    pub field_conflicts: Vec<String>,
    /// docs/task.md rows with an ambiguous identity, not written.
    pub ambiguous_task_rows: Vec<String>,
    /// Old positional task.md ids linked to their stable successor.
    pub legacy_task_ids_mapped: usize,
    /// Old positional task.md ids with no single matching row, left untouched.
    pub legacy_task_ids_unresolved: Vec<String>,
    /// Code nodes of the scanned worktree no longer in the source: kept,
    /// flagged `source_missing`.
    pub code_nodes_marked_missing: usize,
    /// Branch and worktree nodes no longer in git: kept, flagged.
    pub git_nodes_marked_missing: usize,
    /// Scanner edges no longer derived from any source: kept, flagged.
    pub scan_edges_marked_missing: usize,
    /// Edges without the scan tag (authored, or scanner edges written before
    /// tagging, which can't be told apart). Report only: a scan never
    /// changes or removes them.
    pub untagged_edges_kept: usize,
    /// Those edges, as `source -relation-> target`.
    pub untagged_edges: Vec<String>,
    pub duration_ms: u64,
}

/// Run all scanners against the workspace.
pub fn full_scan(root: &Path, config: &ScanConfig, engine: &mut GraphEngine) -> Result<ScanResult> {
    let start = Instant::now();

    // A scan deletes nothing. Every scanner writes through the protected
    // upserts, and whatever this scan no longer sees is flagged
    // source_missing at the end. Embeddings are never touched by an upsert.
    engine.begin_scan();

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
    let doc_report = docs::scan_docs(root, engine)?;
    let docs_count = doc_report.docs;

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

        engine.upsert_scanned_node(&Node {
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
            engine.upsert_scan_edge(&Edge {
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
            engine.upsert_scan_edge(&Edge {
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
            eprintln!(
                "[scan] Found {} unembedded proposals. Run: graph_embed_batch with kind=proposal",
                unembedded.len()
            );
        }
    }

    // Flag what this scan no longer sees instead of deleting it: code nodes
    // of the scanned worktree, git branches and worktrees, and scanner edges.
    let tracker = engine.end_scan();
    let now = Utc::now();
    let none = std::collections::HashSet::new();
    let (code_marked, _) = engine.mark_unseen_nodes(
        "worktree = ?1 AND kind IN ('crate','module','type','function','impl_block','test')",
        &config.worktree,
        &tracker.nodes,
        &none,
        now,
    )?;
    let (git_marked, _) = engine.mark_unseen_nodes(
        "worktree = ?1 AND kind IN ('branch','worktree')",
        "",
        &tracker.nodes,
        &none,
        now,
    )?;
    let edges_marked = engine.mark_unseen_scan_edges(
        "worktree = ?1 OR worktree = ''",
        &config.worktree,
        &tracker.edges,
        now,
    )?;
    let untagged_edges = engine.list_untagged_edges(usize::MAX)?;
    if !untagged_edges.is_empty() {
        eprintln!(
            "[scan] {} edges have no scan tag (authored, or scanner edges from before tagging); report only, never changed",
            untagged_edges.len()
        );
    }
    if code_marked + git_marked + edges_marked > 0 {
        eprintln!(
            "[scan] no longer in the source (kept, flagged source_missing): {code_marked} code nodes, {git_marked} branches/worktrees, {edges_marked} scanner edges"
        );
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
        ledger_marked_missing: doc_report.ledger_marked_missing,
        id_collisions: doc_report.id_collisions,
        field_conflicts: tracker.field_conflicts,
        code_nodes_marked_missing: code_marked,
        git_nodes_marked_missing: git_marked,
        scan_edges_marked_missing: edges_marked,
        ambiguous_task_rows: doc_report.ambiguous_task_rows,
        legacy_task_ids_mapped: doc_report.legacy_task_ids_mapped,
        legacy_task_ids_unresolved: doc_report.legacy_task_ids_unresolved,
        untagged_edges_kept: untagged_edges.len(),
        untagged_edges,
        duration_ms: duration.as_millis() as u64,
    };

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
