//! Controller-to-store contract for one IntelliGraph task read.
//!
//! The IntelliGraph runner is the controller: it decides who may read which
//! task. A store runner (the DAO) only looks the task up. They are separate
//! guests that talk through the Hotel, and each proves itself to the other:
//!
//! - each runner has its own Ed25519 signing key, in a private file only it
//!   reads, and its own configuration names the other runner and pins that
//!   runner's public key. Neither can sign what the other one says;
//! - a [`ReadRequest`] names its issuer and audience (Hotel and guest), the
//!   operation, the store binding, the task, the grant it rests on, a one-time
//!   id and a short lifetime. The DAO refuses to touch its store unless all of
//!   it holds and the id is new;
//! - a [`ReadReply`] carries a digest of the exact request it answers and the
//!   DAO's own binding. The controller withholds the answer otherwise.
//!
//! A status is a [`TaskLifecycle`] on both sides, and both signatures cover the
//! name of that vocabulary, so two runners that know different ones cannot talk.
//!
//! Nothing here is advertised to a Membrane, and no key is ever sent or logged.

use crate::protected_file::{self, Access};
use ansible_mesh_core::task_lifecycle::{self, TaskLifecycle};
use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

/// Internal operation name. It is never advertised to a Membrane.
pub const OPERATION: &str = "graph.intel.task.get";
/// Role of the store runner behind the controller.
pub const DAO_ROLE: &str = "memgraph-runner";
/// The one store this contract serves. There is no second value to fall back to.
pub const STORE: &str = "beacon";
/// Version of the signed messages below. Any change to their fields raises it.
pub const CONTRACT: u32 = 3;
/// How long a request may live, from issue to expiry.
pub const REQUEST_LIFETIME_SECS: u64 = 30;
/// How far ahead of the DAO's clock a request may have been issued.
const CLOCK_SKEW_SECS: u64 = 5;
/// Requests remembered at once. More than this inside one lifetime is refused.
const MAX_SEEN: usize = 10_000;

const REQUEST_DOMAIN: &str = "philotic/ig-task-read/request";
const REPLY_DOMAIN: &str = "philotic/ig-task-read/reply";

fn plain_name(what: &str, value: &str) -> Result<()> {
    ensure!(
        !value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b":._-".contains(&b)),
        "{what} is not a valid name"
    );
    Ok(())
}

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
        plain_name("graph_id", &self.graph_id)?;
        plain_name("namespace", &self.namespace)
    }
}

/// One guest on one Hotel.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Party {
    /// The Hotel's node id.
    pub hotel: String,
    pub guest: String,
}

/// The other runner, as this runner's own configuration names it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Peer {
    pub hotel: String,
    pub guest: String,
    /// Its Ed25519 public key, 64 hex characters.
    pub public_key: String,
}

/// One runner's side of the contract: who it is, its own signing key, and the
/// one peer it talks to.
pub struct Link {
    me: Party,
    key: SigningKey,
    peer: Party,
    peer_key: VerifyingKey,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link")
            .field("me", &self.me)
            .field("peer", &self.peer)
            .finish_non_exhaustive()
    }
}

fn key_bytes(hex: &str) -> Result<[u8; 32]> {
    blake3::Hash::from_hex(hex)
        .map(Into::into)
        .map_err(|_| anyhow::anyhow!("a key must be 64 hex characters"))
}

impl Link {
    pub fn new(me: Party, seed: &[u8; 32], peer: Peer) -> Result<Self> {
        for (what, value) in [
            ("hotel", &me.hotel),
            ("guest", &me.guest),
            ("peer hotel", &peer.hotel),
            ("peer guest", &peer.guest),
        ] {
            plain_name(what, value)?;
        }
        ensure!(
            me.hotel == peer.hotel && me.guest != peer.guest,
            "the two runners must be different guests of one Hotel"
        );
        let key = SigningKey::from_bytes(seed);
        let peer_key = VerifyingKey::from_bytes(&key_bytes(&peer.public_key)?)
            .context("peer public key is not valid")?;
        ensure!(!peer_key.is_weak(), "peer public key is weak");
        ensure!(
            peer_key != key.verifying_key(),
            "the two runners must not share a signing key"
        );
        Ok(Self {
            me,
            key,
            peer: Party {
                hotel: peer.hotel,
                guest: peer.guest,
            },
            peer_key,
        })
    }

    /// `key_file` holds this runner's own 32-byte seed as 64 hex characters.
    pub fn load(me: Party, key_file: &Path, peer: Peer) -> Result<Self> {
        let raw = protected_file::read(key_file, Access::Secret).context("signing key file")?;
        Self::new(me, &key_bytes(raw.trim())?, peer)
    }

