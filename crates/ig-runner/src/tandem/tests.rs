use super::*;
use datasource::task_dao::STORE;
use datasource::task_dao::synthetic::{self, CONTROLLER};
use std::cell::RefCell;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const SUBJECT: &str = "0123456789abcdef0123456789abcdef";
pub(super) const CLIENT: &str = "claude";
const RESOURCE: &str = "https://mcp.example/intelgraph/mcp";
const ISSUER: &str = "https://issuer.example/oauth";
const NOW: u64 = 1_000;

fn clock() -> u64 {
    NOW
}

/// A directory the protected file checks accept.
pub(super) fn closed_dir() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap();
    (dir, path)
}

pub(super) fn private(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

/// The store runner's side of the contract.
fn dao_link() -> Link {
    synthetic::links().1
}

fn reply(request: &ReadRequest, result: TaskOutcome) -> ReadReply {
    ReadReply::sign(&dao_link(), &store(), request, result)
}

pub(super) fn store() -> StoreBinding {
    StoreBinding {
        store: STORE.into(),
        graph_id: "synthetic:TEST".into(),
        namespace: "synthetic:v0".into(),
    }
}

fn open_task() -> TaskOutcome {
    TaskOutcome::Found {
        revision: 3,
        status: "open".into(),
    }
}

fn grants(edit: impl Fn(&mut Value)) -> Value {
    let mut grant = json!({"subject_ref": SUBJECT, "client_id": CLIENT, "state": "active",
        "task_refs": ["task:alpha"], "revision": 5, "expires_at": NOW + 60});
    edit(&mut grant);
    json!({"store": store(), "generation": 4, "grants": [grant]})
}

type Answer = Box<dyn Fn(&ReadRequest) -> Result<ReadReply> + Send + Sync>;

/// Counts reads, and can do something while a read is in flight.
struct FakeDao {
    reads: AtomicU64,
    answer: Answer,
}

#[async_trait]
impl TaskDao for FakeDao {
    async fn read(&self, request: &ReadRequest) -> Result<ReadReply> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        (self.answer)(request)
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    grants: PathBuf,
    dao: Arc<FakeDao>,
    provider: TandemReadProvider,
}

impl Fixture {
    fn reads(&self) -> u64 {
        self.dao.reads.load(Ordering::SeqCst)
    }

    async fn ask(&self, edit: impl Fn(&mut Value)) -> Result<Value> {
        let mut payload = json!({"action": "execute_tool", "tool_name": TOOL, "turn_id": "turn-1",
            "arguments": {"task_ref": "task:alpha"},
            "trust": {"scheme": "oauth_resource", "issuer": ISSUER,
                "resource": RESOURCE, "scope": REQUIRED_SCOPE, "client_id": CLIENT,
                "subject_ref": SUBJECT, "grant_version": "0:1", "expires_at": NOW + 60}});
        edit(&mut payload);
        self.provider
            .answer(&DatasourceTask::from_value(&payload).unwrap())
            .await
    }
}

fn fixture_with(
    grants: Value,
    answer: impl Fn(&ReadRequest) -> Result<ReadReply> + Send + Sync + 'static,
) -> Fixture {
    let (dir, path) = closed_dir();
    let set = path.join("grants.json");
    private(&set, &grants.to_string());
    let state = path.join("state.json");
    private(&state, r#"{"generation": 0, "digest": "", "entries": {}}"#);
    let dao = Arc::new(FakeDao {
        reads: AtomicU64::new(0),
        answer: Box::new(answer),
    });
    let provider = TandemReadProvider {
        resource: RESOURCE.into(),
        issuer: ISSUER.into(),
        store: store(),
        link: synthetic::links().0,
        grants: Grants::new(set.clone(), state),
        dao: dao.clone(),
        clock,
    };
    Fixture {
        _dir: dir,
        grants: set,
        dao,
        provider,
    }
}

fn fixture(grants: Value) -> Fixture {
    fixture_with(grants, |request| Ok(reply(request, open_task())))
}

#[tokio::test]
async fn an_answer_names_the_store_it_came_from() {
    let f = fixture(grants(|_| {}));
    assert_eq!(
        f.ask(|_| {}).await.unwrap(),
        json!({"id": "task:alpha", "revision": 3, "status": "open", "provenance": {
            "store": "beacon", "graph_id": "synthetic:TEST", "namespace": "synthetic:v0",
            "authority_revision": 5}})
    );
    assert_eq!(f.reads(), 1);
}

#[tokio::test]
async fn every_refusal_before_the_store_is_the_same_and_reads_nothing() {
    let denied = json!({"error": NOT_READABLE});
    let calls: [fn(&mut Value); 12] = [
        |p| p["trust"] = Value::Null,
        |p| p["trust"]["scheme"] = json!("bearer"),
        |p| p["trust"]["scope"] = json!("memory:recall"),
        |p| p["trust"]["expires_at"] = json!(NOW),
        |p| p["trust"]["client_id"] = json!("someone_else"),
        |p| p["trust"]["subject_ref"] = json!("f".repeat(32)),
        |p| p["trust"]["resource"] = json!("https://mcp.example/intelligraph/mcp"),
        |p| p["trust"]["resource"] = json!(format!("{RESOURCE}/")),
        |p| p["trust"]["resource"] = Value::Null,
        |p| p["trust"]["issuer"] = json!("https://issuer.example"),
        |p| p["trust"]["issuer"] = Value::Null,
        |p| p["arguments"]["task_ref"] = json!("task:beta"),
    ];
    let f = fixture(grants(|_| {}));
    for call in calls {
        assert_eq!(f.ask(call).await.unwrap(), denied);
    }
    assert_eq!(f.reads(), 0);

    let bad_grants: [fn(&mut Value); 5] = [
        |g| g["revision"] = json!(0),
        |g| g["expires_at"] = json!(NOW),
        |g| g["task_refs"] = json!([]),
        |g| g["state"] = json!("revoked"),
        |g| {
            *g = json!({"subject_ref": SUBJECT, "client_id": CLIENT, "revision": 6,
            "state": "revoked"})
        },
    ];
    for edit in bad_grants {
        let f = fixture(grants(edit));
        assert_eq!(f.ask(|_| {}).await.unwrap(), denied);
        assert_eq!(f.reads(), 0);
    }
    let mut elsewhere = grants(|_| {});
    elsewhere["store"]["graph_id"] = json!("other");
    let f = fixture(elsewhere);
    assert_eq!(f.ask(|_| {}).await.unwrap(), denied);
    assert_eq!(f.reads(), 0);
    let f = fixture(grants(|_| {}));
    std::fs::remove_file(&f.grants).unwrap();
    assert_eq!(f.ask(|_| {}).await.unwrap(), denied);
    assert_eq!(f.reads(), 0);
}

#[tokio::test]
async fn a_missing_task_looks_like_an_ungranted_one() {
    let f = fixture_with(grants(|_| {}), |request| {
        Ok(reply(request, TaskOutcome::Missing))
    });
    assert_eq!(f.ask(|_| {}).await.unwrap(), json!({"error": NOT_READABLE}));
    assert_eq!(f.reads(), 1);
}

#[tokio::test]
async fn a_reply_that_does_not_match_is_withheld() {
    type Forge = fn(&ReadRequest) -> ReadReply;
    let forged: [Forge; 6] = [
        // Another key: some other guest answered.
        |r| {
            let stranger = synthetic::link(DAO_ROLE, 3, CONTROLLER, 1);
            ReadReply::sign(&stranger, &store(), r, open_task())
        },
        // This runner's own key does not make a reply either.
        |r| ReadReply::sign(&synthetic::links().0, &store(), r, open_task()),
        // The store runner is bound to another graph.
        |r| {
            let mut own = store();
            own.graph_id = "other".into();
            ReadReply::sign(&dao_link(), &own, r, open_task())
        },
        // A real answer to another request, and to another task.
        |r| {
            let mut other = r.clone();
            other.request_id = "another".into();
            reply(&other, open_task())
        },
        |r| {
            let mut other = r.clone();
            other.task_id = "task:secret".into();
            reply(&other, open_task())
        },
        // Changed on the way.
        |r| {
            let mut changed = reply(r, TaskOutcome::Missing);
            changed.result = open_task();
            changed
        },
    ];
    for forge in forged {
        let f = fixture_with(grants(|_| {}), move |request| Ok(forge(request)));
        let err = format!("{:#}", f.ask(|_| {}).await.unwrap_err());
        for hidden in ["task:", "open", "synthetic"] {
            assert!(!err.contains(hidden), "{err}");
        }
    }
}

#[tokio::test]
async fn an_unavailable_store_is_an_error_not_a_fallback() {
    let f = fixture_with(grants(|_| {}), |_| anyhow::bail!("store is down"));
    assert!(f.ask(|_| {}).await.is_err());
    assert_eq!(f.reads(), 1);
}

#[tokio::test]
async fn authority_is_checked_again_when_the_answer_is_released() {
    // Rewrites the grant file while the read is in flight.
    let during_read = |after: Value| {
        let path: Arc<Mutex<Option<PathBuf>>> = Arc::default();
        let target = path.clone();
        let f = fixture_with(grants(|_| {}), move |request| {
            let path = target.lock().unwrap().clone().unwrap();
            private(&path, &after.to_string());
            Ok(reply(request, open_task()))
        });
        *path.lock().unwrap() = Some(f.grants.clone());
        f
    };

    let after = |state: Value| json!({"store": store(), "generation": 5, "grants": [state]});
    let revoked = during_read(after(
        json!({"subject_ref": SUBJECT, "client_id": CLIENT, "revision": 6, "state": "revoked"}),
    ));
    assert_eq!(
        revoked.ask(|_| {}).await.unwrap(),
        json!({"error": NOT_READABLE})
    );
    assert_eq!(revoked.reads(), 1);

    let mut newer = grants(|g| g["revision"] = json!(6));
    newer["generation"] = json!(5);
    let renewed = during_read(newer);
    let answer = renewed.ask(|_| {}).await.unwrap();
    assert_eq!(answer["provenance"]["authority_revision"], 6);
}

#[tokio::test]
async fn a_caller_that_expires_during_the_read_gets_nothing() {
    static TIME: AtomicU64 = AtomicU64::new(NOW);
    let mut f = fixture_with(grants(|g| g["expires_at"] = json!(NOW + 600)), |request| {
        TIME.store(NOW + 11, Ordering::SeqCst);
        Ok(reply(request, open_task()))
    });
    f.provider = f.provider.with_clock(|| TIME.load(Ordering::SeqCst));
    let expires = |p: &mut Value| p["trust"]["expires_at"] = json!(NOW + 10);
    assert_eq!(
        f.ask(expires).await.unwrap(),
        json!({"error": NOT_READABLE})
    );
    assert_eq!(f.reads(), 1);
}

#[tokio::test]
async fn a_revision_conflict_also_names_its_store() {
    let f = fixture(grants(|_| {}));
    let ask = |expected: u64| f.ask(move |p| p["arguments"]["expected_revision"] = json!(expected));
    assert_eq!(ask(3).await.unwrap()["status"], "open");
    let conflict = ask(2).await.unwrap();
    assert_eq!(conflict["error"], REVISION_CONFLICT);
    assert_eq!(conflict["current_revision"], 3);
    assert_eq!(conflict["provenance"]["store"], "beacon");
    assert!(conflict.get("status").is_none());
}

#[test]
fn descriptor_is_v3_and_valid() {
    philotic_client::RunnerToolAdvertisement {
        protocol_version: 1,
        revision: 1,
        tools: vec![descriptor()],
    }
    .validate()
    .unwrap();
    assert_eq!((descriptor().version, descriptor().read_only), (3, true));
}

#[test]
fn the_controller_binding_must_name_the_canonical_resource_and_issuer() {
    let (_dir, path) = closed_dir();
    let path = path.join("binding.json");
    let load = |resource: &str, issuer: &str, edit: fn(&mut Value)| {
        let mut binding = json!({"resource": resource, "issuer": issuer, "store": store(),
            "runner": {"hotel": synthetic::HOTEL, "guest": CONTROLLER},
            "store_runner": {"hotel": synthetic::HOTEL, "guest": DAO_ROLE,
                "public_key": synthetic::public_key(2)}});
        edit(&mut binding);
        private(&path, &binding.to_string());
        ControllerBinding::load(&path)
    };
    let binding = load(RESOURCE, ISSUER, |_| {}).unwrap();
    assert!(load(RESOURCE, "https://issuer.example:8443", |_| {}).is_ok());
    for resource in [
        "https://mcp.example/intelligraph/mcp",
        "https://mcp.example/other/intelgraph/mcp",
        "https://mcp.example/intelgraph/mcp/",
        "https://mcp.example/intelgraph/mcp?x=/intelgraph/mcp",
        "https://user@mcp.example/intelgraph/mcp",
        "https://MCP.example/intelgraph/mcp",
        "https:///intelgraph/mcp",
        "http://mcp.example/intelgraph/mcp",
        "",
    ] {
        assert!(load(resource, ISSUER, |_| {}).is_err(), "{resource}");
    }
    for issuer in [
        "",
        "issuer.example",
        "http://issuer.example",
        "https://issuer.example/#x",
        "https://issuer.example/../x",
        "https://issuer.example:port",
    ] {
        assert!(load(RESOURCE, issuer, |_| {}).is_err(), "{issuer}");
    }
    assert!(load(RESOURCE, ISSUER, |b| b["store"]["store"] = json!("pro")).is_err());
    assert!(load(RESOURCE, ISSUER, |b| b["extra"] = json!(1)).is_err());

    // The runner signs with its own key, from a file nobody else can read.
    let key = path.with_file_name("key");
    let start = || {
        let grants = Grants::new("/nonexistent".into(), "/nonexistent".into());
        TandemReadProvider::new(binding.clone(), &key, grants, Arc::new(HotelTaskDao))
    };
    private(&key, &"01".repeat(32));
    start().unwrap();
    private(&key, &"02".repeat(32));
    assert!(start().is_err(), "the store runner's own key");
    private(&key, "short");
    assert!(start().is_err());
    private(&key, &"01".repeat(32));
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o640)).unwrap();
    let open_to_root_group = start().is_ok();
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(start().is_err());
    assert!(!open_to_root_group || std::fs::metadata(&key).unwrap().uid() == 0);
}

