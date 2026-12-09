//! Write-free scanner audit.
//!
//! Runs the real scanner against a private in-memory snapshot of a graph
//! database and reports what that scan would change, with provenance for
//! every change. It exists so a scan's effect on the ledger can be reviewed
//! before any scan is allowed to write again.
//!
//! ## Input boundary
//!
//! The inputs are the database file and its sidecars (`-wal`, `-shm`,
//! `-journal`), the source tree under the scan root, and the repository's Git
//! metadata. The audit keeps them read-only like this:
//!
//! 1. **One isolated snapshot.** SQLite never opens the database in place.
//!    The main file and any `-wal` are copied byte for byte (plain read-only
//!    file reads) into a private temporary directory, and the copy is
//!    accepted only if the database, `-wal`, `-shm` and `-journal` are
//!    identical before and after the copy and the copied bytes hash to the
//!    same values. Otherwise the copy is retried, and after three attempts
//!    the audit stops with no report. SQLite then opens the private copy,
//!    which is loaded once into `:memory:` and deleted. The baseline and the
//!    copy the scanner works on are both made from that one snapshot, so they
//!    cannot drift apart. No lock, `-shm` or `-wal` is ever created next to
//!    the real database.
//! 2. **Read-only Git.** The audit's own Git calls pass `--no-optional-locks`
//!    and turn off fsmonitor, so `git status` cannot refresh the index. The
//!    `scan-audit` binary also sets `GIT_OPTIONAL_LOCKS=0` for the scanner's
//!    Git calls.
//! 3. **Source-root confinement.** A stored `file_path` is only read when it
//!    resolves inside the scan root, after following symlinks. Paths with
//!    `..`, absolute paths elsewhere and symlinks that leave the root are
//!    classed `outside_root` and not read. Symlinks in the root that point
//!    outside it are listed in the report.
//! 4. **Evidence.** The database and sidecars are fingerprinted (size and
//!    sha256), and the source tree plus every Git directory is listed (path,
//!    kind, size, modified time, and sha256 for files up to 4 MiB outside
//!    `objects/`), before and after. `zero_write` is true only if both match.
//!
//! The report is written by the caller. The `scan-audit` binary only writes
//! it to stdout or to a new file outside every input. Stored values are
//! redacted by default: each value is reported as its JSON kind, length and
//! a short hash. `show_values` adds a 120-character preview.
//!
//! Nothing here is wired into the graph server, MCP or REST: normal graph
//! reads and writes are untouched.
//!
//! ## Report
//!
//! Changes are grouped by the four preservation questions raised in review
//! of PR 718:
//!
//! - `field_changes`: stored values a scan would replace, including snippet
//!   fields, node columns and edge properties.
//! - `dropped_values`: values a scan would remove from a record that survives
//!   (a property key, an embedding, an edge property).
//! - `removed_records`: nodes, edges and snippets a scan would delete, each
//!   classed by what the audit found at its source (gone, unreadable, still
//!   present, outside the root, or not file-backed), so a read failure or a
//!   parse miss is never reported as a confirmed absence. `flagged_missing`
//!   does the same for records a scan would keep but newly mark
//!   `source_missing`.
//! - `older_source_overwrites`: any of the above where the latest logged
//!   non-scan graph edit is newer than the source file's modified time. These
//!   are observations to review, not authority: see [`EVIDENCE_NOTE`].

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{backup::Backup, Connection};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{full_scan, ScanConfig};
use crate::engine::GraphEngine;

/// What the time and attribution fields in a report can and cannot show.
pub const EVIDENCE_NOTE: &str = "source_modified is the source file's modified time and \
last_graph_edit is the latest logged non-scan mutation on the record. Both are observations, \
not authority: a checkout or copy resets modified times, and edits made without a mutation \
record are not seen. graph_edit_newer_than_source and older_source_overwrites mark records to \
review, not proof that a scan would overwrite newer work.";

/// Attempts at a consistent snapshot before the audit gives up.
pub const SNAPSHOT_ATTEMPTS: u32 = 3;

/// Files larger than this are listed in the input manifest by size and
/// modified time only.
const MANIFEST_HASH_LIMIT: u64 = 4 << 20;

/// How much detail the report carries. Counts are always complete.
#[derive(Debug, Clone)]
pub struct AuditOptions {
    /// Maximum entries kept in each list of the report. `None` keeps all.
    pub max_items: Option<usize>,
    /// Include a 120-character preview of each stored value. Off by default:
    /// values are reported as kind, length and hash only.
    pub show_values: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            max_items: Some(200),
            show_values: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileFingerprint {
    pub path: String,
    pub exists: bool,
    pub bytes: u64,
    pub sha256: String,
}

/// The database file and every SQLite sidecar next to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DbFingerprint {
    pub main: FileFingerprint,
    pub wal: FileFingerprint,
    pub shm: FileFingerprint,
    pub journal: FileFingerprint,
}

/// The one snapshot the audit read.
#[derive(Debug, Clone, Serialize)]
pub struct SnapshotInfo {
    /// Copy attempts needed to get a consistent snapshot.
    pub attempts: u32,
    pub main_sha256: String,
    /// Hash of the `-wal` copied with the main file, when there was one.
    pub wal_sha256: Option<String>,
}

