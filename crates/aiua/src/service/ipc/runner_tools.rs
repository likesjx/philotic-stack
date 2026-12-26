//! Native runner definitions are connection-scoped; persisted endpoint policy
//! is the authority. A hotel restart cannot resurrect a disconnected runner.
use super::*;
use ansible_mesh_core::mcp_endpoint::{McpEndpointConfig, McpInboundTransform};
use ansible_mesh_core::mcp_route::{
    MCP_AGENT_ARGUMENT, McpAuthScheme, McpOAuthPrincipal, McpRouteTarget,
};
use philotic_client::{RunnerToolAdvertisement, RunnerToolDescriptor};

/// Enrolled native runner roles and the only tool prefix each may publish.
/// Enrollment stays per role: an IG runner cannot publish `life.` tools and a
/// LifeGraph runner cannot publish `ig.` tools.
/// The third field says whether the role may publish write tools; every
/// other role publishes read-only tools only.
pub(super) const NATIVE_RUNNER_ROLES: &[(&str, &str, bool)] = &[
    ("life-graph-runner", "life.", false),
    ("intel-graph-runner", "ig.", false),
    // Read-only Muninn recall behind the Memory resource.
    ("memory-recall-runner", "muninn.", false),
    // The one write surface: saving a memory to one fixed vault. Its tools
    // are reachable only through an OAuth resource binding.
    ("memory-remember-runner", "muninn.remember", true),
];

pub(super) fn native_runner_prefix(role: &str) -> Option<&'static str> {
    NATIVE_RUNNER_ROLES
        .iter()
        .find(|(known, _, _)| *known == role)
        .map(|(_, prefix, _)| *prefix)
}

pub(super) fn native_runner_writes(role: &str) -> bool {
    NATIVE_RUNNER_ROLES
        .iter()
        .any(|(known, _, writes)| *known == role && *writes)
}

