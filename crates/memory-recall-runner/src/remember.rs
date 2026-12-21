//! Memory remember runner: `muninn.remember` v1, one write tool.
//!
//! Stores one memory in one Muninn vault fixed in the runner's own config
//! (the owner's personal vault), or, in self mode, in the calling agent's own
//! vault (`self_agent-<agent>`) with that agent's own key. The caller gives only a title (`concept`),
//! the text and a few tags: never the vault, the server, an id, confidence or
//! metadata. The Hotel admits the caller and attaches the trust context; this
//! runner reads only that, refuses anything but an OAuth resource call with
//! the `memory:remember` scope from a subject on its allowlist, and records
//! the app (`client_id`) and, where the Hotel attested one, the agent on each
//! memory, so every write made this way can be found and removed.
//!
//! Every refusal is `not_permitted`, every Muninn failure
//! `remember_unavailable`, and a caller over the write budget `rate_limited`.
//! Titles, text and subjects are never logged in clear.

use crate::{
    Caller, MAX_REPLY_BYTES, MUNINN_TIMEOUT, NOT_PERMITTED, RecallConfig, caller_with_scope,
    now_secs, reference, self_vault, valid_agent, valid_base_url, valid_vault,
};
use anyhow::{Result, ensure};
use async_trait::async_trait;
use datasource::controller::{
    CONTRACT_ERROR_MARKER, DatasourceProvider, DatasourceTask, ProviderOutput,
};
use philotic_client::RunnerToolDescriptor;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Mutex;
use tracing::{info, warn};

/// Runner and action name of the one tool this runner serves.
pub const TOOL: &str = "muninn.remember";
pub const VERSION: u32 = 1;
/// The OAuth scope the issuer grants for writes to the Memory resource.
pub const REQUIRED_SCOPE: &str = "memory:remember";
/// One answer for every Muninn failure.
pub const REMEMBER_UNAVAILABLE: &str = "remember_unavailable";
/// One answer for a caller over the write budget.
pub const RATE_LIMITED: &str = "rate_limited";
/// Tag added to every memory written through this runner.
pub const SOURCE_TAG: &str = "via:memory-mcp";

const MAX_CONCEPT: usize = 200;
const MAX_CONTENT: usize = 4000;
const MAX_TAGS: usize = 8;
const MAX_TAG: usize = 32;
/// The tag list arrives as one comma-separated string: the runner-tool
/// contract carries strings and integers only.
const MAX_TAGS_FIELD: usize = 300;
/// Writes allowed in any rolling minute, across all callers.
pub const WRITES_PER_MINUTE: usize = 20;

/// The descriptor a self-mode runner publishes: the same contract, saving to
/// the caller's own agent memory.
pub fn remember_own_descriptor() -> RunnerToolDescriptor {
    RunnerToolDescriptor {
        description: "Save one memory to your own agent memory, which only you recall: a short \
                      title (`concept`), the text (`content`) and up to 8 comma-separated tags \
                      (`tags`). Use it for what you learn about your own work. Returns the new \
                      memory's id."
            .into(),
        ..remember_descriptor()
    }
}

pub fn remember_descriptor() -> RunnerToolDescriptor {
    RunnerToolDescriptor {
        name: TOOL.into(),
        version: VERSION,
        read_only: false,
        description: "Save one memory to your personal memory: a short title (`concept`), the \
                      text (`content`) and up to 8 comma-separated tags (`tags`). Use it when you are asked to remember or \
                      log something, such as a practice session. Returns the new memory's id."
            .into(),
        input_schema: json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["concept", "content"],
            "properties": {
                "concept": {"type": "string", "minLength": 1, "maxLength": MAX_CONCEPT},
                "content": {"type": "string", "minLength": 1, "maxLength": MAX_CONTENT},
                "tags": {"type": "string", "minLength": 1, "maxLength": MAX_TAGS_FIELD}
            }
        }),
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    concept: String,
    content: String,
    #[serde(default)]
    tags: Option<String>,
}

struct Memory {
    concept: String,
    content: String,
    tags: Vec<String>,
}

/// A tag is plain: lowercase letters, digits, `-`, `_`, `:` and `.`.
fn valid_tag(tag: &str) -> bool {
    !tag.is_empty()
        && tag.chars().count() <= MAX_TAG
        && tag.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b':' | b'.')
        })
        && tag != SOURCE_TAG
}

fn parse_input(parameters: &Value) -> Result<Memory> {
    let invalid = || anyhow::anyhow!("{CONTRACT_ERROR_MARKER} invalid muninn.remember arguments");
    let input: Input = serde_json::from_value(parameters.clone()).map_err(|_| invalid())?;
    let text_ok = |text: &str, max: usize| {
        let chars = text.chars().count();
        chars > 0 && chars <= max && !text.trim().is_empty()
    };
    let tags: Vec<String> = match &input.tags {
        None => Vec::new(),
        Some(raw) if raw.chars().count() <= MAX_TAGS_FIELD => {
            raw.split(',').map(|tag| tag.trim().to_owned()).collect()
        }
        Some(_) => return Err(invalid()),
    };
    let unique = {
        let mut sorted = tags.clone();
        sorted.sort();
        sorted.dedup();
        sorted.len() == tags.len()
    };
    if !text_ok(&input.concept, MAX_CONCEPT)
        || input.concept.chars().any(char::is_control)
        || !text_ok(&input.content, MAX_CONTENT)
        || tags.len() > MAX_TAGS
        || !unique
        || !tags.iter().all(|tag| valid_tag(tag))
    {
        return Err(invalid());
    }
    Ok(Memory {
        concept: input.concept,
        content: input.content,
        tags,
    })
}

