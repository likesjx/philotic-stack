//! Runner-owned descriptions are capabilities, never grants. Hotels project
//! them only through an independently authorized endpoint or session binding.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerToolDescriptor {
    pub name: String,
    pub version: u32,
    pub description: String,
    pub input_schema: Value,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunnerToolAdvertisement {
    pub protocol_version: u32,
    /// Monotonic within a connection. A reconnect starts a new incarnation.
    pub revision: u64,
    pub tools: Vec<RunnerToolDescriptor>,
}

/// The most properties a runner contract may hold.
pub const MAX_PROPERTIES: usize = 16;

impl RunnerToolDescriptor {
    fn supported_schema(&self) -> bool {
        let Some(root) = self.input_schema.as_object() else {
            return false;
        };
        let Some(properties) = self.input_schema["properties"].as_object() else {
            return false;
        };
        root.keys().all(|key| {
            ["type", "properties", "required", "additionalProperties"].contains(&key.as_str())
        }) && self.input_schema["type"] == "object"
            && self.input_schema["additionalProperties"] == false
            && properties.len() <= MAX_PROPERTIES
            && self.input_schema["required"]
                .as_array()
                .is_some_and(|required| {
                    required.iter().all(|name| {
                        name.as_str()
                            .is_some_and(|name| properties.contains_key(name))
                    })
                })
            && properties.values().all(|schema| {
                let Some(fields) = schema.as_object() else {
                    return false;
                };
                let allowed = match schema["type"].as_str() {
                    Some("string") => {
                        &["type", "description", "default", "minLength", "maxLength"][..]
                    }
                    Some("integer") => {
                        &["type", "description", "default", "minimum", "maximum"][..]
                    }
                    _ => return false,
                };
                fields.keys().all(|key| allowed.contains(&key.as_str()))
                    && ["minLength", "maxLength"].iter().all(|key| {
                        fields
                            .get(*key)
                            .is_none_or(|value| value.as_u64().is_some())
                    })
                    && ["minimum", "maximum"].iter().all(|key| {
                        fields
                            .get(*key)
                            .is_none_or(|value| value.as_i64().is_some())
                    })
            })
    }
    /// The initial wire contract supports flat, bounded read arguments only.
    /// Fail closed on unsupported schemas instead of pretending to validate
    /// general JSON Schema. Richer contracts need a versioned extension.
    pub fn validate_arguments(&self, arguments: &Value) -> Result<(), &'static str> {
        if !self.supported_schema() {
            return Err("unsupported argument schema");
        }
        let object = arguments.as_object().ok_or("arguments must be an object")?;
        let properties = self.input_schema["properties"]
            .as_object()
            .ok_or("missing properties")?;
        if let Some(required) = self.input_schema["required"].as_array() {
            for name in required {
                if !name.as_str().is_some_and(|name| object.contains_key(name)) {
                    return Err("missing required argument");
                }
            }
        }
        for (name, value) in object {
            let schema = properties.get(name).ok_or("unknown argument")?;
            match schema["type"].as_str() {
                Some("string") => {
                    let value = value.as_str().ok_or("expected string")?;
                    let length = value.chars().count() as u64;
                    if schema["minLength"].as_u64().is_some_and(|min| length < min)
                        || schema["maxLength"].as_u64().is_some_and(|max| length > max)
                        || value.trim().is_empty()
                    {
                        return Err("string argument out of bounds");
                    }
                }
                Some("integer") => {
                    let value = value.as_i64().ok_or("expected integer")?;
                    if schema["minimum"].as_i64().is_some_and(|min| value < min)
                        || schema["maximum"].as_i64().is_some_and(|max| value > max)
                    {
                        return Err("integer argument out of bounds");
                    }
                }
                _ => return Err("unsupported argument schema"),
            }
        }
        Ok(())
    }
}

