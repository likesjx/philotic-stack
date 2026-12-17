use super::*;
use serde_json::json;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) const SUBJECT: &str = "0123456789abcdef0123456789abcdef";
pub(crate) const OTHER: &str = "fedcba9876543210fedcba9876543210";
const CLIENT: &str = "claude_muninn_recall_v1";
pub(crate) const NOW: u64 = 1_000;

pub(crate) fn clock() -> u64 {
    NOW
}

fn trust() -> Value {
    json!({"scheme": "oauth_resource", "issuer": "https://www.jaredlikes.com",
        "resource": "https://mcp.jaredlikes.com/memory/mcp", "scope": REQUIRED_SCOPE,
        "client_id": CLIENT, "subject_ref": SUBJECT, "expires_at": NOW + 60})
}

fn call(trust: Option<Value>, arguments: Value) -> DatasourceTask {
    let mut payload = json!({"action": "execute_tool", "tool_name": TOOL, "arguments": arguments});
    if let Some(trust) = trust {
        payload["trust"] = trust;
    }
    DatasourceTask::from_value(&payload).unwrap()
}

/// What the fake Muninn saw: the request line, the auth header and the body.
pub(crate) type Seen = Arc<Mutex<Vec<(String, String, Value)>>>;

/// A one-route fake Muninn on loopback answering `/api/activate` with `reply`
/// and `status`.
pub(crate) async fn fake_muninn(status: u16, reply: Value) -> (String, Seen) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let seen: Seen = Arc::default();
    let log = seen.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            // Read headers, then exactly Content-Length body bytes.
            let (head, body) = loop {
                let n = stream.read(&mut buf).await.unwrap();
                raw.extend_from_slice(&buf[..n]);
                if let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&raw[..end]).to_string();
                    let length: usize = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse().unwrap())
                        })
                        .unwrap_or(0);
                    while raw.len() < end + 4 + length {
                        let n = stream.read(&mut buf).await.unwrap();
                        raw.extend_from_slice(&buf[..n]);
                    }
                    break (head, raw[end + 4..end + 4 + length].to_vec());
                }
            };
            let line = head.lines().next().unwrap_or_default().to_string();
            let auth = head
                .lines()
                .find_map(|l| {
                    l.to_ascii_lowercase()
                        .starts_with("authorization:")
                        .then(|| l[14..].trim().to_string())
                })
                .unwrap_or_default();
            log.lock().unwrap().push((
                line,
                auth,
                serde_json::from_slice(&body).unwrap_or(Value::Null),
            ));
            let text = reply.to_string();
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (format!("http://{addr}"), seen)
}

fn provider(base_url: String, subjects: &[&str]) -> RecallProvider {
    RecallProvider::new(RecallConfig {
        base_url,
        vault: "default".into(),
        token: zeroize::Zeroizing::new("muninn-token".into()),
        subjects: subjects.iter().map(|s| s.to_string()).collect(),
        agent_tokens: Default::default(),
    })
    .unwrap()
    .with_clock(clock)
}

/// A self-mode runner holding keys for `valentine` and `nora` only.
fn self_provider(base_url: String) -> RecallProvider {
    RecallProvider::new(RecallConfig {
        base_url,
        vault: "self_agent".into(),
        token: zeroize::Zeroizing::new(String::new()),
        subjects: vec![SUBJECT.into()],
        agent_tokens: [("valentine", "valentine-key"), ("nora", "nora-key")]
            .into_iter()
            .map(|(a, k)| (a.to_string(), zeroize::Zeroizing::new(k.to_string())))
            .collect(),
    })
    .unwrap()
    .with_clock(clock)
}

fn agent_trust(agent: &str) -> Value {
    let mut t = trust();
    t["agent"] = json!(agent);
    t
}

fn activations() -> Value {
    json!({"total_found": 3, "activations": [
        {"id": "e1", "concept": "Taipei trip", "content": "Flight on the 20th",
            "tags": ["travel"], "confidence": 0.9, "score": 1.0, "vault": "secret-internal",
            "relevance_band": "strong", "metadata": {"source": "private"}},
        {"id": "e2", "concept": "Piano", "content": "x".repeat(5000), "tags": [],
            "confidence": 7.0},
        {"id": "e3", "concept": "Third", "content": "c", "confidence": 0.1}
    ]})
}

#[test]
fn descriptor_is_a_valid_read_only_advertisement() {
    let descriptor = recall_descriptor();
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
        json!({"query": ""}),
        json!({"query": "q", "limit": 0}),
        json!({"query": "q", "limit": 21}),
        json!({"query": "q", "vault": "other"}),
        json!({"query": "x".repeat(501)}),
    ] {
        assert!(descriptor.validate_arguments(&bad).is_err(), "{bad}");
    }
    assert!(
        descriptor
            .validate_arguments(&json!({"query": "trip"}))
            .is_ok()
    );
    assert!(
        descriptor
            .validate_arguments(&json!({"query": "trip", "limit": 20}))
            .is_ok()
    );
}

