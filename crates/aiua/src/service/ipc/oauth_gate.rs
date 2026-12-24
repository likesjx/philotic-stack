//! Hotel-side token introspection for `oauth_resource` endpoint tools.
//!
//! The membrane forwards the caller's bearer token over the local hotel
//! socket and never holds the introspection secret, so only the hotel can
//! attest who is calling. The attested principal is then admitted against
//! the tool's exact binding (`McpOAuthResource::admit`).
//!
//! The issuer binds each introspection credential to its own resources and
//! answers `active: false` for any other audience. A hotel that serves more
//! than one resource (IntelliGraph and Memory) therefore holds one credential
//! per resource and asks each in turn; a credential pinned to a resource is
//! also checked here, so an answer for another audience is never accepted
//! through it.
use ansible_mesh_core::mcp_route::McpOAuthPrincipal;
use anyhow::{Result, anyhow, ensure};
use native_memory::oauth::Introspection;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

/// Longest a positive introspection result is reused. Revocation at the
/// issuer takes effect within this window.
const CACHE_SECS: u64 = 30;
const CACHE_MAX: usize = 1024;

#[async_trait::async_trait]
pub trait OAuthIntrospector: Send + Sync {
    /// The issuer this introspector speaks for. A principal naming any other
    /// issuer is refused.
    fn issuer(&self) -> &str;
    /// The one audience this credential may vouch for, when pinned.
    fn resource(&self) -> Option<&str> {
        None
    }
    async fn inspect(&self, token: &str) -> Result<Introspection>;
}

/// Private hotel config: one credential
/// `{"issuer", "client_id", "secret_file", "ca_file"?, "resource"?}`, or a
/// list of up to four of them for one issuer. Each secret file holds only
/// that credential's introspection client secret. `resource`, when set, pins
/// the credential to that one audience.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    issuer: String,
    client_id: String,
    secret_file: PathBuf,
    #[serde(default)]
    ca_file: Option<PathBuf>,
    #[serde(default)]
    resource: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum Configs {
    One(Config),
    Many(Vec<Config>),
}

const MAX_CREDENTIALS: usize = 4;

struct HttpIntrospector {
    client: reqwest::Client,
    issuer: String,
    url: String,
    client_id: String,
    secret: zeroize::Zeroizing<String>,
    resource: Option<String>,
}

#[async_trait::async_trait]
impl OAuthIntrospector for HttpIntrospector {
    fn issuer(&self) -> &str {
        &self.issuer
    }
    fn resource(&self) -> Option<&str> {
        self.resource.as_deref()
    }
    async fn inspect(&self, token: &str) -> Result<Introspection> {
        let mut response = self
            .client
            .post(&self.url)
            .basic_auth(&self.client_id, Some(self.secret.as_str()))
            .form(&[("token", token)])
            .send()
            .await
            .map_err(|_| anyhow!("issuer unavailable"))?;
        ensure!(response.status().is_success(), "issuer denied");
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| anyhow!("issuer unavailable"))?
        {
            ensure!(
                bytes.len() + chunk.len() <= 16384,
                "oversized issuer response"
            );
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(|_| anyhow!("invalid issuer response"))
    }
}

/// Load the introspection credentials from a private (0600, owner-only) file.
pub fn load(path: &Path) -> Result<Arc<OAuthGate>> {
    use crate::service::native_authority::runtime::private;
    let configs = match serde_json::from_slice::<Configs>(&private(path)?)? {
        Configs::One(config) => vec![config],
        Configs::Many(configs) => configs,
    };
    ensure!(
        !configs.is_empty() && configs.len() <= MAX_CREDENTIALS,
        "between one and four introspection credentials"
    );
    let mut inspectors: Vec<Arc<dyn OAuthIntrospector>> = Vec::new();
    for c in configs {
        ensure!(
            inspectors.iter().all(|i| i.issuer() == c.issuer),
            "every introspection credential must name the same issuer"
        );
        ensure!(
            c.resource.is_some() || inspectors.is_empty(),
            "with more than one credential, each must be pinned to its resource"
        );
        inspectors.push(introspector(c)?);
    }
    if inspectors.len() > 1 {
        ensure!(
            inspectors.iter().all(|i| i.resource().is_some()),
            "with more than one credential, each must be pinned to its resource"
        );
        let mut resources: Vec<&str> = inspectors.iter().filter_map(|i| i.resource()).collect();
        resources.sort_unstable();
        resources.dedup();
        ensure!(
            resources.len() == inspectors.len(),
            "each resource may have only one introspection credential"
        );
    }
    Ok(Arc::new(OAuthGate::with_inspectors(inspectors)))
}

