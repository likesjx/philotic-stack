use std::fs;
use std::path::Path;

use anyhow::Result;
use chrono::Utc;
use regex::Regex;
use serde::Deserialize;
use walkdir::WalkDir;

use std::collections::HashSet;

use crate::engine::GraphEngine;
use crate::schema::*;

/// Frontmatter fields we try to extract from markdown docs.
#[derive(Debug, Default, Deserialize)]
struct DocFrontmatter {
    title: Option<String>,
    doc_type: Option<String>,
    domain: Option<String>,
    status: Option<String>,
    disposition: Option<String>,
    proposal_id: Option<String>,
    related_docs: Option<Vec<String>>,
    task_refs: Option<Vec<String>>,
    implements: Option<Vec<String>>,
    implemented_by: Option<Vec<String>>,
    active_seams: Option<Vec<String>>,
    source_of_truth_targets: Option<Vec<String>>,
    tags: Option<Vec<String>>,
    last_updated: Option<String>,
    sver: Option<String>,
}

/// What a doc scan did beyond writing nodes, so nothing it declined to do
/// happens silently.
#[derive(Debug, Default, serde::Serialize)]
pub struct DocScanReport {
    /// Document nodes written.
    pub docs: usize,
    /// Ledger nodes whose source is gone, newly flagged `source_missing`.
    pub ledger_marked_missing: usize,
    /// Ledger nodes whose source came back, flag cleared.
    pub ledger_found_again: usize,
    /// Ids the scan did not write, with the reason: an earlier file or row in
    /// this scan claimed the id, or the node is bound to a different source
    /// file. A node keeps the source it was first scanned from.
    pub id_collisions: Vec<String>,
    /// `id.field` where the stored value differs from both the file and the
    /// value the scan last wrote, so it was authored in the graph (or predates
    /// the scan baseline). The stored value is kept; the file value is not
    /// applied.
    pub field_conflicts: Vec<String>,
    /// docs/task.md rows that share their text with another row and carry no
    /// explicit id. Their identity is ambiguous, so they are not written.
    pub ambiguous_task_rows: Vec<String>,
    /// Old positional task.md ids linked to their stable successor.
    pub legacy_task_ids_mapped: usize,
    /// Old positional task.md ids with no single matching row. They are
    /// reported and left as they are, never reassigned.
    pub legacy_task_ids_unresolved: Vec<String>,
}

