//! Memory recall runner guest: `muninn.recall` v1.
//!
//! Serves exactly one read-only tool. It asks one Muninn vault, fixed in the
//! runner's own config, for the memories that match a query, and answers with
//! a fixed shape: `{memories: [{id, concept, content, tags, confidence}],
//! total_found}`. It never writes to Muninn, and the caller cannot choose the
//! vault, the server or anything else but the query and a small limit.
//!
//! The Hotel admits the caller (OAuth introspection, then the tool's binding)
//! and attaches a trust context to the task's top level. This runner reads
//! only that context, never anything inside `arguments`, and refuses every
//! call that is not an OAuth resource call with the `memory:recall` scope from
//! a subject on its own allowlist. The allowlist is default-deny: unset or
//! empty means every call is refused. Every refusal is the same
//! `not_permitted` answer, and every Muninn failure the same
//! `recall_unavailable` answer, so no Muninn or config text reaches a caller.
//!
//! Queries, memory content and subjects are never logged in clear.
//!
//! Self mode. A runner may instead serve each agent its own vault,
//! `self_agent-<agent>`, with a Muninn key per agent. The agent comes only
//! from the trust context, where the Hotel put it after checking the caller's
//! declared `agent` against the binding's roster for that app (OAuth client).
//! A self-mode runner refuses every call without an agent it holds a key for.

use anyhow::{Context, Result, ensure};
use async_trait::async_trait;
use datasource::controller::{
    CONTRACT_ERROR_MARKER, DatasourceProvider, DatasourceTask, ProviderOutput,
};
use philotic_client::RunnerToolDescriptor;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;
use tracing::{info, warn};

/// Exposed, runner and action name of the one tool this runner serves.
pub const TOOL: &str = "muninn.recall";
/// Descriptor version. The Membrane projection is keyed on name and version.
pub const VERSION: u32 = 1;
/// The OAuth scope the issuer grants for the Memory resource.
pub const REQUIRED_SCOPE: &str = "memory:recall";
/// One answer for every refused caller.
pub const NOT_PERMITTED: &str = "not_permitted";
/// One answer for every Muninn failure.
pub const RECALL_UNAVAILABLE: &str = "recall_unavailable";

const MAX_QUERY: usize = 500;
const MAX_LIMIT: u64 = 20;
const DEFAULT_LIMIT: u64 = 8;
/// Longest content returned per memory, in characters.
const MAX_CONTENT: usize = 4000;
const MAX_CONCEPT: usize = 300;
const MAX_TAGS: usize = 16;
const MAX_TAG: usize = 64;
/// Largest Muninn reply the runner will read.
pub(crate) const MAX_REPLY_BYTES: usize = 1 << 20;
pub(crate) const MUNINN_TIMEOUT: Duration = Duration::from_secs(3);

pub fn recall_descriptor() -> RunnerToolDescriptor {
    RunnerToolDescriptor {
        name: TOOL.into(),
        version: VERSION,
        read_only: true,
        description: "Recall memories that match a query, read-only, from your memory. Returns \
                      up to `limit` memories (default 8, at most 20), each with its id, concept, \
                      content, tags and confidence."
            .into(),
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["query"],
            "properties": {
                "query": {"type": "string", "minLength": 1, "maxLength": MAX_QUERY},
                "limit": {"type": "integer", "minimum": 1, "maximum": MAX_LIMIT}
            }
        }),
    }
}

/// Arguments as the descriptor allows them. The Membrane already validated
/// them; the runner checks again because it is the last line before Muninn.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    query: String,
    #[serde(default)]
    limit: Option<u64>,
}

fn parse_input(parameters: &Value) -> Result<(String, u64)> {
    let invalid = || anyhow::anyhow!("{CONTRACT_ERROR_MARKER} invalid muninn.recall arguments");
    let input: Input = serde_json::from_value(parameters.clone()).map_err(|_| invalid())?;
    let limit = input.limit.unwrap_or(DEFAULT_LIMIT);
    let chars = input.query.chars().count();
    if chars == 0
        || chars > MAX_QUERY
        || input.query.trim().is_empty()
        || !(1..=MAX_LIMIT).contains(&limit)
    {
        return Err(invalid());
    }
    Ok((input.query, limit))
}