fn introspector(c: Config) -> Result<Arc<dyn OAuthIntrospector>> {
    use crate::service::native_authority::runtime::private;
    let issuer = reqwest::Url::parse(&c.issuer)?;
    ensure!(
        issuer.scheme() == "https"
            && issuer.host_str().is_some()
            && issuer.username().is_empty()
            && issuer.password().is_none()
            && issuer.path() == "/"
            && issuer.query().is_none()
            && issuer.fragment().is_none()
            && !c.issuer.ends_with('/'),
        "invalid issuer URL"
    );
    ensure!(
        !c.client_id.is_empty() && c.client_id.len() <= 256,
        "invalid introspection client"
    );
    if let Some(resource) = &c.resource {
        let url = reqwest::Url::parse(resource)?;
        ensure!(
            url.scheme() == "https"
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none(),
            "invalid pinned resource"
        );
    }
    let secret = String::from_utf8(private(&c.secret_file)?)?;
    let secret = secret.trim_end_matches('\n').to_string();
    ensure!(
        secret.len() >= 32 && secret.len() <= 4096 && !secret.chars().any(char::is_control),
        "invalid introspection secret"
    );
    let mut client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(std::time::Duration::from_secs(2));
    if let Some(path) = &c.ca_file {
        client = client.add_root_certificate(reqwest::Certificate::from_pem(&private(path)?)?);
    }
    Ok(Arc::new(HttpIntrospector {
        client: client.build()?,
        url: format!("{}/oauth/introspect", c.issuer),
        issuer: c.issuer,
        client_id: c.client_id,
        secret: zeroize::Zeroizing::new(secret),
        resource: c.resource,
    }))
}

/// Map an active introspection result onto a principal. Every authority
/// field must be present; nothing is defaulted.
fn principal_from(i: Introspection, issuer: &str) -> Result<McpOAuthPrincipal> {
    ensure!(i.active, "token inactive");
    let missing = || anyhow!("incomplete introspection");
    let principal = McpOAuthPrincipal {
        iss: i.iss.ok_or_else(missing)?,
        sub: i.sub.ok_or_else(missing)?,
        client_id: i.client_id.ok_or_else(missing)?,
        aud: i.aud.ok_or_else(missing)?,
        scope: i
            .scope
            .ok_or_else(missing)?
            .split_ascii_whitespace()
            .map(str::to_string)
            .collect(),
        iat: i.iat.ok_or_else(missing)?,
        exp: i.exp.ok_or_else(missing)?,
        grant_version: i.grant_version,
    };
    ensure!(principal.iss == issuer, "issuer mismatch");
    Ok(principal)
}

/// Introspects bearer tokens for `oauth_resource` tools, with a short cache
/// keyed by the token's hash so one call (discovery, then dispatch) costs one
/// issuer round trip. The token itself is never stored or logged.
pub struct OAuthGate {
    inspectors: Vec<Arc<dyn OAuthIntrospector>>,
    cache: Mutex<HashMap<[u8; 32], (McpOAuthPrincipal, u64)>>,
}

fn is_memory_save(principal: &McpOAuthPrincipal) -> bool {
    principal
        .scope
        .iter()
        .any(|scope| scope == "memory:remember")
}

impl OAuthGate {
    pub fn new(inspector: Arc<dyn OAuthIntrospector>) -> Self {
        Self::with_inspectors(vec![inspector])
    }