/// Scan all `.md` files under docs/, skills/, workflows/, and root.
pub fn scan_docs(root: &Path, engine: &GraphEngine) -> Result<DocScanReport> {
    let now = Utc::now();
    let mut count = 0;
    let mut report = DocScanReport::default();

    // Ids this scan wrote from a source; anything file-backed and not seen is
    // flagged source_missing at the end instead of deleted.
    let mut seen: HashSet<String> = HashSet::new();
    // Ids whose identity is ambiguous: reported only, never written or flagged.
    let mut hold: HashSet<String> = HashSet::new();

    // Drop the scanner's own edges so removed references disappear. No node
    // is deleted and no authored edge is touched.
    engine.clear_scanned_doc_nodes()?;

    // Collect all .md files from multiple scan roots
    let scan_dirs = ["docs", "skills", "workflows"];
    let mut md_files: Vec<std::path::PathBuf> = Vec::new();

    for dir_name in &scan_dirs {
        let dir = root.join(dir_name);
        if dir.exists() {
            for entry in WalkDir::new(&dir)
                .into_iter()
                .filter_map(|e| e.ok())
                .filter(|e| e.path().extension().is_some_and(|ext| ext == "md"))
            {
                md_files.push(entry.path().to_path_buf());
            }
        }
    }

    // Also scan root-level .md files (AGENTS.md, CLAUDE.md, README.md)
    if let Ok(entries) = fs::read_dir(root) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.extension().is_some_and(|ext| ext == "md") && path.is_file() {
                md_files.push(path);
            }
        }
    }
    // A stable order makes "first file wins" deterministic when two files
    // claim the same id.
    md_files.sort();

    // Prime the graph with authoritative domain nodes before linking proposals/seams.
    if let Some(domain_map_path) = md_files.iter().find(|path| {
        path.file_name()
            .and_then(|name| name.to_str())
            .map(|name| name == "DOMAIN_MAP.md")
            .unwrap_or(false)
    }) {
        if let Ok(content) = fs::read_to_string(domain_map_path) {
            let (_, body) = parse_frontmatter(&content);
            for (id, name, props) in parse_domain_map(&body) {
                claim_and_write(
                    engine,
                    &mut seen,
                    &mut report,
                    now,
                    ScannedNode {
                        id: &id,
                        kind: NodeKind::Domain,
                        name: &name,
                        scanned: props,
                        source: "docs/architecture/DOMAIN_MAP.md",
                    },
                )?;
            }
        }
    }

    for file_path in &md_files {
        let rel_path = file_path
            .strip_prefix(root)
            .unwrap_or(file_path)
            .display()
            .to_string();

        let content = match fs::read_to_string(file_path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let (frontmatter, body) = parse_frontmatter(&content);

        let file_name = doc_identity_stem(file_path);

        let title = frontmatter
            .title
            .clone()
            .unwrap_or_else(|| file_name.clone());

        let is_skill = rel_path.starts_with("skills/");
        let is_workflow = rel_path.starts_with("workflows/");

        let node_kind = match frontmatter.doc_type.as_deref() {
            Some("proposal") => NodeKind::Proposal,
            Some("reference") | Some("status") | Some("historical") | Some("architecture") => {
                NodeKind::Document
            }
            Some("workflow") => NodeKind::Document,
            Some("seam") => NodeKind::Seam,
            Some("task-surface") | Some("task") => NodeKind::Task,
            Some("sver") => NodeKind::Sver,
            Some("skill") => NodeKind::Skill,
            _ => {
                // Infer from path and filename
                if is_skill {
                    NodeKind::Skill
                } else if is_workflow {
                    NodeKind::Document
                } else if rel_path.contains("PROPOSAL") {
                    NodeKind::Proposal
                } else if rel_path.contains("task") {
                    NodeKind::Task
                } else {
                    NodeKind::Document
                }
            }
        };

        let id_prefix = match node_kind {
            NodeKind::Skill => "skill",
            NodeKind::Sver => "sver",
            NodeKind::Proposal => "doc",
            NodeKind::Seam => "seam",
            NodeKind::Task => "task",
            NodeKind::Document => "doc",
            _ => "doc",
        };
        let node_id = format!(
            "{}:{}",
            id_prefix,
            frontmatter
                .proposal_id
                .clone()
                .unwrap_or_else(|| slugify(&file_name))
        );

        let scanned_properties = serde_json::json!({
            "status": frontmatter.status,
            "disposition": frontmatter
                .disposition
                .clone()
                .or_else(|| normalize_disposition(frontmatter.status.as_deref())),
            "domain": frontmatter.domain,
            "doc_type": frontmatter.doc_type,
            "tags": frontmatter.tags,
            "source_of_truth_targets": frontmatter.source_of_truth_targets,
            "last_updated": frontmatter.last_updated,
            "content": content,
            "content_format": "markdown",
            "content_source": "scan:file",
        });

        if !claim_and_write(
            engine,
            &mut seen,
            &mut report,
            now,
            ScannedNode {
                id: &node_id,
                kind: node_kind,
                name: &title,
                scanned: scanned_properties,
                source: &rel_path,
            },
        )? {
            continue;
        }
        count += 1;

        if let Some(domain) = frontmatter.domain.as_deref() {
            let domain_id = format!("domain:{}", domain);
            if engine.get_node(&domain_id)?.is_some() {
                upsert_scan_edge(
                    engine,
                    Edge {
                        source_id: domain_id,
                        target_id: node_id.clone(),
                        relation: EdgeRelation::Governs,
                        properties: serde_json::json!({"source": "proposal_frontmatter"}),
                        worktree: String::new(),
                    },
                )?;
            } else {
                eprintln!(
                    "[scan] Proposal {} references unknown domain '{}'. Add it to DOMAIN_MAP.md before treating it as canonical.",
                    node_id, domain
                );
            }
        }

        // Create edges for related_docs
        if let Some(refs) = &frontmatter.related_docs {
            for related in refs {
                let target_id = format!("doc:{}", slugify(&related.replace(".md", "")));
                upsert_scan_edge(
                    engine,
                    Edge {
                        source_id: node_id.clone(),
                        target_id,
                        relation: EdgeRelation::References,
                        properties: serde_json::json!({}),
                        worktree: String::new(),
                    },
                )?;
            }
        }

        // Create edges for implements
        if let Some(impls) = &frontmatter.implements {
            for imp in impls {
                let target_id = format!("seam:{}", imp);
                upsert_scan_edge(
                    engine,
                    Edge {
                        source_id: node_id.clone(),
                        target_id,
                        relation: EdgeRelation::Implements,
                        properties: serde_json::json!({}),
                        worktree: String::new(),
                    },
                )?;
            }
        }

        // Create edges for implemented_by (slices)
        if let Some(slices) = &frontmatter.implemented_by {
            for slice in slices {
                let slice_id = format!("slice:{}", slice);
                // A reference ensures existence; it must not overwrite owned state.
                if engine.get_node(&slice_id)?.is_none() {
                    engine.upsert_node(&Node {
                        id: slice_id.clone(),
                        kind: NodeKind::Slice,
                        name: slice.clone(),
                        properties: serde_json::json!({}),
                        file_path: None,
                        worktree: String::new(),
                        created_at: now,
                        embedding: None,
                        embedding_model: None,
                        embedding_dims: None,
                        embedding_updated: None,
                        embedding_hash: None,
                        updated_at: now,
                    })?;
                }
                upsert_scan_edge(
                    engine,
                    Edge {
                        source_id: node_id.clone(),
                        target_id: slice_id,
                        relation: EdgeRelation::ImplementedBy,
                        properties: serde_json::json!({}),
                        worktree: String::new(),
                    },
                )?;
            }
        }

        // Create edges for active_seams
        if let Some(seams) = &frontmatter.active_seams {
            for seam in seams {
                let seam_id = format!("seam:{}", seam);
                // Ensure the seam node exists
                // A reference ensures existence; it must not overwrite owned state.
                if engine.get_node(&seam_id)?.is_none() {
                    engine.upsert_node(&Node {
                        id: seam_id.clone(),
                        kind: NodeKind::Seam,
                        name: seam.clone(),
                        properties: serde_json::json!({}),
                        file_path: None,
                        worktree: String::new(),
                        created_at: now,
                        embedding: None,
                        embedding_model: None,
                        embedding_dims: None,
                        embedding_updated: None,
                        embedding_hash: None,
                        updated_at: now,
                    })?;
                }
                upsert_scan_edge(
                    engine,
                    Edge {
                        source_id: node_id.clone(),
                        target_id: seam_id,
                        relation: EdgeRelation::AppliesTo,
                        properties: serde_json::json!({}),
                        worktree: String::new(),
                    },
                )?;
            }
        }

        // Create edges for task_refs
        if let Some(tasks) = &frontmatter.task_refs {
            for task_ref in tasks {
                let task_id = format!("task:{}", slugify(&task_ref.replace(".md", "")));
                upsert_scan_edge(
                    engine,
                    Edge {
                        source_id: node_id.clone(),
                        target_id: task_id,
                        relation: EdgeRelation::References,
                        properties: serde_json::json!({}),
                        worktree: String::new(),
                    },
                )?;
            }
        }

        // Create UsesSver edge if sver field is present
        if let Some(sver_ref) = &frontmatter.sver {
            let sver_target = format!("doc:{}", slugify(sver_ref));
            upsert_scan_edge(
                engine,
                Edge {
                    source_id: node_id.clone(),
                    target_id: sver_target,
                    relation: EdgeRelation::UsesSver,
                    properties: serde_json::json!({}),
                    worktree: String::new(),
                },
            )?;
        }

        // If this is the SEAM_REGISTRY, parse seam table rows
        if file_name == "SEAM_REGISTRY" {
            parse_seam_registry(&body, engine, &mut seen, &mut report)?;
        }

        // If this is task.md, parse task items
        if file_name == "task" {
            parse_task_items(&body, engine, &mut seen, &mut hold, &mut report)?;
        }
    }

    let (marked, cleared) = engine.mark_ledger_sources(&seen, &hold, now)?;
    if marked > 0 || cleared > 0 {
        eprintln!(
            "[scan] ledger sources: {} newly missing (kept, flagged source_missing), {} found again",
            marked, cleared
        );
    }
    if !report.id_collisions.is_empty() {
        eprintln!(
            "[scan] {} files or rows not written: their id is held by another source, e.g. {}",
            report.id_collisions.len(),
            report
                .id_collisions
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !report.field_conflicts.is_empty() {
        eprintln!(
            "[scan] {} stored fields differ from the file and from the last scan; kept as stored, e.g. {}",
            report.field_conflicts.len(),
            report.field_conflicts.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
        );
    }
    if !report.ambiguous_task_rows.is_empty() {
        eprintln!(
            "[scan] {} docs/task.md rows have an ambiguous id (shared text and no explicit id, or a repeated or malformed explicit id); not written",
            report.ambiguous_task_rows.len()
        );
    }
    if !report.legacy_task_ids_unresolved.is_empty() {
        eprintln!(
            "[scan] {} old task.md ids have no single matching row; left untouched: {}",
            report.legacy_task_ids_unresolved.len(),
            report.legacy_task_ids_unresolved.join(", ")
        );
    }

    report.docs = count;
    report.ledger_marked_missing = marked;
    report.ledger_found_again = cleared;
    Ok(report)
}

/// Upsert an edge derived from a doc file; see [`GraphEngine::upsert_scan_edge`].
fn upsert_scan_edge(engine: &GraphEngine, edge: Edge) -> Result<()> {
    engine.upsert_scan_edge(&edge)
}

/// A node as one source file or row describes it.
struct ScannedNode<'a> {
    id: &'a str,
    kind: NodeKind,
    name: &'a str,
    scanned: serde_json::Value,
    source: &'a str,
}

/// Property holding a short hash of each value the scan last wrote, so the
/// next scan can tell a value the file still owns from one written in the
/// graph since.
pub const SCAN_BASELINE_KEY: &str = "scan_baseline";

fn value_hash(value: &serde_json::Value) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))[..16].to_string()
}