/// Evidence that the source tree and Git metadata were not changed.
#[derive(Debug, Clone, Serialize)]
pub struct InputBoundary {
    /// True when every listed path is identical before and after.
    pub unchanged: bool,
    pub entries_checked: usize,
    pub digest_before: String,
    pub digest_after: String,
    /// Paths added, removed or changed during the audit (at most 50).
    pub changed: Vec<String>,
    /// Git directories outside the root that were listed too (a linked
    /// worktree's shared `.git`).
    pub git_dirs: Vec<String>,
    /// Symlinks under the root whose target is outside it.
    pub symlinks_leaving_root: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourceInfo {
    pub root: String,
    pub git_head: Option<String>,
    pub git_dirty: Option<bool>,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphEdit {
    pub timestamp: String,
    pub action: String,
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Provenance {
    /// The file the record says it came from, as stored.
    pub file_path: Option<String>,
    /// `present`, `missing`, `unreadable`, `outside_root` or
    /// `not_file_backed`.
    pub source_state: String,
    /// Modified time of the source file, when it could be read. An
    /// observation, not authority: see [`EVIDENCE_NOTE`].
    pub source_modified: Option<String>,
    /// `updated_at` of the record's node in the snapshot.
    pub graph_updated_at: Option<String>,
    /// The latest logged mutation on the record's node that was not a scan.
    pub last_graph_edit: Option<GraphEdit>,
    /// True when that edit is newer than the source file's modified time.
    pub graph_edit_newer_than_source: bool,
}

/// A stored value, redacted unless the audit was asked to show values.
#[derive(Debug, Clone, Serialize)]
pub struct ValuePreview {
    /// JSON kind: `string`, `number`, `bool`, `null`, `array` or `object`.
    pub kind: &'static str,
    /// Length in characters of the value as text.
    pub chars: usize,
    pub sha256_16: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FieldChange {
    pub record: String,
    pub field: String,
    pub before: ValuePreview,
    pub after: ValuePreview,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Serialize)]
pub struct DroppedValue {
    pub record: String,
    pub field: String,
    pub before: ValuePreview,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemovedRecord {
    pub record: String,
    /// Node kind, or `edge` / `snippet`.
    pub kind: String,
    /// `source_missing`, `source_unreadable`, `source_present`,
    /// `source_outside_root` or `not_file_backed`. Only `source_missing` is a
    /// confirmed absence.
    pub source_class: String,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct AuditCounts {
    pub nodes_before: usize,
    pub nodes_after: usize,
    pub nodes_created: usize,
    pub nodes_removed: usize,
    pub nodes_recreated: usize,
    pub edges_created: usize,
    pub edges_removed: usize,
    pub snippets_created: usize,
    pub snippets_removed: usize,
    pub field_changes: usize,
    pub snippet_field_changes: usize,
    pub dropped_values: usize,
    pub removed_source_missing: usize,
    pub removed_source_unreadable: usize,
    pub removed_source_present: usize,
    pub removed_source_outside_root: usize,
    pub removed_not_file_backed: usize,
    pub flagged_missing: usize,
    pub values_added: usize,
    pub older_source_overwrites: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanAuditReport {
    /// True only if the database and every sidecar are byte-identical before
    /// and after the audit, and the source tree and Git metadata are
    /// unchanged.
    pub zero_write: bool,
    /// The database and its sidecars are byte-identical before and after.
    pub db_unchanged: bool,
    pub db_before: DbFingerprint,
    pub db_after: DbFingerprint,
    pub snapshot: SnapshotInfo,
    pub input_boundary: InputBoundary,
    pub source: SourceInfo,
    /// True when stored values are reported as kind, length and hash only.
    pub values_redacted: bool,
    pub evidence_note: &'static str,
    /// Set when the scanner failed part-way on the copy. The changes listed
    /// are what it had done to the copy by then.
    pub scan_error: Option<String>,
    pub counts: AuditCounts,
    pub field_changes: Vec<FieldChange>,
    pub dropped_values: Vec<DroppedValue>,
    pub removed_records: Vec<RemovedRecord>,
    /// Records a scan would keep but newly mark `source_missing`, classed the
    /// same way as `removed_records`.
    pub flagged_missing: Vec<RemovedRecord>,
    /// `record field` for every change, drop or removal where the latest
    /// logged graph edit is newer than the source's modified time.
    pub older_source_overwrites: Vec<String>,
    /// Nodes deleted and re-inserted, which resets `created_at`.
    pub recreated_nodes: Vec<String>,
    pub created_nodes: Vec<String>,
    pub created_edges: Vec<String>,
    /// True when any list was cut to `max_items`.
    pub truncated: bool,
}

/// Run the scanner against an in-memory snapshot of `db_path` and report what
/// it would change. Never writes to the database, its sidecars, the source
/// tree or Git metadata, and writes no file of its own outside a private
/// temporary directory that is removed before it returns.
pub fn audit_scan(
    db_path: &Path,
    root: &Path,
    config: &ScanConfig,
    options: &AuditOptions,
) -> Result<ScanAuditReport> {
    let db_before = fingerprint_db(db_path)?;
    if !db_before.main.exists {
        anyhow::bail!("graph database not found: {}", db_path.display());
    }
    let boundary_before = input_manifest(root)?;
    let keep_apart = input_dirs(db_path, root)?;

    let (snapshot, snapshot_info) = snapshot_database_with(db_path, &keep_apart, &mut |_| {})?;
    let (baseline, scan_error, after) = {
        // Baseline and working copy both come from the one snapshot. Both get
        // the same schema pass, so a migration the engine would run shows up
        // on neither side of the diff.
        let baseline = GraphEngine::from_connection(copy_to_memory(&snapshot)?)?;
        let mut work = GraphEngine::from_connection(copy_to_memory(&snapshot)?)?;
        drop(snapshot);
        let scan_error = full_scan(root, config, &mut work)
            .err()
            .map(|e| format!("{e:#}"));
        let before = Snapshot::read(baseline.connection())?;
        let after = Snapshot::read(work.connection())?;
        (before, scan_error, after)
    };

    let source = source_info(root);
    let boundary_after = input_manifest(root)?;
    let db_after = fingerprint_db(db_path)?;
    let db_unchanged = db_before == db_after;
    let input_boundary = boundary_before.compare(&boundary_after);
    let zero_write = db_unchanged && input_boundary.unchanged;

    let mut builder = ReportBuilder::new(root, config, &baseline, options.show_values);
    builder.diff(&baseline, &after);
    Ok(builder.finish(
        ReportHead {
            zero_write,
            db_unchanged,
            db_before,
            db_after,
            snapshot: snapshot_info,
            input_boundary,
            source,
            scan_error,
        },
        options,
    ))
}

// ── Snapshot ──

/// Make one consistent, isolated in-memory snapshot of the database.
///
/// The live files are only ever opened with plain read-only file reads. The
/// main file and any `-wal` are copied into a new private temporary directory
/// (which must not be inside any of `keep_apart`), and the copy is accepted
/// only if every fingerprint is the same before and after the copy and the
/// copied bytes hash to the same values. A hot `-journal` (a write in
/// progress) also fails the attempt. SQLite then opens the private copy,
/// recovering any committed `-wal` frames there, and loads it into
/// `:memory:`. The temporary directory is removed before this returns.
///
/// `between` runs after each copy and before the second fingerprint; it is
/// for tests that change the database mid-copy.
#[doc(hidden)]
pub fn snapshot_database_with(
    db_path: &Path,
    keep_apart: &[PathBuf],
    between: &mut dyn FnMut(u32),
) -> Result<(Connection, SnapshotInfo)> {
    for attempt in 1..=SNAPSHOT_ATTEMPTS {
        let before = fingerprint_db(db_path)?;
        if !before.main.exists {
            anyhow::bail!("graph database not found: {}", db_path.display());
        }
        if before.journal.exists {
            between(attempt);
            continue;
        }
        let dir = tempfile::Builder::new()
            .prefix("scan-audit-")
            .tempdir()
            .context("create private snapshot directory")?;
        let dir_real = dir.path().canonicalize()?;
        if let Some(input) = keep_apart.iter().find(|p| dir_real.starts_with(p)) {
            anyhow::bail!(
                "the temporary directory {} is inside input {}; set TMPDIR elsewhere",
                dir_real.display(),
                input.display()
            );
        }
        let copy = dir.path().join("snapshot.db");
        let main_sha = copy_hashing(db_path, &copy)?;
        let wal_sha = if before.wal.exists {
            Some(copy_hashing(
                &sidecar(db_path, "-wal"),
                &sidecar(&copy, "-wal"),
            )?)
        } else {
            None
        };
        between(attempt);
        let after = fingerprint_db(db_path)?;
        let consistent = before == after
            && main_sha == before.main.sha256
            && wal_sha.as_deref() == before.wal.exists.then_some(before.wal.sha256.as_str());
        if !consistent {
            continue;
        }
        let private = Connection::open(&copy)
            .with_context(|| format!("open private snapshot {}", copy.display()))?;
        let memory = copy_to_memory(&private)?;
        drop(private);
        dir.close().context("remove private snapshot directory")?;
        return Ok((
            memory,
            SnapshotInfo {
                attempts: attempt,
                main_sha256: main_sha,
                wal_sha256: wal_sha,
            },
        ));
    }
    anyhow::bail!(
        "the database changed while it was being copied ({SNAPSHOT_ATTEMPTS} attempts); \
         no consistent snapshot, so no report"
    )
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Copy `src` to a new file `dst`, returning the sha256 of the bytes copied.
fn copy_hashing(src: &Path, dst: &Path) -> Result<String> {
    let mut input = fs::File::open(src).with_context(|| format!("read {}", src.display()))?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dst)
        .with_context(|| format!("create {}", dst.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        output.write_all(&buf[..n])?;
    }
    output.flush()?;
    Ok(hex::encode(hasher.finalize()))
}

fn copy_to_memory(src: &Connection) -> Result<Connection> {
    let mut dst = Connection::open_in_memory()?;
    {
        let backup = Backup::new(src, &mut dst)?;
        backup.run_to_completion(256, std::time::Duration::from_millis(0), None)?;
    }
    dst.execute_batch("PRAGMA foreign_keys = ON;")?;
    Ok(dst)
}

/// Size and sha256 of the database file and each SQLite sidecar.
pub fn fingerprint_db(db_path: &Path) -> Result<DbFingerprint> {
    Ok(DbFingerprint {
        main: fingerprint_file(db_path)?,
        wal: fingerprint_file(&sidecar(db_path, "-wal"))?,
        shm: fingerprint_file(&sidecar(db_path, "-shm"))?,
        journal: fingerprint_file(&sidecar(db_path, "-journal"))?,
    })
}

fn fingerprint_file(path: &Path) -> Result<FileFingerprint> {
    let display = path.display().to_string();
    let mut file = match fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(FileFingerprint {
                path: display,
                exists: false,
                bytes: 0,
                sha256: String::new(),
            })
        }
        Err(e) => return Err(e).with_context(|| format!("read {display}")),
    };
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    let mut bytes = 0u64;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        hasher.update(&buf[..n]);
    }
    Ok(FileFingerprint {
        path: display,
        exists: true,
        bytes,
        sha256: hex::encode(hasher.finalize()),
    })
}

// ── Input boundary ──

/// Run a read-only Git query in `root`.
fn git_query(root: &Path, args: &[&str]) -> Option<String> {
    Command::new("git")
        .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "-C"])
        .arg(root)
        .args(args)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The repository's Git directories (its own and the shared one of a linked
/// worktree), canonicalized.
pub fn git_dirs(root: &Path) -> Vec<PathBuf> {
    let Some(out) = git_query(
        root,
        &["rev-parse", "--absolute-git-dir", "--git-common-dir"],
    ) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    for line in out.lines().filter(|l| !l.is_empty()) {
        let p = Path::new(line);
        let p = if p.is_absolute() {
            p.to_path_buf()
        } else {
            root.join(p)
        };
        if let Ok(c) = p.canonicalize() {
            if !dirs.contains(&c) {
                dirs.push(c);
            }
        }
    }
    dirs
}

/// Every directory the audit reads from: the scan root, the database's
/// directory and the Git directories. A report or snapshot must not be
/// written inside any of them.
pub fn input_dirs(db_path: &Path, root: &Path) -> Result<Vec<PathBuf>> {
    let mut dirs = vec![root
        .canonicalize()
        .with_context(|| format!("scan root {}", root.display()))?];
    let db_dir = match db_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    dirs.push(
        db_dir
            .canonicalize()
            .with_context(|| format!("database directory {}", db_dir.display()))?,
    );
    dirs.extend(git_dirs(root));
    Ok(dirs)
}

/// Refuse a report path that already exists or sits inside any input.
pub fn check_output_path(out: &Path, db_path: &Path, root: &Path) -> Result<()> {
    if fs::symlink_metadata(out).is_ok() {
        anyhow::bail!(
            "{} already exists; the report is only written to a new file",
            out.display()
        );
    }
    let parent = match out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let parent = parent
        .canonicalize()
        .with_context(|| format!("report directory {}", parent.display()))?;
    for input in input_dirs(db_path, root)? {
        if parent.starts_with(&input) {
            anyhow::bail!(
                "the report must be written outside every input: {} is inside {}",
                out.display(),
                input.display()
            );
        }
    }
    Ok(())
}

/// Write the report to a new file (never overwriting), readable only by the
/// owner where the platform supports it.
pub fn write_new_report(out: &Path, contents: &str) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(out)
        .with_context(|| format!("create {}", out.display()))?;
    file.write_all(contents.as_bytes())?;
    Ok(())
}

/// A listing of the source tree and Git metadata, for before/after
/// comparison. Directories named `target` or `node_modules` are skipped.
#[derive(Debug, Clone)]
pub struct InputManifest {
    entries: BTreeMap<String, String>,
    git_dirs: Vec<PathBuf>,
    symlinks_leaving_root: Vec<String>,
}

impl InputManifest {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Symlinks under the root whose target is outside it.
    pub fn symlinks_leaving_root(&self) -> &[String] {
        &self.symlinks_leaving_root
    }

    pub fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        for (k, v) in &self.entries {
            hasher.update(k.as_bytes());
            hasher.update([0]);
            hasher.update(v.as_bytes());
            hasher.update([b'\n']);
        }
        hex::encode(hasher.finalize())
    }

    /// Paths added, removed or changed between `self` and `after`.
    pub fn changed(&self, after: &InputManifest) -> Vec<String> {
        let mut out = Vec::new();
        for (k, v) in &self.entries {
            match after.entries.get(k) {
                None => out.push(format!("removed {k}")),
                Some(w) if w != v => out.push(format!("changed {k}")),
                _ => {}
            }
        }
        for k in after.entries.keys() {
            if !self.entries.contains_key(k) {
                out.push(format!("added {k}"));
            }
        }
        out
    }

    fn compare(&self, after: &InputManifest) -> InputBoundary {
        let mut changed = self.changed(after);
        let unchanged = changed.is_empty();
        changed.truncate(50);
        InputBoundary {
            unchanged,
            entries_checked: self.entries.len(),
            digest_before: self.digest(),
            digest_after: after.digest(),
            changed,
            git_dirs: self
                .git_dirs
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
            symlinks_leaving_root: self.symlinks_leaving_root.clone(),
        }
    }
}

/// List the source tree under `root` and every Git directory outside it.
pub fn input_manifest(root: &Path) -> Result<InputManifest> {
    let root_real = root
        .canonicalize()
        .with_context(|| format!("scan root {}", root.display()))?;
    let mut manifest = InputManifest {
        entries: BTreeMap::new(),
        git_dirs: Vec::new(),
        symlinks_leaving_root: Vec::new(),
    };
    list_tree(&root_real, &root_real, "root", &mut manifest);
    for dir in git_dirs(root) {
        if dir.starts_with(&root_real) {
            continue;
        }
        let label = format!("git:{}", dir.display());
        list_tree(&dir, &root_real, &label, &mut manifest);
        manifest.git_dirs.push(dir);
    }
    Ok(manifest)
}

fn list_tree(dir: &Path, root_real: &Path, label: &str, manifest: &mut InputManifest) {
    let walker = walkdir::WalkDir::new(dir)
        .follow_links(false)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            !(e.file_type().is_dir()
                && e.depth() > 0
                && matches!(e.file_name().to_str(), Some("target" | "node_modules")))
        });
    for entry in walker {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                let key = e
                    .path()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                manifest
                    .entries
                    .insert(format!("{label}:{key}"), "unlistable".to_string());
                continue;
            }
        };
        let rel = entry.path().strip_prefix(dir).unwrap_or(entry.path());
        let key = format!("{label}:{}", rel.display());
        let meta = match fs::symlink_metadata(entry.path()) {
            Ok(m) => m,
            Err(_) => {
                manifest.entries.insert(key, "unreadable".to_string());
                continue;
            }
        };
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let value = if meta.file_type().is_symlink() {
            let target = fs::read_link(entry.path()).unwrap_or_default();
            let resolved = entry
                .path()
                .parent()
                .map(|p| p.join(&target))
                .unwrap_or_else(|| target.clone());
            let inside = resolved
                .canonicalize()
                .map(|c| c.starts_with(root_real))
                .unwrap_or_else(|_| lexically_inside(&resolved, root_real));
            if label == "root" && !inside {
                manifest
                    .symlinks_leaving_root
                    .push(rel.display().to_string());
            }
            format!("symlink {} {modified}", target.display())
        } else if meta.is_dir() {
            format!("dir {modified}")
        } else {
            let skip_hash = label != "root"
                && rel.components().next() == Some(Component::Normal("objects".as_ref()));
            let in_git = label == "root"
                && rel.components().next() == Some(Component::Normal(".git".as_ref()));
            let objects =
                in_git && rel.components().nth(1) == Some(Component::Normal("objects".as_ref()));
            let hash = if skip_hash || objects || meta.len() > MANIFEST_HASH_LIMIT {
                String::new()
            } else {
                fingerprint_file(entry.path())
                    .map(|f| f.sha256)
                    .unwrap_or_else(|_| "unreadable".to_string())
            };
            format!("file {} {modified} {hash}", meta.len())
        };
        manifest.entries.insert(key, value);
    }
}

