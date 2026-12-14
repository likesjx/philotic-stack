//! HTTP client for the ONNX embeddings sidecar.
//!
//! Communicates with the `onnx-runner` sidecar to generate embeddings for
//! text using local ONNX models.
//!
//! The sidecar address is resolved, in order, from:
//! 1. `PHILOTIC_GRAPH_EMBED_URL` (graph-specific override),
//! 2. `PHILOTIC_ONNX_SIDECAR_ADDR` (the variable the hotel sets for its
//!    `model-controller-onnx` guest, which listens on `blob_port + 4`),
//! 3. the legacy standalone default `http://127.0.0.1:11435`.
//!
//! A bare `host:port` (as the hotel writes it) gets an `http://` scheme.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Default sidecar address for ONNX embeddings.
const DEFAULT_SIDECAR_URL: &str = "http://127.0.0.1:11435";

/// Request body for the `/api/embeddings` endpoint.
#[derive(Debug, Serialize)]
pub struct EmbedRequest {
    pub model: Option<String>,
    pub prompt: String,
}

/// Response body from the `/api/embeddings` endpoint.
#[derive(Debug, Deserialize)]
pub struct EmbedResponse {
    pub embedding: Vec<f32>,
    /// Model generation provenance token.
    /// The sidecar returns this as "model" for Ollama API compatibility.
    #[serde(rename = "model")]
    pub model_gen: String,
}

/// Client for the ONNX embeddings sidecar.
#[derive(Debug, Clone)]
pub struct EmbeddingsClient {
    http: reqwest::Client,
    base_url: String,
}

impl EmbeddingsClient {
    /// Create a new client, resolving the sidecar URL from the environment
    /// (see module docs), falling back to the legacy default.
    pub fn new() -> Self {
        Self::with_url(&resolve_sidecar_url(
            std::env::var("PHILOTIC_GRAPH_EMBED_URL").ok().as_deref(),
            std::env::var("PHILOTIC_ONNX_SIDECAR_ADDR").ok().as_deref(),
        ))
    }

    /// The base URL this client sends requests to.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Create a client with a custom base URL.
    pub fn with_url(base_url: &str) -> Self {
        Self {
            http: reqwest::Client::new(),
            base_url: base_url.trim_end_matches('/').to_string(),
        }
    }

    /// Check if the sidecar is healthy and reachable.
    pub async fn health_check(&self) -> Result<bool> {
        let url = format!("{}/api/health", self.base_url);
        match self
            .http
            .get(&url)
            .timeout(std::time::Duration::from_secs(2))
            .send()
            .await
        {
            Ok(resp) => Ok(resp.status().is_success()),
            Err(_) => Ok(false),
        }
    }

    /// Generate an embedding vector for the given text.
    ///
    /// Returns the embedding vector and the model generation provenance.
    pub async fn embed(&self, text: &str) -> Result<EmbedResponse> {
        let url = format!("{}/api/embeddings", self.base_url);

        let req = EmbedRequest {
            model: None, // Use default model
            prompt: text.to_string(),
        };

        let resp = self
            .http
            .post(&url)
            .json(&req)
            .send()
            .await
            .with_context(|| {
                format!(
                    "failed to reach embeddings sidecar at {} (set PHILOTIC_GRAPH_EMBED_URL \
                     or PHILOTIC_ONNX_SIDECAR_ADDR to the running sidecar)",
                    self.base_url
                )
            })?;

        if !resp.status().is_success() {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            anyhow::bail!("sidecar returned error {}: {}", status, body);
        }

        let embed_resp: EmbedResponse = resp
            .json()
            .await
            .context("failed to parse embedding response")?;

        Ok(embed_resp)
    }

    /// Batch embed multiple texts efficiently.
    ///
    /// Note: This makes sequential requests. For true batching, the sidecar
    /// would need to support batch inputs.
    pub async fn embed_batch(&self, texts: &[String]) -> Result<Vec<EmbedResponse>> {
        let mut results = Vec::with_capacity(texts.len());
        for text in texts {
            results.push(self.embed(text).await?);
        }
        Ok(results)
    }
}

/// Longest text sent to the sidecar for one node. The embedding models in
/// use read a few hundred tokens at most, so more only costs time.
const MAX_EMBED_CHARS: usize = 2000;

/// Text that stands for a node in the embedding space: its name plus the
/// human-written properties that say what it is about.
pub fn node_embedding_text(node: &crate::schema::Node) -> String {
    let mut parts = vec![node.name.clone()];
    for key in ["summary", "description", "doc", "content"] {
        if let Some(v) = node.properties.get(key).and_then(|v| v.as_str()) {
            let v = v.trim();
            if !v.is_empty() {
                parts.push(v.to_string());
            }
        }
    }
    let text = parts.join("\n");
    match text.char_indices().nth(MAX_EMBED_CHARS) {
        Some((cut, _)) => text[..cut].to_string(),
        None => text,
    }
}

/// Pick the sidecar URL from the graph override, then the hotel's sidecar
/// address, then the legacy default. Empty values are ignored.
pub fn resolve_sidecar_url(graph_override: Option<&str>, hotel_addr: Option<&str>) -> String {
    let pick = [graph_override, hotel_addr]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or(DEFAULT_SIDECAR_URL);
    let with_scheme = if pick.starts_with("http://") || pick.starts_with("https://") {
        pick.to_string()
    } else {
        format!("http://{pick}")
    };
    with_scheme.trim_end_matches('/').to_string()
}

impl Default for EmbeddingsClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_client_construction() {
        let custom = EmbeddingsClient::with_url("http://localhost:9999");
        assert_eq!(custom.base_url, "http://localhost:9999");
    }

    #[test]
    fn test_resolve_default() {
        assert_eq!(resolve_sidecar_url(None, None), "http://127.0.0.1:11435");
        assert_eq!(
            resolve_sidecar_url(Some(" "), Some("")),
            "http://127.0.0.1:11435"
        );
    }

    #[test]
    fn test_resolve_hotel_addr_without_scheme() {
        assert_eq!(
            resolve_sidecar_url(None, Some("127.0.0.1:9005")),
            "http://127.0.0.1:9005"
        );
        assert_eq!(
            resolve_sidecar_url(None, Some("http://127.0.0.1:9005/")),
            "http://127.0.0.1:9005"
        );
    }

    #[test]
    fn test_resolve_graph_override_wins() {
        assert_eq!(
            resolve_sidecar_url(Some("http://127.0.0.1:7777"), Some("127.0.0.1:9005")),
            "http://127.0.0.1:7777"
        );
    }

    #[test]
    fn test_url_trimming() {
        let client = EmbeddingsClient::with_url("http://example.com/");
        assert_eq!(client.base_url, "http://example.com");
    }
}