/// Turn a forwarded bearer into a hotel-attested principal. No bearer means a
/// bearer-grant call (no principal). A bearer with no configured gate, or one
/// the issuer does not vouch for, fails the call before any lookup.
pub(super) async fn introspect_caller(
    gate: Option<&super::oauth_gate::OAuthGate>,
    token: Option<&philotic_client::OAuthBearer>,
) -> anyhow::Result<Option<McpOAuthPrincipal>> {
    let Some(token) = token else {
        return Ok(None);
    };
    let gate = gate.ok_or_else(|| anyhow::anyhow!("OAuth introspection is not configured"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    gate.principal(token.expose(), now)
        .await
        .map(Some)
        .map_err(|_| anyhow::anyhow!("OAuth caller not admitted"))
}

/// Who the hotel admitted for one native runner call. `caller_id` is the
/// grant's token id for bearer callers and is derived by the hotel for OAuth
/// callers. `trust` is the hotel-built context the runner receives.
pub(super) struct AdmittedCaller {
    pub caller_id: String,
    pub trust: Option<serde_json::Value>,
}

/// Admit one caller under the tool's effective auth scheme. Bearer callers
/// never carry an OAuth principal; OAuth callers always do, and any caller id
/// the membrane sends must equal the hotel-derived one.
pub(super) fn admit_runner_caller(
    auth: &McpAuthScheme,
    exposed_name: &str,
    caller_id: &str,
    principal: Option<&McpOAuthPrincipal>,
    now: u64,
) -> anyhow::Result<AdmittedCaller> {
    match auth {
        McpAuthScheme::BearerToken { grants } => {
            anyhow::ensure!(
                principal.is_none(),
                "bearer endpoint cannot take an oauth principal"
            );
            anyhow::ensure!(
                grants.iter().any(|grant| grant.token_id == caller_id
                    && grant.expires_at.is_none_or(|expiry| now <= expiry)
                    && grant.scopes.iter().any(|scope| scope == exposed_name)),
                "caller grant missing, expired, or outside tool scope"
            );
            Ok(AdmittedCaller {
                caller_id: caller_id.to_owned(),
                trust: None,
            })
        }
        McpAuthScheme::OAuthResource(binding) => {
            let principal =
                principal.ok_or_else(|| anyhow::anyhow!("oauth endpoint requires a principal"))?;
            let derived = binding.admit(principal, now).map_err(anyhow::Error::msg)?;
            anyhow::ensure!(
                caller_id.is_empty() || caller_id == derived,
                "caller id does not match oauth principal"
            );
            let subject_ref = blake3::hash(principal.sub.as_bytes()).to_hex()[..32].to_owned();
            Ok(AdmittedCaller {
                trust: Some(serde_json::json!({
                    "scheme": "oauth_resource",
                    "issuer": binding.issuer,
                    "resource": binding.resource,
                    "scope": binding.scope,
                    "client_id": principal.client_id,
                    "subject_ref": subject_ref,
                    "grant_version": principal.grant_version,
                    "expires_at": principal.exp,
                })),
                caller_id: derived,
            })
        }
        // External native calls always need an explicit authenticated caller.
        McpAuthScheme::None => anyhow::bail!("native runner requires authentication"),
    }
}

/// Telemetry is a narrow projection, never a copy of an IPC envelope. Opaque
/// refs correlate events without putting arbitrary identity strings in logs.
pub(super) struct NativeToolObservation<'a> {
    pub phase: &'static str,
    pub allowed: bool,
    pub endpoint: &'a str,
    pub exposed_tool: &'a str,
    pub caller: &'a str,
    pub session: &'a str,
    pub turn: &'a str,
    pub operation: Option<&'a str>,
    pub elapsed: std::time::Duration,
}

impl NativeToolObservation<'_> {
    fn metadata(&self) -> serde_json::Value {
        let reference = |value: &str| blake3::hash(value.as_bytes()).to_hex()[..32].to_owned();
        serde_json::json!({"event":"native_graph_transaction","phase":self.phase,
            "policy_outcome":if self.allowed {"allowed"}else{"denied"},
            "policy_code":if self.allowed {"ADMITTED"}else{"DENIED"},
            "endpoint_ref":reference(self.endpoint),"tool_ref":reference(self.exposed_tool),
            "caller_ref":reference(self.caller),"session_ref":reference(self.session),"turn_ref":reference(self.turn),
            "operation":self.operation,"admission_duration_us":self.elapsed.as_micros().min(u64::MAX as u128) as u64})
    }
    pub(super) fn emit(self) {
        info!(native_graph_transaction = %self.metadata(), "Native graph policy transaction");
    }
}

pub(super) struct ResolvedRunnerTool {
    pub descriptor: RunnerToolDescriptor,
    pub runner: RoleSubscriber,
    pub runner_role: String,
    pub config: McpEndpointConfig,
    pub membrane: String,
    pub caller: AdmittedCaller,
}

#[cfg(test)]
mod tests;

