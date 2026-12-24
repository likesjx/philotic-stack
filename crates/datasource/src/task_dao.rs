//! Controller-to-store contract for one IntelliGraph task read.
//!
//! The IntelliGraph runner is the controller: it decides who may read which
//! task. A store runner (the DAO) only looks the task up. They are separate
//! guests that talk through the Hotel, and the Hotel does not tell a guest who
//! sent it a task. So each side proves itself with a keyed hash over every
//! field that matters:
//!
//! - the controller signs a [`ReadRequest`], and the DAO refuses to touch its
//!   store unless the signature, the age and the store binding all match;
//! - the DAO signs a [`ReadReply`] that repeats the binding, the request id
//!   and the task id, and the controller withholds the answer unless every one
//!   of them matches what it asked for.
//!
//! The shared key comes from a private file and is never sent or logged. Each
//! direction uses its own key derived from it, so a request can never be
//! replayed as a reply.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

/// Internal operation name. It is never advertised to a Membrane.
pub const OPERATION: &str = "graph.intel.task.get";
/// Role of the store runner behind the controller.
pub const DAO_ROLE: &str = "memgraph-runner";
/// The one store this contract serves. There is no second value to fall back to.
pub const STORE: &str = "beacon";
/// A request older, or further ahead, than this is refused.
pub const MAX_REQUEST_AGE_SECS: u64 = 30;
/// Longest status the DAO may return.
pub const MAX_STATUS: usize = 64;

const REQUEST_CONTEXT: &str = "philotic 2026-12-24 ig task read request v1";
const REPLY_CONTEXT: &str = "philotic 2026-12-24 ig task read reply v1";

/// Which graph an answer comes from. Both runners hold one from their own
/// configuration; neither takes it from a caller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreBinding {
    pub store: String,
    pub graph_id: String,
    pub namespace: String,
}

impl StoreBinding {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.store == STORE, "store must be {STORE}");
        for (name, value) in [("graph_id", &self.graph_id), ("namespace", &self.namespace)] {
            ensure!(
                !value.is_empty()
                    && value.len() <= 128
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b":._-".contains(&b)),
                "{name} is not a valid name"
            );
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path).context("read store binding")?;
        let binding: Self = serde_json::from_str(&raw).context("parse store binding")?;
        binding.validate()?;
        Ok(binding)
    }
}

/// Read a file that holds a secret. A file its group or anyone else can open
/// is refused, so a loose permission stops the runner instead of passing unseen.
pub fn read_private_file(path: &Path) -> Result<String> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)
        .context("open private file")?
        .permissions()
        .mode();
    ensure!(
        mode & 0o077 == 0,
        "private file must be readable by its owner only"
    );
    Ok(std::fs::read_to_string(path)
        .context("read private file")?
        .trim()
        .to_owned())
}

/// The key both runners share, split by direction.
#[derive(Clone)]
pub struct DaoKey {
    request: [u8; 32],
    reply: [u8; 32],
}

impl std::fmt::Debug for DaoKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DaoKey(..)")
    }
}

impl DaoKey {
    pub fn from_secret(secret: &[u8; 32]) -> Self {
        Self {
            request: blake3::derive_key(REQUEST_CONTEXT, secret),
            reply: blake3::derive_key(REPLY_CONTEXT, secret),
        }
    }

    /// Load 32 random bytes written as 64 hex characters.
    pub fn load(path: &Path) -> Result<Self> {
        let raw = read_private_file(path)?;
        let secret = blake3::Hash::from_hex(raw.as_bytes())
            .map_err(|_| anyhow::anyhow!("DAO key must be 64 hex characters"))?;
        Ok(Self::from_secret(secret.as_bytes()))
    }
}

fn seal(key: &[u8; 32], fields: &Value) -> String {
    // A JSON array of scalars has exactly one encoding here, and quoting keeps
    // neighbouring fields from running into each other.
    blake3::keyed_hash(key, fields.to_string().as_bytes())
        .to_hex()
        .to_string()
}