/// True when `path` stays inside `root` without resolving symlinks.
fn lexically_inside(path: &Path, root: &Path) -> bool {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out.starts_with(root)
}

fn source_info(root: &Path) -> SourceInfo {
    SourceInfo {
        root: root.display().to_string(),
        git_head: git_query(root, &["rev-parse", "HEAD"]),
        git_dirty: git_query(root, &["status", "--porcelain"]).map(|s| !s.is_empty()),
    }
}

// ── Snapshots ──

#[derive(Debug, Clone)]
struct NodeRow {
    kind: String,
    name: String,
    properties: Value,
    file_path: Option<String>,
    worktree: String,
    created_at: String,
    updated_at: String,
    has_embedding: bool,
}

#[derive(Debug, Clone)]
struct EdgeRow {
    properties: Value,
    worktree: String,
}

#[derive(Debug, Clone)]
struct SnippetRow {
    node_id: String,
    file_path: String,
    fields: BTreeMap<&'static str, String>,
}

type EdgeKey = (String, String, String);

struct Snapshot {
    nodes: HashMap<String, NodeRow>,
    edges: HashMap<EdgeKey, EdgeRow>,
    snippets: HashMap<String, SnippetRow>,
    /// Latest non-scan mutation per target node.
    graph_edits: HashMap<String, GraphEdit>,
}