impl RunnerToolDescriptor {
    /// The contract a caller sees when its OAuth binding requires an agent:
    /// the runner's own schema plus a required `agent` string naming one of
    /// `agents`. The hotel checks the agent against the client's roster and
    /// strips it before the runner sees the arguments, so the runner's own
    /// contract never changes. `None` when the runner already uses the name,
    /// or already has the most properties a contract may hold, so the added
    /// argument would make every call fail validation.
    pub fn with_agent_argument(&self, agents: &[String]) -> Option<Self> {
        use crate::mcp_route::{MCP_AGENT_ARGUMENT, MCP_AGENT_MAX_LEN};
        let mut schema = self.input_schema.clone();
        let properties = schema.get_mut("properties")?.as_object_mut()?;
        if properties.contains_key(MCP_AGENT_ARGUMENT) || properties.len() >= MAX_PROPERTIES {
            return None;
        }
        properties.insert(
            MCP_AGENT_ARGUMENT.into(),
            serde_json::json!({
                "type": "string",
                "description": format!("Your own agent name: one of {}.", agents.join(", ")),
                "minLength": 1,
                "maxLength": MCP_AGENT_MAX_LEN,
            }),
        );
        match schema.get_mut("required") {
            Some(Value::Array(required)) => required.push(MCP_AGENT_ARGUMENT.into()),
            _ => schema["required"] = serde_json::json!([MCP_AGENT_ARGUMENT]),
        }
        Some(Self {
            description: format!(
                "{} Name yourself in `agent`: the call is checked against your app's agents and recorded as yours.",
                self.description
            ),
            input_schema: schema,
            ..self.clone()
        })
    }
}

impl RunnerToolAdvertisement {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.protocol_version != 1 || self.revision == 0 || self.tools.len() > 32 {
            return Err("unsupported advertisement version or size");
        }
        let mut names = std::collections::HashSet::new();
        for tool in &self.tools {
            if tool.version == 0
                || tool.name.is_empty()
                || tool.name.len() > 128
                || !tool
                    .name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                || !names.insert(&tool.name)
                || tool.description.trim().is_empty()
                || tool.description.len() > 4096
                || !tool.supported_schema()
                || tool.input_schema.to_string().len() > 32768
            {
                return Err("invalid or duplicate runner tool descriptor");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn recall() -> RunnerToolDescriptor {
        RunnerToolDescriptor {
            name: "muninn.recall".into(),
            version: 1,
            description: "Recall memories.".into(),
            input_schema: json!({
                "type": "object",
                "additionalProperties": false,
                "required": ["query"],
                "properties": {
                    "query": {"type": "string", "minLength": 1, "maxLength": 500},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 20}
                }
            }),
            read_only: true,
        }
    }

    #[test]
    fn agent_argument_extends_the_contract_and_stays_supported() {
        let agents = vec!["valentine".to_string(), "nora".to_string()];
        let with = recall().with_agent_argument(&agents).unwrap();
        assert_eq!((with.name.as_str(), with.version), ("muninn.recall", 1));
        assert!(with.supported_schema());
        assert_eq!(with.input_schema["required"], json!(["query", "agent"]));
        assert!(with.input_schema["properties"]["agent"]["description"]
            .as_str()
            .unwrap()
            .contains("valentine, nora"));
        assert!(with
            .validate_arguments(&json!({"query": "x", "agent": "nora"}))
            .is_ok());
        assert!(with.validate_arguments(&json!({"query": "x"})).is_err());
        // The runner's own contract still refuses the argument.
        assert!(recall()
            .validate_arguments(&json!({"query": "x", "agent": "nora"}))
            .is_err());
        // A runner that already uses the name is never extended.
        assert!(with.with_agent_argument(&agents).is_none());
        // Neither is a full contract: the extra argument would make every
        // call fail validation.
        let mut full = recall();
        let properties = full.input_schema["properties"].as_object_mut().unwrap();
        for n in properties.len()..MAX_PROPERTIES {
            properties.insert(format!("p{n}"), json!({"type": "string"}));
        }
        assert!(full.supported_schema());
        assert!(full.with_agent_argument(&agents).is_none());
        // The added sentence fits read and write tools alike.
        assert!(!with.description.contains("answer comes from"));
    }
}
