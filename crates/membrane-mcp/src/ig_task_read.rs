//! `ig.task.read` projection (IG_TASK_READ_MEMBRANE_CONTRACT.md §3, §6).
//!
//! The runner's answer never reaches the client as is. It is projected to the
//! exact shape of its version, or to one of three fixed answers:
//!
//! - v2, `{id, revision, status}` → a result whose `structuredContent` and
//!   single text item are that object and nothing else;
//! - v3, the same with `provenance`, which is exactly
//!   `{store, graph_id, namespace, authority_revision}`, and a `status` from
//!   `ig.task.lifecycle/1`. Any other status is a failure;
//! - `revision_conflict` → a result with `isError: true` and
//!   `structuredContent {error, current_revision}`, in v3 with `provenance`;
//! - `not_readable` (no grant, no such task, caller refused) → JSON-RPC
//!   `PERMISSION_DENIED` "task not readable";
//! - anything else, including a runner failure → JSON-RPC `DISPATCH_ERROR`
//!   with a fixed message, so no runner text leaks.
//!
//! The version is the one the endpoint's own configuration binds. v2 is the
//! SQLite store and works as it always has. v3 is the Beacon store, and serves
//! nothing until an operator binds an endpoint to version 3. Neither stands in
//! for the other: a v3 answer that does not name the Beacon store is a failure.
//!
//! `mcp_call_result_passthrough` is never applied to this tool.

use crate::protocol::{JsonRpcResponse, error_code};
use crate::server::DispatchOutcome;
use ansible_mesh_core::task_lifecycle::TaskLifecycle;
use serde_json::{Map, Value, json};
use tracing::info;

pub(crate) const TOOL: &str = "ig.task.read";
pub(crate) const NOT_READABLE: &str = "task not readable";
const READ_FAILED: &str = "task read failed";
/// The one store this tool answers from.
const STORE: &str = "beacon";

fn tool_result(structured: Value, is_error: bool) -> Value {
    let mut result = json!({
        "content": [{"type": "text", "text": structured.to_string()}],
        "structuredContent": structured,
    });
    if is_error {
        result["isError"] = json!(true);
    }
    result
}

fn positive(value: Option<&Value>) -> Option<u64> {
    value.and_then(Value::as_u64).filter(|n| *n >= 1)
}

/// The four provenance fields and nothing else, or nothing at all.
fn provenance(answer: &Map<String, Value>) -> Option<Value> {
    let given = answer.get("provenance")?;
    let name = |key: &str| given[key].as_str().filter(|value| !value.is_empty());
    Some(json!({
        "store": name("store").filter(|store| *store == STORE)?,
        "graph_id": name("graph_id")?,
        "namespace": name("namespace")?,
        "authority_revision": positive(given.get("authority_revision"))?,
    }))
}

pub(crate) fn project_v2(id: Value, outcome: DispatchOutcome) -> JsonRpcResponse {
    project(id, outcome, false)
}

pub(crate) fn project_v3(id: Value, outcome: DispatchOutcome) -> JsonRpcResponse {
    project(id, outcome, true)
}