const SNIPPET_FIELDS: [&str; 9] = [
    "node_id",
    "kind",
    "signature",
    "doc_comment",
    "body",
    "body_hash",
    "file_path",
    "line_start",
    "line_end",
];

impl Snapshot {
    fn read(conn: &Connection) -> Result<Self> {
        let mut nodes = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT id, kind, name, properties, file_path, worktree, created_at, updated_at,
                    embedding IS NOT NULL
             FROM nodes",
        )?;
        let rows = stmt.query_map([], |r| {
            let props: String = r.get(3)?;
            Ok((
                r.get::<_, String>(0)?,
                NodeRow {
                    kind: r.get(1)?,
                    name: r.get(2)?,
                    properties: serde_json::from_str(&props).unwrap_or(Value::String(props)),
                    file_path: r.get(4)?,
                    worktree: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                    has_embedding: r.get(8)?,
                },
            ))
        })?;
        for row in rows {
            let (id, node) = row?;
            nodes.insert(id, node);
        }

        let mut edges = HashMap::new();
        let mut stmt =
            conn.prepare("SELECT source_id, target_id, relation, properties, worktree FROM edges")?;
        let rows = stmt.query_map([], |r| {
            let props: String = r.get(3)?;
            Ok((
                (r.get(0)?, r.get(1)?, r.get(2)?),
                EdgeRow {
                    properties: serde_json::from_str(&props).unwrap_or(Value::String(props)),
                    worktree: r.get(4)?,
                },
            ))
        })?;
        for row in rows {
            let (key, edge) = row?;
            edges.insert(key, edge);
        }

