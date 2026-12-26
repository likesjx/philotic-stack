use std::time::Duration;
mod auth;
#[cfg(test)]
mod dispatch_tests;
mod ig_task_read;
mod muninn_recall;
mod native_release;
mod protocol;
mod routing;
mod server;
mod tls;
mod transform;

use ansible_mesh_core::mcp_endpoint::McpEndpointConfig;
use ansible_mesh_core::mcp_route::McpRouteRecord;
use anyhow::{Context, Result};
use async_trait::async_trait;
use auth::{AllotmentTracker, VaultHashCache, VaultResolver};
use clap::Parser;
use membrane::{LeaseRenewResult, MembraneGuest, OutboundReply};
use philotic_client::{GuestIdentity, IpcRequest, IpcResponse, PhiloticClient};
use routing::{new_shared_endpoint_table, new_shared_table};
use server::{MembraneState, build_router};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::{Mutex, mpsc};
use tracing::info;
use tracing::{error, warn};

// ── CLI ───────────────────────────────────────────────────────────────────────

#[derive(Parser, Debug)]
#[command(name = "membrane-mcp", about = "Philotic MCP membrane guest")]
struct Args {
    /// Optional direct TLS/mTLS configuration, loaded before IPC.
    #[arg(long)]
    tls_config: Option<std::path::PathBuf>,
    /// Narrow interface when the hotel perimeter permits nonlocal exposure.
    #[arg(long)]
    bind_address: Option<std::net::IpAddr>,
    /// Opt-in local native-memory signing configuration. Never sent over IPC.
    #[arg(long)]
    native_memory_config: Option<std::path::PathBuf>,
    #[arg(short, long, env = "MCP_PORT", default_value_t = 9100)]
    port: u16,

    #[arg(long, env = "MCP_STATIC_ROUTES")]
    static_routes: Option<std::path::PathBuf>,

    #[arg(long, env = "PHILOTIC_HOTEL_SOCKET")]
    ipc_socket: Option<String>,

    #[arg(long, env = "PHILOTIC_GUEST_ID", default_value = "membrane-mcp-01")]
    guest_id: String,

    #[arg(long, env = "PHILOTIC_NODE_ID", default_value = "local-aiua-01")]
    node_id: String,
}

// ── Vault resolver ────────────────────────────────────────────────────────────

struct IpcVaultResolver {
    socket_path: String,
}

impl VaultResolver for IpcVaultResolver {
    fn resolve(&self, vault_ref: &str) -> Result<[u8; 32]> {
        let socket_path = self.socket_path.clone();
        let vault_ref = vault_ref.to_string();

        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async move {
                let mut client = PhiloticClient::connect_at(
                    &socket_path,
                    GuestIdentity {
                        guest_id: "membrane-mcp-vault".into(),
                        role: "mcp-membrane".into(),
                        supported_tools: vec![],
                    },
                )
                .await?;

                let resp = client
                    .send_request(IpcRequest::GetSecret {
                        secret_ref: vault_ref.clone(),
                    })
                    .await?;

                match resp {
                    IpcResponse::SecretData {
                        value_json: Some(json),
                        ..
                    } => {
                        // value_json may be double-encoded (stored plaintext is itself JSON).
                        let step1: String = serde_json::from_str(&json)
                            .unwrap_or_else(|_| json.trim_matches('"').to_string());
                        let hex: String = if step1.starts_with('"') {
                            serde_json::from_str(&step1)
                                .unwrap_or_else(|_| step1.trim_matches('"').to_string())
                        } else {
                            step1
                        };
                        let bytes = hex::decode(&hex)
                            .map_err(|e| anyhow::anyhow!("bad hex in vault: {}", e))?;
                        bytes
                            .try_into()
                            .map_err(|_| anyhow::anyhow!("vault hash must be 32 bytes"))
                    }
                    IpcResponse::SecretData {
                        value_json: None, ..
                    } => {
                        anyhow::bail!("vault_ref '{}' not found", vault_ref)
                    }
                    other => anyhow::bail!("unexpected vault response: {:?}", other),
                }
            })
        })
    }
}