#[tokio::test]
async fn an_allowed_caller_gets_only_the_fixed_shape_from_the_configured_vault() {
    let (url, seen) = fake_muninn(200, activations()).await;
    let answer = provider(url, &[SUBJECT])
        .answer(&call(Some(trust()), json!({"query": "trip", "limit": 2})))
        .await
        .unwrap();
    assert_eq!(answer["total_found"], 3);
    let memories = answer["memories"].as_array().unwrap();
    assert_eq!(memories.len(), 2, "limit caps the answer");
    assert_eq!(
        memories[0],
        json!({"id": "e1", "concept": "Taipei trip", "content": "Flight on the 20th",
            "tags": ["travel"], "confidence": 0.9_f64})
    );
    assert_eq!(
        memories[1]["content"].as_str().unwrap().chars().count(),
        4000
    );
    assert_eq!(memories[1]["confidence"], 1.0);

    let seen = seen.lock().unwrap();
    let (line, auth, body) = &seen[0];
    assert!(line.starts_with("POST /api/activate "), "{line}");
    assert_eq!(auth, "Bearer muninn-token");
    assert_eq!(
        body,
        &json!({"vault": "default", "context": ["trip"], "max_results": 2})
    );
}

#[tokio::test]
async fn every_refused_caller_gets_one_answer_and_muninn_is_never_asked() {
    let (url, seen) = fake_muninn(200, activations()).await;
    let expired = {
        let mut t = trust();
        t["expires_at"] = json!(NOW);
        t
    };
    let wrong_scope = {
        let mut t = trust();
        t["scope"] = json!("ig:task.read");
        t
    };
    let bearer = {
        let mut t = trust();
        t["scheme"] = json!("bearer");
        t
    };
    let other = {
        let mut t = trust();
        t["subject_ref"] = json!(OTHER);
        t
    };
    let args = json!({"query": "trip"});
    for (case, trust, subjects) in [
        ("no trust", None, vec![SUBJECT]),
        ("expired", Some(expired), vec![SUBJECT]),
        ("wrong scope", Some(wrong_scope), vec![SUBJECT]),
        ("not oauth", Some(bearer), vec![SUBJECT]),
        ("not on allowlist", Some(other), vec![SUBJECT]),
        ("empty allowlist", Some(trust()), vec![]),
    ] {
        let answer = provider(url.clone(), &subjects)
            .answer(&call(trust, args.clone()))
            .await
            .unwrap();
        assert_eq!(answer, json!({"error": NOT_PERMITTED}), "{case}");
    }
    assert!(seen.lock().unwrap().is_empty(), "Muninn was asked");
}

#[tokio::test]
async fn trust_inside_arguments_is_never_read() {
    let (url, seen) = fake_muninn(200, activations()).await;
    let answer = provider(url, &[SUBJECT])
        .answer(&call(None, json!({"query": "trip", "trust": trust()})))
        .await;
    assert!(
        answer.is_err(),
        "unknown argument refused before anything else"
    );
    assert!(seen.lock().unwrap().is_empty());
}

#[tokio::test]
async fn any_muninn_failure_is_one_answer_without_muninn_text() {
    for (status, reply) in [
        (
            401,
            json!({"error": "token rejected for vault default at 127.0.0.1"}),
        ),
        (500, json!({"error": "boom"})),
        (200, json!({"unexpected": true})),
    ] {
        let (url, _) = fake_muninn(status, reply).await;
        let answer = provider(url, &[SUBJECT])
            .answer(&call(Some(trust()), json!({"query": "trip"})))
            .await
            .unwrap();
        assert_eq!(answer, json!({"error": RECALL_UNAVAILABLE}), "{status}");
    }
    // Nothing listening at all.
    let answer = provider("http://127.0.0.1:9".into(), &[SUBJECT])
        .answer(&call(Some(trust()), json!({"query": "trip"})))
        .await
        .unwrap();
    assert_eq!(answer, json!({"error": RECALL_UNAVAILABLE}));
}

#[test]
fn config_refuses_anything_but_loopback_http_and_plain_vault_names() {
    for good in [
        "http://127.0.0.1:8475",
        "http://127.0.0.1:8475/",
        "http://[::1]:8475",
    ] {
        assert!(valid_base_url(good), "{good}");
    }
    for bad in [
        "https://127.0.0.1:8475",
        "http://10.0.0.5:8475",
        "http://127.0.0.1:8475/api",
        "http://user@127.0.0.1:8475",
        "http://127.0.0.1",
        "http://localhost:8475",
        "http://mcp.jaredlikes.com:80",
    ] {
        assert!(!valid_base_url(bad), "{bad}");
    }
    assert!(valid_vault("default") && valid_vault("user_jared"));
    assert!(!valid_vault("") && !valid_vault("Default") && !valid_vault("a/b"));
    assert!(parse_subjects("").unwrap().is_empty());
    assert_eq!(
        parse_subjects(&format!(" {SUBJECT} ,")).unwrap(),
        vec![SUBJECT.to_string()]
    );
    assert!(parse_subjects(&format!("{SUBJECT},nothex")).is_err());
}

