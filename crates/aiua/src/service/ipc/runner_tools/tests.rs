//! Real UDS hotel tests. Runner payload/results are synthetic here; the
//! process composition test separately exercises the real LifeGraph provider.
use super::*;
use ansible_mesh_core::storage::{GuestRecord, HotelRecord};
use ansible_mesh_core::{NodeCapabilities, sqlite_storage::SqliteGraphStorage};
use philotic_client::PhiloticClient;

mod memory_save;

struct Fixture {
    graph: Arc<GraphDomain>,
    socket: String,
    server: tokio::task::JoinHandle<()>,
    inboxes: InboxRegistry,
    leases: Arc<Mutex<RuntimeLeaseRegistry>>,
    parked: Arc<Mutex<HashMap<String, Vec<ParkedInboundTask>>>>,
    ledger: Mutex<mpsc::UnboundedReceiver<crate::LedgerCommand>>,
    peer_sockets: Arc<RwLock<HashMap<String, String>>>,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_file(&self.socket);
    }
}
impl Fixture {
    async fn new() -> Self {
        Self::with_gate(super::super::oauth_gate::OAuthGate::new(Arc::new(
            FakeIssuer,
        )))
        .await
    }
    async fn with_gate(gate: super::super::oauth_gate::OAuthGate) -> Self {
        let socket = format!("/tmp/runner-tools-{}.sock", Uuid::new_v4());
        let store = SqliteGraphStorage::open(":memory:").unwrap();
        let graph = Arc::new(GraphDomain::new(Arc::new(store.adapter())));
        graph
            .upsert_hotel(&HotelRecord {
                hotel_name: "fixture".into(),
                capabilities: NodeCapabilities {
                    node_id: "fixture-node".into(),
                    roles: vec![],
                    models: vec![],
                    tools: vec![],
                    constraints: Default::default(),
                    build_version: String::new(),
                },
                mesh_port: 0,
                blob_port: 0,
                execution_port: 0,
                ipc_socket_path: socket.clone(),
                active_pid: None,
                mesh_host: None,
            })
            .unwrap();
        graph
            .upsert_guest(&GuestRecord {
                hotel_name: "fixture".into(),
                guest_id: "life-fixture".into(),
                role: "life-graph-runner".into(),
                config_json: "{}".into(),
                is_active: true,
                active_pid: None,
                last_active_at: None,
            })
            .unwrap();
        graph
            .upsert_guest(&GuestRecord {
                hotel_name: "fixture".into(),
                guest_id: "ig-fixture".into(),
                role: "intel-graph-runner".into(),
                config_json: "{}".into(),
                is_active: true,
                active_pid: None,
                last_active_at: None,
            })
            .unwrap();
        graph
            .upsert_guest(&GuestRecord {
                hotel_name: "fixture".into(),
                guest_id: "memory-fixture".into(),
                role: "memory-recall-runner".into(),
                config_json: "{}".into(),
                is_active: true,
                active_pid: None,
                last_active_at: None,
            })
            .unwrap();
        let now = unix_ts();
        graph.set_config_value("__mcp_endpoint__:fixture", &serde_json::json!({
            "endpoint_id":"fixture","owner_agent_id":"fixture-owner","port":19000,"updated_at":now,
            "tools":[{"name":"node-recall","description":"must be replaced","input_schema":{"type":"object"},
                "inbound_transform":{"kind":"field_map","action":"life.view.node","target":{"kind":"runner_tool","runner_id":"life-fixture","tool_name":"life.view.node","version":1},"mappings":[]},
                "outbound_transform":{"kind":"pass_through"},"auth":{"scheme":"bearer_token","grants":[{"token_id":"fixture-caller","vault_ref":"synthetic","scopes":["node-recall"],"expires_at":now+60}]}},
                {"name":"ig.task.read","description":"must be replaced","input_schema":{"type":"object"},
                "inbound_transform":{"kind":"field_map","action":"ig.task.read","target":{"kind":"runner_tool","runner_id":"ig-fixture","tool_name":"ig.task.read","version":1},"mappings":[]},
                "outbound_transform":{"kind":"pass_through"},"auth":oauth_binding()}],
            "preapproval_rules":[{"action_pattern":"life.view.node","target":{"kind":"runner_tool","runner_id":"life-fixture","tool_name":"life.view.node","version":1},"approved_by_turn":"synthetic-fixture","approved_at":now,"expires_at":now+60},
                {"action_pattern":"ig.task.read","target":{"kind":"runner_tool","runner_id":"ig-fixture","tool_name":"ig.task.read","version":1},"approved_by_turn":"synthetic-fixture","approved_at":now,"expires_at":now+60}]
        }).to_string()).unwrap();
        let (tx, ledger) = super::super::test_dispatcher_channel();
        let server = IpcServer::new(socket.clone(), "fixture-node", tx, graph.clone())
            .with_oauth_gate(Some(Arc::new(gate)));
        let inboxes = server.inboxes();
        let leases = server.mcp_membrane_leases.clone();
        let parked = server.parked_inbound.clone();
        let peer_sockets = server.peer_sockets.clone();
        let server = tokio::spawn(async move {
            server.run().await.unwrap();
        });
        for _ in 0..100 {
            if std::path::Path::new(&socket).exists() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        Self {
            graph,
            socket,
            server,
            inboxes,
            leases,
            parked,
            ledger: Mutex::new(ledger),
            peer_sockets,
        }
    }
    async fn connect(&self, guest: &str, role: &str, tools: Vec<String>) -> PhiloticClient {
        PhiloticClient::connect_at(
            &self.socket,
            GuestIdentity {
                guest_id: guest.into(),
                role: role.into(),
                supported_tools: tools,
            },
        )
        .await
        .unwrap()
    }
    async fn runner(&self) -> PhiloticClient {
        self.connect(
            "life-fixture",
            "life-graph-runner",
            vec!["life.view.node".into()],
        )
        .await
    }
    async fn membrane(&self) -> PhiloticClient {
        let mut client = self
            .connect("mcp-membrane-fixture", "mcp-membrane", vec![])
            .await;
        assert!(matches!(
            client
                .send_request(IpcRequest::AcquireMcpMembraneLease {
                    lease_key: "mcp-membrane-fixture".into(),
                    port: 19000
                })
                .await
                .unwrap(),
            IpcResponse::McpMembraneLease {
                mcp_granted: true,
                ..
            }
        ));
        // Authorization cases control their own lease window. The global
        // cfg(test) one-second TTL is for lease-handler expiry tests, not a
        // deadline for these unrelated UDS round trips.
        let now = unix_ts();
        self.replace_membrane_lease(now, u64::MAX - now).await;
        client
    }

    async fn replace_membrane_lease(&self, now: u64, ttl: u64) -> philotic_client::LeaseEnvelope {
        use crate::service::lease::{LeaseAcquireOutcome, NoopLeaseObserver};
        let connection = self.inboxes.lock().await["mcp-membrane"][0].conn_id;
        let mut leases = self.leases.lock().await;
        let mut observer = NoopLeaseObserver;
        let candidate = leases
            .release("mcp-membrane-fixture", connection, &mut observer)
            .expect("fixture membrane must already hold its lease");
        let outcome = leases.acquire(connection, candidate, ttl, now, &mut observer);
        let LeaseAcquireOutcome::Granted(lease) = outcome else {
            panic!("fixture lease replacement was denied: {outcome:?}");
        };
        assert_eq!(lease.lease_expires_at, now + ttl);
        lease
    }
}
fn advertisement() -> RunnerToolAdvertisement {
    RunnerToolAdvertisement {
        protocol_version: 1,
        revision: 1,
        tools: vec![RunnerToolDescriptor {
            name: "life.view.node".into(),
            version: 1,
            description: "synthetic node read".into(),
            read_only: true,
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,"required":["id"],"properties":{"id":{"type":"string","minLength":1,"maxLength":512},"edge_limit":{"type":"integer","minimum":1,"maximum":200}}}),
        }],
    }
}
async fn advertise(client: &mut PhiloticClient, ad: RunnerToolAdvertisement) -> bool {
    matches!(
        client
            .send_request(IpcRequest::AdvertiseRunnerTools { advertisement: ad })
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    )
}
async fn descriptor_response(
    client: &mut PhiloticClient,
    endpoint: &str,
    tool: &str,
) -> IpcResponse {
    client
        .send_request(IpcRequest::GetRunnerTool {
            endpoint_id: endpoint.into(),
            tool_name: tool.into(),
            caller_id: "fixture-caller".into(),
            oauth_token: None,
        })
        .await
        .expect("fixture descriptor IPC request failed")
}
async fn visible(client: &mut PhiloticClient, endpoint: &str, tool: &str) -> bool {
    matches!(
        descriptor_response(client, endpoint, tool).await,
        IpcResponse::Standard { ok: true, .. }
    )
}
fn assert_fixture_response(response: IpcResponse, expected_ok: bool, expected_message: &str) {
    assert!(
        matches!(&response, IpcResponse::Standard { ok, message, .. } if *ok == expected_ok && message.contains(expected_message)),
        "expected ok={expected_ok} and message containing {expected_message:?}; got {response:?}"
    );
}