/// Write one scanned node without overwriting anything it does not own.
///
/// - Source binding: a node that already has a `file_path` keeps it. Another
///   file or row claiming the same id is reported, never written, so adding
///   a file can not take over an existing record. Within one scan the first
///   claim (sorted file order) wins.
/// - Field ownership: each scanned field is written only when the stored
///   value is absent, already equal, or still the value the scan last wrote
///   (tracked in [`SCAN_BASELINE_KEY`]). Anything else was changed in the
///   graph and is kept, and the conflict is reported. Keys the file does not
///   declare are never touched, and neither is `created_at`.
///
/// Returns whether the node was written (and so counts as seen).
fn claim_and_write(
    engine: &GraphEngine,
    seen: &mut HashSet<String>,
    report: &mut DocScanReport,
    now: chrono::DateTime<Utc>,
    node: ScannedNode<'_>,
) -> Result<bool> {
    if seen.contains(node.id) {
        report.id_collisions.push(format!(
            "{} ({}: an earlier source in this scan claimed it)",
            node.id, node.source
        ));
        return Ok(false);
    }
    let existing = engine.get_node(node.id)?;
    if let Some(bound) = existing
        .as_ref()
        .and_then(|n| n.file_path.as_deref())
        .filter(|p| !p.is_empty() && *p != node.source)
    {
        report
            .id_collisions
            .push(format!("{} ({}: bound to {})", node.id, node.source, bound));
        return Ok(false);
    }

    let mut props = existing
        .as_ref()
        .and_then(|n| n.properties.as_object().cloned())
        .unwrap_or_default();
    let mut baseline = props
        .get(SCAN_BASELINE_KEY)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    // Decide one field: Some(new value) to write, None to keep what is stored.
    let mut decide =
        |key: &str, stored: Option<&serde_json::Value>, scanned: &serde_json::Value| {
            let new_hash = value_hash(scanned);
            let outcome = match stored {
                None => Some(scanned.clone()),
                Some(current) if value_hash(current) == new_hash => None,
                Some(current)
                    if baseline.get(key).and_then(|h| h.as_str())
                        == Some(value_hash(current).as_str()) =>
                {
                    Some(scanned.clone())
                }
                Some(_) => {
                    report.field_conflicts.push(format!("{}.{}", node.id, key));
                    return None;
                }
            };
            baseline.insert(key.to_string(), new_hash.into());
            outcome
        };

    let stored_name = existing
        .as_ref()
        .map(|n| serde_json::Value::from(n.name.clone()));
    let name = match decide("@name", stored_name.as_ref(), &node.name.into()) {
        Some(v) => v.as_str().unwrap_or(node.name).to_string(),
        None => existing
            .as_ref()
            .map(|n| n.name.clone())
            .unwrap_or_else(|| node.name.to_string()),
    };
    let stored_kind = existing
        .as_ref()
        .map(|n| serde_json::Value::from(n.kind.as_str()));
    let kind = match decide("@kind", stored_kind.as_ref(), &node.kind.as_str().into()) {
        Some(_) => node.kind,
        None => existing.as_ref().map(|n| n.kind).unwrap_or(node.kind),
    };
    if let Some(scanned) = node.scanned.as_object() {
        for (key, value) in scanned {
            if is_missing_value(value) {
                // The file says nothing here; never blank a stored value.
                if !props.contains_key(key) {
                    props.insert(key.clone(), value.clone());
                }
                continue;
            }
            if let Some(v) = decide(key, props.get(key), value) {
                props.insert(key.clone(), v);
            }
        }
    }
    props.insert(
        SCAN_BASELINE_KEY.into(),
        serde_json::Value::Object(baseline),
    );

    engine.upsert_node(&Node {
        id: node.id.to_string(),
        kind,
        name,
        properties: serde_json::Value::Object(props),
        file_path: Some(node.source.to_string()),
        worktree: String::new(),
        created_at: now,
        embedding: None,
        embedding_model: None,
        embedding_dims: None,
        embedding_updated: None,
        embedding_hash: None,
        updated_at: now,
    })?;
    seen.insert(node.id.to_string());
    Ok(true)
}