#[test]
fn the_token_file_must_be_private() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("token");
    std::fs::write(&path, "secret-token\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(read_private_token(&path).is_err(), "group/other readable");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(read_private_token(&path).unwrap().as_str(), "secret-token");
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(read_private_token(&link).is_err(), "symlink");
    assert!(read_private_token(Path::new("relative")).is_err());
}

#[test]
fn config_debug_never_prints_the_token() {
    let config = RecallConfig {
        base_url: "http://127.0.0.1:8475".into(),
        vault: "default".into(),
        token: zeroize::Zeroizing::new("do-not-print".into()),
        subjects: vec![SUBJECT.into()],
        agent_tokens: [(
            "valentine".to_string(),
            zeroize::Zeroizing::new("agent-secret".to_string()),
        )]
        .into_iter()
        .collect(),
    };
    let text = format!("{config:?}");
    assert!(!text.contains("agent-secret"), "{text}");
    assert!(
        !text.contains("do-not-print") && !text.contains(SUBJECT),
        "{text}"
    );
}

#[tokio::test]
async fn self_mode_reads_only_the_attested_agents_own_vault() {
    let (url, seen) = fake_muninn(200, activations()).await;
    let runner = self_provider(url);
    for (agent, key) in [("valentine", "valentine-key"), ("nora", "nora-key")] {
        let answer = runner
            .answer(&call(Some(agent_trust(agent)), json!({"query": "trip"})))
            .await
            .unwrap();
        assert_eq!(answer["total_found"], 3, "{agent}");
        let seen = seen.lock().unwrap();
        let (_, auth, body) = seen.last().unwrap();
        assert_eq!(auth, &format!("Bearer {key}"));
        assert_eq!(body["vault"], format!("self_agent-{agent}"));
    }
}

#[tokio::test]
async fn self_mode_refuses_callers_without_a_held_agent() {
    let (url, seen) = fake_muninn(200, activations()).await;
    let runner = self_provider(url);
    let malformed = {
        let mut t = trust();
        t["agent"] = json!("Valentine");
        t
    };
    let not_text = {
        let mut t = trust();
        t["agent"] = json!(7);
        t
    };
    for (case, trust) in [
        ("no agent", trust()),
        ("agent without a key here", agent_trust("priti")),
        ("malformed agent", malformed),
        ("agent not text", not_text),
    ] {
        let answer = runner
            .answer(&call(Some(trust), json!({"query": "trip"})))
            .await
            .unwrap();
        assert_eq!(answer, json!({"error": NOT_PERMITTED}), "{case}");
    }
    // The agent named in the arguments is never read: it is not even allowed.
    assert!(
        runner
            .answer(&call(
                Some(trust()),
                json!({"query": "trip", "agent": "valentine"})
            ))
            .await
            .is_err()
    );
    assert!(seen.lock().unwrap().is_empty(), "Muninn was asked");
}

#[tokio::test]
async fn a_fixed_vault_runner_ignores_the_agent_but_refuses_a_malformed_one() {
    let (url, seen) = fake_muninn(200, activations()).await;
    let runner = provider(url, &[SUBJECT]);
    let answer = runner
        .answer(&call(Some(agent_trust("priti")), json!({"query": "trip"})))
        .await
        .unwrap();
    assert_eq!(answer["total_found"], 3);
    assert_eq!(seen.lock().unwrap()[0].2["vault"], "default");
    let mut bad = trust();
    bad["agent"] = json!("");
    let answer = runner
        .answer(&call(Some(bad), json!({"query": "trip"})))
        .await
        .unwrap();
    assert_eq!(answer, json!({"error": NOT_PERMITTED}));
}

#[test]
fn agent_vault_map_parses_private_files_and_refuses_bad_entries() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let key = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        path.display().to_string()
    };
    let v = key("v", "v-key\n");
    let n = key("n", "n-key");
    assert!(parse_agent_tokens("").unwrap().is_empty());
    let map = parse_agent_tokens(&format!(" valentine={v} , nora={n},")).unwrap();
    assert_eq!(map["valentine"].as_str(), "v-key");
    assert_eq!(map["nora"].as_str(), "n-key");
    for bad in [
        "valentine".to_string(),
        format!("Valentine={v}"),
        format!("9lives={v}"),
        format!("valentine={v},valentine={n}"),
        "valentine=relative/path".to_string(),
        format!("{}={v}", "a".repeat(49)),
    ] {
        assert!(parse_agent_tokens(&bad).is_err(), "{bad}");
    }
    assert!(valid_agent("valentine") && valid_agent("agent-7_b"));
    assert_eq!(self_vault("nora"), "self_agent-nora");
    assert!(valid_vault(&self_vault(&"a".repeat(48))));
}