fn invocation(caller: &str, arguments: serde_json::Value) -> IpcRequest {
    IpcRequest::InvokeRunnerTool {
        endpoint_id: "fixture".into(),
        tool_name: "node-recall".into(),
        version: 1,
        arguments,
        caller_id: caller.into(),
        session_id: "session-1".into(),
        turn_id: "turn-1".into(),
        oauth_token: None,
    }
}

#[tokio::test]
async fn native_runner_tools_real_uds_registration_scope_replacement_and_return() {
    let fixture = Fixture::new().await;
    let mut runner = fixture.runner().await;
    assert!(advertise(&mut runner, advertisement()).await);
    assert!(
        advertise(&mut runner, advertisement()).await,
        "idempotent retry"
    );
    let mut newer = advertisement();
    newer.revision = 2;
    assert!(advertise(&mut runner, newer).await);
    assert!(
        !advertise(&mut runner, advertisement()).await,
        "older revision cannot replace newer publication"
    );
    let mut conflicting = advertisement();
    conflicting.tools[0].description = "changed".into();
    assert!(!advertise(&mut runner, conflicting.clone()).await);
    conflicting.revision = 3;
    assert!(
        !advertise(&mut runner, conflicting).await,
        "same version semantics are immutable"
    );
    let mut membrane = fixture.membrane().await;
    assert!(visible(&mut membrane, "fixture", "node-recall").await);
    for caller in ["", "wrong-caller"] {
        assert!(matches!(
            membrane
                .send_request(IpcRequest::GetRunnerTool {
                    endpoint_id: "fixture".into(),
                    tool_name: "node-recall".into(),
                    caller_id: caller.into(),
                    oauth_token: None,
                })
                .await
                .unwrap(),
            IpcResponse::Standard { ok: false, .. }
        ));
    }
    let mut old_wire = serde_json::to_value(IpcRequest::GetRunnerTool {
        endpoint_id: "fixture".into(),
        tool_name: "node-recall".into(),
        caller_id: "fixture-caller".into(),
        oauth_token: None,
    })
    .unwrap();
    old_wire["payload"]
        .as_object_mut()
        .unwrap()
        .remove("caller_id");
    let old_request = serde_json::from_value(old_wire).unwrap();
    assert!(
        matches!(
            membrane.send_request(old_request).await.unwrap(),
            IpcResponse::Standard { ok: false, .. }
        ),
        "unbound prototype descriptor request must fail closed"
    );
    assert!(!visible(&mut membrane, "another-endpoint", "node-recall").await);
    assert!(!visible(&mut membrane, "fixture", "life.observe").await);
    let mut intruder = fixture.connect("intruder", "agent", vec![]).await;
    assert!(!visible(&mut intruder, "fixture", "node-recall").await);
    for request in [
        invocation("wrong-caller", serde_json::json!({"id":"goal"})),
        invocation(
            "fixture-caller",
            serde_json::json!({"id":"goal","reply_guest_id":"intruder"}),
        ),
        invocation(
            "fixture-caller",
            serde_json::json!({"id":"goal","edge_limit":201}),
        ),
    ] {
        assert!(matches!(
            membrane.send_request(request).await.unwrap(),
            IpcResponse::Standard { ok: false, .. }
        ));
    }
    assert!(matches!(
        membrane
            .send_request(invocation(
                "fixture-caller",
                serde_json::json!({"id":"goal","edge_limit":1})
            ))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    ));
    let IpcResponse::InboundTask { task_json, .. } = runner.recv_task().await.unwrap() else {
        panic!("runner task")
    };
    let task: serde_json::Value = serde_json::from_str(&task_json).unwrap();
    assert_eq!(task["identity"]["agent_id"], "mcp:fixture-caller");
    assert_eq!(task["reply_guest_id"], "mcp-membrane-fixture");
    assert_eq!(task["turn_id"], "turn-1");
    assert_eq!(task["tool_name"], "life.view.node");
    runner.send_request(IpcRequest::EmitTask {target_node:"fixture-node".into(),target_role:"mcp-membrane".into(),target_guest_id:Some("mcp-membrane-fixture".into()),task_json:serde_json::json!({"action":"datasource_response","turn_id":"turn-1","result":{"synthetic":true}}).to_string()}).await.unwrap();
    assert!(
        matches!(membrane.recv_task().await.unwrap(),IpcResponse::InboundTask {task_json,..} if task_json.contains("turn-1"))
    );
    let mut replacement = fixture.runner().await;
    assert!(
        !visible(&mut membrane, "fixture", "node-recall").await,
        "new connection needs fresh publication"
    );
    assert!(
        !advertise(&mut runner, advertisement()).await,
        "superseded connection cannot advertise"
    );
    assert!(advertise(&mut replacement, advertisement()).await);
    assert!(visible(&mut membrane, "fixture", "node-recall").await);
    let mut conflicting = advertisement();
    conflicting.tools[0].description = "changed after restart".into();
    let mut restarted = fixture.runner().await;
    assert!(
        !advertise(&mut restarted, conflicting).await,
        "persisted contract survives connection restart"
    );
    assert!(advertise(&mut restarted, advertisement()).await);
    membrane
        .send_request(IpcRequest::ReleaseMcpMembraneLease {
            lease_key: "mcp-membrane-fixture".into(),
        })
        .await
        .unwrap();
    assert!(
        !visible(&mut membrane, "fixture", "node-recall").await,
        "lease loss removes projection"
    );
    assert!(matches!(
        membrane
            .send_request(invocation(
                "fixture-caller",
                serde_json::json!({"id":"goal"})
            ))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: false, .. }
    ));
}

