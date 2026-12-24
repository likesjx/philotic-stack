//! Record grants for the Beacon store: who may read which task.
//!
//! One file holds the whole grant set for one store:
//!
//! ```json
//! {"store": {"store": "beacon", "graph_id": "...", "namespace": "..."},
//!  "generation": 12,
//!  "grants": [
//!    {"subject_ref": "...", "client_id": "claude", "revision": 3,
//!     "state": "active", "task_refs": ["task:x"], "expires_at": 1798082600},
//!    {"subject_ref": "...", "client_id": "other", "revision": 6, "state": "revoked"}
//!  ]}
//! ```
//!
//! The set is used whole or not at all:
//!
//! - it must name this runner's own store, and hold at most one entry for each
//!   subject and client;
//! - `generation` goes up with every new version of the file, and `revision`
//!   with every change to an entry. A revoked entry stays in the file as
//!   `revoked`;
//! - the runner keeps a small state file with the last generation it used and
//!   the last revision of every entry. An older generation, a changed file
//!   under the same generation, or an entry that goes back or changes without
//!   a new revision is refused, also after a restart. An entry that was left
//!   out grants nothing, and can only return with a higher revision.
//!
//! Both files must pass [`datasource::protected_file`]. The operator publishes
//! a new grant file by renaming it into place, and creates the state file once,
//! as `{"generation": 0, "digest": "", "entries": {}}`. A missing state file
//! means no reads: it must never look like a first start.

use crate::Caller;
use anyhow::{Context, Result, ensure};
use datasource::protected_file::{self, Access};
use datasource::task_dao::StoreBinding;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum State {
    Active,
    Revoked,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    subject_ref: String,
    client_id: String,
    revision: u64,
    state: State,
    #[serde(default)]
    task_refs: BTreeSet<String>,
    #[serde(default)]
    expires_at: u64,
}

impl Entry {
    fn check(&self) -> Result<()> {
        let hex32 =
            self.subject_ref.len() == 32 && self.subject_ref.bytes().all(|b| b.is_ascii_hexdigit());
        ensure!(
            hex32
                && self.subject_ref == self.subject_ref.to_ascii_lowercase()
                && !self.client_id.is_empty()
                && !self.client_id.contains(char::is_whitespace)
                && self.revision >= 1,
            "a grant entry is not valid"
        );
        ensure!(
            self.state == State::Active || (self.task_refs.is_empty() && self.expires_at == 0),
            "a revoked entry must not grant anything"
        );
        Ok(())
    }

