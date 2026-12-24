//! Opt-in checks against a real Memgraph and a real Hotel. Everything in them
//! is synthetic.
//!
//! The Memgraph is this test's own: it starts a fresh container on a random
//! loopback port with a random login, and removes it at the end. There is no
//! setting that points these tests at a graph that already exists, because
//! they write, break and clear records.
//!
//! The Hotel is a whole one, with its own data in a temporary directory. The
//! test must run as root, because the runners take their configuration and
//! grants only from root. With cargo installed for another user:
//!
//! ```text
//! cargo build -p aiua -p ig-runner -p memgraph-runner --bins
//! cargo test -p memgraph-runner --test live --no-run   # prints the test's path
//! sudo env PHILOTIC_TEST_BIN_DIR=$PWD/target/debug <that path> --ignored
//! ```
use ansible_mesh_core::storage::ComponentManifest;
use ansible_mesh_core::task_lifecycle::TaskLifecycle;
use datasource::protected_file::{ROOT, my_uid};
use datasource::task_dao::synthetic::{CONTROLLER, HOTEL as NODE, public_key};
use datasource::task_dao::{DAO_ROLE, StoreBinding, TaskOutcome};
use memgraph_runner::{MemgraphStore, TaskStore};
use neo4rs::{ConfigBuilder, Graph, query};
use philotic_client::{GuestIdentity, IpcRequest, IpcResponse, OAuthBearer, PhiloticClient};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const GRAPH: &str = "synthetic:TEST";
const NAMESPACE: &str = "synthetic:v0";
const RESOURCE: &str = "https://mcp.example/intelgraph/mcp";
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
            (
                "task:alpha",
                "kind: 'task', revision: 3, status: 'in_progress'",
            ),
            (
                "proposal:alpha",
                "kind: 'proposal', revision: 1, status: 'in_progress'",
            ),
            ("task:nokind", "revision: 1, status: 'in_progress'"),
            ("task:norev", "kind: 'task', status: 'in_progress'"),
            (
                "task:textrev",
                "kind: 'task', revision: '3', status: 'in_progress'",
            ),
            (
                "task:zero",
                "kind: 'task', revision: 0, status: 'in_progress'",
            ),
            ("task:nostatus", "kind: 'task', revision: 1"),
            (
                "task:oddstatus",
                "kind: 'task', revision: 1, status: 'In Progress'",
            ),
            // Written before the lifecycle contract. Never guessed at.
            ("task:legacy", "kind: 'task', revision: 1, status: 'open'"),
            (
                "task:hyphen",
                "kind: 'task', revision: 1, status: 'in-progress'",
            ),
        ] {
            self.node(GRAPH, NAMESPACE, id, rest).await;
        }
        let task = "kind: 'task', revision: 1, status: 'in_progress'";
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
            status: TaskLifecycle::InProgress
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
        "task:legacy",
        "task:hyphen",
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
    // A constraint taken away later stops the very next read, even though
    // nothing else has changed, and reads go on once it is back.
    memgraph.run(&format!("DROP {KEY}")).await;
    assert!(error("task:alpha").await.contains("uniqueness constraint"));
    assert!(error("task:none").await.contains("uniqueness constraint"));
    memgraph.run(&format!("CREATE {KEY}")).await;
    assert!(read("task:alpha").await.is_ok());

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

