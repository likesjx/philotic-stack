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
//! metadata. [`audit_scan`] enforces every rule below itself, whoever calls
//! it:
//!
//! 1. **Confinement before reading.** The scan configuration's roots must be
//!    relative paths that stay inside the scan root, and the audit refuses to
//!    run when any symlink under the scan root points outside it, because the
//!    scanner could read through it. A stored `file_path` is only read when
//!    it resolves inside the scan root, after following symlinks; paths with
//!    `..`, absolute paths elsewhere and symlinks that leave the root are
//!    classed `outside_root` and not read.
//! 2. **One isolated snapshot.** SQLite never opens the database in place.
//!    The main file and any `-wal` are copied byte for byte (plain read-only
//!    file reads) into a private temporary directory outside every input,
//!    and the copy is accepted only if the database, `-wal`, `-shm` and
//!    `-journal` are identical before and after the copy and the copied bytes
//!    hash to the same values. Otherwise the copy is retried, and after three
//!    attempts the audit stops with no report. SQLite then opens the private
//!    copy, which is loaded once into `:memory:` and deleted. The baseline and
//!    the copy the scanner works on are both made from that one snapshot.
//! 3. **Read-only Git.** Every Git call, the scanner's and the audit's, goes
//!    through one command builder that drops inherited `GIT_*` variables and
//!    passes `--no-optional-locks`, `GIT_OPTIONAL_LOCKS=0` and
//!    `core.fsmonitor=false`, so no call can refresh the index or start a
//!    hook.
//! 4. **A final check on every path out.** The database and sidecars are
//!    fingerprinted (size and sha256) first, then the source tree plus every
//!    Git directory is listed (path, kind, size, modified time, and sha256
//!    for files up to 4 MiB outside `objects/`). Every later step, including
//!    the configuration and output-path checks, the missing-database
//!    refusal, building the report and writing it, runs after those
//!    baselines, and the same fingerprint and listing are taken again on
//!    every path out: finished, failed part-way or panicked. A report is
//!    returned only when everything matches. Any other outcome is an
//!    [`AuditFailure`] that carries the stage it stopped at and the final
//!    check's result. Only a failure of the first fingerprint has nothing to
//!    compare against; when the listing fails, the database alone is checked.
//! 5. **Nothing unredacted on stderr.** While the audit runs, scanner
//!    warnings on its thread are counted instead of printed, and a panic on
//!    its thread prints nothing; the panic's text only reaches the caller as
//!    a redacted diagnostic.
//!
//! A report file is only written by [`write_new_report`] or
//! [`audit_scan_to_file`], which refuse an existing path or one inside any
//! input. The report is written owner-only into a private directory created
//! beside the destination, and hard-linked into place, which fails rather
//! than replace anything at the path. Nothing at the destination is ever
//! removed. [`audit_scan_to_file`] checks the inputs after staging and only
//! then publishes; it checks them again after publishing, and a change found
//! then fails the audit with `report_published` set, leaving the file. A
//! failure to remove the staging directory is returned, never ignored.
//!
//! The private temporary directory's parent is checked to be outside every
//! input before the directory is created.
//!
//! ## Redaction
//!
//! By default a report is safe to share as evidence. Record ids, field and
//! property names (node columns such as `@kind` and snippet fields included),
//! logged mutation actions, paths, agent names and error text are replaced by
//! tokens (a kind
//! prefix and 12 hex digits of a sha256 salted with a random value made for
//! that report and never stored), and values by their JSON kind, length and
//! a salted hash. Equal tokens within one report mean equal inputs; tokens
//! cannot be matched across reports or reversed by guessing. Errors keep only
//! their class (`sqlite NotADatabase`, `io PermissionDenied`) or one of the
//! audit's own path-free messages. `show_identifiers` and `show_values` turn
//! this off for a local review.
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

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{backup::Backup, Connection};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{full_scan, read_only_git, QuietScan, ScanConfig};
use crate::engine::GraphEngine;

/// What the time and attribution fields in a report can and cannot show.
pub const EVIDENCE_NOTE: &str = "source_modified is the source file's modified time and \
last_graph_edit is the latest logged non-scan mutation on the record. Both are observations, \
not authority: a checkout or copy resets modified times, and edits made without a mutation \
record are not seen. graph_edit_newer_than_source and older_source_overwrites mark records to \
review, not proof that a scan would overwrite newer work.";

/// How redacted tokens in a report are made.
pub const REDACTION_NOTE: &str = "Redacted identifiers, property names, paths, agents and \
diagnostics are a kind prefix and 12 hex digits of a sha256 salted with a random value made \
for this report and not stored; value hashes are salted the same way. Equal tokens in one \
report mean equal inputs. Tokens cannot be matched across reports or reversed by guessing. \
Node kinds, edge relations, snippet field names, timestamps, counts, database content hashes \
and the source commit are kept.";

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
    /// values are reported as kind, length and salted hash only.
    pub show_values: bool,
    /// Show record ids, property names, paths, agent names and full error
    /// text. Off by default: they are reported as salted tokens.
    pub show_identifiers: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            max_items: Some(200),
            show_values: false,
            show_identifiers: false,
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

