//! Opt-in checks against a real, disposable Memgraph and a real Hotel.
//! Everything in them is synthetic. They refuse a graph that is not empty.
//!
//! ```text
//! PHILOTIC_TEST_MEMGRAPH_URI=127.0.0.1:17688 PHILOTIC_TEST_MEMGRAPH_USER=.. \
//! PHILOTIC_TEST_MEMGRAPH_PASSWORD=.. PHILOTIC_TEST_BIN_DIR=$PWD/target/debug \
//!   cargo test -p memgraph-runner --test live -- --ignored --test-threads=1
//! ```
use ansible_mesh_core::storage::ComponentManifest;
use datasource::task_dao::{StoreBinding, TaskOutcome};
use memgraph_runner::{MemgraphStore, TaskStore};
use neo4rs::{ConfigBuilder, Graph, query};
use philotic_client::{GuestIdentity, IpcRequest, IpcResponse, PhiloticClient};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const GRAPH: &str = "synthetic:TEST";
const NAMESPACE: &str = "synthetic:v0";
const RESOURCE: &str = "https://mcp.example/intelgraph/mcp";
const SUBJECT: &str = "0123456789abcdef0123456789abcdef";
const NODE: &str = "fixture-beacon-aiua-01";

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} is required"))
}

fn login() -> (String, String, String) {
    (
        env("PHILOTIC_TEST_MEMGRAPH_URI"),
        env("PHILOTIC_TEST_MEMGRAPH_USER"),
        env("PHILOTIC_TEST_MEMGRAPH_PASSWORD"),
    )
}

fn binding() -> StoreBinding {
    StoreBinding {
        store: "beacon".into(),
        graph_id: GRAPH.into(),
        namespace: NAMESPACE.into(),
    }
}

/// An empty graph, seeded. Removes exactly what it added when `clear`ed.
struct Seeded(Graph);

impl Seeded {
    async fn new() -> Self {
        let (uri, user, password) = login();
        let config = ConfigBuilder::default()
            .uri(uri)
            .user(user)
            .password(password)
            .build()
            .unwrap();
        let graph = Graph::connect(config).unwrap();
        assert_eq!(count(&graph).await, 0, "refuse a graph that is not empty");
        for (graph_id, namespace, id, kind, revision, status) in [
            (GRAPH, NAMESPACE, "task:alpha", "task", "3", "'open'"),
            (
                GRAPH,
                NAMESPACE,
                "proposal:alpha",
                "proposal",
                "1",
                "'open'",
            ),
            (GRAPH, NAMESPACE, "task:twice", "task", "1", "'open'"),
            (GRAPH, NAMESPACE, "task:twice", "task", "2", "'done'"),
            (GRAPH, NAMESPACE, "task:norev", "task", "null", "'open'"),
            (GRAPH, NAMESPACE, "task:textrev", "task", "'3'", "'open'"),
            (GRAPH, NAMESPACE, "task:zero", "task", "0", "'open'"),
            (GRAPH, NAMESPACE, "task:nostatus", "task", "1", "null"),
            (
                GRAPH,
                "synthetic:other",
                "task:elsewhere",
                "task",
                "1",
                "'open'",
            ),
            (
                "synthetic:OTHER",
                NAMESPACE,
                "task:elsewhere",
                "task",
                "1",
                "'open'",
            ),
        ] {
            graph
                .run(
                    query(&format!(
                        "CREATE (:IgNode {{graph_id: $g, namespace: $n, id: $id, kind: $k, \
                         revision: {revision}, status: {status}, title: 'secret title'}})"
                    ))
                    .param("g", graph_id)
                    .param("n", namespace)
                    .param("id", id)
                    .param("k", kind),
                )
                .await
                .unwrap();
        }
        Self(graph)
    }

    async fn clear(self) {
        self.0
            .run(query(
                "MATCH (n:IgNode) WHERE n.graph_id STARTS WITH 'synthetic:' DELETE n",
            ))
            .await
            .unwrap();
        assert_eq!(count(&self.0).await, 0);
    }
}

async fn count(graph: &Graph) -> i64 {
    let mut rows = graph
        .execute(query("MATCH (n) RETURN count(n) AS count"))
        .await
        .unwrap();
    rows.next().await.unwrap().unwrap().get("count").unwrap()
}