fn is_missing_value(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => true,
        serde_json::Value::String(s) => s.is_empty(),
        serde_json::Value::Array(items) => items.is_empty(),
        serde_json::Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// Parse YAML frontmatter delimited by `---` lines.
fn parse_frontmatter(content: &str) -> (DocFrontmatter, String) {
    let trimmed = content.trim_start();
    if !trimmed.starts_with("---") {
        return (DocFrontmatter::default(), content.to_string());
    }

    // Find the closing `---`
    let after_first = &trimmed[3..];
    if let Some(end) = after_first.find("\n---") {
        let yaml_str = &after_first[..end];
        let body = &after_first[end + 4..];

        let fm: DocFrontmatter = serde_yaml::from_str(yaml_str).unwrap_or_default();
        (fm, body.to_string())
    } else {
        (DocFrontmatter::default(), content.to_string())
    }
}

/// Parse the seam registry markdown table to create Seam nodes.
fn parse_seam_registry(
    body: &str,
    engine: &GraphEngine,
    seen: &mut HashSet<String>,
    report: &mut DocScanReport,
) -> Result<()> {
    let now = Utc::now();

    // Regex to extract [Name.md](path) or just Name.md
    let proposal_ref_regex = Regex::new(r"\[([^\]]+\.md)\]\([^)]*\)|([^\s]+\.md)").unwrap();

    for line in body.lines() {
        let line = line.trim();
        if !line.starts_with('|') || line.starts_with("| ---") || line.starts_with("| Seam") {
            continue;
        }

        let cols: Vec<&str> = line.split('|').map(|s| s.trim()).collect();
        // Expected: ["", seam_id, domain, proposal, task_surface, ""]
        if cols.len() >= 5 {
            let seam_id = cols[1].trim_matches('`').trim();
            let domain = cols[2].trim();
            let proposal_ref = cols[3].trim();

            if seam_id.is_empty() || seam_id.contains("---") {
                continue;
            }

            let node_id = format!("seam:{}", seam_id);
            if !claim_and_write(
                engine,
                seen,
                report,
                now,
                ScannedNode {
                    id: &node_id,
                    kind: NodeKind::Seam,
                    name: seam_id,
                    scanned: serde_json::json!({
                        "domain": domain,
                        "proposal_ref": proposal_ref,
                    }),
                    source: "docs/architecture/SEAM_REGISTRY.md",
                },
            )? {
                continue;
            }

            // Create edge to proposal if proposal_ref contains a markdown link
            if !proposal_ref.is_empty() {
                // Extract proposal ID from markdown link [Name.md](path) or just Name.md
                let proposal_id = if let Some(caps) = proposal_ref_regex.captures(proposal_ref) {
                    caps.get(1).map(|m| m.as_str()).unwrap_or(proposal_ref)
                } else {
                    proposal_ref
                };
                let proposal_slug = slugify(&proposal_id.replace(".md", ""));
                let proposal_node_id = format!("doc:{}", proposal_slug);
                upsert_scan_edge(
                    engine,
                    Edge {
                        source_id: node_id.clone(),
                        target_id: proposal_node_id,
                        relation: EdgeRelation::References,
                        properties: serde_json::json!({"ref_type": "proposal"}),
                        worktree: String::new(),
                    },
                )?;
            }

            // Link seam to a known domain node if the domain exists in DOMAIN_MAP.
            if !domain.is_empty() {
                let domain_id = format!("domain:{}", domain);
                if engine.get_node(&domain_id)?.is_some() {
                    upsert_scan_edge(
                        engine,
                        Edge {
                            source_id: domain_id,
                            target_id: node_id.clone(),
                            relation: EdgeRelation::Contains,
                            properties: serde_json::json!({"source": "seam_registry"}),
                            worktree: String::new(),
                        },
                    )?;
                } else {
                    eprintln!(
                        "[scan] Seam {} references unknown domain '{}'. Add the domain to DOMAIN_MAP.md first.",
                        seam_id, domain
                    );
                }
            }
        }
    }
    Ok(())
}

/// Parse the authoritative domain catalog from DOMAIN_MAP.md into
/// `(id, title, properties)` for each domain.
fn parse_domain_map(body: &str) -> Vec<(String, String, serde_json::Value)> {
    let mut domains = Vec::new();
    let mut current_title = String::new();
    let mut current_domain_id = String::new();
    let mut current_truth: Vec<String> = Vec::new();
    let mut active_proposals: Vec<String> = Vec::new();
    let mut supporting_docs: Vec<String> = Vec::new();
    let mut current_bucket = "";

    let commit_section = |domains: &mut Vec<(String, String, serde_json::Value)>,
                          title: &str,
                          domain_id: &str,
                          current_truth: &[String],
                          active_proposals: &[String],
                          supporting_docs: &[String]| {
        if domain_id.is_empty() {
            return;
        }
        domains.push((
            format!("domain:{}", domain_id),
            title.to_string(),
            serde_json::json!({
                "scope": title,
                "current_truth": current_truth,
                "active_proposals": active_proposals,
                "supporting_docs": supporting_docs,
                "source": "docs/architecture/DOMAIN_MAP.md",
            }),
        ));
    };

    for line in body.lines() {
        let trimmed = line.trim();

        if trimmed.starts_with("## ") {
            commit_section(
                &mut domains,
                &current_title,
                &current_domain_id,
                &current_truth,
                &active_proposals,
                &supporting_docs,
            );
            current_title = trimmed.trim_start_matches("## ").trim().to_string();
            current_domain_id.clear();
            current_truth.clear();
            active_proposals.clear();
            supporting_docs.clear();
            current_bucket = "";
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("Primary domain id:") {
            current_domain_id = rest.trim().trim_matches('`').to_string();
            continue;
        }

        current_bucket = match trimmed {
            "Current truth:" => "truth",
            "Active proposals:" => "proposals",
            "Supporting docs:" => "supporting",
            _ => current_bucket,
        };

        if trimmed.starts_with("-") {
            let item = trimmed.trim_start_matches('-').trim();
            if item.is_empty() {
                continue;
            }
            match current_bucket {
                "truth" => current_truth.push(item.to_string()),
                "proposals" => active_proposals.push(item.to_string()),
                "supporting" => supporting_docs.push(item.to_string()),
                _ => {}
            }
        }
    }

    commit_section(
        &mut domains,
        &current_title,
        &current_domain_id,
        &current_truth,
        &active_proposals,
        &supporting_docs,
    );

    domains
}

/// Parse docs/task.md rows into task nodes.
///
/// Identity, in order:
/// - an explicit id written in the row, `<!-- id: my-task -->`
///   (stored as `task:my-task`, `id_source = "explicit"`), which survives any
///   edit to the row text;
/// - otherwise `task:task-md-<hash of the row text>` (`id_source =
///   "content"`), which survives inserting, removing or reordering rows.
///
/// Rows whose identity is ambiguous (two rows with the same text and no
/// explicit id, or a repeated or malformed explicit id) are reported and not
/// written, and any node already holding one of their candidate ids is left
/// untouched. Old positional ids (`task:task-md-<n>`) are linked to their
/// successor only when exactly one written row matches; otherwise they are
/// reported and left untouched.
fn parse_task_items(
    body: &str,
    engine: &GraphEngine,
    seen: &mut HashSet<String>,
    hold: &mut HashSet<String>,
    report: &mut DocScanReport,
) -> Result<()> {
    let now = Utc::now();
    let rows = collect_task_rows(body);

    for row in &rows {
        if let Some(reason) = &row.ambiguous {
            hold.extend(row.held_ids.iter().cloned());
            report
                .ambiguous_task_rows
                .push(format!("{} ({}): {}", row.id, reason, row.text));
            continue;
        }
        claim_and_write(
            engine,
            seen,
            report,
            now,
            ScannedNode {
                id: &row.id,
                kind: NodeKind::Task,
                name: &row.text,
                scanned: serde_json::json!({
                    "section": row.section,
                    "done": row.done,
                    "id_source": if row.explicit { "explicit" } else { "content" },
                }),
                source: "docs/task.md",
            },
        )?;
    }

    map_legacy_task_ids(engine, &rows, seen, hold, report, now)
}

/// One checklist row of docs/task.md.
struct TaskRow {
    id: String,
    text: String,
    /// The text as the old positional parser named it (it also stripped
    /// leading x/X and digits), used only to match old ids.
    legacy_text: String,
    section: String,
    done: bool,
    explicit: bool,
    /// Why this row's identity is ambiguous; such rows are never written.
    ambiguous: Option<String>,
    /// Ids an ambiguous row could stand for, left untouched by the scan.
    held_ids: Vec<String>,
}

/// Pull an explicit id comment (`<!-- id: value -->`) out of a row. Returns
/// the row text without the comment and the raw id, if any.
fn take_explicit_id(text: &str) -> (String, Option<String>) {
    let Some(open) = text.find("<!--") else {
        return (text.to_string(), None);
    };
    let Some(close) = text[open..].find("-->").map(|i| open + i) else {
        return (text.to_string(), None);
    };
    let inner = text[open + 4..close].trim();
    let Some(value) = inner.strip_prefix("id:") else {
        return (text.to_string(), None);
    };
    let rest = format!("{} {}", &text[..open], &text[close + 3..]);
    let rest = rest.split_whitespace().collect::<Vec<_>>().join(" ");
    (rest, Some(value.trim().to_string()))
}

fn explicit_task_id(value: &str) -> Option<String> {
    let bare = value.strip_prefix("task:").unwrap_or(value);
    let valid = !bare.is_empty()
        && bare
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'));
    // Explicit ids never take the shape of a generated one, so the two id
    // spaces can not collide.
    (valid && !bare.starts_with("task-md-")).then(|| format!("task:{bare}"))
}

fn collect_task_rows(body: &str) -> Vec<TaskRow> {
    use sha2::{Digest, Sha256};

    struct Raw {
        text: String,
        legacy_text: String,
        section: String,
        done: bool,
        explicit: Option<String>,
        key: String,
    }

    let mut raws = Vec::new();
    let mut current_section = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            current_section = trimmed.trim_start_matches('#').trim().to_string();
            continue;
        }
        let is_task = trimmed.starts_with("- [")
            || trimmed.starts_with("* [")
            || (trimmed.len() > 2 && trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()));
        if !is_task {
            continue;
        }

        let done = trimmed.contains("[x]") || trimmed.contains("[X]");
        let (text, explicit) = take_explicit_id(strip_task_marker(trimmed));
        let (legacy_line, _) = take_explicit_id(trimmed);
        let legacy_text = legacy_line
            .trim_start_matches(|c: char| {
                matches!(c, '-' | '*' | ' ' | '.' | '[' | ']' | 'x' | 'X') || c.is_ascii_digit()
            })
            .trim()
            .to_string();
        let key = text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        raws.push(Raw {
            text,
            legacy_text,
            section: current_section.clone(),
            done,
            explicit,
            key,
        });
    }

    // Count content keys among rows without an explicit id, and explicit ids.
    let mut key_counts: std::collections::HashMap<&str, usize> = Default::default();
    let mut explicit_counts: std::collections::HashMap<String, usize> = Default::default();
    for raw in &raws {
        match raw.explicit.as_deref().and_then(explicit_task_id) {
            Some(id) => *explicit_counts.entry(id).or_insert(0) += 1,
            None if raw.explicit.is_none() => *key_counts.entry(&raw.key).or_insert(0) += 1,
            None => {}
        }
    }

    raws.iter()
        .map(|raw| {
            let digest = format!("{:x}", Sha256::digest(raw.key.as_bytes()));
            let content_id = format!("task:task-md-{}", &digest[..12]);
            let (id, explicit, ambiguous, held_ids) = match &raw.explicit {
                Some(value) => match explicit_task_id(value) {
                    Some(id) if explicit_counts.get(&id) == Some(&1) => (id, true, None, vec![]),
                    Some(id) => {
                        let n = explicit_counts.get(&id).copied().unwrap_or(0);
                        (
                            id.clone(),
                            true,
                            Some(format!("explicit id used by {n} rows")),
                            vec![id],
                        )
                    }
                    None => (
                        format!("task:{value}"),
                        true,
                        Some("malformed explicit id".to_string()),
                        vec![],
                    ),
                },
                None => {
                    let n = key_counts.get(raw.key.as_str()).copied().unwrap_or(0);
                    if n == 1 {
                        (content_id, false, None, vec![])
                    } else {
                        // Hold the base id and every suffixed id an earlier
                        // build may have given these rows.
                        let mut held = vec![content_id.clone()];
                        held.extend((2..=n.max(2)).map(|i| format!("{content_id}-{i}")));
                        (
                            content_id,
                            false,
                            Some(format!("{n} rows share this text; add an explicit id")),
                            held,
                        )
                    }
                }
            };
            TaskRow {
                id,
                text: raw.text.clone(),
                legacy_text: raw.legacy_text.clone(),
                section: raw.section.clone(),
                done: raw.done,
                explicit,
                ambiguous,
                held_ids,
            }
        })
        .collect()
}