fn sealed(key: &[u8; 32], fields: &Value, mac: &str) -> bool {
    // `blake3::Hash` compares in constant time.
    blake3::Hash::from_hex(mac)
        .is_ok_and(|given| given == blake3::keyed_hash(key, fields.to_string().as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadRequest {
    pub request_id: String,
    pub binding: StoreBinding,
    pub task_id: String,
    pub issued_at: u64,
    pub mac: String,
}

impl ReadRequest {
    pub fn sign(
        key: &DaoKey,
        binding: &StoreBinding,
        request_id: &str,
        task_id: &str,
        now: u64,
    ) -> Self {
        let mut request = Self {
            request_id: request_id.to_owned(),
            binding: binding.clone(),
            task_id: task_id.to_owned(),
            issued_at: now,
            mac: String::new(),
        };
        request.mac = seal(&key.request, &request.fields());
        request
    }

    fn fields(&self) -> Value {
        json!([
            self.request_id,
            self.binding.store,
            self.binding.graph_id,
            self.binding.namespace,
            self.task_id,
            self.issued_at
        ])
    }

    /// What the DAO checks before it touches its store.
    pub fn verify(&self, key: &DaoKey, own: &StoreBinding, now: u64) -> Result<()> {
        ensure!(
            sealed(&key.request, &self.fields(), &self.mac),
            "request is not from the controller"
        );
        ensure!(
            now.abs_diff(self.issued_at) <= MAX_REQUEST_AGE_SECS,
            "request is stale"
        );
        ensure!(self.binding == *own, "request is for another store binding");
        Ok(())
    }
}

/// What the store holds for the task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskOutcome {
    Found { revision: u64, status: String },
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadReply {
    pub request_id: String,
    pub binding: StoreBinding,
    pub task_id: String,
    pub result: TaskOutcome,
    pub mac: String,
}

impl ReadReply {
    /// The DAO names its own binding, not the one it was sent.
    pub fn sign(
        key: &DaoKey,
        own: &StoreBinding,
        request: &ReadRequest,
        result: TaskOutcome,
    ) -> Self {
        let mut reply = Self {
            request_id: request.request_id.clone(),
            binding: own.clone(),
            task_id: request.task_id.clone(),
            result,
            mac: String::new(),
        };
        reply.mac = seal(&key.reply, &reply.fields());
        reply
    }

    fn fields(&self) -> Value {
        let (outcome, revision, status) = match &self.result {
            TaskOutcome::Found { revision, status } => ("found", Some(*revision), Some(status)),
            TaskOutcome::Missing => ("missing", None, None),
        };
        json!([
            self.request_id,
            self.binding.store,
            self.binding.graph_id,
            self.binding.namespace,
            self.task_id,
            outcome,
            revision,
            status
        ])
    }

    /// What the controller checks before it uses anything in the reply.
    pub fn accept(self, key: &DaoKey, request: &ReadRequest) -> Result<TaskOutcome> {
        ensure!(
            sealed(&key.reply, &self.fields(), &self.mac),
            "reply is not from the store runner"
        );
        ensure!(
            self.request_id == request.request_id
                && self.binding == request.binding
                && self.task_id == request.task_id,
            "reply does not match the request"
        );
        if let TaskOutcome::Found { revision, status } = &self.result {
            ensure!(
                *revision >= 1 && !status.is_empty() && status.chars().count() <= MAX_STATUS,
                "reply holds an invalid record"
            );
        }
        Ok(self.result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 10_000;

    fn key() -> DaoKey {
        DaoKey::from_secret(&[7; 32])
    }

    fn binding() -> StoreBinding {
        StoreBinding {
            store: STORE.into(),
            graph_id: "synthetic:TEST".into(),
            namespace: "synthetic:v0".into(),
        }
    }

    fn request() -> ReadRequest {
        ReadRequest::sign(&key(), &binding(), "req-1", "task:a", NOW)
    }

    fn found() -> TaskOutcome {
        TaskOutcome::Found {
            revision: 3,
            status: "open".into(),
        }
    }

    #[test]
    fn a_signed_request_is_accepted_only_as_sent() {
        request().verify(&key(), &binding(), NOW + 5).unwrap();
        let edits: [fn(&mut ReadRequest); 6] = [
            |r| r.request_id = "req-2".into(),
            |r| r.task_id = "task:b".into(),
            |r| r.issued_at += 1,
            |r| r.binding.graph_id = "other".into(),
            |r| r.binding.namespace = "other".into(),
            |r| r.mac = String::new(),
        ];
        for edit in edits {
            let mut changed = request();
            edit(&mut changed);
            assert!(
                changed
                    .verify(&key(), &changed.binding.clone(), NOW)
                    .is_err()
            );
        }
        let other = DaoKey::from_secret(&[8; 32]);
        assert!(request().verify(&other, &binding(), NOW).is_err());
    }

    #[test]
    fn a_stale_or_misdirected_request_is_refused() {
        for now in [
            NOW + MAX_REQUEST_AGE_SECS + 1,
            NOW - MAX_REQUEST_AGE_SECS - 1,
        ] {
            assert!(request().verify(&key(), &binding(), now).is_err());
        }
        let mut own = binding();
        own.namespace = "another".into();
        assert!(request().verify(&key(), &own, NOW).is_err());
    }

    #[test]
    fn a_reply_must_match_the_request_it_answers() {
        let good = ReadReply::sign(&key(), &binding(), &request(), found());
        assert_eq!(good.clone().accept(&key(), &request()).unwrap(), found());

        // Correctly signed replies to other questions.
        let other_id = ReadRequest::sign(&key(), &binding(), "req-2", "task:a", NOW);
        let other_task = ReadRequest::sign(&key(), &binding(), "req-1", "task:b", NOW);
        for wrong in [&other_id, &other_task] {
            assert!(good.clone().accept(&key(), wrong).is_err());
        }
        let mut elsewhere = binding();
        elsewhere.graph_id = "another".into();
        let wrong_store = ReadReply::sign(&key(), &elsewhere, &request(), found());
        assert!(wrong_store.accept(&key(), &request()).is_err());

        // Edited after signing.
        let mut edited = good;
        edited.result = TaskOutcome::Found {
            revision: 4,
            status: "open".into(),
        };
        assert!(edited.accept(&key(), &request()).is_err());
    }

    #[test]
    fn a_signed_but_invalid_record_is_refused() {
        for (revision, status) in [
            (0, "open".to_owned()),
            (1, String::new()),
            (1, "x".repeat(MAX_STATUS + 1)),
        ] {
            let reply = ReadReply::sign(
                &key(),
                &binding(),
                &request(),
                TaskOutcome::Found { revision, status },
            );
            assert!(reply.accept(&key(), &request()).is_err());
        }
    }

    #[test]
    fn the_two_directions_do_not_share_a_key() {
        let key = key();
        assert_ne!(key.request, key.reply);
        assert_eq!(format!("{key:?}"), "DaoKey(..)");
    }

    #[test]
    fn only_the_beacon_store_and_plain_names_are_valid() {
        binding().validate().unwrap();
        for (store, graph_id, namespace) in [
            ("pro", "g", "n"),
            ("", "g", "n"),
            ("beacon", "", "n"),
            ("beacon", "g", ""),
            ("beacon", "g h", "n"),
        ] {
            let bad = StoreBinding {
                store: store.into(),
                graph_id: graph_id.into(),
                namespace: namespace.into(),
            };
            assert!(bad.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_key_file_others_can_read_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("dao-key-test-{}", std::process::id()));
        std::fs::write(&path, format!("{}\n", "ab".repeat(32))).unwrap();
        let chmod = |mode| {
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        chmod(0o640);
        assert!(DaoKey::load(&path).is_err());
        chmod(0o600);
        assert!(DaoKey::load(&path).is_ok());
        std::fs::write(&path, "short").unwrap();
        assert!(DaoKey::load(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