#[tokio::test]
async fn native_runner_tools_do_not_grant_from_publication_or_disabled_enrollment() {
    let fixture = Fixture::new().await;
    let mut runner = fixture.runner().await;
    let mut bad = advertisement();
    bad.tools[0].name = "graph.query".into();
    assert!(!advertise(&mut runner, bad).await);
    let mut bad = advertisement();
    bad.tools[0].read_only = false;
    assert!(!advertise(&mut runner, bad).await);
    let mut bad = advertisement();
    bad.protocol_version = 2;
    assert!(!advertise(&mut runner, bad).await);
    let mut bad = advertisement();
    bad.tools.push(bad.tools[0].clone());
    assert!(!advertise(&mut runner, bad).await);
    let mut bad = advertisement();
    bad.tools[0].input_schema["properties"]["id"]["pattern"] = "^allowed$".into();
    assert!(
        !advertise(&mut runner, bad).await,
        "unsupported constraints cannot be silently ignored"
    );
    assert!(advertise(&mut runner, advertisement()).await);
    let mut membrane = fixture.membrane().await;
    assert!(visible(&mut membrane, "fixture", "node-recall").await);
    let mut versioned = advertisement();
    versioned.revision = 2;
    versioned.tools[0].version = 2;
    assert!(advertise(&mut runner, versioned).await);
    assert!(
        !visible(&mut membrane, "fixture", "node-recall").await,
        "endpoint must explicitly approve the new tool version"
    );
    assert!(matches!(
        membrane
            .send_request(invocation(
                "fixture-caller",
                serde_json::json!({"id":"goal"})
            ))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: false, .. }
    ));
    let mut guest = fixture
        .graph
        .get_guest("fixture", "life-fixture")
        .unwrap()
        .unwrap();
    guest.is_active = false;
    fixture.graph.upsert_guest(&guest).unwrap();
    assert!(!visible(&mut membrane, "fixture", "node-recall").await);
    assert!(!advertise(&mut runner, advertisement()).await);
}

#[tokio::test]
async fn native_runner_tools_assembly_uses_only_preselected_authorized_routes() {
    let fixture = Fixture::new().await;
    let mut runner = fixture.runner().await;
    assert!(advertise(&mut runner, advertisement()).await);
    let mut empty = serde_json::json!({"tools_for_model":[],"execution_routes":{}});
    IpcServer::project_runner_definitions(&fixture.inboxes, &mut empty, "fixture-node").await;
    assert_eq!(
        empty["tools_for_model"],
        serde_json::json!([]),
        "publication cannot create a grant"
    );
    let mut assembly = serde_json::json!({"tools_for_model":[{"tool_name":"life.view.node","description":"legacy","input_schema":{"type":"object"}}],"execution_routes":{"life.view.node":{"runner_id":"life-fixture","target_node":"other-node"}}});
    IpcServer::project_runner_definitions(&fixture.inboxes, &mut assembly, "fixture-node").await;
    assert_eq!(
        assembly["tools_for_model"][0]["description"], "legacy",
        "local publication cannot replace a remote owner's contract"
    );
    assembly["execution_routes"]["life.view.node"]["target_node"] = "fixture-node".into();
    IpcServer::project_runner_definitions(&fixture.inboxes, &mut assembly, "fixture-node").await;
    assert_eq!(
        assembly["tools_for_model"][0]["input_schema"]["required"],
        serde_json::json!(["id"])
    );
    assert_eq!(
        assembly["execution_routes"]["life.view.node"]["descriptor_version"],
        1
    );
}

#[tokio::test]
async fn native_runner_tools_expired_approval_and_expired_lease_fail_closed() {
    let fixture = Fixture::new().await;
    let mut runner = fixture.runner().await;
    assert!(advertise(&mut runner, advertisement()).await);
    let mut membrane = fixture.membrane().await;
    assert_eq!(
        fixture
            .leases
            .lock()
            .await
            .inspect("mcp-membrane-fixture")
            .unwrap()
            .lease_expires_at,
        u64::MAX
    );
    assert_fixture_response(
        descriptor_response(&mut membrane, "fixture", "node-recall").await,
        true,
        "Success",
    );
    let original = fixture
        .graph
        .get_config_value("__mcp_endpoint__:fixture")
        .unwrap()
        .unwrap();
    let mut config: serde_json::Value = serde_json::from_str(&original).unwrap();
    config["preapproval_rules"][0]["expires_at"] = 0.into();
    fixture
        .graph
        .set_config_value("__mcp_endpoint__:fixture", &config.to_string())
        .unwrap();
    assert_fixture_response(
        descriptor_response(&mut membrane, "fixture", "node-recall").await,
        false,
        "native runner requires finite target-bound preapproval",
    );
    fixture
        .graph
        .set_config_value("__mcp_endpoint__:fixture", &original)
        .unwrap();
    // Restore a successful control before isolating the lease deadline case.
    assert_fixture_response(
        descriptor_response(&mut membrane, "fixture", "node-recall").await,
        true,
        "Success",
    );
    let expired = fixture.replace_membrane_lease(0, 0).await;
    assert!(
        expired.is_active(),
        "status remains Active; the deadline must cause denial"
    );
    assert_eq!(expired.lease_expires_at, 0);
    assert_fixture_response(
        descriptor_response(&mut membrane, "fixture", "node-recall").await,
        false,
        "membrane lease expired",
    );
    assert_fixture_response(
        membrane
            .send_request(invocation(
                "fixture-caller",
                serde_json::json!({"id":"goal"}),
            ))
            .await
            .unwrap(),
        false,
        "membrane lease expired",
    );
}

#[test]
fn native_runner_tools_observation_has_only_allowlisted_metadata() {
    let canary = "SYNTHETIC-SECRET-IDENTITY-CANARY";
    let observation = NativeToolObservation {
        phase: "invoke",
        allowed: false,
        endpoint: canary,
        exposed_tool: canary,
        caller: canary,
        session: canary,
        turn: canary,
        operation: None,
        elapsed: std::time::Duration::from_micros(17),
    };
    let metadata = observation.metadata();
    let keys = metadata
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        keys,
        std::collections::BTreeSet::from([
            "event",
            "phase",
            "policy_outcome",
            "policy_code",
            "endpoint_ref",
            "tool_ref",
            "caller_ref",
            "session_ref",
            "turn_ref",
            "operation",
            "admission_duration_us"
        ])
    );
    assert!(!metadata.to_string().contains(canary));
    assert_eq!(metadata["policy_outcome"], "denied");
    assert_eq!(metadata["admission_duration_us"], 17);
}

// ── IntelliGraph runner over an OAuth resource ───────────────────────────────

fn oauth_binding() -> serde_json::Value {
    serde_json::json!({"scheme":"oauth_resource","issuer":"https://issuer.example",
        "resource":"https://mcp.example/intelligraph/mcp","scope":"intelligraph:task.read",
        "allowed_clients":["claude"],"allowed_subjects":["synthetic-owner"]})
}

/// A synthetic issuer: each token names the one way its introspection
/// differs from a good Claude token for the IntelliGraph resource.
struct FakeIssuer;
#[async_trait::async_trait]
impl super::super::oauth_gate::OAuthIntrospector for FakeIssuer {
    fn issuer(&self) -> &str {
        "https://issuer.example"
    }
    async fn inspect(&self, token: &str) -> anyhow::Result<native_memory::oauth::Introspection> {
        let now = unix_ts();
        let mut reply = serde_json::json!({"active":true,"iss":"https://issuer.example",
            "sub":"synthetic-owner","client_id":"claude",
            "aud":"https://mcp.example/intelligraph/mcp","scope":"intelligraph:task.read",
            "iat":now-10,"exp":now+300,"grant_version":"0:1"});
        match token {
            "good" => {}
            "memory-audience" => reply["aud"] = "https://mcp.example/memory/mcp".into(),
            "wrong-scope" => reply["scope"] = "native-memory:recall".into(),
            "other-client" => reply["client_id"] = "chatgpt".into(),
            "other-subject" => reply["sub"] = "someone-else".into(),
            "inactive" => reply["active"] = false.into(),
            "expired" => reply["exp"] = (now - 1).into(),
            _ => anyhow::bail!("issuer denied"),
        }
        Ok(serde_json::from_value(reply)?)
    }
}