        let mut snippets = HashMap::new();
        let mut stmt = conn.prepare(&format!(
            "SELECT id, {} FROM snippets",
            SNIPPET_FIELDS
                .iter()
                .map(|f| format!("CAST({f} AS TEXT)"))
                .collect::<Vec<_>>()
                .join(", ")
        ))?;
        let rows = stmt.query_map([], |r| {
            let mut fields = BTreeMap::new();
            for (i, name) in SNIPPET_FIELDS.iter().enumerate() {
                let v: Option<String> = r.get(i + 1)?;
                fields.insert(*name, v.unwrap_or_default());
            }
            Ok((r.get::<_, String>(0)?, fields))
        })?;
        for row in rows {
            let (id, fields) = row?;
            snippets.insert(
                id,
                SnippetRow {
                    node_id: fields["node_id"].clone(),
                    file_path: fields["file_path"].clone(),
                    fields,
                },
            );
        }

        let mut graph_edits: HashMap<String, GraphEdit> = HashMap::new();
        let mut stmt = conn.prepare(
            "SELECT target_node, timestamp, action, agent FROM mutations
             WHERE target_node IS NOT NULL
               AND action <> 'full_scan' AND action NOT LIKE 'scan%'",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                GraphEdit {
                    timestamp: r.get(1)?,
                    action: r.get(2)?,
                    agent: r.get(3)?,
                },
            ))
        })?;
        for row in rows {
            let (target, edit) = row?;
            let newer = graph_edits
                .get(&target)
                .map(|e| parse_time(&edit.timestamp) > parse_time(&e.timestamp))
                .unwrap_or(true);
            if newer {
                graph_edits.insert(target, edit);
            }
        }

        Ok(Self {
            nodes,
            edges,
            snippets,
            graph_edits,
        })
    }
}

