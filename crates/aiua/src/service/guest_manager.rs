use ansible_mesh_core::domain::GraphDomain;
use ansible_mesh_core::materializer::Materializer;
use anyhow::{Context, Result};
use async_trait::async_trait;
use rusqlite::types::ValueRef;
use std::collections::HashMap;
use std::process::{Command as ProcessCommand, Stdio};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command as TokioCommand;
use tokio::sync::Mutex;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tracing::{error, info, warn};

/// A single stderr line emitted by a guest process.
pub struct GuestStderrLine {
    pub guest_id: String,
    pub line: String,
}

/// Strip ANSI SGR escape sequences (`ESC [ ... <letter>`) from a log line.
/// Guest tracing output carries color codes even when piped, so level-token
/// matching must happen on the stripped text.
fn strip_ansi(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for e in chars.by_ref() {
                    if e.is_ascii_alphabetic() {
                        break;
                    }
                }
                continue;
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// Decide whether a guest STDOUT line is a health signal worth persisting to
/// the heal queue.
///
/// Guests write their tracing logs to stdout, which historically was inherited
/// straight to the hotel's own stdout — so runtime `ERROR` events (external
/// API failures, auth 401s) never reached the self-heal circuit at all; only
/// true stderr (panics, crash output) did. Live gap 2026-07-20: membrane
/// Discord-405s on every reply and Beacon memory-401s were invisible to
/// `phil heal list`.
///
/// Volume control: only `ERROR`-level events are forwarded, plus `WARN`-level
/// events that carry an auth/API-failure marker (a 401 on the memory path is
/// logged at WARN but is a real standing fault). Everything else stays
/// log-only. Downstream `push_error` collapses near-identical lines within
/// its flood window, so a hot error loop cannot swamp the queue.
fn stdout_line_is_health_signal(line: &str) -> bool {
    let stripped = strip_ansi(line);
    if stripped.contains(" ERROR ") {
        return true;
    }
    if stripped.contains(" WARN ") {
        let lower = stripped.to_lowercase();
        return lower.contains("unauthorized")
            || lower.contains("permission denied")
            || lower.contains("forbidden")
            || lower.contains("api error")
            || lower.contains("api key");
    }
    false
}

/// A Universal Materializer backed by the local OS Process space.
pub struct LocalProcessMaterializer {
    native_runtime: Option<Arc<super::native_authority::runtime::Runtime>>,
    protected_children: HashMap<String, super::protected_local_guest::ProtectedLocalGuest>,
    children: HashMap<String, tokio::process::Child>,
    /// Guests spawned with `"process_group": true`: their process group id
    /// and stop grace. Kept apart from `children` so a group whose leader
    /// already died can still be swept before the guest is respawned.
    process_groups: HashMap<String, GuestProcessGroup>,
    db_path: String,
    hotel_socket: Option<String>,
    stderr_tx: Option<mpsc::Sender<GuestStderrLine>>,
}

/// Default time a process-group guest gets between SIGTERM and SIGKILL.
const DEFAULT_GROUP_STOP_GRACE_MS: u64 = 5_000;
/// Upper bound on a configured stop grace, so a typo can't stall reclaim.
const MAX_GROUP_STOP_GRACE_MS: u64 = 60_000;
/// After SIGKILL, how long to wait for the group to drain before reporting
/// survivors.
const GROUP_KILL_SETTLE_MS: u64 = 1_000;

#[derive(Clone, Copy, Debug)]
struct GuestProcessGroup {
    pgid: i32,
    stop_grace: std::time::Duration,
}

/// Opt-in process-group supervision read from a guest's `config_json`:
/// `"process_group": true` and an optional `"stop_grace_ms"`.
fn guest_process_group_grace(config_json: &serde_json::Value) -> Option<std::time::Duration> {
    if !config_json
        .get("process_group")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return None;
    }
    let ms = config_json
        .get("stop_grace_ms")
        .and_then(|v| v.as_u64())
        .unwrap_or(DEFAULT_GROUP_STOP_GRACE_MS)
        .min(MAX_GROUP_STOP_GRACE_MS);
    Some(std::time::Duration::from_millis(ms))
}

/// Outcome of retiring a guest's process group.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum GroupRetirement {
    /// Every member exited within the stop grace after SIGTERM.
    Graceful,
    /// The grace ran out; SIGKILL emptied the group.
    Killed,
    /// Members were still alive after SIGKILL and the settle window.
    Survivors(Vec<u32>),
}

/// Live (non-zombie) members of a process group. `kill(-pgid, 0)` answers
/// "is anything in the group" cheaply; zombies count there, so a non-empty
/// answer is confirmed against `ps`, which both Linux and macOS support with
/// these flags.
fn live_group_members(pgid: i32) -> Vec<u32> {
    if pgid <= 1 {
        return Vec::new();
    }
    // SAFETY: signal 0 only checks for existence and permission.
    let rc = unsafe { libc::kill(-pgid, 0) };
    if rc != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
        return Vec::new();
    }
    let Ok(output) = ProcessCommand::new("ps")
        .args(["-A", "-o", "pid=,pgid=,stat="])
        .stderr(Stdio::null())
        .output()
    else {
        // Can't list: be honest that the group is not proven empty.
        return vec![0];
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let pid = cols.next()?.parse::<u32>().ok()?;
            let group = cols.next()?.parse::<i32>().ok()?;
            let stat = cols.next().unwrap_or("");
            (group == pgid && !stat.starts_with('Z')).then_some(pid)
        })
        .collect()
}

fn signal_group(pgid: i32, signal: i32) {
    if pgid > 1 {
        // SAFETY: a negative pid addresses the process group; pgid > 1 keeps
        // this away from 0 (our own group) and -1 (every process).
        unsafe {
            libc::kill(-pgid, signal);
        }
    }
}

/// Stop a whole process group: SIGTERM, wait up to `grace` for it to empty
/// (reaping the leader if we still hold it), then SIGKILL and verify. This is
/// the descendant-retirement step a PID-only kill misses: a guest that
/// spawned helpers (git, mempalace, a shell pipeline) leaves them running
/// when only its own PID is killed.
async fn retire_process_group(
    group: GuestProcessGroup,
    mut leader: Option<&mut tokio::process::Child>,
) -> GroupRetirement {
    let pgid = group.pgid;
    signal_group(pgid, libc::SIGTERM);
    let deadline = tokio::time::Instant::now() + group.stop_grace;
    loop {
        if let Some(child) = leader.as_deref_mut() {
            let _ = child.try_wait();
        }
        if live_group_members(pgid).is_empty() {
            if let Some(child) = leader.as_deref_mut() {
                let _ = child.wait().await;
            }
            return GroupRetirement::Graceful;
        }
        if tokio::time::Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    signal_group(pgid, libc::SIGKILL);
    if let Some(child) = leader.as_deref_mut() {
        let _ = child.start_kill();
        let _ = child.wait().await;
    }
    let settle =
        tokio::time::Instant::now() + std::time::Duration::from_millis(GROUP_KILL_SETTLE_MS);
    loop {
        let members = live_group_members(pgid);
        if members.is_empty() {
            return GroupRetirement::Killed;
        }
        if tokio::time::Instant::now() >= settle {
            return GroupRetirement::Survivors(members);
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

fn log_group_retirement(guest_id: &str, pgid: i32, outcome: &GroupRetirement) {
    match outcome {
        GroupRetirement::Graceful => info!(
            "Retired process group {} for Guest [{}] gracefully after SIGTERM.",
            pgid, guest_id
        ),
        GroupRetirement::Killed => warn!(
            "Process group {} for Guest [{}] outlived its stop grace; SIGKILL emptied it.",
            pgid, guest_id
        ),
        GroupRetirement::Survivors(pids) => error!(
            "Process group {} for Guest [{}] still has live members after SIGKILL: {:?}",
            pgid, guest_id, pids
        ),
    }
}

impl LocalProcessMaterializer {
    pub fn new(db_path: impl Into<String>) -> Self {
        Self {
            native_runtime: None,
            protected_children: HashMap::new(),
            children: HashMap::new(),
            process_groups: HashMap::new(),
            db_path: db_path.into(),
            hotel_socket: None,
            stderr_tx: None,
        }
    }
    pub fn with_native_authority(
        mut self,
        runtime: Arc<super::native_authority::runtime::Runtime>,
    ) -> Self {
        self.native_runtime = Some(runtime);
        self
    }

    /// Supply the hotel's IPC socket path so all spawned guests receive
    /// PHILOTIC_HOTEL_SOCKET even when the hotel process itself wasn't started
    /// with that env var set.
    pub fn with_hotel_socket(mut self, socket: impl Into<String>) -> Self {
        self.hotel_socket = Some(socket.into());
        self
    }

    /// Attach a channel through which guest stderr lines are forwarded for
    /// storage in the heal_queue table. Must be called before guests spawn.
    pub fn with_stderr_sink(mut self, tx: mpsc::Sender<GuestStderrLine>) -> Self {
        self.stderr_tx = Some(tx);
        self
    }

    fn pid_exists(pid: u32) -> bool {
        // `kill -0` can report EPERM under some macOS execution contexts even for
        // processes we can still see and manage. `ps` gives us a stable liveness
        // check for the supervisor without false "guest is dead" results.
        ProcessCommand::new("ps")
            .arg("-p")
            .arg(pid.to_string())
            .arg("-o")
            .arg("stat=")
            .stderr(Stdio::null())
            .output()
            .map(|output| {
                if !output.status.success() {
                    return false;
                }
                let stat = String::from_utf8_lossy(&output.stdout).trim().to_string();
                !stat.is_empty() && !stat.starts_with('Z')
            })
            .unwrap_or(false)
    }

    fn terminate_pid(pid: u32) -> bool {
        if pid <= 1 {
            return false;
        }
        ProcessCommand::new("/bin/kill")
            .arg("-9")
            .arg(pid.to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false)
    }

    fn parse_pid_value(value: ValueRef<'_>) -> Option<u32> {
        match value {
            ValueRef::Integer(pid) => u32::try_from(pid).ok(),
            ValueRef::Text(text) => std::str::from_utf8(text).ok()?.parse::<u32>().ok(),
            _ => None,
        }
    }
}

/// Environment variables a guest may inherit from the hotel process.
/// Everything else is dropped by [`apply_guest_spawn_env`]. Secrets that
/// live in the hotel `EnvironmentFile` are intentionally absent.
const GUEST_INHERITED_ENV: &[&str] = &[
    "PATH",
    "HOME",
    "USER",
    "LOGNAME",
    "SHELL",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TZ",
    "TMPDIR",
    "RUST_LOG",
    "PHILOTIC_BIN_DIR",
    "PHILOTIC_HOTEL_SOCKET",
    "PHILOTIC_HOTEL_PORT",
    "PHILOTIC_PROFILE",
    "PHILOTIC_NODE_ID",
    "PHILOTIC_GRAPH_DB_PATH",
    "PHILOTIC_GRAPH_DATABASE_DIR",
    "PHILOTIC_GRAPH_PROVIDER",
    "PHILOTIC_LIFE_GRAPH_RUNNER_HOME_NODE",
    "PHILOTIC_REMOTE_LIFE_GRAPH_RUNNER_NODE",
    "PHILOTIC_MEMGRAPH_URI",
    "PHILOTIC_MEMGRAPH_USER",
    "PHILOTIC_MEMGRAPH_DB",
    "PHILOTIC_TABLE_DB",
    "PHILOTIC_ENABLE_RUST_AUTH",
    "PHILOTIC_ENABLE_RUST_DISPATCHER",
    "PHILOTIC_ENABLE_RUST_TASK_LIFECYCLE",
    "PHILOTIC_DREAM_SWEEP_ENABLED",
    "PHILOTIC_MEMORY_SLEEP_MUTATE",
    "PHILOTIC_MEMORY_HYGIENE_ENABLED",
    "PHILOTIC_SHADOW_DECISIONS",
    "PHILOTIC_HEAL_DECISIONS_FALLBACK",
    "PHILOTIC_DECISION_TRACE_DB",
    "PHILOTIC_ONNX_SIDECAR_ADDR",
];

/// Never copied from the hotel environment and never accepted from a guest
/// config `env` map. `PHILOTIC_MEMGRAPH_PASSWORD` is not in this list: the
/// hotel copies it into specific guest configs on purpose, but it is also
/// not on [`GUEST_INHERITED_ENV`], so other guests do not inherit it.
const GUEST_ENV_NEVER: &[&str] = &[
    "PHILOTIC_VAULT_MASTER_KEY",
    "LISTEN_FDS",
    "LISTEN_PID",
    "LISTEN_FDNAMES",
];

pub(crate) fn guest_env_never(key: &str) -> bool {
    GUEST_ENV_NEVER.iter().any(|denied| *denied == key)
}

/// Clear the inherited environment, copy the allowlist, then apply the guest
/// config map. The vault master key cannot be reintroduced by config.
pub(crate) fn apply_guest_spawn_env(command: &mut TokioCommand, config_json: &serde_json::Value) {
    command.env_clear();
    for key in GUEST_INHERITED_ENV {
        if guest_env_never(key) {
            continue;
        }
        if let Ok(value) = std::env::var(key) {
            command.env(key, value);
        }
    }
    if let Some(env_obj) = config_json.get("env").and_then(|e| e.as_object()) {
        for (key, value) in env_obj {
            if guest_env_never(key) {
                continue;
            }
            if let Some(value) = value.as_str() {
                command.env(key, value);
            }
        }
    }
}

/// philotic-web needs the vault key and must not receive it as an environment
/// variable. When the hotel was started under systemd LoadCredential, pass
/// only `CREDENTIALS_DIRECTORY`. Otherwise write the hotel's key to a mode-0400
/// file and pass that path. Other guests get neither.
fn hand_philotic_web_vault_key(command: &mut TokioCommand, resolved_cmd: &str) -> Result<()> {
    let name = std::path::Path::new(resolved_cmd)
        .file_name()
        .and_then(|name| name.to_str());
    if name != Some("philotic-web") {
        return Ok(());
    }
    // The separate systemd unit receives the key through its own
    // LoadCredential= directory, which the hotel uid cannot read.
    if std::env::var("PHILOTIC_WEB_SEPARATE_UNIT").as_deref() == Ok("1") {
        return Ok(());
    }
    if let Some(dir) = std::env::var_os("CREDENTIALS_DIRECTORY") {
        let path = std::path::PathBuf::from(&dir).join("philotic-vault-master-key");
        if path.is_file() {
            command.env("CREDENTIALS_DIRECTORY", dir);
            return Ok(());
        }
    }
    if std::env::var("PHILOTIC_WEB_VAULT_KEY_FILE_HANDOFF").as_deref() == Ok("0") {
        return Ok(());
    }
    let Ok(raw) = std::env::var("PHILOTIC_VAULT_MASTER_KEY") else {
        return Ok(());
    };
    let raw = zeroize::Zeroizing::new(raw);
    let raw = raw.trim();
    if raw.is_empty() || raw.contains('\n') || raw.contains('\0') {
        return Ok(());
    }
    let path = web_vault_key_file()?;
    write_mode_0400(&path, raw)
        .with_context(|| format!("write philotic-web vault key file {}", path.display()))?;
    command.env("PHILOTIC_VAULT_MASTER_KEY_FILE", &path);
    Ok(())
}

fn philotic_web_separate_unit() -> bool {
    std::env::var("PHILOTIC_WEB_SEPARATE_UNIT").as_deref() == Ok("1")
}

fn config_is_philotic_web(config: &serde_json::Value) -> bool {
    config
        .get("command")
        .and_then(|value| value.as_str())
        .and_then(|cmd| std::path::Path::new(cmd).file_name())
        .and_then(|name| name.to_str())
        == Some("philotic-web")
}

fn web_vault_key_file() -> Result<std::path::PathBuf> {
    if let Ok(path) = std::env::var("PHILOTIC_WEB_VAULT_KEY_FILE") {
        if !path.is_empty() {
            return Ok(std::path::PathBuf::from(path));
        }
    }
    let dir = if let Ok(dir) = std::env::var("PHILOTIC_WEB_VAULT_KEY_DIR") {
        std::path::PathBuf::from(dir)
    } else if let Ok(dir) = std::env::var("RUNTIME_DIRECTORY") {
        std::path::PathBuf::from(dir)
    } else if std::path::Path::new("/run/philotic").is_dir() {
        std::path::PathBuf::from("/run/philotic")
    } else {
        std::env::temp_dir().join(format!("philotic-web-vault-{}", unsafe { libc::geteuid() }))
    };
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&dir)?.permissions();
        perms.set_mode(0o700);
        std::fs::set_permissions(&dir, perms)?;
    }
    Ok(dir.join("philotic-web-vault-master-key"))
}

fn write_mode_0400(path: &std::path::Path, contents: &str) -> Result<()> {
    use std::io::Write;
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            anyhow::bail!("refusing to write through a symlink");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = meta.permissions();
            perms.set_mode(0o600);
            std::fs::set_permissions(path, perms)?;
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o400)
            .open(path)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        use std::os::unix::fs::PermissionsExt;
        let mut perms = file.metadata()?.permissions();
        perms.set_mode(0o400);
        std::fs::set_permissions(path, perms)?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, contents)?;
    }
    Ok(())
}

