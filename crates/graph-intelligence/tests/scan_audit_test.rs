//! The write-free scan audit: it must report what a scan would change and
//! never write to the database, its sidecars, the source tree or Git
//! metadata.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use graph_intelligence::scanner::audit::{
    audit_scan, audit_scan_with, check_output_path, fingerprint_db, input_manifest,
    snapshot_database_with, write_new_report, AuditFailure, AuditOptions, SourceResolver,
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

/// Every entry, identifiers shown, values redacted: what a local review uses.
fn all() -> AuditOptions {
    AuditOptions {
        max_items: None,
        show_values: false,
        show_identifiers: true,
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
            match fs::read(entry.path()) {
                Ok(bytes) => format!(
                    "file {} {mtime} {}",
                    bytes.len(),
                    hex::encode(Sha256::digest(&bytes))
                ),
                // A file the test made unreadable: compare what can be seen.
                Err(_) => format!(
                    "file {} {mtime} unreadable {:o}",
                    meta.len(),
                    meta.permissions().mode_bits()
                ),
            }
        } else {
            format!("{:?} {mtime}", meta.file_type())
        };
        out.insert(entry.path().display().to_string(), value);
    }
    out
}

trait ModeBits {
    fn mode_bits(&self) -> u32;
}

impl ModeBits for fs::Permissions {
    #[cfg(unix)]
    fn mode_bits(&self) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        self.mode()
    }
    #[cfg(not(unix))]
    fn mode_bits(&self) -> u32 {
        u32::from(self.readonly())
    }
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
    assert!(redacted.redaction.values);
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
            show_identifiers: true,
        },
    )
    .unwrap();
    assert!(!shown.redaction.values);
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
    // The writer checks the path itself, whoever calls it.
    for inside in [root.join("report.json"), dir.path().join("report.json")] {
        assert!(write_new_report(&inside, &db, &root, "{}").is_err());
        assert!(!inside.exists());
    }
    write_new_report(&out, &db, &root, "{}").unwrap();
    let err = check_output_path(&out, &db, &root).unwrap_err();
    assert!(err.to_string().contains("already exists"));
    assert!(write_new_report(&out, &db, &root, "{}").is_err());
    assert_eq!(fs::read_to_string(&out).unwrap(), "{}");
    assert!(staging_left(elsewhere.path()).is_empty());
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

    let report = audit_scan(&db, &root, &config(), &all()).unwrap();

    assert!(report
        .scan_error
        .as_deref()
        .is_some_and(|e| e.contains("synthetic failure")));
    assert!(report.zero_write);

    // Shared evidence keeps the error's class, not its text.
    let shared = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap();
    let diagnostic = shared.scan_error.as_deref().unwrap();
    assert!(diagnostic.starts_with("sqlite "), "{diagnostic}");
    assert!(!diagnostic.contains("synthetic failure"), "{diagnostic}");
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    assert_same_tree(&files_before, &tree(dir.path()));
}

#[test]
fn audit_of_a_missing_database_creates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("absent.db");
    let err = audit_scan(&db, dir.path(), &config(), &AuditOptions::default()).unwrap_err();
    assert!(err.to_string().contains("not found"));
    let f = failure(&err);
    assert_eq!(f.stage, "fingerprint");
    assert!(f.final_check.as_ref().expect("final check ran").zero_write);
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
    assert_eq!(report["redaction"]["values"], true);
    assert_eq!(report["redaction"]["identifiers"], true);
    assert!(!json.contains("\"preview\""));
    assert!(!json.contains(dir.path().to_str().unwrap()));
    assert!(!json.contains("felix"));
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

fn failure(err: &anyhow::Error) -> &AuditFailure {
    err.downcast_ref::<AuditFailure>()
        .unwrap_or_else(|| panic!("not an AuditFailure: {err:#}"))
}