    pub fn me(&self) -> &Party {
        &self.me
    }

    pub fn peer(&self) -> &Party {
        &self.peer
    }

    /// Stop a runner that was started as somebody else.
    pub fn ensure_started_as(&self, guest_id: &str, node_id: Option<&str>) -> Result<()> {
        ensure!(
            self.me.guest == guest_id && node_id.is_none_or(|node| node == self.me.hotel),
            "this runner's configuration belongs to another guest"
        );
        Ok(())
    }

    fn sign(&self, message: &[u8]) -> String {
        self.key.sign(message).to_string().to_ascii_lowercase()
    }

    fn signed_by_peer(&self, message: &[u8], signature: &str) -> bool {
        signature
            .parse::<Signature>()
            .is_ok_and(|given| self.peer_key.verify_strict(message, &given).is_ok())
    }
}

/// A JSON array of scalars has exactly one encoding here, and quoting keeps
/// neighbouring fields from running into each other.
fn message(domain: &str, fields: Value) -> Vec<u8> {
    json!([domain, CONTRACT, task_lifecycle::CONTRACT, fields])
        .to_string()
        .into_bytes()
}

/// The grant a request rests on. Correlation only: the DAO makes no access
/// decision from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantRef {
    /// Generation of the grant set.
    pub generation: u64,
    /// Revision of the one grant in it.
    pub revision: u64,
    /// Opaque reference to the call this read is part of.
    pub turn_ref: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadRequest {
    pub contract: u32,
    pub operation: String,
    pub issuer: Party,
    pub audience: Party,
    /// Fresh and random for every request. It is the one-time value that stops
    /// a replay, and the only id either runner logs for a refused read.
    pub request_id: String,
    pub binding: StoreBinding,
    pub task_id: String,
    pub grant: GrantRef,
    pub issued_at: u64,
    pub expires_at: u64,
    pub signature: String,
}

impl ReadRequest {
    pub fn sign(
        link: &Link,
        binding: &StoreBinding,
        request_id: &str,
        task_id: &str,
        grant: GrantRef,
        now: u64,
    ) -> Self {
        let mut request = Self {
            contract: CONTRACT,
            operation: OPERATION.into(),
            issuer: link.me.clone(),
            audience: link.peer.clone(),
            request_id: request_id.to_owned(),
            binding: binding.clone(),
            task_id: task_id.to_owned(),
            grant,
            issued_at: now,
            expires_at: now.saturating_add(REQUEST_LIFETIME_SECS),
            signature: String::new(),
        };
        request.signature = link.sign(&request.message());
        request
    }

    fn message(&self) -> Vec<u8> {
        message(
            REQUEST_DOMAIN,
            json!([
                self.contract,
                self.operation,
                self.issuer.hotel,
                self.issuer.guest,
                self.audience.hotel,
                self.audience.guest,
                self.request_id,
                self.binding.store,
                self.binding.graph_id,
                self.binding.namespace,
                self.task_id,
                self.grant.generation,
                self.grant.revision,
                self.grant.turn_ref,
                self.issued_at,
                self.expires_at
            ]),
        )
    }

    fn digest(&self) -> String {
        blake3::hash(&self.message()).to_hex().to_string()
    }

    /// What the DAO checks before it touches its store. A request passes once.
    pub fn admit(
        &self,
        link: &Link,
        own: &StoreBinding,
        seen: &SeenRequests,
        now: u64,
    ) -> Result<()> {
        ensure!(
            link.signed_by_peer(&self.message(), &self.signature),
            "request is not from the controller"
        );
        ensure!(
            self.contract == CONTRACT && self.operation == OPERATION,
            "request is for another operation"
        );
        ensure!(
            self.issuer == link.peer && self.audience == link.me,
            "request is for another runner"
        );
        ensure!(self.binding == *own, "request is for another store binding");
        ensure!(
            self.issued_at <= now.saturating_add(CLOCK_SKEW_SECS)
                && self.issued_at < self.expires_at
                && self.expires_at - self.issued_at <= REQUEST_LIFETIME_SECS
                && now < self.expires_at,
            "request is stale"
        );
        seen.first_time(self, now)
    }
}

/// One-time ids that have been used, kept until their request has expired.
#[derive(Debug)]
pub struct SeenRequests {
    /// A request from before this process started could be one an earlier
    /// process already answered, so it is refused.
    since: u64,
    ids: Mutex<HashMap<String, u64>>,
}