fn good_principal() -> McpOAuthPrincipal {
    McpOAuthPrincipal {
        iss: "https://issuer.example".into(),
        sub: "synthetic-owner".into(),
        client_id: "claude".into(),
        aud: "https://mcp.example/intelligraph/mcp".into(),
        scope: vec!["intelligraph:task.read".into()],
        iat: 0,
        exp: 0,
        grant_version: None,
    }
}

fn bearer(token: &str) -> Option<philotic_client::OAuthBearer> {
    Some(philotic_client::OAuthBearer::new(token))
}

fn ig_advertisement() -> RunnerToolAdvertisement {
    RunnerToolAdvertisement {
        protocol_version: 1,
        revision: 1,
        tools: vec![RunnerToolDescriptor {
            name: "ig.task.read".into(),
            version: 1,
            description: "synthetic exact task read".into(),
            read_only: true,
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                "required":["task_ref","expected_revision"],
                "properties":{"task_ref":{"type":"string","minLength":1,"maxLength":200},
                    "expected_revision":{"type":"integer","minimum":1}}}),
        }],
    }
}

async fn ig_runner(fixture: &Fixture) -> PhiloticClient {
    fixture
        .connect(
            "ig-fixture",
            "intel-graph-runner",
            vec!["ig.task.read".into()],
        )
        .await
}

async fn ig_descriptor(client: &mut PhiloticClient, caller: &str, token: Option<&str>) -> bool {
    matches!(
        client
            .send_request(IpcRequest::GetRunnerTool {
                endpoint_id: "fixture".into(),
                tool_name: "ig.task.read".into(),
                caller_id: caller.into(),
                oauth_token: token.and_then(bearer),
            })
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    )
}

fn ig_invocation(caller: &str, token: Option<&str>) -> IpcRequest {
    IpcRequest::InvokeRunnerTool {
        endpoint_id: "fixture".into(),
        tool_name: "ig.task.read".into(),
        version: 1,
        arguments: serde_json::json!({"task_ref":"task:synthetic","expected_revision":3}),
        caller_id: caller.into(),
        session_id: "session-ig".into(),
        turn_id: "turn-ig".into(),
        oauth_token: token.and_then(bearer),
    }
}

#[tokio::test]
async fn native_runner_enrollment_is_per_role_prefix() {
    let fixture = Fixture::new().await;
    let mut ig = ig_runner(&fixture).await;
    let mut wrong = ig_advertisement();
    wrong.tools[0].name = "life.view.node".into();
    assert!(
        !advertise(&mut ig, wrong).await,
        "ig runner cannot publish life tools"
    );
    assert!(advertise(&mut ig, ig_advertisement()).await);
    let mut life = fixture.runner().await;
    let mut wrong = advertisement();
    wrong.tools[0].name = "ig.task.read".into();
    assert!(
        !advertise(&mut life, wrong).await,
        "life runner cannot publish ig tools"
    );
    let mut stranger = fixture
        .connect("ig-fixture", "graph-runner", vec!["ig.task.read".into()])
        .await;
    assert!(
        !advertise(&mut stranger, ig_advertisement()).await,
        "unenrolled role cannot publish"
    );
    let mut memory = fixture
        .connect(
            "memory-fixture",
            "memory-recall-runner",
            vec!["muninn.recall".into()],
        )
        .await;
    assert!(
        !advertise(&mut memory, ig_advertisement()).await,
        "memory runner cannot publish ig tools"
    );
    let mut recall = ig_advertisement();
    recall.tools[0].name = "muninn.recall".into();
    assert!(
        advertise(&mut memory, recall).await,
        "memory runner publishes muninn tools"
    );
}

#[tokio::test]
async fn oauth_resource_reaches_ig_runner_only_with_an_issuer_vouched_token() {
    let fixture = Fixture::new().await;
    let mut ig = ig_runner(&fixture).await;
    assert!(advertise(&mut ig, ig_advertisement()).await);
    let mut membrane = fixture.membrane().await;

    assert!(ig_descriptor(&mut membrane, "", Some("good")).await);
    assert!(!ig_descriptor(&mut membrane, "", None).await, "no bearer");
    assert!(
        !ig_descriptor(&mut membrane, "fixture-caller", None).await,
        "bearer caller id is not an oauth caller"
    );
    for refused in [
        "memory-audience",
        "wrong-scope",
        "other-client",
        "other-subject",
        "inactive",
        "expired",
        "unknown-to-issuer",
    ] {
        assert!(
            !ig_descriptor(&mut membrane, "", Some(refused)).await,
            "{refused}"
        );
    }
    assert!(
        !ig_descriptor(&mut membrane, "oauth-chosen-by-caller", Some("good")).await,
        "caller cannot choose its own id"
    );
    // A bearer never widens a bearer-grant tool.
    assert!(matches!(
        membrane
            .send_request(IpcRequest::GetRunnerTool {
                endpoint_id: "fixture".into(),
                tool_name: "node-recall".into(),
                caller_id: "fixture-caller".into(),
                oauth_token: bearer("good"),
            })
            .await
            .unwrap(),
        IpcResponse::Standard { ok: false, .. }
    ));

    for denied in [
        ig_invocation("", None),
        ig_invocation("wrong", Some("good")),
        ig_invocation("", Some("expired")),
        ig_invocation("", Some("memory-audience")),
    ] {
        assert!(matches!(
            membrane.send_request(denied).await.unwrap(),
            IpcResponse::Standard { ok: false, .. }
        ));
    }

    assert!(matches!(
        membrane
            .send_request(ig_invocation("", Some("good")))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    ));
    let IpcResponse::InboundTask { task_json, .. } = ig.recv_task().await.unwrap() else {
        panic!("ig runner task")
    };
    let task: serde_json::Value = serde_json::from_str(&task_json).unwrap();
    let expected = ansible_mesh_core::mcp_route::mcp_oauth_caller_id(&good_principal());
    assert_eq!(task["identity"]["agent_id"], format!("mcp:{expected}"));
    assert_eq!(task["tool_name"], "ig.task.read");
    assert_eq!(task["trust"]["scheme"], "oauth_resource");
    assert_eq!(task["trust"]["client_id"], "claude");
    assert_eq!(
        task["trust"]["resource"],
        "https://mcp.example/intelligraph/mcp"
    );
    assert!(
        !task_json.contains("synthetic-owner"),
        "subject never reaches the runner in clear"
    );
    assert!(
        !task_json.contains("good"),
        "bearer never reaches the runner"
    );
    assert_eq!(task["reply_guest_id"], "mcp-membrane-fixture");
}

#[tokio::test]
async fn bearer_runner_payload_is_unchanged_by_oauth_support() {
    let fixture = Fixture::new().await;
    let mut runner = fixture.runner().await;
    assert!(advertise(&mut runner, advertisement()).await);
    let mut membrane = fixture.membrane().await;
    assert!(matches!(
        membrane
            .send_request(invocation(
                "fixture-caller",
                serde_json::json!({"id":"goal"})
            ))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    ));
    let IpcResponse::InboundTask { task_json, .. } = runner.recv_task().await.unwrap() else {
        panic!("runner task")
    };
    let task: serde_json::Value = serde_json::from_str(&task_json).unwrap();
    assert_eq!(task["identity"]["agent_id"], "mcp:fixture-caller");
    assert!(
        task.get("trust").is_none(),
        "bearer payload keeps its old shape"
    );
}

