//! Opt-in checks against a real Memgraph and a real Hotel. Everything in them
//! is synthetic.
//!
//! The Memgraph is this test's own: it starts a fresh container on a random
//! loopback port with a random login, and removes it at the end. There is no
//! setting that points these tests at a graph that already exists, because
//! they write, break and clear records.
//!
//! ```text
//! cargo build -p aiua -p ig-runner -p memgraph-runner --bins
//! PHILOTIC_TEST_BIN_DIR=$PWD/target/debug \
//!   cargo test -p memgraph-runner --test live -- --ignored
//! ```
use ansible_mesh_core::storage::ComponentManifest;
use datasource::task_dao::synthetic::{CONTROLLER, HOTEL as NODE, public_key};
use datasource::task_dao::{DAO_ROLE, StoreBinding, TaskOutcome};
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
const ISSUER: &str = "https://issuer.example";
/// Memgraph 3.14.0, Community edition.
const IMAGE: &str =
    "memgraph/memgraph@sha256:a732421217951066e42f5749111bc3d0c7b51b12c756be04850d4dafa84cc05e";
const KEY: &str = "CONSTRAINT ON (n:IgNode) ASSERT n.graph_id, n.namespace, n.id IS UNIQUE";

fn env(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("{key} is required"))
}

fn docker(args: &[&str]) -> String {
    let out = Command::new("docker").args(args).output().expect("docker");
    assert!(
        out.status.success(),
        "docker {}: {}",
        args[0],
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// A Memgraph that exists only for one test.
struct Memgraph {
    container: String,
    uri: String,
    password: String,
    graph: Graph,
}

const USER: &str = "ig_test";

impl Memgraph {
    async fn start() -> Self {
        let password = uuid::Uuid::new_v4().simple().to_string();
        let container = docker(&[
            "run",
            "--detach",
            "--rm",
            "--publish",
            "127.0.0.1::7687",
            "--env",
            &format!("MEMGRAPH_USER={USER}"),
            "--env",
            &format!("MEMGRAPH_PASSWORD={password}"),
            IMAGE,
            "--telemetry-enabled=false",
        ]);
        let uri = docker(&["port", &container, "7687/tcp"]);
        let config = ConfigBuilder::default()
            .uri(uri.as_str())
            .user(USER)
            .password(password.as_str())
            .build()
            .unwrap();
        let this = Self {
            graph: Graph::connect(config).unwrap(),
            container,
            uri,
            password,
        };
        for _ in 0..240 {
            // The driver retries a refused connection for a long time.
            let ready = this.graph.run(query("RETURN 1"));
            if let Ok(Ok(())) = tokio::time::timeout(Duration::from_secs(2), ready).await {
                return this;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        panic!("Memgraph did not start");
    }

    fn store(&self) -> MemgraphStore {
        MemgraphStore::new(&self.uri, USER, &self.password).unwrap()
    }

    async fn run(&self, text: &str) {
        self.graph.run(query(text)).await.unwrap();
    }

    async fn node(&self, graph_id: &str, namespace: &str, id: &str, rest: &str) {
        self.run(&format!(
            "CREATE (:IgNode {{graph_id: '{graph_id}', namespace: '{namespace}', id: '{id}', \
             title: 'secret title', {rest}}})"
        ))
        .await;
    }

    /// The key constraint, and a few records under it.
    async fn seed(&self) {
        self.run(&format!("CREATE {KEY}")).await;
        for (id, rest) in [
            ("task:alpha", "kind: 'task', revision: 3, status: 'open'"),
            (
                "proposal:alpha",
                "kind: 'proposal', revision: 1, status: 'open'",
            ),
            ("task:nokind", "revision: 1, status: 'open'"),
            ("task:norev", "kind: 'task', status: 'open'"),
            (
                "task:textrev",
                "kind: 'task', revision: '3', status: 'open'",
            ),
            ("task:zero", "kind: 'task', revision: 0, status: 'open'"),
            ("task:nostatus", "kind: 'task', revision: 1"),
            (
                "task:oddstatus",
                "kind: 'task', revision: 1, status: 'In Progress'",
            ),
        ] {
            self.node(GRAPH, NAMESPACE, id, rest).await;
        }
        let task = "kind: 'task', revision: 1, status: 'open'";
        self.node(GRAPH, "synthetic:other", "task:elsewhere", task)
            .await;
        self.node("synthetic:OTHER", NAMESPACE, "task:elsewhere", task)
            .await;
    }

    async fn count(&self) -> i64 {
        let mut rows = self
            .graph
            .execute(query("MATCH (n) RETURN count(n) AS count"))
            .await
            .unwrap();
        rows.next().await.unwrap().unwrap().get("count").unwrap()
    }
}

impl Drop for Memgraph {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "--force", &self.container])
            .output();
    }
}

fn binding() -> StoreBinding {
    StoreBinding {
        store: "beacon".into(),
        graph_id: GRAPH.into(),
        namespace: NAMESPACE.into(),
    }
}

#[tokio::test]
#[ignore = "starts a Memgraph container"]
async fn reads_one_task_from_a_real_memgraph() {
    let memgraph = Memgraph::start().await;
    let store = memgraph.store();
    let read = async |id: &str| store.task(&binding(), id).await;
    let error = async |id: &str| format!("{:#}", read(id).await.unwrap_err());

    // An empty graph is not "missing": nothing proves its keys are unique.
    assert!(error("task:alpha").await.contains("uniqueness constraint"));
    memgraph
        .run("CREATE CONSTRAINT ON (n:IgNode) ASSERT n.id IS UNIQUE")
        .await;
    assert!(error("task:alpha").await.contains("uniqueness constraint"));
    memgraph
        .run("DROP CONSTRAINT ON (n:IgNode) ASSERT n.id IS UNIQUE")
        .await;

    memgraph.seed().await;
    let before = memgraph.count().await;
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
        "task:nokind",
        "task:norev",
        "task:textrev",
        "task:zero",
        "task:nostatus",
        "task:oddstatus",
    ] {
        assert!(error(refused).await.contains("record"), "{refused}");
    }
    assert_eq!(memgraph.count().await, before, "a read changed the graph");

    // Memgraph itself refuses a second node under one key, of any kind.
    let twin = format!(
        "CREATE (:IgNode {{graph_id: '{GRAPH}', namespace: '{NAMESPACE}', id: 'task:alpha', \
         kind: 'proposal'}})"
    );
    assert!(memgraph.graph.run(query(&twin)).await.is_err());
    // And if the constraint is taken away later, the runner still refuses.
    memgraph.run(&format!("DROP {KEY}")).await;
    memgraph.run(&twin).await;
    assert!(error("task:alpha").await.contains("more than one record"));

    let wrong = MemgraphStore::new(&memgraph.uri, USER, "not-the-password").unwrap();
    let err = format!(
        "{:#}",
        wrong.task(&binding(), "task:alpha").await.unwrap_err()
    );
    assert!(
        err.starts_with("Memgraph ") && !err.contains("task:"),
        "{err}"
    );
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
/// separate processes. It does not cover sign-in, the Membrane or the mesh.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "starts a Memgraph container and needs built binaries"]
async fn answers_through_a_real_hotel() {
    let bins = PathBuf::from(env("PHILOTIC_TEST_BIN_DIR"));
    let memgraph = Memgraph::start().await;
    memgraph.seed().await;
    let dir = tempfile::Builder::new()
        .prefix("ig-tandem-")
        .tempdir_in("/tmp")
        .unwrap();
    let at = |name: &str| dir.path().join(name);
    let socket = at("hotel.sock");

    // Two runners, two signing keys, and each configuration pins the other's.
    let ig_key = private(&at("ig.key"), &"01".repeat(32));
    let dao_key = private(&at("dao.key"), &"02".repeat(32));
    let password = private(&at("password"), &memgraph.password);
    let ig = json!({"hotel": NODE, "guest": CONTROLLER});
    let dao = json!({"hotel": NODE, "guest": DAO_ROLE});
    let pinned = |runner: &Value, seed: u8| {
        let mut peer = runner.clone();
        peer["public_key"] = json!(public_key(seed));
        peer
    };
    let dao_binding = private(
        &at("dao.json"),
        &json!({"store": binding(), "runner": dao, "controller": pinned(&ig, 1)}).to_string(),
    );
    let ig_binding = private(
        &at("controller.json"),
        &json!({"resource": RESOURCE, "issuer": ISSUER, "store": binding(), "runner": ig,
            "store_runner": pinned(&dao, 2)})
        .to_string(),
    );
    let entry = |tasks: &[&str], revision: u64| {
        json!({"subject_ref": SUBJECT, "client_id": "claude", "revision": revision,
            "state": "active", "task_refs": tasks, "expires_at": now() + 600})
    };
    // Published the way an operator should: a second file, then a rename.
    let publish = |generation: u64, entry: Value| {
        let next = private(
            &at("grants.next"),
            &json!({"store": binding(), "generation": generation, "grants": [entry]}).to_string(),
        );
        std::fs::rename(next, at("grants.json")).unwrap();
    };
    publish(1, entry(&["task:alpha", "task:none", "task:norev"], 7));
    let grant_state = private(
        &at("grants.state"),
        r#"{"generation": 0, "digest": "", "entries": {}}"#,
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
    for role in [CONTROLLER, DAO_ROLE] {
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
        ("RUST_LOG", "info".to_owned()),
    ];
    let dao_vars = [
        shared.to_vec(),
        vec![
            ("PHILOTIC_MEMGRAPH_RUNNER_BINDING", dao_binding),
            ("PHILOTIC_MEMGRAPH_RUNNER_SIGNING_KEY_FILE", dao_key),
            ("PHILOTIC_MEMGRAPH_URI", memgraph.uri.clone()),
            ("PHILOTIC_MEMGRAPH_USER", USER.to_owned()),
            ("PHILOTIC_MEMGRAPH_PASSWORD_FILE", password),
        ],
    ]
    .concat();
    let store_runner = spawn(&bins.join("memgraph-runner"), dir.path(), &[], &dao_vars);
    let _ig = spawn(
        &bins.join("ig-runner"),
        dir.path(),
        &[],
        &[
            shared.to_vec(),
            vec![
                ("PHILOTIC_IG_STORE_BINDING", ig_binding),
                ("PHILOTIC_IG_SIGNING_KEY_FILE", ig_key),
                (
                    "PHILOTIC_IG_TASK_READ_GRANTS",
                    at("grants.json").display().to_string(),
                ),
                ("PHILOTIC_IG_GRANT_STATE_FILE", grant_state),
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
    // The store runner refuses a request issued in the second it started in: an
    // earlier process could have answered it already.
    tokio::time::sleep(Duration::from_millis(1100)).await;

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
                    "trust": {"scheme": "oauth_resource", "issuer": ISSUER, "resource": resource,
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
    assert_eq!(ask("task:zero", RESOURCE).await["result"]["data"], denied);
    assert_eq!(
        ask("task:alpha", "https://mcp.example/intelligraph/mcp").await["result"]["data"],
        denied
    );
    // A granted record that breaks the rules: an error, and nothing from it.
    let reply = ask("task:norev", RESOURCE).await;
    assert!(reply["error"].is_object() && reply.get("result").is_none());
    assert!(!reply.to_string().contains("open"), "{reply}");

    publish(
        2,
        json!({"subject_ref": SUBJECT, "client_id": "claude", "revision": 8, "state": "revoked"}),
    );
    assert_eq!(ask("task:alpha", RESOURCE).await["result"]["data"], denied);
    // An old grant set put back does not bring the grant back.
    publish(1, entry(&["task:alpha"], 7));
    assert_eq!(ask("task:alpha", RESOURCE).await["result"]["data"], denied);
    publish(3, entry(&["task:alpha"], 9));
    let reply = ask("task:alpha", RESOURCE).await;
    assert_eq!(
        reply["result"]["data"]["provenance"]["authority_revision"],
        9
    );

    // With the store runner gone there is an error, and no other answer.
    drop(store_runner);
    let reply = ask("task:alpha", RESOURCE).await;
    assert!(
        reply["error"].is_object() && reply.get("result").is_none(),
        "{reply}"
    );

    let logs = ["ig-runner.log", "memgraph-runner.log"]
        .map(|name| std::fs::read_to_string(at(name)).unwrap())
        .concat();
    assert!(logs.contains("authority_revision"));
    let hash = |value: &str| blake3::hash(value.as_bytes()).to_hex()[..32].to_owned();
    // No id in clear, and a hash only of the task whose answer was released.
    for hidden in [
        "task:alpha",
        "task:none",
        "task:norev",
        "task:zero",
        "secret title",
    ] {
        assert!(!logs.contains(hidden), "{hidden} is in the logs");
        let released = hidden == "task:alpha";
        assert_eq!(logs.contains(&hash(hidden)), released, "{hidden}");
    }
    assert!(!logs.contains(&memgraph.password));
}
