use super::*;
use crate::tests::{NOW, OTHER, SUBJECT, clock, fake_muninn};
use serde_json::json;

const CLIENT: &str = "claude_muninn_recall_v1";

fn trust() -> Value {
    json!({"scheme": "oauth_resource", "issuer": "https://www.jaredlikes.com",
        "resource": "https://mcp.jaredlikes.com/memory/mcp", "scope": REQUIRED_SCOPE,
        "client_id": CLIENT, "subject_ref": SUBJECT, "expires_at": NOW + 60, "agent": "valentine"})
}

fn call(trust: Option<Value>, arguments: Value) -> DatasourceTask {
    let mut payload = json!({"action": "execute_tool", "tool_name": TOOL, "arguments": arguments});
    if let Some(trust) = trust {
        payload["trust"] = trust;
    }
    DatasourceTask::from_value(&payload).unwrap()
}

fn config(base_url: String) -> RecallConfig {
    RecallConfig {
        base_url,
        vault: "user_likesjx".into(),
        token: zeroize::Zeroizing::new("write-key".into()),
        subjects: vec![SUBJECT.into()],
        agent_tokens: Default::default(),
    }
}

fn provider(base_url: String) -> RememberProvider {
    RememberProvider::new(config(base_url))
        .unwrap()
        .with_clock(clock)
}

fn practice() -> Value {
    json!({"concept": "Organ practice 2026-12-16", "content": "Hymns 1-3, 40 minutes.",
        "tags": "practice, organ"})
}

#[test]
fn descriptor_is_a_write_tool_with_a_closed_contract() {
    let descriptor = remember_descriptor();
    assert!(!descriptor.read_only);
    assert_eq!((descriptor.name.as_str(), descriptor.version), (TOOL, 1));
    assert!(descriptor.validate_arguments(&practice()).is_ok());
    for bad in [
        json!({"concept": "x"}),
        json!({"concept": "", "content": "c"}),
        json!({"concept": "c", "content": "c", "vault": "default"}),
        json!({"concept": "c", "content": "c", "tags": ["practice"]}),
        json!({"concept": "c", "content": "c", "tags": "x".repeat(301)}),
        json!({"concept": "x".repeat(201), "content": "c"}),
    ] {
        assert!(descriptor.validate_arguments(&bad).is_err(), "{bad}");
    }
}

#[tokio::test]
async fn an_allowed_caller_writes_once_to_the_fixed_vault_with_provenance() {
    let (url, seen) = fake_muninn(200, json!({"id": "eng-1"})).await;
    let answer = provider(url)
        .answer(&call(Some(trust()), practice()))
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({"id": "eng-1", "stored": true, "duplicate": false})
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (line, auth, body) = &seen[0];
    assert!(line.starts_with("POST /api/engrams "), "{line}");
    assert_eq!(auth, "Bearer write-key");
    assert_eq!(body["vault"], "user_likesjx");
    assert_eq!(body["concept"], "Organ practice 2026-12-16");
    assert_eq!(body["tags"], json!(["practice", "organ", SOURCE_TAG]));
    assert_eq!(
        body["metadata"],
        json!({"source": "memory-mcp", "client_id": CLIENT, "agent": "valentine",
            "written_at": NOW})
    );
    assert!(
        body.get("idempotent_id").is_none(),
        "repeated titles must not collapse"
    );
}

#[tokio::test]
async fn refused_callers_and_bad_arguments_never_reach_muninn() {
    let (url, seen) = fake_muninn(200, json!({"id": "eng-1"})).await;
    let runner = provider(url);
    let with = |key: &str, value: Value| {
        let mut t = trust();
        t[key] = value;
        t
    };
    for (case, trust) in [
        ("no trust", None),
        ("recall scope", Some(with("scope", json!("memory:recall")))),
        ("expired", Some(with("expires_at", json!(NOW)))),
        ("not on allowlist", Some(with("subject_ref", json!(OTHER)))),
        ("malformed agent", Some(with("agent", json!("Valentine")))),
        (
            "no attested agent",
            Some({
                let mut t = trust();
                t.as_object_mut().unwrap().remove("agent");
                t
            }),
        ),
    ] {
        let answer = runner.answer(&call(trust, practice())).await.unwrap();
        assert_eq!(answer, json!({"error": NOT_PERMITTED}), "{case}");
    }
    for bad in [
        json!({"concept": "c", "content": "c", "vault": "default"}),
        json!({"concept": "c", "content": "c", "tags": "Upper"}),
        json!({"concept": "c", "content": "c", "tags": SOURCE_TAG}),
        json!({"concept": "c", "content": "c", "tags": "a, a"}),
        json!({"concept": "c", "content": "c", "tags": "a,,b"}),
        json!({"concept": "c", "content": "c", "tags": "a,b,c,d,e,f,g,h,i"}),
        json!({"concept": "c", "content": "c", "tags": ["a"]}),
        json!({"concept": "line\nbreak", "content": "c"}),
        json!({"concept": "   ", "content": "c"}),
    ] {
        assert!(
            runner
                .answer(&call(Some(trust()), bad.clone()))
                .await
                .is_err(),
            "{bad}"
        );
    }
    assert!(seen.lock().unwrap().is_empty(), "Muninn was asked");
}

