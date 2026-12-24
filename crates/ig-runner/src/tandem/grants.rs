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
//! - the runner remembers the last generation it used and the last revision of
//!   every entry. An older generation, a changed file under the same
//!   generation, or an entry that goes back or changes without a new revision
//!   is refused, also after a restart. An entry that was left out grants
//!   nothing, and can only return with a higher revision.
//!
//! # Who writes what
//!
//! Deciding and serving are kept apart. Both sides follow the same rules above,
//! each with its own memory:
//!
//! - **The publisher**, `root`, writes the grant set, with `ig-grants publish`.
//!   That checks the next set against the publisher's own record of the last
//!   one, then renames it into place, so a reader sees one whole version. The
//!   record is the file next to the set that ends in `.record`.
//! - **The runner** can read the set but not write it, and is the only writer
//!   of its state file. It locks the state's directory for as long as it runs:
//!   a second runner does not start, and a state file somebody else changed
//!   meanwhile stops all reads.
//!
//! # After a restore
//!
//! Memory must not go back in time, so keep the state file and the record out
//! of backups. An old set put back alone is refused, because the runner
//! remembers a later one. If the state or the record is lost too, a missing
//! file means no reads and no publishing: it never looks like a first start.
//! `ig-grants start --after N` makes a new one that accepts only generations
//! above `N`. `N` is the last generation published, which `ig-grants publish`
//! prints, so it has to be noted somewhere off this machine. A whole machine
//! put back in time cannot find that out by itself.

use crate::Caller;
use anyhow::{Context, Result, ensure};
use datasource::protected_file::{self, Access, OwnDir, my_uid};
use datasource::task_dao::StoreBinding;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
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

/// What the publisher and the runner each remember of the last set.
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

/// The runner's side: reads the published set, and writes only its own state.
#[derive(Debug)]
pub struct Grants {
    set: PathBuf,
    publisher: u32,
    state: OwnDir,
    state_name: OsString,
    /// The state as this process last read or wrote it. Also makes readers take
    /// turns, so two calls cannot both move the state.
    last: Mutex<Option<Remembered>>,
}

fn digest(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex().to_string()
}

fn parse_set(raw: &str, store: &StoreBinding) -> Result<GrantSet> {
    // Parse errors are replaced: they can quote what the file holds.
    let set: GrantSet =
        serde_json::from_str(raw).map_err(|_| anyhow::anyhow!("grant set does not parse"))?;
    ensure!(set.store == *store, "grant set is for another store");
    Ok(set)
}

