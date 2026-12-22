//! Beacon build approvals through the IntelliGraph runner.
//!
//! Two tools, both behind the Hotel-attested OAuth caller with scope
//! `ig:build.approve` and a root-managed approver allowlist (default deny):
//!
//! - `ig.build.pending.list` (read): the builds waiting in Beacon's incoming
//!   folder, with the sha256 and size this runner computed itself and a
//!   one-time nonce per build. The phone shows these and signs one.
//! - `ig.build.approval.submit` (write): the approval block the phone made
//!   after Face ID. The runner checks it the same way the root verifier
//!   does (format, host, name, its own nonce, file hash and size, time
//!   window, `ssh-keygen -Y verify` against the root-owned signers file),
//!   records it, and writes `incoming/NAME.approval`.
//!
//! The runner never installs anything. `philotic-install-build` (root) runs
//! `philotic-verify-build-approval` on that file again and burns the nonce,
//! so the runner, the Hotel, the Membrane and the graph are transport: none
//! of them can approve a build without a fresh signature from an enrolled
//! approver key. Format and checks: scripts/beacon-build-approval/.

use crate::{Caller, caller_from_trust_for, now_secs, reference};
use anyhow::{Context, Result};
use async_trait::async_trait;
use datasource::controller::{
    CONTRACT_ERROR_MARKER, DatasourceProvider, DatasourceTask, ProviderOutput,
};
use philotic_client::RunnerToolDescriptor;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tracing::{info, warn};

pub const LIST_TOOL: &str = "ig.build.pending.list";
pub const SUBMIT_TOOL: &str = "ig.build.approval.submit";
pub const BUILD_SCOPE: &str = "ig:build.approve";
pub const NAMESPACE: &str = "philotic-build";
pub const PRINCIPAL: &str = "beacon-build-approver";
pub const PAYLOAD_VERSION: &str = "philotic-build-approval/v1";
const BEGIN: &str = "-----BEGIN PHILOTIC BUILD APPROVAL-----";
const END: &str = "-----END PHILOTIC BUILD APPROVAL-----";
const SIG_BEGIN: &str = "-----BEGIN SSH SIGNATURE-----";
const SIG_END: &str = "-----END SSH SIGNATURE-----";
const MAX_BUNDLE: usize = 4096;
const MAX_WINDOW: u64 = 900;
const MAX_SKEW: u64 = 120;
const MAX_LISTED: usize = 50;
/// Largest build the runner will hash. Bigger files are not offered.
const MAX_BUILD_BYTES: u64 = 4 << 30;

pub fn list_descriptor() -> RunnerToolDescriptor {
    RunnerToolDescriptor {
        name: LIST_TOOL.into(),
        version: 1,
        read_only: true,
        description: "List builds waiting for approval on this host: name, sha256 and size as \
                      the host computed them, who uploaded each, and the one-time nonce to sign."
            .into(),
        input_schema: json!({"type": "object", "additionalProperties": false,
            "required": [], "properties": {}}),
    }
}

pub fn submit_descriptor() -> RunnerToolDescriptor {
    RunnerToolDescriptor {
        name: SUBMIT_TOOL.into(),
        version: 1,
        read_only: false,
        description: "Submit a signed build approval block (PHILOTIC BUILD APPROVAL). It is \
                      checked against the build on disk and the enrolled approver keys, then \
                      handed to the host's installer, which checks it again. It works once."
            .into(),
        input_schema: json!({"type": "object", "additionalProperties": false,
            "required": ["approval"],
            "properties": {"approval": {"type": "string", "minLength": 1,
                "maxLength": MAX_BUNDLE}}}),
    }
}