/// Insert a record the scan does not produce, so the scan removes it or
/// flags it missing, pointing at `file_path`.
fn add_doc_node(db: &Path, id: &str, file_path: &str, properties: &str) {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.execute(
        "INSERT INTO nodes (id, kind, name, properties, file_path, worktree, created_at, updated_at)
         VALUES (?1, 'doc', ?1, ?3, ?2, 'develop', '2026-12-08T00:00:00Z', '2026-12-08T00:00:00Z')",
        [id, file_path, properties],
    )
    .unwrap();
}

fn absence<'a>(
    report: &'a graph_intelligence::scanner::audit::ScanAuditReport,
    record: &str,
) -> &'a graph_intelligence::scanner::audit::RemovedRecord {
    report
        .removed_records
        .iter()
        .chain(report.flagged_missing.iter())
        .find(|r| r.record == record)
        .unwrap_or_else(|| panic!("{record} neither removed nor flagged missing"))
}

/// Out-of-root sources, all synthetic. The library refuses a configuration
/// root or a symlink that leaves the scan root before it reads the database,
/// runs the final check on the way out, and never reads a stored path that
/// resolves outside the root.
#[test]
fn out_of_root_sources_are_refused_or_never_read() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let outside = dir.path().join("outside");
    write(
        &outside,
        "secret.md",
        "# Outside secret\n\nnot part of the repo\n",
    );
    add_doc_node(&db, "doc:outside-relative", "../outside/secret.md", "{}");
    add_doc_node(
        &db,
        "doc:outside-absolute",
        outside.join("secret.md").to_str().unwrap(),
        "{}",
    );

    // A stored path outside the root is classed outside_root, not read.
    let files_before = tree(dir.path());
    let report = audit_scan(&db, &root, &config(), &all()).unwrap();
    assert!(report.zero_write);
    for id in ["doc:outside-relative", "doc:outside-absolute"] {
        let r = absence(&report, id);
        assert_eq!(r.source_class, "source_outside_root", "{id}");
        assert_eq!(r.provenance.source_modified, None, "{id}");
    }
    assert_same_tree(&files_before, &tree(dir.path()));

    // Configured roots that leave the scan root: refused before the
    // database's content is read, and the final check still runs.
    for bad in ["../outside", "/etc", "crates/../../outside"] {
        let mut cfg = config();
        cfg.rust_roots = vec![bad.to_string()];
        let err = audit_scan(&db, &root, &cfg, &AuditOptions::default()).unwrap_err();
        let f = failure(&err);
        assert_eq!(f.stage, "config", "{bad}");
        assert!(f.final_check.as_ref().expect("final check ran").zero_write);
        assert!(!f.diagnostic.contains(bad), "{}", f.diagnostic);
    }

    // A symlink in a scanned directory that points outside the root: the
    // scanner would read through it, so the audit stops, and the final
    // check still runs and shows nothing changed.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, root.join("docs/escape")).unwrap();
        let files_before = tree(dir.path());
        let err = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap_err();
        let f = failure(&err);
        assert_eq!(f.stage, "confinement");
        let check = f.final_check.as_ref().expect("final check ran");
        assert!(check.zero_write && check.db_unchanged && check.input_boundary.unchanged);
        assert_eq!(check.input_boundary.symlinks_leaving_root.len(), 1);
        assert!(check.input_boundary.symlinks_leaving_root[0].starts_with("path:"));
        let shown = format!("{err:#}");
        for leak in ["escape", "secret", outside.to_str().unwrap()] {
            assert!(!shown.contains(leak), "{shown}");
        }
        assert_same_tree(&files_before, &tree(dir.path()));
    }
}

