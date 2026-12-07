//! JSON-RPC envelope contract for the Intel Graph MCP endpoint.
//!
//! MCP clients validate responses against a strict union: a success response
//! carries `result` and no `error` key, an error response carries `error` and
//! no `result` key. A server that sends `"error": null` beside `result` makes
//! every call fail client-side with "Unrecognized key: error", even when the
//! write landed. These tests pin the envelope so that cannot come back.

use std::sync::Arc;

use graph_intelligence::server::mcp;
use graph_intelligence::server::ws::ChangeEvent;
use graph_intelligence::server::AppState;
use graph_intelligence::{GraphEngine, ScanConfig};
use serde_json::{json, Value};
use tokio::sync::{broadcast, Mutex};

fn empty_state() -> Arc<AppState> {
    let engine = GraphEngine::open(":memory:").expect("Failed to create engine");
    let (change_tx, _) = broadcast::channel::<ChangeEvent>(16);
    Arc::new(AppState {
        engine: Mutex::new(engine),
        scan_config: ScanConfig {
            rust_roots: vec![],
            doc_roots: vec![],
            git_repo: ".".to_string(),
            worktree: "test".to_string(),
        },
        repo_root: ".".to_string(),
        change_tx,
        server_info: json!({"version": "test"}),
    })
}

async fn start_mcp_server() -> String {
    let app = mcp::router(empty_state());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("Failed to bind");
    let port = listener.local_addr().expect("Failed to get addr").port();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://127.0.0.1:{port}/mcp")
}

async fn rpc(url: &str, body: Value) -> Value {
    let raw = reqwest::Client::new()
        .post(url)
        .json(&body)
        .send()
        .await
        .expect("request failed")
        .text()
        .await
        .expect("body");
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("not JSON ({e}): {raw}"))
}

fn assert_success(resp: &Value, what: &str) {
    let obj = resp.as_object().expect("response object");
    assert!(obj.contains_key("result"), "{what}: no result: {resp}");
    assert!(
        !obj.contains_key("error"),
        "{what}: success response must not carry an error key: {resp}"
    );
    let mut keys: Vec<&str> = obj.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["id", "jsonrpc", "result"], "{what}: {resp}");
}

fn assert_failure(resp: &Value, what: &str) {
    let obj = resp.as_object().expect("response object");
    assert!(obj.contains_key("error"), "{what}: no error: {resp}");
    assert!(
        !obj.contains_key("result"),
        "{what}: error response must not carry a result key: {resp}"
    );
    assert!(obj["error"]["code"].is_i64(), "{what}: {resp}");
    assert!(obj["error"]["message"].is_string(), "{what}: {resp}");
}

#[tokio::test]
async fn success_responses_carry_no_error_key() {
    let url = start_mcp_server().await;

    let init = rpc(
        &url,
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
    )
    .await;
    assert_success(&init, "initialize");

    let list = rpc(&url, json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).await;
    assert_success(&list, "tools/list");

    let status = rpc(
        &url,
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
               "params":{"name":"graph_status","arguments":{}}}),
    )
    .await;
    assert_success(&status, "tools/call graph_status");
    assert!(
        status["result"]["content"][0]["text"].is_string(),
        "graph_status content: {status}"
    );
}

#[tokio::test]
async fn write_tool_success_carries_no_error_key() {
    let url = start_mcp_server().await;

    let created = rpc(
        &url,
        json!({"jsonrpc":"2.0","id":10,"method":"tools/call",
               "params":{"name":"graph_create_node","arguments":{
                   "id":"task:envelope-test","kind":"task","name":"Envelope test",
                   "properties":{"owner":"test"}}}}),
    )
    .await;
    assert_success(&created, "tools/call graph_create_node");

    let updated = rpc(
        &url,
        json!({"jsonrpc":"2.0","id":11,"method":"tools/call",
               "params":{"name":"graph_update_node","arguments":{
                   "id":"task:envelope-test","properties":{"status":"open"},
                   "reason":"envelope test"}}}),
    )
    .await;
    assert_success(&updated, "tools/call graph_update_node");
}

#[tokio::test]
async fn error_responses_carry_no_result_key() {
    let url = start_mcp_server().await;

    let unknown_tool = rpc(
        &url,
        json!({"jsonrpc":"2.0","id":20,"method":"tools/call",
               "params":{"name":"no_such_tool","arguments":{}}}),
    )
    .await;
    assert_failure(&unknown_tool, "unknown tool");

    let unknown_method = rpc(
        &url,
        json!({"jsonrpc":"2.0","id":21,"method":"no/such/method"}),
    )
    .await;
    assert_failure(&unknown_method, "unknown method");

    let bad_version = rpc(&url, json!({"jsonrpc":"1.0","id":22,"method":"tools/list"})).await;
    assert_failure(&bad_version, "bad jsonrpc version");
}