fn parse_time(s: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

// ── Diff ──

/// Resolves a stored `file_path` to a source file and reports its state,
/// reading only files that resolve inside the scan root.
pub struct SourceResolver {
    root_real: PathBuf,
    /// Directories a stored relative `file_path` may be relative to: the
    /// repository root, then each Rust root (code nodes store paths relative
    /// to the Rust root they were scanned from).
    bases: Vec<PathBuf>,
    cache: HashMap<String, (String, Option<DateTime<Utc>>)>,
}

impl SourceResolver {
    pub fn new(root: &Path, config: &ScanConfig) -> Self {
        let root_real = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let mut bases = vec![root_real.clone()];
        bases.extend(config.rust_roots.iter().map(|r| root_real.join(r)));
        Self {
            root_real,
            bases,
            cache: HashMap::new(),
        }
    }

    /// The file a stored path refers to, or `None` when it would leave the
    /// scan root: a `..` component, an absolute path elsewhere, or a symlink
    /// whose target is outside the root.
    fn resolve(&self, file_path: &str) -> Option<PathBuf> {
        let stored = Path::new(file_path);
        if stored
            .components()
            .any(|c| matches!(c, Component::ParentDir))
        {
            return None;
        }
        let path = if stored.is_absolute() {
            let real = stored.canonicalize().ok();
            let inside = real
                .as_deref()
                .map(|r| r.starts_with(&self.root_real))
                .unwrap_or_else(|| lexically_inside(stored, &self.root_real));
            if !inside {
                return None;
            }
            stored.to_path_buf()
        } else {
            self.bases
                .iter()
                .map(|b| b.join(stored))
                .find(|p| fs::symlink_metadata(p).is_ok())
                .unwrap_or_else(|| self.bases[0].join(stored))
        };
        match path.canonicalize() {
            Ok(real) if !real.starts_with(&self.root_real) => None,
            _ => Some(path),
        }
    }

    /// State of a source file: `present`, `missing`, `unreadable` or
    /// `outside_root`, plus its modified time. Opens the file read-only so a
    /// permission or I/O failure is told apart from a file that is gone.
    pub fn state(&mut self, file_path: &str) -> (String, Option<DateTime<Utc>>) {
        if let Some(hit) = self.cache.get(file_path) {
            return hit.clone();
        }
        let state = match self.resolve(file_path) {
            None => ("outside_root".to_string(), None),
            Some(path) => match fs::metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => ("missing".to_string(), None),
                Err(_) => ("unreadable".to_string(), None),
                Ok(meta) => {
                    let modified = meta.modified().ok().map(DateTime::<Utc>::from);
                    let readable = if meta.is_dir() {
                        fs::read_dir(&path).is_ok()
                    } else {
                        fs::File::open(&path)
                            .and_then(|mut f| f.read(&mut [0u8; 1]))
                            .is_ok()
                    };
                    if readable {
                        ("present".to_string(), modified)
                    } else {
                        ("unreadable".to_string(), modified)
                    }
                }
            },
        };
        self.cache.insert(file_path.to_string(), state.clone());
        state
    }
}

struct ReportHead {
    zero_write: bool,
    db_unchanged: bool,
    db_before: DbFingerprint,
    db_after: DbFingerprint,
    snapshot: SnapshotInfo,
    input_boundary: InputBoundary,
    source: SourceInfo,
    scan_error: Option<String>,
}

struct ReportBuilder<'a> {
    sources: SourceResolver,
    show_values: bool,
    baseline: &'a Snapshot,
    counts: AuditCounts,
    field_changes: Vec<FieldChange>,
    dropped_values: Vec<DroppedValue>,
    removed_records: Vec<RemovedRecord>,
    flagged_missing: Vec<RemovedRecord>,
    older_source_overwrites: Vec<String>,
    recreated_nodes: Vec<String>,
    created_nodes: Vec<String>,
    created_edges: Vec<String>,
}

impl<'a> ReportBuilder<'a> {
    fn new(root: &Path, config: &ScanConfig, baseline: &'a Snapshot, show_values: bool) -> Self {
        Self {
            sources: SourceResolver::new(root, config),
            show_values,
            baseline,
            counts: AuditCounts::default(),
            field_changes: Vec::new(),
            dropped_values: Vec::new(),
            removed_records: Vec::new(),
            flagged_missing: Vec::new(),
            older_source_overwrites: Vec::new(),
            recreated_nodes: Vec::new(),
            created_nodes: Vec::new(),
            created_edges: Vec::new(),
        }
    }

