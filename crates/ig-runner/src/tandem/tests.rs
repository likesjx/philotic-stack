use super::*;
use datasource::task_dao::STORE;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const SUBJECT: &str = "0123456789abcdef0123456789abcdef";
const CLIENT: &str = "claude";
const RESOURCE: &str = "https://mcp.example/intelgraph/mcp";
const NOW: u64 = 1_000;

fn clock() -> u64 {
    NOW
}

fn key() -> DaoKey {
    DaoKey::from_secret(&[1; 32])
}

fn store() -> StoreBinding {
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
    let mut grant = json!({"subject_ref": SUBJECT, "client_id": CLIENT, "store": store(),
        "task_refs": ["task:alpha"], "revision": 5, "expires_at": NOW + 60});
    edit(&mut grant);
    json!({"grants": [grant]})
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
            "trust": {"scheme": "oauth_resource", "issuer": "https://issuer.example",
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
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("grants.json");
    std::fs::write(&path, grants.to_string()).unwrap();
    let dao = Arc::new(FakeDao {
        reads: AtomicU64::new(0),
        answer: Box::new(answer),
    });
    let binding = ControllerBinding {
        resource: RESOURCE.into(),
        store: store(),
    };
    Fixture {
        _dir: dir,
        grants: path.clone(),
        dao: dao.clone(),
        provider: TandemReadProvider::new(binding, key(), path, dao).with_clock(clock),
    }
}

fn fixture(grants: Value) -> Fixture {
    fixture_with(grants, |request| {
        Ok(ReadReply::sign(&key(), &store(), request, open_task()))
    })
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
    let calls: [fn(&mut Value); 9] = [
        |p| p["trust"] = Value::Null,
        |p| p["trust"]["scheme"] = json!("bearer"),
        |p| p["trust"]["scope"] = json!("memory:recall"),
        |p| p["trust"]["expires_at"] = json!(NOW),
        |p| p["trust"]["client_id"] = json!("someone_else"),
        |p| p["trust"]["subject_ref"] = json!("f".repeat(32)),
        |p| p["trust"]["resource"] = json!("https://mcp.example/intelligraph/mcp"),
        |p| p["trust"]["resource"] = Value::Null,
        |p| p["arguments"]["task_ref"] = json!("task:beta"),
    ];
    let f = fixture(grants(|_| {}));
    for call in calls {
        assert_eq!(f.ask(call).await.unwrap(), denied);
    }
    assert_eq!(f.reads(), 0);

    let bad_grants: [fn(&mut Value); 7] = [
        |g| g["store"]["store"] = json!("pro"),
        |g| g["store"]["graph_id"] = json!("other"),
        |g| g["store"]["namespace"] = json!("other"),
        |g| g["store"] = Value::Null,
        |g| g["revision"] = json!(0),
        |g| g["expires_at"] = json!(NOW),
        |g| g["task_refs"] = json!([]),
    ];
    for edit in bad_grants {
        let f = fixture(grants(edit));
        assert_eq!(f.ask(|_| {}).await.unwrap(), denied);
        assert_eq!(f.reads(), 0);
    }
    let f = fixture(json!({"grants": []}));
    std::fs::remove_file(&f.grants).unwrap();
    assert_eq!(f.ask(|_| {}).await.unwrap(), denied);
    assert_eq!(f.reads(), 0);
}

#[tokio::test]
async fn a_missing_task_looks_like_an_ungranted_one() {
    let f = fixture_with(grants(|_| {}), |request| {
        Ok(ReadReply::sign(
            &key(),
            &store(),
            request,
            TaskOutcome::Missing,
        ))
    });
    assert_eq!(f.ask(|_| {}).await.unwrap(), json!({"error": NOT_READABLE}));
    assert_eq!(f.reads(), 1);
}

#[tokio::test]
async fn a_reply_that_does_not_match_is_withheld() {
    type Forge = fn(&ReadRequest) -> ReadReply;
    let forged: [Forge; 5] = [
        // Another key: some other guest answered.
        |r| ReadReply::sign(&DaoKey::from_secret(&[2; 32]), &store(), r, open_task()),
        // The store runner is bound to another graph.
        |r| {
            let mut own = store();
            own.graph_id = "other".into();
            ReadReply::sign(&key(), &own, r, open_task())
        },
        // A real answer to another request, and to another task.
        |r| {
            let other = ReadRequest::sign(&key(), &store(), "another", &r.task_id, NOW);
            ReadReply::sign(&key(), &store(), &other, open_task())
        },
        |r| {
            let other = ReadRequest::sign(&key(), &store(), &r.request_id, "task:secret", NOW);
            ReadReply::sign(&key(), &store(), &other, open_task())
        },
        // Changed on the way.
        |r| {
            let mut reply = ReadReply::sign(&key(), &store(), r, TaskOutcome::Missing);
            reply.result = open_task();
            reply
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
            std::fs::write(path, after.to_string()).unwrap();
            Ok(ReadReply::sign(&key(), &store(), request, open_task()))
        });
        *path.lock().unwrap() = Some(f.grants.clone());
        f
    };

    let revoked = during_read(json!({"grants": []}));
    assert_eq!(
        revoked.ask(|_| {}).await.unwrap(),
        json!({"error": NOT_READABLE})
    );
    assert_eq!(revoked.reads(), 1);

    let renewed = during_read(grants(|g| g["revision"] = json!(6)));
    let answer = renewed.ask(|_| {}).await.unwrap();
    assert_eq!(answer["provenance"]["authority_revision"], 6);
}

#[tokio::test]
async fn a_caller_that_expires_during_the_read_gets_nothing() {
    static TIME: AtomicU64 = AtomicU64::new(NOW);
    let mut f = fixture_with(grants(|g| g["expires_at"] = json!(NOW + 600)), |request| {
        TIME.store(NOW + 61, Ordering::SeqCst);
        Ok(ReadReply::sign(&key(), &store(), request, open_task()))
    });
    f.provider = f.provider.with_clock(|| TIME.load(Ordering::SeqCst));
    assert_eq!(f.ask(|_| {}).await.unwrap(), json!({"error": NOT_READABLE}));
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
fn the_controller_binding_must_name_the_canonical_resource() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("binding.json");
    let load = |resource: &str, store: Value| {
        std::fs::write(
            &path,
            json!({"resource": resource, "store": store}).to_string(),
        )
        .unwrap();
        ControllerBinding::load(&path)
    };
    assert!(load(RESOURCE, json!(store())).is_ok());
    for resource in [
        "https://mcp.example/intelligraph/mcp",
        "http://mcp.example/intelgraph/mcp",
        "",
    ] {
        assert!(load(resource, json!(store())).is_err(), "{resource}");
    }
    let pro = json!({"store": "pro", "graph_id": "g", "namespace": "n"});
    assert!(load(RESOURCE, pro).is_err());
}