#[derive(Serialize)]
struct WriteRequest<'a> {
    vault: &'a str,
    concept: &'a str,
    content: &'a str,
    tags: Vec<&'a str>,
    metadata: Value,
}

#[derive(Deserialize)]
struct WriteResponse {
    id: String,
    #[serde(default)]
    hint: Option<String>,
}

pub struct RememberProvider {
    config: RecallConfig,
    client: reqwest::Client,
    clock: fn() -> u64,
    recent: Mutex<VecDeque<u64>>,
}

impl RememberProvider {
    /// Writes go to the one fixed vault or, in self mode, only to the calling
    /// agent's own vault with its own key.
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
            recent: Mutex::default(),
        })
    }

    #[cfg(test)]
    pub(crate) fn with_clock(mut self, clock: fn() -> u64) -> Self {
        self.clock = clock;
        self
    }

    /// Take one write from the rolling one-minute budget.
    fn within_budget(&self, now: u64) -> bool {
        let mut recent = self
            .recent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while recent.front().is_some_and(|at| *at + 60 <= now) {
            recent.pop_front();
        }
        if recent.len() >= WRITES_PER_MINUTE {
            return false;
        }
        recent.push_back(now);
        true
    }

    /// The vault and key for this caller: in self mode only the caller's own
    /// agent vault, otherwise the one fixed vault.
    fn target(&self, caller: &Caller) -> Option<(String, &str)> {
        if self.config.agent_tokens.is_empty() {
            return Some((self.config.vault.clone(), self.config.token.as_str()));
        }
        let agent = caller.agent.as_deref()?;
        let token = self.config.agent_tokens.get(agent)?;
        Some((self_vault(agent), token.as_str()))
    }

    async fn write(&self, token: &str, body: &WriteRequest<'_>) -> Result<WriteResponse> {
        let url = format!("{}/api/engrams", self.config.base_url.trim_end_matches('/'));
        let mut response = self
            .client
            .post(url)
            .bearer_auth(token)
            .json(body)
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
        let reply: WriteResponse = serde_json::from_slice(&bytes)?;
        ensure!(
            !reply.id.is_empty() && reply.id.len() <= 128,
            "unexpected Muninn id"
        );
        Ok(reply)
    }

    /// The whole decision: arguments, caller, budget, then one write.
    pub async fn answer(&self, task: &DatasourceTask) -> Result<Value> {
        ensure!(
            task.kind.as_str() == TOOL,
            "remember runner serves only {TOOL}"
        );
        let input = parse_input(&task.parameters)?;
        let concept_ref = reference(&input.concept);
        let now = (self.clock)();
        // Every write records the agent the Hotel admitted: a binding without
        // an agent roster cannot write.
        let Some((caller, (vault, token))) =
            caller_with_scope(task.trust.as_ref(), now, REQUIRED_SCOPE)
                .filter(|caller| {
                    caller.agent.is_some()
                        && self
                            .config
                            .subjects
                            .contains(&caller.subject_ref.to_ascii_lowercase())
                })
                .and_then(|caller| {
                    let target = self.target(&caller)?;
                    Some((caller.clone(), target))
                })
        else {
            info!(event = "memory_remember", outcome = "not_permitted", %concept_ref);
            return Ok(json!({"error": NOT_PERMITTED}));
        };
        let subject_ref = reference(&caller.subject_ref);
        let agent = caller.agent.as_deref().unwrap_or_default();
        let agent_ref = reference(agent);
        if !self.within_budget(now) {
            info!(event = "memory_remember", outcome = "rate_limited", %concept_ref, %subject_ref);
            return Ok(json!({"error": RATE_LIMITED}));
        }
        let mut tags: Vec<&str> = input.tags.iter().map(String::as_str).collect();
        tags.push(SOURCE_TAG);
        // Provenance the runner, not the caller, writes.
        let metadata = json!({"source": "memory-mcp", "client_id": caller.client_id,
            "agent": agent, "written_at": now});
        let body = WriteRequest {
            vault: &vault,
            concept: &input.concept,
            content: &input.content,
            tags,
            metadata,
        };
        match self.write(token, &body).await {
            Ok(reply) => {
                let duplicate = reply.hint.as_deref() == Some("duplicate_content");
                info!(event = "memory_remember", outcome = "ok", duplicate, %concept_ref,
                    %subject_ref, %agent_ref);
                Ok(json!({"id": reply.id, "stored": true, "duplicate": duplicate}))
            }
            Err(err) => {
                warn!(event = "memory_remember", outcome = "remember_unavailable", %concept_ref,
                    "Muninn write failed: {err:#}");
                Ok(json!({"error": REMEMBER_UNAVAILABLE}))
            }
        }
    }
}

#[async_trait]
impl DatasourceProvider for RememberProvider {
    fn id(&self) -> &str {
        "memory-remember"
    }

    fn tool_descriptors(&self) -> Vec<RunnerToolDescriptor> {
        if self.config.agent_tokens.is_empty() {
            vec![remember_descriptor()]
        } else {
            vec![remember_own_descriptor()]
        }
    }

    fn supports(&self, task: &DatasourceTask) -> bool {
        task.kind.as_str() == TOOL
    }

    async fn invoke(&self, task: &DatasourceTask) -> Result<ProviderOutput> {
        Ok(ProviderOutput::ResultSet(self.answer(task).await?))
    }
}

#[cfg(test)]
mod tests;
