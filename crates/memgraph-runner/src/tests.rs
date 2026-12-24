use super::*;
use datasource::protected_file::my_uid;
use datasource::task_dao::STORE;
use datasource::task_dao::synthetic::{self, CONTROLLER, HOTEL};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

/// The controller's side of the contract.
fn controller() -> Link {
    synthetic::links().0
}

fn binding() -> StoreBinding {
    StoreBinding {
        store: STORE.into(),
        graph_id: "synthetic:TEST".into(),
        namespace: "synthetic:v0".into(),
    }
}

#[derive(Default)]
struct FakeStore {
    reads: AtomicU64,
    broken: bool,
}

#[async_trait]
impl TaskStore for FakeStore {
    async fn task(&self, _: &StoreBinding, id: &str) -> Result<TaskOutcome> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        ensure!(!self.broken, "store is down");
        Ok(match id {
            "task:a" => TaskOutcome::Found {
                revision: 2,
                status: TaskLifecycle::Pending,
            },
            _ => TaskOutcome::Missing,
        })
    }
}

fn dao(broken: bool) -> TaskReadDao<FakeStore> {
    let store = FakeStore {
        broken,
        ..FakeStore::default()
    };
    let mut dao = TaskReadDao::new(binding(), synthetic::links().1, store);
    // As if it had been running for a while.
    dao.seen = SeenRequests::new(now_secs() - 100);
    dao
}

fn task(arguments: Value) -> DatasourceTask {
    DatasourceTask::from_value(&json!({"tool_name": OPERATION, "arguments": arguments})).unwrap()
}

fn signed(
    link: &Link,
    binding: &StoreBinding,
    request_id: &str,
    id: &str,
    now: u64,
) -> ReadRequest {
    ReadRequest::sign(link, binding, request_id, id, synthetic::grant(), now)
}

fn request(id: &str) -> ReadRequest {
    signed(
        &controller(),
        &binding(),
        &format!("req-{id}"),
        id,
        now_secs(),
    )
}

#[tokio::test]
async fn a_signed_request_gets_a_signed_reply_once() {
    let dao = dao(false);
    for (id, revision) in [("task:a", Some(2)), ("task:none", None)] {
        let request = request(id);
        let reply = dao.answer(&task(json!(request))).await.unwrap();
        let outcome = reply.accept(&controller(), &request, now_secs()).unwrap();
        match (outcome, revision) {
            (TaskOutcome::Found { revision, .. }, Some(want)) => assert_eq!(revision, want),
            (TaskOutcome::Missing, None) => {}
            other => panic!("{other:?}"),
        }
        assert!(dao.answer(&task(json!(request))).await.is_err(), "replayed");
    }
    assert_eq!(dao.store.reads.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn an_unproven_request_never_reaches_the_store() {
    let dao = dao(false);
    let mut elsewhere = binding();
    elsewhere.graph_id = "other".into();
    let now = now_secs();
    let mut edited = json!(request("task:a"));
    edited["task_id"] = json!("task:b");
    let mut extra = json!(request("task:a"));
    extra["query"] = json!("MATCH (n) RETURN n");
    let stranger = synthetic::link(CONTROLLER, 3, "memgraph-runner", 2);
    for bad in [
        json!({}),
        json!({"task_id": "task:a"}),
        edited,
        extra,
        json!(signed(&stranger, &binding(), "r", "task:a", now)),
        // The store runner's own key does not make a request.
        json!(signed(
            &synthetic::links().1,
            &binding(),
            "r",
            "task:a",
            now
        )),
        json!(signed(&controller(), &elsewhere, "r", "task:a", now)),
        json!(signed(&controller(), &binding(), "r", "task:a", now - 40)),
    ] {
        assert!(dao.answer(&task(bad.clone())).await.is_err(), "{bad}");
    }
    assert_eq!(dao.store.reads.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_store_failure_is_an_error() {
    assert!(
        dao(true)
            .answer(&task(json!(request("task:a"))))
            .await
            .is_err()
    );
}

#[test]
fn it_serves_one_internal_operation_and_advertises_nothing() {
    let dao = dao(false);
    assert!(dao.supports(&task(json!({}))));
    for other in ["graph.query", "graph.create", "ig.task.read"] {
        let task = DatasourceTask::from_value(&json!({"tool_name": other})).unwrap();
        assert!(!dao.supports(&task), "{other}");
    }
    assert!(dao.tool_descriptors().is_empty());
}

#[tokio::test]
async fn a_login_and_a_loopback_address_are_required() {
    let new = |uri: &str, user: &str, password: &str| MemgraphStore::new(uri, user, password);
    for uri in ["127.0.0.1:7687", "bolt://127.0.0.1:7687", "[::1]:7687"] {
        assert!(new(uri, "u", "p").is_ok(), "{uri}");
        assert!(new(uri, "", "p").is_err() && new(uri, "u", "").is_err());
    }
    for uri in [
        "",
        "127.0.0.1",
        "127.0.0.1:0",
        "localhost:7687",
        "0.0.0.0:7687",
        "10.0.0.5:7687",
        "[::]:7687",
        "neo4j://127.0.0.1:7687",
        "bolt+s://127.0.0.1:7687",
        "bolt://127.0.0.1:7687@example.com:7687",
        "memgraph.example:7687",
    ] {
        assert!(new(uri, "u", "p").is_err(), "{uri}");
    }
}

#[test]
fn the_binding_names_the_store_this_runner_and_its_controller() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("binding.json");
    let load = |edit: fn(&mut Value), mode: u32| {
        let mut raw = json!({"store": binding(),
            "runner": {"hotel": HOTEL, "guest": "memgraph-runner"},
            "controller": {"hotel": HOTEL, "guest": CONTROLLER,
                "public_key": synthetic::public_key(1)}});
        edit(&mut raw);
        std::fs::write(&path, raw.to_string()).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        DaoBinding::load(&path, my_uid())
    };
    let good = load(|_| {}, 0o644).unwrap();
    assert!(Link::new(good.runner, &[2; 32], good.controller).is_ok());
    assert!(load(|_| {}, 0o666).is_err());
    assert!(load(|b| b["store"]["store"] = json!("pro"), 0o644).is_err());
    assert!(load(|b| b["controller"] = Value::Null, 0o644).is_err());
    assert!(load(|b| b["extra"] = json!(1), 0o644).is_err());
}

#[test]
fn a_driver_error_never_carries_the_servers_text() {
    let err = neo4rs::Error::UnexpectedMessage("task:secret".into());
    assert_eq!(
        format!("{:#}", driver_error(err)),
        "Memgraph could not run the read"
    );
}
