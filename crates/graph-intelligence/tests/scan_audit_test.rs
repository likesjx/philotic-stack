//! The write-free scan audit: it must report what a scan would change and
//! never write to the database, its sidecars, the source tree or Git
//! metadata.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use graph_intelligence::scanner::audit::{
    audit_scan, check_output_path, fingerprint_db, input_manifest, snapshot_database_with,
    write_new_report, AuditOptions, SourceResolver,
};
use graph_intelligence::{full_scan, GraphEngine, Mutation, ScanConfig};
use sha2::{Digest, Sha256};

fn config() -> ScanConfig {
    ScanConfig {
        rust_roots: vec!["crates".to_string()],
        doc_roots: vec!["docs".to_string()],
        git_repo: ".".to_string(),
        worktree: "develop".to_string(),
    }
}

fn all() -> AuditOptions {
    AuditOptions {
        max_items: None,
        show_values: false,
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
fn seeded(dir: &Path) -> (PathBuf, PathBuf) {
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

/// Every path under `dir` (files, directories, symlinks) with its kind, size,
/// modified time and, for files, sha256. Two equal trees mean nothing was
/// created, removed or changed, including lock files that came and went
/// (their directory's modified time changes).
fn tree(dir: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for entry in walkdir::WalkDir::new(dir)
        .follow_links(false)
        .sort_by_file_name()
    {
        let entry = entry.unwrap();
        let meta = fs::symlink_metadata(entry.path()).unwrap();
        let mtime = meta
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let value = if meta.is_file() {
            let bytes = fs::read(entry.path()).unwrap();
            format!(
                "file {} {mtime} {}",
                bytes.len(),
                hex::encode(Sha256::digest(&bytes))
            )
        } else {
            format!("{:?} {mtime}", meta.file_type())
        };
        out.insert(entry.path().display().to_string(), value);
    }
    out
}

fn assert_same_tree(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) {
    let changed: Vec<_> = before
        .iter()
        .filter(|(k, v)| after.get(*k) != Some(*v))
        .map(|(k, _)| k.clone())
        .chain(after.keys().filter(|k| !before.contains_key(*k)).cloned())
        .collect();
    assert!(changed.is_empty(), "inputs changed: {changed:?}");
}

#[test]
fn audit_leaves_every_input_untouched_and_reports_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let before = fingerprint_db(&db).unwrap();
    let files_before = tree(dir.path());

    let report = audit_scan(&db, &root, &config(), &all()).unwrap();

    // Zero-write evidence: the database, its sidecars, the source tree and
    // Git metadata are byte-identical, and no file was created.
    assert!(report.zero_write);
    assert!(report.db_unchanged);
    assert!(report.input_boundary.unchanged);
    assert!(report.input_boundary.entries_checked > 10);
    assert_eq!(report.db_before, before);
    assert_eq!(report.snapshot.attempts, 1);
    assert_eq!(report.snapshot.main_sha256, before.main.sha256);
    assert_same_tree(&files_before, &tree(dir.path()));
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

    // The logged graph edit on `kept` is newer than its source file, so
    // every change the scan would make to that record is flagged for review,
    // with the edit's author as provenance.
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
    // as a dropped value and flagged the same way.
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

/// A database a server has open: WAL mode, committed frames not yet
/// checkpointed, `-wal` and `-shm` present and held by another connection.
/// The audit must read the committed WAL content and leave every file,
/// sidecar and Git file exactly as it was.
#[test]
fn audit_of_a_live_wal_database_reads_committed_frames_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let live = rusqlite::Connection::open(&db).unwrap();
    live.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA wal_autocheckpoint = 0;
         INSERT INTO nodes (id, kind, name, properties, created_at, updated_at)
         VALUES ('task:wal-only', 'task', 'wal only', '{}',
                 '2026-12-08T00:00:00Z', '2026-12-08T00:00:00Z');",
    )
    .unwrap();
    let live_nodes: i64 = live
        .query_row("SELECT COUNT(*) FROM nodes", [], |r| r.get(0))
        .unwrap();
    let before = fingerprint_db(&db).unwrap();
    assert!(before.wal.exists && before.wal.bytes > 0);
    assert!(before.shm.exists);
    let files_before = tree(dir.path());

    let report = audit_scan(&db, &root, &config(), &all()).unwrap();

    assert!(report.zero_write);
    assert_eq!(
        report.snapshot.wal_sha256.as_deref(),
        Some(before.wal.sha256.as_str())
    );
    assert_eq!(report.counts.nodes_before as i64, live_nodes);
    assert_same_tree(&files_before, &tree(dir.path()));
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    drop(live);
}

#[test]
fn audit_creates_no_sidecar_when_none_exists() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let before = fingerprint_db(&db).unwrap();
    assert!(!before.wal.exists && !before.shm.exists && !before.journal.exists);
    let files_before = tree(dir.path());

    let report = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap();

    assert!(report.zero_write);
    assert_eq!(report.snapshot.wal_sha256, None);
    assert_same_tree(&files_before, &tree(dir.path()));
}