#[tokio::test]
#[ignore = "needs a disposable, empty Memgraph with a login"]
async fn reads_one_task_from_a_real_memgraph() {
    let seeded = Seeded::new().await;
    let before = count(&seeded.0).await;
    let (uri, user, password) = login();
    let store = MemgraphStore::new(&uri, &user, &password).unwrap();
    let read = async |id: &str| store.task(&binding(), id).await;

    assert_eq!(
        read("task:alpha").await.unwrap(),
        TaskOutcome::Found {
            revision: 3,
            status: "open".into()
        }
    );
    for missing in [
        "task:none",
        "proposal:alpha",
        "task:elsewhere",
        "",
        "x'}) MATCH (n) DELETE n //",
    ] {
        assert_eq!(
            read(missing).await.unwrap(),
            TaskOutcome::Missing,
            "{missing}"
        );
    }
    for refused in [
        "task:twice",
        "task:norev",
        "task:textrev",
        "task:zero",
        "task:nostatus",
    ] {
        assert!(read(refused).await.is_err(), "{refused}");
    }
    assert_eq!(count(&seeded.0).await, before);

    let wrong = MemgraphStore::new(&uri, &user, "not-the-password").unwrap();
    assert!(wrong.task(&binding(), "task:alpha").await.is_err());
    seeded.clear().await;
}

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn(bin: &Path, dir: &Path, args: &[&str], vars: &[(&str, String)]) -> Process {
    let log = dir.join(format!("{}.log", bin.file_name().unwrap().display()));
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .unwrap();
    Process(
        Command::new(bin)
            .env_clear()
            .envs(vars.iter().map(|(k, v)| (k, v)))
            .args(args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap(),
    )
}

fn private(path: &Path, text: &str) -> String {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
    path.display().to_string()
}

async fn connect(socket: &Path, guest: &str, role: &str) -> PhiloticClient {
    for _ in 0..600 {
        let identity = GuestIdentity {
            guest_id: guest.into(),
            role: role.into(),
            supported_tools: vec![],
        };
        if let Ok(client) = PhiloticClient::connect_at(socket.to_str().unwrap(), identity).await {
            return client;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the Hotel did not come up");
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// Hotel -> ig-runner -> Hotel -> memgraph-runner -> Memgraph and back, as
/// separate processes. The test plays the Hotel's own dispatch: it sends the
/// trust context that an admitted OAuth call would carry. It does not cover
/// sign-in, the Membrane or the mesh.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs a disposable, empty Memgraph with a login, and built binaries"]
async fn answers_through_a_real_hotel() {
    let seeded = Seeded::new().await;
    let bins = PathBuf::from(env("PHILOTIC_TEST_BIN_DIR"));
    let (uri, user, password) = login();
    let dir = tempfile::Builder::new()
        .prefix("ig-tandem-")
        .tempdir_in("/tmp")
        .unwrap();
    let at = |name: &str| dir.path().join(name);
    let socket = at("hotel.sock");

    let key = private(&at("key"), &"5a".repeat(32));
    let password = private(&at("password"), &password);
    let store = json!(binding());
    let dao_binding = private(&at("dao.json"), &store.to_string());
    let binding = private(
        &at("controller.json"),
        &json!({"resource": RESOURCE, "store": store}).to_string(),
    );
    let grant = |tasks: Value, revision: u64| {
        json!({"grants": [{"subject_ref": SUBJECT, "client_id": "claude", "store": store,
            "task_refs": tasks, "revision": revision, "expires_at": now() + 600}]})
        .to_string()
    };
    let grants = private(
        &at("grants.json"),
        &grant(json!(["task:alpha", "task:none", "task:twice"]), 7),
    );

    let hotel_vars = [
        ("CI", "true".to_owned()),
        ("PHILOTIC_SMOKE_MODE", "1".to_owned()),
        ("PHILOTIC_HOTEL_SOCKET", socket.display().to_string()),
        ("PHILOTIC_LOG_DIR", at("logs").display().to_string()),
    ];
    let _hotel = spawn(
        &bins.join("aiua"),
        dir.path(),
        &["--hotel", "fixture-beacon"],
        &hotel_vars,
    );
    let mut probe = connect(&socket, "fixture-owner", "probe").await;
    for role in ["intel-graph-runner", "memgraph-runner"] {
        let registered = probe
            .send_request(IpcRequest::RegisterComponent {
                manifest: ComponentManifest {
                    guest_id: role.into(),
                    role: role.into(),
                    hotel: "fixture-beacon".into(),
                    command: "/bin/false".into(),
                    args: vec![],
                    env: HashMap::new(),
                    component_config: json!({}),
                    auto_start: true,
                },
            })
            .await
            .unwrap();
        assert!(
            matches!(registered, IpcResponse::ComponentRegistered { .. }),
            "{registered:?}"
        );
    }
    let shared = [
        ("PHILOTIC_HOTEL_SOCKET", socket.display().to_string()),
        ("PHILOTIC_NODE_ID", NODE.to_owned()),
        ("PHILOTIC_IG_DAO_KEY_FILE", key),
        ("RUST_LOG", "info".to_owned()),
    ];
    let dao_vars = [
        shared.to_vec(),
        vec![
            ("PHILOTIC_MEMGRAPH_RUNNER_BINDING", dao_binding),
            ("PHILOTIC_MEMGRAPH_URI", uri),
            ("PHILOTIC_MEMGRAPH_USER", user),
            ("PHILOTIC_MEMGRAPH_PASSWORD_FILE", password),
        ],
    ]
    .concat();
    let start_dao = || spawn(&bins.join("memgraph-runner"), dir.path(), &[], &dao_vars);
    let dao = start_dao();
    let _ig = spawn(
        &bins.join("ig-runner"),
        dir.path(),
        &[],
        &[
            shared.to_vec(),
            vec![
                ("PHILOTIC_IG_STORE_BINDING", binding),
                ("PHILOTIC_IG_TASK_READ_GRANTS", grants.clone()),
            ],
        ]
        .concat(),
    );
    let listening = async |name: &str| {
        for _ in 0..400 {
            let log = std::fs::read_to_string(at(&format!("{name}.log"))).unwrap_or_default();
            if log.contains("listening for datasource tasks") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("{name} did not start");
    };
    listening("memgraph-runner").await;
    listening("ig-runner").await;

    let mut caller = connect(&socket, "mcp-membrane-fixture", "mcp-membrane").await;
    let mut ask = async |task: &str, resource: &str| -> Value {
        let sent = caller
            .send_request(IpcRequest::EmitTask {
                target_node: NODE.into(),
                target_role: "intel-graph-runner".into(),
                target_guest_id: Some("intel-graph-runner".into()),
                task_json: json!({"action": "execute_tool", "tool_name": "ig.task.read",
                    "arguments": {"task_ref": task}, "turn_id": "fixture-turn",
                    "reply_to": NODE, "reply_role": "mcp-membrane",
                    "reply_guest_id": "mcp-membrane-fixture",
                    "trust": {"scheme": "oauth_resource", "resource": resource,
                        "scope": "ig:task.read", "client_id": "claude",
                        "subject_ref": SUBJECT, "expires_at": now() + 60}})
                .to_string(),
            })
            .await
            .unwrap();
        assert!(matches!(sent, IpcResponse::Standard { ok: true, .. }));
        tokio::time::timeout(Duration::from_secs(40), async {
            loop {
                if let IpcResponse::InboundTask { task_json, .. } =
                    caller.recv_task().await.unwrap()
                {
                    let reply: Value = serde_json::from_str(&task_json).unwrap();
                    if reply["action"] == "datasource_response" {
                        break reply;
                    }
                }
            }
        })
        .await
        .expect("ig-runner answered")
    };
    let denied = json!({"error": "not_readable"});

    let reply = ask("task:alpha", RESOURCE).await;
    assert_eq!(
        reply["result"]["data"],
        json!({"id": "task:alpha", "revision": 3, "status": "open", "provenance": {
            "store": "beacon", "graph_id": GRAPH, "namespace": NAMESPACE,
            "authority_revision": 7}}),
        "{reply}"
    );
    assert_eq!(ask("task:none", RESOURCE).await["result"]["data"], denied);
    assert_eq!(ask("task:norev", RESOURCE).await["result"]["data"], denied);
    assert_eq!(
        ask("task:alpha", "https://mcp.example/intelligraph/mcp").await["result"]["data"],
        denied
    );
    // Two records under one id: an error, and nothing from either of them.
    let reply = ask("task:twice", RESOURCE).await;
    assert!(reply["error"].is_object() && reply.get("result").is_none());
    assert!(!reply.to_string().contains("done"));

    std::fs::write(&grants, grant(json!([]), 8)).unwrap();
    assert_eq!(ask("task:alpha", RESOURCE).await["result"]["data"], denied);
    std::fs::write(&grants, grant(json!(["task:alpha"]), 9)).unwrap();
    let reply = ask("task:alpha", RESOURCE).await;
    assert_eq!(
        reply["result"]["data"]["provenance"]["authority_revision"],
        9
    );

    // With the store runner gone there is an error, and no other answer.
    drop(dao);
    let reply = ask("task:alpha", RESOURCE).await;
    assert!(
        reply["error"].is_object() && reply.get("result").is_none(),
        "{reply}"
    );

    let logs = ["ig-runner.log", "memgraph-runner.log"]
        .map(|name| std::fs::read_to_string(at(name)).unwrap())
        .concat();
    assert!(logs.contains("authority_revision"));
    for hidden in ["task:alpha", "task:none", "task:norev", "secret title"] {
        assert!(!logs.contains(hidden), "{hidden} is in the logs");
    }
    seeded.clear().await;
}
