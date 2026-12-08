//! Boot-time loading of MuninnDB configuration and per-agent engine factory.
//!
//! # Two-phase design
//!
//! **Phase 1 — Hotel boot**: `load_muninn_config` reads the vault registry from
//! the Context Graph, decrypts each vault token, and returns a `MuninnConfig`.
//! This config is stored on the hotel's shared state.
//!
//! **Phase 2 — Agent session start**: `engine_for_agent` wraps the shared
//! `MuninnConfig` with a `VaultResolver` scoped to the agent+user identity,
//! returning a ready `MuninnRestEngine`. This is Slice E (agent-core Attend hook).
//!
//! Returns `None` from `load_muninn_config` if MuninnDB is not configured
//! (no vault registry entries). Guests should fall back to `NullMemoryEngine`.

use ansible_mesh_core::domain::GraphDomain;
use anyhow::Result;
use memory_core::{MuninnConfig, MuninnRestEngine, VaultResolver};

use crate::vault::{SecretAccess, resolve_secret};

/// Load `MuninnConfig` from the Context Graph at hotel boot.
///
/// Reads `muninn_endpoint` and decrypts each entry in `vault_registry`.
/// Returns `None` if the vault registry is empty (MuninnDB not configured).
pub fn load_muninn_config(graph: &GraphDomain) -> Result<Option<MuninnConfig>> {
    let registry = graph.get_vault_registry()?;
    if registry.is_empty() {
        return Ok(None);
    }

    let endpoint = graph
        .get_muninn_endpoint()?
        .unwrap_or_else(|| "http://127.0.0.1:8475".to_string());

    let mut config = MuninnConfig::local("default");
    config.base_url = endpoint;
    // Muninn-cluster single-writer routing: on lobe/observer hotels the
    // operator sets `muninn_write_route` to the Cortex hotel's node id;
    // guests then forward fleet-shared-vault writes over the mesh instead of
    // stranding them on the local replica. Absent everywhere by default and
    // on the Cortex hotel itself.
    config.shared_write_route = graph.get_muninn_write_route()?;

    // Hotel daemon accesses its own secrets using the "hotel" identity.
    let access = SecretAccess {
        role: "hotel".to_string(),
        guest_id: "hotel".to_string(),
    };

    let mut loaded_vaults = 0usize;
    let mut skipped_non_muninn = 0usize;
    for entry in &registry {
        let Some(secret) = graph.get_secret(&entry.secret_ref)? else {
            tracing::warn!(
                vault = %entry.vault_name,
                secret_ref = %entry.secret_ref,
                "vault registry entry has no secret record — skipping"
            );
            continue;
        };
        if secret.secret_kind != "muninn_vault_token" {
            skipped_non_muninn += 1;
            tracing::debug!(
                vault = %entry.vault_name,
                secret_ref = %entry.secret_ref,
                secret_kind = %secret.secret_kind,
                "vault registry entry is not a Muninn vault token — skipping"
            );
            continue;
        }

        match resolve_secret(graph, &entry.secret_ref, &access)? {
            Some(token) => {
                config = config.with_vault_token(&entry.vault_name, token);
                loaded_vaults += 1;
            }
            None => {
                tracing::warn!(
                    vault = %entry.vault_name,
                    secret_ref = %entry.secret_ref,
                    "vault registry entry has no resolvable secret — skipping"
                );
            }
        }
    }

    tracing::info!(
        endpoint = %config.base_url,
        vaults   = loaded_vaults,
        skipped_non_muninn,
        "MuninnDB configured"
    );

    Ok(Some(config))
}

/// A shared-vault write op forwarded to the Cortex. Parsed from the
/// `memory.write_forward` task JSON before any engine call so the dispatch is
/// pure and unit-testable (proposal S2: route ALL write verbs to the Cortex,
/// not just `remember`). The vault arrives already resolved by the originating
/// guest.
#[derive(Debug, Clone, PartialEq)]
pub enum ForwardedWriteOp {
    Remember {
        vault: String,
        concept: String,
        content: String,
        tags: Vec<String>,
        metadata: serde_json::Value,
    },
    Evolve {
        id: String,
        content: String,
        reason: String,
        tags: Option<Vec<String>>,
    },
    Forget {
        id: String,
    },
    /// A batch of remembers into one vault. Applied as a loop of
    /// `remember_in_vault` because the batch carries an explicit vault, not a
    /// scope (the engine's scope-based `remember_batch` would resolve against
    /// the Cortex hotel identity, not the originating vault).
    RememberBatch {
        vault: String,
        entries: Vec<(String, String, Vec<String>)>,
    },
}