/// Where the runner looks and what it trusts. All paths are set by the
/// operator; none come from a caller.
#[derive(Debug, Clone)]
pub struct BuildApprovalConfig {
    /// Upload folder, e.g. /opt/philotic/releases/incoming.
    pub incoming: PathBuf,
    /// Root-owned OpenSSH allowed-signers file (read-only to the runner).
    pub signers: PathBuf,
    /// This host's approval name, as in /etc/philotic/approval-host.
    pub host: String,
    /// Root-managed JSON allowlist of callers who may list and submit.
    pub approvers: PathBuf,
    /// Runner-owned SQLite file holding requests and approvals.
    pub db: PathBuf,
    /// `ssh-keygen` binary.
    pub ssh_keygen: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Approver {
    subject_ref: String,
    client_id: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproverFile {
    approvers: Vec<Approver>,
}

impl ApproverFile {
    fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .context("read approvers")
            .and_then(|raw| serde_json::from_str(&raw).context("parse approvers"))
            .unwrap_or_else(|err| {
                warn!(
                    event = "ig_build_approval",
                    "approvers unavailable: {err:#}"
                );
                Self::default()
            })
    }

    fn allows(&self, caller: &Caller) -> bool {
        self.approvers
            .iter()
            .any(|a| a.subject_ref == caller.subject_ref && a.client_id == caller.client_id)
    }
}

pub fn is_ident(s: &str) -> bool {
    (1..=128).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'_' || b == b'-')
}

fn is_lower_hex(s: &str, len: usize) -> bool {
    s.len() == len
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The nine signed lines, parsed strictly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub host: String,
    pub name: String,
    pub sha256: String,
    pub size: u64,
    pub uploader: String,
    pub nonce: String,
    pub issued: u64,
    pub expires: u64,
}

/// Splits an approval block into the exact signed payload bytes, the
/// armored signature and the parsed fields. Same normalization as the root
/// verifier: CR removed, each line trimmed, blank lines dropped.
pub fn parse_bundle(text: &str) -> Result<(Vec<u8>, String, Approval), &'static str> {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.trim_matches(|c: char| c.is_ascii_whitespace()))
        .filter(|l| !l.is_empty())
        .collect();
    let mut state = 0;
    let (mut payload, mut sig) = (Vec::new(), Vec::new());
    for line in lines {
        match (state, line) {
            (0, BEGIN) => state = 1,
            (1, SIG_BEGIN) => {
                state = 2;
                sig.push(line);
            }
            (2, SIG_END) => {
                state = 3;
                sig.push(line);
            }
            (3, END) => state = 4,
            (1, _) => payload.push(line),
            (2, _) => sig.push(line),
            _ => return Err("approval block is malformed"),
        }
    }
    if state != 4 {
        return Err("approval block is malformed");
    }
    if payload.len() != 9 {
        return Err("approval must have 9 lines");
    }
    if payload[0] != PAYLOAD_VERSION {
        return Err("unknown approval version");
    }
    let keys = [
        "host", "name", "sha256", "size", "uploader", "nonce", "issued", "expires",
    ];
    let mut values = Vec::with_capacity(keys.len());
    for (key, line) in keys.iter().zip(&payload[1..]) {
        let value = line
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('='))
            .ok_or("approval lines are out of order")?;
        values.push(value);
    }
    let number = |s: &str| -> Result<u64, &'static str> {
        if s.is_empty() || s.len() > 15 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err("bad number");
        }
        s.parse().map_err(|_| "bad number")
    };
    let approval = Approval {
        host: values[0].into(),
        name: values[1].into(),
        sha256: values[2].into(),
        size: number(values[3])?,
        uploader: values[4].into(),
        nonce: values[5].into(),
        issued: number(values[6])?,
        expires: number(values[7])?,
    };
    if !is_ident(&approval.host) || !is_ident(&approval.name) || !is_ident(&approval.uploader) {
        return Err("bad characters");
    }
    if !is_lower_hex(&approval.sha256, 64) {
        return Err("bad sha256");
    }
    if !is_lower_hex(&approval.nonce, 32) {
        return Err("bad nonce");
    }
    let mut bytes = Vec::new();
    for line in &payload {
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
    }
    let mut armored = sig.join("\n");
    armored.push('\n');
    Ok((bytes, armored, approval))
}

