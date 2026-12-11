use super::*;
use serde_json::json;

const SUBJECT: &str = "0123456789abcdef0123456789abcdef";
const CLIENT: &str = "claude_muninn_recall_v1";
const NOW: u64 = 1_000;

fn clock() -> u64 {
    NOW
}

struct Fixture {
    _dir: tempfile::TempDir,
    db: PathBuf,
    grants: PathBuf,
}

fn fixture(grants: Value) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("graph.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE nodes (id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL,
             properties TEXT NOT NULL DEFAULT '{}');
         CREATE TABLE mutations (id TEXT PRIMARY KEY, target_node TEXT);
         INSERT INTO nodes VALUES ('task:alpha', 'task', 'Alpha',
             '{\"status\":\"open\",\"owner\":\"priti\",\"title\":\"secret title\"}');
         INSERT INTO nodes VALUES ('task:beta', 'task', 'Beta', '{\"status\":\"done\"}');
         INSERT INTO nodes VALUES ('proposal:alpha', 'proposal', 'P', '{\"status\":\"open\"}');
         INSERT INTO mutations VALUES ('m1', 'task:alpha');
         INSERT INTO mutations VALUES ('m2', 'task:alpha');
         INSERT INTO mutations VALUES ('m3', 'task:beta');",
    )
    .unwrap();
    let grants_path = dir.path().join("grants.json");
    std::fs::write(&grants_path, grants.to_string()).unwrap();
    Fixture {
        _dir: dir,
        db,
        grants: grants_path,
    }
}

fn grant(task_refs: &[&str], expires_at: u64) -> Value {
    json!({"grants": [{"subject_ref": SUBJECT, "client_id": CLIENT,
        "task_refs": task_refs, "expires_at": expires_at}]})
}

fn trust() -> Value {
    json!({"scheme": "oauth_resource", "issuer": "https://jaredlikes.com",
        "resource": "https://mcp.jaredlikes.com/intelligraph/mcp", "scope": REQUIRED_SCOPE,
        "client_id": CLIENT, "subject_ref": SUBJECT, "grant_version": "0:1", "expires_at": NOW + 60})
}

fn call(trust: Option<Value>, task_ref: &str, expected_revision: u64) -> DatasourceTask {
    let mut payload = json!({"action": "execute_tool", "tool_name": TOOL,
        "arguments": {"task_ref": task_ref, "expected_revision": expected_revision}});
    if let Some(trust) = trust {
        payload["trust"] = trust;
    }
    DatasourceTask::from_value(&payload).unwrap()
}

fn provider(f: &Fixture) -> TaskReadProvider {
    TaskReadProvider::new(GraphStore::new(f.db.clone()), Some(f.grants.clone())).with_clock(clock)
}

#[test]
fn descriptor_is_a_valid_read_only_advertisement() {
    let descriptor = task_read_descriptor();
    assert!(descriptor.read_only);
    assert_eq!((descriptor.name.as_str(), descriptor.version), (TOOL, 1));
    philotic_client::RunnerToolAdvertisement {
        protocol_version: 1,
        revision: 1,
        tools: vec![descriptor.clone()],
    }
    .validate()
    .unwrap();
    for bad in [
        json!({}),
        json!({"task_ref": "", "expected_revision": 1}),
        json!({"task_ref": "task:alpha", "expected_revision": 0}),
        json!({"task_ref": "task:alpha", "expected_revision": 1, "extra": true}),
    ] {
        assert!(descriptor.validate_arguments(&bad).is_err(), "{bad}");
    }
    assert!(
        descriptor
            .validate_arguments(&json!({"task_ref": "task:alpha", "expected_revision": 3}))
            .is_ok()
    );
    // The revision is a change count, not a freshness proof: reads need not pass it.
    assert!(
        descriptor
            .validate_arguments(&json!({"task_ref": "task:alpha"}))
            .is_ok()
    );
}

fn call_without_revision(trust: Option<Value>, task_ref: &str) -> DatasourceTask {
    let mut payload = json!({"action": "execute_tool", "tool_name": TOOL,
        "arguments": {"task_ref": task_ref}});
    if let Some(trust) = trust {
        payload["trust"] = trust;
    }
    DatasourceTask::from_value(&payload).unwrap()
}

#[test]
fn a_read_without_an_expected_revision_answers_the_current_count() {
    let f = fixture(grant(&["task:alpha"], NOW + 60));
    let p = provider(&f);
    assert_eq!(
        p.answer(&call_without_revision(Some(trust()), "task:alpha"))
            .unwrap(),
        json!({"id": "task:alpha", "revision": 3, "status": "open"})
    );
    // Without a grant it is the same single denial.
    assert_eq!(
        p.answer(&call_without_revision(Some(trust()), "task:beta"))
            .unwrap(),
        json!({"error": NOT_READABLE})
    );
    assert_eq!(
        p.answer(&call_without_revision(None, "task:alpha"))
            .unwrap(),
        json!({"error": NOT_READABLE})
    );
}

#[test]
fn granted_read_answers_exactly_id_revision_status() {
    let f = fixture(grant(&["task:alpha"], NOW + 60));
    let answer = provider(&f)
        .answer(&call(Some(trust()), "task:alpha", 3))
        .unwrap();
    assert_eq!(
        answer,
        json!({"id": "task:alpha", "revision": 3, "status": "open"})
    );
}