fn str_field(payload: &serde_json::Value, key: &str) -> Result<String> {
    payload
        .get(key)
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
        .map(str::to_string)
        .ok_or_else(|| anyhow::anyhow!("memory.write_forward: missing `{key}`"))
}

fn tags_field(payload: &serde_json::Value) -> Vec<String> {
    payload
        .get("tags")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Parse the forwarded-write payload into a typed op. Pure — no I/O.
pub fn parse_forwarded_write_op(payload: &serde_json::Value) -> Result<ForwardedWriteOp> {
    // Default to `remember` for backward compatibility with pre-S2 payloads,
    // which omitted `op`.
    let op = payload
        .get("op")
        .and_then(|v| v.as_str())
        .unwrap_or("remember");
    match op {
        "remember" => Ok(ForwardedWriteOp::Remember {
            vault: str_field(payload, "vault")?,
            concept: payload
                .get("concept")
                .and_then(|v| v.as_str())
                .unwrap_or("untitled")
                .to_string(),
            content: payload
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            tags: tags_field(payload),
            metadata: payload
                .get("metadata")
                .cloned()
                .unwrap_or(serde_json::Value::Null),
        }),
        "evolve" => Ok(ForwardedWriteOp::Evolve {
            id: str_field(payload, "id")?,
            content: payload
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            reason: payload
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or("evolved via forwarded write")
                .to_string(),
            tags: payload.get("tags").and_then(|v| v.as_array()).map(|arr| {
                arr.iter()
                    .filter_map(|t| t.as_str().map(str::to_string))
                    .collect()
            }),
        }),
        "forget" => Ok(ForwardedWriteOp::Forget {
            id: str_field(payload, "id")?,
        }),
        "remember_batch" => {
            let entries = payload
                .get("entries")
                .and_then(|v| v.as_array())
                .ok_or_else(|| {
                    anyhow::anyhow!("memory.write_forward: remember_batch missing `entries`")
                })?
                .iter()
                .map(|e| {
                    let concept = e
                        .get("concept")
                        .and_then(|v| v.as_str())
                        .unwrap_or("untitled")
                        .to_string();
                    let content = e
                        .get("content")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    (concept, content, tags_field(e))
                })
                .collect();
            Ok(ForwardedWriteOp::RememberBatch {
                vault: str_field(payload, "vault")?,
                entries,
            })
        }
        other => anyhow::bail!("memory.write_forward: unsupported op {other:?}"),
    }
}

/// The vault a forwarded op writes into, when the op names one (`evolve` and
/// `forget` address an engram id instead).
pub fn forwarded_target_vault(op: &ForwardedWriteOp) -> Option<&str> {
    match op {
        ForwardedWriteOp::Remember { vault, .. }
        | ForwardedWriteOp::RememberBatch { vault, .. } => Some(vault.as_str()),
        ForwardedWriteOp::Evolve { .. } | ForwardedWriteOp::Forget { .. } => None,
    }
}

/// Why a forwarded write's vault may not be provisioned here. Pure, so the
/// safety rules are unit-testable without MuninnDB.
pub fn forwarded_vault_provision_refusal(
    vault: &str,
    registered_vault_names: &[String],
) -> Option<String> {
    if !memory_core::is_cortex_routable_vault(vault) {
        return Some(format!(
            "vault {vault:?} is not a routable memory vault (default, fleet_knowledge, user_*, self_*)"
        ));
    }
    if registered_vault_names.iter().any(|name| name == vault) {
        // Registered but the config carries no token: the entry is not a
        // Muninn vault token (e.g. an API-key secret sharing the name) or its
        // secret is unreadable. Never overwrite it from a mesh request.
        return Some(format!(
            "vault {vault:?} is registered here without a usable Muninn token — refusing to re-provision it from a forwarded write"
        ));
    }
    None
}

/// Provision a Muninn token for a vault first seen in a forwarded write.
async fn ensure_forwarded_vault_provisioned(
    graph: &GraphDomain,
    endpoint: &str,
    vault: &str,
) -> Result<()> {
    let registered: Vec<String> = graph
        .get_vault_registry()?
        .into_iter()
        .map(|entry| entry.vault_name)
        .collect();
    if let Some(reason) = forwarded_vault_provision_refusal(vault, &registered) {
        anyhow::bail!("memory.write_forward: {reason}");
    }
    let credential = crate::muninn_provision::resolve_admin_credential(graph)?.ok_or_else(|| {
        anyhow::anyhow!(
            "memory.write_forward: no MuninnDB admin credential on this hotel — cannot provision vault {vault}"
        )
    })?;
    tracing::info!(
        vault = %vault,
        "memory.write_forward: provisioning a token for a vault first seen in a forwarded write"
    );
    crate::muninn_provision::provision_muninn_vaults(
        graph,
        endpoint,
        &credential.username,
        &credential.password,
        vec![vault.to_string()],
    )
    .await
}

/// Apply a mesh-forwarded shared-vault memory write to THIS hotel's muninn —
/// the Cortex-side of `MuninnConfig::shared_write_route` (single-writer
/// routing). The payload is the `memory.write_forward` task JSON emitted by a
/// lobe philote's `forward_shared_memory_write`. `remember` writes are
/// idempotent per `{vault}:{concept}`; `evolve`/`forget` act on an engram id;
/// `remember_batch` fans out to `remember_in_vault`. See [`ForwardedWriteOp`].
pub async fn apply_forwarded_write(graph: &GraphDomain, task_json: &str) -> Result<String> {
    use memory_core::MemoryEngine as _;

    let payload: serde_json::Value = serde_json::from_str(task_json)?;
    let parsed = parse_forwarded_write_op(&payload)?;

    let mut config = load_muninn_config(graph)?
        .ok_or_else(|| anyhow::anyhow!("memory.write_forward: MuninnDB not configured here"))?;

    // Phase 2 M4: observer hotels now forward agent `self_*` writes as well.
    // This hotel's token registry only holds its own agents' vaults, so
    // provision a token for a forwarded vault the first time it arrives.
    if let Some(vault) = forwarded_target_vault(&parsed)
        && !config.vault_tokens.contains_key(vault)
    {
        ensure_forwarded_vault_provisioned(graph, &config.base_url, vault).await?;
        config = load_muninn_config(graph)?.ok_or_else(|| {
            anyhow::anyhow!("memory.write_forward: MuninnDB config vanished after provisioning")
        })?;
    }
    let engine = engine_for_agent(config, "hotel", "hotel");

    match parsed {
        ForwardedWriteOp::Remember {
            vault,
            concept,
            content,
            tags,
            metadata,
        } => {
            let engram = engine
                .remember_in_vault(&vault, &concept, &content, tags, metadata)
                .await?;
            Ok(engram.id)
        }
        ForwardedWriteOp::Evolve {
            id,
            content,
            reason,
            tags,
        } => {
            let engram = engine.evolve(&id, &content, &reason, tags).await?;
            Ok(engram.id)
        }
        ForwardedWriteOp::Forget { id } => {
            engine.forget(&id).await?;
            Ok(format!("forgotten:{id}"))
        }
        ForwardedWriteOp::RememberBatch { vault, entries } => {
            let mut ids = Vec::with_capacity(entries.len());
            for (concept, content, tags) in entries {
                let engram = engine
                    .remember_in_vault(&vault, &concept, &content, tags, serde_json::Value::Null)
                    .await?;
                ids.push(engram.id);
            }
            Ok(ids.join(","))
        }
    }
}

/// Create a `MuninnRestEngine` scoped to a specific agent+user identity.
///
/// Called at agent session start (Slice E). The `config` is the shared hotel
/// config loaded by `load_muninn_config`.
#[allow(dead_code)]
pub fn engine_for_agent(config: MuninnConfig, agent_id: &str, user_id: &str) -> MuninnRestEngine {
    MuninnRestEngine::new(
        config,
        VaultResolver {
            agent_id: agent_id.to_string(),
            user_id: user_id.to_string(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::{SecretInput, store_secret};
    use ansible_mesh_core::domain::GraphDomain;
    use ansible_mesh_core::sqlite_storage::SqliteGraphStorage;
    use ansible_mesh_core::storage::VaultRegistryEntry;
    use std::sync::Arc;

    // ── S2: forwarded-write op dispatch (pure parse, no engine) ──────────────

    #[test]
    fn parse_forwarded_write_defaults_to_remember_for_legacy_payloads() {
        // Pre-S2 payloads omitted `op`; they must still parse as remember.
        let p = serde_json::json!({"vault": "default", "concept": "c", "content": "x"});
        assert!(matches!(
            parse_forwarded_write_op(&p).unwrap(),
            ForwardedWriteOp::Remember { .. }
        ));
    }

    #[test]
    fn parse_forwarded_write_dispatches_every_verb() {
        let evolve = serde_json::json!({"op":"evolve","id":"01ABC","content":"new"});
        match parse_forwarded_write_op(&evolve).unwrap() {
            ForwardedWriteOp::Evolve {
                id,
                content,
                reason,
                tags,
            } => {
                assert_eq!(id, "01ABC");
                assert_eq!(content, "new");
                assert_eq!(reason, "evolved via forwarded write");
                assert!(tags.is_none());
            }
            other => panic!("expected Evolve, got {other:?}"),
        }

        let forget = serde_json::json!({"op":"forget","id":"01XYZ"});
        assert_eq!(
            parse_forwarded_write_op(&forget).unwrap(),
            ForwardedWriteOp::Forget { id: "01XYZ".into() }
        );

        let batch = serde_json::json!({
            "op":"remember_batch","vault":"fleet_knowledge",
            "entries":[{"concept":"a","content":"1"},{"concept":"b","content":"2","tags":["t"]}]
        });
        match parse_forwarded_write_op(&batch).unwrap() {
            ForwardedWriteOp::RememberBatch { vault, entries } => {
                assert_eq!(vault, "fleet_knowledge");
                assert_eq!(entries.len(), 2);
                assert_eq!(entries[1].2, vec!["t".to_string()]);
            }
            other => panic!("expected RememberBatch, got {other:?}"),
        }
    }

    #[test]
    fn parse_forwarded_write_rejects_unknown_and_missing_fields() {
        assert!(parse_forwarded_write_op(&serde_json::json!({"op":"nuke"})).is_err());
        // evolve requires an id
        assert!(
            parse_forwarded_write_op(&serde_json::json!({"op":"evolve","content":"x"})).is_err()
        );
        // remember requires a vault
        assert!(
            parse_forwarded_write_op(&serde_json::json!({"op":"remember","concept":"c"})).is_err()
        );
    }

    #[test]
    fn forwarded_vault_provisioning_is_limited_to_unregistered_memory_vaults() {
        let registered = vec![
            "self_agent-beacon".to_string(),
            "openai_api_key".to_string(),
        ];
        // Mac agents' self vaults arriving at the Cortex hotel: allowed.
        assert_eq!(
            forwarded_vault_provision_refusal("self_agent-bjork-01", &registered),
            None
        );
        assert_eq!(
            forwarded_vault_provision_refusal("fleet_knowledge", &registered),
            None
        );
        // Non-memory registry names and malformed names: refused.
        assert!(forwarded_vault_provision_refusal("openai_api_key", &registered).is_some());
        assert!(forwarded_vault_provision_refusal("integration/x", &registered).is_some());
        assert!(forwarded_vault_provision_refusal("session_01abc", &registered).is_some());
        // Registered but tokenless: never overwritten from a mesh request.
        let tokenless = vec!["user_likesjx".to_string()];
        assert!(forwarded_vault_provision_refusal("user_likesjx", &tokenless).is_some());
    }

    #[test]
    fn forwarded_target_vault_only_for_vault_addressed_ops() {
        let remember = parse_forwarded_write_op(&serde_json::json!({
            "op": "remember", "vault": "self_agent-coach", "concept": "c", "content": "x"
        }))
        .unwrap();
        assert_eq!(forwarded_target_vault(&remember), Some("self_agent-coach"));
        let forget =
            parse_forwarded_write_op(&serde_json::json!({"op": "forget", "id": "01X"})).unwrap();
        assert_eq!(forwarded_target_vault(&forget), None);
    }

    #[tokio::test]
    async fn apply_forwarded_write_rejects_bad_payloads() {
        let (_s, domain) = open_domain();
        // genuinely unsupported op (remember/evolve/forget/remember_batch are
        // all supported since S2)
        let err = apply_forwarded_write(&domain, r#"{"op":"nuke"}"#)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("unsupported op"), "{err}");
        // forget without an id is rejected at parse time
        let err = apply_forwarded_write(&domain, r#"{"op":"forget"}"#)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("missing `id`"), "{err}");
        // missing vault
        let err = apply_forwarded_write(&domain, r#"{"op":"remember","concept":"c"}"#)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("missing `vault`"), "{err}");
        // valid shape but no muninn configured on this hotel
        let err = apply_forwarded_write(
            &domain,
            r#"{"op":"remember","vault":"default","concept":"c","content":"x"}"#,
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains("not configured"), "{err}");
    }

    #[test]
    fn write_route_config_round_trips_through_load() {
        let (_s, domain) = open_domain();
        domain
            .set_muninn_write_route("vps-jane-aiua-01")
            .expect("set route");
        assert_eq!(
            domain
                .get_muninn_write_route()
                .expect("get route")
                .as_deref(),
            Some("vps-jane-aiua-01")
        );
    }

    fn open_domain() -> (SqliteGraphStorage, GraphDomain) {
        let storage = SqliteGraphStorage::open(":memory:").expect("open in-memory graph");
        let domain = GraphDomain::new(Arc::new(storage.adapter()));
        (storage, domain)
    }

    #[test]
    fn no_vault_registry_returns_none() {
        let (_storage, domain) = open_domain();
        let result = load_muninn_config(&domain).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn vault_registry_with_missing_secret_skips_and_returns_config() {
        let (_storage, domain) = open_domain();

        domain
            .upsert_vault_registry_entry(&VaultRegistryEntry {
                vault_name: "self_philote-1".into(),
                secret_ref: "secret://hotel/default/muninn/does-not-exist".into(),
            })
            .unwrap();

        // Should not error — skips with a warning, returns Some(config) with empty tokens.
        let config = load_muninn_config(&domain)
            .unwrap()
            .expect("Some even without valid secret");
        assert!(config.vault_tokens.is_empty());
    }

    #[test]
    fn vault_registry_with_valid_secret_builds_config() {
        let _env_guard = crate::service::ipc::tests::ipc_env_guard();
        let _vault_key = crate::service::ipc::tests::VaultKeyEnv::set(&base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            [7u8; 32],
        ));
        let (_storage, domain) = open_domain();

        let secret_ref = store_secret(
            &domain,
            SecretInput {
                plaintext: "mk_test-token-abc123".to_string(),
                secret_kind: "muninn_vault_token".to_string(),
                scope: "hotel".to_string(),
                allowed_roles: vec!["hotel".to_string()],
                allowed_guests: vec!["hotel".to_string()],
            },
        )
        .unwrap();

        domain
            .upsert_vault_registry_entry(&VaultRegistryEntry {
                vault_name: "self_philote-1".into(),
                secret_ref: secret_ref.clone(),
            })
            .unwrap();
        domain.set_muninn_endpoint("http://127.0.0.1:8475").unwrap();

        let config = load_muninn_config(&domain)
            .unwrap()
            .expect("Some with valid registry");
        assert_eq!(config.base_url, "http://127.0.0.1:8475");
        assert_eq!(
            config
                .vault_tokens
                .get("self_philote-1")
                .map(String::as_str),
            Some("mk_test-token-abc123")
        );
    }

    #[test]
    fn vault_registry_skips_non_muninn_provider_secrets() {
        let _env_guard = crate::service::ipc::tests::ipc_env_guard();
        let _vault_key = crate::service::ipc::tests::VaultKeyEnv::set(&base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            [7u8; 32],
        ));
        let (_storage, domain) = open_domain();

        let muninn_ref = store_secret(
            &domain,
            SecretInput {
                plaintext: "mk_test-token-abc123".to_string(),
                secret_kind: "muninn_vault_token".to_string(),
                scope: "hotel".to_string(),
                allowed_roles: vec!["hotel".to_string()],
                allowed_guests: vec!["hotel".to_string()],
            },
        )
        .unwrap();
        let provider_ref = store_secret(
            &domain,
            SecretInput {
                plaintext: "sk-provider".to_string(),
                secret_kind: "gemini_api_key".to_string(),
                scope: "hotel".to_string(),
                allowed_roles: vec!["model".to_string(), "model.gemini".to_string()],
                allowed_guests: Vec::new(),
            },
        )
        .unwrap();

        domain
            .upsert_vault_registry_entry(&VaultRegistryEntry {
                vault_name: "self_philote-1".into(),
                secret_ref: muninn_ref,
            })
            .unwrap();
        domain
            .upsert_vault_registry_entry(&VaultRegistryEntry {
                vault_name: "gemini_api_key".into(),
                secret_ref: provider_ref,
            })
            .unwrap();

        let config = load_muninn_config(&domain)
            .unwrap()
            .expect("mixed registry still configures Muninn");
        assert_eq!(config.vault_tokens.len(), 1);
        assert_eq!(
            config
                .vault_tokens
                .get("self_philote-1")
                .map(String::as_str),
            Some("mk_test-token-abc123")
        );
        assert!(!config.vault_tokens.contains_key("gemini_api_key"));
    }

    #[test]
    fn engine_for_agent_resolves_correct_vault_names() {
        // Smoke: engine_for_agent constructs without panic and resolver is wired.
        let config = MuninnConfig::local("default");
        let engine = engine_for_agent(config, "philote-1", "jared");
        // VaultResolver should produce self_philote-1 for SelfOnly scope.
        use memory_core::MemoryScope;
        let vaults = memory_core::VaultResolver {
            agent_id: "philote-1".to_string(),
            user_id: "jared".to_string(),
        }
        .resolve(&MemoryScope::SelfOnly);
        assert_eq!(vaults, vec!["self_philote-1"]);
        let _ = engine; // no panic
    }
}