impl DbFingerprint {
    /// True when both describe the same bytes, whatever the paths are
    /// labelled as.
    pub fn same_content(&self, other: &DbFingerprint) -> bool {
        let same = |a: &FileFingerprint, b: &FileFingerprint| {
            a.exists == b.exists && a.bytes == b.bytes && a.sha256 == b.sha256
        };
        same(&self.main, &other.main)
            && same(&self.wal, &other.wal)
            && same(&self.shm, &other.shm)
            && same(&self.journal, &other.journal)
    }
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
    /// Symlinks under the root whose target is outside it. The audit does not
    /// run while there are any.
    pub symlinks_leaving_root: Vec<String>,
}

/// The check run after the audit on every path out: finished, failed or
/// panicked.
#[derive(Debug, Clone, Serialize)]
pub struct FinalCheck {
    /// The database, its sidecars, the source tree and Git metadata are all
    /// unchanged.
    pub zero_write: bool,
    /// The database and its sidecars are byte-identical before and after.
    pub db_unchanged: bool,
    pub db_before: DbFingerprint,
    pub db_after: DbFingerprint,
    pub input_boundary: InputBoundary,
}

/// Why an audit returned no report. Reached through
/// `anyhow::Error::downcast_ref::<AuditFailure>()`.
#[derive(Debug, Clone, Serialize)]
pub struct AuditFailure {
    /// `fingerprint` or `manifest` (taking the baselines), then `output`,
    /// `config`, `fingerprint` (database missing), `confinement`,
    /// `snapshot`, `load`, `scan`, `read`, `source`, `report`, `final_check`,
    /// then, when writing a report, `write` (staging it privately),
    /// `publish` or `cleanup`.
    pub stage: &'static str,
    /// What went wrong, redacted unless `show_identifiers` was set.
    pub diagnostic: String,
    /// The final check, when the audit got far enough to need one and the
    /// check itself could run.
    pub final_check: Option<FinalCheck>,
    /// Why the final check could not run, when it could not.
    pub final_check_error: Option<String>,
    /// When the source tree could not be listed before the audit, so only the
    /// database had a baseline: whether the database and sidecars were
    /// byte-identical after it.
    pub database_only_check: Option<bool>,
    /// Whether the report file was published at the requested path. A
    /// published report is never removed, because the audit cannot prove
    /// that what is at the path afterwards is still its own file.
    pub report_published: bool,
    /// Why the private staging directory could not be removed, when it
    /// could not. Never suppressed.
    pub cleanup_error: Option<String>,
}

impl fmt::Display for AuditFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "scan audit stopped at {}: {}. ",
            self.stage, self.diagnostic
        )?;
        match (&self.final_check, &self.final_check_error) {
            (Some(c), _) => write!(
                f,
                "Final input check: database and sidecars unchanged: {}; source tree and Git \
                 unchanged: {}.",
                c.db_unchanged, c.input_boundary.unchanged
            ),
            (None, Some(e)) => {
                write!(f, "The final input check could not run: {e}.")?;
                match self.database_only_check {
                    Some(same) => write!(f, " Database and sidecars unchanged: {same}."),
                    None => Ok(()),
                }
            }
            (None, None) => write!(f, "No final input check was recorded."),
        }?;
        if self.report_published {
            write!(
                f,
                " The report file was published before this was found and is left in place; \
                 do not use it."
            )?;
        }
        if let Some(e) = &self.cleanup_error {
            write!(
                f,
                " The private staging directory could not be removed: {e}."
            )?;
        }
        Ok(())
    }
}

impl std::error::Error for AuditFailure {}

