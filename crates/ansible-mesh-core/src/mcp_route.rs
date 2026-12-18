//! MCP membrane routing types — projected from each philote's agent-graph.
//!
//! These types are the shared contract between the agent-graph (source of truth),
//! the hotel (propagator), and the membrane-mcp guest (enforcement point).
//!
//! # Security invariant
//!
//! No secret material lives here. `McpTokenGrant.vault_ref` is a vault key
//! pointer; the actual BLAKE3 hash of the token lives only in the vault.

use serde::{Deserialize, Serialize};

// ── Route record ─────────────────────────────────────────────────────────────

/// One tool exported by a philote through the MCP membrane.
///
/// Stored in the agent-graph under the owning agent's identity and projected
/// to the membrane via IPC (`UpdateMcpRoutes`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpRouteRecord {
    /// The agent that owns (and can modify) this route.
    pub agent_id: String,
    /// Tool name as exposed to MCP clients (e.g. `"search_docs"`).
    pub tool_name: String,
    /// Human-readable description forwarded in `tools/list`.
    pub description: String,
    /// JSON Schema object describing the tool's input arguments.
    pub input_schema: serde_json::Value,
    /// Where incoming calls are dispatched.
    pub target: McpRouteTarget,
    /// Per-route security policy. No secret material stored here.
    pub security: McpRouteSecurity,
    /// Unix epoch (seconds). Used for LWW when the hotel merges updates.
    pub updated_at: u64,
}

// ── Dispatch target ───────────────────────────────────────────────────────────

/// Where the membrane should send an incoming `tools/call` for this route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum McpRouteTarget {
    /// Local, version-pinned runner definition. Hotel authorization and live
    /// registration are rechecked for discovery and every invocation.
    RunnerTool {
        runner_id: String,
        tool_name: String,
        version: u32,
    },
    /// Fixed native memory runner, with signed delegated authority. Config-driven only.
    NativeMemory {
        runner_id: String,
        target_node: String,
    },
    /// Route to a running philote (cognitive loop guest).
    /// `target_node` pins the dispatch to a specific hotel node_id for cross-hotel routing.
    /// When absent the dispatch is local (same hotel as membrane-mcp).
    Philote {
        agent_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_node: Option<String>,
    },
    /// Route to a tool-runner tool ref (e.g. `"bash.exec@1"`).
    Tool { tool_ref: String },
    /// Route to a datasource guest (e.g. `"graph-datasource-01"`).
    Datasource { datasource_id: String },
    /// Route to an upstream MCP server registered with the MCP client fabric
    /// (`mcp-client-runner`, see `mcp_upstream`). The membrane dispatches the
    /// call as `mcp:<upstream_id>.<action>` with the authenticated caller
    /// (`mcp:<token_id>`) as `agent_id`, so the upstream's `grant_agents` and
    /// tool allowlist remain the authority. `target_node` pins the call to the
    /// hotel that owns the upstream (e.g. the Mac hotel for native Muninn /
    /// intel-graph); absent means local.
    ///
    /// Only supported on endpoint-config (`McpEndpointConfig`) tools, whose
    /// `FieldMap.action` names the remote tool.
    McpUpstream {
        upstream_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_node: Option<String>,
    },
}

/// Principal the membrane presents to downstream guests for an MCP caller
/// authenticated with `token_id`. Upstream `grant_agents` entries use this form.
pub fn mcp_caller_principal(token_id: &str) -> String {
    format!("mcp:{token_id}")
}

// ── Security envelope ─────────────────────────────────────────────────────────

/// Per-route security policy. Stored in the agent-graph; projected to membrane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpRouteSecurity {
    /// How incoming callers authenticate for this specific route.
    pub auth: McpAuthScheme,
    /// Rate limit applied across all callers (regardless of token).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_allotment: Option<McpCallAllotment>,
    /// If true, every call parks as WaitingApproval before dispatch.
    #[serde(default)]
    pub require_approval: bool,
}

/// Authentication scheme for a single route.
///
/// `hmac_sha256` was removed in the MCP membrane hardening: it was
/// provisionable but never callable (filtered from `tools/list`, rejected on
/// `tools/call`), so a config carrying it could not authenticate anyone.
/// Deserializing a stored `hmac_sha256` scheme now fails with serde's
/// unknown-variant error — re-provision with `bearer_token`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "scheme", rename_all = "snake_case")]
pub enum McpAuthScheme {
    /// Each caller presents a bearer token. Membrane fetches the BLAKE3 hash
    /// from the vault and compares in constant time.
    BearerToken { grants: Vec<McpTokenGrant> },
    /// One OAuth protected resource. The membrane authenticates the caller
    /// with the issuer and forwards an attested [`McpOAuthPrincipal`]; the
    /// hotel admits it against this binding. Only native runner tools accept
    /// it today; every other path fails closed.
    #[serde(rename = "oauth_resource")]
    OAuthResource(McpOAuthResource),
    /// No authentication — only valid for loopback/internal routes.
    None,
}