    fn provenance(&mut self, node_id: &str, file_path: Option<&str>) -> Provenance {
        let node = self.baseline.nodes.get(node_id);
        let file_path = file_path
            .map(str::to_string)
            .or_else(|| node.and_then(|n| n.file_path.clone()))
            .filter(|p| !p.is_empty());
        let (source_state, source_modified) = match &file_path {
            Some(p) => self.sources.state(p),
            None => ("not_file_backed".to_string(), None),
        };
        let last_graph_edit = self.baseline.graph_edits.get(node_id).cloned();
        let graph_edit_newer_than_source = match (&last_graph_edit, source_modified) {
            (Some(edit), Some(modified)) => {
                parse_time(&edit.timestamp).is_some_and(|t| t > modified)
            }
            _ => false,
        };
        Provenance {
            file_path,
            source_state,
            source_modified: source_modified.map(|t| t.to_rfc3339()),
            graph_updated_at: node.map(|n| n.updated_at.clone()),
            last_graph_edit,
            graph_edit_newer_than_source,
        }
    }

    fn change(
        &mut self,
        record: &str,
        field: &str,
        before: &Value,
        after: &Value,
        prov: Provenance,
    ) {
        if prov.graph_edit_newer_than_source {
            self.older_source_overwrites
                .push(format!("{record} {field}"));
        }
        self.field_changes.push(FieldChange {
            record: record.to_string(),
            field: field.to_string(),
            before: preview(before, self.show_values),
            after: preview(after, self.show_values),
            provenance: prov,
        });
    }

    fn drop_value(&mut self, record: &str, field: &str, before: &Value, prov: Provenance) {
        if prov.graph_edit_newer_than_source {
            self.older_source_overwrites
                .push(format!("{record} {field}"));
        }
        self.dropped_values.push(DroppedValue {
            record: record.to_string(),
            field: field.to_string(),
            before: preview(before, self.show_values),
            provenance: prov,
        });
    }

    fn flag_missing(&mut self, record: &str, prov: Provenance) {
        self.counts.flagged_missing += 1;
        let kind = if record.contains(" -") {
            "edge"
        } else if record.starts_with("snippet:") {
            "snippet"
        } else {
            self.baseline
                .nodes
                .get(record)
                .map(|n| n.kind.as_str())
                .unwrap_or("node")
        }
        .to_string();
        if prov.graph_edit_newer_than_source {
            self.older_source_overwrites
                .push(format!("{record} (flagged missing)"));
        }
        self.flagged_missing.push(RemovedRecord {
            record: record.to_string(),
            kind,
            source_class: source_class(&prov.source_state).to_string(),
            provenance: prov,
        });
    }

    fn remove(&mut self, record: &str, kind: &str, prov: Provenance) {
        let source_class = source_class(&prov.source_state);
        match source_class {
            "source_missing" => self.counts.removed_source_missing += 1,
            "source_unreadable" => self.counts.removed_source_unreadable += 1,
            "source_present" => self.counts.removed_source_present += 1,
            "source_outside_root" => self.counts.removed_source_outside_root += 1,
            _ => self.counts.removed_not_file_backed += 1,
        }
        if prov.graph_edit_newer_than_source {
            self.older_source_overwrites
                .push(format!("{record} (removed)"));
        }
        self.removed_records.push(RemovedRecord {
            record: record.to_string(),
            kind: kind.to_string(),
            source_class: source_class.to_string(),
            provenance: prov,
        });
    }

    fn diff(&mut self, before: &Snapshot, after: &Snapshot) {
        self.counts.nodes_before = before.nodes.len();
        self.counts.nodes_after = after.nodes.len();

        let mut ids: Vec<&String> = before.nodes.keys().collect();
        ids.sort();
        for id in ids {
            let old = &before.nodes[id];
            let Some(new) = after.nodes.get(id) else {
                self.counts.nodes_removed += 1;
                let prov = self.provenance(id, None);
                self.remove(id, &old.kind, prov);
                continue;
            };
            if old.created_at != new.created_at {
                self.counts.nodes_recreated += 1;
                self.recreated_nodes.push(id.clone());
            }
            let columns = [
                (
                    "@kind",
                    Value::from(old.kind.clone()),
                    Value::from(new.kind.clone()),
                ),
                (
                    "@name",
                    Value::from(old.name.clone()),
                    Value::from(new.name.clone()),
                ),
                (
                    "@file_path",
                    Value::from(old.file_path.clone()),
                    Value::from(new.file_path.clone()),
                ),
                (
                    "@worktree",
                    Value::from(old.worktree.clone()),
                    Value::from(new.worktree.clone()),
                ),
            ];
            for (field, a, b) in columns {
                if a != b {
                    self.counts.field_changes += 1;
                    let prov = self.provenance(id, None);
                    self.change(id, field, &a, &b, prov);
                }
            }
            if old.has_embedding && !new.has_embedding {
                self.counts.dropped_values += 1;
                let prov = self.provenance(id, None);
                self.drop_value(id, "@embedding", &Value::from("<embedding>"), prov);
            }
            self.diff_props(id, id, &old.properties, &new.properties, None);
        }
        let mut created: Vec<&String> = after
            .nodes
            .keys()
            .filter(|id| !before.nodes.contains_key(*id))
            .collect();
        created.sort();
        self.counts.nodes_created = created.len();
        self.created_nodes = created.into_iter().cloned().collect();

        let mut keys: Vec<&EdgeKey> = before.edges.keys().collect();
        keys.sort();
        for key in keys {
            let record = format!("{} -{}-> {}", key.0, key.2, key.1);
            let old = &before.edges[key];
            match after.edges.get(key) {
                None => {
                    self.counts.edges_removed += 1;
                    let prov = self.provenance(&key.0, None);
                    self.remove(&record, "edge", prov);
                }
                Some(new) => {
                    if old.worktree != new.worktree {
                        self.counts.field_changes += 1;
                        let prov = self.provenance(&key.0, None);
                        self.change(
                            &record,
                            "@worktree",
                            &Value::from(old.worktree.clone()),
                            &Value::from(new.worktree.clone()),
                            prov,
                        );
                    }
                    self.diff_props(&record, &key.0, &old.properties, &new.properties, None);
                }
            }
        }
        let mut created: Vec<String> = after
            .edges
            .keys()
            .filter(|k| !before.edges.contains_key(*k))
            .map(|k| format!("{} -{}-> {}", k.0, k.2, k.1))
            .collect();
        created.sort();
        self.counts.edges_created = created.len();
        self.created_edges = created;

        let mut ids: Vec<&String> = before.snippets.keys().collect();
        ids.sort();
        for id in ids {
            let old = &before.snippets[id];
            let record = format!("snippet:{id}");
            match after.snippets.get(id) {
                None => {
                    self.counts.snippets_removed += 1;
                    let prov = self.provenance(&old.node_id, Some(&old.file_path));
                    self.remove(&record, "snippet", prov);
                }
                Some(new) => {
                    for field in SNIPPET_FIELDS {
                        let (a, b) = (&old.fields[field], &new.fields[field]);
                        if a != b {
                            self.counts.field_changes += 1;
                            self.counts.snippet_field_changes += 1;
                            let prov = self.provenance(&old.node_id, Some(&old.file_path));
                            self.change(
                                &record,
                                field,
                                &Value::from(a.clone()),
                                &Value::from(b.clone()),
                                prov,
                            );
                        }
                    }
                }
            }
        }
        self.counts.snippets_created = after
            .snippets
            .keys()
            .filter(|id| !before.snippets.contains_key(*id))
            .count();
    }