/// A program and everything it started, stopped together.
struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let group = format!("-{}", self.0.id());
        let signal = |name: &str| {
            let _ = Command::new("kill").args([name, "--", &group]).output();
        };
        signal("-TERM");
        for _ in 0..100 {
            if self.0.try_wait().is_ok_and(|status| status.is_some()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        signal("-KILL");
        let _ = self.0.wait();
    }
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

/// A sign-in service with one endpoint, the one the Hotel asks about a token.
/// Nothing it knows is real.
struct Issuer {
    url: String,
    /// The Hotel's own configuration for asking it.
    config: String,
}

const OWNER: &str = "synthetic-owner";
/// The endpoint lets this subject in. It has no grant for any task.
const GUEST: &str = "synthetic-guest";

impl Issuer {
    async fn start(dir: &Path) -> Self {
        use rcgen::{BasicConstraints, CertificateParams, DnType, IsCa, KeyPair};
        use tokio_rustls::rustls::{ServerConfig, crypto::ring, pki_types::PrivatePkcs8KeyDer};
        let ca_key = KeyPair::generate().unwrap();
        let mut ca = CertificateParams::new(vec![]).unwrap();
        ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca.distinguished_name
            .push(DnType::CommonName, "fixture issuer CA");
        let ca = ca.self_signed(&ca_key).unwrap();
        let key = KeyPair::generate().unwrap();
        let cert = CertificateParams::new(vec!["127.0.0.1".into()])
            .unwrap()
            .signed_by(&key, &ca, &ca_key)
            .unwrap();
        let tls = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.der().clone()],
                PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
            )
            .unwrap();
        let tls = tokio_rustls::TlsAcceptor::from(Arc::new(tls));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        let config = json!({"issuer": url, "client_id": "fixture-hotel", "resource": RESOURCE,
            "secret_file": private(&dir.join("issuer.secret"), &"s".repeat(40)),
            "ca_file": private(&dir.join("issuer-ca.pem"), &ca.pem())});
        let config = private(&dir.join("issuer.json"), &config.to_string());
        let issuer = url.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                if let Ok(mut stream) = tls.accept(stream).await {
                    let request = Self::request(&mut stream).await;
                    let body = Self::introspect(&issuer, &request).to_string();
                    let head = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\n\
                                connection: close\r\ncontent-length";
                    let reply = format!("{head}: {}\r\n\r\n{body}", body.len());
                    let _ = stream.write_all(reply.as_bytes()).await;
                    let _ = stream.shutdown().await;
                }
            }
        });
        Self { url, config }
    }

    async fn request(stream: &mut (impl AsyncReadExt + Unpin)) -> String {
        let mut text = String::new();
        let mut buffer = [0; 4096];
        while let Ok(read @ 1..) = stream.read(&mut buffer).await {
            text.push_str(&String::from_utf8_lossy(&buffer[..read]));
            // The form is one short field, so it ends with the read it is in.
            if text
                .split_once("\r\n\r\n")
                .is_some_and(|(_, b)| !b.is_empty())
            {
                break;
            }
        }
        text
    }

    fn introspect(issuer: &str, request: &str) -> Value {
        let mut reply = json!({"active": true, "iss": issuer, "sub": OWNER, "client_id": "claude",
            "aud": RESOURCE, "scope": "ig:task.read", "iat": now() - 10, "exp": now() + 300,
            "grant_version": "0:1"});
        let known = request.starts_with("POST /oauth/introspect ");
        match request
            .rsplit_once("\r\n\r\ntoken=")
            .map(|(_, token)| token)
        {
            Some("owner") if known => {}
            Some("guest") if known => reply["sub"] = json!(GUEST),
            Some("stranger") if known => reply["sub"] = json!("synthetic-stranger"),
            Some("other-client") if known => reply["client_id"] = json!("other"),
            Some("other-resource") if known => {
                reply["aud"] = json!("https://mcp.example/memory/mcp")
            }
            Some("other-scope") if known => reply["scope"] = json!("memory:recall"),
            Some("expired") if known => reply["exp"] = json!(now() - 1),
            _ => reply = json!({"active": false}),
        }
        reply
    }
}

/// The Membrane's side of one call: a leased endpoint, a caller's token, and
/// the Hotel to decide what that token is worth.
struct Membrane(PhiloticClient);

const ENDPOINT: &str = "fixture";

impl Membrane {
    async fn call(&mut self, token: Option<&str>, arguments: Value) -> IpcResponse {
        let lease = IpcRequest::AcquireMcpMembraneLease {
            lease_key: format!("mcp-membrane-{ENDPOINT}"),
            port: 19000,
        };
        let lease = self.0.send_request(lease).await.unwrap();
        assert!(
            matches!(
                lease,
                IpcResponse::McpMembraneLease {
                    mcp_granted: true,
                    ..
                }
            ),
            "{lease:?}"
        );
        self.0
            .send_request(IpcRequest::InvokeRunnerTool {
                endpoint_id: ENDPOINT.into(),
                tool_name: "ig.task.read".into(),
                version: 3,
                arguments,
                caller_id: String::new(),
                session_id: "fixture-session".into(),
                turn_id: "fixture-turn".into(),
                oauth_token: token.map(|token| OAuthBearer::new(token.to_owned())),
            })
            .await
            .unwrap()
    }

