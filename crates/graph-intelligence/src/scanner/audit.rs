//! Write-free scanner audit.
//!
//! Runs the real scanner against an in-memory copy of a graph database and
//! reports what that scan would change, with provenance for every change. It
//! exists so a scan's effect on the ledger can be reviewed before any scan is
//! allowed to write again.
//!
//! The zero-write boundary has three layers:
//!
//! 1. The database is opened with `SQLITE_OPEN_READ_ONLY` and `PRAGMA
//!    query_only = ON`, so SQLite itself refuses any write on that handle.
//! 2. Its contents are copied into a private `:memory:` database with SQLite's
//!    backup API. The scanner, and every write it makes, only ever touches
//!    that copy, which is dropped when the audit ends.
//! 3. The database file and its write-ahead log are fingerprinted (size and
//!    sha256) before the audit opens them and after every handle is closed.
//!    The report's `zero_write` is true only if both fingerprints match.
//!
//! Nothing here is wired into the graph server, MCP or REST: normal graph
//! reads and writes are untouched. The audit is reached only through the
//! `scan-audit` binary or [`audit_scan`].
//!
//! The report groups changes by the four preservation questions raised in
//! review of PR 718:
//!
//! - `field_changes`: stored values a scan would replace, including snippet
//!   fields, node columns and edge properties.
//! - `dropped_values`: values a scan would remove from a record that survives
//!   (a property key, an embedding, an edge property).
//! - `removed_records`: nodes, edges and snippets a scan would delete, each
//!   classed by what the audit found at its source (gone, unreadable, still
//!   present, or not file-backed), so a read failure or a parse miss is never
//!   reported as a confirmed absence. `flagged_missing` does the same for
//!   records a scan would keep but newly mark `source_missing`.
//! - `older_source_overwrites`: any of the above where the graph was edited
//!   (a non-scan mutation) after the source file last changed.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{backup::Backup, Connection, OpenFlags};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{full_scan, ScanConfig};
use crate::engine::GraphEngine;