/// Two reads of a database being written can disagree. The snapshot is one
/// copy checked against fingerprints taken before and after it; a change in
/// between forces a retry, and changes on every attempt stop the audit with
/// no report.
#[test]
fn snapshot_is_retried_then_refused_when_the_database_changes_mid_copy() {
    let dir = tempfile::tempdir().unwrap();
    let (_root, db) = seeded(dir.path());
    let bump = |n: u32| {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute(
            "UPDATE nodes SET updated_at = ?1 WHERE id = (SELECT MIN(id) FROM nodes)",
            [format!("2026-12-0{n}T00:00:00Z")],
        )
        .unwrap();
    };

    let (snapshot, info) = snapshot_database_with(&db, &[], &mut |attempt| {
        if attempt == 1 {
            bump(1);
        }
    })
    .unwrap();
    assert_eq!(info.attempts, 2);
    let stamp: String = snapshot
        .query_row(
            "SELECT updated_at FROM nodes WHERE id = (SELECT MIN(id) FROM nodes)",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(stamp, "2026-12-01T00:00:00Z");

    let err = snapshot_database_with(&db, &[], &mut |attempt| bump(attempt + 1)).unwrap_err();
    assert!(err
        .to_string()
        .contains("changed while it was being copied"));
}

#[test]
fn snapshot_directory_must_be_outside_every_input() {
    let dir = tempfile::tempdir().unwrap();
    let (_root, db) = seeded(dir.path());
    let tmp = std::env::temp_dir().canonicalize().unwrap();
    let err = snapshot_database_with(&db, &[tmp], &mut |_| {}).unwrap_err();
    assert!(err.to_string().contains("set TMPDIR elsewhere"));
}

#[test]
fn values_are_redacted_unless_asked() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());

    let redacted = audit_scan(&db, &root, &config(), &all()).unwrap();
    assert!(redacted.values_redacted);
    let json = serde_json::to_string(&redacted).unwrap();
    assert!(!json.contains("\"preview\""));
    assert!(!json.contains("now documented differently"));
    let change = redacted
        .field_changes
        .iter()
        .find(|c| c.field == "doc_comment")
        .unwrap();
    assert_eq!(change.after.kind, "string");
    assert!(change.after.chars > 0 && change.after.preview.is_none());

    let shown = audit_scan(
        &db,
        &root,
        &config(),
        &AuditOptions {
            max_items: None,
            show_values: true,
        },
    )
    .unwrap();
    assert!(!shown.values_redacted);
    assert!(serde_json::to_string(&shown)
        .unwrap()
        .contains("now documented differently"));
}

#[test]
fn report_must_go_to_a_new_file_outside_every_input() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let elsewhere = tempfile::tempdir().unwrap();

    for inside in [
        root.join("report.json"),
        root.join("crates/report.json"),
        root.join(".git/report.json"),
        dir.path().join("report.json"),
    ] {
        let err = check_output_path(&inside, &db, &root).unwrap_err();
        assert!(
            err.to_string().contains("outside every input"),
            "{inside:?}"
        );
    }
    assert!(check_output_path(&db, &db, &root).is_err());

    let out = elsewhere.path().join("report.json");
    check_output_path(&out, &db, &root).unwrap();
    write_new_report(&out, "{}").unwrap();
    let err = check_output_path(&out, &db, &root).unwrap_err();
    assert!(err.to_string().contains("already exists"));
    assert!(write_new_report(&out, "{}").is_err());
}