/// What a report hides.
#[derive(Debug, Clone, Serialize)]
pub struct RedactionInfo {
    pub identifiers: bool,
    pub values: bool,
    pub diagnostics: bool,
    pub note: &'static str,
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
    /// 16 hex digits of the value's sha256, salted per report.
    pub hash: String,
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
    /// Always true in a returned report: the database, every sidecar, the
    /// source tree and Git metadata were unchanged. Any other outcome is an
    /// [`AuditFailure`] instead of a report.
    pub zero_write: bool,
    /// The database and its sidecars are byte-identical before and after.
    pub db_unchanged: bool,
    pub db_before: DbFingerprint,
    pub db_after: DbFingerprint,
    pub snapshot: SnapshotInfo,
    pub input_boundary: InputBoundary,
    pub source: SourceInfo,
    pub redaction: RedactionInfo,
    pub evidence_note: &'static str,
    /// Set when the scanner failed part-way on the copy. The changes listed
    /// are what it had done to the copy by then. Redacted to its class unless
    /// `show_identifiers` was set.
    pub scan_error: Option<String>,
    /// Scanner warnings withheld from stderr during the audit. Their text can
    /// name files and records, so only the count is reported.
    pub scanner_warnings_withheld: usize,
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

// ── Audit ──

/// Run the scanner against an in-memory snapshot of `db_path` and report what
/// it would change.
///
/// Never writes to the database, its sidecars, the source tree or Git
/// metadata, and writes no file of its own outside a private temporary
/// directory that is removed before it returns. Every rule in the module
/// documentation is enforced here, not by the caller: the configuration and
/// symlinks are checked before the database is read, every Git call is
/// read-only, and the inputs are checked again on every path out. A report
/// is returned only when that final check shows nothing changed; otherwise
/// the error is an [`AuditFailure`].
pub fn audit_scan(
    db_path: &Path,
    root: &Path,
    config: &ScanConfig,
    options: &AuditOptions,
) -> Result<ScanAuditReport> {
    run_audit(db_path, root, config, options, None, &|_| {})
}

/// [`audit_scan`], writing the report to the new file `out`. The output path
/// is checked, and the report staged and published, inside the guarded
/// region; see the module documentation. Nothing at `out` is ever removed.
pub fn audit_scan_to_file(
    db_path: &Path,
    root: &Path,
    config: &ScanConfig,
    options: &AuditOptions,
    out: &Path,
) -> Result<ScanAuditReport> {
    run_audit(db_path, root, config, options, Some(out), &|_| {})
}

/// [`audit_scan`] or [`audit_scan_to_file`] with `on_stage` called as each
/// guarded stage starts (`output`, `config`, `fingerprint`, `confinement`,
/// `snapshot`, `load`, `scan`, `read`, `source`, `report`, `write`,
/// `publish`, `cleanup`). For
/// tests that fail, panic or change an input at a given stage.
#[doc(hidden)]
pub fn audit_scan_with(
    db_path: &Path,
    root: &Path,
    config: &ScanConfig,
    options: &AuditOptions,
    out: Option<&Path>,
    on_stage: &dyn Fn(&'static str),
) -> Result<ScanAuditReport> {
    run_audit(db_path, root, config, options, out, on_stage)
}

const NO_BASELINE: &str = "the first fingerprint of the database failed, so there was no \
                           baseline to compare against; the audit had only opened files for \
                           reading";

fn run_audit(
    db_path: &Path,
    root: &Path,
    config: &ScanConfig,
    options: &AuditOptions,
    out: Option<&Path>,
    on_stage: &dyn Fn(&'static str),
) -> Result<ScanAuditReport> {
    let redact = Redactor::new(options);
    let quiet = QuietScan::new();
    let failure = |stage: &'static str, err: &anyhow::Error, check: Result<FinalCheck>| {
        let (final_check, final_check_error) = match check {
            Ok(c) => (Some(c), None),
            Err(ce) => (None, Some(redact.diagnostic(&ce))),
        };
        anyhow::Error::from(AuditFailure {
            stage,
            diagnostic: redact.diagnostic(err),
            final_check,
            final_check_error,
            database_only_check: None,
            report_published: false,
            cleanup_error: None,
        })
    };

    // Baselines first. Nothing below them escapes the final check.
    let db_before = match fingerprint_db(db_path) {
        Ok(fp) => fp,
        Err(e) => {
            return Err(AuditFailure {
                stage: "fingerprint",
                diagnostic: redact.diagnostic(&e),
                final_check: None,
                final_check_error: Some(NO_BASELINE.to_string()),
                database_only_check: None,
                report_published: false,
                cleanup_error: None,
            }
            .into())
        }
    };
    let manifest_before = match input_manifest(root) {
        Ok(m) => m,
        Err(e) => {
            let db_check = fingerprint_db(db_path).map(|after| after == db_before);
            return Err(AuditFailure {
                stage: "manifest",
                diagnostic: redact.diagnostic(&e),
                final_check: None,
                final_check_error: Some(match &db_check {
                    Ok(_) => "the source tree could not be listed before the audit, so only the \
                              database was checked"
                        .to_string(),
                    Err(ce) => redact.diagnostic(ce),
                }),
                database_only_check: db_check.ok(),
                report_published: false,
                cleanup_error: None,
            }
            .into());
        }
    };
    let check = || final_check(db_path, root, &db_before, &manifest_before, &redact);

    let stage = Cell::new("output");
    let body = guarded(|| {
        guarded_work(
            db_path,
            root,
            config,
            options,
            out,
            &db_before,
            &manifest_before,
            &redact,
            &|name| {
                stage.set(name);
                on_stage(name);
            },
        )
    });
    let body = match (body, check()) {
        (Ok(body), Ok(c)) if c.zero_write => (body, c),
        (Ok(_), Ok(c)) => {
            return Err(AuditFailure {
                stage: "final_check",
                diagnostic: "an input changed during the audit; the audit opens no input for \
                             writing, so another process may have written to it"
                    .to_string(),
                final_check: Some(c),
                final_check_error: None,
                database_only_check: None,
                report_published: false,
                cleanup_error: None,
            }
            .into())
        }
        (Ok(_), Err(ce)) => {
            let diagnostic = redact.diagnostic(&ce);
            return Err(AuditFailure {
                stage: "final_check",
                diagnostic: diagnostic.clone(),
                final_check: None,
                final_check_error: Some(diagnostic),
                database_only_check: None,
                report_published: false,
                cleanup_error: None,
            }
            .into());
        }
        (Err(e), c) => return Err(failure(stage.get(), &e, c)),
    };
    let report = ScanAuditReport::assemble(body.1, body.0, quiet.withheld());

    if let Some(out) = out {
        // The report is staged in a private directory this call creates, the
        // inputs are checked, and only then is it linked into place, which
        // fails rather than replace anything at the path. Nothing at the
        // report path is ever removed.
        let with = |stage: &'static str,
                    err: &anyhow::Error,
                    check: Result<FinalCheck>,
                    published: bool,
                    cleanup: Result<()>| {
            let mut f = match failure(stage, err, check).downcast::<AuditFailure>() {
                Ok(f) => f,
                Err(e) => return e,
            };
            f.report_published = published;
            f.cleanup_error = cleanup.err().map(|e| redact.diagnostic(&e));
            anyhow::Error::from(f)
        };
        let contents = serde_json::to_string_pretty(&report)?;
        let staged = guarded(|| {
            on_stage("write");
            StagedReport::create(out, db_path, root, &contents)
        });
        let staged = match staged {
            Ok(s) => s,
            Err(e) => return Err(with("write", &e, check(), false, Ok(()))),
        };
        match check() {
            Ok(c) if c.zero_write => {}
            after => {
                let cleanup = staged.remove();
                let err = after
                    .as_ref()
                    .err()
                    .map(|e| anyhow::anyhow!("{e:#}"))
                    .unwrap_or_else(|| {
                        refusal(
                            "an input changed while the report was staged",
                            "an input changed while the report was staged".to_string(),
                        )
                    });
                return Err(with("write", &err, after, false, cleanup));
            }
        }
        if let Err(e) = guarded(|| {
            on_stage("publish");
            staged.publish(out)
        }) {
            let cleanup = staged.remove();
            return Err(with("publish", &e, check(), false, cleanup));
        }
        let cleanup = guarded(|| {
            on_stage("cleanup");
            staged.remove()
        });
        let after = check();
        if let Err(ce) = cleanup {
            let err = refusal(
                "the private staging directory could not be removed",
                "the private staging directory could not be removed".to_string(),
            );
            return Err(with("cleanup", &err, after, true, Err(ce)));
        }
        let unchanged = after.as_ref().is_ok_and(|c| c.zero_write);
        if !unchanged {
            let why = if after.is_ok() {
                "an input changed after the report was staged"
            } else {
                "the final input check could not run after publishing"
            };
            return Err(with(
                "publish",
                &refusal(why, why.to_string()),
                after,
                true,
                Ok(()),
            ));
        }
    }
    drop(quiet);
    Ok(report)
}

/// Run `work`, turning a panic into an error.
fn guarded<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|panic| {
        let message = panic
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        Err(refusal("panicked", format!("panicked: {message}")))
    })
}