/// Malformed and unreadable inputs, all synthetic. A database SQLite cannot
/// read stops the audit with a final check and no report; a malformed
/// sidecar or property is read without changing anything; an unreadable
/// source is never reported as a confirmed absence.
#[test]
fn malformed_and_unreadable_inputs_fail_closed_and_change_nothing() {
    // 1. Not a database at all.
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    fs::write(
        &db,
        b"this is not an SQLite database, just synthetic bytes\n",
    )
    .unwrap();
    let files_before = tree(dir.path());
    let err = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap_err();
    let f = failure(&err);
    assert_eq!(f.stage, "snapshot", "{err:#}");
    assert!(
        f.diagnostic.starts_with("sqlite NotADatabase"),
        "{}",
        f.diagnostic
    );
    let check = f.final_check.as_ref().expect("final check ran");
    assert!(check.zero_write);
    assert_same_tree(&files_before, &tree(dir.path()));

    // 2. A database cut short part-way through.
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let bytes = fs::read(&db).unwrap();
    fs::write(&db, &bytes[..bytes.len() / 2]).unwrap();
    let files_before = tree(dir.path());
    match audit_scan(&db, &root, &config(), &AuditOptions::default()) {
        Err(err) => {
            let f = failure(&err);
            assert!(f.diagnostic.starts_with("sqlite "), "{}", f.diagnostic);
            assert!(f.final_check.as_ref().expect("final check ran").zero_write);
        }
        Ok(report) => assert!(report.zero_write),
    }
    assert_same_tree(&files_before, &tree(dir.path()));

    // 3. A malformed -wal next to a good database, and a property column that
    //    is not JSON. SQLite ignores a -wal whose header does not check out;
    //    the real one stays byte-identical.
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    add_doc_node(
        &db,
        "doc:bad-json",
        "docs/proposals/bad-json.md",
        "{not json",
    );
    let mut wal = db.as_os_str().to_owned();
    wal.push("-wal");
    fs::write(&wal, vec![0xA5u8; 4096]).unwrap();
    let before = fingerprint_db(&db).unwrap();
    let files_before = tree(dir.path());
    let report = audit_scan(&db, &root, &config(), &all()).unwrap();
    assert!(report.zero_write);
    assert_eq!(
        report.snapshot.wal_sha256.as_deref(),
        Some(before.wal.sha256.as_str())
    );
    assert_eq!(
        absence(&report, "doc:bad-json").source_class,
        "source_missing"
    );
    assert_eq!(fingerprint_db(&db).unwrap(), before);
    assert_same_tree(&files_before, &tree(dir.path()));

    // 4. Unreadable sources: a path through a regular file (unreadable for
    //    everyone) and, where the test is not running as root, a file with
    //    no read permission. Neither is a confirmed absence.
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    add_doc_node(
        &db,
        "doc:through-a-file",
        "crates/demo/Cargo.toml/inner.md",
        "{}",
    );
    #[cfg(unix)]
    let locked = {
        use std::os::unix::fs::PermissionsExt;
        let path = root.join("docs/proposals/locked.md");
        write(&root, "docs/proposals/locked.md", "# Locked\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
        add_doc_node(&db, "doc:locked", "docs/proposals/locked.md", "{}");
        // Root reads through any permission, so only check it otherwise.
        fs::File::open(&path).is_err()
    };
    let files_before = tree(dir.path());
    let report = audit_scan(&db, &root, &config(), &all()).unwrap();
    assert!(report.zero_write);
    assert_eq!(
        absence(&report, "doc:through-a-file").source_class,
        "source_unreadable"
    );
    #[cfg(unix)]
    if locked {
        assert_eq!(
            absence(&report, "doc:locked").source_class,
            "source_unreadable"
        );
    }
    assert!(report.counts.removed_source_unreadable + report.counts.flagged_missing > 0);
    assert_same_tree(&files_before, &tree(dir.path()));

    // 5. An unreadable database file stops the audit at the first
    //    fingerprint: nothing was read, and there is no baseline to check.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (root, db) = seeded(dir.path());
        fs::set_permissions(&db, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::File::open(&db).is_err() {
            let files_before = tree(dir.path());
            let err = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap_err();
            let f = failure(&err);
            assert_eq!(f.stage, "fingerprint");
            assert!(
                f.diagnostic.starts_with("io PermissionDenied"),
                "{}",
                f.diagnostic
            );
            assert!(f.final_check.is_none());
            assert!(f
                .final_check_error
                .as_deref()
                .unwrap()
                .contains("no baseline"));
            assert_same_tree(&files_before, &tree(dir.path()));
        }
        fs::set_permissions(&db, fs::Permissions::from_mode(0o644)).unwrap();
    }
}

/// Shared evidence: by default no record id, property name, path, agent or
/// error text appears in the report, only salted tokens that match within
/// the report and not across reports. The source commit is kept.
#[test]
fn shared_evidence_redacts_identifiers_paths_and_diagnostics() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    // A node column the scan would set back, so the report has an `@name`
    // change.
    rusqlite::Connection::open(&db)
        .unwrap()
        .execute(
            "UPDATE nodes SET name = 'renamed_in_graph' WHERE id LIKE '%kept%' AND kind = 'function'",
            [],
        )
        .unwrap();

    let report = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap();
    assert!(report.redaction.identifiers && report.redaction.values);
    let json = serde_json::to_string(&report).unwrap();
    for leak in [
        dir.path().to_str().unwrap(),
        "graph.db",
        "demo",
        "felix",
        "owner_note",
        "audit-demo",
        "lib.rs",
        "update_properties",
        "\"@",
        "doc_comment",
        "body_hash",
    ] {
        assert!(!json.contains(leak), "report contains {leak:?}");
    }
    assert_eq!(report.db_before.main.path, "<db>");
    assert_eq!(report.source.root, "<root>");
    assert_eq!(report.source.git_head.as_deref().map(str::len), Some(40));
    assert!(report.db_before.same_content(&fingerprint_db(&db).unwrap()));
    for c in &report.field_changes {
        assert!(
            c.record.starts_with("id:") || c.record.starts_with("snippet:id:"),
            "{}",
            c.record
        );
        if let Some(p) = &c.provenance.file_path {
            assert!(p.starts_with("path:"), "{p}");
        }
        if let Some(agent) = c
            .provenance
            .last_graph_edit
            .as_ref()
            .and_then(|e| e.agent.as_ref())
        {
            assert!(agent.starts_with("agent:"), "{agent}");
        }
    }
    for d in &report.dropped_values {
        assert!(d.field.starts_with("key:"), "{}", d.field);
    }
    let mut saw_edit = false;
    for c in &report.field_changes {
        assert!(c.field.starts_with("key:"), "{}", c.field);
        if let Some(edit) = &c.provenance.last_graph_edit {
            assert!(edit.action.starts_with("action:"), "{}", edit.action);
            saw_edit = true;
        }
    }
    assert!(saw_edit, "the fixture has a logged graph edit");
    let plain = audit_scan(&db, &root, &config(), &all()).unwrap();
    let plain_fields: Vec<&str> = plain
        .field_changes
        .iter()
        .map(|c| c.field.as_str())
        .collect();
    for schema_name in ["@name", "doc_comment"] {
        assert!(
            plain_fields.contains(&schema_name),
            "shown when asked: {schema_name} in {plain_fields:?}"
        );
    }

    // Tokens are consistent within a report...
    let shown = audit_scan(&db, &root, &config(), &all()).unwrap();
    assert_eq!(report.counts.field_changes, shown.counts.field_changes);
    let mut records: Vec<&str> = report
        .field_changes
        .iter()
        .map(|c| c.record.as_str())
        .collect();
    let mut shown_records: Vec<&str> = shown
        .field_changes
        .iter()
        .map(|c| c.record.as_str())
        .collect();
    records.dedup();
    shown_records.dedup();
    assert_eq!(records.len(), shown_records.len());
    // ...and not across reports.
    let again = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap();
    assert_ne!(
        report.field_changes[0].record, again.field_changes[0].record,
        "tokens must be salted per report"
    );
}