// ── Listener manager — perimeter-true binding ────────────────────────────────

/// Owns the HTTP listener and rebinds it when the effective audience changes.
///
/// The bind address derives from the endpoint's declared exposure tier and the
/// hotel's current perimeter ceiling:
/// - no declared endpoint config (legacy/static route mode), `Local` exposure,
///   or a ceiling below the declared tier → `127.0.0.1` (loopback-only)
/// - declared `Lan`/`Mesh`/`Internet` honored by the ceiling → `0.0.0.0`
///
/// Narrowing (ceiling drops below the declared tier) rebinds immediately;
/// widening only happens after re-validation against the declared tier.
// Replay uses persisted configuration and the hotel ceiling, not the status summary.
fn endpoint_status_replay(
    data: &serde_json::Value,
) -> (
    Option<McpEndpointConfig>,
    Option<ansible_mesh_core::ExposureTier>,
) {
    (
        data.get("config")
            .and_then(|value| serde_json::from_value(value.clone()).ok()),
        data.get("hotel_ceiling")
            .and_then(|value| serde_json::from_value(value.clone()).ok()),
    )
}

struct ListenerManager {
    port: u16,
    state: Arc<MembraneState>,
    current: Option<(SocketAddr, tokio::task::JoinHandle<()>)>,
    transport: Option<tls::Transport>,
    bind_address: Option<std::net::IpAddr>,
    stop_transport: Option<tokio::sync::oneshot::Sender<()>>,
}

impl Drop for ListenerManager {
    fn drop(&mut self) {
        if let Some(stop) = self.stop_transport.take() {
            let _ = stop.send(());
        }
        if let Some((_, handle)) = self.current.take() {
            handle.abort();
        }
    }
}

impl ListenerManager {
    fn new(port: u16, state: Arc<MembraneState>) -> Self {
        Self {
            port,
            state,
            current: None,
            transport: None,
            bind_address: None,
            stop_transport: None,
        }
    }

    fn effective_addr(&self) -> SocketAddr {
        let declared = *self.state.declared_exposure.read().unwrap();
        let ceiling = *self.state.ingress_tier.read().unwrap();
        let wide = matches!(
            declared,
            Some(tier) if tier > ansible_mesh_core::ExposureTier::Local && tier <= ceiling
        );
        if wide {
            SocketAddr::new(self.bind_address.unwrap_or([0, 0, 0, 0].into()), self.port)
        } else {
            SocketAddr::from(([127, 0, 0, 1], self.port))
        }
    }

    /// Ensure the listener is bound at the effective address, rebinding if the
    /// declared exposure or perimeter ceiling changed it.
    async fn reconcile(&mut self) {
        let addr = self.effective_addr();
        if let Some((bound, _)) = &self.current
            && *bound == addr
        {
            return;
        }
        if let Some((old, handle)) = self.current.take() {
            info!(%old, new = %addr, "rebinding MCP listener for perimeter change");
            if let Some(stop) = self.stop_transport.take() {
                let _ = stop.send(());
            } else {
                handle.abort();
            }
            let _ = handle.await;
        }

        let router = server::build_router(self.state.clone());

        // The previous listener's fd releases on task drop; retry briefly in
        // case the old socket has not been reaped yet.
        let mut listener = None;
        for attempt in 0..10 {
            match tokio::net::TcpListener::bind(addr).await {
                Ok(l) => {
                    listener = Some(l);
                    break;
                }
                Err(e) if attempt < 9 => {
                    warn!(%addr, err = %e, "MCP listener bind failed — retrying");
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
                Err(e) => error!(%addr, err = %e, "MCP listener bind failed permanently"),
            }
        }
        let Some(listener) = listener else {
            return;
        };

        info!(%addr, tls = self.transport.is_some(), "MCP membrane server listening");
        let transport = self.transport.clone();
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        self.stop_transport = transport.as_ref().map(|_| stop_tx);
        let handle = tokio::spawn(async move {
            let result = match transport {
                Some(t) => t.serve(listener, router, stop_rx).await,
                None => axum::serve(
                    listener,
                    router.into_make_service_with_connect_info::<SocketAddr>(),
                )
                .await
                .map_err(Into::into),
            };
            if let Err(e) = result {
                error!(err = %e, "MCP server error");
            }
        });
        self.current = Some((addr, handle));
    }
}

// ── McpMembrane guest ─────────────────────────────────────────────────────────

// A partially written request or abandoned reply must never flow into renew.
// Dropping the outer future also runs this guard on cancellation.
struct HotExchange<'a> {
    client: &'a mut PhiloticClient,
    outstanding: bool,
}
impl Drop for HotExchange<'_> {
    fn drop(&mut self) {
        if self.outstanding {
            self.client.disconnect_after_cancelled_operation();
        }
    }
}
impl HotExchange<'_> {
    async fn request(&mut self, req: IpcRequest) -> Result<IpcResponse> {
        self.outstanding = true;
        let reply = self.client.send_request(req).await?;
        self.outstanding = false;
        Ok(reply)
    }
}