#[async_trait::async_trait]
impl Materializer for LocalProcessMaterializer {
    async fn spawn_guest(
        &mut self,
        guest_id: &str,
        config_json: &serde_json::Value,
    ) -> Result<String> {
        if let Some(child) = self.protected_children.get(guest_id) {
            anyhow::ensure!(child.exited().await?, "protected child already live");
        }
        self.protected_children.remove(guest_id);
        let tracked_child_is_live = if let Some(child) = self.children.get_mut(guest_id) {
            child.try_wait()?.is_none()
        } else {
            false
        };
        if tracked_child_is_live {
            anyhow::bail!(
                "Refusing to spawn duplicate OS child for guest '{}': a tracked child is still live",
                guest_id
            );
        }
        self.children.remove(guest_id);
        // A process-group guest whose leader already died can leave helpers
        // behind in its group. Retire them before starting a replacement, so
        // a respawn never runs next to its predecessor's descendants.
        if let Some(stale) = self.process_groups.remove(guest_id) {
            let outcome = retire_process_group(stale, None).await;
            log_group_retirement(guest_id, stale.pgid, &outcome);
        }

        if let Some(cmd) = config_json.get("command").and_then(|c| c.as_str()) {
            // Resolve binary path: if PHILOTIC_BIN_DIR is set and the command is not
            // already absolute, prepend the bin dir. Falls back to PATH in dev mode.
            let resolved_cmd = if std::path::Path::new(cmd).is_absolute() {
                cmd.to_string()
            } else if let Ok(bin_dir) = std::env::var("PHILOTIC_BIN_DIR") {
                format!("{}/{}", bin_dir.trim_end_matches('/'), cmd)
            } else {
                cmd.to_string()
            };
            let mut command = TokioCommand::new(&resolved_cmd);
            if let Some(args) = config_json.get("args").and_then(|a| a.as_array()) {
                for arg in args {
                    if let Some(s) = arg.as_str() {
                        command.arg(s);
                    }
                }
            }
            apply_guest_spawn_env(&mut command, config_json);
            hand_philotic_web_vault_key(&mut command, &resolved_cmd)?;
            // Always override with hotel's own socket path.  Prefer the value
            // supplied at construction time; fall back to the process env (for
            // cases where the hotel was started with the var already set).
            let socket_override = self
                .hotel_socket
                .as_deref()
                .filter(|s| !s.is_empty())
                .map(|s| s.to_string())
                .or_else(|| {
                    std::env::var("PHILOTIC_HOTEL_SOCKET")
                        .ok()
                        .filter(|s| !s.trim().is_empty())
                });
            if let Some(socket) = socket_override {
                command.env("PHILOTIC_HOTEL_SOCKET", socket.trim());
            }

            command.stderr(std::process::Stdio::piped());
            command.stdout(std::process::Stdio::piped());

            let protected = if let Some(runtime) = &self.native_runtime {
                if runtime.selected(guest_id) {
                    Some(runtime.prepare(guest_id, config_json, &mut command)?)
                } else {
                    None
                }
            } else {
                None
            };

            // Protected (native-authority) guests keep their own lifecycle;
            // process-group supervision applies to ordinary children only.
            let group_grace = if protected.is_none() {
                guest_process_group_grace(config_json)
            } else {
                None
            };
            if group_grace.is_some() {
                command.process_group(0);
            }

            let mut child = command.spawn().with_context(|| {
                format!(
                    "Failed to spawn OS child process for guest '{}' using command '{}'",
                    guest_id, resolved_cmd
                )
            })?;
            let child_pid = child.id().unwrap_or(0);

            // Take stderr BEFORE moving child into the map.
            if let Some(stderr) = child.stderr.take() {
                let gid = guest_id.to_string();
                let tx = self.stderr_tx.clone();
                tokio::spawn(async move {
                    let mut lines = BufReader::new(stderr).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        warn!(guest_id = %gid, "stderr: {}", line);
                        if let Some(ref tx) = tx {
                            let _ = tx.try_send(GuestStderrLine {
                                guest_id: gid.clone(),
                                line,
                            });
                        }
                    }
                });
            }

            // Guest stdout: pass every line through to the hotel's stdout
            // verbatim (preserving the historical inherit behavior journald /
            // launchd log files rely on), and additionally forward ERROR-level
            // tracing events into the heal queue — guests log runtime faults
            // to STDOUT, so without this tap the self-heal circuit only ever
            // saw crash-time stderr (see stdout_line_is_health_signal).
            if let Some(stdout) = child.stdout.take() {
                let gid = guest_id.to_string();
                let tx = self.stderr_tx.clone();
                tokio::spawn(async move {
                    use std::io::Write;
                    let mut lines = BufReader::new(stdout).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        {
                            let mut out = std::io::stdout().lock();
                            let _ = writeln!(out, "{line}");
                        }
                        if let Some(ref tx) = tx {
                            if stdout_line_is_health_signal(&line) {
                                let _ = tx.try_send(GuestStderrLine {
                                    guest_id: gid.clone(),
                                    line,
                                });
                            }
                        }
                    }
                });
            }

            if let Some(principal) = protected {
                let runtime = self.native_runtime.as_ref().unwrap();
                let protected = super::protected_local_guest::ProtectedLocalGuest::adopt(
                    child,
                    runtime.launches.clone(),
                    guest_id,
                    unsafe { libc::geteuid() },
                    principal,
                )?
                .with_native_authority(runtime.authority.clone())?;
                self.protected_children.insert(guest_id.into(), protected);
            } else {
                if let (Some(stop_grace), Ok(pgid)) = (group_grace, i32::try_from(child_pid)) {
                    if pgid > 1 {
                        self.process_groups
                            .insert(guest_id.to_string(), GuestProcessGroup { pgid, stop_grace });
                    }
                }
                self.children.insert(guest_id.to_string(), child);
            }

            Ok(child_pid.to_string())
        } else {
            anyhow::bail!("Invalid config_json for Local OS Materializer. Missing 'command'.");
        }
    }

    async fn reclaim_guest(&mut self, guest_id: &str) -> Result<()> {
        if let Some(child) = self.protected_children.remove(guest_id) {
            child.stop().await?;
            return Ok(());
        }
        anyhow::ensure!(
            !self
                .native_runtime
                .as_ref()
                .is_some_and(|r| r.selected(guest_id)),
            "no owned protected child; refusing PID fallback"
        );
        if let Some(group) = self.process_groups.remove(guest_id) {
            let mut child = self.children.remove(guest_id);
            let outcome = retire_process_group(group, child.as_mut()).await;
            log_group_retirement(guest_id, group.pgid, &outcome);
            return Ok(());
        }
        if let Some(mut child) = self.children.remove(guest_id) {
            let pid = child.id().unwrap_or(0);
            match child.start_kill() {
                Ok(()) => info!(
                    "Forcefully retired tracked OS Process PID {} for Guest [{}].",
                    pid, guest_id
                ),
                Err(e) => warn!(
                    "Failed to start termination for tracked Guest [{}] PID {}: {}",
                    guest_id, pid, e
                ),
            }
            let _ = child.wait().await;
            return Ok(());
        }

        // NOTE: In the trait-abstracted world, the GuestManager passes the PID
        // to reclaim_guest. For now, LocalProcessMaterializer opens a throwaway
        // connection for backwards compatibility until the caller is fully refactored.
        if let Ok(local_graph) = crate::graph::ContextGraph::open(&self.db_path) {
            let conn = local_graph.conn.lock().unwrap();
            let mut stmt =
                conn.prepare("SELECT active_pid FROM materialized_guests WHERE guest_id = ?")?;
            let mut rows = stmt.query(rusqlite::params![guest_id])?;
            if let Some(row) = rows.next()? {
                if let Some(pid) = Self::parse_pid_value(row.get_ref(0)?) {
                    if Self::pid_exists(pid) {
                        if Self::terminate_pid(pid) {
                            info!(
                                "Forcefully retired OS Process PID {} for Guest [{}].",
                                pid, guest_id
                            );
                        } else {
                            warn!(
                                "Failed to forcefully retire OS Process PID {} for Guest [{}].",
                                pid, guest_id
                            );
                        }
                    }
                }
            }
        }
        Ok(())
    }

    async fn reclaim_untracked(&mut self, guest_id: &str, active_id: &str) -> Result<()> {
        anyhow::ensure!(
            !self.protected_children.contains_key(guest_id)
                && !self
                    .native_runtime
                    .as_ref()
                    .is_some_and(|r| r.selected(guest_id)),
            "protected identity refuses untracked retirement"
        );
        if let Ok(pid) = active_id.parse::<u32>() {
            if Self::pid_exists(pid) {
                Self::terminate_pid(pid);
            }
        }
        Ok(())
    }

    async fn check_status(&mut self, guest_id: &str, active_id: &str) -> Result<bool> {
        if self
            .native_runtime
            .as_ref()
            .is_some_and(|r| r.selected(guest_id) && !r.healthy())
        {
            anyhow::bail!("native coordinator failed; protected guest readiness denied");
        }
        if let Some(child) = self.protected_children.get(guest_id) {
            return Ok(!child.exited().await?);
        }
        if self
            .native_runtime
            .as_ref()
            .is_some_and(|r| r.selected(guest_id))
        {
            return Ok(false);
        }
        if let Some(child) = self.children.get_mut(guest_id) {
            match child
                .try_wait()
                .context("Failed to query tracked child status")?
            {
                None => return Ok(true),
                Some(status) => {
                    warn!(
                        "Tracked Guest [{}] OS Process (PID: {}) has exited with status: {}",
                        guest_id, active_id, status
                    );
                }
            }
            self.children.remove(guest_id);
            return Ok(false);
        }

        if let Ok(pid) = active_id.parse::<u32>() {
            Ok(Self::pid_exists(pid))
        } else {
            warn!(
                "Invalid PID string '{}' for Guest [{}]",
                active_id, guest_id
            );
            Ok(false)
        }
    }
}

// ── Heal-the-healer: dispatcher heartbeat watchdog (S2) ────────────────────
//
// The doctor check (`crates/philotic-web/src/doctor.rs::HealDispatcherStaleness`,
// #214) already *displays* a stale `heal_dispatcher.last_cycle_at` heartbeat
// offline. This closes the loop with live enforcement: a PID-alive-but-wedged
// heal-dispatcher (a hung classifier, blocked IPC — PID-liveness alone can't
// see it) gets restarted through the SAME respawn budget every other
// supervisor/heal restart draws down, never a parallel mechanism.

/// Role name the heal-dispatcher guest is materialized under (see
/// `crates/aiua/src/main.rs`, `GuestRecord { role: "heal-dispatcher", .. }`).
pub(crate) const HEAL_DISPATCHER_ROLE: &str = "heal-dispatcher";

/// Hotel config key the heal-dispatcher stamps at the end of each poll cycle.
/// MUST match `HEARTBEAT_KEY` in `crates/heal-dispatcher/src/main.rs` and
/// `HEAL_DISPATCHER_HEARTBEAT_KEY` in `crates/philotic-web/src/doctor.rs` —
/// this constant is the live-enforcement half of the same integration
/// contract doctor only reads offline.
pub(crate) const HEAL_DISPATCHER_HEARTBEAT_KEY: &str = "heal_dispatcher.last_cycle_at";

/// Mirrors heal-dispatcher's `POLL_INTERVAL_SECS`. Duplicated (not shared via
/// a common crate) for the same reason doctor.rs duplicates it: heal-dispatcher
/// ships bin-only.
pub(crate) const HEAL_DISPATCHER_POLL_INTERVAL_SECS: u64 = 30;

/// Heartbeat older than 3x the poll interval (or, for an absent heartbeat,
/// that long since we first observed the current PID) ⇒ treat the dispatcher
/// as wedged. Matches doctor's `HEAL_DISPATCHER_STALE_SECS` so live
/// enforcement and offline visibility always agree on the same threshold.
pub(crate) const HEAL_DISPATCHER_STALE_SECS: u64 = 3 * HEAL_DISPATCHER_POLL_INTERVAL_SECS;

/// Parse a stored heartbeat config value into epoch seconds. Mirrors
/// `philotic_web::doctor::parse_epoch_secs` (JSON number, JSON string, or a
/// bare integer); returns `None` on anything else so an unreadable value
/// degrades to "treat like absent" instead of panicking or reading false-fresh.
pub(crate) fn parse_heartbeat_epoch_secs(value_json: &str) -> Option<i64> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(value_json) {
        if let Some(n) = v.as_i64() {
            return Some(n);
        }
        if let Some(f) = v.as_f64() {
            return Some(f as i64);
        }
        if let Some(s) = v.as_str() {
            if let Ok(n) = s.trim().parse::<i64>() {
                return Some(n);
            }
        }
    }
    value_json.trim().parse::<i64>().ok()
}