    fn diff_props(
        &mut self,
        record: &str,
        node_id: &str,
        old: &Value,
        new: &Value,
        file_path: Option<&str>,
    ) {
        match (old.as_object(), new.as_object()) {
            (Some(a), Some(b)) => {
                let mut keys: Vec<&String> = a.keys().collect();
                keys.sort();
                for key in keys {
                    let before = &a[key];
                    match b.get(key) {
                        None => {
                            self.counts.dropped_values += 1;
                            let prov = self.provenance(node_id, file_path);
                            self.drop_value(record, key, before, prov);
                        }
                        Some(after) if after != before => {
                            self.counts.field_changes += 1;
                            let prov = self.provenance(node_id, file_path);
                            self.change(record, key, before, after, prov);
                        }
                        _ => {}
                    }
                }
                let mut added: Vec<&String> = b.keys().filter(|k| !a.contains_key(*k)).collect();
                added.sort();
                for key in added {
                    if key == "source_missing" {
                        let prov = self.provenance(node_id, file_path);
                        self.flag_missing(record, prov);
                    } else {
                        self.counts.values_added += 1;
                    }
                }
            }
            _ if old != new => {
                self.counts.field_changes += 1;
                let prov = self.provenance(node_id, file_path);
                self.change(record, "@properties", old, new, prov);
            }
            _ => {}
        }
    }

    fn finish(mut self, head: ReportHead, options: &AuditOptions) -> ScanAuditReport {
        self.counts.older_source_overwrites = self.older_source_overwrites.len();
        let mut truncated = false;
        let mut cap = |len: usize| -> usize {
            match options.max_items {
                Some(max) if len > max => {
                    truncated = true;
                    max
                }
                _ => len,
            }
        };
        let n = cap(self.field_changes.len());
        self.field_changes.truncate(n);
        let n = cap(self.dropped_values.len());
        self.dropped_values.truncate(n);
        let n = cap(self.removed_records.len());
        self.removed_records.truncate(n);
        let n = cap(self.flagged_missing.len());
        self.flagged_missing.truncate(n);
        let n = cap(self.older_source_overwrites.len());
        self.older_source_overwrites.truncate(n);
        let n = cap(self.recreated_nodes.len());
        self.recreated_nodes.truncate(n);
        let n = cap(self.created_nodes.len());
        self.created_nodes.truncate(n);
        let n = cap(self.created_edges.len());
        self.created_edges.truncate(n);
        ScanAuditReport {
            zero_write: head.zero_write,
            db_unchanged: head.db_unchanged,
            db_before: head.db_before,
            db_after: head.db_after,
            snapshot: head.snapshot,
            input_boundary: head.input_boundary,
            source: head.source,
            values_redacted: !self.show_values,
            evidence_note: EVIDENCE_NOTE,
            scan_error: head.scan_error,
            counts: self.counts,
            field_changes: self.field_changes,
            dropped_values: self.dropped_values,
            removed_records: self.removed_records,
            flagged_missing: self.flagged_missing,
            older_source_overwrites: self.older_source_overwrites,
            recreated_nodes: self.recreated_nodes,
            created_nodes: self.created_nodes,
            created_edges: self.created_edges,
            truncated,
        }
    }
}

/// Class of a removal or missing flag, from what the audit found at the
/// record's source. Only `source_missing` is a confirmed absence.
fn source_class(source_state: &str) -> &'static str {
    match source_state {
        "missing" => "source_missing",
        "unreadable" => "source_unreadable",
        "present" => "source_present",
        "outside_root" => "source_outside_root",
        _ => "not_file_backed",
    }
}

fn preview(v: &Value, show: bool) -> ValuePreview {
    let kind = match v {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    let text = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let chars = text.chars().count();
    let digest = Sha256::digest(text.as_bytes());
    let preview = show.then(|| {
        let mut p: String = text.chars().take(120).collect();
        if chars > 120 {
            p.push('…');
        }
        p
    });
    ValuePreview {
        kind,
        chars,
        sha256_16: hex::encode(&digest[..8]),
        preview,
    }
}