fn matches_hot_reply(
    data: &serde_json::Value,
    payload: &serde_json::Value,
    challenge: uuid::Uuid,
) -> bool {
    data["accepted"] == true
        && data["challenge"] == challenge.to_string()
        && data["attempt_id"] == payload["attempt_id"]
        && data["connection_id"] == payload["connection_id"]
        && data["config_sha256"] == payload["after"]
        && data["rules_sha256"] == payload["rules_sha256"]
        && data["expires_at"] == payload["expires_at"]
}

async fn stage_and_report(
    client: &mut PhiloticClient,
    table: &routing::SharedEndpointTable,
    generation: u64,
    payload: &serde_json::Value,
) -> Result<()> {
    let mut channel = HotExchange {
        client,
        outstanding: false,
    };
    let expires = payload["expires_at"].as_u64().context("hot expiry")?;
    let before = payload["before"].as_str().context("before")?;
    let after = payload["after"].as_str().context("after")?;
    let rules = payload["rules_sha256"].as_str().context("rules")?;
    let connection_id = payload["connection_id"]
        .as_str()
        .context("connection")?
        .parse()?;
    let attempt_id = payload["attempt_id"].as_str().context("attempt")?.parse()?;
    let next: McpEndpointConfig = serde_json::from_value(payload["config"].clone())?;
    let challenge = uuid::Uuid::new_v4();
    routing::publish_after_report(table, generation, next, before, after, expires, async {
        let digest = ansible_mesh_core::domain::mcp_maintenance::endpoint_digest;
        for (key, expected, hash) in [
            ("__mcp_endpoint__:memory-recall", &payload["config"], after),
            (
                "__mcp_preapproval__:memory-recall",
                &payload["config"]["preapproval_rules"],
                rules,
            ),
        ] {
            match channel
                .request(IpcRequest::GetConfig { key: key.into() })
                .await?
            {
                IpcResponse::ConfigData {
                    key: actual,
                    value_json: Some(raw),
                } if actual == key => {
                    let v: serde_json::Value = serde_json::from_str(&raw)?;
                    anyhow::ensure!(&v == expected && digest(&v)? == hash, "hot drift");
                }
                IpcResponse::Standard { ok: false, .. } => anyhow::bail!("hot readback refused"),
                _ => {
                    channel.outstanding = true;
                    anyhow::bail!("uncorrelated hot readback")
                }
            }
        }
        let report = IpcRequest::ReportMemoryToolsHot {
            attempt_id,
            connection_id,
            challenge,
            expires_at: expires,
            config_sha256: after.into(),
            rules_sha256: rules.into(),
            staged: true,
        };
        match channel.request(report).await? {
            IpcResponse::Standard {
                ok: true,
                corr_id,
                data: Some(data),
                ..
            } if corr_id == "memory_hot_apply" && matches_hot_reply(&data, payload, challenge) => {
                Ok(())
            }
            IpcResponse::Standard {
                ok: false, corr_id, ..
            } if corr_id == "memory_hot_apply" => anyhow::bail!("hot admission refused"),
            _ => {
                channel.outstanding = true;
                anyhow::bail!("uncorrelated hot reply")
            }
        }
    })
    .await
}