/// Re-provision the fixture endpoint with the IntelliGraph binding naming
/// agents for the `claude` app.
fn give_claude_an_agent_roster(fixture: &Fixture) {
    let key = "__mcp_endpoint__:fixture";
    let mut endpoint: serde_json::Value =
        serde_json::from_str(&fixture.graph.get_config_value(key).unwrap().unwrap()).unwrap();
    endpoint["tools"][1]["auth"]["client_agents"] =
        serde_json::json!({"claude":["valentine","nora"]});
    fixture
        .graph
        .set_config_value(key, &endpoint.to_string())
        .unwrap();
}

fn ig_invocation_as(arguments: serde_json::Value) -> IpcRequest {
    let IpcRequest::InvokeRunnerTool {
        endpoint_id,
        tool_name,
        version,
        caller_id,
        session_id,
        turn_id,
        oauth_token,
        ..
    } = ig_invocation("", Some("good"))
    else {
        unreachable!()
    };
    IpcRequest::InvokeRunnerTool {
        endpoint_id,
        tool_name,
        version,
        arguments,
        caller_id,
        session_id,
        turn_id,
        oauth_token,
    }
}

#[tokio::test]
async fn an_agent_roster_names_the_agent_and_the_hotel_attests_it() {
    let fixture = Fixture::new().await;
    give_claude_an_agent_roster(&fixture);
    let mut ig = ig_runner(&fixture).await;
    assert!(advertise(&mut ig, ig_advertisement()).await);
    let mut membrane = fixture.membrane().await;

    // Discovery shows the app its own roster as a required `agent` argument.
    let IpcResponse::Standard {
        ok: true,
        data: Some(descriptor),
        ..
    } = membrane
        .send_request(IpcRequest::GetRunnerTool {
            endpoint_id: "fixture".into(),
            tool_name: "ig.task.read".into(),
            caller_id: String::new(),
            oauth_token: bearer("good"),
        })
        .await
        .unwrap()
    else {
        panic!("descriptor")
    };
    let schema = &descriptor["input_schema"];
    assert!(
        schema["required"]
            .as_array()
            .unwrap()
            .contains(&"agent".into())
    );
    let hint = schema["properties"]["agent"]["description"]
        .as_str()
        .unwrap();
    assert!(
        hint.contains("valentine") && hint.contains("nora"),
        "{hint}"
    );

    let base = serde_json::json!({"task_ref":"task:synthetic","expected_revision":3});
    let with_agent = |agent: serde_json::Value| {
        let mut arguments = base.clone();
        arguments["agent"] = agent;
        arguments
    };
    for refused in [
        base.clone(),
        with_agent("priti".into()),
        with_agent("Valentine".into()),
        with_agent(7.into()),
    ] {
        assert!(
            matches!(
                membrane
                    .send_request(ig_invocation_as(refused.clone()))
                    .await
                    .unwrap(),
                IpcResponse::Standard { ok: false, .. }
            ),
            "{refused}"
        );
    }

    assert!(matches!(
        membrane
            .send_request(ig_invocation_as(with_agent("nora".into())))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    ));
    let IpcResponse::InboundTask { task_json, .. } = ig.recv_task().await.unwrap() else {
        panic!("ig runner task")
    };
    let task: serde_json::Value = serde_json::from_str(&task_json).unwrap();
    assert_eq!(task["trust"]["agent"], "nora");
    assert_eq!(task["trust"]["client_id"], "claude");
    assert!(
        task["arguments"].get("agent").is_none(),
        "the declared agent is attested in trust, never passed as an argument"
    );
    assert_eq!(task["arguments"], base);
}

#[tokio::test]
async fn a_binding_without_a_roster_refuses_a_declared_agent() {
    let fixture = Fixture::new().await;
    let mut ig = ig_runner(&fixture).await;
    assert!(advertise(&mut ig, ig_advertisement()).await);
    let mut membrane = fixture.membrane().await;
    let arguments =
        serde_json::json!({"task_ref":"task:synthetic","expected_revision":3,"agent":"nora"});
    assert!(matches!(
        membrane
            .send_request(ig_invocation_as(arguments))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: false, .. }
    ));
}

// ── The one write surface ────────────────────────────────────────────────────

fn remember_advertisement() -> RunnerToolAdvertisement {
    RunnerToolAdvertisement {
        protocol_version: 1,
        revision: 1,
        tools: vec![RunnerToolDescriptor {
            name: "muninn.remember".into(),
            version: 1,
            description: "synthetic write".into(),
            read_only: false,
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                "required":["concept","content"],
                "properties":{"concept":{"type":"string","minLength":1,"maxLength":200},
                    "content":{"type":"string","minLength":1,"maxLength":4000}}}),
        }],
    }
}

/// Enroll a remember runner and expose its tool on the fixture endpoint
/// under `auth`.
fn add_remember_tool(fixture: &Fixture, auth: serde_json::Value) {
    fixture
        .graph
        .upsert_guest(&GuestRecord {
            hotel_name: "fixture".into(),
            guest_id: "remember-fixture".into(),
            role: "memory-remember-runner".into(),
            config_json: "{}".into(),
            is_active: true,
            active_pid: None,
            last_active_at: None,
        })
        .unwrap();
    let key = "__mcp_endpoint__:fixture";
    let mut endpoint: serde_json::Value =
        serde_json::from_str(&fixture.graph.get_config_value(key).unwrap().unwrap()).unwrap();
    let target = serde_json::json!({"kind":"runner_tool","runner_id":"remember-fixture",
        "tool_name":"muninn.remember","version":1});
    endpoint["tools"].as_array_mut().unwrap().push(serde_json::json!({
        "name":"muninn.remember_personal","description":"must be replaced",
        "input_schema":{"type":"object"},
        "inbound_transform":{"kind":"field_map","action":"muninn.remember","target":target,"mappings":[]},
        "outbound_transform":{"kind":"pass_through"},"auth":auth}));
    endpoint["preapproval_rules"].as_array_mut().unwrap().push(
        serde_json::json!({"action_pattern":"muninn.remember","target":target,
            "approved_by_turn":"synthetic-fixture","approved_at":unix_ts(),
            "expires_at":unix_ts()+60}),
    );
    fixture
        .graph
        .set_config_value(key, &endpoint.to_string())
        .unwrap();
}

fn remember_invocation(caller: &str, token: Option<&str>) -> IpcRequest {
    IpcRequest::InvokeRunnerTool {
        endpoint_id: "fixture".into(),
        tool_name: "muninn.remember_personal".into(),
        version: 1,
        arguments: serde_json::json!({"concept":"Organ practice","content":"Hymns"}),
        caller_id: caller.into(),
        session_id: "session-w".into(),
        turn_id: "turn-w".into(),
        oauth_token: token.and_then(bearer),
    }
}