/// The library's Git calls are read-only whatever the caller's environment
/// says. Run through the binary, which no longer sets anything itself, with
/// a stale index, an inherited `GIT_DIR` pointing nowhere and an fsmonitor
/// hook injected through the environment: plain `git status` would rewrite
/// the index and run the hook; the audit does neither.
#[cfg(unix)]
#[test]
fn library_git_calls_ignore_a_hostile_environment_and_never_touch_the_index() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    // Same content, new modified time: the index's stat data is now stale.
    let cargo = root.join("crates/demo/Cargo.toml");
    let body = fs::read(&cargo).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    fs::write(&cargo, body).unwrap();

    let elsewhere = tempfile::tempdir().unwrap();
    let marker = elsewhere.path().join("fsmonitor-ran");
    let hook = elsewhere.path().join("hook.sh");
    fs::write(
        &hook,
        format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display()),
    )
    .unwrap();
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    let hostile = |cmd: &mut Command| {
        cmd.env_remove("GIT_OPTIONAL_LOCKS")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.fsmonitor")
            .env("GIT_CONFIG_VALUE_0", &hook);
    };

    // Precondition, on a copy: plain `git status` in this environment
    // rewrites the index and runs the hook.
    let copy = elsewhere.path().join("copy");
    assert!(Command::new("cp")
        .arg("-a")
        .arg(&root)
        .arg(&copy)
        .status()
        .unwrap()
        .success());
    let index_before = fs::read(copy.join(".git/index")).unwrap();
    let mut status = Command::new("git");
    status.arg("-C").arg(&copy).arg("status");
    hostile(&mut status);
    assert!(status.output().unwrap().status.success());
    assert_ne!(fs::read(copy.join(".git/index")).unwrap(), index_before);
    assert!(marker.exists(), "precondition: the injected hook runs");
    fs::remove_file(&marker).unwrap();

    let files_before = tree(dir.path());
    let out = elsewhere.path().join("report.json");
    let mut run = Command::new(env!("CARGO_BIN_EXE_scan-audit"));
    run.arg("--db")
        .arg(&db)
        .arg("--root")
        .arg(&root)
        .arg("--out")
        .arg(&out);
    hostile(&mut run);
    run.env("GIT_DIR", elsewhere.path().join("no-such-repo"));
    let result = run.output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );

    assert!(!marker.exists(), "the injected fsmonitor hook ran");
    assert_same_tree(&files_before, &tree(dir.path()));
    let report: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&out).unwrap()).unwrap();
    assert_eq!(report["zero_write"], true);
    // The inherited GIT_DIR was dropped, so Git read the real repository.
    assert_eq!(
        report["source"]["git_head"].as_str().map(str::len),
        Some(40)
    );
}