impl Remembered {
    fn parse(raw: &str) -> Result<Self> {
        serde_json::from_str(raw).map_err(|_| anyhow::anyhow!("grant memory does not parse"))
    }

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

fn file_name(path: &Path) -> Result<OsString> {
    Ok(path.file_name().context("path must name a file")?.into())
}

/// Create the memory of a publisher or a runner, as that user. It must not
/// exist yet. Only a set with a generation above `after` can follow.
pub fn start(path: &Path, after: u64) -> Result<()> {
    let memory = Remembered {
        generation: after,
        // No set has this digest, so generation `after` itself is refused.
        digest: String::new(),
        entries: BTreeMap::new(),
    };
    OwnDir::lock(path)?.create(
        &file_name(path)?,
        Access::Secret,
        &serde_json::to_string(&memory)?,
    )
}

/// What was published, to be noted off this machine.
#[derive(Debug, PartialEq, Eq)]
pub struct Published {
    pub generation: u64,
    pub digest: String,
}

/// The publisher's side: put `next` in place as the grant set at `set`.
///
/// The record moves first. If this stops in between, the old set stays in
/// force, and the same call finishes the job.
pub fn publish(next: &Path, set: &Path, store: &StoreBinding) -> Result<Published> {
    let access = Access::Published { by: my_uid() };
    let raw = protected_file::read(next, access).context("next grant set")?;
    let dir = OwnDir::lock(set).context("grant set directory")?;
    let set = file_name(set)?;
    let mut record = set.clone();
    record.push(".record");
    let before = dir.read(&record, Access::Secret).context("grant record")?;
    let after = Remembered::parse(&before)?.advance(&parse_set(&raw, store)?, &digest(&raw))?;
    dir.put(&record, Access::Secret, &serde_json::to_string(&after)?)
        .context("grant record")?;
    dir.put(&set, access, &raw).context("grant set")?;
    Ok(Published {
        generation: after.generation,
        digest: after.digest,
    })
}

impl Grants {
    /// `publisher` is the user who may write the set: `root`, outside tests.
    /// Fails if another runner already keeps its state in this directory.
    pub fn new(set: PathBuf, publisher: u32, state: &Path) -> Result<Self> {
        Ok(Self {
            set,
            publisher,
            state: OwnDir::lock(state).context("grant state directory")?,
            state_name: file_name(state)?,
            last: Mutex::default(),
        })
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
        let mut last = self
            .last
            .lock()
            .map_err(|_| anyhow::anyhow!("grant reader is unavailable"))?;
        let by = self.publisher;
        let raw = protected_file::read(&self.set, Access::Published { by }).context("grant set")?;
        let set = parse_set(&raw, store)?;
        let state = self.state.read(&self.state_name, Access::Secret);
        let before = Remembered::parse(&state.context("grant state")?)?;
        ensure!(
            last.as_ref().is_none_or(|last| *last == before),
            "grant state was changed by something else"
        );
        let after = before.advance(&set, &digest(&raw))?;
        if after != before {
            let text = serde_json::to_string(&after)?;
            self.state
                .put(&self.state_name, Access::Secret, &text)
                .context("grant state")?;
        }
        *last = Some(after);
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

    struct Fixture {
        _dir: tempfile::TempDir,
        path: PathBuf,
        grants: Option<Grants>,
    }

    impl Fixture {
        fn new() -> Self {
            let (dir, path) = closed_dir();
            std::fs::create_dir(path.join("own")).unwrap();
            start(&path.join("own/state"), 0).unwrap();
            let mut this = Self {
                _dir: dir,
                path,
                grants: None,
            };
            this.restart();
            this
        }

        fn state(&self) -> PathBuf {
            self.path.join("own/state")
        }

        fn set(&self) -> PathBuf {
            self.path.join("set")
        }

        /// Put a set in place without the publisher's checks, so that the
        /// runner's own are what is tested.
        fn place(&self, set: &Value) -> Result<Option<Authority>> {
            private(&self.set(), &set.to_string());
            self.ask()
        }

        fn ask(&self) -> Result<Option<Authority>> {
            let caller = Caller {
                subject_ref: SUBJECT.into(),
                client_id: CLIENT.into(),
            };
            let grants = self.grants.as_ref().unwrap();
            grants.authority(&caller, &store(), "task:alpha", NOW)
        }

        /// The same files, read by a runner that has just started.
        fn restart(&mut self) {
            self.grants = None;
            self.grants = Some(Grants::new(self.set(), my_uid(), &self.state()).unwrap());
        }

        fn publish(&self, set: &Value) -> Result<Published> {
            let next = self.path.join("next");
            private(&next, &set.to_string());
            publish(&next, &self.set(), &store())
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
            f.place(&set(1, json!([active(1)]))).unwrap(),
            authority(1, 1)
        );
        assert_eq!(f.ask().unwrap(), authority(1, 1));
        assert_eq!(f.place(&set(2, json!([revoked(2)]))).unwrap(), None);
        assert!(f.place(&set(3, json!([active(1)]))).is_err());
        assert!(f.place(&set(3, json!([active(2)]))).is_err());
        assert_eq!(
            f.place(&set(3, json!([active(3)]))).unwrap(),
            authority(3, 3)
        );
    }

    #[test]
    fn an_entry_left_out_grants_nothing_and_cannot_simply_return() {
        let f = Fixture::new();
        f.place(&set(1, json!([active(4)]))).unwrap();
        assert_eq!(f.place(&set(2, json!([]))).unwrap(), None);
        assert!(f.place(&set(3, json!([active(4)]))).is_err());
        assert_eq!(
            f.place(&set(3, json!([active(5)]))).unwrap(),
            authority(3, 5)
        );
    }

    #[test]
    fn an_older_or_silently_changed_set_is_refused_also_after_a_restart() {
        let mut f = Fixture::new();
        f.place(&set(5, json!([active(1)]))).unwrap();
        for _ in 0..2 {
            assert!(f.place(&set(4, json!([active(1)]))).is_err());
            assert!(f.place(&set(5, json!([active(2)]))).is_err());
            f.restart();
        }
        // An entry that changed but kept its revision.
        let mut wider = active(1);
        wider["task_refs"] = json!(["task:alpha", "task:beta"]);
        assert!(f.place(&set(6, json!([wider]))).is_err());
        assert_eq!(
            f.place(&set(5, json!([active(1)]))).unwrap(),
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
            assert!(Fixture::new().place(&bad).is_err(), "{bad}");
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
            assert_eq!(Fixture::new().place(&none).unwrap(), None, "{none}");
        }
    }

    #[test]
    fn a_missing_or_open_file_grants_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let f = Fixture::new();
        assert!(f.ask().is_err());
        f.place(&set(1, json!([active(1)]))).unwrap();
        let chmod = |path: &PathBuf, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        chmod(&f.set(), 0o666);
        assert!(f.ask().is_err());
        chmod(&f.set(), 0o644);
        assert!(f.ask().unwrap().is_some());
        chmod(&f.state(), 0o644);
        assert!(f.ask().is_err());
        std::fs::remove_file(f.state()).unwrap();
        assert!(f.ask().is_err());
    }

