//! Saving a memory under the real `memory:remember` scope, then losing it.
//!
//! The issuer is a stand-in whose grant the test can change between calls;
//! everything after it is the hotel's own path: introspection, binding, agent
//! roster, dispatch and delivery. The second test adds the real runner process
//! and a stand-in Muninn, so it can count what is stored.
use super::super::super::oauth_gate::{OAuthGate, OAuthIntrospector};
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MEMORY: &str = "https://mcp.example/memory/mcp";
const RECALL_SCOPE: &str = "memory:recall";
const SAVE_SCOPE: &str = "memory:remember";
const BOTH: &str = "memory:recall memory:remember";
const TOKEN: &str = "SYNTHETIC-MEMORY-BEARER";
const OWNER: &str = "synthetic-owner";

/// The Memory credential of an issuer that can take a grant back. `None` is a
/// revoked grant; otherwise the scopes it still holds.
struct Issuer {
    grant: std::sync::Mutex<Option<&'static str>>,
    asked: AtomicUsize,
}
impl Issuer {
    fn granting(scopes: &'static str) -> Arc<Self> {
        Arc::new(Self {
            grant: std::sync::Mutex::new(Some(scopes)),
            asked: AtomicUsize::new(0),
        })
    }
    fn set(&self, scopes: Option<&'static str>) {
        *self.grant.lock().unwrap() = scopes;
    }
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}
#[async_trait::async_trait]
impl OAuthIntrospector for Issuer {
    fn issuer(&self) -> &str {
        "https://issuer.example"
    }
    fn resource(&self) -> Option<&str> {
        Some(MEMORY)
    }
    async fn inspect(&self, token: &str) -> anyhow::Result<native_memory::oauth::Introspection> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let grant = *self.grant.lock().unwrap();
        let Some(scope) = grant.filter(|_| token == TOKEN) else {
            return Ok(serde_json::from_value(
                serde_json::json!({"active": false}),
            )?);
        };
        let now = unix_ts();
        Ok(serde_json::from_value(serde_json::json!({
            "active":true,"iss":"https://issuer.example","sub":OWNER,"client_id":"claude",
            "aud":MEMORY,"scope":scope,"iat":now-10,"exp":now+300,"grant_version":"0:1"
        }))?)
    }
}

fn memory_binding(scope: &str) -> serde_json::Value {
    serde_json::json!({"scheme":"oauth_resource","issuer":"https://issuer.example",
        "resource":MEMORY,"scope":scope,"allowed_clients":["claude"],
        "allowed_subjects":[OWNER],"client_agents":{"claude":["valentine","nora"]}})
}

/// A hotel serving recall and save, each bound to its own real scope.
async fn memory_hotel(issuer: &Arc<Issuer>) -> Fixture {
    let fixture = Fixture::with_gate(OAuthGate::with_inspectors(vec![issuer.clone()])).await;
    add_recall_tool(&fixture, memory_binding(RECALL_SCOPE));
    add_remember_tool(&fixture, memory_binding(SAVE_SCOPE));
    fixture
}

async fn call(membrane: &mut PhiloticClient, exposed: &str, arguments: serde_json::Value) -> bool {
    invoke(membrane, exposed, &arguments, "session-save", TOKEN).await
}

async fn save(membrane: &mut PhiloticClient, title: &str) -> bool {
    let arguments = serde_json::json!({"concept":title,"content":"Hymns","agent":"valentine"});
    call(membrane, "muninn.remember_personal", arguments).await
}

async fn recall(membrane: &mut PhiloticClient) -> bool {
    let arguments = serde_json::json!({"query":"synthetic","agent":"valentine"});
    call(membrane, "muninn.recall_personal", arguments).await
}

async fn save_is_listed(membrane: &mut PhiloticClient) -> bool {
    matches!(
        membrane
            .send_request(IpcRequest::GetRunnerTool {
                endpoint_id: "fixture".into(),
                tool_name: "muninn.remember_personal".into(),
                caller_id: String::new(),
                oauth_token: bearer(TOKEN),
            })
            .await
            .unwrap(),
        IpcResponse::Standard { ok: true, .. }
    )
}

#[tokio::test]
async fn a_save_is_refused_as_soon_as_its_scope_is_revoked() {
    let issuer = Issuer::granting(BOTH);
    let fixture = memory_hotel(&issuer).await;
    let mut saver = fixture
        .connect(
            "remember-fixture",
            "memory-remember-runner",
            vec!["muninn.remember".into()],
        )
        .await;
    assert!(advertise(&mut saver, remember_advertisement()).await);
    let mut reader = fixture
        .connect(
            "memory-fixture",
            "memory-recall-runner",
            vec!["muninn.recall".into()],
        )
        .await;
    assert!(advertise(&mut reader, recall_advertisement()).await);
    let mut membrane = fixture.membrane().await;

    // Granted: the runner gets the call once, vouched for under the save scope.
    assert!(save_is_listed(&mut membrane).await);
    assert!(save(&mut membrane, "granted").await);
    let task = received(&mut saver).await;
    assert_eq!(task["tool_name"], "muninn.remember");
    assert_eq!(task["trust"]["scope"], SAVE_SCOPE);
    assert_eq!(task["trust"]["resource"], MEMORY);
    assert_eq!(task["trust"]["agent"], "valentine");
    assert_eq!(
        task["arguments"],
        serde_json::json!({"concept":"granted","content":"Hymns"})
    );
    let text = task.to_string();
    assert!(!text.contains(TOKEN) && !text.contains(OWNER));

    // Revoked right after a successful lookup and save with the same token:
    // refused on the next call, asking the issuer again each time.
    assert!(save_is_listed(&mut membrane).await);
    issuer.set(None);
    for attempt in 0..3 {
        let asked = issuer.asked();
        assert!(!save(&mut membrane, "revoked").await, "attempt {attempt}");
        assert_eq!(issuer.asked(), asked + 1, "attempt {attempt}");
    }
    assert!(!save_is_listed(&mut membrane).await);
    assert!(!recall(&mut membrane).await, "the same token cannot recall");
    assert_nothing_received(&mut saver, "after revocation").await;
    assert_nothing_received(&mut reader, "after revocation").await;

    // Granted again: refused calls were not kept, so only the new one arrives.
    issuer.set(Some(BOTH));
    assert!(save(&mut membrane, "granted again").await);
    let task = received(&mut saver).await;
    assert_eq!(task["arguments"]["concept"], "granted again");

    // Only the save scope is taken away: recall goes on, saving does not.
    issuer.set(Some(RECALL_SCOPE));
    assert!(!save(&mut membrane, "recall only").await);
    assert!(!save_is_listed(&mut membrane).await);
    assert!(recall(&mut membrane).await);
    assert_eq!(received(&mut reader).await["trust"]["scope"], RECALL_SCOPE);
    assert_nothing_received(&mut saver, "with the recall scope alone").await;

    // No call, admitted or refused, left its text or its caller in a record.
    assert_no_ledger_entry(&fixture).await;
    assert!(session_payloads(&fixture, "session-save").is_empty());
}