#[tokio::test]
async fn only_the_remember_role_publishes_a_write_tool() {
    let fixture = Fixture::new().await;
    add_remember_tool(&fixture, oauth_binding());
    let mut recall = fixture
        .connect(
            "memory-fixture",
            "memory-recall-runner",
            vec!["muninn.remember".into()],
        )
        .await;
    assert!(
        !advertise(&mut recall, remember_advertisement()).await,
        "the recall role stays read-only"
    );
    let mut remember = fixture
        .connect(
            "remember-fixture",
            "memory-remember-runner",
            vec!["muninn.remember".into(), "muninn.recall".into()],
        )
        .await;
    let mut outside = remember_advertisement();
    outside.tools[0].name = "muninn.recall".into();
    assert!(
        !advertise(&mut remember, outside).await,
        "the remember role publishes only muninn.remember*"
    );
    assert!(advertise(&mut remember, remember_advertisement()).await);
}

#[tokio::test]
async fn a_write_tool_is_reached_only_through_an_oauth_binding() {
    let fixture = Fixture::new().await;
    add_remember_tool(&fixture, oauth_binding());
    let mut remember = fixture
        .connect(
            "remember-fixture",
            "memory-remember-runner",
            vec!["muninn.remember".into()],
        )
        .await;
    assert!(advertise(&mut remember, remember_advertisement()).await);
    let mut membrane = fixture.membrane().await;
    for denied in [
        remember_invocation("", None),
        remember_invocation("", Some("wrong-scope")),
        remember_invocation("", Some("other-subject")),
    ] {
        assert!(matches!(
            membrane.send_request(denied).await.unwrap(),
            IpcResponse::Standard { ok: false, .. }
        ));
    }
    assert!(matches!(
        membrane
            .send_request(remember_invocation("", Some("good")))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    ));
    let IpcResponse::InboundTask { task_json, .. } = remember.recv_task().await.unwrap() else {
        panic!("remember runner task")
    };
    let task: serde_json::Value = serde_json::from_str(&task_json).unwrap();
    assert_eq!(task["tool_name"], "muninn.remember");
    assert_eq!(task["trust"]["scheme"], "oauth_resource");
}

#[tokio::test]
async fn a_write_tool_behind_a_bearer_grant_is_never_served() {
    let fixture = Fixture::new().await;
    let now = unix_ts();
    add_remember_tool(
        &fixture,
        serde_json::json!({"scheme":"bearer_token","grants":[{"token_id":"fixture-caller",
            "vault_ref":"synthetic","scopes":["muninn.remember_personal"],"expires_at":now+60}]}),
    );
    let mut remember = fixture
        .connect(
            "remember-fixture",
            "memory-remember-runner",
            vec!["muninn.remember".into()],
        )
        .await;
    assert!(advertise(&mut remember, remember_advertisement()).await);
    let mut membrane = fixture.membrane().await;
    assert!(!visible(&mut membrane, "fixture", "muninn.remember_personal").await);
    assert!(matches!(
        membrane
            .send_request(remember_invocation("fixture-caller", None))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: false, .. }
    ));
}

#[tokio::test]
async fn agent_stays_reserved_when_the_runner_contract_names_it() {
    // A binding with no roster takes no agent, even where the runner's own
    // contract defines one: the hotel never forwards it.
    let fixture = Fixture::new().await;
    let mut ig = ig_runner(&fixture).await;
    let mut ad = ig_advertisement();
    let schema = &mut ad.tools[0].input_schema;
    schema["properties"]["agent"] =
        serde_json::json!({"type":"string","minLength":1,"maxLength":48});
    assert!(advertise(&mut ig, ad).await);
    let mut membrane = fixture.membrane().await;
    let arguments =
        serde_json::json!({"task_ref":"task:synthetic","expected_revision":3,"agent":"nora"});
    assert!(matches!(
        membrane
            .send_request(ig_invocation_as(arguments))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: false, .. }
    ));
}

#[tokio::test]
async fn a_write_role_claiming_read_only_is_still_oauth_only() {
    // The role, not the runner's own read_only claim, decides: a remember
    // runner that calls its tool read-only still never reaches a bearer.
    let fixture = Fixture::new().await;
    let now = unix_ts();
    add_remember_tool(
        &fixture,
        serde_json::json!({"scheme":"bearer_token","grants":[{"token_id":"fixture-caller",
            "vault_ref":"synthetic","scopes":["muninn.remember_personal"],"expires_at":now+60}]}),
    );
    let mut remember = fixture
        .connect(
            "remember-fixture",
            "memory-remember-runner",
            vec!["muninn.remember".into()],
        )
        .await;
    let mut claims_read_only = remember_advertisement();
    claims_read_only.tools[0].read_only = true;
    assert!(advertise(&mut remember, claims_read_only).await);
    let mut membrane = fixture.membrane().await;
    assert!(!visible(&mut membrane, "fixture", "muninn.remember_personal").await);
    assert!(matches!(
        membrane
            .send_request(remember_invocation("fixture-caller", None))
            .await
            .unwrap(),
        IpcResponse::Standard { ok: false, .. }
    ));
}

/// The native runner roles, with the guest that serves each one here.
const RUNNERS: [(&str, &str, &str); 3] = [
    ("intel-graph-runner", "ig-fixture", "ig.task.read"),
    ("memory-recall-runner", "memory-fixture", "muninn.recall"),
    (
        "memory-remember-runner",
        "remember-fixture",
        "muninn.remember",
    ),
];

/// A task as another sender would write it, with its own caller context.
fn task_with_caller_context(tool: &str, guest: &str) -> serde_json::Value {
    serde_json::json!({
        "action": "execute_tool",
        "tool_name": tool,
        "arguments": {"query": "synthetic", "trust": "an ordinary argument"},
        "delivery_target_guest_id": guest,
        "session_id": "session-1",
        "turn_id": "turn-1",
        "trust": {"scheme": "oauth_resource", "client_id": "claude", "expires_at": u64::MAX},
    })
}

async fn received(runner: &mut PhiloticClient) -> serde_json::Value {
    let response = tokio::time::timeout(std::time::Duration::from_secs(5), runner.recv_task())
        .await
        .expect("task arrives")
        .unwrap();
    let IpcResponse::InboundTask { task_json, .. } = response else {
        panic!("runner task, got {response:?}")
    };
    serde_json::from_str(&task_json).unwrap()
}

fn assert_no_caller_context(task: &serde_json::Value, tool: &str, route: &str) {
    assert_eq!(task["tool_name"], tool, "{route}");
    assert!(task.get("trust").is_none(), "{route} {tool}: {task}");
    assert_eq!(
        task["arguments"]["trust"], "an ordinary argument",
        "{route} {tool}: tool arguments are untouched"
    );
}

fn mesh_event(role: &str, task: &serde_json::Value) -> EventEnvelope {
    EventEnvelope {
        event_id: Uuid::new_v4(),
        seq: 1,
        source_node_id: "peer-node".into(),
        target_node_id: Some("fixture-node".into()),
        source_agent_id: "unknown".into(),
        target_agent_id: Some(role.into()),
        kind: EventKind::TaskInvoke,
        corr_id: "fixture".into(),
        attempt: 0,
        created_at: 0,
        expires_at: None,
        payload: EventPayload::Inline {
            data: task.to_string(),
        },
        trace: vec![],
    }
}

async fn deliver_from_peer(fixture: &Fixture, role: &str, task: &serde_json::Value) {
    IpcServer::deliver_event_envelope_or_park(
        &fixture.inboxes,
        &mesh_event(role, task),
        None,
        &fixture.graph,
        "fixture-node",
        &fixture.parked,
        None,
        &new_delivery_claim_registry(),
    )
    .await;
}