impl IpcServer {
    pub(super) async fn project_runner_definitions(
        inboxes: &InboxRegistry,
        assembly: &mut serde_json::Value,
        node: &str,
    ) {
        let guard = inboxes.lock().await;
        let Some(tools) = assembly["tools_for_model"].as_array().cloned() else {
            return;
        };
        for (index, tool) in tools.iter().enumerate() {
            let Some(name) = tool["tool_name"].as_str() else {
                continue;
            };
            let route = &assembly["execution_routes"][name];
            let Some(runner_id) = route["runner_id"].as_str() else {
                continue;
            };
            // Reuse the hotel's already-selected authorized route. Publication
            // never adds a tool to the model's allowed set or selects an owner.
            if route["target_node"] != node {
                continue;
            }
            let Some(runner) = guard.get("life-graph-runner").and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| entry.guest_id == runner_id && !entry.tx.is_closed())
            }) else {
                continue;
            };
            let Some(descriptor) = runner
                .runner_tools
                .as_ref()
                .and_then(|ad| ad.tools.iter().find(|descriptor| descriptor.name == name))
            else {
                continue;
            };
            assembly["tools_for_model"][index]["description"] =
                serde_json::json!(descriptor.description);
            assembly["tools_for_model"][index]["input_schema"] = descriptor.input_schema.clone();
            assembly["execution_routes"][name]["descriptor_version"] = descriptor.version.into();
            assembly["execution_routes"][name]["target_role"] = "life-graph-runner".into();
        }
    }
    pub(super) async fn advertise_runner_tools(
        graph: &GraphDomain,
        local_node_id: &str,
        inboxes: &InboxRegistry,
        conn_id: Uuid,
        identity: Option<&GuestIdentity>,
        advertisement: RunnerToolAdvertisement,
    ) -> IpcResponse {
        let apply = async {
            advertisement.validate().map_err(anyhow::Error::msg)?;
            let identity = identity.ok_or_else(|| anyhow::anyhow!("unregistered runner"))?;
            let hotel = Self::local_hotel_name(graph, local_node_id)
                .ok_or_else(|| anyhow::anyhow!("unknown hotel"))?;
            let guest = graph
                .get_guest(&hotel, &identity.guest_id)?
                .ok_or_else(|| anyhow::anyhow!("runner is not a hotel-managed guest"))?;
            // Only enrolled native roles publish, each inside its own read
            // surface. The generic graph datasource and raw queries remain
            // internal.
            let prefix = native_runner_prefix(&identity.role);
            anyhow::ensure!(
                guest.is_active && guest.role == identity.role && prefix.is_some(),
                "runner role is not enrolled"
            );
            let prefix = prefix.unwrap_or_default();
            let writes = native_runner_writes(&identity.role);
            anyhow::ensure!(
                advertisement
                    .tools
                    .iter()
                    .all(|tool| tool.name.starts_with(prefix)
                        && (tool.read_only || writes)
                        && identity.supported_tools.contains(&tool.name)),
                "tool outside runner's enrolled scope"
            );
            let mut guard = inboxes.lock().await;
            let subscriber = guard
                .get_mut(&identity.role)
                .and_then(|entries| {
                    entries.iter_mut().find(|entry| {
                        entry.conn_id == conn_id
                            && entry.guest_id == identity.guest_id
                            && !entry.tx.is_closed()
                    })
                })
                .ok_or_else(|| anyhow::anyhow!("superseded runner connection"))?;
            if let Some(previous) = &subscriber.runner_tools {
                if previous == &advertisement {
                    return Ok(());
                }
                anyhow::ensure!(
                    advertisement.revision > previous.revision,
                    "stale or conflicting advertisement"
                );
                for tool in &advertisement.tools {
                    if let Some(old) = previous.tools.iter().find(|old| old.name == tool.name) {
                        anyhow::ensure!(
                            old == tool || tool.version > old.version,
                            "changed descriptor requires a new tool version"
                        );
                    }
                }
            }
            // Persist contract history, never connection liveness. The same
            // version cannot silently acquire different semantics on restart.
            let key = format!("__runner_tool_versions__:{}", identity.guest_id);
            let mut history: std::collections::BTreeMap<String, RunnerToolDescriptor> = graph
                .get_config_value(&key)?
                .map(|raw| serde_json::from_str(&raw))
                .transpose()?
                .unwrap_or_default();
            for tool in &advertisement.tools {
                if let Some(old) = history.get(&tool.name) {
                    anyhow::ensure!(
                        tool.version >= old.version && (tool.version != old.version || tool == old),
                        "persisted tool version is stale or conflicting"
                    );
                }
                history.insert(tool.name.clone(), tool.clone());
            }
            graph.set_config_value(&key, &serde_json::to_string(&history)?)?;
            subscriber.runner_tools = Some(advertisement);
            Ok::<_, anyhow::Error>(())
        }
        .await;
        match apply {
            Ok(()) => IpcResponse::success("runner_tools", None),
            Err(error) => IpcResponse::error(
                "runner_tools",
                "RUNNER_ADVERTISEMENT_DENIED",
                error.to_string(),
            ),
        }
    }

    pub(super) async fn resolve_runner_tool(
        graph: &GraphDomain,
        inboxes: &InboxRegistry,
        leases: &Arc<Mutex<RuntimeLeaseRegistry>>,
        identity: Option<&GuestIdentity>,
        endpoint_id: &str,
        exposed_name: &str,
        caller_id: &str,
        principal: Option<&McpOAuthPrincipal>,
    ) -> anyhow::Result<ResolvedRunnerTool> {
        let membrane = format!("mcp-membrane-{endpoint_id}");
        let identity = identity.ok_or_else(|| anyhow::anyhow!("unregistered membrane"))?;
        anyhow::ensure!(
            (identity.role == "mcp-membrane" && identity.guest_id == membrane)
                || (identity.role == "mcp-catalog"
                    && identity.guest_id == format!("{membrane}:catalog")),
            "endpoint identity mismatch"
        );
        let lease = leases
            .lock()
            .await
            .inspect(&membrane)
            .ok_or_else(|| anyhow::anyhow!("membrane lease missing"))?;
        anyhow::ensure!(
            lease.owner_guest_id == membrane
                && lease.is_active()
                && lease.lease_expires_at > unix_ts(),
            "membrane lease expired"
        );
        let membrane_conn = {
            let guard = inboxes.lock().await;
            guard
                .get("mcp-membrane")
                .and_then(|entries| {
                    entries
                        .iter()
                        .find(|entry| entry.guest_id == membrane && !entry.tx.is_closed())
                })
                .map(|entry| entry.conn_id)
                .ok_or_else(|| anyhow::anyhow!("membrane disconnected"))?
        };
        anyhow::ensure!(
            leases
                .lock()
                .await
                .active_leases_for_connection(membrane_conn)
                .iter()
                .any(|lease| lease.lease_scope == membrane
                    && lease.is_active()
                    && lease.lease_expires_at > unix_ts()),
            "membrane connection superseded"
        );
        let config: McpEndpointConfig = serde_json::from_str(
            &graph
                .get_config_value(&format!("__mcp_endpoint__:{endpoint_id}"))?
                .ok_or_else(|| anyhow::anyhow!("endpoint unavailable"))?,
        )?;
        if endpoint_id == "memory-recall" && matches!(exposed_name, "muninn.remember_claude" | "muninn.remember_personal") {
            anyhow::ensure!(graph.memory_hot_current(None, &membrane_conn.to_string(), &serde_json::to_value(&config)?, unix_ts())?, "restore intent no longer current");
        }
        let spec = config
            .tools
            .iter()
            .find(|spec| spec.name == exposed_name)
            .ok_or_else(|| anyhow::anyhow!("tool not granted to endpoint"))?;
        let caller = admit_runner_caller(
            &config.effective_auth(spec),
            exposed_name,
            caller_id,
            principal,
            unix_ts(),
        )?;
        let McpInboundTransform::FieldMap {
            action,
            target:
                McpRouteTarget::RunnerTool {
                    runner_id,
                    tool_name,
                    version,
                },
            mappings,
        } = &spec.inbound_transform
        else {
            anyhow::bail!("not a native runner binding")
        };
        anyhow::ensure!(
            action == tool_name && mappings.is_empty(),
            "native contract cannot be transformed"
        );
        let guest = graph
            .get_guest(&lease.authority_hotel, runner_id)?
            .ok_or_else(|| anyhow::anyhow!("runner enrollment removed"))?;
        anyhow::ensure!(
            guest.is_active
                && native_runner_prefix(&guest.role)
                    .is_some_and(|prefix| tool_name.starts_with(prefix)),
            "runner enrollment disabled"
        );
        let runner_role = guest.role.clone();
        anyhow::ensure!(
            config
                .preapproval_rules
                .iter()
                .any(|rule| rule.action_pattern == *tool_name
                    && rule.target.as_ref()
                        == Some(match &spec.inbound_transform {
                            McpInboundTransform::FieldMap { target, .. } => target,
                            _ => unreachable!(),
                        })
                    && rule.expires_at.is_some_and(|expiry| unix_ts() <= expiry)),
            "native runner requires finite target-bound preapproval"
        );
        let guard = inboxes.lock().await;
        let runner = guard
            .get(runner_role.as_str())
            .and_then(|entries| {
                entries
                    .iter()
                    .find(|entry| entry.guest_id == *runner_id && !entry.tx.is_closed())
            })
            .ok_or_else(|| anyhow::anyhow!("runner disconnected"))?;
        let descriptor = runner
            .runner_tools
            .as_ref()
            .and_then(|ad| {
                ad.tools
                    .iter()
                    .find(|tool| tool.name == *tool_name && tool.version == *version)
            })
            .ok_or_else(|| anyhow::anyhow!("runner descriptor missing or stale"))?;
        // A write-capable role's tools, and any write tool, are served only
        // behind an issuer-vouched OAuth resource binding, never a static
        // bearer grant. The role decides, not the runner's own read_only claim.
        let writes = native_runner_writes(&runner_role);
        anyhow::ensure!(
            descriptor.read_only || writes,
            "write tool from a read-only role"
        );
        anyhow::ensure!(
            !(writes || !descriptor.read_only)
                || matches!(config.effective_auth(spec), McpAuthScheme::OAuthResource(_)),
            "write tool requires an OAuth resource binding"
        );
        // An agent-rostered binding shows the caller the runner's contract
        // plus a required `agent`, naming only its own client's agents.
        let descriptor = match (config.effective_auth(spec), principal) {
            (McpAuthScheme::OAuthResource(binding), Some(principal))
                if binding.requires_agent() =>
            {
                let agents = binding
                    .agents_for(&principal.client_id)
                    .ok_or_else(|| anyhow::anyhow!("client has no agent roster"))?;
                descriptor.with_agent_argument(agents).ok_or_else(|| {
                    anyhow::anyhow!("runner contract cannot take an agent argument")
                })?
            }
            _ => descriptor.clone(),
        };
        // Return a single descriptor, never the runner's full catalog.
        Ok(ResolvedRunnerTool {
            descriptor,
            runner: runner.clone(),
            runner_role,
            config,
            membrane,
            caller,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn invoke_runner_tool(
        graph: &GraphDomain,
        inboxes: &InboxRegistry,
        leases: &Arc<Mutex<RuntimeLeaseRegistry>>,
        identity: Option<&GuestIdentity>,
        conn_id: Uuid,
        node: &str,
        endpoint_id: &str,
        exposed_name: &str,
        version: u32,
        arguments: serde_json::Value,
        caller_id: &str,
        session_id: &str,
        turn_id: &str,
        principal: Option<&McpOAuthPrincipal>,
    ) -> IpcResponse {
        let started = std::time::Instant::now();
        let mut operation = None;
        let mut observed_caller = caller_id.to_owned();
        let dispatch = async {
            let ResolvedRunnerTool {
                descriptor,
                runner,
                runner_role,
                config,
                membrane,
                caller,
            } = Self::resolve_runner_tool(
                graph,
                inboxes,
                leases,
                identity,
                endpoint_id,
                exposed_name,
                caller_id,
                principal,
            )
            .await?;
            observed_caller = caller.caller_id.clone();
            operation = Some(descriptor.name.clone());
            anyhow::ensure!(
                identity.is_some_and(|id| id.role == "mcp-membrane" && id.guest_id == membrane),
                "catalog connection cannot invoke"
            );
            anyhow::ensure!(
                leases
                    .lock()
                    .await
                    .active_leases_for_connection(conn_id)
                    .iter()
                    .any(|lease| lease.lease_scope == membrane
                        && lease.is_active()
                        && lease.lease_expires_at > unix_ts()),
                "connection does not hold membrane lease"
            );
            anyhow::ensure!(
                descriptor.version == version && !session_id.is_empty() && !turn_id.is_empty(),
                "stale version or missing correlation"
            );
            let spec = config
                .tools
                .iter()
                .find(|spec| spec.name == exposed_name)
                .unwrap();
            // Re-admit at dispatch time: expiry is checked again here.
            let caller = admit_runner_caller(
                &config.effective_auth(spec),
                exposed_name,
                caller_id,
                principal,
                unix_ts(),
            )?;
            anyhow::ensure!(
                config
                    .preapproval_rules
                    .iter()
                    .any(|rule| rule.action_pattern == descriptor.name
                        && rule.target.as_ref()
                            == match &spec.inbound_transform {
                                McpInboundTransform::FieldMap { target, .. } => Some(target),
                                _ => None,
                            }
                        && rule.expires_at.is_some_and(|expiry| unix_ts() <= expiry)),
                "native runner requires finite target-bound preapproval"
            );
            descriptor
                .validate_arguments(&arguments)
                .map_err(anyhow::Error::msg)?;
            // The agent is admitted against the roster of the client the
            // issuer vouched for, then leaves the arguments: the runner reads
            // it only from the hotel-built trust context.
            let mut arguments = arguments;
            let agent = match (config.effective_auth(spec), principal) {
                (McpAuthScheme::OAuthResource(binding), Some(principal)) => {
                    // `agent` is reserved on every OAuth binding: it always
                    // leaves the arguments, and a binding without a roster
                    // refuses it, even where a runner's own contract names it.
                    let named = arguments
                        .as_object_mut()
                        .and_then(|object| object.remove(MCP_AGENT_ARGUMENT));
                    anyhow::ensure!(
                        named.as_ref().is_none_or(serde_json::Value::is_string),
                        "agent must be a string"
                    );
                    binding
                        .admit_agent(
                            &principal.client_id,
                            named.as_ref().and_then(serde_json::Value::as_str),
                        )
                        .map_err(anyhow::Error::msg)?
                }
                _ => None,
            };
            let mut payload = serde_json::json!({"action":"execute_tool", "tool_name":descriptor.name,
                "arguments":arguments,"identity":{"agent_id":format!("mcp:{}", caller.caller_id)},
                "session_id":session_id,"turn_id":turn_id,
                "reply_to":node,"reply_role":"mcp-membrane","reply_guest_id":membrane});
            // Bearer payloads are unchanged; only OAuth callers add the
            // hotel-built trust context. The runner never sees the token or
            // the subject in clear.
            if let Some(mut trust) = caller.trust {
                if let Some(agent) = agent {
                    trust["agent"] = agent.into();
                }
                payload["trust"] = trust;
            }
            // Keep the registry locked through queue admission. Replacement or
            // disconnect cannot redirect this call to an older incarnation.
            let guard = inboxes.lock().await;
            anyhow::ensure!(
                guard
                    .get("mcp-membrane")
                    .is_some_and(
                        |entries| entries.iter().any(|entry| entry.conn_id == conn_id
                            && entry.guest_id == membrane
                            && !entry.tx.is_closed())
                    ),
                "membrane connection superseded"
            );
            let latest = graph
                .get_config_value(&format!("__mcp_endpoint__:{endpoint_id}"))?
                .ok_or_else(|| anyhow::anyhow!("endpoint revoked before admission"))?;
            anyhow::ensure!(
                serde_json::from_str::<McpEndpointConfig>(&latest)? == config,
                "endpoint changed before admission"
            );
            anyhow::ensure!(
                guard
                    .get(runner_role.as_str())
                    .is_some_and(|entries| entries
                        .iter()
                        .any(|entry| entry.conn_id == runner.conn_id
                            && entry.runner_tools == runner.runner_tools
                            && !entry.tx.is_closed())),
                "runner replaced before admission"
            );
            if endpoint_id == "memory-recall" && matches!(exposed_name, "muninn.remember_claude" | "muninn.remember_personal") {
                anyhow::ensure!(graph.memory_hot_current(None, &conn_id.to_string(), &serde_json::to_value(&config)?, unix_ts())?, "restore intent no longer current");
            }
            runner
                .tx
                .send(IpcResponse::InboundTask {
                    source_node: node.into(),
                    task_id: Uuid::new_v4(),
                    task_json: payload.to_string(),
                })
                .map_err(|_| anyhow::anyhow!("runner delivery failed"))?;
            Ok::<_, anyhow::Error>(())
        }
        .await;
        NativeToolObservation {
            phase: "invoke",
            allowed: dispatch.is_ok(),
            endpoint: endpoint_id,
            exposed_tool: exposed_name,
            caller: &observed_caller,
            session: session_id,
            turn: turn_id,
            operation: operation.as_deref(),
            elapsed: started.elapsed(),
        }
        .emit();
        match dispatch {
            Ok(()) => IpcResponse::success("runner_tool", None),
            Err(error) => {
                IpcResponse::error("runner_tool", "RUNNER_TOOL_DENIED", error.to_string())
            }
        }
    }
}