    fn key(&self) -> String {
        format!("{} {}", self.subject_ref, self.client_id)
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantSet {
    store: StoreBinding,
    generation: u64,
    grants: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Seen {
    revision: u64,
    digest: String,
}

/// What the runner remembers between reads and restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Remembered {
    generation: u64,
    digest: String,
    entries: BTreeMap<String, Seen>,
}

/// The grant that allows a read, as it stood when it was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Authority {
    pub generation: u64,
    pub revision: u64,
}

pub struct Grants {
    set: PathBuf,
    state: PathBuf,
    /// One reader at a time, so two calls cannot both move the state.
    turn: Mutex<()>,
}

fn digest(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

impl Remembered {
    /// What to remember after `set`, or why the set cannot be used.
    fn advance(&self, set: &GrantSet, set_digest: &str) -> Result<Self> {
        ensure!(set.generation >= 1, "grant generation must be 1 or more");
        ensure!(
            set.generation >= self.generation,
            "grant set is older than the last one used"
        );
        ensure!(
            set.generation > self.generation || set_digest == self.digest,
            "grant set changed without a new generation"
        );
        let mut next = Self {
            generation: set.generation,
            digest: set_digest.to_owned(),
            entries: self.entries.clone(),
        };
        let mut listed = BTreeSet::new();
        for entry in &set.grants {
            entry.check()?;
            ensure!(
                listed.insert(entry.key()),
                "two entries for one subject and client"
            );
            let now = Seen {
                revision: entry.revision,
                digest: digest(&serde_json::to_string(entry)?),
            };
            let before = next.entries.insert(entry.key(), now.clone());
            ensure!(
                before.is_none_or(|before| before == now || before.revision < now.revision),
                "a grant entry went back or changed without a new revision"
            );
        }
        // An entry that came back after being left out needs a new revision.
        // Its own digest cannot tell, so what is left out is marked.
        for (key, seen) in &mut next.entries {
            if !listed.contains(key) {
                seen.digest.clear();
            }
        }
        Ok(next)
    }
}

impl Grants {
    pub fn new(set: PathBuf, state: PathBuf) -> Self {
        Self {
            set,
            state,
            turn: Mutex::default(),
        }
    }

    /// The grant that lets this caller read this task now. `None` means there
    /// is none, an error that the set cannot be used at all.
    pub fn authority(
        &self,
        caller: &Caller,
        store: &StoreBinding,
        task: &str,
        now: u64,
    ) -> Result<Option<Authority>> {
        let _turn = self
            .turn
            .lock()
            .map_err(|_| anyhow::anyhow!("grant reader is unavailable"))?;
        // Parse errors are replaced: they can quote what the file holds.
        let raw = protected_file::read(&self.set, Access::Config).context("grant set")?;
        let set: GrantSet =
            serde_json::from_str(&raw).map_err(|_| anyhow::anyhow!("grant set does not parse"))?;
        ensure!(set.store == *store, "grant set is for another store");
        let state = protected_file::read(&self.state, Access::Secret).context("grant state")?;
        let before: Remembered = serde_json::from_str(&state)
            .map_err(|_| anyhow::anyhow!("grant state does not parse"))?;
        let after = before.advance(&set, &digest(&raw))?;
        if after != before {
            protected_file::replace(&self.state, &serde_json::to_string(&after)?)
                .context("grant state")?;
        }
        Ok(set
            .grants
            .iter()
            .find(|entry| {
                entry.subject_ref == caller.subject_ref && entry.client_id == caller.client_id
            })
            .filter(|entry| {
                entry.state == State::Active
                    && now < entry.expires_at
                    && entry.task_refs.contains(task)
            })
            .map(|entry| Authority {
                generation: set.generation,
                revision: entry.revision,
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{CLIENT, SUBJECT, closed_dir, private, store};
    use super::*;
    use serde_json::{Value, json};

    const NOW: u64 = 1_000;
    const EMPTY_STATE: &str = r#"{"generation": 0, "digest": "", "entries": {}}"#;

    struct Fixture {
        _dir: tempfile::TempDir,
        grants: Grants,
    }

    impl Fixture {
        fn new() -> Self {
            let (dir, path) = closed_dir();
            private(&path.join("state"), EMPTY_STATE);
            Self {
                _dir: dir,
                grants: Grants::new(path.join("set"), path.join("state")),
            }
        }

        fn publish(&self, set: &Value) -> Result<Option<Authority>> {
            private(&self.grants.set, &set.to_string());
            self.ask()
        }

        fn ask(&self) -> Result<Option<Authority>> {
            let caller = Caller {
                subject_ref: SUBJECT.into(),
                client_id: CLIENT.into(),
            };
            self.grants.authority(&caller, &store(), "task:alpha", NOW)
        }

        /// The same files, read by a runner that has just started.
        fn restart(&mut self) {
            self.grants = Grants::new(self.grants.set.clone(), self.grants.state.clone());
        }
    }

    fn active(revision: u64) -> Value {
        json!({"subject_ref": SUBJECT, "client_id": CLIENT, "revision": revision,
            "state": "active", "task_refs": ["task:alpha"], "expires_at": NOW + 60})
    }

    fn revoked(revision: u64) -> Value {
        json!({"subject_ref": SUBJECT, "client_id": CLIENT, "revision": revision,
            "state": "revoked"})
    }

    fn set(generation: u64, grants: Value) -> Value {
        json!({"store": store(), "generation": generation, "grants": grants})
    }

    fn authority(generation: u64, revision: u64) -> Option<Authority> {
        Some(Authority {
            generation,
            revision,
        })
    }

    #[test]
    fn a_grant_is_revoked_and_returns_only_with_a_new_revision() {
        let f = Fixture::new();
        assert_eq!(
            f.publish(&set(1, json!([active(1)]))).unwrap(),
            authority(1, 1)
        );
        assert_eq!(f.ask().unwrap(), authority(1, 1));
        assert_eq!(f.publish(&set(2, json!([revoked(2)]))).unwrap(), None);
        assert!(f.publish(&set(3, json!([active(1)]))).is_err());
        assert!(f.publish(&set(3, json!([active(2)]))).is_err());
        assert_eq!(
            f.publish(&set(3, json!([active(3)]))).unwrap(),
            authority(3, 3)
        );
    }

    #[test]
    fn an_entry_left_out_grants_nothing_and_cannot_simply_return() {
        let f = Fixture::new();
        f.publish(&set(1, json!([active(4)]))).unwrap();
        assert_eq!(f.publish(&set(2, json!([]))).unwrap(), None);
        assert!(f.publish(&set(3, json!([active(4)]))).is_err());
        assert_eq!(
            f.publish(&set(3, json!([active(5)]))).unwrap(),
            authority(3, 5)
        );
    }

    #[test]
    fn an_older_or_silently_changed_set_is_refused_also_after_a_restart() {
        let mut f = Fixture::new();
        f.publish(&set(5, json!([active(1)]))).unwrap();
        for _ in 0..2 {
            assert!(f.publish(&set(4, json!([active(1)]))).is_err());
            assert!(f.publish(&set(5, json!([active(2)]))).is_err());
            f.restart();
        }
        // An entry that changed but kept its revision.
        let mut wider = active(1);
        wider["task_refs"] = json!(["task:alpha", "task:beta"]);
        assert!(f.publish(&set(6, json!([wider]))).is_err());
        assert_eq!(
            f.publish(&set(5, json!([active(1)]))).unwrap(),
            authority(5, 1)
        );
    }

    #[test]
    fn an_ambiguous_or_malformed_set_grants_nothing_at_all() {
        let mut other_store = store();
        other_store.graph_id = "other".into();
        let edited = |edit: fn(&mut Value)| {
            let mut entry = active(1);
            edit(&mut entry);
            entry
        };
        for bad in [
            set(0, json!([active(1)])),
            set(1, json!([active(1), active(1)])),
            set(1, json!([active(2), revoked(1)])),
            set(1, json!([edited(|e| e["revision"] = json!(0))])),
            set(1, json!([edited(|e| e["state"] = json!("maybe"))])),
            set(1, json!([edited(|e| e["state"] = json!("revoked"))])),
            set(1, json!([edited(|e| e["extra"] = json!(1))])),
            set(1, json!([edited(|e| e["subject_ref"] = json!("short"))])),
            set(1, json!([edited(|e| e["client_id"] = json!(""))])),
            json!({"store": other_store, "generation": 1, "grants": [active(1)]}),
            json!({"generation": 1, "grants": [active(1)]}),
            json!({"grants": [active(1)]}),
        ] {
            assert!(Fixture::new().publish(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_expired_or_unlisted_read_is_simply_not_granted() {
        let edited = |edit: fn(&mut Value)| {
            let mut entry = active(1);
            edit(&mut entry);
            set(1, json!([entry]))
        };
        for none in [
            edited(|e| e["expires_at"] = json!(NOW)),
            edited(|e| e["task_refs"] = json!(["task:beta"])),
            edited(|e| e["client_id"] = json!("other")),
            edited(|e| e["subject_ref"] = json!("f".repeat(32))),
        ] {
            assert_eq!(Fixture::new().publish(&none).unwrap(), None, "{none}");
        }
    }

    #[test]
    fn a_missing_or_open_file_grants_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new();
        assert!(f.ask().is_err());
        f.publish(&set(1, json!([active(1)]))).unwrap();
        let chmod = |path: &PathBuf, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        chmod(&f.grants.set, 0o666);
        assert!(f.ask().is_err());
        chmod(&f.grants.set, 0o644);
        assert!(f.ask().unwrap().is_some());
        chmod(&f.grants.state, 0o644);
        assert!(f.ask().is_err());
        std::fs::remove_file(&f.grants.state).unwrap();
        assert!(f.ask().is_err());
    }
}
