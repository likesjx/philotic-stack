//! Hotel-side token introspection for `oauth_resource` endpoint tools.
//!
//! The membrane forwards the caller's bearer token over the local hotel
//! socket and never holds the introspection secret, so only the hotel can
//! attest who is calling. The attested principal is then admitted against
//! the tool's exact binding (`McpOAuthResource::admit`).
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
    async fn inspect(&self, token: &str) -> Result<Introspection>;
}

/// Private hotel config: `{"issuer", "client_id", "secret_file", "ca_file"?}`.
/// The secret file holds only the introspection client secret.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    issuer: String,
    client_id: String,
    secret_file: PathBuf,
    #[serde(default)]
    ca_file: Option<PathBuf>,
}

struct HttpIntrospector {
    client: reqwest::Client,
    issuer: String,
    url: String,
    client_id: String,
    secret: zeroize::Zeroizing<String>,
}

#[async_trait::async_trait]
impl OAuthIntrospector for HttpIntrospector {
    fn issuer(&self) -> &str {
        &self.issuer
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

/// Load the introspection client from a private (0600, owner-only) file.
pub fn load(path: &Path) -> Result<Arc<OAuthGate>> {
    use crate::service::native_authority::runtime::private;
    let c: Config = serde_json::from_slice(&private(path)?)?;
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
    Ok(Arc::new(OAuthGate::new(Arc::new(HttpIntrospector {
        client: client.build()?,
        url: format!("{}/oauth/introspect", c.issuer),
        issuer: c.issuer,
        client_id: c.client_id,
        secret: zeroize::Zeroizing::new(secret),
    }))))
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
    inspector: Arc<dyn OAuthIntrospector>,
    cache: Mutex<HashMap<[u8; 32], (McpOAuthPrincipal, u64)>>,
}

impl OAuthGate {
    pub fn new(inspector: Arc<dyn OAuthIntrospector>) -> Self {
        Self {
            inspector,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub async fn principal(&self, token: &str, now: u64) -> Result<McpOAuthPrincipal> {
        ensure!(
            !token.is_empty() && token.len() <= 4096,
            "invalid bearer token"
        );
        let key = *blake3::hash(token.as_bytes()).as_bytes();
        if let Some((principal, until)) = self.cache.lock().await.get(&key) {
            if now < *until {
                return Ok(principal.clone());
            }
        }
        let principal = principal_from(
            self.inspector.inspect(token).await?,
            self.inspector.issuer(),
        )?;
        ensure!(principal.exp > now, "token expired");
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
    }
    #[async_trait::async_trait]
    impl OAuthIntrospector for Fake {
        fn issuer(&self) -> &str {
            "https://issuer.example"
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
        });
        (OAuthGate::new(fake.clone()), fake)
    }
    fn active() -> serde_json::Value {
        serde_json::json!({"active":true,"iss":"https://issuer.example","sub":"owner",
            "client_id":"claude","aud":"https://mcp.example/intelligraph/mcp",
            "scope":"intelligraph:task.read other","iat":100,"exp":1000,"grant_version":"0:1"})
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