/// Longest token lifetime the hotel accepts from an OAuth principal, in
/// seconds. Matches the native-memory resource contract.
pub const MCP_OAUTH_MAX_TOKEN_LIFETIME_SECS: u64 = 900;

/// Pinned OAuth protected-resource binding for an MCP tool or endpoint.
///
/// Contains no secret material. `allowed_clients` and `allowed_subjects` are
/// exact allowlists; an empty list admits nobody.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpOAuthResource {
    /// Issuer origin, `https://host` with no path or trailing slash.
    pub issuer: String,
    /// Exact resource indicator and token audience, e.g.
    /// `https://mcp.example/intelligraph/mcp`.
    pub resource: String,
    /// The one scope a token must carry for this binding.
    pub scope: String,
    pub allowed_clients: Vec<String>,
    pub allowed_subjects: Vec<String>,
    /// Agents each client app may name in the `agent` argument, keyed by
    /// OAuth `client_id`. The client id says which app is calling (Claude
    /// Duet, ChatGPT); the agent says which persona inside it. One connector
    /// token serves every agent in an app, so the agent is declared, not
    /// proven: this roster bounds which names each app may declare. Empty
    /// (the default) means the binding takes no agent argument at all.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub client_agents: std::collections::BTreeMap<String, Vec<String>>,
}

/// Name of the tool argument that carries the calling agent.
pub const MCP_AGENT_ARGUMENT: &str = "agent";
/// Longest agent name. Agent names are also Muninn vault suffixes.
pub const MCP_AGENT_MAX_LEN: usize = 48;

/// Agent names: `[a-z0-9_-]`, starting with a letter, at most 48 characters,
/// so `self_agent-<name>` stays a valid Muninn vault name.
pub fn valid_agent_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MCP_AGENT_MAX_LEN
        && name.as_bytes()[0].is_ascii_lowercase()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// Introspection result the membrane attests for one OAuth caller. It is
/// never parsed from caller-supplied claims; the hotel trusts it only from a
/// leased membrane connection, and only against a matching binding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpOAuthPrincipal {
    pub iss: String,
    pub sub: String,
    pub client_id: String,
    pub aud: String,
    pub scope: Vec<String>,
    pub iat: u64,
    pub exp: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant_version: Option<String>,
}

fn oauth_label(value: &str) -> bool {
    !value.is_empty() && value.len() <= 256 && value.bytes().all(|b| b.is_ascii_graphic())
}

fn https_origin_or_resource(value: &str, origin_only: bool) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    if !oauth_label(value) || value.contains(['?', '#', '@', '\\']) {
        return false;
    }
    let (host, path) = rest.split_once('/').map_or((rest, ""), |(h, p)| (h, p));
    if host.is_empty() {
        return false;
    }
    if origin_only {
        path.is_empty() && !value.ends_with('/')
    } else {
        !path.is_empty()
            && !path.ends_with('/')
            && !path
                .split('/')
                .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    }
}