/// The admitted caller, as the Hotel attested it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub subject_ref: String,
    pub client_id: String,
    /// The agent the Hotel admitted from the app's roster, if the binding
    /// names agents.
    pub agent: Option<String>,
}

/// Longest agent name, matching the Hotel's roster rule.
pub const MAX_AGENT: usize = 48;
/// Prefix of every agent's own vault.
pub const SELF_VAULT_PREFIX: &str = "self_agent-";

/// Agent names: `[a-z0-9_-]`, starting with a letter, at most 48 characters.
pub fn valid_agent(agent: &str) -> bool {
    agent.len() <= MAX_AGENT
        && agent.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && agent
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// The vault an agent's own memories live in.
pub fn self_vault(agent: &str) -> String {
    format!("{SELF_VAULT_PREFIX}{agent}")
}

/// Accept only a Hotel-built OAuth resource trust context for this tool's
/// scope that has not expired.
pub fn caller_from_trust(trust: Option<&Value>, now: u64) -> Option<Caller> {
    caller_with_scope(trust, now, REQUIRED_SCOPE)
}

/// As [`caller_from_trust`], for a tool bound to `scope`.
pub fn caller_with_scope(trust: Option<&Value>, now: u64, scope: &str) -> Option<Caller> {
    let trust = trust?.as_object()?;
    if trust.get("scheme")?.as_str()? != "oauth_resource"
        || trust.get("scope")?.as_str()? != scope
        || trust.get("expires_at")?.as_u64()? <= now
    {
        return None;
    }
    let subject_ref = trust.get("subject_ref")?.as_str()?;
    let client_id = trust.get("client_id")?.as_str()?;
    let hex32 = subject_ref.len() == 32 && subject_ref.bytes().all(|b| b.is_ascii_hexdigit());
    // An agent the Hotel attested must be well formed; a malformed one refuses
    // the call rather than being dropped.
    let agent = match trust.get("agent") {
        None => None,
        Some(agent) => Some(agent.as_str().filter(|a| valid_agent(a))?.to_owned()),
    };
    (hex32 && !client_id.is_empty()).then(|| Caller {
        subject_ref: subject_ref.to_owned(),
        client_id: client_id.to_owned(),
        agent,
    })
}

/// Where and as whom the runner recalls. Built once at start from the
/// runner's environment; nothing here comes from a caller.
#[derive(Clone)]
pub struct RecallConfig {
    /// Loopback Muninn base URL, e.g. `http://127.0.0.1:8475`.
    pub base_url: String,
    /// The one vault every recall reads.
    pub vault: String,
    /// Muninn bearer for that vault, read from a private file.
    pub token: zeroize::Zeroizing<String>,
    /// Hotel subject refs (32 hex) allowed to recall. Empty refuses everyone.
    pub subjects: Vec<String>,
    /// Self mode: a Muninn key per agent, each for that agent's own vault.
    /// Empty means the fixed `vault` above serves every caller. When set,
    /// only callers with an attested agent on this map are served, and the
    /// fixed vault is never read.
    pub agent_tokens: std::collections::BTreeMap<String, zeroize::Zeroizing<String>>,
}

impl std::fmt::Debug for RecallConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RecallConfig")
            .field("base_url", &self.base_url)
            .field("vault", &self.vault)
            .field("subjects", &self.subjects.len())
            .field("agents", &self.agent_tokens.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// Only plain-HTTP loopback Muninn: the runner never reaches off the host.
pub fn valid_base_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let host_port = rest.trim_end_matches('/');
    if host_port.contains('/') || host_port.contains('@') {
        return false;
    }
    let Some((host, port)) = host_port.rsplit_once(':') else {
        return false;
    };
    matches!(host, "127.0.0.1" | "[::1]") && port.parse::<u16>().is_ok_and(|port| port > 0)
}

/// Muninn vault names: `[a-z0-9_-]`, at most 64 characters.
pub fn valid_vault(vault: &str) -> bool {
    !vault.is_empty()
        && vault.len() <= 64
        && vault
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Parse a comma-separated subject allowlist. Any malformed entry fails the
/// whole list, so a typo cannot quietly widen or empty it.
pub fn parse_subjects(raw: &str) -> Result<Vec<String>> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            ensure!(
                s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()),
                "invalid subject ref in allowlist"
            );
            Ok(s.to_ascii_lowercase())
        })
        .collect()
}