#[tokio::test]
async fn local_tasks_reach_runners_without_a_caller_context() {
    let fixture = Fixture::new().await;
    let mut sender = fixture.connect("agent-fixture", "agent", vec![]).await;
    for (role, guest, tool) in RUNNERS {
        let mut runner = fixture.connect(guest, role, vec![tool.into()]).await;
        let task = task_with_caller_context(tool, guest);
        for (route, request) in [
            (
                "emit",
                IpcRequest::EmitTask {
                    target_node: "fixture-node".into(),
                    target_role: role.into(),
                    target_guest_id: Some(guest.into()),
                    task_json: task.to_string(),
                },
            ),
            (
                "publish",
                IpcRequest::PublishMessage {
                    target_role: role.into(),
                    payload: task.clone(),
                },
            ),
            (
                "create",
                IpcRequest::CreateTask {
                    target_role: role.into(),
                    payload: task.clone(),
                },
            ),
        ] {
            assert!(matches!(
                sender.send_request(request).await.unwrap(),
                IpcResponse::Standard { ok: true, .. }
            ));
            assert_no_caller_context(&received(&mut runner).await, tool, route);
        }
    }
}

#[tokio::test]
async fn peer_tasks_reach_runners_without_a_caller_context() {
    let fixture = Fixture::new().await;
    for (role, guest, tool) in RUNNERS {
        let mut runner = fixture.connect(guest, role, vec![tool.into()]).await;
        deliver_from_peer(&fixture, role, &task_with_caller_context(tool, guest)).await;
        assert_no_caller_context(&received(&mut runner).await, tool, "peer");
    }
}

#[tokio::test]
async fn parked_tasks_reach_runners_without_a_caller_context() {
    let fixture = Fixture::new().await;
    for (role, guest, tool) in RUNNERS {
        // The runner is not connected yet, so the task waits for it.
        deliver_from_peer(&fixture, role, &task_with_caller_context(tool, guest)).await;
        assert_eq!(fixture.parked.lock().await[guest].len(), 1, "{role}");
        let mut runner = fixture.connect(guest, role, vec![tool.into()]).await;
        assert_no_caller_context(&received(&mut runner).await, tool, "parked");
    }
}

#[tokio::test]
async fn an_admitted_call_keeps_its_caller_context_beside_other_tasks() {
    let fixture = Fixture::new().await;
    add_remember_tool(&fixture, oauth_binding());
    let mut ig = ig_runner(&fixture).await;
    assert!(advertise(&mut ig, ig_advertisement()).await);
    let mut remember = fixture
        .connect(
            "remember-fixture",
            "memory-remember-runner",
            vec!["muninn.remember".into()],
        )
        .await;
    assert!(advertise(&mut remember, remember_advertisement()).await);
    let mut membrane = fixture.membrane().await;
    for (runner, role, guest, tool, admitted) in [
        (
            &mut ig,
            "intel-graph-runner",
            "ig-fixture",
            "ig.task.read",
            ig_invocation("", Some("good")),
        ),
        (
            &mut remember,
            "memory-remember-runner",
            "remember-fixture",
            "muninn.remember",
            remember_invocation("", Some("good")),
        ),
    ] {
        deliver_from_peer(&fixture, role, &task_with_caller_context(tool, guest)).await;
        assert_no_caller_context(&received(runner).await, tool, "peer");
        assert!(matches!(
            membrane.send_request(admitted).await.unwrap(),
            IpcResponse::Standard { ok: true, .. }
        ));
        let task = received(runner).await;
        assert_eq!(task["tool_name"], tool);
        assert_eq!(task["trust"]["scheme"], "oauth_resource");
        assert_eq!(task["trust"]["client_id"], "claude");
    }
}

/// The task in the next ledger envelope.
async fn ledger_entry(fixture: &Fixture) -> serde_json::Value {
    let command = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        fixture.ledger.lock().await.recv(),
    )
    .await
    .expect("ledger entry")
    .unwrap();
    let crate::LedgerCommand::AppendLocal(envelope) = command else {
        panic!("a local ledger entry")
    };
    let EventPayload::Inline { data } = envelope.payload else {
        panic!("an inline payload")
    };
    serde_json::from_str(&data).unwrap()
}

async fn assert_no_ledger_entry(fixture: &Fixture) {
    // The ledger channel is filled before the hotel answers a request, through
    // one forwarding task in the fixture.
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let entry = fixture.ledger.lock().await.try_recv();
    assert!(entry.is_err(), "unexpected ledger entry");
}

fn session_payloads(fixture: &Fixture, session: &str) -> Vec<serde_json::Value> {
    fixture
        .graph
        .list_session_events(session, 100)
        .unwrap()
        .into_iter()
        .map(|event| event.payload_json)
        .collect()
}

#[tokio::test]
async fn ledger_and_session_records_match_the_delivered_task() {
    let fixture = Fixture::new().await;
    let mut sender = fixture.connect("agent-fixture", "agent", vec![]).await;
    for (role, guest, tool) in RUNNERS {
        let mut runner = fixture.connect(guest, role, vec![tool.into()]).await;
        for route in ["emit", "publish", "create"] {
            let session = format!("session-{route}-{guest}");
            let mut task = task_with_caller_context(tool, guest);
            task["session_id"] = session.clone().into();
            if route != "emit" {
                // A guest cannot fill in the CronTicker's fields either.
                task["cron_job_id"] = "cron-1".into();
            }
            let request = match route {
                "emit" => IpcRequest::EmitTask {
                    target_node: "fixture-node".into(),
                    target_role: role.into(),
                    target_guest_id: Some(guest.into()),
                    task_json: task.to_string(),
                },
                "publish" => IpcRequest::PublishMessage {
                    target_role: role.into(),
                    payload: task,
                },
                _ => IpcRequest::CreateTask {
                    target_role: role.into(),
                    payload: task,
                },
            };
            assert!(matches!(
                sender.send_request(request).await.unwrap(),
                IpcResponse::Standard { ok: true, .. }
            ));
            let delivered = received(&mut runner).await;
            assert_no_caller_context(&delivered, tool, route);
            assert!(delivered.get("cron_job_id").is_none(), "{route} {tool}");
            assert_eq!(ledger_entry(&fixture).await, delivered, "{route} {tool}");
            assert_eq!(
                session_payloads(&fixture, &session),
                [delivered],
                "{route} {tool}"
            );
        }
    }
}

#[tokio::test]
async fn a_task_for_a_peer_is_recorded_without_a_caller_context() {
    let fixture = Fixture::new().await;
    // A known peer that is not listening: only the ledger entry matters here.
    fixture
        .peer_sockets
        .write()
        .await
        .insert("peer-node".into(), "/nonexistent/peer.sock".into());
    let mut sender = fixture.connect("agent-fixture", "agent", vec![]).await;
    for (role, guest, tool) in RUNNERS {
        let response = sender
            .send_request(IpcRequest::EmitTask {
                target_node: "peer-node".into(),
                target_role: role.into(),
                target_guest_id: Some(guest.into()),
                task_json: task_with_caller_context(tool, guest).to_string(),
            })
            .await
            .unwrap();
        assert!(
            matches!(response, IpcResponse::Standard { ok: true, .. }),
            "{response:?}"
        );
        assert_no_caller_context(&ledger_entry(&fixture).await, tool, "to a peer");
    }
}

