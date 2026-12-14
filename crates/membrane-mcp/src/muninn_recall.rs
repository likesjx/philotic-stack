//! `muninn.recall` v1 projection, served at `/memory/mcp`.
//!
//! Like `ig.task.read`, the runner's answer never reaches the client as is.
//! It is rebuilt to a fixed shape, or to one of three fixed answers:
//!
//! - `{memories, total_found}` → a result whose `structuredContent` and single
//!   text item are exactly that, each memory rebuilt to
//!   `{id, concept, content, tags, confidence}`;
//! - `recall_unavailable` → a result with `isError: true` and
//!   `structuredContent {error: "recall_unavailable"}`;
//! - `not_permitted` → JSON-RPC `PERMISSION_DENIED` "recall not permitted",
//!   which never challenges, so a client does not loop through sign-in;
//! - anything else, including a runner failure → JSON-RPC `DISPATCH_ERROR`
//!   with a fixed message, so no runner text leaks.

use crate::protocol::{JsonRpcResponse, error_code};
use crate::server::DispatchOutcome;
use serde_json::{Value, json};
use tracing::info;

pub(crate) const TOOL: &str = "muninn.recall";
pub(crate) const VERSION: u32 = 1;
pub(crate) const NOT_PERMITTED: &str = "recall not permitted";
const RECALL_FAILED: &str = "recall failed";
const MAX_MEMORIES: usize = 20;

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

/// Rebuild one memory from its expected keys only; `None` if any is missing
/// or the wrong type.
fn memory(value: &Value) -> Option<Value> {
    let tags: Vec<Value> = value["tags"]
        .as_array()?
        .iter()
        .map(|tag| tag.as_str().map(|t| json!(t)))
        .collect::<Option<_>>()?;
    Some(json!({
        "id": value["id"].as_str()?,
        "concept": value["concept"].as_str()?,
        "content": value["content"].as_str()?,
        "tags": tags,
        "confidence": value["confidence"].as_f64().filter(|c| (0.0..=1.0).contains(c))?,
    }))
}

/// Project one terminal runner outcome for `muninn.recall` v1.
pub(crate) fn project(id: Value, outcome: DispatchOutcome) -> JsonRpcResponse {
    let failed = |id: Value, why: &str| {
        info!(event = "muninn_recall_projection", outcome = why);
        JsonRpcResponse::err(id, error_code::DISPATCH_ERROR, RECALL_FAILED)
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
    match data.get("error").and_then(Value::as_str) {
        Some("not_permitted") => {
            info!(
                event = "muninn_recall_projection",
                outcome = "not_permitted"
            );
            return JsonRpcResponse::err(id, error_code::PERMISSION_DENIED, NOT_PERMITTED);
        }
        Some("recall_unavailable") => {
            info!(
                event = "muninn_recall_projection",
                outcome = "recall_unavailable"
            );
            return JsonRpcResponse::ok(
                id,
                tool_result(json!({"error": "recall_unavailable"}), true),
            );
        }
        Some(_) => return failed(id, "unknown_error"),
        None => {}
    }
    let (Some(items), Some(total)) = (data["memories"].as_array(), data["total_found"].as_u64())
    else {
        return failed(id, "malformed_answer");
    };
    if items.len() > MAX_MEMORIES {
        return failed(id, "too_many_memories");
    }
    let Some(memories) = items.iter().map(memory).collect::<Option<Vec<_>>>() else {
        return failed(id, "malformed_memory");
    };
    info!(
        event = "muninn_recall_projection",
        outcome = "ok",
        returned = memories.len()
    );
    JsonRpcResponse::ok(
        id,
        tool_result(json!({"memories": memories, "total_found": total}), false),
    )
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

    fn one() -> Value {
        json!({"id": "e1", "concept": "c", "content": "x", "tags": ["t"], "confidence": 0.5})
    }

    #[test]
    fn answer_is_exactly_the_fixed_shape() {
        let mut extra = one();
        extra["vault"] = json!("default");
        extra["metadata"] = json!({"source": "private"});
        let resp = body(project(
            json!(1),
            ok(json!({"memories": [extra], "total_found": 4, "debug": "x"})),
        ));
        let want = json!({"memories": [one()], "total_found": 4});
        assert_eq!(resp["result"]["structuredContent"], want);
        let text: Value =
            serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text, want);
        assert!(resp["result"].get("isError").is_none());
    }

    #[test]
    fn refusal_and_unavailable_are_fixed_answers() {
        let resp = body(project(json!(1), ok(json!({"error": "not_permitted"}))));
        assert_eq!(resp["error"]["code"], error_code::PERMISSION_DENIED);
        assert_eq!(resp["error"]["message"], NOT_PERMITTED);
        let resp = body(project(
            json!(1),
            ok(json!({"error": "recall_unavailable"})),
        ));
        assert_eq!(resp["result"]["isError"], true);
        assert_eq!(
            resp["result"]["structuredContent"],
            json!({"error": "recall_unavailable"})
        );
    }

    #[test]
    fn everything_else_fails_closed_without_runner_text() {
        let mut bad_confidence = one();
        bad_confidence["confidence"] = json!(2.0);
        let mut no_tags = one();
        no_tags.as_object_mut().unwrap().remove("tags");
        let cases = [
            DispatchOutcome::Err("muninn at 127.0.0.1:8475 said 401".into()),
            DispatchOutcome::Ok("not json".into()),
            DispatchOutcome::Ok(json!({"status": "error", "data": {}}).to_string()),
            ok(json!({"error": "other"})),
            ok(json!({"memories": [one()]})),
            ok(json!({"memories": [bad_confidence], "total_found": 1})),
            ok(json!({"memories": [no_tags], "total_found": 1})),
            ok(json!({"memories": vec![one(); 21], "total_found": 21})),
        ];
        for outcome in cases {
            let resp = body(project(json!(1), outcome));
            assert_eq!(resp["error"]["code"], error_code::DISPATCH_ERROR, "{resp}");
            assert_eq!(resp["error"]["message"], RECALL_FAILED);
        }
    }
}