struct McpMembrane {
    pending_hot_restore: Option<(u64, serde_json::Value)>,
    lease_key_value: String,
    lease_epoch: Option<u64>,
    state: Arc<MembraneState>,
    listener: ListenerManager,
    port: u16,
}

impl McpMembrane {
    fn new(port: u16, guest_id: &str, state: Arc<MembraneState>) -> Self {
        Self {
            pending_hot_restore: None,
            lease_key_value: guest_id.to_string(),
            lease_epoch: None,
            listener: ListenerManager::new(port, state.clone()),
            state,
            port,
        }
    }
}

#[async_trait]
impl MembraneGuest for McpMembrane {
    fn role(&self) -> &'static str {
        "mcp-membrane"
    }

    fn lease_key(&self) -> String {
        self.lease_key_value.clone()
    }

    async fn setup(&mut self, client: &mut PhiloticClient) -> Result<()> {
        self.pending_hot_restore = None;
        self.state.endpoint_table.write().await.retire_hot();
        // Acquire MCP membrane lease.
        let req = IpcRequest::AcquireMcpMembraneLease {
            lease_key: self.lease_key_value.clone(),
            port: self.port,
        };
        match client.send_request(req).await {
            Ok(IpcResponse::McpMembraneLease {
                mcp_granted: true,
                mcp_lease,
            }) => {
                self.lease_epoch = mcp_lease.map(|lease| lease.lease_epoch);
                info!("MCP membrane lease acquired");
            }
            Ok(IpcResponse::McpMembraneLease {
                mcp_granted: false, ..
            }) => {
                anyhow::bail!("MCP membrane lease denied — another instance may be running");
            }
            Ok(other) => {
                warn!(?other, "unexpected lease response — continuing");
            }
            Err(e) => {
                warn!(err = %e, "lease request failed — continuing without hotel lease");
            }
        }

        // Start the HTTP listener at the current effective bind (loopback until
        // an endpoint config declaring a wider tier is known and honored).
        self.listener.reconcile().await;

        // Replay any routes/config that were persisted before this restart.
        // This must not block the listener from coming up: an endpoint provision
        // can materialize this guest after the first config push already raced
        // past an empty inbox.
        match client
            .send_request_with_timeout(
                IpcRequest::GetMcpRoutes {},
                std::time::Duration::from_secs(3),
            )
            .await
        {
            Ok(IpcResponse::McpRouteState { agents }) if !agents.is_empty() => {
                let mut table = self.state.routing_table.write().await;
                for entry in &agents {
                    table.upsert_agent_routes(&entry.agent_id, entry.routes.clone());
                }
                info!(
                    count = agents.len(),
                    "replayed persisted MCP routes on startup"
                );
            }
            Ok(_) => {}
            Err(e) if philotic_client::is_ipc_timeout(&e) => {
                warn!("GetMcpRoutes timed out — listener remains active with empty route table")
            }
            Err(e) => warn!(err = %e, "GetMcpRoutes failed — starting with empty route table"),
        }

        if let Some(endpoint_id) = self
            .lease_key_value
            .strip_prefix("mcp-membrane-")
            .map(str::to_string)
        {
            match client
                .send_request_with_timeout(
                    IpcRequest::GetMcpEndpointStatus { endpoint_id },
                    std::time::Duration::from_secs(3),
                )
                .await
            {
                Ok(IpcResponse::Standard {
                    ok: true,
                    data: Some(data),
                    ..
                }) => {
                    let (config, ceiling) = endpoint_status_replay(&data);
                    if let Some(config) = config {
                        *self.state.declared_exposure.write().unwrap() = Some(config.exposure);
                        let mut table = self.state.endpoint_table.write().await;
                        table.update(config);
                        info!("replayed persisted MCP endpoint config on startup");
                    }
                    if let Some(tier) = ceiling {
                        *self.state.ingress_tier.write().unwrap() = tier;
                    }
                    // Declared exposure and/or ceiling may have changed the
                    // effective audience — re-derive the bind address.
                    self.listener.reconcile().await;
                }
                Ok(_) => {}
                Err(e) if philotic_client::is_ipc_timeout(&e) => {
                    warn!("GetMcpEndpointStatus timed out — waiting for config push")
                }
                Err(e) => warn!(err = %e, "GetMcpEndpointStatus failed"),
            }
        }

        Ok(())
    }

    async fn deliver(&mut self, reply: OutboundReply) -> Result<()> {
        let turn_id = reply.turn_id().to_string();
        if self
            .state
            .pending_responses
            .lock()
            .await
            .get(&turn_id)
            .is_some_and(|p| p.native.is_some())
        {
            return Ok(());
        }

        match &reply {
            OutboundReply::ApprovalRequired { .. } => {
                // Philote acknowledged the approval gate — the HTTP caller continues
                // to wait. The oneshot stays parked; it fires when the operator
                // resolves and the philote sends the final Text/Error reply.
                info!(
                    turn_id,
                    "approval required acknowledged — oneshot remains parked"
                );
                return Ok(());
            }
            OutboundReply::StreamingToken { token, .. } => {
                // Accumulate streamed tokens so a terminal reply that carries no
                // content of its own still yields the streamed text. True
                // streaming over SSE is deferred; silent drop is not acceptable.
                let mut buffers = self.state.streaming_buffers.lock().await;
                buffers.entry(turn_id).or_default().push_str(token);
                return Ok(());
            }
            _ => {}
        }

        let sender = server::take_unsigned_response(&self.state, &turn_id).await;
        let streamed = {
            let mut buffers = self.state.streaming_buffers.lock().await;
            buffers.remove(&turn_id)
        };

        match (reply, sender) {
            (OutboundReply::Text { content, .. }, Some(tx)) => {
                let content = if content.trim().is_empty() {
                    streamed.unwrap_or(content)
                } else {
                    content
                };
                let _ = tx.send(server::DispatchOutcome::Ok(content));
            }
            (OutboundReply::Error { message, .. }, Some(tx)) => {
                let _ = tx.send(server::DispatchOutcome::Err(message));
            }
            (_, None) => {
                warn!(turn_id, "deliver: no pending receiver for turn");
            }
            _ => {}
        }

        Ok(())
    }

    async fn handle_push(&mut self, msg: &IpcResponse) -> Result<bool> {
        // Handle direct broadcast variants before the InboundTask path.
        if let IpcResponse::PerimeterShift { previous, current } = msg {
            // The update_perimeter inbox push is the primary path; this broadcast
            // provides a secondary update in case the inbox push races or is missed.
            let current = *current;
            *self.state.ingress_tier.write().unwrap() = current;
            info!(
                ?previous,
                ?current,
                "Ingress fence tier updated from PerimeterShift broadcast"
            );
            self.listener.reconcile().await;
            return Ok(true);
        }

        let task_json = match msg {
            IpcResponse::InboundTask { task_json, .. } => task_json,
            _ => return Ok(false),
        };

        let payload: serde_json::Value = match serde_json::from_str(task_json) {
            Ok(v) => v,
            Err(_) => return Ok(false),
        };

        let action = match payload.get("action").and_then(|v| v.as_str()) {
            Some(a) => a,
            None => return Ok(false),
        };

        match action {
            "native_memory_response" => {
                let Some(turn_id) = payload.get("turn_id").and_then(|v| v.as_str()) else {
                    return Ok(false);
                };
                let Some(reply) = payload.get("signed_response") else {
                    return Ok(false);
                };
                let Ok(reply) = serde_json::from_value(reply.clone()) else {
                    return Ok(false);
                };
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                Ok(server::resolve_native_response(&self.state, turn_id, &reply, now).await)
            }
            "datasource_response" => {
                let Some(turn_id) = payload
                    .get("turn_id")
                    .and_then(|value| value.as_str())
                    .map(str::to_string)
                else {
                    warn!("datasource_response push missing turn_id");
                    return Ok(false);
                };

                let outcome =
                    if let Some(result) = payload.get("result") {
                        server::DispatchOutcome::Ok(serde_json::to_string(result).unwrap_or_else(
                            |_| serde_json::json!({ "result": result }).to_string(),
                        ))
                    } else if let Some(error) = payload.get("error") {
                        server::DispatchOutcome::Err(
                            error
                                .as_str()
                                .map(str::to_string)
                                .unwrap_or_else(|| error.to_string()),
                        )
                    } else {
                        warn!(turn_id, "datasource_response push missing result/error");
                        return Ok(false);
                    };

                let sender = server::take_unsigned_response(&self.state, &turn_id).await;

                if let Some(tx) = sender {
                    let _ = tx.send(outcome);
                } else {
                    warn!(turn_id, "datasource_response: no pending receiver for turn");
                }

                Ok(true)
            }
            "update_mcp_routes" => {
                let agent_id = payload
                    .get("agent_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                let records: Vec<McpRouteRecord> = payload
                    .get("routes")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                let count = records.len();
                let mut table = self.state.routing_table.write().await;
                table.upsert_agent_routes(&agent_id, records);
                info!(agent_id, count, "route table updated from hotel push");
                Ok(true)
            }
            "revoke_mcp_routes" => {
                let agent_id = payload
                    .get("agent_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown")
                    .to_string();
                let mut table = self.state.routing_table.write().await;
                table.revoke_agent_routes(&agent_id);
                info!(agent_id, "agent routes revoked from hotel push");
                Ok(true)
            }
            "hot_restore_memory_tools" => {
                // Renewal owns the serialized client. Defer application until
                // it reads both authoritative rows immediately before apply.
                if self.pending_hot_restore.is_some(){return Ok(false)}
                if self.lease_key_value != "mcp-membrane-memory-recall" { return Ok(false); }
                let generation = self.state.endpoint_table.read().await.generation();
                self.pending_hot_restore = Some((generation,payload.clone()));
                Ok(true)
            }
            "update_native_preapprovals" => {
                let config = payload
                    .get("config")
                    .and_then(|v| serde_json::from_value::<McpEndpointConfig>(v.clone()).ok());
                let accepted = match config {
                    Some(config) => self
                        .state
                        .endpoint_table
                        .write()
                        .await
                        .extend_native_preapprovals(config),
                    _ => false,
                };
                // No listener reconciliation, process replacement or policy
                // expansion. A dropped/refused push leaves shorter-lived access.
                if !accepted {
                    warn!("native preapproval maintenance push refused");
                }
                Ok(accepted)
            }
            "update_mcp_config" => {
                let config: McpEndpointConfig = match payload
                    .get("config")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                {
                    Some(c) => c,
                    None => {
                        warn!("update_mcp_config push missing or invalid 'config' field");
                        return Ok(false);
                    }
                };
                *self.state.declared_exposure.write().unwrap() = Some(config.exposure);
                {
                    let mut table = self.state.endpoint_table.write().await;
                    table.update(config);
                }
                self.listener.reconcile().await;
                Ok(true)
            }
            "revoke_mcp_config" => {
                *self.state.declared_exposure.write().unwrap() = None;
                {
                    let mut table = self.state.endpoint_table.write().await;
                    table.revoke();
                }
                self.listener.reconcile().await;
                Ok(true)
            }
            "update_perimeter" => {
                let tier: ansible_mesh_core::ExposureTier = match payload
                    .get("tier")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                {
                    Some(t) => t,
                    None => {
                        warn!("update_perimeter push missing or invalid 'tier' field");
                        return Ok(false);
                    }
                };
                *self.state.ingress_tier.write().unwrap() = tier;
                info!(?tier, "Ingress fence tier updated from hotel push");
                self.listener.reconcile().await;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    async fn renew(&mut self, client: &mut PhiloticClient) -> Result<LeaseRenewResult> {
        if let Some((generation,payload)) = self.pending_hot_restore.take() {
            let operation = stage_and_report(client, &self.state.endpoint_table, generation, &payload);
            match tokio::time::timeout(Duration::from_secs(5), operation).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => warn!("hot restore withheld; explicit reconciliation required"),
                Err(_) => anyhow::bail!("hot restore deadline; explicit reconciliation required"),
            }
        }
        let req = if let Some(epoch) = self.lease_epoch {
            IpcRequest::RenewMcpMembraneLease {
                lease_key: self.lease_key_value.clone(),
                lease_epoch: epoch,
            }
        } else {
            IpcRequest::AcquireMcpMembraneLease {
                lease_key: self.lease_key_value.clone(),
                port: self.port,
            }
        };
        match client.send_request(req).await {
            Ok(IpcResponse::McpMembraneLease {
                mcp_granted: true,
                mcp_lease,
            }) => {
                self.lease_epoch = mcp_lease.map(|lease| lease.lease_epoch);
                Ok(LeaseRenewResult::Ok {
                    epoch: self.lease_epoch.unwrap_or(0),
                })
            }
            Ok(IpcResponse::McpMembraneLease {
                mcp_granted: false, ..
            }) => {
                self.lease_epoch = None;
                Ok(LeaseRenewResult::NeedsReacquire)
            }
            Ok(_) => Ok(LeaseRenewResult::Ok { epoch: 0 }),
            Err(e) => Err(e),
        }
    }

    async fn teardown(&mut self, client: &mut PhiloticClient) {
        self.pending_hot_restore = None;
        self.state.endpoint_table.write().await.retire_hot();
        let req = IpcRequest::ReleaseMcpMembraneLease {
            lease_key: self.lease_key_value.clone(),
        };
        if let Err(e) = client.send_request(req).await {
            warn!(err = %e, "lease release failed during teardown");
        }
    }
}

// ── Entry point ───────────────────────────────────────────────────────────────

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "membrane_mcp=info,membrane=info".into()),
        )
        .init();

    let args = Args::parse();
    let transport = args
        .tls_config
        .as_deref()
        .map(tls::Transport::load)
        .transpose()?;
    tls::validate_bind(
        args.bind_address,
        transport.is_some(),
        args.ipc_socket.is_some(),
    )?;
    anyhow::ensure!(
        transport.is_none() || args.bind_address.is_some(),
        "TLS requires an explicit narrow bind address"
    );
    info!(port = args.port, "membrane-mcp starting");

    let table = new_shared_table();

    // Seed from static config file (testing path).
    if let Some(path) = &args.static_routes {
        let raw = std::fs::read_to_string(path)?;
        let records: Vec<McpRouteRecord> = serde_json::from_str(&raw)?;
        let mut t = table.write().await;
        let mut by_agent: std::collections::HashMap<String, Vec<McpRouteRecord>> =
            std::collections::HashMap::new();
        for record in records {
            by_agent
                .entry(record.agent_id.clone())
                .or_default()
                .push(record);
        }
        for (agent_id, routes) in by_agent {
            t.upsert_agent_routes(&agent_id, routes);
        }
        info!(path = %path.display(), "loaded static routes");
    }

    // Create the inbound channel shared between HTTP handlers and the IPC runtime.
    let (inbound_tx, inbound_rx) = mpsc::channel(128);
    let pending_responses = Arc::new(Mutex::new(HashMap::new()));

    let endpoint_table = new_shared_endpoint_table();

    // Default to Local (safest). Updated via update_perimeter push once the hotel connects.
    let ingress_tier = Arc::new(std::sync::RwLock::new(
        ansible_mesh_core::ExposureTier::Local,
    ));

    // Unknown until an endpoint config replays or is pushed — loopback bind until then.
    let declared_exposure = Arc::new(std::sync::RwLock::new(None));

    let state = Arc::new(MembraneState {
        runner_tool_socket: args.ipc_socket.clone(),
        native_memory_config: args.native_memory_config.clone(),
        native_pending: Default::default(),
        routing_table: table,
        endpoint_table,
        vault_cache: VaultHashCache::new(),
        allotment: AllotmentTracker::new(),
        vault: Box::new(IpcVaultResolver {
            socket_path: args.ipc_socket.clone().unwrap_or_else(|| {
                std::env::var("PHILOTIC_HOTEL_SOCKET")
                    .unwrap_or_else(|_| "/tmp/philotic-aiua.sock".to_string())
            }),
        }),
        node_id: args.node_id.clone(),
        guest_id: args.guest_id.clone(),
        inbound_tx,
        pending_responses,
        streaming_buffers: Arc::new(Mutex::new(HashMap::new())),
        static_mode: args.ipc_socket.is_none(),
        ingress_tier,
        declared_exposure,
    });

    let mut guest = McpMembrane::new(args.port, &args.guest_id, state);
    guest.listener.transport = transport.clone();
    guest.listener.bind_address = args.bind_address;

    if let Some(socket) = &args.ipc_socket {
        membrane::MembraneRuntime::new(socket, &args.guest_id, &args.node_id)
            .with_inbound_rx(inbound_rx)
            .run(guest)
            .await
    } else {
        // No IPC socket — run HTTP server directly (static-only mode).
        // No dispatch is possible in this mode, and there is no hotel to widen
        // the perimeter for us, so the listener is loopback-only.
        info!("running in static-only mode (no IPC socket)");
        let addr = SocketAddr::new(
            args.bind_address.unwrap_or([127, 0, 0, 1].into()),
            args.port,
        );
        let router = build_router(guest.state.clone());
        let listener = tokio::net::TcpListener::bind(addr).await?;
        info!(%addr, "MCP membrane listening");
        match transport {
            Some(t) => {
                let (_stop, rx) = tokio::sync::oneshot::channel();
                t.serve(listener, router, rx).await?;
            }
            None => {
                axum::serve(
                    listener,
                    router.into_make_service_with_connect_info::<SocketAddr>(),
                )
                .await?
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod endpoint_status_replay_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn endpoint_status_replay_handles_nullable_active_without_losing_ceiling() {
        for active in [json!(null), json!(false)] {
            let (config, ceiling) = endpoint_status_replay(&json!({
                "active": active, "config": null, "hotel_ceiling": "lan"
            }));
            assert!(config.is_none());
            assert_eq!(ceiling, Some(ansible_mesh_core::ExposureTier::Lan));
        }
        let (config, ceiling) = endpoint_status_replay(&json!({
            "active": true, "config": {"endpoint_id":"e", "owner_agent_id":"a",
              "port": 1234, "tools": [], "updated_at": 1}, "hotel_ceiling": "local"
        }));
        assert_eq!(config.unwrap().endpoint_id, "e");
        assert_eq!(ceiling, Some(ansible_mesh_core::ExposureTier::Local));
        let (config, _) = endpoint_status_replay(&json!({"active": null, "config": {"bad": true}}));
        assert!(config.is_none());
    }
}

#[cfg(test)]
mod hot_reply_tests {
    use super::*;
    #[test]
    fn wrong_attempt_connection_challenge_expiry_or_digest_cannot_release() {
        let challenge = uuid::Uuid::new_v4();
        let payload = serde_json::json!({"attempt_id":"a","connection_id":"c","after":"d",
            "rules_sha256":"r","expires_at":10});
        let receipt = serde_json::json!({"attempt_id":"a","connection_id":"c","challenge":challenge,
            "config_sha256":"d","rules_sha256":"r","expires_at":10,"accepted":true});
        assert!(matches_hot_reply(&receipt, &payload, challenge));
        for key in [
            "attempt_id",
            "connection_id",
            "challenge",
            "config_sha256",
            "rules_sha256",
            "expires_at",
            "accepted",
        ] {
            let mut other = receipt.clone();
            other[key] = serde_json::Value::Null;
            assert!(!matches_hot_reply(&other, &payload, challenge));
        }
    }
}