/// Parse a self-mode map, `agent=/abs/token/file,...`. Each agent's key is
/// read from its own private file. Any malformed or repeated entry fails the
/// whole map.
pub fn parse_agent_tokens(
    raw: &str,
) -> Result<std::collections::BTreeMap<String, zeroize::Zeroizing<String>>> {
    let mut tokens = std::collections::BTreeMap::new();
    for entry in raw.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let (agent, path) = entry
            .split_once('=')
            .context("agent vault entry must be agent=/path/to/token")?;
        let agent = agent.trim();
        ensure!(valid_agent(agent), "invalid agent name in agent vault map");
        let token = read_private_token(Path::new(path.trim()))?;
        ensure!(
            tokens.insert(agent.to_owned(), token).is_none(),
            "agent named twice in agent vault map"
        );
    }
    Ok(tokens)
}

/// Read a secret from a private file: absolute path, regular file, not a
/// symlink, owned by this user, no group or other access.
pub fn read_private_token(path: &Path) -> Result<zeroize::Zeroizing<String>> {
    use std::io::Read;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    ensure!(path.is_absolute(), "token file must be an absolute path");
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .context("open token file")?;
    let meta = file.metadata()?;
    // SAFETY: geteuid has no preconditions and cannot fail.
    let euid = unsafe { libc::geteuid() };
    ensure!(
        meta.is_file() && meta.mode() & 0o077 == 0 && meta.uid() == euid && meta.len() <= 4096,
        "token file must be a private file owned by this user"
    );
    let mut raw = zeroize::Zeroizing::new(String::new());
    file.take(4097).read_to_string(&mut raw)?;
    let token = zeroize::Zeroizing::new(raw.trim_end_matches('\n').to_owned());
    ensure!(
        !token.is_empty() && token.len() <= 4096 && !token.chars().any(char::is_control),
        "invalid token file"
    );
    Ok(token)
}

#[derive(Serialize)]
struct ActivateRequest<'a> {
    vault: &'a str,
    context: [&'a str; 1],
    max_results: u64,
}

#[derive(Deserialize)]
struct ActivateResponse {
    total_found: u64,
    activations: Vec<ActivationItem>,
}

#[derive(Deserialize)]
struct ActivationItem {
    id: String,
    #[serde(default)]
    concept: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    confidence: f64,
}

pub(crate) fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The fixed answer shape. Only these keys ever leave the runner.
fn project(reply: ActivateResponse, limit: u64) -> Value {
    let memories: Vec<Value> = reply
        .activations
        .into_iter()
        .take(limit as usize)
        .map(|item| {
            let tags: Vec<String> = item
                .tags
                .iter()
                .take(MAX_TAGS)
                .map(|tag| clip(tag, MAX_TAG))
                .collect();
            json!({
                "id": clip(&item.id, 128),
                "concept": clip(&item.concept, MAX_CONCEPT),
                "content": clip(&item.content, MAX_CONTENT),
                "tags": tags,
                "confidence": if item.confidence.is_finite() {
                    item.confidence.clamp(0.0, 1.0)
                } else {
                    0.0
                },
            })
        })
        .collect();
    json!({"memories": memories, "total_found": reply.total_found})
}