impl SeenRequests {
    pub fn new(now: u64) -> Self {
        Self {
            since: now,
            ids: Mutex::default(),
        }
    }

    fn first_time(&self, request: &ReadRequest, now: u64) -> Result<()> {
        ensure!(
            request.issued_at > self.since,
            "request is older than this runner"
        );
        let mut ids = self
            .ids
            .lock()
            .map_err(|_| anyhow::anyhow!("request memory is unavailable"))?;
        ids.retain(|_, expires_at| now < *expires_at);
        ensure!(ids.len() < MAX_SEEN, "too many requests at once");
        ensure!(
            ids.insert(request.request_id.clone(), request.expires_at)
                .is_none(),
            "request was already used"
        );
        Ok(())
    }
}

/// What the store holds for the task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaskOutcome {
    Found {
        revision: u64,
        status: TaskLifecycle,
    },
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadReply {
    pub contract: u32,
    pub issuer: Party,
    pub audience: Party,
    pub request_id: String,
    /// Digest of every signed field of the request this answers.
    pub request_digest: String,
    pub binding: StoreBinding,
    pub result: TaskOutcome,
    pub signature: String,
}

impl ReadReply {
    /// The DAO names itself and its own binding, not what it was sent.
    pub fn sign(
        link: &Link,
        own: &StoreBinding,
        request: &ReadRequest,
        result: TaskOutcome,
    ) -> Self {
        let mut reply = Self {
            contract: CONTRACT,
            issuer: link.me.clone(),
            audience: link.peer.clone(),
            request_id: request.request_id.clone(),
            request_digest: request.digest(),
            binding: own.clone(),
            result,
            signature: String::new(),
        };
        reply.signature = link.sign(&reply.message());
        reply
    }

    fn message(&self) -> Vec<u8> {
        let (outcome, revision, status) = match &self.result {
            TaskOutcome::Found { revision, status } => ("found", Some(*revision), Some(status)),
            TaskOutcome::Missing => ("missing", None, None),
        };
        message(
            REPLY_DOMAIN,
            json!([
                self.contract,
                self.issuer.hotel,
                self.issuer.guest,
                self.audience.hotel,
                self.audience.guest,
                self.request_id,
                self.request_digest,
                self.binding.store,
                self.binding.graph_id,
                self.binding.namespace,
                outcome,
                revision,
                status
            ]),
        )
    }

    /// What the controller checks before it uses anything in the reply.
    pub fn accept(self, link: &Link, request: &ReadRequest, now: u64) -> Result<TaskOutcome> {
        ensure!(
            link.signed_by_peer(&self.message(), &self.signature),
            "reply is not from the store runner"
        );
        ensure!(
            self.contract == CONTRACT
                && self.issuer == link.peer
                && self.audience == link.me
                && self.request_id == request.request_id
                && self.request_digest == request.digest()
                && self.binding == request.binding,
            "reply does not match the request"
        );
        ensure!(now < request.expires_at, "reply came too late");
        if let TaskOutcome::Found { revision, .. } = &self.result {
            ensure!(*revision >= 1, "reply holds an invalid record");
        }
        Ok(self.result)
    }
}

/// Fixed, public identities for tests. Not part of a normal build.
#[cfg(any(test, feature = "test-support"))]
pub mod synthetic {
    use super::*;

    pub const HOTEL: &str = "fixture-beacon-aiua-01";
    pub const CONTROLLER: &str = "intel-graph-runner";

    pub fn party(guest: &str) -> Party {
        Party {
            hotel: HOTEL.into(),
            guest: guest.into(),
        }
    }

    pub fn public_key(seed: u8) -> String {
        blake3::Hash::from(
            SigningKey::from_bytes(&[seed; 32])
                .verifying_key()
                .to_bytes(),
        )
        .to_hex()
        .to_string()
    }

    pub fn link(me: &str, seed: u8, peer: &str, peer_seed: u8) -> Link {
        let peer = Peer {
            hotel: HOTEL.into(),
            guest: peer.into(),
            public_key: public_key(peer_seed),
        };
        Link::new(party(me), &[seed; 32], peer).unwrap()
    }

    /// The controller's side and the store runner's side.
    pub fn links() -> (Link, Link) {
        (
            link(CONTROLLER, 1, DAO_ROLE, 2),
            link(DAO_ROLE, 2, CONTROLLER, 1),
        )
    }