    /// The runner's answer to a call the Hotel admits.
    async fn ask(&mut self, token: &str, task: &str) -> Value {
        let sent = self.call(Some(token), json!({"task_ref": task})).await;
        assert!(
            matches!(sent, IpcResponse::Standard { ok: true, .. }),
            "{sent:?}"
        );
        tokio::time::timeout(Duration::from_secs(40), async {
            loop {
                if let IpcResponse::InboundTask { task_json, .. } =
                    self.0.recv_task().await.unwrap()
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
    }

    async fn read(&mut self, token: &str, task: &str) -> Value {
        self.ask(token, task).await["result"]["data"].take()
    }
}

/// Token -> Hotel -> ig-runner -> Hotel -> memgraph-runner -> Memgraph and
/// back. The Hotel is whole: it asks the sign-in service about each token,
/// builds the caller's context itself, and starts both runners. The test only
/// stands in for the Membrane process and the sign-in service. It does not
/// cover the Membrane's own HTTP side or the mesh.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "starts a Memgraph container, needs built binaries and root"]
async fn answers_an_admitted_caller_through_a_real_hotel() {
    assert_eq!(my_uid(), ROOT, "run this test as root");
    let bins = PathBuf::from(env("PHILOTIC_TEST_BIN_DIR"));
    let dir = tempfile::Builder::new()
        .prefix("ig-tandem-")
        .tempdir_in("/tmp")
        .unwrap();
    let at = |name: &str| dir.path().join(name);
    let socket = at("hotel.sock");
    let memgraph = Memgraph::start().await;
    memgraph.seed().await;
    let issuer = Issuer::start(dir.path()).await;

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
        &json!({"resource": RESOURCE, "issuer": issuer.url, "store": binding(), "runner": ig,
            "store_runner": pinned(&dao, 2)})
        .to_string(),
    );

    // Grants are published with the operator's tool, as an operator would.
    for directory in ["grants", "state"] {
        std::fs::create_dir(at(directory)).unwrap();
    }
    let set = at("grants/set.json").display().to_string();
    let state = at("state/grants").display().to_string();
    let ig_grants = |args: &[&str]| {
        let done = Command::new(bins.join("ig-grants")).args(args).output();
        done.unwrap().status.success()
    };
    for memory in [format!("{set}.record"), state.clone()] {
        assert!(ig_grants(&["start", "--file", &memory, "--after", "0"]));
    }
    let hash = |value: &str| blake3::hash(value.as_bytes()).to_hex()[..32].to_owned();
    let owner = hash(OWNER);
    let entry = |tasks: &[&str], revision: u64| {
        json!({"subject_ref": owner, "client_id": "claude", "revision": revision,
            "state": "active", "task_refs": tasks, "expires_at": now() + 600})
    };
    let publish = |generation: u64, entry: Value| {
        let next = private(
            &at("grants.next"),
            &json!({"store": binding(), "generation": generation, "grants": [entry]}).to_string(),
        );
        ig_grants(&[
            "publish",
            "--binding",
            &ig_binding,
            "--next",
            &next,
            "--set",
            &set,
        ])
    };
    let granted = [
        "task:alpha",
        "task:none",
        "task:norev",
        "task:legacy",
        "proposal:alpha",
    ];
    assert!(publish(1, entry(&granted, 7)));

    let log = std::fs::File::create(at("hotel.log")).unwrap();
    let hotel = Process(
        Command::new(bins.join("aiua"))
            .env_clear()
            .env("CI", "true")
            .env("HOME", dir.path())
            .env("PATH", "/usr/bin:/bin")
            .env("RUST_LOG", "info")
            .env("PHILOTIC_HOTEL_SOCKET", &socket)
            .env("PHILOTIC_LOG_DIR", at("logs"))
            .env("PHILOTIC_OAUTH_INTROSPECTION_CONFIG", &issuer.config)
            .args(["--hotel", "fixture-beacon"])
            .current_dir(dir.path())
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .process_group(0)
            .spawn()
            .unwrap(),
    );
    let mut operator = connect(&socket, "fixture-owner", "probe").await;

    // The endpoint: who may call, for which resource, and which exact tool.
    let target = json!({"kind": "runner_tool", "runner_id": CONTROLLER,
        "tool_name": "ig.task.read", "version": 3});
    let endpoint = json!({"endpoint_id": ENDPOINT, "owner_agent_id": "fixture-owner",
        "port": 19000, "updated_at": now(),
        "tools": [{"name": "ig.task.read", "description": "", "input_schema": {"type": "object"},
            "inbound_transform": {"kind": "field_map", "action": "ig.task.read",
                "target": target, "mappings": []},
            "outbound_transform": {"kind": "pass_through"},
            "auth": {"scheme": "oauth_resource", "issuer": issuer.url, "resource": RESOURCE,
                "scope": "ig:task.read", "allowed_clients": ["claude"],
                "allowed_subjects": [OWNER, GUEST]}}],
        "preapproval_rules": [{"action_pattern": "ig.task.read", "target": target,
            "approved_by_turn": "fixture", "approved_at": now(), "expires_at": now() + 600}]});
    // The Hotel also tries to start the endpoint's Membrane. There is none to
    // find here, so the test can take its place.
    let saved = operator
        .send_request(IpcRequest::ProvisionMcpEndpoint {
            config: serde_json::from_value(endpoint).unwrap(),
        })
        .await
        .unwrap();
    assert!(
        matches!(
            saved,
            IpcResponse::McpEndpointProvisioned {
                materialized: false,
                ..
            }
        ),
        "{saved:?}"
    );

    let runners = [
        (
            DAO_ROLE,
            vec![
                ("PHILOTIC_MEMGRAPH_RUNNER_BINDING", dao_binding),
                ("PHILOTIC_MEMGRAPH_RUNNER_SIGNING_KEY_FILE", dao_key),
                ("PHILOTIC_MEMGRAPH_URI", memgraph.uri.clone()),
                ("PHILOTIC_MEMGRAPH_USER", USER.to_owned()),
                ("PHILOTIC_MEMGRAPH_PASSWORD_FILE", password),
            ],
            "memgraph-runner",
        ),
        (
            CONTROLLER,
            vec![
                ("PHILOTIC_IG_STORE_BINDING", ig_binding.clone()),
                ("PHILOTIC_IG_SIGNING_KEY_FILE", ig_key),
                ("PHILOTIC_IG_TASK_READ_GRANTS", set.clone()),
                ("PHILOTIC_IG_GRANT_STATE_FILE", state),
            ],
            "ig-runner",
        ),
    ];
    for (role, vars, bin) in runners {
        let mut env: HashMap<String, String> = vars
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
        env.insert("PHILOTIC_NODE_ID".into(), NODE.into());
        env.insert("RUST_LOG".into(), "info".into());
        env.insert("NO_COLOR".into(), "1".into());
        let registered = operator
            .send_request(IpcRequest::RegisterComponent {
                manifest: ComponentManifest {
                    guest_id: role.into(),
                    role: role.into(),
                    hotel: "fixture-beacon".into(),
                    command: bins.join(bin).display().to_string(),
                    args: vec![],
                    env,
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
    let logs = || std::fs::read_to_string(at("hotel.log")).unwrap();
    let runners_up = async |count: usize| {
        for _ in 0..600 {
            if logs().matches("listening for datasource tasks").count() >= count {
                // The store runner refuses a request issued in the second it
                // started in: an earlier process could have answered it.
                tokio::time::sleep(Duration::from_millis(1100)).await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the runners did not start: {}", logs());
    };
    runners_up(2).await;
    let guest = format!("mcp-membrane-{ENDPOINT}");
    let mut membrane = Membrane(connect(&socket, &guest, "mcp-membrane").await);
    let denied = json!({"error": "not_readable"});

    let answer = membrane.read("owner", "task:alpha").await;
    assert_eq!(
        answer,
        json!({"id": "task:alpha", "revision": 3, "status": "in_progress", "provenance": {
            "store": "beacon", "graph_id": GRAPH, "namespace": NAMESPACE,
            "authority_revision": 7}})
    );

    // Whoever the sign-in service does not vouch for, for this resource and
    // scope, never gets past the Hotel. Nor does a caller's word about itself.
    let ask = json!({"task_ref": "task:alpha"});
    let mut claims = ask.clone();
    claims["trust"] = json!({"scheme": "oauth_resource", "subject_ref": owner});
    for (token, arguments) in [
        (None, &ask),
        (Some("unknown"), &ask),
        (Some("stranger"), &ask),
        (Some("other-client"), &ask),
        (Some("other-resource"), &ask),
        (Some("other-scope"), &ask),
        (Some("expired"), &ask),
        (Some("owner"), &claims),
    ] {
        let refused = membrane.call(token, arguments.clone()).await;
        assert!(
            matches!(refused, IpcResponse::Standard { ok: false, .. }),
            "{token:?}: {refused:?}"
        );
    }

    // Admitted, but no grant for the task, no such task, or not a task.
    assert_eq!(membrane.read("guest", "task:alpha").await, denied);
    for task in ["task:zero", "task:none", "proposal:alpha"] {
        assert_eq!(membrane.read("owner", task).await, denied, "{task}");
    }
    // A granted record that breaks the rules: an error, and nothing from it.
    for task in ["task:norev", "task:legacy"] {
        let reply = membrane.ask("owner", task).await;
        assert!(reply["error"].is_object() && reply.get("result").is_none());
        for hidden in ["in_progress", "open"] {
            assert!(!reply.to_string().contains(hidden), "{reply}");
        }
    }

    // Revoked, and an old set does not bring the grant back: the operator's
    // tool refuses it, and so does the runner if it is put back by hand, also
    // after a restart.
    let old = std::fs::read_to_string(&set).unwrap();
    assert!(publish(
        2,
        json!({"subject_ref": owner, "client_id": "claude", "revision": 8, "state": "revoked"}),
    ));
    assert_eq!(membrane.read("owner", "task:alpha").await, denied);
    assert!(!publish(1, entry(&granted, 7)));
    private(Path::new(&set), &old);
    assert_eq!(membrane.read("owner", "task:alpha").await, denied);
    let restarted = operator
        .send_request(IpcRequest::RestartComponent {
            guest_id: CONTROLLER.into(),
            reason: Default::default(),
        })
        .await
        .unwrap();
    assert!(
        matches!(restarted, IpcResponse::Standard { ok: true, .. }),
        "{restarted:?}"
    );
    runners_up(3).await;
    assert_eq!(membrane.read("owner", "task:alpha").await, denied);
    assert!(publish(3, entry(&["task:alpha"], 9)));
    let answer = membrane.read("owner", "task:alpha").await;
    assert_eq!(answer["provenance"]["authority_revision"], 9);

    // The key constraint is looked for on every read.
    memgraph.run(&format!("DROP {KEY}")).await;
    let reply = membrane.ask("owner", "task:alpha").await;
    assert!(reply["error"].is_object() && reply.get("result").is_none());
    memgraph.run(&format!("CREATE {KEY}")).await;
    assert_eq!(membrane.read("owner", "task:alpha").await, answer);

    // One that has ended but not been collected yet does not count.
    let running = || {
        let parent = hotel.0.id().to_string();
        Command::new("pgrep")
            .args(["-P", &parent, "-r", "D,R,S", "-x", "memgraph-runner"])
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    // With the store runner gone there is an error, and no other answer.
    assert!(running(), "the check below would prove nothing");
    let stopped = operator
        .send_request(IpcRequest::SetComponentActive {
            guest_id: DAO_ROLE.into(),
            active: false,
        })
        .await
        .unwrap();
    assert!(
        matches!(stopped, IpcResponse::Standard { ok: true, .. }),
        "{stopped:?}"
    );
    // The Hotel answers before the process has ended.
    for _ in 0..200 {
        if !running() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!running(), "the store runner did not stop");
    let reply = membrane.ask("owner", "task:alpha").await;
    assert!(
        reply["error"].is_object() && reply.get("result").is_none(),
        "{reply}"
    );

    // Everything the Hotel and both runners logged.
    let logs = logs();
    assert!(logs.contains("authority_revision"));
    // No id in clear, and a hash only of the task whose answer was released.
    for hidden in [
        "task:alpha",
        "task:none",
        "task:norev",
        "task:legacy",
        "task:zero",
        "secret title",
        OWNER,
    ] {
        assert!(!logs.contains(hidden), "{hidden} is in the logs");
        if hidden != OWNER {
            let released = hidden == "task:alpha";
            assert_eq!(logs.contains(&hash(hidden)), released, "{hidden}");
        }
    }
    assert!(!logs.contains(&memgraph.password));
}