#[test]
fn missing_and_ungranted_tasks_answer_the_same() {
    let f = fixture(grant(&["task:alpha", "task:gone"], NOW + 60));
    let p = provider(&f);
    let missing = p.answer(&call(Some(trust()), "task:gone", 1)).unwrap();
    let ungranted = p.answer(&call(Some(trust()), "task:beta", 2)).unwrap();
    let not_a_task = fixture(grant(&["proposal:alpha"], NOW + 60));
    let wrong_kind = provider(&not_a_task)
        .answer(&call(Some(trust()), "proposal:alpha", 1))
        .unwrap();
    assert_eq!(missing, json!({"error": NOT_READABLE}));
    assert_eq!(ungranted, missing);
    assert_eq!(wrong_kind, missing);
}

#[test]
fn revision_conflict_only_after_the_grant() {
    let f = fixture(grant(&["task:alpha"], NOW + 60));
    let p = provider(&f);
    assert_eq!(
        p.answer(&call(Some(trust()), "task:alpha", 1)).unwrap(),
        json!({"error": REVISION_CONFLICT, "current_revision": 3})
    );
    // Not granted: no current_revision leaks, whatever revision is asked.
    assert_eq!(
        p.answer(&call(Some(trust()), "task:beta", 1)).unwrap(),
        json!({"error": NOT_READABLE})
    );
}

#[test]
fn only_a_hotel_attested_oauth_caller_is_admitted() {
    let f = fixture(grant(&["task:alpha"], NOW + 60));
    let p = provider(&f);
    let denied = json!({"error": NOT_READABLE});

    // No trust (a bearer caller), and trust smuggled inside arguments.
    assert_eq!(p.answer(&call(None, "task:alpha", 3)).unwrap(), denied);
    let forged = DatasourceTask::from_value(&json!({"tool_name": TOOL, "arguments": {
        "task_ref": "task:alpha", "expected_revision": 3, "trust": trust()}}))
    .unwrap();
    assert_eq!(forged.trust, None);
    // Unknown argument keys are refused before any read.
    assert!(p.answer(&forged).is_err());

    let mutate = |edit: fn(&mut Value)| {
        let mut t = trust();
        edit(&mut t);
        p.answer(&call(Some(t), "task:alpha", 3)).unwrap()
    };
    assert_eq!(mutate(|t| t["scheme"] = json!("bearer")), denied);
    assert_eq!(mutate(|t| t["scope"] = json!("memory:recall")), denied);
    assert_eq!(
        mutate(|t| t["scope"] = json!("intelligraph:task.read")),
        denied
    );
    assert_eq!(mutate(|t| t["expires_at"] = json!(NOW)), denied);
    assert_eq!(mutate(|t| t["subject_ref"] = json!("not-a-ref")), denied);
    assert_eq!(mutate(|t| t["client_id"] = json!("other_client")), denied);
    assert_eq!(
        mutate(|t| t["subject_ref"] = json!("ffffffffffffffffffffffffffffffff")),
        denied
    );
}

#[test]
fn grants_default_deny() {
    let expired = fixture(grant(&["task:alpha"], NOW));
    assert_eq!(
        provider(&expired)
            .answer(&call(Some(trust()), "task:alpha", 3))
            .unwrap(),
        json!({"error": NOT_READABLE})
    );

    let f = fixture(grant(&["task:alpha"], NOW + 60));
    let unset = TaskReadProvider::new(GraphStore::new(f.db.clone()), None).with_clock(clock);
    assert_eq!(
        unset.answer(&call(Some(trust()), "task:alpha", 3)).unwrap(),
        json!({"error": NOT_READABLE})
    );

    std::fs::write(&f.grants, "{\"grants\":[{\"subject_ref\":1}]}").unwrap();
    assert_eq!(
        provider(&f)
            .answer(&call(Some(trust()), "task:alpha", 3))
            .unwrap(),
        json!({"error": NOT_READABLE})
    );
}

#[test]
fn bad_arguments_are_contract_errors() {
    let f = fixture(grant(&["task:alpha"], NOW + 60));
    let task = DatasourceTask::from_value(&json!({"tool_name": TOOL,
        "arguments": {"task_ref": "task:alpha", "expected_revision": -1}}))
    .unwrap();
    let err = provider(&f).answer(&task).unwrap_err();
    assert!(format!("{err:#}").contains(CONTRACT_ERROR_MARKER));
}

#[test]
fn store_is_never_created_or_written() {
    let dir = tempfile::tempdir().unwrap();
    let absent = dir.path().join("absent.db");
    assert!(
        GraphStore::new(absent.clone())
            .read_task("task:alpha")
            .is_err()
    );
    assert!(!absent.exists(), "read-only open must not create a store");
}

#[tokio::test]
async fn provider_serves_only_ig_task_read() {
    let f = fixture(grant(&["task:alpha"], NOW + 60));
    let p = provider(&f);
    assert!(p.supports(&call(Some(trust()), "task:alpha", 3)));
    let other = DatasourceTask::from_value(&json!({"tool_name": "ig.task.write"})).unwrap();
    assert!(!p.supports(&other));
    assert!(p.invoke(&other).await.is_err());
    assert_eq!(
        p.invoke(&call(Some(trust()), "task:alpha", 3))
            .await
            .unwrap(),
        ProviderOutput::ResultSet(json!({"id": "task:alpha", "revision": 3, "status": "open"}))
    );
}