#[tokio::test]
async fn writes_past_the_minute_budget_are_refused() {
    let (url, seen) = fake_muninn(200, json!({"id": "eng-1"})).await;
    let runner = provider(url);
    for _ in 0..WRITES_PER_MINUTE {
        let answer = runner
            .answer(&call(Some(trust()), practice()))
            .await
            .unwrap();
        assert_eq!(answer["stored"], true);
    }
    let answer = runner
        .answer(&call(Some(trust()), practice()))
        .await
        .unwrap();
    assert_eq!(answer, json!({"error": RATE_LIMITED}));
    assert_eq!(seen.lock().unwrap().len(), WRITES_PER_MINUTE);
}

#[tokio::test]
async fn a_duplicate_is_reported_and_failures_are_one_answer() {
    let (url, _) = fake_muninn(200, json!({"id": "eng-1", "hint": "duplicate_content"})).await;
    let answer = provider(url)
        .answer(&call(Some(trust()), practice()))
        .await
        .unwrap();
    assert_eq!(answer["duplicate"], true);
    for (status, reply) in [
        (401, json!({"error": "key rejected for vault user_likesjx"})),
        (200, json!({"unexpected": true})),
        (200, json!({"id": ""})),
    ] {
        let (url, _) = fake_muninn(status, reply).await;
        let answer = provider(url)
            .answer(&call(Some(trust()), practice()))
            .await
            .unwrap();
        assert_eq!(answer, json!({"error": REMEMBER_UNAVAILABLE}), "{status}");
    }
}

#[test]
fn a_remember_runner_refuses_off_host_muninn_and_bad_agents() {
    assert!(RememberProvider::new(config("http://10.0.0.5:8475".into())).is_err());
    let mut bad = config("http://127.0.0.1:8475".into());
    bad.agent_tokens = [(
        "Valentine".to_string(),
        zeroize::Zeroizing::new("k".to_string()),
    )]
    .into_iter()
    .collect();
    assert!(RememberProvider::new(bad).is_err());
}

fn self_mode(base_url: String) -> RememberProvider {
    let mut config = config(base_url);
    config.vault = "self_agent".into();
    config.token = zeroize::Zeroizing::new(String::new());
    config.agent_tokens = [("valentine", "valentine-key"), ("nora", "nora-key")]
        .into_iter()
        .map(|(agent, key)| (agent.to_string(), zeroize::Zeroizing::new(key.to_string())))
        .collect();
    RememberProvider::new(config).unwrap().with_clock(clock)
}

#[tokio::test]
async fn self_mode_writes_only_to_the_callers_own_vault_with_its_own_key() {
    let (url, seen) = fake_muninn(200, json!({"id": "eng-2"})).await;
    let runner = self_mode(url);
    assert_eq!(runner.tool_descriptors(), vec![remember_own_descriptor()]);
    let answer = runner
        .answer(&call(Some(trust()), practice()))
        .await
        .unwrap();
    assert_eq!(
        answer,
        json!({"id": "eng-2", "stored": true, "duplicate": false})
    );
    let mut nora = trust();
    nora["agent"] = json!("nora");
    runner.answer(&call(Some(nora), practice())).await.unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0].1, "Bearer valentine-key");
    assert_eq!(seen[0].2["vault"], "self_agent-valentine");
    assert_eq!(seen[0].2["metadata"]["agent"], "valentine");
    assert_eq!(seen[1].1, "Bearer nora-key");
    assert_eq!(seen[1].2["vault"], "self_agent-nora");
}

#[tokio::test]
async fn self_mode_refuses_an_agent_without_a_vault() {
    let (url, seen) = fake_muninn(200, json!({"id": "eng-3"})).await;
    let mut theo = trust();
    theo["agent"] = json!("theo");
    let answer = self_mode(url)
        .answer(&call(Some(theo), practice()))
        .await
        .unwrap();
    assert_eq!(answer, json!({"error": NOT_PERMITTED}));
    assert!(seen.lock().unwrap().is_empty(), "Muninn was asked");
}