/// Expose the recall runner's tool on the fixture endpoint under `auth`.
fn add_recall_tool(fixture: &Fixture, auth: serde_json::Value) {
    let target = serde_json::json!({"kind":"runner_tool","runner_id":"memory-fixture",
        "tool_name":"muninn.recall","version":1});
    edit_endpoint(fixture, |endpoint| {
        endpoint["tools"].as_array_mut().unwrap().push(serde_json::json!({
            "name":"muninn.recall_personal","description":"must be replaced",
            "input_schema":{"type":"object"},
            "inbound_transform":{"kind":"field_map","action":"muninn.recall","target":target,"mappings":[]},
            "outbound_transform":{"kind":"pass_through"},"auth":auth}));
        endpoint["preapproval_rules"].as_array_mut().unwrap().push(
            serde_json::json!({"action_pattern":"muninn.recall","target":target,
                "approved_by_turn":"synthetic-fixture","approved_at":unix_ts(),
                "expires_at":unix_ts()+60}),
        );
    });
}

fn edit_endpoint(fixture: &Fixture, edit: impl FnOnce(&mut serde_json::Value)) {
    let key = "__mcp_endpoint__:fixture";
    let mut endpoint: serde_json::Value =
        serde_json::from_str(&fixture.graph.get_config_value(key).unwrap().unwrap()).unwrap();
    edit(&mut endpoint);
    fixture
        .graph
        .set_config_value(key, &endpoint.to_string())
        .unwrap();
}

fn recall_advertisement() -> RunnerToolAdvertisement {
    RunnerToolAdvertisement {
        protocol_version: 1,
        revision: 1,
        tools: vec![RunnerToolDescriptor {
            name: "muninn.recall".into(),
            version: 1,
            description: "synthetic recall".into(),
            read_only: true,
            input_schema: serde_json::json!({"type":"object","additionalProperties":false,
                "required":["query"],
                "properties":{"query":{"type":"string","minLength":1,"maxLength":200}}}),
        }],
    }
}

/// One admitted call per native runner: exposed tool, arguments, advertisement.
fn admitted_calls() -> [(&'static str, serde_json::Value, RunnerToolAdvertisement); 3] {
    [
        (
            "ig.task.read",
            serde_json::json!({"task_ref":"task:synthetic","expected_revision":3}),
            ig_advertisement(),
        ),
        (
            "muninn.recall_personal",
            serde_json::json!({"query":"synthetic"}),
            recall_advertisement(),
        ),
        (
            "muninn.remember_personal",
            serde_json::json!({"concept":"Organ practice","content":"Hymns"}),
            remember_advertisement(),
        ),
    ]
}

async fn invoke(
    membrane: &mut PhiloticClient,
    exposed: &str,
    arguments: &serde_json::Value,
    session: &str,
    token: &str,
) -> bool {
    matches!(
        membrane
            .send_request(IpcRequest::InvokeRunnerTool {
                endpoint_id: "fixture".into(),
                tool_name: exposed.into(),
                version: 1,
                arguments: arguments.clone(),
                caller_id: String::new(),
                session_id: session.into(),
                turn_id: "turn-1".into(),
                oauth_token: bearer(token),
            })
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    )
}

async fn assert_nothing_received(runner: &mut PhiloticClient, why: &str) {
    let task =
        tokio::time::timeout(std::time::Duration::from_millis(100), runner.recv_task()).await;
    assert!(task.is_err(), "{why}: {task:?}");
}

/// The caller context the hotel builds for the fixture's good token.
fn assert_admitted(task: &serde_json::Value, tool: &str) {
    assert_eq!(task["tool_name"], tool);
    let trust = &task["trust"];
    assert_eq!(trust["scheme"], "oauth_resource", "{tool}");
    assert_eq!(trust["issuer"], "https://issuer.example", "{tool}");
    assert_eq!(trust["client_id"], "claude", "{tool}");
    assert_eq!(trust["grant_version"], "0:1", "{tool}");
    let expiry = trust["expires_at"].as_u64().unwrap();
    assert!(
        expiry > unix_ts() && expiry <= unix_ts() + 300,
        "{tool}: the issuer's expiry, not a sender's"
    );
}

#[tokio::test]
async fn an_admitted_call_is_delivered_whole_and_leaves_no_record_of_the_caller() {
    let fixture = Fixture::new().await;
    add_recall_tool(&fixture, oauth_binding());
    add_remember_tool(&fixture, oauth_binding());
    let mut membrane = fixture.membrane().await;
    for ((role, guest, tool), (exposed, arguments, advertisement)) in
        RUNNERS.into_iter().zip(admitted_calls())
    {
        let mut runner = fixture.connect(guest, role, vec![tool.into()]).await;
        assert!(advertise(&mut runner, advertisement).await, "{tool}");
        assert!(invoke(&mut membrane, exposed, &arguments, "session-a", "good").await);
        let task = received(&mut runner).await;
        assert_admitted(&task, tool);
        assert_eq!(task["arguments"], arguments, "{tool}");
        assert_no_ledger_entry(&fixture).await;
        assert!(session_payloads(&fixture, "session-a").is_empty(), "{tool}");
    }
}

#[tokio::test]
async fn re_admission_follows_the_runner_and_the_current_binding() {
    let fixture = Fixture::new().await;
    add_recall_tool(&fixture, oauth_binding());
    add_remember_tool(&fixture, oauth_binding());
    let mut membrane = fixture.membrane().await;
    for ((role, guest, tool), (exposed, arguments, advertisement)) in
        RUNNERS.into_iter().zip(admitted_calls())
    {
        let mut first = fixture.connect(guest, role, vec![tool.into()]).await;
        assert!(advertise(&mut first, advertisement.clone()).await, "{tool}");
        assert!(invoke(&mut membrane, exposed, &arguments, "s", "good").await);
        assert_admitted(&received(&mut first).await, tool);
        drop(first);

        // While the runner is away, a call is refused and never kept for later.
        for _ in 0..100 {
            if !fixture
                .inboxes
                .lock()
                .await
                .get(role)
                .is_some_and(|entries| entries.iter().any(|entry| !entry.tx.is_closed()))
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert!(!invoke(&mut membrane, exposed, &arguments, "s", "good").await);
        deliver_from_peer(&fixture, role, &task_with_caller_context(tool, guest)).await;

        // The restarted runner gets the waiting task without a caller, and no
        // admitted call until it has published its tool again.
        let mut again = fixture.connect(guest, role, vec![tool.into()]).await;
        assert_no_caller_context(&received(&mut again).await, tool, "parked");
        assert!(!invoke(&mut membrane, exposed, &arguments, "s", "good").await);
        assert_nothing_received(&mut again, "before it published its tool").await;
        assert!(advertise(&mut again, advertisement).await, "{tool}");
        assert!(invoke(&mut membrane, exposed, &arguments, "s", "good").await);
        assert_admitted(&received(&mut again).await, tool);

        // A client taken off the binding is refused at once, with the same
        // token, and admitted again when it is back.
        let allow = |clients: serde_json::Value| {
            edit_endpoint(&fixture, |endpoint| {
                for spec in endpoint["tools"].as_array_mut().unwrap() {
                    if spec["name"] == exposed {
                        spec["auth"]["allowed_clients"] = clients;
                        break;
                    }
                }
            })
        };
        allow(serde_json::json!(["another-client"]));
        assert!(!invoke(&mut membrane, exposed, &arguments, "s", "good").await);
        assert_nothing_received(&mut again, "after the client was removed").await;
        allow(serde_json::json!(["claude"]));
        for refused in ["inactive", "expired", "other-subject", "memory-audience"] {
            assert!(
                !invoke(&mut membrane, exposed, &arguments, "s", refused).await,
                "{tool} {refused}"
            );
        }
        assert_nothing_received(&mut again, "with a token that does not pass").await;
        assert!(invoke(&mut membrane, exposed, &arguments, "s", "good").await);
        assert_admitted(&received(&mut again).await, tool);
    }
}