/// Project one terminal runner outcome. `with_provenance` is v3.
fn project(id: Value, outcome: DispatchOutcome, with_provenance: bool) -> JsonRpcResponse {
    let failed = |id: Value, why: &str| {
        info!(event = "ig_task_read_projection", outcome = why);
        JsonRpcResponse::err(id, error_code::DISPATCH_ERROR, READ_FAILED)
    };
    let content = match outcome {
        DispatchOutcome::Ok(content) => content,
        DispatchOutcome::Err(_) => return failed(id, "runner_error"),
    };
    // A datasource runner answers {"status":"success","data":<answer>}.
    let Some(data) = serde_json::from_str::<Value>(&content)
        .ok()
        .filter(|envelope| envelope["status"] == "success")
        .and_then(|mut envelope| envelope.get_mut("data").map(Value::take))
    else {
        return failed(id, "malformed_envelope");
    };
    let Some(answer) = data.as_object() else {
        return failed(id, "malformed_answer");
    };

    match answer.get("error").and_then(Value::as_str) {
        Some("not_readable") => {
            info!(event = "ig_task_read_projection", outcome = "not_readable");
            return JsonRpcResponse::err(id, error_code::PERMISSION_DENIED, NOT_READABLE);
        }
        Some("revision_conflict") => {
            let Some(current) = positive(answer.get("current_revision")) else {
                return failed(id, "malformed_conflict");
            };
            let mut conflict = json!({"error": "revision_conflict", "current_revision": current});
            if with_provenance {
                let Some(provenance) = provenance(answer) else {
                    return failed(id, "malformed_conflict");
                };
                conflict["provenance"] = provenance;
            }
            info!(
                event = "ig_task_read_projection",
                outcome = "revision_conflict"
            );
            return JsonRpcResponse::ok(id, tool_result(conflict, true));
        }
        Some(_) => return failed(id, "unknown_error"),
        None => {}
    }

    let (Some(task_id), Some(revision), Some(status)) = (
        answer.get("id").and_then(Value::as_str),
        positive(answer.get("revision")),
        answer.get("status").and_then(Value::as_str),
    ) else {
        return failed(id, "malformed_answer");
    };
    let mut projected = Map::new();
    projected.insert("id".into(), json!(task_id));
    projected.insert("revision".into(), json!(revision));
    projected.insert("status".into(), json!(status));
    if with_provenance {
        if status.parse::<TaskLifecycle>().is_err() {
            return failed(id, "unknown_status");
        }
        let Some(provenance) = provenance(answer) else {
            return failed(id, "malformed_answer");
        };
        projected.insert("provenance".into(), provenance);
    }
    let dropped = answer
        .keys()
        .filter(|key| !projected.contains_key(*key))
        .count();
    info!(
        event = "ig_task_read_projection",
        outcome = "ok",
        projection_dropped_keys = dropped
    );
    JsonRpcResponse::ok(id, tool_result(Value::Object(projected), false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(data: Value) -> DispatchOutcome {
        DispatchOutcome::Ok(json!({"status": "success", "data": data}).to_string())
    }

    fn body(resp: JsonRpcResponse) -> Value {
        serde_json::to_value(resp).unwrap()
    }

    fn from_beacon() -> Value {
        json!({"store": "beacon", "graph_id": "g", "namespace": "n", "authority_revision": 2})
    }

    /// v2 is served exactly as before, and never shows a provenance.
    #[test]
    fn v2_keeps_its_own_shape() {
        let answer = |extra: Value| {
            let mut answer = json!({"id": "task:a", "revision": 3, "status": "open"});
            answer["title"] = json!("t");
            answer["provenance"] = extra;
            body(project_v2(json!(1), ok(answer)))
        };
        for resp in [answer(Value::Null), answer(from_beacon())] {
            let want = json!({"id": "task:a", "revision": 3, "status": "open"});
            assert_eq!(resp["result"]["structuredContent"], want);
            assert!(resp["result"].get("isError").is_none());
        }
        let resp = body(project_v2(
            json!(1),
            ok(json!({"error": "revision_conflict", "current_revision": 4, "leak": 1})),
        ));
        assert_eq!(
            resp["result"]["structuredContent"],
            json!({"error": "revision_conflict", "current_revision": 4})
        );
        let resp = body(project_v2(json!(1), ok(json!({"error": "not_readable"}))));
        assert_eq!(resp["error"]["message"], NOT_READABLE);
        for broken in [
            json!({"id": "task:a", "status": "open"}),
            json!({"error": "revision_conflict"}),
            json!({"error": "other"}),
        ] {
            let resp = body(project_v2(json!(1), ok(broken)));
            assert_eq!(resp["error"]["message"], READ_FAILED);
        }
    }

    #[test]
    fn v3_shows_the_five_lifecycle_values_and_no_other() {
        let show = |status: Value| {
            body(project_v3(
                json!(1),
                ok(json!({"id": "task:a", "revision": 3, "status": status,
                    "provenance": from_beacon()})),
            ))
        };
        for status in TaskLifecycle::ALL.map(TaskLifecycle::as_str) {
            let resp = show(json!(status));
            assert_eq!(resp["result"]["structuredContent"]["status"], status);
        }
        for unknown in ["open", "done", "in-progress", "cancelled", "Pending", ""] {
            let resp = show(json!(unknown));
            assert_eq!(resp["error"]["message"], READ_FAILED, "{unknown}");
            assert!(resp.get("result").is_none());
        }
    }

    #[test]
    fn answer_is_exactly_id_revision_status_and_provenance() {
        let mut provenance = from_beacon();
        provenance["host"] = json!("leak");
        let resp = body(project_v3(
            json!(1),
            ok(
                json!({"id": "task:a", "revision": 3, "status": "in_progress", "provenance": provenance,
                "title": "t", "owner": "o", "properties": {"x": 1}}),
            ),
        ));
        let want = json!({"id": "task:a", "revision": 3, "status": "in_progress",
            "provenance": from_beacon()});
        assert_eq!(resp["result"]["structuredContent"], want);
        assert_eq!(resp["result"]["content"].as_array().unwrap().len(), 1);
        let text: Value =
            serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, want);
        assert!(resp["result"].get("isError").is_none());
        assert!(resp.get("error").is_none(), "result-only: {resp}");
    }

    #[test]
    fn revision_conflict_is_a_business_result() {
        let resp = body(project_v3(
            json!(1),
            ok(
                json!({"error": "revision_conflict", "current_revision": 4, "leak": 1,
                "provenance": from_beacon()}),
            ),
        ));
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(
            resp["result"]["structuredContent"],
            json!({"error": "revision_conflict", "current_revision": 4,
                "provenance": from_beacon()})
        );
        assert!(resp.get("error").is_none());
    }

    #[test]
    fn not_readable_is_one_permission_denied_message() {
        let resp = body(project_v3(json!(1), ok(json!({"error": "not_readable"}))));
        assert_eq!(resp["error"]["code"], error_code::PERMISSION_DENIED);
        assert_eq!(resp["error"]["message"], NOT_READABLE);
        assert!(resp.get("result").is_none(), "error-only: {resp}");
    }

    #[test]
    fn an_answer_that_does_not_name_its_store_is_never_shown() {
        let edits: [fn(&mut Value); 7] = [
            |p| *p = Value::Null,
            |p| p["store"] = json!("pro"),
            |p| p["store"] = Value::Null,
            |p| p["graph_id"] = json!(""),
            |p| p["namespace"] = json!(7),
            |p| p["authority_revision"] = json!(0),
            |p| p["authority_revision"] = json!("2"),
        ];
        for edit in edits {
            let mut provenance = from_beacon();
            edit(&mut provenance);
            for mut answer in [
                json!({"id": "task:a", "revision": 3, "status": "in_progress"}),
                json!({"error": "revision_conflict", "current_revision": 4}),
            ] {
                answer["provenance"] = provenance.clone();
                let resp = body(project_v3(json!(1), ok(answer)));
                assert_eq!(resp["error"]["code"], error_code::DISPATCH_ERROR, "{resp}");
                assert!(resp.get("result").is_none());
            }
        }
    }

    #[test]
    fn everything_else_fails_closed_without_runner_text() {
        let cases = [
            DispatchOutcome::Err("provider failed: /secret/path missing".into()),
            DispatchOutcome::Ok("not json".into()),
            DispatchOutcome::Ok(json!({"status": "error", "data": {}}).to_string()),
            DispatchOutcome::Ok(
                json!({"content": [{"type": "text", "text": "raw"}], "isError": false}).to_string(),
            ),
            ok(
                json!({"id": "task:a", "revision": 0, "status": "in_progress",
                "provenance": from_beacon()}),
            ),
            ok(
                json!({"id": "task:a", "revision": "3", "status": "in_progress",
                "provenance": from_beacon()}),
            ),
            ok(json!({"id": "task:a", "status": "in_progress", "provenance": from_beacon()})),
            ok(json!({"id": "task:a", "revision": 3, "status": "in_progress"})),
            ok(json!({"error": "revision_conflict", "provenance": from_beacon()})),
            ok(json!({"error": "other"})),
            ok(json!(["task:a"])),
        ];
        for outcome in cases {
            let resp = body(project_v3(json!(1), outcome));
            assert_eq!(resp["error"]["code"], error_code::DISPATCH_ERROR, "{resp}");
            assert_eq!(resp["error"]["message"], READ_FAILED);
            assert!(resp.get("result").is_none());
        }
    }
}