/// Every step after the baselines is covered by the final check: an input
/// changed during any of them, report building included, stops the audit
/// with the change on record. All synthetic: the "intruder" is this test.
#[test]
fn every_stage_after_the_baselines_is_inside_the_final_check() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let intruder = root.join("docs/intruder.md");
    for target in [
        "output",
        "config",
        "fingerprint",
        "confinement",
        "snapshot",
        "load",
        "scan",
        "read",
        "source",
        "report",
    ] {
        let err = audit_scan_with(
            &db,
            &root,
            &config(),
            &AuditOptions::default(),
            None,
            &|stage| {
                if stage == target {
                    fs::write(&intruder, "changed during the audit\n").unwrap();
                }
            },
        )
        .unwrap_err();
        let f = failure(&err);
        assert_eq!(f.stage, "final_check", "{target}: {err:#}");
        let check = f.final_check.as_ref().expect("final check ran");
        assert!(
            !check.zero_write && !check.input_boundary.unchanged,
            "{target}"
        );
        assert!(check.db_unchanged, "{target}");
        assert!(
            check.input_boundary.changed.iter().all(|p| p
                .split_once(' ')
                .is_some_and(|(_, path)| path.starts_with("path:"))),
            "{target}: {:?}",
            check.input_boundary.changed
        );
        fs::remove_file(&intruder).unwrap();
    }
}

/// Private staging directories this crate left beside a report path.
fn staging_left(dir: &Path) -> Vec<String> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".scan-audit-report-"))
        .collect()
}