/// Everything after the baselines and before the final check. `stage` names
/// the step in progress, so a failure or panic can say where it stopped.
#[allow(clippy::too_many_arguments)]
fn guarded_work(
    db_path: &Path,
    root: &Path,
    config: &ScanConfig,
    options: &AuditOptions,
    out: Option<&Path>,
    db_before: &DbFingerprint,
    manifest: &InputManifest,
    redact: &Redactor,
    stage: &dyn Fn(&'static str),
) -> Result<ReportBody> {
    stage("output");
    if let Some(out) = out {
        check_output_path(out, db_path, root)?;
    }

    stage("config");
    check_config(root, config)?;

    stage("fingerprint");
    if !db_before.main.exists {
        return Err(refusal(
            "graph database not found",
            format!("graph database not found: {}", db_path.display()),
        ));
    }

    stage("confinement");
    let leaving = manifest.symlinks_leaving_root();
    if !leaving.is_empty() {
        return Err(refusal(
            "a symlink under the scan root points outside it, and the scanner could read \
             through it, so the audit does not run",
            format!(
                "symlinks under the scan root point outside it: {}",
                leaving.join(", ")
            ),
        ));
    }

    stage("snapshot");
    let keep_apart = input_dirs(db_path, root)?;
    let (snapshot, snapshot_info) = snapshot_database_with(db_path, &keep_apart, &mut |_| {})?;

    // Baseline and working copy both come from the one snapshot. Both get the
    // same schema pass, so a migration the engine would run shows up on
    // neither side of the diff.
    stage("load");
    let baseline = GraphEngine::from_connection(copy_to_memory(&snapshot)?)?;
    let mut work = GraphEngine::from_connection(copy_to_memory(&snapshot)?)?;
    drop(snapshot);

    stage("scan");
    let scan_error = full_scan(root, config, &mut work).err();

    stage("read");
    let before = Snapshot::read(baseline.connection())?;
    let after = Snapshot::read(work.connection())?;

    stage("source");
    let source = source_info(root);

    // Building the report reads source files' metadata, so it stays inside
    // the guarded region too.
    stage("report");
    let mut builder = ReportBuilder::new(root, config, &before, redact);
    builder.diff(&before, &after);
    Ok(builder.finish(
        snapshot_info,
        redact.source(source),
        scan_error.as_ref().map(|e| redact.diagnostic(e)),
        options,
    ))
}

fn final_check(
    db_path: &Path,
    root: &Path,
    db_before: &DbFingerprint,
    manifest_before: &InputManifest,
    redact: &Redactor,
) -> Result<FinalCheck> {
    let manifest_after = input_manifest(root)?;
    let db_after = fingerprint_db(db_path)?;
    let db_unchanged = *db_before == db_after;
    let input_boundary = manifest_before.compare(&manifest_after, redact);
    Ok(FinalCheck {
        zero_write: db_unchanged && input_boundary.unchanged,
        db_unchanged,
        db_before: redact.db(db_before),
        db_after: redact.db(&db_after),
        input_boundary,
    })
}

/// The scan configuration's roots must be relative and stay inside the scan
/// root, symlinks included.
fn check_config(root: &Path, config: &ScanConfig) -> Result<()> {
    let root_real = root
        .canonicalize()
        .with_context(|| format!("scan root {}", root.display()))?;
    let roots = config
        .rust_roots
        .iter()
        .chain(config.doc_roots.iter())
        .chain(std::iter::once(&config.git_repo));
    for configured in roots {
        let rel = Path::new(configured);
        let escapes = rel.is_absolute()
            || rel.components().any(|c| matches!(c, Component::ParentDir))
            || root_real
                .join(rel)
                .canonicalize()
                .is_ok_and(|real| !real.starts_with(&root_real));
        if escapes {
            return Err(refusal(
                "a configured scan root is outside the scan root",
                format!("configured scan root {configured} is outside the scan root"),
            ));
        }
    }
    Ok(())
}

// ── Errors and redaction ──

/// One of the audit's own messages, with no path or identifier in it, so it
/// is kept when diagnostics are redacted.
#[derive(Debug)]
struct PlainMessage(String);

impl fmt::Display for PlainMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PlainMessage {}

/// An error whose full text is `detail` and whose redacted text is `plain`.
fn refusal(plain: &str, detail: String) -> anyhow::Error {
    if plain == detail {
        anyhow::Error::new(PlainMessage(detail))
    } else {
        anyhow::Error::new(PlainMessage(plain.to_string())).context(detail)
    }
}

/// Turns identifiers, paths, agent names, values and error text into salted
/// tokens unless the options ask to show them.
struct Redactor {
    salt: [u8; 16],
    identifiers: bool,
    values: bool,
}

impl Redactor {
    fn new(options: &AuditOptions) -> Self {
        Self {
            salt: *uuid::Uuid::new_v4().as_bytes(),
            identifiers: !options.show_identifiers,
            values: !options.show_values,
        }
    }

    fn salted(&self, kind: &str, text: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.salt);
        hasher.update(kind.as_bytes());
        hasher.update([0]);
        hasher.update(text.as_bytes());
        hex::encode(hasher.finalize())
    }

    fn token(&self, kind: &str, text: &str) -> String {
        if self.identifiers {
            format!("{kind}:{}", &self.salted(kind, text)[..12])
        } else {
            text.to_string()
        }
    }

    fn id(&self, id: &str) -> String {
        self.token("id", id)
    }

    fn path(&self, path: &str) -> String {
        self.token("path", path)
    }

    /// Every field name is a token: property names can carry identifiers,
    /// and column (`@kind`) and snippet field names would show which kind of
    /// change a record had.
    fn field(&self, field: &str) -> String {
        self.token("key", field)
    }

    fn edge(&self, key: &EdgeKey) -> String {
        format!("{} -{}-> {}", self.id(&key.0), key.2, self.id(&key.1))
    }

    fn snippet(&self, id: &str) -> String {
        format!("snippet:{}", self.id(id))
    }

    fn db(&self, fp: &DbFingerprint) -> DbFingerprint {
        if !self.identifiers {
            return fp.clone();
        }
        let label = |f: &FileFingerprint, name: &str| FileFingerprint {
            path: name.to_string(),
            ..f.clone()
        };
        DbFingerprint {
            main: label(&fp.main, "<db>"),
            wal: label(&fp.wal, "<db>-wal"),
            shm: label(&fp.shm, "<db>-shm"),
            journal: label(&fp.journal, "<db>-journal"),
        }
    }

    fn source(&self, source: SourceInfo) -> SourceInfo {
        SourceInfo {
            root: if self.identifiers {
                "<root>".to_string()
            } else {
                source.root
            },
            ..source
        }
    }

    fn edit(&self, edit: &GraphEdit) -> GraphEdit {
        GraphEdit {
            timestamp: edit.timestamp.clone(),
            action: self.token("action", &edit.action),
            agent: edit.agent.as_deref().map(|a| self.token("agent", a)),
        }
    }

    /// Full error text when identifiers are shown. Otherwise the audit's own
    /// path-free message if it has one, or the error's class, plus a token.
    fn diagnostic(&self, err: &anyhow::Error) -> String {
        let full = format!("{err:#}");
        if !self.identifiers {
            return full;
        }
        let class = err
            .chain()
            .find_map(|cause| {
                if let Some(m) = cause.downcast_ref::<PlainMessage>() {
                    return Some(m.0.clone());
                }
                if let Some(e) = cause.downcast_ref::<rusqlite::Error>() {
                    return Some(match e.sqlite_error_code() {
                        Some(code) => format!("sqlite {code:?}"),
                        None => "sqlite error".to_string(),
                    });
                }
                cause
                    .downcast_ref::<std::io::Error>()
                    .map(|e| format!("io {:?}", e.kind()))
            })
            .unwrap_or_else(|| "error".to_string());
        format!("{class} [{}]", self.token("diag", &full))
    }

    fn value(&self, v: &Value) -> ValuePreview {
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
        let preview = (!self.values).then(|| {
            let mut p: String = text.chars().take(120).collect();
            if chars > 120 {
                p.push('…');
            }
            p
        });
        ValuePreview {
            kind,
            chars,
            hash: self.salted("value", &text)[..16].to_string(),
            preview,
        }
    }

    fn info(&self) -> RedactionInfo {
        RedactionInfo {
            identifiers: self.identifiers,
            values: self.values,
            diagnostics: self.identifiers,
            note: REDACTION_NOTE,
        }
    }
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
    // Check where the private directory would go before creating anything.
    let scratch_parent = std::env::temp_dir()
        .canonicalize()
        .context("temporary directory")?;
    if let Some(input) = keep_apart.iter().find(|p| scratch_parent.starts_with(p)) {
        return Err(refusal(
            "the temporary directory is inside an input; set TMPDIR elsewhere",
            format!(
                "the temporary directory {} is inside input {}; set TMPDIR elsewhere",
                scratch_parent.display(),
                input.display()
            ),
        ));
    }
    for attempt in 1..=SNAPSHOT_ATTEMPTS {
        let before = fingerprint_db(db_path)?;
        if !before.main.exists {
            return Err(refusal(
                "graph database not found",
                format!("graph database not found: {}", db_path.display()),
            ));
        }
        if before.journal.exists {
            between(attempt);
            continue;
        }
        let dir = tempfile::Builder::new()
            .prefix("scan-audit-")
            .tempdir_in(&scratch_parent)
            .context("create private snapshot directory")?;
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
    let message = format!(
        "the database changed while it was being copied ({SNAPSHOT_ATTEMPTS} attempts); \
         no consistent snapshot, so no report"
    );
    Err(refusal(&message, message.clone()))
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
    read_only_git()
        .arg("-C")
        .arg(root)
        .args(args)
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
        return Err(refusal(
            "the report path already exists; the report is only written to a new file",
            format!(
                "{} already exists; the report is only written to a new file",
                out.display()
            ),
        ));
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
            return Err(refusal(
                "the report must be written outside every input",
                format!(
                    "the report must be written outside every input: {} is inside {}",
                    out.display(),
                    input.display()
                ),
            ));
        }
    }
    Ok(())
}