/// Everything the runner logs while `run` is polled. These tests run on one
/// thread each, so each has its own buffer behind the one global subscriber.
async fn logged(run: impl Future<Output = ()>) -> String {
    thread_local!(static LINES: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) });
    struct Lines;
    impl std::io::Write for Lines {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            LINES.with_borrow_mut(|lines| lines.extend_from_slice(bytes));
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::TRACE)
            .with_writer(|| Lines)
            .init();
    });
    LINES.take();
    run.await;
    String::from_utf8(LINES.take()).unwrap()
}

#[tokio::test]
async fn only_a_released_answer_is_logged_with_its_task() {
    let hidden = |logs: &str| {
        for value in ["task:alpha", "task:beta", "turn-1", CLIENT, SUBJECT] {
            assert!(!logs.contains(value), "{value} in {logs}");
            assert!(
                !logs.contains(&reference(value)),
                "hash of {value} in {logs}"
            );
        }
        assert!(logs.contains("request_id"), "{logs}");
    };
    let refused = logged(async {
        let f = fixture(grants(|_| {}));
        for call in [
            (|p| p["trust"] = Value::Null) as fn(&mut Value),
            |p| p["trust"]["issuer"] = json!("https://other.example"),
            |p| p["trust"]["resource"] = json!("https://other.example/intelgraph/mcp"),
            |p| p["arguments"]["task_ref"] = json!("task:beta"),
        ] {
            f.ask(call).await.unwrap();
        }
        // The store was asked, and the answer still not released.
        let missing = fixture_with(grants(|_| {}), |r| Ok(reply(r, TaskOutcome::Missing)));
        missing.ask(|_| {}).await.unwrap();
        let forged = fixture_with(grants(|_| {}), |r| {
            Ok(ReadReply::sign(
                &synthetic::links().0,
                &store(),
                r,
                open_task(),
            ))
        });
        assert!(forged.ask(|_| {}).await.is_err());
        let down = fixture_with(grants(|_| {}), |_| anyhow::bail!("store is down"));
        assert!(down.ask(|_| {}).await.is_err());
    })
    .await;
    assert_eq!(refused.matches("request_id").count(), 7, "{refused}");
    hidden(&refused);

    let released = logged(async {
        fixture(grants(|_| {})).ask(|_| {}).await.unwrap();
    })
    .await;
    assert!(!released.contains("task:alpha"));
    for shown in [reference("task:alpha"), reference("turn-1")] {
        assert!(released.contains(&shown), "{released}");
    }
}