/// The report is staged privately and linked into place without replacing
/// anything; nothing at the report path is ever removed, and the private
/// directory never outlives the call.
#[test]
fn report_writing_is_checked_and_never_left_behind_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let elsewhere = tempfile::tempdir().unwrap();
    let intruder = root.join("docs/intruder.md");
    let run = |out: &Path, on_stage: &dyn Fn(&'static str)| {
        audit_scan_with(
            &db,
            &root,
            &config(),
            &AuditOptions::default(),
            Some(out),
            on_stage,
        )
    };

    // Success: a 0600 file at the path and no staging directory left.
    let out = elsewhere.path().join("ok.json");
    run(&out, &|_| {}).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&fs::read_to_string(&out).unwrap()).is_ok());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let meta = fs::metadata(&out).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600);
        assert_eq!(meta.nlink(), 1, "the staging link was removed");
    }
    assert!(staging_left(elsewhere.path()).is_empty());

    // An input changes while the report is staged: nothing is published.
    let out = elsewhere.path().join("changed.json");
    let err = run(&out, &|stage| {
        if stage == "write" {
            fs::write(&intruder, "changed during the write\n").unwrap();
        }
    })
    .unwrap_err();
    let f = failure(&err);
    assert_eq!(f.stage, "write", "{err:#}");
    assert!(!f.final_check.as_ref().expect("final check ran").zero_write);
    assert!(!f.report_published && f.cleanup_error.is_none(), "{err:#}");
    assert!(fs::symlink_metadata(&out).is_err(), "nothing was published");
    assert!(staging_left(elsewhere.path()).is_empty());
    fs::remove_file(&intruder).unwrap();

    // The old failure: an input changes and someone else's file appears at
    // the path while the report is staged. Their file is left alone.
    let out = elsewhere.path().join("theirs.json");
    let err = run(&out, &|stage| {
        if stage == "write" {
            fs::write(&intruder, "changed during the write\n").unwrap();
            fs::write(&out, "someone else's file\n").unwrap();
        }
    })
    .unwrap_err();
    assert_eq!(failure(&err).stage, "write", "{err:#}");
    assert_eq!(fs::read_to_string(&out).unwrap(), "someone else's file\n");
    assert!(staging_left(elsewhere.path()).is_empty());
    fs::remove_file(&intruder).unwrap();

    // Competing destinations appear between the check and the publish: a
    // file, a dangling symlink and a directory. Each is left as it was.
    let files_before = tree(dir.path());
    let file = elsewhere.path().join("file.json");
    let err = run(&file, &|stage| {
        if stage == "publish" {
            fs::write(&file, "someone else's file\n").unwrap();
        }
    })
    .unwrap_err();
    let f = failure(&err);
    assert_eq!(f.stage, "publish", "{err:#}");
    assert!(f.final_check.as_ref().expect("final check ran").zero_write);
    assert!(!f.report_published && f.cleanup_error.is_none(), "{err:#}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "someone else's file\n");
    #[cfg(unix)]
    {
        let link = elsewhere.path().join("link.json");
        let err = run(&link, &|stage| {
            if stage == "publish" {
                std::os::unix::fs::symlink("/nonexistent/target", &link).unwrap();
            }
        })
        .unwrap_err();
        assert_eq!(failure(&err).stage, "publish", "{err:#}");
        assert_eq!(
            fs::read_link(&link).unwrap(),
            PathBuf::from("/nonexistent/target")
        );
    }
    let sub = elsewhere.path().join("dir.json");
    let err = run(&sub, &|stage| {
        if stage == "publish" {
            fs::create_dir(&sub).unwrap();
        }
    })
    .unwrap_err();
    assert_eq!(failure(&err).stage, "publish", "{err:#}");
    assert!(fs::read_dir(&sub).unwrap().next().is_none());
    assert!(staging_left(elsewhere.path()).is_empty());
    assert_same_tree(&files_before, &tree(dir.path()));

    // A file already at the path before the audit: refused, never touched.
    let out = elsewhere.path().join("taken.json");
    fs::write(&out, "someone else's file\n").unwrap();
    let err = run(&out, &|_| {}).unwrap_err();
    assert_eq!(failure(&err).stage, "output", "{err:#}");
    assert_eq!(fs::read_to_string(&out).unwrap(), "someone else's file\n");

    // An input changes after the report is published: the audit fails, says
    // the file was published, and leaves it.
    let out = elsewhere.path().join("late.json");
    let err = run(&out, &|stage| {
        if stage == "cleanup" {
            fs::write(&intruder, "changed after publishing\n").unwrap();
        }
    })
    .unwrap_err();
    let f = failure(&err);
    assert_eq!(f.stage, "publish", "{err:#}");
    assert!(f.report_published, "{err:#}");
    assert!(!f.final_check.as_ref().expect("final check ran").zero_write);
    assert!(format!("{err}").contains("do not use it"), "{err}");
    assert!(out.exists(), "a published report is never removed");
    assert!(staging_left(elsewhere.path()).is_empty());
    fs::remove_file(&intruder).unwrap();
}