/// Write the report to a new file outside every input, never replacing
/// anything at `out`: it is written owner-only into a private directory
/// created beside `out`, then hard-linked into place (which fails if
/// anything is already at `out`), and the private directory is removed. The
/// path is checked with [`check_output_path`] first. A failure to remove the
/// private directory is returned, never ignored; `out` itself is never
/// removed.
pub fn write_new_report(out: &Path, db_path: &Path, root: &Path, contents: &str) -> Result<()> {
    let staged = StagedReport::create(out, db_path, root, contents)?;
    let published = staged.publish(out);
    let cleanup = staged.remove();
    match (published, cleanup) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(e), Ok(())) => Err(e),
        (Ok(()), Err(c)) => Err(c.context("the report was published")),
        (Err(e), Err(c)) => Err(e.context(format!("{c:#}"))),
    }
}

/// A report written into a private directory this process created, not yet
/// at its destination.
struct StagedReport {
    dir: PathBuf,
    file: PathBuf,
}

impl StagedReport {
    /// Check `out`, create an owner-only directory beside it and write the
    /// report there owner-only. On failure, whatever this call created is
    /// removed and a removal failure is reported with the error.
    fn create(out: &Path, db_path: &Path, root: &Path, contents: &str) -> Result<Self> {
        check_output_path(out, db_path, root)?;
        let parent = match out.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        let dir = tempfile::Builder::new()
            .prefix(".scan-audit-report-")
            .tempdir_in(parent.canonicalize()?)
            .context("create a private directory beside the report path")?
            .keep();
        let staged = Self {
            file: dir.join("report.json"),
            dir,
        };
        let written = (|| -> Result<()> {
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&staged.file)?;
            file.write_all(contents.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();
        match written {
            Ok(()) => Ok(staged),
            Err(e) => Err(match staged.remove() {
                Ok(()) => e.context("write the staged report"),
                Err(c) => e.context(format!("write the staged report; {c:#}")),
            }),
        }
    }

    /// Link the staged file to `out`. A hard link is created atomically and
    /// fails if anything, a dangling symlink included, is already at `out`.
    fn publish(&self, out: &Path) -> Result<()> {
        match fs::hard_link(&self.file, out) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(refusal(
                "something appeared at the report path; it was left alone",
                format!(
                    "{} appeared after the path was checked; it was left alone",
                    out.display()
                ),
            )),
            Err(e) => Err(anyhow::Error::from(e).context(format!(
                "publish the report at {} (it is only ever linked into place, never renamed over \
                 an existing path)",
                out.display()
            ))),
        }
    }

    /// Remove the staged file and the private directory. Anything else found
    /// in the directory is left, and the directory removal fails.
    fn remove(&self) -> Result<()> {
        let file = match fs::remove_file(&self.file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(anyhow::Error::from(e).context("remove the staged report"))
            }
            _ => Ok(()),
        };
        let dir = fs::remove_dir(&self.dir).map_err(|e| {
            anyhow::Error::from(e).context(format!(
                "remove the private staging directory {}",
                self.dir.display()
            ))
        });
        file.and(dir)
    }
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

