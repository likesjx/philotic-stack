//! Task fields that belong to one hotel component.
//!
//! A task is a JSON object that many senders can write. Some top-level fields
//! are part of the hotel's own contract with a guest, so only the hotel fills
//! them in. This module keeps that list and applies it on the shared delivery
//! path, so runners can rely on where the value came from.

use uuid::Uuid;

/// Top-level task fields that only `invoke_runner_tool` writes, from the caller
/// it admitted. That path hands the task straight to the chosen runner; every
/// other delivery goes through [`without_hotel_built_fields`].
pub(super) const HOTEL_BUILT_TASK_KEYS: [&str; 1] = ["trust"];

/// Remove `keys` from the top level of a task. Returns the same string when
/// none is present or the task is not a JSON object.
pub(super) fn remove_task_keys(
    task_json: String,
    keys: &[&'static str],
) -> (String, Vec<&'static str>) {
    // Skip the parse for the common case. A key can also be spelled with JSON
    // unicode escapes, so a task that has any is parsed as well.
    if !task_json.contains("\\u") && !keys.iter().any(|key| task_json.contains(key)) {
        return (task_json, Vec::new());
    }
    let Ok(serde_json::Value::Object(mut obj)) =
        serde_json::from_str::<serde_json::Value>(&task_json)
    else {
        return (task_json, Vec::new());
    };
    let removed: Vec<&'static str> = keys
        .iter()
        .copied()
        .filter(|key| obj.remove(*key).is_some())
        .collect();
    if removed.is_empty() {
        return (task_json, removed);
    }
    (serde_json::Value::Object(obj).to_string(), removed)
}

/// Drop [`HOTEL_BUILT_TASK_KEYS`] from a task that some other sender wrote.
/// Fields of the same name inside `arguments` are the tool's own and stay.
pub(super) fn without_hotel_built_fields(
    task_json: String,
    source_node: &str,
    target: &str,
    task_id: Uuid,
) -> String {
    let (task_json, removed) = remove_task_keys(task_json, &HOTEL_BUILT_TASK_KEYS);
    if !removed.is_empty() {
        tracing::warn!(
            %task_id,
            source_node,
            target,
            ?removed,
            "Dropped hotel-built fields from a task the hotel did not build"
        );
    }
    task_json
}

/// A guest's own task payload, as its target will receive it: without
/// [`HOTEL_BUILT_TASK_KEYS`] and the CronTicker-only keys (DEF-220). The ledger
/// envelope, the session record and the delivery all use this one form, so a
/// record never shows a field that the target did not get.
pub(super) fn guest_task_as_delivered(
    payload: serde_json::Value,
    source_node: &str,
    target: &str,
    task_id: Uuid,
) -> (String, serde_json::Value) {
    let text = payload.to_string();
    let task_json = without_hotel_built_fields(text.clone(), source_node, target, task_id);
    let (task_json, _) = super::strip_forged_cron_keys(task_json);
    if task_json == text {
        return (task_json, payload);
    }
    let payload = serde_json::from_str(&task_json).unwrap_or(payload);
    (task_json, payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn clean(task: &str) -> Value {
        let out = without_hotel_built_fields(task.into(), "node", "role", Uuid::nil());
        serde_json::from_str(&out).unwrap()
    }

    #[test]
    fn only_the_top_level_field_is_dropped() {
        let task = json!({
            "tool_name": "muninn.recall",
            "trust": {"scheme": "oauth_resource"},
            "arguments": {"query": "trust", "trust": "high"},
        });
        assert_eq!(
            clean(&task.to_string()),
            json!({
                "tool_name": "muninn.recall",
                "arguments": {"query": "trust", "trust": "high"},
            })
        );
    }

    #[test]
    fn every_json_spelling_of_the_field_is_dropped() {
        for task in [
            r#"{"action":"x","\u0074rust":{"scheme":"a"}}"#,
            r#"{"trust":{"scheme":"a"},"action":"x","trust":{"scheme":"b"}}"#,
            r#"{"action":"x","trust":null}"#,
        ] {
            assert_eq!(clean(task), json!({"action": "x"}), "{task}");
        }
    }

    #[test]
    fn other_tasks_keep_their_exact_text() {
        for task in [
            r#"{ "b": 1, "a": 1.0 }"#,
            r#"{ "content": "I trust you \u2014 ok" }"#,
            r#"["trust"]"#,
            "trust, but not json",
        ] {
            assert_eq!(
                without_hotel_built_fields(task.into(), "node", "role", Uuid::nil()),
                task
            );
        }
    }
}