/// A failure to remove the private staging directory is returned, with the
/// final check, never swallowed.
#[test]
fn cleanup_failure_is_reported_never_suppressed() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let elsewhere = tempfile::tempdir().unwrap();
    let out = elsewhere.path().join("report.json");
    let parent = elsewhere.path().to_path_buf();
    let files_before = tree(dir.path());
    let err = audit_scan_with(
        &db,
        &root,
        &config(),
        &AuditOptions::default(),
        Some(&out),
        &|stage| {
            if stage == "cleanup" {
                // Something else lands in the private directory, so it
                // cannot be removed.
                let staging = staging_left(&parent);
                assert_eq!(staging.len(), 1);
                fs::write(parent.join(&staging[0]).join("stray"), "x").unwrap();
            }
        },
    )
    .unwrap_err();
    let f = failure(&err);
    assert_eq!(f.stage, "cleanup", "{err:#}");
    assert!(f.report_published, "{err:#}");
    assert!(f.cleanup_error.is_some(), "{err:#}");
    assert!(f.final_check.as_ref().expect("final check ran").zero_write);
    let text = format!("{err}");
    assert!(text.contains("could not be removed"), "{text}");
    assert!(!text.contains(elsewhere.path().to_str().unwrap()), "{text}");
    assert!(out.exists(), "a published report is never removed");
    assert_eq!(staging_left(elsewhere.path()).len(), 1, "left, and said so");
    assert_same_tree(&files_before, &tree(dir.path()));
}

/// `tracing` events on the audit's thread go nowhere but the withheld count:
/// a caller's own subscriber never sees them, and sees its own events again
/// once the audit returns.
#[test]
fn tracing_events_during_the_audit_never_reach_the_callers_subscriber() {
    use std::sync::{Arc, Mutex};

    struct Capture(Arc<Mutex<Vec<String>>>);
    struct Fields<'a>(&'a mut String);
    impl tracing::field::Visit for Fields<'_> {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            self.0.push_str(&format!("{}={:?} ", field.name(), value));
        }
    }
    impl tracing::Subscriber for Capture {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, event: &tracing::Event<'_>) {
            let mut line = String::new();
            event.record(&mut Fields(&mut line));
            self.0.lock().unwrap().push(line);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _caller = tracing::subscriber::set_default(Capture(seen.clone()));
    let secret = root.join("crates/demo/src/lib.rs");
    let report = audit_scan_with(
        &db,
        &root,
        &config(),
        &AuditOptions::default(),
        None,
        &|stage| {
            if stage == "scan" {
                tracing::warn!(path = %secret.display(), "tracing-secret-marker");
                tracing::error!("tracing-secret-marker again");
            }
        },
    )
    .unwrap();
    assert!(report.zero_write);
    assert!(
        report.scanner_warnings_withheld >= 2,
        "{}",
        report.scanner_warnings_withheld
    );
    assert!(
        seen.lock().unwrap().is_empty(),
        "{:?}",
        seen.lock().unwrap()
    );
    tracing::warn!("control-after-audit");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(seen[0].contains("control-after-audit"));
}