/// Pure decision: given the dispatcher's last-read heartbeat (epoch seconds,
/// if any), when we first observed its current PID, and the current time —
/// is it wedged?
///
/// - A present, past-or-present heartbeat is stale once its age exceeds
///   [`HEAL_DISPATCHER_STALE_SECS`].
/// - A present but FUTURE heartbeat (clock skew, or a seconds/millis unit
///   mismatch with the writer) is never treated as stale here: an untrustworthy
///   timestamp must not drive a spurious restart. Doctor surfaces the mismatch
///   itself (as a Warning finding); this watchdog just declines to act on it.
/// - An absent heartbeat (an older dispatcher build, or one that has never
///   completed a first cycle) is judged against how long we've observed the
///   current PID, so a dispatcher wedged before its first cycle still gets
///   caught instead of running unchecked forever — bounded by the same
///   threshold, giving every fresh spawn one full grace window.
pub(crate) fn dispatcher_heartbeat_is_stale(
    heartbeat_epoch: Option<i64>,
    pid_first_seen_epoch: u64,
    now: u64,
) -> bool {
    match heartbeat_epoch {
        Some(ts) if ts >= 0 && (ts as u64) <= now => {
            now.saturating_sub(ts as u64) > HEAL_DISPATCHER_STALE_SECS
        }
        Some(_future_or_negative) => false,
        None => now.saturating_sub(pid_first_seen_epoch) > HEAL_DISPATCHER_STALE_SECS,
    }
}

/// Maximum supervisor respawns per guest within [`RESPAWN_BUDGET_WINDOW_SECS`].
pub(crate) const RESPAWN_BUDGET_MAX: usize = 5;
/// Sliding flap-protection window (seconds). Also the cool-down after a breach:
/// the budget resets only after a clean window with no respawn attempts.
pub(crate) const RESPAWN_BUDGET_WINDOW_SECS: u64 = 600;

/// Verdict returned to a heal-triggered restart caller after consulting the
/// shared respawn budget. `Denied` covers both a just-breached budget and one
/// still in cool-down; only the *transition* to breach marks/alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealRestartVerdict {
    /// Budget permits this restart; the attempt has been recorded.
    Allowed,
    /// Budget exhausted — the caller must SKIP the restart (no kill, no respawn).
    Denied,
}

/// Outcome of asking the respawn budget whether a guest may be respawned now.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RespawnDecision {
    /// Respawn permitted; the attempt has been recorded against the budget.
    /// `resumed` is true when this is the first attempt after a breach cooled down.
    Allowed { resumed: bool },
    /// This call breached the budget — caller should mark the guest and alert once.
    JustExhausted,
    /// Budget already breached and the clean-window cool-down has not elapsed.
    StillExhausted,
}

#[derive(Default)]
struct GuestRespawnLedger {
    /// Unix-epoch seconds of respawn attempts inside the sliding window.
    attempts: Vec<u64>,
    /// Set when the budget was breached; cleared after a clean window elapses.
    exhausted_at: Option<u64>,
}

/// Per-guest flap protection: at most [`RESPAWN_BUDGET_MAX`] respawns per
/// [`RESPAWN_BUDGET_WINDOW_SECS`] sliding window. On breach the guest is not
/// respawned again until a full clean window has elapsed since the breach.
/// Timestamps are injected so tests can drive a fake clock.
pub(crate) struct RespawnBudget {
    ledgers: std::sync::Mutex<HashMap<String, GuestRespawnLedger>>,
}

impl RespawnBudget {
    pub(crate) fn new() -> Self {
        Self {
            ledgers: std::sync::Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn check(&self, guest_id: &str, now: u64) -> RespawnDecision {
        let mut ledgers = self.ledgers.lock().unwrap();
        let ledger = ledgers.entry(guest_id.to_string()).or_default();

        let mut resumed = false;
        if let Some(exhausted_at) = ledger.exhausted_at {
            if now.saturating_sub(exhausted_at) < RESPAWN_BUDGET_WINDOW_SECS {
                return RespawnDecision::StillExhausted;
            }
            // A clean window has elapsed since the breach — reset the budget.
            ledger.attempts.clear();
            ledger.exhausted_at = None;
            resumed = true;
        }

        ledger
            .attempts
            .retain(|t| now.saturating_sub(*t) < RESPAWN_BUDGET_WINDOW_SECS);
        if ledger.attempts.len() >= RESPAWN_BUDGET_MAX {
            ledger.exhausted_at = Some(now);
            return RespawnDecision::JustExhausted;
        }
        ledger.attempts.push(now);
        RespawnDecision::Allowed { resumed }
    }
}

fn epoch_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// A centralized orchestrator for materializing and dematerializing Guests via a plugin Materializer interface.
pub struct GuestManager {
    hotel_name: String,
    graph: Arc<GraphDomain>,
    materializer: Arc<Mutex<Box<dyn Materializer>>>,
    respawn_budget: RespawnBudget,
    heal_queue: Option<Arc<dyn ansible_mesh_core::heal_queue::HealQueueStorage>>,
    /// In-memory `guest_id -> (last observed pid, first-seen epoch)` for the
    /// heal-dispatcher heartbeat watchdog (S2). Not persisted: a hotel
    /// restart re-observes the current PID fresh on the next tick, which
    /// simply grants one more grace window — acceptable, since the failure
    /// this guards against (a wedged-but-alive dispatcher) can't survive a
    /// hotel restart anyway.
    dispatcher_pid_tracking: std::sync::Mutex<HashMap<String, (String, u64)>>,
}

#[async_trait]
pub trait GuestMaterializationRequester: Send + Sync {
    async fn ensure_guest_active(&self, guest_id: &str) -> Result<bool>;
    async fn restart_guest(&self, guest_id: &str) -> Result<bool>;

    /// Consult the shared respawn budget before a heal-dispatcher-triggered
    /// restart. Records the attempt against the same budget the supervisor uses,
    /// and on breach marks the guest exhausted (heal entry + graph marker) exactly
    /// once. Returns [`HealRestartVerdict::Denied`] when the caller must skip the
    /// restart. The default implementation permits everything (no budget) so test
    /// doubles and non-supervising requesters stay unaffected.
    async fn check_heal_restart_budget(&self, _guest_id: &str) -> HealRestartVerdict {
        HealRestartVerdict::Allowed
    }
}

impl GuestManager {
    pub fn new(
        hotel_name: impl Into<String>,
        graph: Arc<GraphDomain>,
        materializer: Box<dyn Materializer>,
    ) -> Self {
        Self {
            hotel_name: hotel_name.into(),
            graph,
            materializer: Arc::new(Mutex::new(materializer)),
            respawn_budget: RespawnBudget::new(),
            heal_queue: None,
            dispatcher_pid_tracking: std::sync::Mutex::new(HashMap::new()),
        }
    }

    /// Attach a heal-queue sink so respawn-budget breaches surface to
    /// heal-dispatcher / operators.
    pub fn with_heal_queue(
        mut self,
        hq: Arc<dyn ansible_mesh_core::heal_queue::HealQueueStorage>,
    ) -> Self {
        self.heal_queue = Some(hq);
        self
    }

    fn clear_guest_pid(graph: &GraphDomain, hotel_name: &str, guest_id: &str) {
        let _ = graph.set_guest_pid(hotel_name, guest_id, None);
    }

    /// Config key marking a guest as TTL-dormant (wakeable by on-demand
    /// materialization) rather than operator-deactivated (refused). Written
    /// by the supervisor's role-TTL sweep, cleared on wake.
    pub(crate) fn dormancy_marker_key(guest_id: &str) -> String {
        format!("guest_dormancy:{guest_id}")
    }

    fn supervision_state_key(hotel_name: &str, guest_id: &str) -> String {
        format!("supervision_state:{hotel_name}:{guest_id}")
    }

    /// Mark the guest in the graph as having exhausted its respawn budget and
    /// push a heal-queue entry so heal-dispatcher / operators see the breach.
    fn mark_respawn_budget_exhausted(&self, guest_id: &str, now: u64) {
        let key = Self::supervision_state_key(&self.hotel_name, guest_id);
        let value = serde_json::json!({
            "state": "respawn_budget_exhausted",
            "since_epoch": now,
            "max_respawns": RESPAWN_BUDGET_MAX,
            "window_secs": RESPAWN_BUDGET_WINDOW_SECS,
        })
        .to_string();
        if let Err(e) = self.graph.set_config_value(&key, &value) {
            warn!(
                "Supervisor: failed to record supervision_state for [{}]: {}",
                guest_id, e
            );
        }
        if let Some(hq) = &self.heal_queue {
            let msg = format!(
                "supervisor: guest [{guest_id}] exhausted its respawn budget \
                 ({RESPAWN_BUDGET_MAX} respawns in {RESPAWN_BUDGET_WINDOW_SECS}s); \
                 respawns paused until a clean {RESPAWN_BUDGET_WINDOW_SECS}s window elapses"
            );
            if let Err(e) = hq.push_error(guest_id, &msg) {
                warn!(
                    "Supervisor: failed to push respawn-budget heal_queue entry for [{}]: {}",
                    guest_id, e
                );
            }
        }
    }

    /// Heal-restart flap protection, clock injected for tests.
    ///
    /// Consults the SAME [`RespawnBudget`] instance the supervisor reconcile loop
    /// uses (this is one shared `Arc<GuestManager>`), so heal-triggered restarts
    /// and supervisor respawns draw down a single budget. On the breaching call we
    /// mark the guest exhausted once (graph marker + heal entry) and reuse the
    /// existing cool-down/resume path; a still-exhausted budget is denied silently
    /// so we do not re-push a heal entry every dispatch cycle.
    pub(crate) fn check_heal_restart_budget_at(
        &self,
        guest_id: &str,
        now: u64,
    ) -> HealRestartVerdict {
        match self.respawn_budget.check(guest_id, now) {
            RespawnDecision::Allowed { resumed } => {
                if resumed {
                    info!(
                        "Heal-restart: Guest [{}] respawn budget cooled down after a clean window. Resuming restarts.",
                        guest_id
                    );
                    self.clear_respawn_budget_mark(guest_id);
                }
                HealRestartVerdict::Allowed
            }
            RespawnDecision::JustExhausted => {
                error!(
                    "Heal-restart: Guest [{}] exhausted its respawn budget ({} restarts in {}s). Skipping heal restart until a clean {}s window elapses.",
                    guest_id,
                    RESPAWN_BUDGET_MAX,
                    RESPAWN_BUDGET_WINDOW_SECS,
                    RESPAWN_BUDGET_WINDOW_SECS
                );
                self.mark_respawn_budget_exhausted(guest_id, now);
                HealRestartVerdict::Denied
            }
            RespawnDecision::StillExhausted => HealRestartVerdict::Denied,
        }
    }

    /// Remove the exhausted mark once the budget cools down and respawns resume.
    fn clear_respawn_budget_mark(&self, guest_id: &str) {
        let key = Self::supervision_state_key(&self.hotel_name, guest_id);
        if let Err(e) = self.graph.remove_config_value(&key) {
            warn!(
                "Supervisor: failed to clear supervision_state for [{}]: {}",
                guest_id, e
            );
        }
    }

    fn refresh_guest_record(
        graph: &GraphDomain,
        hotel_name: &str,
        guest_id: &str,
    ) -> Result<Option<ansible_mesh_core::storage::GuestRecord>> {
        Ok(graph
            .list_guests(hotel_name, false)?
            .into_iter()
            .find(|guest| guest.guest_id == guest_id))
    }

    /// Read all `is_active=1` Guests from the Graph, reclaim orphans, and invoke the underlying `Materializer`.
    pub async fn materialize_all(&self, mut shutdown_rx: broadcast::Receiver<()>) -> Result<()> {
        info!("--- BEGIN UNIVERSAL MATERIALIZATION ---");

        let guest_records = self.graph.list_guests(&self.hotel_name, true)?;

        for rec in guest_records {
            info!(
                "Materializing Guest [{}] (Role: {})",
                rec.guest_id, rec.role
            );

            // --- GHOST RECLAMATION ---
            if let Some(ref pid_str) = rec.active_pid {
                info!(
                    "Context Graph shows Ghost PID {} for Guest [{}]. Reclaiming identity...",
                    pid_str, rec.guest_id
                );
                {
                    let mut mat = self.materializer.lock().await;
                    if let Err(e) = mat.reclaim_guest(&rec.guest_id).await {
                        warn!("Reclamation error for {}: {}", rec.guest_id, e);
                    }
                }
                // Belt-and-suspenders: after a restart the materializer's children map is
                // empty and the legacy materialized_guests table is unused, so reclaim_guest
                // may silently skip the kill. Finish the job with a direct signal if the
                // process is still alive.
                let _ = self
                    .materializer
                    .lock()
                    .await
                    .reclaim_untracked(&rec.guest_id, pid_str)
                    .await;
                Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &rec.guest_id);
            }

            // --- SPAWNING ---
            let config: serde_json::Value =
                serde_json::from_str(&rec.config_json).unwrap_or_default();
            if philotic_web_separate_unit() && config_is_philotic_web(&config) {
                info!(
                    "Guest [{}] is philotic-web and PHILOTIC_WEB_SEPARATE_UNIT=1; leaving it to philotic-web.service",
                    rec.guest_id
                );
                Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &rec.guest_id);
                continue;
            }

            let mut mat = self.materializer.lock().await;
            match mat.spawn_guest(&rec.guest_id, &config).await {
                Ok(child_pid) => {
                    info!(
                        "✨ Successfully spawned identity for Guest [{}] (ID: {})",
                        rec.guest_id, child_pid
                    );
                    let _ =
                        self.graph
                            .set_guest_pid(&self.hotel_name, &rec.guest_id, Some(&child_pid));
                }
                Err(e) => {
                    Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &rec.guest_id);
                    error!("❌ Failed to materialize Guest [{}]: {}", rec.guest_id, e);
                }
            }
        }

        info!("--- END UNIVERSAL MATERIALIZATION ---");

        // Detach a task to reap all active guests on shutdown
        let materializer_clone = self.materializer.clone();
        let graph_clone = self.graph.clone();
        let hotel_clone = self.hotel_name.clone();
        tokio::spawn(async move {
            let _ = shutdown_rx.recv().await;
            info!("Universal Dematerialization Shutdown Triggered. Reaping active Guests...");

            if let Ok(all_guests) = graph_clone.list_guests(&hotel_clone, false) {
                for rec in all_guests {
                    if rec.is_active {
                        info!("Shutdown: Reclaiming guest [{}]...", rec.guest_id);
                        let mut mat = materializer_clone.lock().await;
                        if let Err(e) = mat.reclaim_guest(&rec.guest_id).await {
                            warn!(
                                "Shutdown: Failed to reclaim guest [{}]: {}",
                                rec.guest_id, e
                            );
                        }
                        // Only the materializer can decide whether this identity
                        // permits legacy orphan retirement; never signal here.
                        if let Some(active_pid) = rec.active_pid.as_deref() {
                            let _ = mat.reclaim_untracked(&rec.guest_id, active_pid).await;
                        }
                    }
                }
            }
            info!("Universal Dematerialization complete.");
        });