/// Strip a list bullet and checkbox (`- [ ] `, `* [x] `) or a number
/// (`3. `, `3) `) from the front of a row, keeping the text itself intact.
fn strip_task_marker(row: &str) -> &str {
    let mut rest = row.trim();
    if let Some(r) = rest.strip_prefix("- ").or_else(|| rest.strip_prefix("* ")) {
        rest = r.trim_start();
    } else {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 {
            let after = &rest[digits..];
            if let Some(r) = after.strip_prefix('.').or_else(|| after.strip_prefix(')')) {
                rest = r.trim_start();
            }
        }
    }
    for marker in ["[ ]", "[x]", "[X]"] {
        if let Some(r) = rest.strip_prefix(marker) {
            rest = r.trim_start();
            break;
        }
    }
    rest
}

fn is_legacy_task_id(id: &str) -> bool {
    id.strip_prefix("task:task-md-")
        .is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Link old positional task ids to their stable successor. Every old node is
/// held from source-missing flagging (its row now lives under the new id).
/// When exactly one written row has its text, and no other old id claims that
/// row, the old node gets `superseded_by` and the successor `legacy_ids`.
/// Anything else is reported and the old node is not written at all.
fn map_legacy_task_ids(
    engine: &GraphEngine,
    rows: &[TaskRow],
    seen: &HashSet<String>,
    hold: &mut HashSet<String>,
    report: &mut DocScanReport,
    now: chrono::DateTime<Utc>,
) -> Result<()> {
    let all_legacy: Vec<Node> = engine
        .query_nodes(Some(NodeKind::Task), None)?
        .into_iter()
        .filter(|n| n.worktree.is_empty() && is_legacy_task_id(&n.id))
        .collect();
    hold.extend(all_legacy.iter().map(|n| n.id.clone()));
    let mut legacy: Vec<Node> = all_legacy
        .into_iter()
        .filter(|n| n.properties.get("superseded_by").is_none())
        .collect();
    legacy.sort_by(|a, b| a.id.cmp(&b.id));
    if legacy.is_empty() {
        return Ok(());
    }

    let candidates: Vec<Vec<&TaskRow>> = legacy
        .iter()
        .map(|node| {
            let name = node.name.trim();
            rows.iter()
                .filter(|r| r.legacy_text == name || r.text == name)
                .collect()
        })
        .collect();
    // How many old nodes point at each row, so two old ids never both claim
    // one successor.
    let mut claims: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for found in &candidates {
        if let [row] = found.as_slice() {
            *claims.entry(row.id.as_str()).or_insert(0) += 1;
        }
    }

    for (node, found) in legacy.iter().zip(&candidates) {
        let outcome = match found.as_slice() {
            [row] if row.ambiguous.is_some() || !seen.contains(&row.id) => {
                Err("its row has no unambiguous id")
            }
            [row] if claims.get(row.id.as_str()) == Some(&1) => Ok(*row),
            [_] => Err("more than one old id matches the same row"),
            [] => Err("no row in docs/task.md has this text"),
            _ => Err("several rows in docs/task.md have this text"),
        };
        match outcome {
            Ok(row) => {
                let mut props = node.properties.as_object().cloned().unwrap_or_default();
                props.insert("superseded_by".into(), row.id.clone().into());
                write_properties(engine, node, props, now)?;

                if let Some(successor) = engine.get_node(&row.id)? {
                    let mut sprops = successor
                        .properties
                        .as_object()
                        .cloned()
                        .unwrap_or_default();
                    let mut ids: Vec<serde_json::Value> = sprops
                        .get("legacy_ids")
                        .and_then(|v| v.as_array().cloned())
                        .unwrap_or_default();
                    if !ids.iter().any(|v| v.as_str() == Some(node.id.as_str())) {
                        ids.push(node.id.clone().into());
                    }
                    sprops.insert("legacy_ids".into(), ids.into());
                    write_properties(engine, &successor, sprops, now)?;
                }
                report.legacy_task_ids_mapped += 1;
            }
            Err(reason) => {
                report
                    .legacy_task_ids_unresolved
                    .push(format!("{} ({})", node.id, reason));
            }
        }
    }
    Ok(())
}

fn write_properties(
    engine: &GraphEngine,
    node: &Node,
    props: serde_json::Map<String, serde_json::Value>,
    now: chrono::DateTime<Utc>,
) -> Result<()> {
    let mut updated = node.clone();
    updated.properties = serde_json::Value::Object(props);
    updated.updated_at = now;
    engine.upsert_node(&updated)
}

/// Identity stem for a doc file. Container-style filenames
/// (skills/foo/SKILL.md, docs/bar/README.md) carry their identity in the
/// parent directory; using the bare stem collapses every such file onto one
/// node id (e.g. skill:skill), each upsert overwriting the previous one.
fn doc_identity_stem(file_path: &Path) -> String {
    let stem = file_path
        .file_stem()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let parent_name = file_path
        .parent()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string());
    match (stem.to_ascii_lowercase().as_str(), parent_name) {
        ("skill", Some(parent)) => parent,
        ("readme", Some(parent)) => format!("{}-readme", parent),
        _ => stem,
    }
}