    pub fn grant() -> GrantRef {
        GrantRef {
            generation: 4,
            revision: 5,
            turn_ref: "turn".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::synthetic::{CONTROLLER, grant, link, links, party, public_key};
    use super::*;

    const NOW: u64 = 10_000;

    fn binding() -> StoreBinding {
        StoreBinding {
            store: STORE.into(),
            graph_id: "synthetic:TEST".into(),
            namespace: "synthetic:v0".into(),
        }
    }

    fn ask(link: &Link, id: &str, task: &str, now: u64) -> ReadRequest {
        ReadRequest::sign(link, &binding(), id, task, grant(), now)
    }

    fn fresh() -> SeenRequests {
        SeenRequests::new(NOW - 100)
    }

    fn found() -> TaskOutcome {
        TaskOutcome::Found {
            revision: 3,
            status: TaskLifecycle::InProgress,
        }
    }

    #[test]
    fn a_request_is_accepted_only_as_signed() {
        let (controller, dao) = links();
        let good = ask(&controller, "r", "task:a", NOW);
        good.admit(&dao, &binding(), &fresh(), NOW + 5).unwrap();
        let edits: [fn(&mut ReadRequest); 16] = [
            |r| r.contract = 2,
            |r| r.operation = "graph.query".into(),
            |r| r.issuer.hotel = "other".into(),
            |r| r.issuer.guest = "other".into(),
            |r| r.audience.hotel = "other".into(),
            |r| r.audience.guest = "other".into(),
            |r| r.request_id = "r2".into(),
            |r| r.binding.graph_id = "other".into(),
            |r| r.binding.namespace = "other".into(),
            |r| r.task_id = "task:b".into(),
            |r| r.grant.generation += 1,
            |r| r.grant.revision += 1,
            |r| r.grant.turn_ref = "other".into(),
            |r| r.issued_at -= 1,
            |r| r.expires_at += 1,
            |r| r.signature = String::new(),
        ];
        for (index, edit) in edits.into_iter().enumerate() {
            let mut changed = good.clone();
            edit(&mut changed);
            let own = changed.binding.clone();
            assert!(
                changed.admit(&dao, &own, &fresh(), NOW).is_err(),
                "edit {index}"
            );
        }
    }

    #[test]
    fn neither_runner_can_sign_for_the_other() {
        let (controller, dao) = links();
        // The store runner signs a request, and the controller a reply.
        let mut forged = ask(&dao, "r", "task:a", NOW);
        (forged.issuer, forged.audience) = (party(CONTROLLER), party(DAO_ROLE));
        forged.signature = dao.sign(&forged.message());
        assert!(forged.admit(&dao, &binding(), &fresh(), NOW).is_err());

        let request = ask(&controller, "r", "task:a", NOW);
        let mut forged = ReadReply::sign(&controller, &binding(), &request, found());
        (forged.issuer, forged.audience) = (party(DAO_ROLE), party(CONTROLLER));
        forged.signature = controller.sign(&forged.message());
        assert!(forged.accept(&controller, &request, NOW).is_err());
    }

    #[test]
    fn a_correctly_signed_request_for_someone_else_is_refused() {
        let (controller, dao) = links();
        let mut elsewhere = binding();
        elsewhere.namespace = "another".into();
        let request = ask(&controller, "r", "task:a", NOW);
        assert!(request.admit(&dao, &elsewhere, &fresh(), NOW).is_err());
        // Same controller key, but meant for another store runner.
        let other = link(CONTROLLER, 1, "another-dao", 2);
        let request = ask(&other, "r", "task:a", NOW);
        assert!(request.admit(&dao, &binding(), &fresh(), NOW).is_err());
    }

    #[test]
    fn a_request_works_once_and_not_for_long() {
        let (controller, dao) = links();
        let seen = fresh();
        let request = ask(&controller, "r", "task:a", NOW);
        request.admit(&dao, &binding(), &seen, NOW).unwrap();
        assert!(request.admit(&dao, &binding(), &seen, NOW + 1).is_err());
        // The id alone decides, whatever else the second request says.
        let reused = ask(&controller, "r", "task:b", NOW + 1);
        assert!(reused.admit(&dao, &binding(), &seen, NOW + 1).is_err());

        for now in [NOW + REQUEST_LIFETIME_SECS, NOW - CLOCK_SKEW_SECS - 1] {
            assert!(request.admit(&dao, &binding(), &fresh(), now).is_err());
        }
        let mut long = request.clone();
        long.expires_at += 1;
        long.signature = controller.sign(&long.message());
        assert!(long.admit(&dao, &binding(), &fresh(), NOW).is_err());

        // A restarted runner has no memory, so it refuses what it may have seen.
        let restarted = SeenRequests::new(NOW);
        assert!(request.admit(&dao, &binding(), &restarted, NOW).is_err());
        ask(&controller, "r", "task:a", NOW + 1)
            .admit(&dao, &binding(), &restarted, NOW + 1)
            .unwrap();
    }

    #[test]
    fn the_request_memory_is_bounded_and_forgets_only_what_expired() {
        let (controller, dao) = links();
        let seen = fresh();
        let request = ask(&controller, "r", "task:a", NOW);
        {
            let mut ids = seen.ids.lock().unwrap();
            for index in 0..MAX_SEEN {
                ids.insert(index.to_string(), NOW + 1);
            }
        }
        assert!(request.admit(&dao, &binding(), &seen, NOW).is_err());
        request.admit(&dao, &binding(), &seen, NOW + 1).unwrap();
        assert_eq!(seen.ids.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_reply_must_match_the_request_it_answers() {
        let (controller, dao) = links();
        let request = ask(&controller, "r", "task:a", NOW);
        let good = ReadReply::sign(&dao, &binding(), &request, found());
        assert_eq!(
            good.clone().accept(&controller, &request, NOW).unwrap(),
            found()
        );
        assert!(
            good.clone()
                .accept(&controller, &request, NOW + REQUEST_LIFETIME_SECS)
                .is_err()
        );
        // Correctly signed replies to other questions.
        for other in [
            ask(&controller, "r2", "task:a", NOW),
            ask(&controller, "r", "task:b", NOW),
            ask(&controller, "r", "task:a", NOW + 1),
        ] {
            assert!(good.clone().accept(&controller, &other, NOW).is_err());
        }
        let mut elsewhere = binding();
        elsewhere.graph_id = "another".into();
        let wrong_store = ReadReply::sign(&dao, &elsewhere, &request, found());
        assert!(wrong_store.accept(&controller, &request, NOW).is_err());

        let mut edited = good;
        edited.result = TaskOutcome::Missing;
        assert!(edited.accept(&controller, &request, NOW).is_err());
    }

    #[test]
    fn a_signed_but_invalid_record_is_refused() {
        let (controller, dao) = links();
        let request = ask(&controller, "r", "task:a", NOW);
        let result = TaskOutcome::Found {
            revision: 0,
            status: TaskLifecycle::Pending,
        };
        let reply = ReadReply::sign(&dao, &binding(), &request, result);
        assert!(reply.accept(&controller, &request, NOW).is_err());
    }

    #[test]
    fn a_reply_holds_a_known_status_or_is_no_reply() {
        let (controller, dao) = links();
        let request = ask(&controller, "r", "task:a", NOW);
        for status in TaskLifecycle::ALL {
            let result = TaskOutcome::Found {
                revision: 1,
                status,
            };
            let sent = json!(ReadReply::sign(&dao, &binding(), &request, result.clone()));
            assert_eq!(sent["result"]["status"], status.as_str());
            let reply: ReadReply = serde_json::from_value(sent.clone()).unwrap();
            assert_eq!(reply.accept(&controller, &request, NOW).unwrap(), result);
            for unknown in ["open", "done", "in-progress", "Pending", ""] {
                let mut sent = sent.clone();
                sent["result"]["status"] = json!(unknown);
                assert!(serde_json::from_value::<ReadReply>(sent).is_err());
            }
        }
    }

    #[test]
    fn a_link_needs_two_guests_of_one_hotel_with_two_keys() {
        let peer = |hotel: &str, guest: &str, public_key: String| Peer {
            hotel: hotel.into(),
            guest: guest.into(),
            public_key,
        };
        let new = |peer| Link::new(party("me"), &[1; 32], peer);
        let hotel = synthetic::HOTEL;
        let link = new(peer(hotel, "dao", public_key(2))).unwrap();
        for bad in [
            peer(hotel, "dao", public_key(1)),
            peer(hotel, "me", public_key(2)),
            peer("another-hotel", "dao", public_key(2)),
            peer(hotel, "", public_key(2)),
            peer(hotel, "dao", "short".into()),
            // The identity point: every signature check would be meaningless.
            peer(hotel, "dao", format!("01{}", "00".repeat(31))),
        ] {
            assert!(new(bad).is_err());
        }
        link.ensure_started_as("me", None).unwrap();
        link.ensure_started_as("me", Some(hotel)).unwrap();
        assert!(link.ensure_started_as("other", Some(hotel)).is_err());
        assert!(link.ensure_started_as("me", Some("other")).is_err());
        let shown = format!("{link:?}");
        assert!(!shown.contains("key"), "{shown}");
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
}