        Ok(())
    }

    pub async fn ensure_guest_active(&self, guest_id: &str) -> Result<bool> {
        // Role incarnations (e.g. "agent-bjork-01:orchestrator") are not separate entries
        // in materialized_guests — they live inside the base philote process. When a role
        // sub-guest ID is requested and not found directly, fall back to the base agent ID.
        let effective_id = match Self::refresh_guest_record(
            self.graph.as_ref(),
            &self.hotel_name,
            guest_id,
        )? {
            Some(_) => guest_id.to_string(),
            None => {
                if let Some(base_id) = guest_id.split_once(':').map(|(base, _)| base) {
                    if Self::refresh_guest_record(self.graph.as_ref(), &self.hotel_name, base_id)?
                        .is_some()
                    {
                        info!(
                            "On-demand materialization: role guest [{}] not in materialized_guests; \
                             falling back to base agent [{}].",
                            guest_id, base_id
                        );
                        base_id.to_string()
                    } else {
                        return Ok(false);
                    }
                } else {
                    return Ok(false);
                }
            }
        };
        // Acquire the spawn lock BEFORE reading active_pid so that concurrent callers
        // see a fresh DB snapshot rather than racing on a stale active_pid=None
        // (TOCTOU: multiple concurrent ensure_guest_active calls each saw None, each spawned).
        let mut mat = self.materializer.lock().await;
        let Some(current_rec) =
            Self::refresh_guest_record(self.graph.as_ref(), &self.hotel_name, &effective_id)?
        else {
            return Ok(false);
        };
        if !current_rec.is_active {
            // Dormant ≠ disabled: a TTL-dormant guest (marker written by the
            // supervisor's role-TTL sweep) is wakeable on demand — that is
            // the whole point of lazy specialist materialization. An
            // operator deactivation carries no marker and stays refused.
            let marker_key = Self::dormancy_marker_key(&current_rec.guest_id);
            let is_dormant = self
                .graph
                .get_config_value(&marker_key)
                .ok()
                .flatten()
                .is_some();
            if !is_dormant {
                return Ok(false);
            }
            info!(
                "On-demand materialization: waking TTL-dormant guest [{}].",
                current_rec.guest_id
            );
            self.graph
                .set_guest_active(&self.hotel_name, &current_rec.guest_id, true)?;
            let _ = self.graph.remove_config_value(&marker_key);
        }
        if let Some(active_pid) = current_rec.active_pid.as_deref() {
            let is_live = mat.check_status(&current_rec.guest_id, active_pid).await?;
            if is_live {
                return Ok(true);
            }
            warn!(
                "On-demand materialization: Guest [{}] had stale PID [{}]. Reclaiming before respawn.",
                current_rec.guest_id, active_pid
            );
            if let Err(err) = mat.reclaim_guest(&current_rec.guest_id).await {
                warn!(
                    "On-demand materialization: reclaim failed for [{}]: {}",
                    current_rec.guest_id, err
                );
            }
            Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &current_rec.guest_id);
        }

        let config: serde_json::Value =
            serde_json::from_str(&current_rec.config_json).unwrap_or_default();
        if philotic_web_separate_unit() && config_is_philotic_web(&config) {
            info!(
                "On-demand materialization: Guest [{}] is owned by philotic-web.service",
                current_rec.guest_id
            );
            Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &current_rec.guest_id);
            return Ok(false);
        }
        match mat.spawn_guest(&current_rec.guest_id, &config).await {
            Ok(new_pid) => {
                info!(
                    "On-demand materialization: spawned Guest [{}] (PID {}).",
                    current_rec.guest_id, new_pid
                );
                self.graph.set_guest_pid(
                    &self.hotel_name,
                    &current_rec.guest_id,
                    Some(&new_pid),
                )?;
                Ok(true)
            }
            Err(err) => {
                error!(
                    "On-demand materialization: failed to spawn Guest [{}]: {}",
                    current_rec.guest_id, err
                );
                Ok(false)
            }
        }
    }

    /// Reclaim and respawn one guest while holding the materializer lock for the
    /// whole transition. This prevents the supervisor or another restart request
    /// from observing the cleared PID and spawning a second incarnation.
    pub async fn restart_guest(&self, guest_id: &str) -> Result<bool> {
        let mut mat = self.materializer.lock().await;
        let Some(current_rec) =
            Self::refresh_guest_record(self.graph.as_ref(), &self.hotel_name, guest_id)?
        else {
            return Ok(false);
        };
        if !current_rec.is_active {
            return Ok(false);
        }

        if let Err(err) = mat.reclaim_guest(&current_rec.guest_id).await {
            warn!(
                "Restart materialization: reclaim failed for [{}]: {}",
                current_rec.guest_id, err
            );
        }
        if let Some(active_pid) = current_rec.active_pid.as_deref() {
            let _ = mat
                .reclaim_untracked(&current_rec.guest_id, active_pid)
                .await;
        }
        Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &current_rec.guest_id);

        let config: serde_json::Value =
            serde_json::from_str(&current_rec.config_json).unwrap_or_default();
        if philotic_web_separate_unit() && config_is_philotic_web(&config) {
            info!(
                "Restart materialization: Guest [{}] is owned by philotic-web.service",
                current_rec.guest_id
            );
            Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &current_rec.guest_id);
            return Ok(false);
        }
        let new_pid = mat.spawn_guest(&current_rec.guest_id, &config).await?;
        self.graph
            .set_guest_pid(&self.hotel_name, &current_rec.guest_id, Some(&new_pid))?;
        info!(
            "Restart materialization: spawned Guest [{}] (PID {}).",
            current_rec.guest_id, new_pid
        );
        Ok(true)
    }

    /// An infinite loop that reconciles the SQLite desired state with the active `Materializer` state.
    pub async fn supervise_guests(self: Arc<Self>, mut shutdown_rx: broadcast::Receiver<()>) {
        info!("Started Guest Supervisor Reconciliation Loop");

        let mut interval = tokio::time::interval(tokio::time::Duration::from_secs(5));

        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if let Err(e) = self.reconcile_all().await {
                        error!("Guest Supervisor Reconciliation Error: {}", e);
                    }
                    // S2 heal-the-healer: a dead heal-dispatcher PID is already
                    // caught by reconcile_all() above; this catches the case
                    // reconcile_all can't — a PID that's alive but wedged
                    // (stale heartbeat, not cycling).
                    if let Err(e) = self.check_heal_dispatcher_heartbeat().await {
                        warn!("Heal-dispatcher heartbeat watchdog error: {}", e);
                    }
                }
                _ = shutdown_rx.recv() => {
                    info!("Guest Supervisor received universal shutdown signal. Terminating loop.");
                    break;
                }
            }
        }
    }

    async fn reconcile_all(&self) -> Result<()> {
        let all_guests = self.graph.list_guests(&self.hotel_name, false)?;

        for rec in all_guests {
            let mut mat = self.materializer.lock().await;

            if rec.is_active {
                // TTL check: if this guest is a role incarnation with inactive_ttl_seconds set,
                // and it has been idle longer than that TTL, deactivate it rather than respawning.
                // Non-membrane-owner role guests only — membrane-owner guests are never reclaimed by TTL.
                let ttl_expired = {
                    let role_incarnations = self
                        .graph
                        .list_role_incarnations_by_guest_id(&rec.guest_id)
                        .unwrap_or_default();
                    if let Some(role_rec) = role_incarnations.first() {
                        if let Some(ttl_secs) = role_rec.inactive_ttl_seconds {
                            if let Some(last_active) = rec.last_active_at {
                                let now = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_secs();
                                now.saturating_sub(last_active) > ttl_secs
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                };
                if ttl_expired {
                    info!(
                        "Supervisor: Guest [{}] has exceeded its role TTL. Going dormant (wakeable).",
                        rec.guest_id
                    );
                    let _ = self
                        .graph
                        .set_guest_active(&self.hotel_name, &rec.guest_id, false);
                    // Dormant ≠ disabled. TTL expiry writes the same
                    // `is_active=0` bit an operator deactivation writes, and
                    // `ensure_guest_active` refuses inactive guests — which
                    // made every TTL-dormant specialist permanently
                    // unreachable by delegation (DEF-086 family). Mark the
                    // deactivation as dormancy so on-demand materialization
                    // may wake it; operator deactivations never set this
                    // marker and stay refused.
                    let _ = self.graph.set_config_value(
                        &Self::dormancy_marker_key(&rec.guest_id),
                        "\"ttl_dormant\"",
                    );
                    if let Some(_pid) = rec.active_pid.as_deref() {
                        let mut mat = self.materializer.lock().await;
                        let _ = mat.reclaim_guest(&rec.guest_id).await;
                        drop(mat);
                    }
                    Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &rec.guest_id);
                    continue;
                }

                let mut should_spawn = rec.active_pid.is_none();
                if let Some(active_pid) = rec.active_pid.as_deref() {
                    let is_live = mat.check_status(&rec.guest_id, active_pid).await?;
                    if !is_live {
                        warn!(
                            "Supervisor: Guest [{}] is marked active but PID [{}] is dead/stale. Reclaiming and respawning.",
                            rec.guest_id, active_pid
                        );
                        if let Err(e) = mat.reclaim_guest(&rec.guest_id).await {
                            warn!(
                                "Supervisor: reclaim during stale active guest cleanup failed for [{}]: {}",
                                rec.guest_id, e
                            );
                        }
                        // Belt-and-suspenders: if PID still exists after reclaim_guest, kill directly.
                        let _ = mat.reclaim_untracked(&rec.guest_id, active_pid).await;
                        Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &rec.guest_id);
                        should_spawn = true;
                    }
                }

                if should_spawn {
                    let Some(current_rec) = Self::refresh_guest_record(
                        self.graph.as_ref(),
                        &self.hotel_name,
                        &rec.guest_id,
                    )?
                    else {
                        info!(
                            "Supervisor: Guest [{}] disappeared from desired state before respawn. Skipping stale snapshot respawn.",
                            rec.guest_id
                        );
                        continue;
                    };
                    if !current_rec.is_active {
                        info!(
                            "Supervisor: Guest [{}] is no longer active in desired state before respawn. Skipping.",
                            rec.guest_id
                        );
                        continue;
                    }
                    if let Some(refreshed_pid) = current_rec.active_pid.as_deref() {
                        if mat
                            .check_status(&current_rec.guest_id, refreshed_pid)
                            .await?
                        {
                            info!(
                                "Supervisor: Guest [{}] gained live PID [{}] while waiting to reconcile. Skipping duplicate spawn.",
                                current_rec.guest_id, refreshed_pid
                            );
                            continue;
                        }
                        if let Err(e) = mat.reclaim_guest(&current_rec.guest_id).await {
                            warn!(
                                "Supervisor: reclaim of refreshed stale Guest [{}] failed: {}",
                                current_rec.guest_id, e
                            );
                        }
                        Self::clear_guest_pid(
                            self.graph.as_ref(),
                            &self.hotel_name,
                            &current_rec.guest_id,
                        );
                    }
                    // Flap protection: a crash-looping guest gets at most
                    // RESPAWN_BUDGET_MAX respawns per RESPAWN_BUDGET_WINDOW_SECS
                    // sliding window; on breach, respawns pause until a clean
                    // window elapses since the breach.
                    let now = epoch_now();
                    match self.respawn_budget.check(&current_rec.guest_id, now) {
                        RespawnDecision::Allowed { resumed } => {
                            if resumed {
                                info!(
                                    "Supervisor: Guest [{}] respawn budget cooled down after a clean window. Resuming respawns.",
                                    current_rec.guest_id
                                );
                                self.clear_respawn_budget_mark(&current_rec.guest_id);
                            }
                        }
                        RespawnDecision::JustExhausted => {
                            error!(
                                "Supervisor: Guest [{}] exhausted its respawn budget ({} respawns in {}s). Pausing respawns until a clean {}s window elapses.",
                                current_rec.guest_id,
                                RESPAWN_BUDGET_MAX,
                                RESPAWN_BUDGET_WINDOW_SECS,
                                RESPAWN_BUDGET_WINDOW_SECS
                            );
                            self.mark_respawn_budget_exhausted(&current_rec.guest_id, now);
                            continue;
                        }
                        RespawnDecision::StillExhausted => {
                            continue;
                        }
                    }
                    let config: serde_json::Value =
                        serde_json::from_str(&current_rec.config_json).unwrap_or_default();
                    if philotic_web_separate_unit() && config_is_philotic_web(&config) {
                        info!(
                            "Supervisor: Guest [{}] is owned by philotic-web.service",
                            current_rec.guest_id
                        );
                        Self::clear_guest_pid(
                            self.graph.as_ref(),
                            &self.hotel_name,
                            &current_rec.guest_id,
                        );
                        continue;
                    }
                    info!(
                        "Supervisor: Guest [{}] is marked active but has no ID. Spawning...",
                        current_rec.guest_id
                    );
                    match mat.spawn_guest(&current_rec.guest_id, &config).await {
                        Ok(new_pid) => {
                            info!(
                                "Supervisor: ✨ Spawned missing Guest [{}] (ID: {})",
                                current_rec.guest_id, new_pid
                            );
                            let _ = self.graph.set_guest_pid(
                                &self.hotel_name,
                                &current_rec.guest_id,
                                Some(&new_pid),
                            );
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs();
                            let _ = self.graph.set_guest_last_active(
                                &self.hotel_name,
                                &current_rec.guest_id,
                                now,
                            );
                        }
                        Err(e) => error!(
                            "Supervisor: ❌ Failed to spawn missing Guest [{}]: {}",
                            current_rec.guest_id, e
                        ),
                    }
                }
            } else {
                if rec.active_pid.is_some() {
                    info!(
                        "Supervisor: Guest [{}] is marked INACTIVE but has an ID. Reclaiming...",
                        rec.guest_id
                    );
                    if let Err(e) = mat.reclaim_guest(&rec.guest_id).await {
                        error!(
                            "Supervisor: ❌ Failed to reclaim inactive Guest [{}]: {}",
                            rec.guest_id, e
                        );
                    }
                    Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &rec.guest_id);
                }
            }
        }

        Ok(())
    }

    /// S2 heal-the-healer: detect a heal-dispatcher whose PID is alive but
    /// whose `heal_dispatcher.last_cycle_at` heartbeat has gone stale (wedged
    /// — a hung classifier, blocked IPC, ...) and restart it through the same
    /// respawn budget every other supervisor/heal-triggered restart shares.
    /// Budget exhaustion is not handled here at all: `check_heal_restart_budget_at`
    /// already marks the graph and pushes the throttled heal-queue escalation
    /// on the breaching call, exactly as it does for IPC-triggered heal
    /// restarts — no parallel escalation path is introduced.
    async fn check_heal_dispatcher_heartbeat(&self) -> Result<()> {
        self.check_heal_dispatcher_heartbeat_at(epoch_now()).await
    }

    /// Clock injected for deterministic tests; see [`check_heal_dispatcher_heartbeat`].
    async fn check_heal_dispatcher_heartbeat_at(&self, now: u64) -> Result<()> {
        let guests = self.graph.list_guests(&self.hotel_name, false)?;
        let Some(rec) = guests.into_iter().find(|g| g.role == HEAL_DISPATCHER_ROLE) else {
            return Ok(()); // not deployed on this hotel — nothing to watch
        };
        if !rec.is_active {
            return Ok(());
        }
        let Some(active_pid) = rec.active_pid.clone() else {
            // No PID: the ordinary reconcile_all() PID-liveness path handles
            // (re)spawning a genuinely dead guest.
            return Ok(());
        };

        // Grant a fresh grace window whenever the observed PID changes (a
        // respawn happened, ours or otherwise), so a just-spawned dispatcher
        // is never judged against a heartbeat left over from its predecessor.
        let first_seen = {
            let mut tracking = self.dispatcher_pid_tracking.lock().unwrap();
            let entry = tracking
                .entry(rec.guest_id.clone())
                .or_insert_with(|| (active_pid.clone(), now));
            if entry.0 != active_pid {
                *entry = (active_pid.clone(), now);
            }
            entry.1
        };

        let is_live = {
            let mut mat = self.materializer.lock().await;
            mat.check_status(&rec.guest_id, &active_pid).await?
        };
        if !is_live {
            // Dead PID: reconcile_all() already owns this path.
            return Ok(());
        }

        let heartbeat_epoch = self
            .graph
            .get_config_value(HEAL_DISPATCHER_HEARTBEAT_KEY)?
            .and_then(|raw| parse_heartbeat_epoch_secs(&raw));

        if !dispatcher_heartbeat_is_stale(heartbeat_epoch, first_seen, now) {
            return Ok(());
        }

        warn!(
            guest_id = %rec.guest_id,
            heartbeat_epoch = ?heartbeat_epoch,
            first_seen_pid_at = first_seen,
            now,
            "Heal-dispatcher watchdog: heartbeat stale (process alive, not cycling) — requesting heal-restart"
        );

        if self.check_heal_restart_budget_at(&rec.guest_id, now) == HealRestartVerdict::Denied {
            // Either just breached (already marked + escalated inside
            // check_heal_restart_budget_at) or still cooling down (already
            // escalated once, intentionally quiet on every subsequent tick).
            return Ok(());
        }

        {
            let mut mat = self.materializer.lock().await;
            if let Err(e) = mat.reclaim_guest(&rec.guest_id).await {
                warn!(
                    "Heal-dispatcher watchdog: reclaim failed for [{}]: {}",
                    rec.guest_id, e
                );
            }
        }
        let _ = self
            .materializer
            .lock()
            .await
            .reclaim_untracked(&rec.guest_id, &active_pid)
            .await;
        Self::clear_guest_pid(self.graph.as_ref(), &self.hotel_name, &rec.guest_id);

        // Never silently absent: every auto-restart is visible in the heal
        // queue too, not just the logs — independent of whether this attempt
        // happens to stay under budget (budget exhaustion has its own
        // escalation above, via mark_respawn_budget_exhausted).
        if let Some(hq) = &self.heal_queue {
            let msg = format!(
                "heal-dispatcher watchdog: guest [{}] heartbeat stale (>{}s); auto-restarted",
                rec.guest_id, HEAL_DISPATCHER_STALE_SECS
            );
            if let Err(e) = hq.push_error(&rec.guest_id, &msg) {
                warn!(
                    "Heal-dispatcher watchdog: failed to push heal_queue entry for [{}]: {}",
                    rec.guest_id, e
                );
            }
        }

        match self.ensure_guest_active(&rec.guest_id).await {
            Ok(true) => info!(
                guest_id = %rec.guest_id,
                "Heal-dispatcher watchdog: restarted stale-heartbeat dispatcher."
            ),
            Ok(false) => warn!(
                guest_id = %rec.guest_id,
                "Heal-dispatcher watchdog: restart requested but guest was not re-materialized."
            ),
            Err(e) => error!(
                guest_id = %rec.guest_id,
                "Heal-dispatcher watchdog: respawn failed: {}", e
            ),
        }

        Ok(())
    }
}