/// How much detail the report carries. Counts are always complete.
#[derive(Debug, Clone)]
pub struct AuditOptions {
    /// Maximum entries kept in each list of the report. `None` keeps all.
    pub max_items: Option<usize>,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            max_items: Some(200),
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DbFingerprint {
    pub main: FileFingerprint,
    pub wal: FileFingerprint,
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
    /// `present`, `missing`, `unreadable` or `not_file_backed`.
    pub source_state: String,
    /// Last-modified time of the source file, when it could be read.
    pub source_modified: Option<String>,
    /// `updated_at` of the record's node in the database as it is now.
    pub graph_updated_at: Option<String>,
    /// The latest mutation on the record's node that was not a scan.
    pub last_graph_edit: Option<GraphEdit>,
    /// True when that edit is newer than the source file.
    pub graph_edit_newer_than_source: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ValuePreview {
    pub preview: String,
    pub sha256_16: String,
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
    /// `source_missing`, `source_unreadable`, `source_present` or
    /// `not_file_backed`. Only `source_missing` is a confirmed absence.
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
    pub removed_not_file_backed: usize,
    pub flagged_missing: usize,
    pub values_added: usize,
    pub older_source_overwrites: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanAuditReport {
    /// True only if the database file and its write-ahead log are
    /// byte-identical before and after the audit.
    pub zero_write: bool,
    pub db_before: DbFingerprint,
    pub db_after: DbFingerprint,
    pub source: SourceInfo,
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
    /// `record field` for every change, drop or removal where the graph was
    /// edited after the source last changed.
    pub older_source_overwrites: Vec<String>,
    /// Nodes deleted and re-inserted, which resets `created_at`.
    pub recreated_nodes: Vec<String>,
    pub created_nodes: Vec<String>,
    pub created_edges: Vec<String>,
    /// True when any list was cut to `max_items`.
    pub truncated: bool,
}

/// Run the scanner against an in-memory copy of `db_path` and report what it
/// would change. Never writes to `db_path`.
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

    let (baseline, scan_error, after) = {
        let live = open_read_only(db_path)?;
        let baseline_conn = copy_to_memory(&live)?;
        let work_conn = copy_to_memory(&live)?;
        drop(live);

        // Both copies get the same schema pass, so a migration the engine
        // would run shows up on neither side of the diff.
        let baseline = GraphEngine::from_connection(baseline_conn)?;
        let mut work = GraphEngine::from_connection(work_conn)?;
        let scan_error = full_scan(root, config, &mut work)
            .err()
            .map(|e| format!("{e:#}"));
        let before = Snapshot::read(baseline.connection())?;
        let after = Snapshot::read(work.connection())?;
        (before, scan_error, after)
    };

    let db_after = fingerprint_db(db_path)?;
    let zero_write = db_before == db_after;

    let source = source_info(root);
    let mut builder = ReportBuilder::new(root, config, &baseline);
    builder.diff(&baseline, &after);
    Ok(builder.finish(zero_write, db_before, db_after, source, scan_error, options))
}

/// Open a graph database so that SQLite refuses every write on the handle.
///
/// A read-only open of a WAL database would still create an empty `-wal`
/// (and `-shm`) file when none exists. When there is no `-wal`, there is no
/// unmerged log to read either, so the file is opened `immutable`, which
/// creates nothing. When a `-wal` exists (a running server), it is read as
/// is and nothing new is created.
pub fn open_read_only(db_path: &Path) -> Result<Connection> {
    let mut wal = db_path.as_os_str().to_owned();
    wal.push("-wal");
    let immutable = !Path::new(&wal).exists();
    let uri = format!(
        "file:{}?mode=ro{}",
        uri_path(db_path),
        if immutable { "&immutable=1" } else { "" }
    );
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("open {} read-only", db_path.display()))?;
    conn.execute_batch("PRAGMA query_only = ON;")?;
    Ok(conn)
}

/// Percent-encode the characters a SQLite URI path treats specially.
fn uri_path(path: &Path) -> String {
    let mut out = String::new();
    for c in path.to_string_lossy().chars() {
        match c {
            '%' | '?' | '#' | ' ' => out.push_str(&format!("%{:02X}", c as u32)),
            _ => out.push(c),
        }
    }
    out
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

/// Size and sha256 of the database file and its write-ahead log. The `-shm`
/// index is left out: SQLite may create it for any reader and it holds no
/// records.
pub fn fingerprint_db(db_path: &Path) -> Result<DbFingerprint> {
    let mut wal = db_path.as_os_str().to_owned();
    wal.push("-wal");
    Ok(DbFingerprint {
        main: fingerprint_file(db_path)?,
        wal: fingerprint_file(Path::new(&wal))?,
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

fn source_info(root: &Path) -> SourceInfo {
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    SourceInfo {
        root: root.display().to_string(),
        git_head: git(&["rev-parse", "HEAD"]),
        git_dirty: git(&["status", "--porcelain"]).map(|s| !s.is_empty()),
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

struct ReportBuilder<'a> {
    /// Directories a stored relative `file_path` may be relative to: the
    /// repository root, then each Rust root (code nodes store paths relative
    /// to the Rust root they were scanned from).
    bases: Vec<PathBuf>,
    baseline: &'a Snapshot,
    source_cache: HashMap<String, (String, Option<DateTime<Utc>>)>,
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
    fn new(root: &Path, config: &ScanConfig, baseline: &'a Snapshot) -> Self {
        let mut bases = vec![root.to_path_buf()];
        bases.extend(config.rust_roots.iter().map(|r| root.join(r)));
        Self {
            bases,
            baseline,
            source_cache: HashMap::new(),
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

    /// State of a source file: `present`, `missing` or `unreadable`, plus its
    /// last-modified time. Reads the file so a permission or I/O failure is
    /// told apart from a file that is gone.
    fn source_state(&mut self, file_path: &str) -> (String, Option<DateTime<Utc>>) {
        if let Some(hit) = self.source_cache.get(file_path) {
            return hit.clone();
        }
        let path = if Path::new(file_path).is_absolute() {
            PathBuf::from(file_path)
        } else {
            self.bases
                .iter()
                .map(|b| b.join(file_path))
                .find(|p| fs::symlink_metadata(p).is_ok())
                .unwrap_or_else(|| self.bases[0].join(file_path))
        };
        let state = match fs::metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => ("missing".to_string(), None),
            Err(_) => ("unreadable".to_string(), None),
            Ok(meta) => {
                let modified = meta.modified().ok().map(DateTime::<Utc>::from);
                let readable = if meta.is_dir() {
                    fs::read_dir(&path).is_ok()
                } else {
                    fs::read(&path).is_ok()
                };
                if readable {
                    ("present".to_string(), modified)
                } else {
                    ("unreadable".to_string(), modified)
                }
            }
        };
        self.source_cache
            .insert(file_path.to_string(), state.clone());
        state
    }

    fn provenance(&mut self, node_id: &str, file_path: Option<&str>) -> Provenance {
        let node = self.baseline.nodes.get(node_id);
        let file_path = file_path
            .map(str::to_string)
            .or_else(|| node.and_then(|n| n.file_path.clone()))
            .filter(|p| !p.is_empty());
        let (source_state, source_modified) = match &file_path {
            Some(p) => self.source_state(p),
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
            before: preview(before),
            after: preview(after),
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
            before: preview(before),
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

    fn finish(
        mut self,
        zero_write: bool,
        db_before: DbFingerprint,
        db_after: DbFingerprint,
        source: SourceInfo,
        scan_error: Option<String>,
        options: &AuditOptions,
    ) -> ScanAuditReport {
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
            zero_write,
            db_before,
            db_after,
            source,
            scan_error,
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
        _ => "not_file_backed",
    }
}

fn preview(v: &Value) -> ValuePreview {
    let text = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut preview: String = text.chars().take(120).collect();
    if text.chars().count() > 120 {
        preview.push('…');
    }
    let digest = Sha256::digest(text.as_bytes());
    ValuePreview {
        preview,
        sha256_16: hex::encode(&digest[..8]),
    }
}
