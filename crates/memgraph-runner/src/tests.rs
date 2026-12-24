use super::*;
use datasource::task_dao::STORE;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU64, Ordering};

fn key() -> DaoKey {
    DaoKey::from_secret(&[3; 32])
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
                status: "open".into(),
            },
            _ => TaskOutcome::Missing,
        })
    }
}

fn dao(broken: bool) -> TaskReadDao<FakeStore> {
    TaskReadDao::new(
        binding(),
        key(),
        FakeStore {
            broken,
            ..FakeStore::default()
        },
    )
}

fn task(arguments: Value) -> DatasourceTask {
    DatasourceTask::from_value(&json!({"tool_name": OPERATION, "arguments": arguments})).unwrap()
}

fn request(id: &str) -> ReadRequest {
    ReadRequest::sign(&key(), &binding(), "req-1", id, now_secs())
}

#[tokio::test]
async fn a_signed_request_gets_a_signed_reply() {
    let dao = dao(false);
    for (id, revision) in [("task:a", Some(2)), ("task:none", None)] {
        let request = request(id);
        let reply = dao.answer(&task(json!(request))).await.unwrap();
        let outcome = reply.accept(&key(), &request).unwrap();
        match (outcome, revision) {
            (TaskOutcome::Found { revision, .. }, Some(want)) => assert_eq!(revision, want),
            (TaskOutcome::Missing, None) => {}
            other => panic!("{other:?}"),
        }
    }
}

#[tokio::test]
async fn an_unproven_request_never_reaches_the_store() {
    let dao = dao(false);
    let mut elsewhere = binding();
    elsewhere.graph_id = "other".into();
    let old = now_secs() - datasource::task_dao::MAX_REQUEST_AGE_SECS - 5;
    let mut edited = json!(request("task:a"));
    edited["task_id"] = json!("task:b");
    let mut extra = json!(request("task:a"));
    extra["query"] = json!("MATCH (n) RETURN n");
    for bad in [
        json!({}),
        json!({"task_id": "task:a"}),
        edited,
        extra,
        json!(ReadRequest::sign(
            &DaoKey::from_secret(&[4; 32]),
            &binding(),
            "r",
            "task:a",
            now_secs()
        )),
        json!(ReadRequest::sign(
            &key(),
            &elsewhere,
            "r",
            "task:a",
            now_secs()
        )),
        json!(ReadRequest::sign(&key(), &binding(), "r", "task:a", old)),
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
async fn a_login_is_required() {
    for (uri, user, password) in [
        ("", "u", "p"),
        ("127.0.0.1:1", "", "p"),
        ("127.0.0.1:1", "u", ""),
    ] {
        assert!(MemgraphStore::new(uri, user, password).is_err());
    }
}