    /// One credential per resource, asked in order until one vouches.
    pub fn with_inspectors(inspectors: Vec<Arc<dyn OAuthIntrospector>>) -> Self {
        Self {
            inspectors,
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// The first credential that vouches for the token, within its own pin.
    async fn vouch(&self, token: &str) -> Result<McpOAuthPrincipal> {
        for inspector in &self.inspectors {
            let Ok(introspection) = inspector.inspect(token).await else {
                continue;
            };
            let Ok(principal) = principal_from(introspection, inspector.issuer()) else {
                continue;
            };
            if inspector
                .resource()
                .is_some_and(|resource| principal.aud != resource)
            {
                continue;
            }
            return Ok(principal);
        }
        Err(anyhow!("token not admitted"))
    }

    pub async fn principal(&self, token: &str, now: u64) -> Result<McpOAuthPrincipal> {
        ensure!(
            !token.is_empty() && token.len() <= 4096,
            "invalid bearer token"
        );
        let key = *blake3::hash(token.as_bytes()).as_bytes();
        if let Some((principal, until)) = self.cache.lock().await.get(&key) {
            if now < *until && !is_memory_save(principal) {
                return Ok(principal.clone());
            }
        }
        let principal = self.vouch(token).await?;
        ensure!(principal.exp > now, "token expired");
        // Save authority must be fresh for every Hotel admission/dispatch,
        // including after a prior descriptor lookup. Recall-only stays cached.
        if is_memory_save(&principal) {
            return Ok(principal);
        }
        let until = principal.exp.min(now + CACHE_SECS);
        let mut cache = self.cache.lock().await;
        if cache.len() >= CACHE_MAX {
            cache.retain(|_, (_, until)| now < *until);
            if cache.len() >= CACHE_MAX {
                cache.clear();
            }
        }
        cache.insert(key, (principal.clone(), until));
        Ok(principal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Fake {
        calls: AtomicUsize,
        reply: serde_json::Value,
        resource: Option<&'static str>,
    }
    #[async_trait::async_trait]
    impl OAuthIntrospector for Fake {
        fn issuer(&self) -> &str {
            "https://issuer.example"
        }
        fn resource(&self) -> Option<&str> {
            self.resource
        }
        async fn inspect(&self, _token: &str) -> Result<Introspection> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(serde_json::from_value(self.reply.clone())?)
        }
    }
    fn gate(reply: serde_json::Value) -> (OAuthGate, Arc<Fake>) {
        let fake = Arc::new(Fake {
            calls: AtomicUsize::new(0),
            reply,
            resource: None,
        });
        (OAuthGate::new(fake.clone()), fake)
    }
    fn pinned(reply: serde_json::Value, resource: &'static str) -> Arc<Fake> {
        Arc::new(Fake {
            calls: AtomicUsize::new(0),
            reply,
            resource: Some(resource),
        })
    }
    const IG: &str = "https://mcp.example/intelligraph/mcp";
    const MEMORY: &str = "https://mcp.example/memory/mcp";
    fn memory_active() -> serde_json::Value {
        let mut reply = active();
        reply["aud"] = serde_json::json!(MEMORY);
        reply["scope"] = serde_json::json!("memory:recall");
        reply
    }

    #[tokio::test]
    async fn each_credential_vouches_only_for_its_own_resource() {
        // The IG credential sees an IG token; the Memory credential, asked
        // second, sees a Memory token. Each issuer answer is for its own aud.
        let ig = pinned(serde_json::json!({"active": false}), IG);
        let memory = pinned(memory_active(), MEMORY);
        let gate = OAuthGate::with_inspectors(vec![ig.clone(), memory.clone()]);
        let p = gate.principal("memory-token", 500).await.unwrap();
        assert_eq!(
            (p.aud.as_str(), p.scope.clone()),
            (MEMORY, vec!["memory:recall".to_string()])
        );
        assert_eq!(ig.calls.load(Ordering::SeqCst), 1);
        assert_eq!(memory.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn config_takes_one_credential_or_pinned_distinct_ones() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let private = |name: &str, body: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            path
        };
        let secret = private("secret", &"s".repeat(40));
        let entry = |client: &str, resource: Option<&str>| {
            let mut e = serde_json::json!({"issuer": "https://issuer.example",
                "client_id": client, "secret_file": secret});
            if let Some(r) = resource {
                e["resource"] = serde_json::json!(r);
            }
            e
        };
        let load_json = |name: &str, value: serde_json::Value| {
            load(&private(name, &value.to_string())).map(|_| ())
        };
        assert!(
            load_json("one", entry("ig", None)).is_ok(),
            "single legacy form"
        );
        assert!(
            load_json(
                "two",
                serde_json::json!([entry("ig", Some(IG)), entry("mem", Some(MEMORY))])
            )
            .is_ok()
        );
        assert!(
            load_json(
                "unpinned",
                serde_json::json!([entry("ig", Some(IG)), entry("mem", None)])
            )
            .is_err(),
            "a second credential must be pinned"
        );
        assert!(
            load_json(
                "same",
                serde_json::json!([entry("ig", Some(IG)), entry("ig2", Some(IG))])
            )
            .is_err(),
            "one credential per resource"
        );
        let mut other = entry("mem", Some(MEMORY));
        other["issuer"] = serde_json::json!("https://other.example");
        assert!(
            load_json("issuers", serde_json::json!([entry("ig", Some(IG)), other])).is_err(),
            "one issuer"
        );
        assert!(load_json("empty", serde_json::json!([])).is_err());
    }

    #[tokio::test]
    async fn a_pinned_credential_never_passes_another_audience() {
        // A credential pinned to IG that is (wrongly) told about a Memory
        // token is not believed, and nothing else vouches.
        let ig = pinned(memory_active(), IG);
        let gate = OAuthGate::with_inspectors(vec![ig]);
        assert!(gate.principal("memory-token", 500).await.is_err());
    }
    fn active() -> serde_json::Value {
        serde_json::json!({"active":true,"iss":"https://issuer.example","sub":"owner",
            "client_id":"claude","aud":"https://mcp.example/intelligraph/mcp",
            "scope":"intelligraph:task.read other","iat":100,"exp":1000,"grant_version":"0:1"})
    }

    #[tokio::test]
    async fn save_authority_never_reuses_a_cached_positive_after_revocation() {
        let mut reply = memory_active();
        reply["scope"] = serde_json::json!("memory:recall memory:remember");
        let (active_gate, fake) = gate(reply);
        let admitted = active_gate.principal("save", 500).await.unwrap();
        active_gate.principal("save", 501).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
        assert!(active_gate.cache.lock().await.is_empty());

        let (revoked_gate, revoked) = gate(serde_json::json!({"active": false}));
        let key = *blake3::hash(b"save").as_bytes();
        revoked_gate.cache.lock().await.insert(key, (admitted, 530));
        assert!(revoked_gate.principal("save", 502).await.is_err());
        assert_eq!(revoked.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn active_token_maps_to_principal_and_is_cached() {
        let (gate, fake) = gate(active());
        let p = gate.principal("tok", 500).await.unwrap();
        assert_eq!(p.scope, vec!["intelligraph:task.read", "other"]);
        assert_eq!(p.client_id, "claude");
        gate.principal("tok", 510).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 1, "cached within 30s");
        gate.principal("tok", 531).await.unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2, "cache expires");
    }

    #[tokio::test]
    async fn inactive_incomplete_foreign_or_expired_tokens_fail_closed() {
        for (field, value) in [
            ("active", serde_json::json!(false)),
            ("iss", serde_json::json!("https://other.example")),
            ("sub", serde_json::Value::Null),
            ("scope", serde_json::Value::Null),
            ("exp", serde_json::json!(400)),
        ] {
            let mut reply = active();
            reply[field] = value;
            let (gate, _) = gate(reply);
            assert!(gate.principal("tok", 500).await.is_err(), "{field}");
        }
        let (gate, fake) = gate(active());
        assert!(gate.principal("", 500).await.is_err());
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
    }
}