    #[test]
    fn the_state_has_one_writer() {
        let mut f = Fixture::new();
        let second = Grants::new(f.set(), my_uid(), &f.state());
        assert!(second.is_err(), "a second runner started");
        f.place(&set(5, json!([active(1)]))).unwrap();

        // Somebody puts an older state back under a running runner.
        let state = std::fs::read_to_string(f.state()).unwrap();
        std::fs::remove_file(f.state()).unwrap();
        f.grants = None;
        start(&f.state(), 0).unwrap();
        let old = std::fs::read_to_string(f.state()).unwrap();
        private(&f.state(), &state);
        f.restart();
        assert!(f.ask().unwrap().is_some());
        private(&f.state(), &old);
        assert!(f.ask().is_err());
        assert!(f.place(&set(6, json!([active(2)]))).is_err());
        private(&f.state(), &state);
        assert_eq!(f.ask().unwrap(), authority(6, 2));
    }

    #[test]
    fn a_new_state_accepts_only_what_comes_after_it() {
        let mut f = Fixture::new();
        f.place(&set(7, json!([active(1)]))).unwrap();
        assert!(start(&f.state(), 7).is_err(), "it exists and is in use");
        f.grants = None;
        assert!(start(&f.state(), 7).is_err(), "it exists");
        std::fs::remove_file(f.state()).unwrap();
        start(&f.state(), 7).unwrap();
        f.restart();
        for generation in [6, 7] {
            assert!(f.place(&set(generation, json!([active(1)]))).is_err());
        }
        assert!(f.place(&set(8, json!([active(1)]))).unwrap().is_some());
    }

    #[test]
    fn the_publisher_follows_the_same_rules_and_writes_whole_sets() {
        let f = Fixture::new();
        let first = set(1, json!([active(1)]));
        assert!(f.publish(&first).is_err(), "there is no record yet");
        assert!(!f.set().exists());
        start(&f.path.join("set.record"), 0).unwrap();

        let done = f.publish(&first).unwrap();
        assert_eq!((done.generation, done.digest.len()), (1, 64));
        assert_eq!(f.ask().unwrap(), authority(1, 1));
        // The same set again finishes what an interrupted call began.
        std::fs::remove_file(f.set()).unwrap();
        assert_eq!(f.publish(&first).unwrap(), done);
        assert_eq!(f.ask().unwrap(), authority(1, 1));

        f.publish(&set(2, json!([]))).unwrap();
        let mut elsewhere = set(3, json!([active(2)]));
        elsewhere["store"]["graph_id"] = json!("other");
        for bad in [
            set(1, json!([active(1)])),
            set(2, json!([active(2)])),
            // Left out in 2, so it needs a new revision, even if no runner
            // happened to look while 2 was in force.
            set(3, json!([active(1)])),
            set(3, json!([active(2), active(2)])),
            elsewhere,
        ] {
            assert!(f.publish(&bad).is_err(), "{bad}");
            assert_eq!(f.ask().unwrap(), None);
        }
        f.publish(&set(3, json!([active(2)]))).unwrap();
        assert_eq!(f.ask().unwrap(), authority(3, 2));
    }

    #[test]
    fn a_set_from_anyone_but_the_publisher_is_refused() {
        let (_dir, path) = closed_dir();
        std::fs::create_dir(path.join("own")).unwrap();
        start(&path.join("own/state"), 0).unwrap();
        private(&path.join("set"), &set(1, json!([active(1)])).to_string());
        let other = Grants::new(path.join("set"), my_uid() + 1, &path.join("own/state")).unwrap();
        let caller = Caller {
            subject_ref: SUBJECT.into(),
            client_id: CLIENT.into(),
        };
        assert!(
            other
                .authority(&caller, &store(), "task:alpha", NOW)
                .is_err()
        );
    }
}