/// Bodies a stand-in Muninn was asked to store, on loopback.
type Stored = Arc<std::sync::Mutex<Vec<serde_json::Value>>>;

async fn muninn() -> (String, Stored) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let stored = Stored::default();
    let log = stored.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
            let body = loop {
                let read = stream.read(&mut chunk).await.unwrap();
                assert!(read > 0, "request ended early");
                raw.extend_from_slice(&chunk[..read]);
                let Some(head) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
                    continue;
                };
                let length: usize = String::from_utf8_lossy(&raw[..head])
                    .to_ascii_lowercase()
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
                    .expect("content length");
                if raw.len() >= head + 4 + length {
                    break serde_json::from_slice(&raw[head + 4..head + 4 + length]).unwrap();
                }
            };
            let id = {
                let mut log = log.lock().unwrap();
                log.push(body);
                format!("engram-{}", log.len())
            };
            let reply = serde_json::json!({ "id": id }).to_string();
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
        }
    });
    (url, stored)
}

struct Runner(std::process::Child);
impl Drop for Runner {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The real save runner against this hotel. No credentials from outside: its
/// environment is cleared and its one key is synthetic.
fn save_runner(fixture: &Fixture, muninn: &str, dir: &std::path::Path) -> Runner {
    use std::os::unix::fs::PermissionsExt;
    let bin = std::env::var_os("PHILOTIC_TEST_BIN_DIR").expect("explicit test binaries");
    let bin = std::path::PathBuf::from(bin).join("memory-recall-runner");
    assert!(bin.is_absolute() && bin.is_file(), "{}", bin.display());
    let key = dir.join("key");
    std::fs::write(&key, "synthetic-write-key").unwrap();
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    let subject = blake3::hash(OWNER.as_bytes()).to_hex()[..32].to_owned();
    Runner(
        std::process::Command::new(bin)
            .env_clear()
            .current_dir(dir)
            .env("PHILOTIC_HOTEL_SOCKET", &fixture.socket)
            .env("PHILOTIC_NODE_ID", "fixture-node")
            .env("PHILOTIC_MEMORY_RUNNER_MODE", "remember")
            .env("PHILOTIC_MEMORY_RECALL_RUNNER_ID", "remember-fixture")
            .env("PHILOTIC_MEMORY_RECALL_MUNINN_URL", muninn)
            .env("PHILOTIC_MEMORY_RECALL_VAULT", "synthetic_vault")
            .env("PHILOTIC_MEMORY_RECALL_TOKEN_FILE", &key)
            .env("PHILOTIC_MEMORY_RECALL_SUBJECTS", subject)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("start the save runner"),
    )
}

#[tokio::test]
#[ignore = "needs a freshly built memory-recall-runner in PHILOTIC_TEST_BIN_DIR"]
async fn the_real_runner_stores_nothing_once_the_save_scope_is_revoked() {
    let issuer = Issuer::granting(BOTH);
    let fixture = memory_hotel(&issuer).await;
    let (url, stored) = muninn().await;
    let dir = tempfile::tempdir().unwrap();
    let _runner = save_runner(&fixture, &url, dir.path());
    let mut membrane = fixture.membrane().await;
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        while !save_is_listed(&mut membrane).await {
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("the runner publishes its tool");

    assert!(save(&mut membrane, "granted").await);
    let reply = received(&mut membrane).await.to_string();
    assert!(reply.contains("engram-1"), "{reply}");

    issuer.set(None);
    for _ in 0..3 {
        assert!(!save(&mut membrane, "revoked").await);
    }
    issuer.set(Some(RECALL_SCOPE));
    assert!(!save(&mut membrane, "recall only").await);

    // A fresh token cache entry holds the recall scope for up to 30 seconds,
    // so nothing can be saved again yet even though the grant is back.
    issuer.set(Some(BOTH));
    assert!(!save(&mut membrane, "too early").await);
    assert_nothing_received(&mut membrane, "a refused save has no result").await;

    let stored = stored.lock().unwrap();
    assert_eq!(stored.len(), 1, "{stored:?}");
    assert_eq!(stored[0]["vault"], "synthetic_vault");
    assert_eq!(stored[0]["concept"], "granted");
    assert_eq!(stored[0]["metadata"]["client_id"], "claude");
    assert_eq!(stored[0]["metadata"]["agent"], "valentine");
}