    fn compare(&self, after: &InputManifest, redact: &Redactor) -> InputBoundary {
        let mut changed = self.changed(after);
        let unchanged = changed.is_empty();
        changed.truncate(50);
        let changed = changed
            .into_iter()
            .map(|c| match c.split_once(' ') {
                Some((how, path)) => format!("{how} {}", redact.path(path)),
                None => redact.path(&c),
            })
            .collect();
        InputBoundary {
            unchanged,
            entries_checked: self.entries.len(),
            digest_before: self.digest(),
            digest_after: after.digest(),
            changed,
            git_dirs: self
                .git_dirs
                .iter()
                .map(|p| redact.path(&p.display().to_string()))
                .collect(),
            symlinks_leaving_root: self
                .symlinks_leaving_root
                .iter()
                .map(|p| redact.path(p))
                .collect(),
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

/// Everything in a report except the final check, which only exists once
/// the guarded work is over.
struct ReportBody {
    snapshot: SnapshotInfo,
    source: SourceInfo,
    redaction: RedactionInfo,
    scan_error: Option<String>,
    counts: AuditCounts,
    field_changes: Vec<FieldChange>,
    dropped_values: Vec<DroppedValue>,
    removed_records: Vec<RemovedRecord>,
    flagged_missing: Vec<RemovedRecord>,
    older_source_overwrites: Vec<String>,
    recreated_nodes: Vec<String>,
    created_nodes: Vec<String>,
    created_edges: Vec<String>,
    truncated: bool,
}

impl ScanAuditReport {
    fn assemble(check: FinalCheck, body: ReportBody, scanner_warnings_withheld: usize) -> Self {
        ScanAuditReport {
            zero_write: check.zero_write,
            db_unchanged: check.db_unchanged,
            db_before: check.db_before,
            db_after: check.db_after,
            snapshot: body.snapshot,
            input_boundary: check.input_boundary,
            source: body.source,
            redaction: body.redaction,
            evidence_note: EVIDENCE_NOTE,
            scan_error: body.scan_error,
            scanner_warnings_withheld,
            counts: body.counts,
            field_changes: body.field_changes,
            dropped_values: body.dropped_values,
            removed_records: body.removed_records,
            flagged_missing: body.flagged_missing,
            older_source_overwrites: body.older_source_overwrites,
            recreated_nodes: body.recreated_nodes,
            created_nodes: body.created_nodes,
            created_edges: body.created_edges,
            truncated: body.truncated,
        }
    }
}

struct ReportBuilder<'a> {
    sources: SourceResolver,
    redact: &'a Redactor,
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
    fn new(root: &Path, config: &ScanConfig, baseline: &'a Snapshot, redact: &'a Redactor) -> Self {
        Self {
            sources: SourceResolver::new(root, config),
            redact,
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

    /// Provenance of a record, already redacted.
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
        let last_graph_edit = self.baseline.graph_edits.get(node_id);
        let graph_edit_newer_than_source = match (last_graph_edit, source_modified) {
            (Some(edit), Some(modified)) => {
                parse_time(&edit.timestamp).is_some_and(|t| t > modified)
            }
            _ => false,
        };
        Provenance {
            file_path: file_path.as_deref().map(|p| self.redact.path(p)),
            source_state,
            source_modified: source_modified.map(|t| t.to_rfc3339()),
            graph_updated_at: node.map(|n| n.updated_at.clone()),
            last_graph_edit: last_graph_edit.map(|e| self.redact.edit(e)),
            graph_edit_newer_than_source,
        }
    }

    /// `record` is already redacted; `field` is the stored name.
    fn change(
        &mut self,
        record: &str,
        field: &str,
        before: &Value,
        after: &Value,
        prov: Provenance,
    ) {
        let field = self.redact.field(field);
        if prov.graph_edit_newer_than_source {
            self.older_source_overwrites
                .push(format!("{record} {field}"));
        }
        self.field_changes.push(FieldChange {
            record: record.to_string(),
            field,
            before: self.redact.value(before),
            after: self.redact.value(after),
            provenance: prov,
        });
    }

    fn drop_value(&mut self, record: &str, field: &str, before: &Value, prov: Provenance) {
        let field = self.redact.field(field);
        if prov.graph_edit_newer_than_source {
            self.older_source_overwrites
                .push(format!("{record} {field}"));
        }
        self.dropped_values.push(DroppedValue {
            record: record.to_string(),
            field,
            before: self.redact.value(before),
            provenance: prov,
        });
    }

    fn flag_missing(&mut self, record: &str, kind: &str, prov: Provenance) {
        self.counts.flagged_missing += 1;
        if prov.graph_edit_newer_than_source {
            self.older_source_overwrites
                .push(format!("{record} (flagged missing)"));
        }
        self.flagged_missing.push(RemovedRecord {
            record: record.to_string(),
            kind: kind.to_string(),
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
            let record = self.redact.id(id);
            let Some(new) = after.nodes.get(id) else {
                self.counts.nodes_removed += 1;
                let prov = self.provenance(id, None);
                self.remove(&record, &old.kind, prov);
                continue;
            };
            if old.created_at != new.created_at {
                self.counts.nodes_recreated += 1;
                self.recreated_nodes.push(record.clone());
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
                    self.change(&record, field, &a, &b, prov);
                }
            }
            if old.has_embedding && !new.has_embedding {
                self.counts.dropped_values += 1;
                let prov = self.provenance(id, None);
                self.drop_value(&record, "@embedding", &Value::from("<embedding>"), prov);
            }
            self.diff_props(&record, &old.kind, id, &old.properties, &new.properties);
        }
        let mut created: Vec<&String> = after
            .nodes
            .keys()
            .filter(|id| !before.nodes.contains_key(*id))
            .collect();
        created.sort();
        self.counts.nodes_created = created.len();
        self.created_nodes = created.into_iter().map(|id| self.redact.id(id)).collect();

        let mut keys: Vec<&EdgeKey> = before.edges.keys().collect();
        keys.sort();
        for key in keys {
            let record = self.redact.edge(key);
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
                    self.diff_props(&record, "edge", &key.0, &old.properties, &new.properties);
                }
            }
        }
        let mut created: Vec<&EdgeKey> = after
            .edges
            .keys()
            .filter(|k| !before.edges.contains_key(*k))
            .collect();
        created.sort();
        self.counts.edges_created = created.len();
        self.created_edges = created.into_iter().map(|k| self.redact.edge(k)).collect();

        let mut ids: Vec<&String> = before.snippets.keys().collect();
        ids.sort();
        for id in ids {
            let old = &before.snippets[id];
            let record = self.redact.snippet(id);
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

    /// `record` is already redacted; `kind` is the node kind or `edge`.
    fn diff_props(&mut self, record: &str, kind: &str, node_id: &str, old: &Value, new: &Value) {
        match (old.as_object(), new.as_object()) {
            (Some(a), Some(b)) => {
                let mut keys: Vec<&String> = a.keys().collect();
                keys.sort();
                for key in keys {
                    let before = &a[key];
                    match b.get(key) {
                        None => {
                            self.counts.dropped_values += 1;
                            let prov = self.provenance(node_id, None);
                            self.drop_value(record, key, before, prov);
                        }
                        Some(after) if after != before => {
                            self.counts.field_changes += 1;
                            let prov = self.provenance(node_id, None);
                            self.change(record, key, before, after, prov);
                        }
                        _ => {}
                    }
                }
                let mut added: Vec<&String> = b.keys().filter(|k| !a.contains_key(*k)).collect();
                added.sort();
                for key in added {
                    if key == "source_missing" {
                        let prov = self.provenance(node_id, None);
                        self.flag_missing(record, kind, prov);
                    } else {
                        self.counts.values_added += 1;
                    }
                }
            }
            _ if old != new => {
                self.counts.field_changes += 1;
                let prov = self.provenance(node_id, None);
                self.change(record, "@properties", old, new, prov);
            }
            _ => {}
        }
    }

    fn finish(
        mut self,
        snapshot: SnapshotInfo,
        source: SourceInfo,
        scan_error: Option<String>,
        options: &AuditOptions,
    ) -> ReportBody {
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
        ReportBody {
            snapshot,
            source,
            redaction: self.redact.info(),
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
        "outside_root" => "source_outside_root",
        _ => "not_file_backed",
    }
}