fn slugify(s: &str) -> String {
    s.to_lowercase()
        .replace([' ', '_'], "-")
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-')
        .collect()
}

fn normalize_disposition(status: Option<&str>) -> Option<String> {
    let status = status?.trim();

    match status {
        "proposed" | "draft" => Some("proposed".to_string()),
        "accepted-current-slice" | "accepted for current slice" | "accepted_current_slice" => {
            Some("accepted-current-slice".to_string())
        }
        "in-progress" | "in progress" | "active" => Some("accepted-current-slice".to_string()),
        "implemented" => Some("implemented".to_string()),
        "superseded" => Some("superseded".to_string()),
        "deferred" => Some("deferred".to_string()),
        other => Some(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::{doc_identity_stem, normalize_disposition, parse_frontmatter};
    use std::path::Path;

    #[test]
    fn container_style_filenames_take_identity_from_parent_dir() {
        assert_eq!(
            doc_identity_stem(Path::new("skills/graph-intelligence/SKILL.md")),
            "graph-intelligence"
        );
        assert_eq!(
            doc_identity_stem(Path::new("skills/check-engine/SKILL.md")),
            "check-engine"
        );
        assert_eq!(
            doc_identity_stem(Path::new("docs/architecture/README.md")),
            "architecture-readme"
        );
        assert_eq!(
            doc_identity_stem(Path::new("docs/architecture/ARCHITECTURE.md")),
            "ARCHITECTURE"
        );
    }

    #[test]
    fn parses_array_tags_and_status_fields() {
        let content = r#"---
title: Example Proposal
doc_type: proposal
domain: runtime-sessions
status: implemented
tags:
  - sessions
  - approvals
related_docs:
  - ARCHITECTURE_STATUS.md
---

# Body
"#;

        let (frontmatter, body) = parse_frontmatter(content);
        assert_eq!(frontmatter.title.as_deref(), Some("Example Proposal"));
        assert_eq!(frontmatter.doc_type.as_deref(), Some("proposal"));
        assert_eq!(frontmatter.domain.as_deref(), Some("runtime-sessions"));
        assert_eq!(frontmatter.status.as_deref(), Some("implemented"));
        assert_eq!(
            frontmatter.tags.as_ref().unwrap(),
            &vec!["sessions".to_string(), "approvals".to_string()]
        );
        assert!(body.contains("# Body"));
    }

    #[test]
    fn normalizes_common_disposition_aliases() {
        assert_eq!(
            normalize_disposition(Some("draft")).as_deref(),
            Some("proposed")
        );
        assert_eq!(
            normalize_disposition(Some("in-progress")).as_deref(),
            Some("accepted-current-slice")
        );
        assert_eq!(
            normalize_disposition(Some("implemented")).as_deref(),
            Some("implemented")
        );
    }
}