#[async_trait]
impl GuestMaterializationRequester for GuestManager {
    async fn ensure_guest_active(&self, guest_id: &str) -> Result<bool> {
        Self::ensure_guest_active(self, guest_id).await
    }

    async fn restart_guest(&self, guest_id: &str) -> Result<bool> {
        Self::restart_guest(self, guest_id).await
    }

    async fn check_heal_restart_budget(&self, guest_id: &str) -> HealRestartVerdict {
        self.check_heal_restart_budget_at(guest_id, epoch_now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ansible_mesh_core::domain::GraphDomain;
    use ansible_mesh_core::graph::{GraphEdge, GraphNode};
    use ansible_mesh_core::storage::{GraphAdapter, GuestRecord};
    use anyhow::Result;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Minimal `GraphAdapter` that stores nodes in memory.
    /// Tracks calls to `list_nodes_by_kind("guest")` so we can simulate
    /// the race condition in `reconcile_all_skips_respawn_when_guest_was_removed_after_snapshot`.
    struct TestGraphAdapter {
        nodes: StdMutex<HashMap<String, GraphNode>>,
        list_guest_calls: AtomicUsize,
        clear_guests_on_second_list: bool,
        replacement_guest_on_second_list: Option<GraphNode>,
    }

    impl TestGraphAdapter {
        fn with_guests(guests: Vec<GuestRecord>) -> Self {
            let mut nodes = HashMap::new();
            for rec in &guests {
                let key = format!("guest:{}:{}", rec.hotel_name, rec.guest_id);
                nodes.insert(
                    key.clone(),
                    GraphNode {
                        node_key: key,
                        kind: "guest".to_string(),
                        label: Some(rec.guest_id.clone()),
                        data: serde_json::to_value(rec).unwrap(),
                    },
                );
            }
            Self {
                nodes: StdMutex::new(nodes),
                list_guest_calls: AtomicUsize::new(0),
                clear_guests_on_second_list: false,
                replacement_guest_on_second_list: None,
            }
        }

        fn with_guests_cleared_on_second_list(guests: Vec<GuestRecord>) -> Self {
            let mut adapter = Self::with_guests(guests);
            adapter.clear_guests_on_second_list = true;
            adapter
        }

        fn with_guest_replaced_on_second_list(
            initial: GuestRecord,
            replacement: GuestRecord,
        ) -> Self {
            let mut adapter = Self::with_guests(vec![initial]);
            let key = format!("guest:{}:{}", replacement.hotel_name, replacement.guest_id);
            adapter.replacement_guest_on_second_list = Some(GraphNode {
                node_key: key,
                kind: "guest".to_string(),
                label: Some(replacement.guest_id.clone()),
                data: serde_json::to_value(replacement).unwrap(),
            });
            adapter
        }
    }

    impl GraphAdapter for TestGraphAdapter {
        fn upsert_node(&self, node: &GraphNode) -> Result<()> {
            self.nodes
                .lock()
                .unwrap()
                .insert(node.node_key.clone(), node.clone());
            Ok(())
        }

        fn get_node(&self, node_key: &str) -> Result<Option<GraphNode>> {
            Ok(self.nodes.lock().unwrap().get(node_key).cloned())
        }

        fn delete_node(&self, node_key: &str) -> Result<()> {
            self.nodes.lock().unwrap().remove(node_key);
            Ok(())
        }

        fn list_nodes_by_kind(&self, kind: &str) -> Result<Vec<GraphNode>> {
            if kind == "guest" {
                let call_index = self.list_guest_calls.fetch_add(1, Ordering::SeqCst);
                if self.clear_guests_on_second_list && call_index >= 1 {
                    self.nodes.lock().unwrap().retain(|_, n| n.kind != "guest");
                }
                if call_index >= 1 {
                    if let Some(replacement) = &self.replacement_guest_on_second_list {
                        self.nodes
                            .lock()
                            .unwrap()
                            .insert(replacement.node_key.clone(), replacement.clone());
                    }
                }
            }
            Ok(self
                .nodes
                .lock()
                .unwrap()
                .values()
                .filter(|n| n.kind == kind)
                .cloned()
                .collect())
        }

        fn upsert_edge(&self, _edge: &GraphEdge) -> Result<()> {
            Ok(())
        }

        fn delete_edge(&self, _edge_key: &str) -> Result<()> {
            Ok(())
        }

        fn list_edges_from(
            &self,
            _src_node_key: &str,
            _edge_kind: Option<&str>,
        ) -> Result<Vec<GraphEdge>> {
            Ok(vec![])
        }
    }

    fn make_domain(adapter: TestGraphAdapter) -> Arc<GraphDomain> {
        Arc::new(GraphDomain::new(Arc::new(adapter)))
    }

    struct MockMaterializer {
        spawn_count: Arc<AtomicUsize>,
        reclaim_count: Arc<AtomicUsize>,
        status_by_pid: HashMap<String, bool>,
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn native_preapproval_maintenance_preserves_actual_child_during_supervision() {
        use ansible_mesh_core::domain::mcp_maintenance::endpoint_digest;
        use ansible_mesh_core::sqlite_storage::SqliteGraphStorage;
        let graph = Arc::new(GraphDomain::new(Arc::new(
            SqliteGraphStorage::open(":memory:").unwrap().adapter(),
        )));
        graph
            .upsert_guest(&GuestRecord {
                hotel_name: "hotel".into(),
                guest_id: "mcp-membrane-pilot".into(),
                role: "mcp-membrane".into(),
                config_json: serde_json::json!({"command":"/bin/sleep","args":["60"]}).to_string(),
                is_active: true,
                active_pid: None,
                last_active_at: None,
            })
            .unwrap();
        let value = serde_json::json!({"endpoint_id":"pilot","owner_agent_id":"owner","port":19101,"tools":[],"updated_at":10,
            "preapproval_rules":[
                {"action_pattern":"native-memory.remember","target":{"kind":"native_memory","runner_id":"runner","target_node":"hotel"},"approved_by_turn":"old","approved_at":10,"expires_at":100},
                {"action_pattern":"native-memory.recall","target":{"kind":"native_memory","runner_id":"runner","target_node":"hotel"},"approved_by_turn":"old","approved_at":10,"expires_at":100}]});
        graph
            .set_config_value("__mcp_endpoint__:pilot", &value.to_string())
            .unwrap();
        graph
            .set_config_value(
                "__mcp_preapproval__:pilot",
                &value["preapproval_rules"].to_string(),
            )
            .unwrap();
        let manager = Arc::new(GuestManager::new(
            "hotel",
            graph.clone(),
            Box::new(LocalProcessMaterializer::new(":memory:")),
        ));
        assert!(
            manager
                .ensure_guest_active("mcp-membrane-pilot")
                .await
                .unwrap()
        );
        let before = graph.list_guests("hotel", false).unwrap().remove(0);
        let worker = manager.clone();
        let supervisor = tokio::spawn(async move {
            for _ in 0..100 {
                worker.reconcile_all().await.unwrap();
                tokio::task::yield_now().await;
            }
        });
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut digest = endpoint_digest(&value).unwrap();
        for n in 0..100 {
            digest = graph
                .extend_native_preapprovals(
                    "pilot",
                    "owner",
                    &digest,
                    now + 200 + n,
                    "synthetic approval",
                    now,
                )
                .unwrap()
                .0;
            tokio::task::yield_now().await;
        }
        supervisor.await.unwrap();
        let after = graph.list_guests("hotel", false).unwrap().remove(0);
        assert_eq!(before.active_pid, after.active_pid);
        assert_eq!(before.config_json, after.config_json);
        assert!(after.is_active);
        let mut materializer = manager.materializer.lock().await;
        assert!(
            materializer
                .check_status("mcp-membrane-pilot", after.active_pid.as_deref().unwrap())
                .await
                .unwrap()
        );
        materializer
            .reclaim_guest("mcp-membrane-pilot")
            .await
            .unwrap();
    }

    impl MockMaterializer {
        fn new(status_by_pid: HashMap<String, bool>) -> Self {
            Self {
                spawn_count: Arc::new(AtomicUsize::new(0)),
                reclaim_count: Arc::new(AtomicUsize::new(0)),
                status_by_pid,
            }
        }
    }

    #[async_trait::async_trait]
    impl Materializer for MockMaterializer {
        async fn spawn_guest(
            &mut self,
            _guest_id: &str,
            _config_json: &serde_json::Value,
        ) -> Result<String> {
            let next = self.spawn_count.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(format!("spawned-{next}"))
        }

        async fn reclaim_guest(&mut self, _guest_id: &str) -> Result<()> {
            self.reclaim_count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        async fn check_status(&mut self, _guest_id: &str, active_id: &str) -> Result<bool> {
            Ok(*self.status_by_pid.get(active_id).unwrap_or(&false))
        }
    }

    #[tokio::test]
    async fn manager_never_signals_stored_pid_when_materializer_refuses_untracked_retirement() {
        let mut unrelated = TokioCommand::new("/bin/sleep")
            .arg("60")
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let pid = unrelated.id().unwrap().to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "protected".into(),
            role: "native-memory-runner".into(),
            config_json: "{}".into(),
            is_active: true,
            active_pid: Some(pid.clone()),
            last_active_at: None,
        }]));
        // Default untracked retirement refuses; a higher-level manager must not
        // turn that into a raw OS signal, even when its database PID is live.
        let mock = MockMaterializer::new(HashMap::new());
        let reclaims = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));
        let (shutdown, rx) = broadcast::channel(1);
        manager.materialize_all(rx).await.unwrap();
        assert!(unrelated.try_wait().unwrap().is_none());
        graph
            .set_guest_pid("test-hotel", "protected", Some(&pid))
            .unwrap();
        manager.restart_guest("protected").await.unwrap();
        assert!(unrelated.try_wait().unwrap().is_none());
        graph
            .set_guest_pid("test-hotel", "protected", Some(&pid))
            .unwrap();
        manager.reconcile_all().await.unwrap();
        assert!(unrelated.try_wait().unwrap().is_none());
        graph
            .set_guest_pid("test-hotel", "protected", Some(&pid))
            .unwrap();
        shutdown.send(()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while reclaims.load(Ordering::SeqCst) < 4 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        tokio::task::yield_now().await;
        assert!(unrelated.try_wait().unwrap().is_none());
        unrelated.kill().await.unwrap();
    }

    #[tokio::test]
    async fn local_process_materializer_tracks_spawned_child_status() {
        let mut materializer = LocalProcessMaterializer::new("aiua_context.db");
        let guest_id = "sleepy-guest";
        let pid = materializer
            .spawn_guest(
                guest_id,
                &json!({
                    "command": "/bin/sleep",
                    "args": ["30"]
                }),
            )
            .await
            .expect("spawn child");

        assert!(
            materializer
                .check_status(guest_id, &pid)
                .await
                .expect("status query should succeed")
        );

        materializer
            .reclaim_guest(guest_id)
            .await
            .expect("reclaim child");

        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        assert!(
            !materializer
                .check_status(guest_id, &pid)
                .await
                .expect("status after reclaim should succeed")
        );
    }

    #[tokio::test]
    async fn local_process_materializer_refuses_duplicate_live_child() {
        let mut materializer = LocalProcessMaterializer::new("aiua_context.db");
        let guest_id = "single-incarnation-guest";
        let config = json!({
            "command": "/bin/sleep",
            "args": ["30"]
        });
        let original_pid = materializer
            .spawn_guest(guest_id, &config)
            .await
            .expect("spawn original child");

        let duplicate = materializer.spawn_guest(guest_id, &config).await;
        assert!(
            duplicate.is_err(),
            "a live tracked child must fence a duplicate spawn"
        );
        assert!(
            materializer
                .check_status(guest_id, &original_pid)
                .await
                .expect("original child status")
        );

        materializer
            .reclaim_guest(guest_id)
            .await
            .expect("reclaim original child");
    }

    #[test]
    fn parse_pid_value_accepts_integer_and_text_sqlite_cells() {
        assert_eq!(
            LocalProcessMaterializer::parse_pid_value(ValueRef::Integer(1234)),
            Some(1234)
        );
        assert_eq!(
            LocalProcessMaterializer::parse_pid_value(ValueRef::Text(b"5678")),
            Some(5678)
        );
        assert_eq!(
            LocalProcessMaterializer::parse_pid_value(ValueRef::Null),
            None
        );
    }

    /// Dormant ≠ disabled: a guest deactivated by the role-TTL sweep (marker
    /// present) must be wakeable on demand — before this, TTL dormancy wrote
    /// the same is_active=0 bit as an operator deactivation and every
    /// delegation to a dormant specialist was refused forever (DEF-086
    /// family). An operator deactivation (no marker) must STAY refused.
    #[tokio::test]
    async fn ensure_guest_active_wakes_ttl_dormant_but_refuses_operator_deactivation() {
        let storage = ansible_mesh_core::sqlite_storage::SqliteGraphStorage::open(":memory:")
            .expect("open sqlite");
        let graph = Arc::new(GraphDomain::new(Arc::new(storage.adapter())));
        let guests = vec![
            GuestRecord {
                hotel_name: "test-hotel".into(),
                guest_id: "test-hotel:philote-Chronos".into(),
                role: "Chronos".into(),
                config_json: json!({ "command": "philote" }).to_string(),
                is_active: false,
                active_pid: None,
                last_active_at: None,
            },
            GuestRecord {
                hotel_name: "test-hotel".into(),
                guest_id: "test-hotel:philote-Muse".into(),
                role: "Muse".into(),
                config_json: json!({ "command": "philote" }).to_string(),
                is_active: false,
                active_pid: None,
                last_active_at: None,
            },
        ];
        graph
            .seed_guests("test-hotel", &guests)
            .expect("seed guests");
        // Chronos went dormant via the TTL sweep; Muse was operator-disabled.
        graph
            .set_config_value(
                &GuestManager::dormancy_marker_key("test-hotel:philote-Chronos"),
                "\"ttl_dormant\"",
            )
            .expect("set marker");

        let mock = MockMaterializer::new(HashMap::new());
        let spawn_count = mock.spawn_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        let woke = manager
            .ensure_guest_active("test-hotel:philote-Chronos")
            .await
            .expect("ensure dormant");
        assert!(woke, "TTL-dormant guest must wake on demand");
        assert_eq!(spawn_count.load(Ordering::SeqCst), 1, "wake must spawn");
        let rec = graph
            .get_guest("test-hotel", "test-hotel:philote-Chronos")
            .expect("get")
            .expect("exists");
        assert!(rec.is_active, "woken guest must be re-activated");
        assert!(
            graph
                .get_config_value(&GuestManager::dormancy_marker_key(
                    "test-hotel:philote-Chronos"
                ))
                .expect("get marker")
                .is_none(),
            "dormancy marker must clear on wake"
        );

        let refused = manager
            .ensure_guest_active("test-hotel:philote-Muse")
            .await
            .expect("ensure disabled");
        assert!(!refused, "operator-deactivated guest must stay refused");
        assert_eq!(
            spawn_count.load(Ordering::SeqCst),
            1,
            "no spawn for operator-deactivated guest"
        );
    }

    #[tokio::test]
    async fn ensure_guest_active_requires_guest_seeded_under_hotel_name_not_node_id() {
        // Regression for a subagent-materialization dead-lease found live
        // 2026-08-28: `handle_spawn_subagent` seeded the fresh subagent guest
        // record under `local_node_id` (e.g. "mac-jane-aiua-01"), but
        // `GuestManager` — and every other seed_guests call site — is keyed by
        // `hotel_name` (e.g. "mac-jane", a distinct string). `list_guests`
        // builds its lookup prefix from `hotel_name`, so the guest was
        // invisible to `ensure_guest_active`: it silently returned `Ok(false)`,
        // no spawn was attempted, and `subagent.spawn` returned success with a
        // lease that no worker process ever backed.
        let hotel_name = "mac-jane";
        let local_node_id = "mac-jane-aiua-01"; // distinct from hotel_name, as in production
        let storage = ansible_mesh_core::sqlite_storage::SqliteGraphStorage::open(":memory:")
            .expect("open sqlite");
        let graph = Arc::new(GraphDomain::new(Arc::new(storage.adapter())));

        let subagent_guest = GuestRecord {
            hotel_name: hotel_name.into(),
            guest_id: "subagent-fixture-01".into(),
            role: "philote-worker".into(),
            config_json: json!({ "command": "philote-worker" }).to_string(),
            is_active: true,
            active_pid: None,
            last_active_at: None,
        };

        let mock = MockMaterializer::new(HashMap::new());
        let spawn_count = mock.spawn_count.clone();
        let manager = GuestManager::new(hotel_name, graph.clone(), Box::new(mock));

        // The fix: seeded under hotel_name — the materializer finds and spawns it.
        graph
            .seed_guests(hotel_name, &[subagent_guest.clone()])
            .expect("seed under hotel_name");
        let activated = manager
            .ensure_guest_active("subagent-fixture-01")
            .await
            .expect("ensure_guest_active");
        assert!(activated, "guest seeded under hotel_name must materialize");
        assert_eq!(spawn_count.load(Ordering::SeqCst), 1);

        // Characterizes the bug: seeded under node_id instead (the original
        // `handle_spawn_subagent` set BOTH the seed_guests argument and the
        // GuestRecord.hotel_name field to local_node_id) — invisible to the
        // hotel-name-keyed lookup, so no spawn is attempted for it.
        let orphaned = GuestRecord {
            hotel_name: local_node_id.into(),
            guest_id: "subagent-fixture-02".into(),
            ..subagent_guest
        };
        graph
            .seed_guests(local_node_id, std::slice::from_ref(&orphaned))
            .expect("seed under node_id (the old bug)");
        let activated_orphan = manager
            .ensure_guest_active("subagent-fixture-02")
            .await
            .expect("ensure_guest_active");
        assert!(
            !activated_orphan,
            "guest seeded under node_id must NOT be found by a hotel-name-keyed manager"
        );
        assert_eq!(
            spawn_count.load(Ordering::SeqCst),
            1,
            "no spawn attempted for the node-id-keyed orphan"
        );
    }

    #[tokio::test]
    async fn reconcile_all_does_not_respawn_healthy_active_guest() {
        let pid = std::process::id().to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "guest-1".into(),
            role: "agent".into(),
            config_json: json!({ "command": "target/debug/philote" }).to_string(),
            is_active: true,
            active_pid: Some(pid.clone()),
            last_active_at: None,
        }]));

        let mock = MockMaterializer::new(HashMap::from([(pid.clone(), true)]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        manager
            .reconcile_all()
            .await
            .expect("reconcile should succeed");

        assert_eq!(spawn_count.load(Ordering::SeqCst), 0);
        assert_eq!(reclaim_count.load(Ordering::SeqCst), 0);

        let guests = graph.list_guests("test-hotel", false).expect("list guests");
        assert_eq!(guests[0].active_pid.as_deref(), Some(pid.as_str()));
    }

    #[tokio::test]
    async fn reconcile_all_respawns_active_guest_when_status_check_disagrees() {
        let pid = "424242".to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "guest-2".into(),
            role: "membrane".into(),
            config_json: json!({ "command": "target/debug/membrane-telegram" }).to_string(),
            is_active: true,
            active_pid: Some(pid.clone()),
            last_active_at: None,
        }]));

        let mock = MockMaterializer::new(HashMap::from([(pid.clone(), false)]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        manager
            .reconcile_all()
            .await
            .expect("reconcile should succeed");

        assert_eq!(spawn_count.load(Ordering::SeqCst), 1);
        assert_eq!(reclaim_count.load(Ordering::SeqCst), 1);
        let guests = graph.list_guests("test-hotel", false).expect("list guests");
        assert_eq!(guests[0].active_pid.as_deref(), Some("spawned-1"));
    }

    // ── Respawn budget (flap protection) ──────────────────────────────────

    #[test]
    fn respawn_budget_allows_up_to_max_within_window() {
        let budget = RespawnBudget::new();
        for i in 0..RESPAWN_BUDGET_MAX {
            assert_eq!(
                budget.check("guest-a", 1_000 + i as u64),
                RespawnDecision::Allowed { resumed: false },
                "attempt {i} should be allowed"
            );
        }
        assert_eq!(
            budget.check("guest-a", 1_000 + RESPAWN_BUDGET_MAX as u64),
            RespawnDecision::JustExhausted
        );
    }

    #[test]
    fn respawn_budget_stays_exhausted_until_clean_window() {
        let budget = RespawnBudget::new();
        for i in 0..RESPAWN_BUDGET_MAX {
            let _ = budget.check("guest-a", 1_000 + i as u64);
        }
        let breach_at = 1_100;
        assert_eq!(
            budget.check("guest-a", breach_at),
            RespawnDecision::JustExhausted
        );
        // Any attempt inside the clean-window cool-down stays exhausted.
        assert_eq!(
            budget.check("guest-a", breach_at + 1),
            RespawnDecision::StillExhausted
        );
        assert_eq!(
            budget.check("guest-a", breach_at + RESPAWN_BUDGET_WINDOW_SECS - 1),
            RespawnDecision::StillExhausted
        );
    }

    #[test]
    fn respawn_budget_resets_after_clean_window() {
        let budget = RespawnBudget::new();
        for i in 0..RESPAWN_BUDGET_MAX {
            let _ = budget.check("guest-a", 1_000 + i as u64);
        }
        let breach_at = 1_100;
        assert_eq!(
            budget.check("guest-a", breach_at),
            RespawnDecision::JustExhausted
        );
        // A full clean window after the breach resets the budget.
        let resume_at = breach_at + RESPAWN_BUDGET_WINDOW_SECS;
        assert_eq!(
            budget.check("guest-a", resume_at),
            RespawnDecision::Allowed { resumed: true }
        );
        // And the fresh budget allows the remaining attempts again.
        for i in 1..RESPAWN_BUDGET_MAX {
            assert_eq!(
                budget.check("guest-a", resume_at + i as u64),
                RespawnDecision::Allowed { resumed: false }
            );
        }
        assert_eq!(
            budget.check("guest-a", resume_at + RESPAWN_BUDGET_MAX as u64),
            RespawnDecision::JustExhausted
        );
    }

    #[test]
    fn respawn_budget_old_attempts_age_out() {
        let budget = RespawnBudget::new();
        // Attempts spaced wider than the window never accumulate to a breach.
        let mut t = 1_000;
        for _ in 0..(RESPAWN_BUDGET_MAX * 3) {
            assert_eq!(
                budget.check("guest-a", t),
                RespawnDecision::Allowed { resumed: false }
            );
            t += RESPAWN_BUDGET_WINDOW_SECS;
        }
    }

    #[test]
    fn respawn_budget_tracks_guests_independently() {
        let budget = RespawnBudget::new();
        for i in 0..RESPAWN_BUDGET_MAX {
            let _ = budget.check("guest-a", 1_000 + i as u64);
        }
        assert_eq!(
            budget.check("guest-a", 1_100),
            RespawnDecision::JustExhausted
        );
        // guest-b is unaffected by guest-a's breach.
        assert_eq!(
            budget.check("guest-b", 1_100),
            RespawnDecision::Allowed { resumed: false }
        );
    }

    /// Heal-queue mock capturing push_error calls.
    struct MockHealQueue {
        pushes: StdMutex<Vec<(String, String)>>,
    }

    impl MockHealQueue {
        fn new() -> Self {
            Self {
                pushes: StdMutex::new(Vec::new()),
            }
        }
    }

    impl ansible_mesh_core::heal_queue::HealQueueStorage for MockHealQueue {
        fn push_error(&self, guest_id: &str, raw_text: &str) -> Result<String> {
            self.pushes
                .lock()
                .unwrap()
                .push((guest_id.to_string(), raw_text.to_string()));
            Ok("mock-id".to_string())
        }
        fn pending_errors(
            &self,
            _limit: usize,
        ) -> Result<Vec<ansible_mesh_core::heal_queue::HealQueueRow>> {
            Ok(vec![])
        }
        fn update_triage(
            &self,
            _id: &str,
            _severity: &str,
            _pattern_tag: &str,
            _heal_action: &str,
        ) -> Result<()> {
            Ok(())
        }
        fn resolve(&self, _id: &str, _outcome: &str) -> Result<()> {
            Ok(())
        }
        fn vacuum_old(&self, _older_than_secs: u64) -> Result<usize> {
            Ok(0)
        }
    }

    #[tokio::test]
    async fn reconcile_all_stops_respawning_after_budget_exhausted() {
        // A guest whose every spawned PID immediately reads as dead simulates a
        // crash loop: each reconcile pass reclaims and respawns until the
        // budget breaches, after which respawns stop, the graph is marked, and
        // exactly one heal-queue entry is pushed.
        let graph = make_domain(TestGraphAdapter::with_guests(vec![GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "flappy".into(),
            role: "membrane".into(),
            config_json: json!({ "command": "target/debug/membrane-telegram" }).to_string(),
            is_active: true,
            active_pid: None,
            last_active_at: None,
        }]));

        // MockMaterializer::check_status defaults to false for unknown PIDs,
        // so every spawned PID is immediately considered dead.
        let mock = MockMaterializer::new(HashMap::new());
        let spawn_count = mock.spawn_count.clone();
        let heal = Arc::new(MockHealQueue::new());
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock))
            .with_heal_queue(heal.clone());

        // Drive well past the budget within a single real-time window.
        for _ in 0..(RESPAWN_BUDGET_MAX + 3) {
            manager
                .reconcile_all()
                .await
                .expect("reconcile should succeed");
        }

        assert_eq!(
            spawn_count.load(Ordering::SeqCst),
            RESPAWN_BUDGET_MAX,
            "respawns must stop at the budget"
        );

        // Breach is marked in the graph...
        let state = graph
            .get_config_value("supervision_state:test-hotel:flappy")
            .expect("config read")
            .expect("supervision_state should be set");
        assert!(state.contains("respawn_budget_exhausted"));

        // ...and surfaced to the heal queue exactly once.
        let pushes = heal.pushes.lock().unwrap();
        assert_eq!(pushes.len(), 1);
        assert_eq!(pushes[0].0, "flappy");
        assert!(pushes[0].1.contains("respawn budget"));
    }

    #[tokio::test]
    async fn heal_restart_budget_skips_and_marks_after_sixth_in_window() {
        // The heal-restart path shares the supervisor's RespawnBudget. Six
        // heal-triggered restarts of the same guest inside one window: the first
        // five are Allowed, the sixth is Denied (skipped), the graph is marked
        // respawn_budget_exhausted, and exactly one heal-queue entry is pushed.
        let graph = make_domain(TestGraphAdapter::with_guests(vec![GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "flappy".into(),
            role: "membrane".into(),
            config_json: json!({ "command": "target/debug/membrane-telegram" }).to_string(),
            is_active: true,
            active_pid: None,
            last_active_at: None,
        }]));
        let heal = Arc::new(MockHealQueue::new());
        let manager = GuestManager::new(
            "test-hotel",
            graph.clone(),
            Box::new(MockMaterializer::new(HashMap::new())),
        )
        .with_heal_queue(heal.clone());

        // Fake clock: all six attempts fall inside a single sliding window.
        let base = 10_000u64;
        for i in 0..RESPAWN_BUDGET_MAX {
            assert_eq!(
                manager.check_heal_restart_budget_at("flappy", base + i as u64),
                HealRestartVerdict::Allowed,
                "heal restart {i} should be allowed within budget"
            );
        }
        // The sixth (RESPAWN_BUDGET_MAX + 1) breaches → skipped.
        assert_eq!(
            manager.check_heal_restart_budget_at("flappy", base + RESPAWN_BUDGET_MAX as u64),
            HealRestartVerdict::Denied,
            "the 6th heal restart in the window must be skipped"
        );

        // Breach is marked in the graph...
        let state = graph
            .get_config_value("supervision_state:test-hotel:flappy")
            .expect("config read")
            .expect("supervision_state should be set");
        assert!(state.contains("respawn_budget_exhausted"));

        // ...and surfaced to the heal queue exactly once (StillExhausted must not re-push).
        let _ =
            manager.check_heal_restart_budget_at("flappy", base + RESPAWN_BUDGET_MAX as u64 + 1);
        let pushes = heal.pushes.lock().unwrap();
        assert_eq!(
            pushes.len(),
            1,
            "only the breaching transition files a heal entry"
        );
        assert_eq!(pushes[0].0, "flappy");
    }

    #[tokio::test]
    async fn heal_restart_budget_resumes_after_clean_window() {
        // After a full clean window since the breach, the heal-restart budget
        // cools down: the guest may be restarted again and the graph marker is cleared.
        let graph = make_domain(TestGraphAdapter::with_guests(vec![GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "flappy".into(),
            role: "membrane".into(),
            config_json: json!({ "command": "target/debug/membrane-telegram" }).to_string(),
            is_active: true,
            active_pid: None,
            last_active_at: None,
        }]));
        let manager = GuestManager::new(
            "test-hotel",
            graph.clone(),
            Box::new(MockMaterializer::new(HashMap::new())),
        );

        let base = 10_000u64;
        for i in 0..RESPAWN_BUDGET_MAX {
            let _ = manager.check_heal_restart_budget_at("flappy", base + i as u64);
        }
        let breach_at = base + RESPAWN_BUDGET_MAX as u64;
        assert_eq!(
            manager.check_heal_restart_budget_at("flappy", breach_at),
            HealRestartVerdict::Denied
        );
        // A full clean window later, restarts resume and the marker is cleared.
        assert_eq!(
            manager.check_heal_restart_budget_at("flappy", breach_at + RESPAWN_BUDGET_WINDOW_SECS),
            HealRestartVerdict::Allowed
        );
        assert!(
            graph
                .get_config_value("supervision_state:test-hotel:flappy")
                .expect("config read")
                .is_none(),
            "resumed restart must clear the exhausted marker"
        );
    }

    #[tokio::test]
    async fn reconcile_all_skips_respawn_when_guest_was_removed_after_snapshot() {
        let pid = "424243".to_string();
        let graph = make_domain(TestGraphAdapter::with_guests_cleared_on_second_list(vec![
            GuestRecord {
                hotel_name: "test-hotel".into(),
                guest_id: "guest-3".into(),
                role: "membrane".into(),
                config_json: json!({ "command": "target/debug/membrane-telegram" }).to_string(),
                is_active: true,
                active_pid: Some(pid.clone()),
                last_active_at: None,
            },
        ]));

        let mock = MockMaterializer::new(HashMap::from([(pid.clone(), false)]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        manager
            .reconcile_all()
            .await
            .expect("reconcile should succeed");

        assert_eq!(spawn_count.load(Ordering::SeqCst), 0);
        assert_eq!(reclaim_count.load(Ordering::SeqCst), 1);
        let guests = graph.list_guests("test-hotel", false).expect("list guests");
        assert!(guests.is_empty());
    }

    #[tokio::test]
    async fn reconcile_all_skips_spawn_when_guest_gains_live_pid_after_snapshot() {
        let initial = GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "membrane-gateway".into(),
            role: "membrane".into(),
            config_json: json!({ "command": "target/debug/membrane-telegram" }).to_string(),
            is_active: true,
            active_pid: None,
            last_active_at: None,
        };
        let mut replacement = initial.clone();
        replacement.active_pid = Some("replacement-pid".into());
        let graph = make_domain(TestGraphAdapter::with_guest_replaced_on_second_list(
            initial,
            replacement,
        ));

        let mock = MockMaterializer::new(HashMap::from([("replacement-pid".to_string(), true)]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph, Box::new(mock));

        manager
            .reconcile_all()
            .await
            .expect("reconcile should succeed");

        assert_eq!(
            spawn_count.load(Ordering::SeqCst),
            0,
            "a replacement that became live while the supervisor waited must not be duplicated"
        );
        assert_eq!(reclaim_count.load(Ordering::SeqCst), 0);
    }

    // ── Heal-the-healer: dispatcher heartbeat watchdog (S2) ────────────────

    #[test]
    fn parse_heartbeat_epoch_secs_is_defensive() {
        assert_eq!(
            parse_heartbeat_epoch_secs("1750000000"),
            Some(1_750_000_000)
        );
        assert_eq!(
            parse_heartbeat_epoch_secs("\"1750000000\""),
            Some(1_750_000_000)
        );
        assert_eq!(
            parse_heartbeat_epoch_secs("  1750000000  "),
            Some(1_750_000_000)
        );
        assert_eq!(parse_heartbeat_epoch_secs("not-a-number"), None);
        assert_eq!(parse_heartbeat_epoch_secs("\"nope\""), None);
    }

    #[test]
    fn dispatcher_heartbeat_staleness_present_heartbeat() {
        let now: u64 = 1_000_000;
        let now_i = now as i64;
        // Exactly at the boundary is still fresh.
        assert!(!dispatcher_heartbeat_is_stale(
            Some(now_i - HEAL_DISPATCHER_STALE_SECS as i64),
            0,
            now
        ));
        // One second past the boundary is stale.
        assert!(dispatcher_heartbeat_is_stale(
            Some(now_i - HEAL_DISPATCHER_STALE_SECS as i64 - 1),
            0,
            now
        ));
    }

    #[test]
    fn dispatcher_heartbeat_staleness_future_heartbeat_is_never_stale() {
        // Clock skew / a seconds-millis unit mismatch must not drive a
        // spurious restart — doctor surfaces the mismatch itself.
        let now: u64 = 1_000_000;
        assert!(!dispatcher_heartbeat_is_stale(
            Some(now as i64 + 50_000),
            0,
            now
        ));
    }

    #[test]
    fn dispatcher_heartbeat_staleness_absent_heartbeat_uses_pid_first_seen() {
        let now = 1_000_000;
        // PID observed recently: within the grace window, not stale yet.
        assert!(!dispatcher_heartbeat_is_stale(
            None,
            now - HEAL_DISPATCHER_STALE_SECS,
            now
        ));
        // PID observed long enough ago with STILL no heartbeat: stale.
        assert!(dispatcher_heartbeat_is_stale(
            None,
            now - HEAL_DISPATCHER_STALE_SECS - 1,
            now
        ));
    }

    fn heal_dispatcher_guest(guest_id: &str, active_pid: Option<&str>) -> GuestRecord {
        GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: guest_id.into(),
            role: HEAL_DISPATCHER_ROLE.into(),
            config_json: json!({ "command": "heal-dispatcher" }).to_string(),
            is_active: true,
            active_pid: active_pid.map(|s| s.to_string()),
            last_active_at: None,
        }
    }

    #[tokio::test]
    async fn heal_dispatcher_watchdog_ignores_fresh_heartbeat() {
        let pid = "12345".to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![heal_dispatcher_guest(
            "test-hotel:heal-dispatcher",
            Some(&pid),
        )]));
        graph
            .set_config_value(HEAL_DISPATCHER_HEARTBEAT_KEY, "1000")
            .expect("set heartbeat");

        let mock = MockMaterializer::new(HashMap::from([(pid.clone(), true)]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        // now - heartbeat = 30s, well under the 90s staleness threshold.
        manager
            .check_heal_dispatcher_heartbeat_at(1_030)
            .await
            .expect("watchdog tick");

        assert_eq!(spawn_count.load(Ordering::SeqCst), 0);
        assert_eq!(reclaim_count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn heal_dispatcher_watchdog_ignores_dead_pid() {
        // A dead PID is reconcile_all()'s job, not this watchdog's — even
        // with a stale heartbeat, an already-dead dispatcher must not be
        // double-restarted here.
        let pid = "12345".to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![heal_dispatcher_guest(
            "test-hotel:heal-dispatcher",
            Some(&pid),
        )]));
        graph
            .set_config_value(HEAL_DISPATCHER_HEARTBEAT_KEY, "0")
            .expect("set heartbeat");

        let mock = MockMaterializer::new(HashMap::from([(pid.clone(), false)]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        manager
            .check_heal_dispatcher_heartbeat_at(1_000_000)
            .await
            .expect("watchdog tick");

        assert_eq!(spawn_count.load(Ordering::SeqCst), 0);
        assert_eq!(reclaim_count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn heal_dispatcher_watchdog_ignores_other_roles() {
        let pid = "12345".to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![GuestRecord {
            hotel_name: "test-hotel".into(),
            guest_id: "test-hotel:tool-runner".into(),
            role: "tool".into(),
            config_json: json!({ "command": "tool-runner" }).to_string(),
            is_active: true,
            active_pid: Some(pid.clone()),
            last_active_at: None,
        }]));
        // No heartbeat at all recorded — if this watchdog mistakenly matched
        // a non-heal-dispatcher guest, an absent heartbeat this long after
        // "first seen" would trigger a restart.
        let mock = MockMaterializer::new(HashMap::from([(pid.clone(), true)]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        manager
            .check_heal_dispatcher_heartbeat_at(1_000_000)
            .await
            .expect("watchdog tick");

        assert_eq!(spawn_count.load(Ordering::SeqCst), 0);
        assert_eq!(reclaim_count.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn heal_dispatcher_watchdog_restarts_wedged_dispatcher_and_files_heal_entry() {
        let pid = "12345".to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![heal_dispatcher_guest(
            "test-hotel:heal-dispatcher",
            Some(&pid),
        )]));
        graph
            .set_config_value(HEAL_DISPATCHER_HEARTBEAT_KEY, "1000")
            .expect("set heartbeat");

        let mock = MockMaterializer::new(HashMap::from([
            (pid.clone(), true),
            ("spawned-1".to_string(), true),
        ]));
        let spawn_count = mock.spawn_count.clone();
        let reclaim_count = mock.reclaim_count.clone();
        let heal = Arc::new(MockHealQueue::new());
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock))
            .with_heal_queue(heal.clone());

        // now - heartbeat = 91s, one second past the 90s staleness threshold.
        manager
            .check_heal_dispatcher_heartbeat_at(1_091)
            .await
            .expect("watchdog tick");

        assert_eq!(
            reclaim_count.load(Ordering::SeqCst),
            1,
            "wedged dispatcher must be killed"
        );
        assert_eq!(
            spawn_count.load(Ordering::SeqCst),
            1,
            "and respawned exactly once"
        );
        let pushes = heal.pushes.lock().unwrap();
        assert_eq!(pushes.len(), 1, "auto-restart must be filed, never silent");
        assert_eq!(pushes[0].0, "test-hotel:heal-dispatcher");
        assert!(pushes[0].1.contains("auto-restarted"));

        let guests = graph.list_guests("test-hotel", false).expect("list guests");
        assert_eq!(guests[0].active_pid.as_deref(), Some("spawned-1"));
    }

    #[tokio::test]
    async fn heal_dispatcher_watchdog_absent_heartbeat_past_grace_window_restarts() {
        // A dispatcher wedged before completing its FIRST cycle never writes
        // a heartbeat at all — this must still be caught, judged against how
        // long the PID has been observed, not left to run unchecked forever.
        let pid = "12345".to_string();
        let graph = make_domain(TestGraphAdapter::with_guests(vec![heal_dispatcher_guest(
            "test-hotel:heal-dispatcher",
            Some(&pid),
        )]));
        // No heartbeat key written at all.

        let mock = MockMaterializer::new(HashMap::from([
            (pid.clone(), true),
            ("spawned-1".to_string(), true),
        ]));
        let spawn_count = mock.spawn_count.clone();
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock));

        // First tick observes the PID (grace window starts at t=1000); still
        // within the grace window, so no restart yet.
        manager
            .check_heal_dispatcher_heartbeat_at(1_000)
            .await
            .expect("first tick");
        assert_eq!(spawn_count.load(Ordering::SeqCst), 0);

        // Past the grace window with the SAME pid still no heartbeat: restart.
        manager
            .check_heal_dispatcher_heartbeat_at(1_000 + HEAL_DISPATCHER_STALE_SECS + 1)
            .await
            .expect("second tick");
        assert_eq!(spawn_count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn heal_dispatcher_watchdog_stops_at_shared_respawn_budget_and_escalates() {
        // A dispatcher that never recovers (heartbeat permanently frozen) must
        // stop being auto-restarted once it hits the SAME respawn budget every
        // other heal/supervisor restart shares, and the budget exhaustion must
        // escalate exactly once — never a parallel/unbounded restart loop.
        let pid = "12345".to_string();
        let mut status = HashMap::from([(pid.clone(), true)]);
        for i in 1..=(RESPAWN_BUDGET_MAX + 2) {
            status.insert(format!("spawned-{i}"), true);
        }
        let graph = make_domain(TestGraphAdapter::with_guests(vec![heal_dispatcher_guest(
            "test-hotel:heal-dispatcher",
            Some(&pid),
        )]));
        graph
            .set_config_value(HEAL_DISPATCHER_HEARTBEAT_KEY, "0")
            .expect("set heartbeat");

        let mock = MockMaterializer::new(status);
        let spawn_count = mock.spawn_count.clone();
        let heal = Arc::new(MockHealQueue::new());
        let manager = GuestManager::new("test-hotel", graph.clone(), Box::new(mock))
            .with_heal_queue(heal.clone());

        // Ticks 60s apart: heartbeat frozen at 0 is always stale, and 60s
        // spacing accumulates RESPAWN_BUDGET_MAX attempts inside one 600s
        // sliding window (mirrors `heal_restart_budget_skips_and_marks_after_sixth_in_window`,
        // just with a wider, still sub-window, spacing to also exercise the
        // per-tick PID-first-seen bookkeeping across respawns).
        for i in 0..(RESPAWN_BUDGET_MAX + 2) {
            let now = 1_000 + (i as u64) * 60;
            manager
                .check_heal_dispatcher_heartbeat_at(now)
                .await
                .expect("watchdog tick");
        }

        assert_eq!(
            spawn_count.load(Ordering::SeqCst),
            RESPAWN_BUDGET_MAX,
            "heal-restarts must stop at the shared respawn budget"
        );

        let pushes = heal.pushes.lock().unwrap();
        // One heal_queue entry per successful auto-restart, plus exactly one
        // budget-exhaustion escalation — never silently absent, never doubled.
        assert_eq!(pushes.len(), RESPAWN_BUDGET_MAX + 1);
        assert!(
            pushes.last().unwrap().1.contains("exhausted"),
            "final push must be the budget-exhaustion escalation: {:?}",
            pushes.last()
        );

        let state = graph
            .get_config_value("supervision_state:test-hotel:test-hotel:heal-dispatcher")
            .expect("config read")
            .expect("supervision_state should be set");
        assert!(state.contains("respawn_budget_exhausted"));
    }

    #[test]
    fn stdout_health_signal_matches_error_level_with_ansi() {
        // Real journal sample shape: tracing fmt with ANSI color codes.
        let line = "\u{1b}[2m2026-07-20T13:20:12.050455Z\u{1b}[0m \u{1b}[31mERROR\u{1b}[0m \u{1b}[2mmembrane_discord\u{1b}[0m\u{1b}[2m:\u{1b}[0m Failed to handle agent reply: Discord API error 405 Method Not Allowed";
        assert!(stdout_line_is_health_signal(line));
    }

    #[test]
    fn stdout_health_signal_matches_warn_with_auth_marker() {
        let line = "\u{1b}[33m WARN\u{1b}[0m memory_core::rest_client: Cross-scope activation failed for vault; continuing with others vault=self_agent-beacon error=HTTP status client error (401 Unauthorized) for url (http://127.0.0.1:8475/api/activate)";
        assert!(stdout_line_is_health_signal(line));
    }

    #[test]
    fn stdout_health_signal_skips_info_and_plain_warn() {
        assert!(!stdout_line_is_health_signal(
            "2026-07-20T13:20:12Z  INFO agent_core::runtime::turn_loop: Agent dispatch: action peek"
        ));
        // A WARN without an auth/API marker stays log-only (e.g. the mesh
        // EMSGSIZE broadcast warns every 30s — pure noise for the heal queue).
        assert!(!stdout_line_is_health_signal(
            "2026-07-20T13:18:55Z  WARN aiua::service::mesh_runtime: hotel-state broadcast to 100.79.239.64:13112: Message too long (os error 40)"
        ));
        // Message BODIES that merely contain the word "error" without an
        // ERROR level token do not match.
        assert!(!stdout_line_is_health_signal(
            "2026-07-20T13:20:12Z  INFO philote: tool result contained field error=none"
        ));
    }

    #[tokio::test]
    async fn guest_spawn_scrubs_vault_master_key_and_unlisted_env() {
        let _env_lock = crate::service::ipc::tests::ipc_env_guard();
        let dump = std::env::temp_dir().join(format!(
            "philotic-guest-env-{}-{}.txt",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_file(&dump);
        let guards = [
            EnvGuard::set("PHILOTIC_VAULT_MASTER_KEY", "parent-vault-must-not-leak"),
            EnvGuard::set(
                "PHILOTIC_MEMGRAPH_PASSWORD",
                "parent-memgraph-must-not-leak",
            ),
            EnvGuard::set("PHILOTIC_BIN_DIR", "/opt/philotic/bin-synthetic"),
            EnvGuard::set("PHILOTIC_SYNTHETIC_INHERITED_MARKER", "not-on-allowlist"),
            EnvGuard::set("LISTEN_FDS", "1"),
            EnvGuard::set("LISTEN_PID", "1"),
            EnvGuard::set("LISTEN_FDNAMES", "philotic-approval"),
        ];
        let script = format!("env | sort > '{}'", dump.display());
        let mut materializer = LocalProcessMaterializer::new(":memory:");
        let guest_id = "env-scrub-guest";
        materializer
            .spawn_guest(
                guest_id,
                &json!({
                    "command": "/bin/sh",
                    "args": ["-c", script],
                    "env": {
                        "GUEST_CONFIG_MARKER": "from-config",
                        "PHILOTIC_VAULT_MASTER_KEY": "config-vault-must-not-win",
                        "PHILOTIC_MEMGRAPH_PASSWORD": "from-guest-config",
                        "LISTEN_FDS": "9"
                    }
                }),
            )
            .await
            .expect("spawn guest");

        let mut body = String::new();
        for _ in 0..50 {
            if let Ok(text) = std::fs::read_to_string(&dump) {
                if text.contains("GUEST_CONFIG_MARKER=") {
                    body = text;
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        let _ = materializer.reclaim_guest(guest_id).await;
        let _ = std::fs::remove_file(&dump);
        drop(guards);

        assert!(
            body.contains("GUEST_CONFIG_MARKER=from-config"),
            "explicit guest config should survive the scrub, got {body:?}"
        );
        assert!(
            body.contains("PHILOTIC_BIN_DIR=/opt/philotic/bin-synthetic"),
            "allowlisted hotel env should be copied, got {body:?}"
        );
        assert!(
            body.contains("PHILOTIC_MEMGRAPH_PASSWORD=from-guest-config"),
            "a secret placed in that guest's config is explicit, not inherited, got {body:?}"
        );
        assert!(!body.contains("parent-vault-must-not-leak"), "{body}");
        assert!(!body.contains("config-vault-must-not-win"), "{body}");
        assert!(!body.contains("parent-memgraph-must-not-leak"), "{body}");
        assert!(!body.contains("not-on-allowlist"), "{body}");
        assert!(!body.contains("LISTEN_FDS="), "{body}");
        assert!(!body.contains("LISTEN_PID="), "{body}");
        assert!(!body.contains("LISTEN_FDNAMES="), "{body}");
    }

    /// Restores one env var on drop. Tests using it must also hold the crate's
    /// shared test env lock (`ipc_env_guard`): these set the vault master key to
    /// synthetic values, which broke unrelated vault tests running in parallel.
    struct EnvGuard {
        key: &'static str,
        prev: Option<std::ffi::OsString>,
    }

    impl EnvGuard {
        fn set(key: &'static str, value: &str) -> Self {
            let prev = std::env::var_os(key);
            unsafe { std::env::set_var(key, value) };
            Self { key, prev }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            unsafe {
                match self.prev.take() {
                    Some(value) => std::env::set_var(self.key, value),
                    None => std::env::remove_var(self.key),
                }
            }
        }
    }

    #[tokio::test]
    async fn philotic_web_gets_a_mode_0400_key_file_and_other_guests_do_not() {
        let _env_lock = crate::service::ipc::tests::ipc_env_guard();
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("philotic-web");
        std::fs::write(&bin, "#!/bin/sh\nenv | sort > \"$1\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&bin).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&bin, perms).unwrap();
        }
        let web_dump = dir.path().join("web.env");
        let other_dump = dir.path().join("other.env");
        let key_file = dir.path().join("handed-key");
        let secret = "synthetic-not-a-secret";
        let _key = EnvGuard::set("PHILOTIC_VAULT_MASTER_KEY", secret);
        let _path = EnvGuard::set("PHILOTIC_WEB_VAULT_KEY_FILE", key_file.to_str().unwrap());
        let _handoff = EnvGuard::set("PHILOTIC_WEB_VAULT_KEY_FILE_HANDOFF", "1");
        let _separate = EnvGuard::set("PHILOTIC_WEB_SEPARATE_UNIT", "0");
        let mut materializer = LocalProcessMaterializer::new(":memory:");
        materializer
            .spawn_guest(
                "web",
                &json!({
                    "command": bin.to_str().unwrap(),
                    "args": [web_dump.to_str().unwrap()]
                }),
            )
            .await
            .unwrap();
        materializer
            .spawn_guest(
                "other",
                &json!({
                    "command": "/bin/sh",
                    "args": ["-c", format!("env | sort > '{}'", other_dump.display())]
                }),
            )
            .await
            .unwrap();
        let web_body = wait_for_dump(&web_dump);
        let other_body = wait_for_dump(&other_dump);
        let _ = materializer.reclaim_guest("web").await;
        let _ = materializer.reclaim_guest("other").await;
        assert!(
            !web_body.contains(secret),
            "web environment contained the vault key"
        );
        assert!(
            web_body.contains("PHILOTIC_VAULT_MASTER_KEY_FILE="),
            "{web_body}"
        );
        assert!(!other_body.contains(secret), "{other_body}");
        assert!(!other_body.contains("PHILOTIC_VAULT_MASTER_KEY_FILE="));
        let written = std::fs::read_to_string(&key_file).unwrap();
        assert_eq!(written, secret);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                std::fs::symlink_metadata(&key_file).unwrap().mode() & 0o777,
                0o400
            );
        }
    }

    #[tokio::test]
    async fn separate_web_unit_does_not_write_the_handoff_file() {
        let _env_lock = crate::service::ipc::tests::ipc_env_guard();
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("philotic-web");
        std::fs::write(&bin, "#!/bin/sh\nexit 0\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = std::fs::metadata(&bin).unwrap().permissions();
            perms.set_mode(0o755);
            std::fs::set_permissions(&bin, perms).unwrap();
        }
        let key_file = dir.path().join("must-not-exist");
        let _key = EnvGuard::set("PHILOTIC_VAULT_MASTER_KEY", "synthetic-not-a-secret");
        let _path = EnvGuard::set("PHILOTIC_WEB_VAULT_KEY_FILE", key_file.to_str().unwrap());
        let _flag = EnvGuard::set("PHILOTIC_WEB_SEPARATE_UNIT", "1");
        let mut materializer = LocalProcessMaterializer::new(":memory:");
        materializer
            .spawn_guest(
                "web",
                &json!({
                    "command": bin.to_str().unwrap()
                }),
            )
            .await
            .expect("separate-unit mode still lets a direct spawn return");
        let _ = materializer.reclaim_guest("web").await;
        assert!(!key_file.exists());
    }

    fn read_pid_file(path: &std::path::Path) -> u32 {
        for _ in 0..100 {
            if let Ok(text) = std::fs::read_to_string(path) {
                if let Ok(pid) = text.trim().parse::<u32>() {
                    return pid;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("no pid written to {}", path.display());
    }

    fn wait_until_gone(pid: u32) -> bool {
        for _ in 0..40 {
            if !LocalProcessMaterializer::pid_exists(pid) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    }

    fn kill_leftover(pid: u32) {
        let _ = std::process::Command::new("/bin/kill")
            .args(["-9", &pid.to_string()])
            .status();
    }

    #[test]
    fn process_group_is_opt_in_with_bounded_grace() {
        assert_eq!(guest_process_group_grace(&json!({"command": "x"})), None);
        assert_eq!(
            guest_process_group_grace(&json!({"process_group": false})),
            None
        );
        assert_eq!(
            guest_process_group_grace(&json!({"process_group": true})),
            Some(std::time::Duration::from_millis(
                DEFAULT_GROUP_STOP_GRACE_MS
            ))
        );
        assert_eq!(
            guest_process_group_grace(&json!({"process_group": true, "stop_grace_ms": 250})),
            Some(std::time::Duration::from_millis(250))
        );
        assert_eq!(
            guest_process_group_grace(&json!({"process_group": true, "stop_grace_ms": 9_999_999})),
            Some(std::time::Duration::from_millis(MAX_GROUP_STOP_GRACE_MS))
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn process_group_reclaim_retires_descendants() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");
        let mut materializer = LocalProcessMaterializer::new(":memory:");
        let leader = materializer
            .spawn_guest(
                "ig",
                &json!({
                    "command": "/bin/sh",
                    "args": ["-c", format!("sleep 300 & echo $! > '{}'; wait", pid_file.display())],
                    "process_group": true,
                    "stop_grace_ms": 2000
                }),
            )
            .await
            .unwrap();
        let grandchild = read_pid_file(&pid_file);
        assert!(LocalProcessMaterializer::pid_exists(grandchild));
        let pgid: i32 = leader.parse().unwrap();
        assert_eq!(unsafe { libc::getpgid(grandchild as i32) }, pgid);

        materializer.reclaim_guest("ig").await.unwrap();

        let gone = wait_until_gone(grandchild);
        if !gone {
            kill_leftover(grandchild);
        }
        assert!(gone, "grandchild {grandchild} outlived reclaim");
        assert!(live_group_members(pgid).is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn process_group_reclaim_escalates_when_sigterm_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("grandchild.pid");
        let mut materializer = LocalProcessMaterializer::new(":memory:");
        materializer
            .spawn_guest(
                "stubborn",
                &json!({
                    "command": "/bin/sh",
                    "args": ["-c", format!(
                        "trap '' TERM; sleep 300 & echo $! > '{}'; while :; do sleep 1; done",
                        pid_file.display()
                    )],
                    "process_group": true,
                    "stop_grace_ms": 300
                }),
            )
            .await
            .unwrap();
        let grandchild = read_pid_file(&pid_file);

        let started = std::time::Instant::now();
        materializer.reclaim_guest("stubborn").await.unwrap();

        let gone = wait_until_gone(grandchild);
        if !gone {
            kill_leftover(grandchild);
        }
        assert!(gone, "SIGKILL escalation left grandchild {grandchild}");
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn respawn_sweeps_a_dead_leaders_group() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("orphan.pid");
        let mut materializer = LocalProcessMaterializer::new(":memory:");
        // The leader exits at once and leaves a helper behind in its group.
        materializer
            .spawn_guest(
                "crashy",
                &json!({
                    "command": "/bin/sh",
                    "args": ["-c", format!("sleep 300 & echo $! > '{}'", pid_file.display())],
                    "process_group": true,
                    "stop_grace_ms": 500
                }),
            )
            .await
            .unwrap();
        let orphan = read_pid_file(&pid_file);
        assert!(LocalProcessMaterializer::pid_exists(orphan));

        // Respawn once the tracked leader has exited.
        let mut respawned = false;
        for _ in 0..40 {
            match materializer
                .spawn_guest(
                    "crashy",
                    &json!({"command": "/bin/sh", "args": ["-c", "exit 0"]}),
                )
                .await
            {
                Ok(_) => {
                    respawned = true;
                    break;
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(50)).await,
            }
        }
        assert!(respawned, "leader never exited");
        let gone = wait_until_gone(orphan);
        if !gone {
            kill_leftover(orphan);
        }
        assert!(
            gone,
            "respawn left the previous group's helper {orphan} running"
        );
        let _ = materializer.reclaim_guest("crashy").await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn default_reclaim_stays_pid_only() {
        // Documents the gap the opt-in closes: without "process_group", a
        // PID-only reclaim leaves the guest's helper running.
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("helper.pid");
        let mut materializer = LocalProcessMaterializer::new(":memory:");
        materializer
            .spawn_guest(
                "legacy",
                &json!({
                    "command": "/bin/sh",
                    "args": ["-c", format!("sleep 300 & echo $! > '{}'; wait", pid_file.display())]
                }),
            )
            .await
            .unwrap();
        let helper = read_pid_file(&pid_file);
        materializer.reclaim_guest("legacy").await.unwrap();
        let survived = LocalProcessMaterializer::pid_exists(helper);
        kill_leftover(helper);
        assert!(survived, "expected the PID-only path to miss the helper");
    }

    fn wait_for_dump(path: &std::path::Path) -> String {
        for _ in 0..50 {
            if let Ok(text) = std::fs::read_to_string(path) {
                if !text.is_empty() {
                    return text;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn strip_ansi_removes_sgr_sequences() {
        assert_eq!(
            strip_ansi("\u{1b}[31mERROR\u{1b}[0m plain \u{1b}[2mdim\u{1b}[0m"),
            "ERROR plain dim"
        );
        assert_eq!(strip_ansi("no escapes"), "no escapes");
    }
}