/// Time-window rule shared with the root verifier.
pub fn check_window(approval: &Approval, now: u64) -> Result<(), &'static str> {
    if approval.expires <= approval.issued {
        return Err("expiry is not after issue time");
    }
    if approval.expires - approval.issued > MAX_WINDOW {
        return Err("approval window is too long");
    }
    if approval.issued > now + MAX_SKEW {
        return Err("approval was issued in the future");
    }
    if now > approval.expires {
        return Err("approval expired");
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingBuild {
    pub name: String,
    pub sha256: String,
    pub size: u64,
    pub uploader: String,
    pub uploaded_at: u64,
    pub nonce: String,
    pub status: String,
}

pub struct BuildApprovalProvider {
    cfg: BuildApprovalConfig,
    clock: fn() -> u64,
}

impl BuildApprovalProvider {
    pub fn new(cfg: BuildApprovalConfig) -> Self {
        Self {
            cfg,
            clock: now_secs,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    fn open_db(&self) -> Result<rusqlite::Connection> {
        let conn = rusqlite::Connection::open(&self.cfg.db).context("open build approval store")?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS build_requests (
                 name TEXT NOT NULL, sha256 TEXT NOT NULL, size INTEGER NOT NULL,
                 mtime_ns INTEGER NOT NULL, uploader TEXT NOT NULL, uploaded_at INTEGER NOT NULL,
                 nonce TEXT NOT NULL UNIQUE, status TEXT NOT NULL DEFAULT 'pending',
                 first_seen INTEGER NOT NULL, approved_at INTEGER, approval TEXT,
                 PRIMARY KEY (name, sha256));",
        )?;
        Ok(conn)
    }

    /// Builds in the incoming folder, newest first. Hashes a file only when
    /// its size or modification time changed since it was last seen.
    pub fn pending(&self) -> Result<Vec<PendingBuild>> {
        let conn = self.open_db()?;
        let now = (self.clock)();
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&self.cfg.incoming).context("read incoming")? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !is_ident(&name)
                || name.starts_with('.')
                || name.ends_with(".approval")
                || name.ends_with(".sig")
            {
                continue;
            }
            let meta = std::fs::symlink_metadata(entry.path())?;
            if !meta.file_type().is_file() || meta.len() > MAX_BUILD_BYTES {
                continue;
            }
            let mtime_ns = meta.mtime().saturating_mul(1_000_000_000) + meta.mtime_nsec();
            let known: Option<(String, String, String)> = conn
                .query_row(
                    "SELECT sha256, nonce, status FROM build_requests
                     WHERE name = ?1 AND size = ?2 AND mtime_ns = ?3",
                    rusqlite::params![name, meta.len() as i64, mtime_ns],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok();
            let (sha256, nonce, status) = match known {
                Some(row) => row,
                None => {
                    let sha256 = sha256_file(&entry.path())?;
                    let nonce = new_nonce()?;
                    conn.execute(
                        "INSERT INTO build_requests (name, sha256, size, mtime_ns, uploader,
                             uploaded_at, nonce, first_seen)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                         ON CONFLICT (name, sha256) DO UPDATE SET mtime_ns = excluded.mtime_ns",
                        rusqlite::params![
                            name,
                            sha256,
                            meta.len() as i64,
                            mtime_ns,
                            owner_name(meta.uid()),
                            meta.mtime().max(0),
                            nonce,
                            now as i64
                        ],
                    )?;
                    conn.query_row(
                        "SELECT sha256, nonce, status FROM build_requests
                         WHERE name = ?1 AND sha256 = ?2",
                        rusqlite::params![name, sha256],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )?
                }
            };
            let uploader: String = conn.query_row(
                "SELECT uploader FROM build_requests WHERE name = ?1 AND sha256 = ?2",
                rusqlite::params![name, sha256],
                |r| r.get(0),
            )?;
            found.push(PendingBuild {
                name,
                sha256,
                size: meta.len(),
                uploader,
                uploaded_at: meta.mtime().max(0) as u64,
                nonce,
                status,
            });
        }
        found.sort_by(|a, b| b.uploaded_at.cmp(&a.uploaded_at).then(a.name.cmp(&b.name)));
        found.truncate(MAX_LISTED);
        Ok(found)
    }

    fn caller(&self, task: &DatasourceTask, now: u64) -> Option<Caller> {
        let caller = caller_from_trust_for(task.trust.as_ref(), BUILD_SCOPE, now)?;
        ApproverFile::load(&self.cfg.approvers)
            .allows(&caller)
            .then_some(caller)
    }

    pub fn answer(&self, task: &DatasourceTask) -> Result<Value> {
        let now = (self.clock)();
        let tool = task.kind.as_str();
        match tool {
            LIST_TOOL => {
                anyhow::ensure!(
                    task.parameters.as_object().is_some_and(|o| o.is_empty()),
                    "{CONTRACT_ERROR_MARKER} invalid {LIST_TOOL} arguments"
                );
                if self.caller(task, now).is_none() {
                    info!(
                        event = "ig_build_list",
                        outcome = "refused",
                        reason = "caller"
                    );
                    return Ok(json!({"error": "not_allowed"}));
                }
                let builds: Vec<Value> = self
                    .pending()?
                    .into_iter()
                    .map(|b| {
                        json!({"name": b.name, "sha256": b.sha256, "size": b.size,
                        "uploader": b.uploader, "uploaded_at": b.uploaded_at,
                        "nonce": b.nonce, "status": b.status})
                    })
                    .collect();
                info!(
                    event = "ig_build_list",
                    outcome = "ok",
                    count = builds.len()
                );
                Ok(json!({"host": self.cfg.host, "builds": builds}))
            }
            SUBMIT_TOOL => {
                let text = task
                    .parameters
                    .as_object()
                    .filter(|o| o.len() == 1)
                    .and_then(|o| o.get("approval"))
                    .and_then(Value::as_str)
                    .filter(|t| !t.is_empty() && t.len() <= MAX_BUNDLE)
                    .ok_or_else(|| {
                        anyhow::anyhow!("{CONTRACT_ERROR_MARKER} invalid {SUBMIT_TOOL} arguments")
                    })?;
                if self.caller(task, now).is_none() {
                    info!(
                        event = "ig_build_submit",
                        outcome = "refused",
                        reason = "caller"
                    );
                    return Ok(json!({"error": "not_allowed"}));
                }
                Ok(match self.submit(text, now) {
                    Ok(approval) => {
                        info!(event = "ig_build_submit", outcome = "approved",
                            build = %reference(&approval.name));
                        json!({"status": "approved", "name": approval.name,
                            "sha256": approval.sha256, "expires": approval.expires})
                    }
                    Err(reason) => {
                        info!(event = "ig_build_submit", outcome = "refused", reason);
                        json!({"error": "refused", "reason": reason})
                    }
                })
            }
            other => anyhow::bail!("build approval provider does not serve {other}"),
        }
    }

    fn submit(&self, text: &str, now: u64) -> Result<Approval, &'static str> {
        let (payload, armored, approval) = parse_bundle(text)?;
        if approval.host != self.cfg.host {
            return Err("approval is for another host");
        }
        check_window(&approval, now)?;
        let conn = self.open_db().map_err(|_| "approval store unavailable")?;
        let row: Option<(String, i64, String)> = conn
            .query_row(
                "SELECT sha256, size, status FROM build_requests WHERE name = ?1 AND nonce = ?2",
                rusqlite::params![approval.name, approval.nonce],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        let Some((sha256, size, status)) = row else {
            return Err("no pending request with that name and nonce");
        };
        if status != "pending" {
            return Err("that request was already approved");
        }
        if sha256 != approval.sha256 || size as u64 != approval.size {
            return Err("approval does not match the requested build");
        }
        let build = self.cfg.incoming.join(&approval.name);
        let meta = std::fs::symlink_metadata(&build).map_err(|_| "build file missing")?;
        if !meta.file_type().is_file() || meta.len() != approval.size {
            return Err("build size does not match the approval");
        }
        if sha256_file(&build).map_err(|_| "build file unreadable")? != approval.sha256 {
            return Err("build hash does not match the approval");
        }
        self.verify_signature(&payload, &armored)?;
        let approval_path = self
            .cfg
            .incoming
            .join(format!("{}.approval", approval.name));
        write_atomic(&approval_path, text.as_bytes())
            .map_err(|_| "could not hand over the approval")?;
        conn.execute(
            "UPDATE build_requests SET status = 'approved', approved_at = ?1, approval = ?2
             WHERE name = ?3 AND nonce = ?4 AND status = 'pending'",
            rusqlite::params![now as i64, text, approval.name, approval.nonce],
        )
        .map_err(|_| "approval store unavailable")?;
        Ok(approval)
    }

    fn verify_signature(&self, payload: &[u8], armored: &str) -> Result<(), &'static str> {
        let mut sig = tempfile::NamedTempFile::new().map_err(|_| "signature check unavailable")?;
        sig.write_all(armored.as_bytes())
            .map_err(|_| "signature check unavailable")?;
        let mut child = Command::new(&self.cfg.ssh_keygen)
            .args(["-Y", "verify", "-f"])
            .arg(&self.cfg.signers)
            .args(["-I", PRINCIPAL, "-n", NAMESPACE, "-s"])
            .arg(sig.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "signature check unavailable")?;
        child
            .stdin
            .take()
            .ok_or("signature check unavailable")?
            .write_all(payload)
            .map_err(|_| "signature check unavailable")?;
        let status = child.wait().map_err(|_| "signature check unavailable")?;
        if status.success() {
            Ok(())
        } else {
            Err("signature does not verify against an enrolled approver key")
        }
    }
}

fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).context("open build")?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn new_nonce() -> Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .context("read random nonce")?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Login name of a file's owner from /etc/passwd, or `uid-N`.
fn owner_name(uid: u32) -> String {
    std::fs::read_to_string("/etc/passwd")
        .ok()
        .and_then(|passwd| {
            passwd.lines().find_map(|line| {
                let mut fields = line.split(':');
                let name = fields.next()?;
                let id: u32 = fields.nth(1)?.parse().ok()?;
                (id == uid && is_ident(name)).then(|| name.to_owned())
            })
        })
        .unwrap_or_else(|| format!("uid-{uid}"))
}

/// Write to a temp file beside `path`, then rename over it.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("approval.tmp");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o640)
        .open(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(&tmp, path)
}

#[async_trait]
impl DatasourceProvider for BuildApprovalProvider {
    fn id(&self) -> &str {
        "intel-graph-build-approval"
    }

    fn tool_descriptors(&self) -> Vec<RunnerToolDescriptor> {
        vec![list_descriptor(), submit_descriptor()]
    }

    fn supports(&self, task: &DatasourceTask) -> bool {
        matches!(task.kind.as_str(), LIST_TOOL | SUBMIT_TOOL)
    }

    async fn invoke(&self, task: &DatasourceTask) -> Result<ProviderOutput> {
        let provider = BuildApprovalProvider {
            cfg: self.cfg.clone(),
            clock: self.clock,
        };
        let task = task.clone();
        let answer = tokio::task::spawn_blocking(move || provider.answer(&task))
            .await
            .context("ig build approval worker")??;
        Ok(ProviderOutput::ResultSet(answer))
    }
}

#[cfg(test)]
mod tests;