#[test]
fn stored_paths_outside_the_root_are_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let (root, _db) = seeded(dir.path());
    let outside = dir.path().join("outside.rs");
    fs::write(&outside, "pub fn secret() {}\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("crates/demo/src/link.rs")).unwrap();

    let mut sources = SourceResolver::new(&root, &config());
    assert_eq!(sources.state("crates/demo/src/lib.rs").0, "present");
    assert_eq!(sources.state("demo/src/lib.rs").0, "present");
    assert_eq!(sources.state("crates/demo/src/absent.rs").0, "missing");
    assert_eq!(sources.state("../outside.rs").0, "outside_root");
    assert_eq!(sources.state("crates/../../outside.rs").0, "outside_root");
    assert_eq!(sources.state(outside.to_str().unwrap()).0, "outside_root");
    let inside_abs = root.join("crates/demo/src/lib.rs");
    assert_eq!(sources.state(inside_abs.to_str().unwrap()).0, "present");

    #[cfg(unix)]
    {
        assert_eq!(sources.state("crates/demo/src/link.rs").0, "outside_root");
        let manifest = input_manifest(&root).unwrap();
        assert_eq!(
            manifest.symlinks_leaving_root(),
            &["crates/demo/src/link.rs".to_string()]
        );
    }
}

#[test]
fn scan_that_fails_part_way_leaves_every_input_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    {
        // A trigger that aborts the scan at its first function, after it has
        // already cleared the worktree and rewritten the crate and module on
        // the copy.
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER synthetic_failure BEFORE INSERT ON nodes
             WHEN NEW.kind = 'function'
             BEGIN SELECT RAISE(ABORT, 'synthetic failure'); END;",
        )
        .unwrap();
    }
    let before = fingerprint_db(&db).unwrap();
    let files_before = tree(dir.path());

    let report = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap();

    assert!(report
        .scan_error
        .as_deref()
        .is_some_and(|e| e.contains("synthetic failure")));
    assert!(report.zero_write);
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    assert_same_tree(&files_before, &tree(dir.path()));
}

#[test]
fn audit_of_a_missing_database_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("absent.db");
    let err = audit_scan(&db, dir.path(), &config(), &AuditOptions::default()).unwrap_err();
    assert!(err.to_string().contains("not found"));
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
}

/// Exact-source run: build a graph from this workspace, then audit a scan of
/// the very same files. Nothing on disk changed, so no record may be
/// reported as a confirmed absence, and no input may change.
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

    assert!(report.db_unchanged);
    assert!(
        report.input_boundary.unchanged,
        "workspace changed: {:?}",
        report.input_boundary.changed
    );
    assert!(report.zero_write);
    assert_eq!(report.snapshot.attempts, 1);
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    assert!(report.scan_error.is_none());
    assert_eq!(report.counts.removed_source_missing, 0);
    assert_eq!(report.counts.removed_source_outside_root, 0);
    assert_eq!(report.counts.flagged_missing, 0);
    assert_eq!(report.counts.older_source_overwrites, 0);
    eprintln!(
        "exact-source audit: {} nodes, {} recreated, {} field changes, {} dropped, {} removed, \
         {} input entries checked",
        report.counts.nodes_before,
        report.counts.nodes_recreated,
        report.counts.field_changes,
        report.counts.dropped_values,
        report.counts.nodes_removed + report.counts.edges_removed + report.counts.snippets_removed,
        report.input_boundary.entries_checked,
    );
}

/// The `scan-audit` binary end to end on a synthetic database: it refuses a
/// report path inside an input before reading anything, writes a new
/// owner-only file elsewhere, and leaves every input untouched.
#[test]
fn scan_audit_binary_writes_only_a_new_report_outside_the_inputs() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let elsewhere = tempfile::tempdir().unwrap();
    let files_before = tree(dir.path());
    let run = |out: &Path| {
        Command::new(env!("CARGO_BIN_EXE_scan-audit"))
            .arg("--db")
            .arg(&db)
            .arg("--root")
            .arg(&root)
            .arg("--out")
            .arg(out)
            .output()
            .unwrap()
    };

    let refused = run(&root.join("report.json"));
    assert!(!refused.status.success());
    assert!(!root.join("report.json").exists());

    let out = elsewhere.path().join("report.json");
    let ok = run(&out);
    assert!(
        ok.status.success(),
        "{}",
        String::from_utf8_lossy(&ok.stderr)
    );
    let json = fs::read_to_string(&out).unwrap();
    let report: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(report["zero_write"], true);
    assert_eq!(report["values_redacted"], true);
    assert!(!json.contains("\"preview\""));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&out).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert!(
        !run(&out).status.success(),
        "an existing report is never overwritten"
    );
    assert_same_tree(&files_before, &tree(dir.path()));
}