impl McpOAuthResource {
    /// Structural check of the binding itself, independent of any caller.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !https_origin_or_resource(&self.issuer, true) {
            return Err("oauth binding issuer must be an https origin");
        }
        if !https_origin_or_resource(&self.resource, false) {
            return Err("oauth binding resource must be an exact https path");
        }
        if !oauth_label(&self.scope) || self.scope.contains(' ') {
            return Err("oauth binding scope must be one token");
        }
        if self.allowed_clients.is_empty()
            || self.allowed_subjects.is_empty()
            || !self
                .allowed_clients
                .iter()
                .chain(&self.allowed_subjects)
                .all(|v| oauth_label(v))
        {
            return Err("oauth binding needs exact client and subject allowlists");
        }
        for (client, agents) in &self.client_agents {
            if !self.allowed_clients.contains(client)
                || agents.is_empty()
                || agents.len() > 64
                || !agents.iter().all(|agent| valid_agent_name(agent))
            {
                return Err("oauth binding agent roster must name allowed clients and agents");
            }
        }
        Ok(())
    }

    /// Whether calls under this binding must name an agent.
    pub fn requires_agent(&self) -> bool {
        !self.client_agents.is_empty()
    }

    /// The agents an admitted client may name, if this binding has a roster.
    pub fn agents_for(&self, client_id: &str) -> Option<&[String]> {
        self.client_agents.get(client_id).map(Vec::as_slice)
    }

    /// Admit the agent a caller named, against the roster of the client the
    /// issuer vouched for. Without a roster no agent may be named; with one,
    /// the client must have a roster entry and the agent must be on it.
    pub fn admit_agent(
        &self,
        client_id: &str,
        agent: Option<&str>,
    ) -> Result<Option<String>, &'static str> {
        if !self.requires_agent() {
            return match agent {
                None => Ok(None),
                Some(_) => Err("binding takes no agent"),
            };
        }
        let roster = self
            .agents_for(client_id)
            .ok_or("client has no agent roster")?;
        let agent = agent.ok_or("agent required")?;
        if roster.iter().any(|known| known == agent) {
            Ok(Some(agent.to_owned()))
        } else {
            Err("agent not on client roster")
        }
    }

    /// Admit an attested principal at `now` (unix seconds). Returns the
    /// hotel-derived caller id; the caller never chooses it.
    pub fn admit(&self, principal: &McpOAuthPrincipal, now: u64) -> Result<String, &'static str> {
        self.validate()?;
        if principal.iss != self.issuer
            || principal.aud != self.resource
            || !self.allowed_clients.contains(&principal.client_id)
            || !self.allowed_subjects.contains(&principal.sub)
        {
            return Err("oauth principal outside binding");
        }
        if !principal.scope.iter().any(|scope| scope == &self.scope) {
            return Err("oauth principal lacks binding scope");
        }
        if principal.iat > now
            || principal.exp <= now
            || principal.exp <= principal.iat
            || principal.exp - principal.iat > MCP_OAUTH_MAX_TOKEN_LIFETIME_SECS
        {
            return Err("oauth principal expired or outside lifetime");
        }
        Ok(mcp_oauth_caller_id(principal))
    }
}

/// Stable caller id for an OAuth principal: issuer, client and subject only,
/// hashed so the subject never appears in clear in grants, logs or payloads.
pub fn mcp_oauth_caller_id(principal: &McpOAuthPrincipal) -> String {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    for part in [&principal.iss, &principal.client_id, &principal.sub] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    let digest = hash.finalize();
    let hex: String = digest[..16].iter().map(|b| format!("{b:02x}")).collect();
    format!("oauth-{hex}")
}

/// A single caller grant within a `BearerToken` auth scheme.
///
/// Contains no secret material. The raw token is shown to the operator once
/// at provisioning time (via vault) and never stored elsewhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpTokenGrant {
    /// Stable opaque label identifying this credential (e.g. `"claude-desktop"`).
    pub token_id: String,
    /// Vault key reference under which `BLAKE3(raw_token)` is stored.
    pub vault_ref: String,
    /// Optional capability scopes granted to this token.
    #[serde(default)]
    pub scopes: Vec<String>,
    /// Unix epoch (seconds) after which this grant is expired. None = no expiry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
    /// Per-token call budget. Tracked in-memory by the membrane; resets on restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allotment: Option<McpCallAllotment>,
}

/// A sliding-window call budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCallAllotment {
    /// Maximum calls allowed within `window_secs`.
    pub max_per_window: u32,
    /// Window size in seconds.
    pub window_secs: u64,
}

// ── Wire types for IPC projection ─────────────────────────────────────────────

/// Hotel → membrane push: replace one agent's entire route set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpRouteUpdate {
    pub agent_id: String,
    pub routes: Vec<McpRouteRecord>,
}