/// Opaque ref for telemetry: never log a query or subject in clear.
pub(crate) fn reference(value: &str) -> String {
    blake3::hash(value.as_bytes()).to_hex()[..32].to_owned()
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub struct RecallProvider {
    config: RecallConfig,
    client: reqwest::Client,
    clock: fn() -> u64,
}

impl RecallProvider {
    pub fn new(config: RecallConfig) -> Result<Self> {
        ensure!(
            valid_base_url(&config.base_url),
            "Muninn URL must be loopback http"
        );
        ensure!(valid_vault(&config.vault), "invalid Muninn vault name");
        for agent in config.agent_tokens.keys() {
            ensure!(
                valid_agent(agent) && valid_vault(&self_vault(agent)),
                "invalid agent in agent vault map"
            );
        }
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(MUNINN_TIMEOUT)
            .no_proxy()
            .build()?;
        Ok(Self {
            config,
            client,
            clock: now_secs,
        })
    }

    #[cfg(test)]
    fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    fn permitted(&self, task: &DatasourceTask) -> Option<Caller> {
        let caller = caller_from_trust(task.trust.as_ref(), (self.clock)())?;
        let subject = caller.subject_ref.to_ascii_lowercase();
        self.config.subjects.contains(&subject).then_some(caller)
    }

    /// The vault and key for this caller. In self mode, only the caller's own
    /// agent vault; otherwise the one fixed vault.
    fn target(&self, caller: &Caller) -> Option<(String, &str)> {
        if self.config.agent_tokens.is_empty() {
            return Some((self.config.vault.clone(), self.config.token.as_str()));
        }
        let agent = caller.agent.as_deref()?;
        let token = self.config.agent_tokens.get(agent)?;
        Some((self_vault(agent), token.as_str()))
    }

    async fn activate(
        &self,
        vault: &str,
        token: &str,
        query: &str,
        limit: u64,
    ) -> Result<ActivateResponse> {
        let url = format!(
            "{}/api/activate",
            self.config.base_url.trim_end_matches('/')
        );
        let mut response = self
            .client
            .post(url)
            .bearer_auth(token)
            .json(&ActivateRequest {
                vault,
                context: [query],
                max_results: limit,
            })
            .send()
            .await?
            .error_for_status()?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(
                bytes.len() + chunk.len() <= MAX_REPLY_BYTES,
                "oversized Muninn reply"
            );
            bytes.extend_from_slice(&chunk);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }

    /// The whole decision: arguments, caller, then one read from Muninn.
    pub async fn answer(&self, task: &DatasourceTask) -> Result<Value> {
        ensure!(
            task.kind.as_str() == TOOL,
            "memory runner serves only {TOOL}"
        );
        let (query, limit) = parse_input(&task.parameters)?;
        let query_ref = reference(&query);
        let Some((caller, (vault, token))) = self
            .permitted(task)
            .and_then(|caller| self.target(&caller).map(|target| (caller, target)))
        else {
            info!(event = "memory_recall", outcome = "not_permitted", %query_ref);
            return Ok(json!({"error": NOT_PERMITTED}));
        };
        let subject_ref = reference(&caller.subject_ref);
        let agent_ref = caller.agent.as_deref().map(reference).unwrap_or_default();
        match self.activate(&vault, token, &query, limit).await {
            Ok(reply) => {
                let answer = project(reply, limit);
                let returned = answer["memories"].as_array().map_or(0, Vec::len);
                info!(event = "memory_recall", outcome = "ok", returned, %query_ref,
                    %subject_ref, %agent_ref);
                Ok(answer)
            }
            Err(err) => {
                // The error text can name the URL; it stays in the runner's log.
                warn!(event = "memory_recall", outcome = "recall_unavailable", %query_ref,
                    "Muninn recall failed: {err:#}");
                Ok(json!({"error": RECALL_UNAVAILABLE}))
            }
        }
    }
}

#[async_trait]
impl DatasourceProvider for RecallProvider {
    fn id(&self) -> &str {
        "memory-recall"
    }

    fn tool_descriptors(&self) -> Vec<RunnerToolDescriptor> {
        vec![recall_descriptor()]
    }

    fn supports(&self, task: &DatasourceTask) -> bool {
        task.kind.as_str() == TOOL
    }

    async fn invoke(&self, task: &DatasourceTask) -> Result<ProviderOutput> {
        Ok(ProviderOutput::ResultSet(self.answer(task).await?))
    }
}

pub mod remember;

#[cfg(test)]
mod tests;
