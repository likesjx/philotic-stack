//! The write-free scan audit: it must report what a scan would change and
//! never write to the database it audits.

use std::fs;
use std::path::Path;
use std::process::Command;

use graph_intelligence::scanner::audit::{
    audit_scan, fingerprint_db, open_read_only, AuditOptions,
};
use graph_intelligence::{full_scan, GraphEngine, Mutation, ScanConfig};

fn config() -> ScanConfig {
    ScanConfig {
        rust_roots: vec!["crates".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: "develop".to_string(),
    }
}

fn write(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

/// A small repository: one crate with two functions, one proposal doc.
fn fixture(root: &Path) {
    write(
        root,
        "crates/demo/Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    );
    write(
        root,
        "crates/demo/src/lib.rs",
        "/// Kept.\npub fn kept() -> u32 {\n    1\n}\n\n/// Removed later.\npub fn gone() -> u32 {\n    2\n}\n",
    );
    write(
        root,
        "docs/proposals/audit-demo.md",
        "# Audit demo\n\nBody.\n",
    );
    git(root, &["init", "-q", "-b", "develop"]);
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "fixture"]);
}

/// Build a graph database from the fixture, then edit the graph and the
/// files so the next scan has something to change.
fn seeded(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = dir.join("repo");
    fs::create_dir_all(&root).unwrap();
    fixture(&root);
    let db = dir.join("graph.db");
    {
        let mut engine = GraphEngine::open(db.to_str().unwrap()).unwrap();
        full_scan(&root, &config(), &mut engine).unwrap();

        // A graph-side edit on a code node: an authored property, recorded
        // as a non-scan mutation.
        let id = engine
            .query_nodes(None, None)
            .unwrap()
            .into_iter()
            .find(|n| n.name.ends_with("kept") && n.id.contains("kept"))
            .expect("kept function node")
            .id;
        let mut node = engine.get_node(&id).unwrap().unwrap();
        node.properties["owner_note"] = serde_json::json!("written in the graph");
        engine.upsert_node(&node).unwrap();
        engine
            .record_mutation(&Mutation {
                id: "m-graph-edit".to_string(),
                timestamp: chrono::Utc::now() + chrono::Duration::hours(1),
                agent: Some("felix".to_string()),
                session: None,
                action: "update_properties".to_string(),
                target_node: Some(id),
                from_value: None,
                to_value: None,
                reason: Some("graph edit".to_string()),
                details: serde_json::json!({}),
            })
            .unwrap();
    }
    // Files change after the graph was built.
    write(
        &root,
        "crates/demo/src/lib.rs",
        "/// Kept, now documented differently.\npub fn kept() -> u32 {\n    10\n}\n",
    );
    fs::remove_file(root.join("docs/proposals/audit-demo.md")).unwrap();
    (root, db)
}

fn node_count(db: &Path) -> i64 {
    let conn = open_read_only(db).unwrap();
    conn.query_row("SELECT COUNT(*) FROM nodes", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn audit_leaves_the_database_byte_identical_and_reports_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let before = fingerprint_db(&db).unwrap();
    let nodes_before = node_count(&db);

    let report = audit_scan(&db, &root, &config(), &AuditOptions { max_items: None }).unwrap();

    // Zero-write evidence.
    assert!(report.zero_write);
    assert_eq!(report.db_before, before);
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    assert_eq!(node_count(&db), nodes_before);
    assert!(report.scan_error.is_none());

    // Exact-source evidence: the report names the commit it read.
    let head = report.source.git_head.as_deref().expect("git head");
    assert_eq!(head.len(), 40);
    assert_eq!(report.source.git_dirty, Some(true));

    // The removed function (deleted by some scanners, flagged missing by
    // others): its file is still there, so it is not a confirmed absence.
    let absences: Vec<_> = report
        .removed_records
        .iter()
        .chain(report.flagged_missing.iter())
        .collect();
    let gone = absences
        .iter()
        .find(|r| r.record.contains("gone") && r.kind == "function")
        .expect("removed or flagged function reported");
    assert_eq!(gone.source_class, "source_present");

    // The deleted doc is the only confirmed absence.
    let doc = absences
        .iter()
        .find(|r| r.record == "doc:audit-demo")
        .expect("deleted doc reported");
    assert_eq!(doc.source_class, "source_missing");
    assert!(absences
        .iter()
        .filter(|r| r.source_class == "source_missing")
        .all(|r| r.record.contains("audit-demo")));

    // The graph edit on `kept` is newer than its source file, so every
    // change the scan would make to that record is an older-source
    // overwrite, with the edit's author as provenance.
    let snippet = report
        .field_changes
        .iter()
        .find(|c| {
            c.record.starts_with("snippet:")
                && c.record.ends_with("kept")
                && c.field == "doc_comment"
        })
        .expect("snippet doc_comment change reported");
    assert!(snippet.provenance.graph_edit_newer_than_source);
    assert_eq!(
        snippet
            .provenance
            .last_graph_edit
            .as_ref()
            .unwrap()
            .agent
            .as_deref(),
        Some("felix")
    );
    assert!(report
        .older_source_overwrites
        .iter()
        .any(|s| s.starts_with("snippet:") && s.ends_with(" doc_comment")));

    // If the scanner drops the graph-authored property, that is reported
    // as a dropped value and as an older-source overwrite.
    if let Some(dropped) = report
        .dropped_values
        .iter()
        .find(|d| d.field == "owner_note")
    {
        assert!(dropped.provenance.graph_edit_newer_than_source);
        assert!(report
            .older_source_overwrites
            .iter()
            .any(|s| s.ends_with(" owner_note")));
    }

    // Snippet fields the scan would replace.
    assert!(report.counts.snippet_field_changes > 0);
}

#[test]
fn read_only_handle_refuses_writes_even_with_query_only_off() {
    let dir = tempfile::tempdir().unwrap();
    let (_root, db) = seeded(dir.path());
    let before = fingerprint_db(&db).unwrap();

    let conn = open_read_only(&db).unwrap();
    let insert = "INSERT INTO nodes (id, kind, name, created_at, updated_at)
                  VALUES ('x', 'task', 'x', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')";
    assert!(conn.execute(insert, []).is_err());
    assert!(conn.execute("DELETE FROM nodes", []).is_err());
    conn.execute_batch("PRAGMA query_only = OFF;").unwrap();
    assert!(conn.execute(insert, []).is_err());
    assert!(conn.execute("DELETE FROM edges", []).is_err());
    drop(conn);

    assert_eq!(fingerprint_db(&db).unwrap(), before);
}

#[test]
fn scan_that_fails_part_way_leaves_the_database_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    {
        // A trigger that aborts the scan at its first function, after it has
        // already cleared the worktree and rewritten the crate and module on
        // the copy.
        let engine = GraphEngine::open(db.to_str().unwrap()).unwrap();
        drop(engine);
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER synthetic_failure BEFORE INSERT ON nodes
             WHEN NEW.kind = 'function'
             BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END;",
        )
        .unwrap();
    }
    let before = fingerprint_db(&db).unwrap();
    let nodes_before = node_count(&db);

    let report = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap();

    assert!(report
        .scan_error
        .as_deref()
        .is_some_and(|e| e.contains("synthetic failure")));
    assert!(report.zero_write);
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    assert_eq!(node_count(&db), nodes_before);
}

#[test]
fn audit_of_a_missing_database_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("absent.db");
    let err = audit_scan(&db, dir.path(), &config(), &AuditOptions::default()).unwrap_err();
    assert!(err.to_string().contains("not found"));
    assert!(!db.exists());
}

/// Exact-source run: build a graph from this workspace, then audit a scan of
/// the very same files. Nothing on disk changed, so no record may be
/// reported as a confirmed absence, and the database must be untouched.
#[test]
fn exact_source_audit_of_this_workspace_is_zero_write() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.parent().and_then(|p| p.parent()).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("graph.db");
    {
        let mut engine = GraphEngine::open(db.to_str().unwrap()).unwrap();
        full_scan(root, &config(), &mut engine).unwrap();
    }
    let before = fingerprint_db(&db).unwrap();

    let report = audit_scan(&db, root, &config(), &AuditOptions::default()).unwrap();

    assert!(report.zero_write);
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    assert!(report.scan_error.is_none());
    assert_eq!(report.counts.removed_source_missing, 0);
    assert_eq!(report.counts.flagged_missing, 0);
    assert_eq!(report.counts.older_source_overwrites, 0);
    eprintln!(
        "exact-source audit: {} nodes, {} recreated, {} field changes, {} dropped, {} removed",
        report.counts.nodes_before,
        report.counts.nodes_recreated,
        report.counts.field_changes,
        report.counts.dropped_values,
        report.counts.nodes_removed + report.counts.edges_removed + report.counts.snippets_removed,
    );
}