/// The private directory's parent is checked before anything is created: with
/// `TMPDIR` inside the scan root the audit stops at `snapshot` and the tree,
/// directory modified times included, is unchanged.
#[test]
fn scratch_location_is_refused_before_anything_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    let inside = root.join("tmp-inside");
    fs::create_dir_all(&inside).unwrap();
    let files_before = tree(dir.path());
    let run = Command::new(env!("CARGO_BIN_EXE_scan-audit"))
        .arg("--db")
        .arg(&db)
        .arg("--root")
        .arg(&root)
        .env("TMPDIR", &inside)
        .output()
        .unwrap();
    assert!(!run.status.success());
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(stderr.contains("stopped at snapshot"), "{stderr}");
    assert!(stderr.contains("set TMPDIR elsewhere"), "{stderr}");
    assert!(
        stderr.contains("source tree and Git unchanged: true"),
        "{stderr}"
    );
    assert!(!stderr.contains(dir.path().to_str().unwrap()), "{stderr}");
    assert!(fs::read_dir(&inside).unwrap().next().is_none());
    assert_same_tree(&files_before, &tree(dir.path()));
}

/// Scanner warnings name files. During the audit they are counted, not
/// printed, so stderr carries nothing the report would redact.
#[test]
fn scanner_warnings_stay_off_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let (root, db) = seeded(dir.path());
    write(&root, "crates/demo/src/broken_unparsable.rs", "fn (\n");
    let files_before = tree(dir.path());

    let report = audit_scan(&db, &root, &config(), &AuditOptions::default()).unwrap();
    assert!(report.scanner_warnings_withheld >= 1);

    let run = Command::new(env!("CARGO_BIN_EXE_scan-audit"))
        .arg("--db")
        .arg(&db)
        .arg("--root")
        .arg(&root)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(!stderr.contains("broken_unparsable"), "{stderr}");
    assert!(!stderr.contains(dir.path().to_str().unwrap()), "{stderr}");
    assert!(!stderr.contains("Warning"), "{stderr}");
    assert!(stderr.contains("scanner_warnings_withheld="), "{stderr}");
    assert!(!String::from_utf8_lossy(&run.stdout).contains("broken_unparsable"));
    assert_same_tree(&files_before, &tree(dir.path()));
}

const PANIC_CHILD: &str = "SCAN_AUDIT_PANIC_CHILD_DIR";

/// Run in a child process by `panics_stay_off_stderr_and_still_run_the_final_check`.
#[test]
fn panic_child() {
    let Some(dir) = std::env::var_os(PANIC_CHILD) else {
        return;
    };
    let dir = PathBuf::from(dir);
    let (root, db) = seeded(&dir);
    let secret = format!("{}/panic-secret-marker", dir.display());
    let files_before = tree(&dir);
    let err = audit_scan_with(
        &db,
        &root,
        &config(),
        &AuditOptions::default(),
        None,
        &|stage| {
            if stage == "scan" {
                panic!("synthetic panic naming {secret}");
            }
        },
    )
    .unwrap_err();
    let f = failure(&err);
    assert_eq!(f.stage, "scan");
    assert!(f.diagnostic.starts_with("panicked ["), "{}", f.diagnostic);
    assert!(!format!("{err:#}").contains("panic-secret-marker"));
    assert!(f.final_check.as_ref().expect("final check ran").zero_write);
    assert_same_tree(&files_before, &tree(&dir));
    // Control: a panic outside the audit still reaches stderr, so its
    // absence above is the audit's doing.
    let _ = std::panic::catch_unwind(|| panic!("control-panic-marker"));
    println!("panic child done");
}

/// A panic inside the audit returns a redacted failure with the final check,
/// and prints nothing to stderr. Checked in a child process so stderr can be
/// read.
#[test]
fn panics_stay_off_stderr_and_still_run_the_final_check() {
    let dir = tempfile::tempdir().unwrap();
    let run = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "panic_child", "--nocapture", "--test-threads=1"])
        .env(PANIC_CHILD, dir.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("panic child done"), "{stdout}");
    assert!(stderr.contains("control-panic-marker"), "{stderr}");
    assert!(!stderr.contains("panic-secret-marker"), "{stderr}");
    assert!(!stdout.contains("panic-secret-marker"), "{stdout}");
}