/// Hotel → membrane push: remove all routes owned by this agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpRouteRevoke {
    pub agent_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<T: Serialize + for<'de> Deserialize<'de> + std::fmt::Debug + PartialEq>(v: &T) {
        let json = serde_json::to_string(v).unwrap();
        let back: T = serde_json::from_str(&json).unwrap();
        assert_eq!(*v, back);
    }

    #[test]
    fn route_target_variants() {
        round_trip(&McpRouteTarget::Philote {
            agent_id: "bjork-01".into(),
            target_node: None,
        });
        round_trip(&McpRouteTarget::Philote {
            agent_id: "bjork-01".into(),
            target_node: Some("local-telegram-aiua-01".into()),
        });
        round_trip(&McpRouteTarget::Tool {
            tool_ref: "bash.exec@1".into(),
        });
        round_trip(&McpRouteTarget::Datasource {
            datasource_id: "graph-datasource-01".into(),
        });
        round_trip(&McpRouteTarget::McpUpstream {
            upstream_id: "muninn-local".into(),
            target_node: Some("mac-jane-aiua-01".into()),
        });
    }

    #[test]
    fn mcp_upstream_target_wire_shape() {
        let v = serde_json::json!({ "kind": "mcp_upstream", "upstream_id": "intel-graph" });
        let t: McpRouteTarget = serde_json::from_value(v).unwrap();
        assert_eq!(
            t,
            McpRouteTarget::McpUpstream {
                upstream_id: "intel-graph".into(),
                target_node: None,
            }
        );
        assert_eq!(mcp_caller_principal("claude-cloud"), "mcp:claude-cloud");
    }

    fn oauth_binding() -> McpOAuthResource {
        McpOAuthResource {
            issuer: "https://issuer.example".into(),
            resource: "https://mcp.example/intelligraph/mcp".into(),
            scope: "intelligraph:task.read".into(),
            allowed_clients: vec!["claude".into()],
            allowed_subjects: vec!["owner".into()],
            client_agents: Default::default(),
        }
    }

    fn rostered_binding() -> McpOAuthResource {
        let mut binding = oauth_binding();
        binding.allowed_clients.push("chatgpt".into());
        binding
            .client_agents
            .insert("claude".into(), vec!["valentine".into(), "nora".into()]);
        binding
            .client_agents
            .insert("chatgpt".into(), vec!["priti".into()]);
        binding
    }

    #[test]
    fn agent_roster_round_trips_and_old_bindings_still_parse() {
        let scheme = McpAuthScheme::OAuthResource(rostered_binding());
        round_trip(&scheme);
        let wire = serde_json::to_value(McpAuthScheme::OAuthResource(oauth_binding())).unwrap();
        assert!(
            wire.get("client_agents").is_none(),
            "empty roster is omitted"
        );
        let back: McpAuthScheme = serde_json::from_value(wire).unwrap();
        assert_eq!(back, McpAuthScheme::OAuthResource(oauth_binding()));
    }

    #[test]
    fn agent_roster_validation() {
        assert!(rostered_binding().validate().is_ok());
        let mut stranger = rostered_binding();
        stranger
            .client_agents
            .insert("not-allowed".into(), vec!["x".into()]);
        assert!(
            stranger.validate().is_err(),
            "roster for a client outside the allowlist"
        );
        let mut empty = rostered_binding();
        empty.client_agents.insert("claude".into(), vec![]);
        assert!(empty.validate().is_err());
        for bad in [
            "",
            "Valentine",
            "1nora",
            "a b",
            "nora/../x",
            &"a".repeat(49),
        ] {
            let mut binding = rostered_binding();
            binding
                .client_agents
                .insert("claude".into(), vec![bad.into()]);
            assert!(binding.validate().is_err(), "accepted agent {bad:?}");
        }
        assert!(valid_agent_name("self-check_2"));
    }

    #[test]
    fn agent_admission_follows_the_client_roster() {
        let binding = rostered_binding();
        assert_eq!(
            binding.admit_agent("claude", Some("valentine")).unwrap(),
            Some("valentine".into())
        );
        assert_eq!(
            binding.admit_agent("chatgpt", Some("priti")).unwrap(),
            Some("priti".into())
        );
        // An app can never name another app's agent.
        assert!(binding.admit_agent("chatgpt", Some("valentine")).is_err());
        assert!(binding.admit_agent("claude", Some("priti")).is_err());
        assert!(
            binding.admit_agent("claude", None).is_err(),
            "agent required"
        );
        let mut partial = rostered_binding();
        partial.client_agents.remove("chatgpt");
        assert!(partial.admit_agent("chatgpt", Some("priti")).is_err());
        // Without a roster the binding takes no agent at all.
        let plain = oauth_binding();
        assert_eq!(plain.admit_agent("claude", None).unwrap(), None);
        assert!(plain.admit_agent("claude", Some("valentine")).is_err());
    }

    fn oauth_principal() -> McpOAuthPrincipal {
        McpOAuthPrincipal {
            iss: "https://issuer.example".into(),
            sub: "owner".into(),
            client_id: "claude".into(),
            aud: "https://mcp.example/intelligraph/mcp".into(),
            scope: vec!["intelligraph:task.read".into()],
            iat: 100,
            exp: 400,
            grant_version: Some("0:1".into()),
        }
    }

    #[test]
    fn oauth_resource_wire_shape_and_round_trip() {
        let scheme = McpAuthScheme::OAuthResource(oauth_binding());
        let wire = serde_json::to_value(&scheme).unwrap();
        assert_eq!(wire["scheme"], "oauth_resource");
        assert_eq!(wire["resource"], "https://mcp.example/intelligraph/mcp");
        round_trip(&scheme);
    }

    #[test]
    fn oauth_admit_accepts_exact_principal_and_derives_caller() {
        let caller = oauth_binding().admit(&oauth_principal(), 200).unwrap();
        assert!(caller.starts_with("oauth-") && caller.len() == 38);
        assert!(!caller.contains("owner"), "subject never in clear");
        let mut other = oauth_principal();
        other.sub = "someone-else".into();
        let mut binding = oauth_binding();
        binding.allowed_subjects.push("someone-else".into());
        assert_ne!(binding.admit(&other, 200).unwrap(), caller);
    }

    #[test]
    fn oauth_admit_rejects_every_mismatch() {
        let binding = oauth_binding();
        type PrincipalEdit = Box<dyn Fn(&mut McpOAuthPrincipal)>;
        let cases: Vec<PrincipalEdit> = vec![
            Box::new(|p| p.iss = "https://evil.example".into()),
            Box::new(|p| p.aud = "https://mcp.example/memory/mcp".into()),
            Box::new(|p| p.aud = "https://mcp.example/intelligraph/mcp/".into()),
            Box::new(|p| p.aud = "https://mcp.example/mcp".into()),
            Box::new(|p| p.client_id = "chatgpt".into()),
            Box::new(|p| p.sub = "stranger".into()),
            Box::new(|p| p.scope = vec!["native-memory:recall".into()]),
            Box::new(|p| p.scope = vec![]),
            Box::new(|p| p.exp = 200),
            Box::new(|p| p.iat = 201),
            Box::new(|p| p.exp = p.iat + MCP_OAUTH_MAX_TOKEN_LIFETIME_SECS + 1),
        ];
        for (index, mutate) in cases.iter().enumerate() {
            let mut principal = oauth_principal();
            if index == 10 {
                principal.iat = 150;
            }
            mutate(&mut principal);
            assert!(
                binding.admit(&principal, 200).is_err(),
                "case {index} admitted"
            );
        }
    }

    #[test]
    fn oauth_binding_validation_fails_closed() {
        type ResourceEdit = Box<dyn Fn(&mut McpOAuthResource)>;
        let edits: Vec<ResourceEdit> = vec![
            Box::new(|b| b.issuer = "http://issuer.example".into()),
            Box::new(|b| b.issuer = "https://issuer.example/".into()),
            Box::new(|b| b.issuer = "https://issuer.example/path".into()),
            Box::new(|b| b.resource = "https://mcp.example".into()),
            Box::new(|b| b.resource = "https://mcp.example/intelligraph/mcp/".into()),
            Box::new(|b| b.resource = "https://mcp.example/a/../mcp".into()),
            Box::new(|b| b.resource = "https://mcp.example/mcp?x=1".into()),
            Box::new(|b| b.scope = "a b".into()),
            Box::new(|b| b.scope = String::new()),
            Box::new(|b| b.allowed_clients.clear()),
            Box::new(|b| b.allowed_subjects.clear()),
        ];
        for (index, edit) in edits.iter().enumerate() {
            let mut binding = oauth_binding();
            edit(&mut binding);
            assert!(binding.validate().is_err(), "edit {index} accepted");
            assert!(binding.admit(&oauth_principal(), 200).is_err());
        }
        assert!(oauth_binding().validate().is_ok());
    }

    #[test]
    fn token_grant_round_trip() {
        round_trip(&McpTokenGrant {
            token_id: "claude-desktop".into(),
            vault_ref: "mcp/routes/search/claude-desktop".into(),
            scopes: vec!["read".into()],
            expires_at: Some(9999999999),
            allotment: Some(McpCallAllotment {
                max_per_window: 100,
                window_secs: 60,
            }),
        });
    }

    #[test]
    fn full_route_record_round_trip() {
        round_trip(&McpRouteRecord {
            agent_id: "bjork-01".into(),
            tool_name: "search_docs".into(),
            description: "Search project documentation".into(),
            input_schema: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" }
                },
                "required": ["query"]
            }),
            target: McpRouteTarget::Philote {
                agent_id: "bjork-01".into(),
                target_node: None,
            },
            security: McpRouteSecurity {
                auth: McpAuthScheme::BearerToken {
                    grants: vec![McpTokenGrant {
                        token_id: "n8n-prod".into(),
                        vault_ref: "mcp/routes/search_docs/n8n-prod".into(),
                        scopes: vec![],
                        expires_at: None,
                        allotment: None,
                    }],
                },
                global_allotment: None,
                require_approval: false,
            },
            updated_at: 1_700_000_000,
        });
    }
}
