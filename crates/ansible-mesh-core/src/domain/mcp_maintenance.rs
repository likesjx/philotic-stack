//! Narrow approval maintenance. Never writes guest records or launch state.
use super::*;
use crate::mcp_endpoint::McpEndpointConfig;
use crate::mcp_route::McpRouteTarget;
use sha2::{Digest, Sha256};

/// Stable digest of the complete JSON configuration, including unknown fields.
pub fn endpoint_digest(value: &serde_json::Value) -> Result<String> {
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(value)?)))
}

impl GraphDomain {
    /// Compare-and-swap the endpoint and its approval index in one durable
    /// transaction. The caller must already have local OS-account administrative
    /// authority. Registered owner context is checked within the CAS snapshot;
    /// legacy registration is not independent per-agent authentication.
    pub fn extend_native_preapprovals(
        &self,
        endpoint: &str,
        expected_owner: &str,
        expected_digest: &str,
        new_expiry: u64,
        approval: &str,
        now: u64,
    ) -> Result<(String, McpEndpointConfig)> {
        anyhow::ensure!(
            !approval.trim().is_empty() && approval.len() <= 256,
            "invalid approval reference"
        );
        anyhow::ensure!(
            new_expiry > now && new_expiry <= now.saturating_add(86400),
            "expiry must be within 24 hours"
        );
        let key = Self::config_key(&format!("__mcp_endpoint__:{endpoint}"));
        let old = self.adapter.get_node(&key)?.context("endpoint missing")?;
        let raw = old
            .data
            .get("value")
            .and_then(|v| v.as_str())
            .context("endpoint malformed")?;
        let mut value: serde_json::Value = serde_json::from_str(raw)?;
        anyhow::ensure!(
            endpoint_digest(&value)? == expected_digest,
            "endpoint drift"
        );
        let config: McpEndpointConfig = serde_json::from_value(value.clone())?;
        anyhow::ensure!(config.owner_agent_id == expected_owner, "owner drift");
        anyhow::ensure!(
            config.endpoint_id == endpoint && !config.owner_agent_id.is_empty(),
            "endpoint identity mismatch"
        );
        anyhow::ensure!(
            config.preapproval_rules.len() == 2,
            "exactly two native approvals required"
        );
        let mut actions = std::collections::BTreeSet::new();
        let mut target = None;
        for rule in &config.preapproval_rules {
            anyhow::ensure!(
                matches!(
                    rule.action_pattern.as_str(),
                    "native-memory.remember" | "native-memory.recall"
                ) && actions.insert(rule.action_pattern.clone()),
                "invalid native action"
            );
            let Some(McpRouteTarget::NativeMemory {
                runner_id,
                target_node,
            }) = &rule.target
            else {
                anyhow::bail!("native destination required");
            };
            anyhow::ensure!(
                !runner_id.is_empty() && !target_node.is_empty(),
                "empty destination"
            );
            if let Some(previous) = &target {
                anyhow::ensure!(previous == &rule.target, "mixed destinations");
            }
            target = Some(rule.target.clone());
            anyhow::ensure!(
                rule.expires_at.is_some_and(|old| new_expiry >= old),
                "finite increasing expiry required"
            );
        }
        let index_key = Self::config_key(&format!("__mcp_preapproval__:{endpoint}"));
        let old_index = self
            .adapter
            .get_node(&index_key)?
            .context("approval index missing")?;
        let rules: serde_json::Value = serde_json::from_str(
            old_index
                .data
                .get("value")
                .and_then(|v| v.as_str())
                .context("approval index malformed")?,
        )?;
        anyhow::ensure!(rules == value["preapproval_rules"], "approval index drift");
        if config
            .preapproval_rules
            .iter()
            .all(|r| r.expires_at == Some(new_expiry) && r.approved_by_turn == approval)
        {
            // Explicit reconciliation after reading the current digest. No
            // durable write or version increment; permits re-enqueueing a lost
            // push. An old request digest still fails above.
            anyhow::ensure!(
                self.adapter.compare_exchange_nodes_before(
                    &[(old.clone(), old), (old_index.clone(), old_index)],
                    now,
                    new_expiry,
                )?,
                "endpoint changed concurrently"
            );
            return Ok((expected_digest.to_owned(), config));
        }
        anyhow::ensure!(
            config
                .preapproval_rules
                .iter()
                .all(|r| r.expires_at.is_some_and(|old| new_expiry > old)),
            "inconsistent renewal"
        );
        for rule in value["preapproval_rules"]
            .as_array_mut()
            .context("rules malformed")?
        {
            rule["expires_at"] = new_expiry.into();
            rule["approved_at"] = now.into();
            rule["approved_by_turn"] = approval.into();
        }
        value["updated_at"] = now
            .max(
                config
                    .updated_at
                    .checked_add(1)
                    .context("version overflow")?,
            )
            .into();
        let mut new = old.clone();
        new.data["value"] = serde_json::to_string(&value)?.into();
        let mut new_index = old_index.clone();
        new_index.data["value"] = serde_json::to_string(&value["preapproval_rules"])?.into();
        anyhow::ensure!(
            self.adapter.compare_exchange_nodes_before(
                &[(old, new), (old_index, new_index)],
                now,
                new_expiry
            )?,
            "endpoint changed concurrently"
        );
        Ok((endpoint_digest(&value)?, serde_json::from_value(value)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqlite_storage::SqliteGraphStorage;
    use std::sync::Barrier;

    fn wall_now() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }
    fn seed(graph: &GraphDomain) -> serde_json::Value {
        let value = serde_json::json!({"endpoint_id":"pilot","owner_agent_id":"owner","port":19101,
        "exposure":"local","tools":[],"allow_unauthenticated":false,"updated_at":10,
        "preapproval_rules":[
            {"action_pattern":"native-memory.remember","target":{"kind":"native_memory","runner_id":"runner","target_node":"hotel"},"approved_by_turn":"old","approved_at":10,"expires_at":100},
            {"action_pattern":"native-memory.recall","target":{"kind":"native_memory","runner_id":"runner","target_node":"hotel"},"approved_by_turn":"old","approved_at":10,"expires_at":100}
        ]});
        save(graph, &value);
        value
    }
    fn save(graph: &GraphDomain, v: &serde_json::Value) {
        graph
            .set_config_value("__mcp_endpoint__:pilot", &v.to_string())
            .unwrap();
        graph
            .set_config_value(
                "__mcp_preapproval__:pilot",
                &v["preapproval_rules"].to_string(),
            )
            .unwrap();
    }
    fn graph() -> GraphDomain {
        GraphDomain::new(Arc::new(
            SqliteGraphStorage::open(":memory:").unwrap().adapter(),
        ))
    }
    #[test]
    fn native_maintenance_preserves_unknown_fields_and_rejects_retry_drift() {
        let graph = graph();
        let now = wall_now();
        let mut value = seed(&graph);
        value["future_field"] = "preserved".into();
        save(&graph, &value);
        let digest = endpoint_digest(&value).unwrap();
        let (next, _) = graph
            .extend_native_preapprovals("pilot", "owner", &digest, now + 200, "approval", now)
            .unwrap();
        assert_ne!(digest, next);
        assert!(graph
            .extend_native_preapprovals("pilot", "owner", &digest, now + 200, "approval", now)
            .is_err());
        let actual: serde_json::Value = serde_json::from_str(
            &graph
                .get_config_value("__mcp_endpoint__:pilot")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(actual["future_field"], "preserved");
        assert_eq!(actual["preapproval_rules"][0]["expires_at"], now + 200);
    }
    #[test]
    fn native_maintenance_negative_controls_leave_both_records_unchanged() {
        for case in 0..8 {
            let now = wall_now();
            let graph = graph();
            let mut value = seed(&graph);
            match case {
                0 => value["preapproval_rules"][0]["action_pattern"] = "*".into(),
                1 => value["preapproval_rules"][0]["target"] = serde_json::Value::Null,
                2 => value["preapproval_rules"][0]["expires_at"] = serde_json::Value::Null,
                3 => {
                    value["preapproval_rules"][1]["action_pattern"] =
                        "native-memory.remember".into()
                }
                4 => value["preapproval_rules"][1]["target"]["runner_id"] = "other".into(),
                _ => {}
            }
            save(&graph, &value);
            if case == 5 {
                graph
                    .set_config_value("__mcp_preapproval__:pilot", "[]")
                    .unwrap();
            }
            let before = graph.get_config_value("__mcp_preapproval__:pilot").unwrap();
            assert!(graph
                .extend_native_preapprovals(
                    "pilot",
                    "owner",
                    &endpoint_digest(&value).unwrap(),
                    if case == 6 {
                        100
                    } else if case == 7 {
                        now + 86401
                    } else {
                        now + 200
                    },
                    "approval",
                    now
                )
                .is_err());
            assert_eq!(
                graph
                    .get_config_value("__mcp_endpoint__:pilot")
                    .unwrap()
                    .unwrap(),
                value.to_string()
            );
            assert_eq!(
                graph.get_config_value("__mcp_preapproval__:pilot").unwrap(),
                before
            );
        }
    }
    #[test]
    fn native_maintenance_concurrent_cas_has_exactly_one_winner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hotel.db");
        let first = GraphDomain::new(Arc::new(
            SqliteGraphStorage::open(path.to_str().unwrap())
                .unwrap()
                .adapter(),
        ));
        let value = seed(&first);
        let second = GraphDomain::new(Arc::new(
            SqliteGraphStorage::open(path.to_str().unwrap())
                .unwrap()
                .adapter(),
        ));
        let now = wall_now();
        let barrier = Arc::new(Barrier::new(2));
        let workers: Vec<_> = [first.clone(), second]
            .into_iter()
            .enumerate()
            .map(|(i, g)| {
                let b = barrier.clone();
                let digest = endpoint_digest(&value).unwrap();
                std::thread::spawn(move || {
                    b.wait();
                    g.extend_native_preapprovals(
                        "pilot",
                        "owner",
                        &digest,
                        now + 200 + i as u64,
                        "approval",
                        now,
                    )
                    .is_ok()
                })
            })
            .collect();
        assert_eq!(
            workers
                .into_iter()
                .filter_map(|w| w.join().ok())
                .filter(|v| *v)
                .count(),
            1
        );
        let saved: serde_json::Value = serde_json::from_str(
            &first
                .get_config_value("__mcp_endpoint__:pilot")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        let index: serde_json::Value = serde_json::from_str(
            &first
                .get_config_value("__mcp_preapproval__:pilot")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(saved["preapproval_rules"], index);
    }
    // The actual SQLite lock wait must not allow an expired rule update.
    #[test]
    fn native_maintenance_expiry_during_locked_wait_refuses_without_writes() {
        use std::sync::{mpsc, Mutex, OnceLock};
        use std::time::{Duration, SystemTime, UNIX_EPOCH};
        static BUSY_SIGNAL: OnceLock<Mutex<Option<mpsc::Sender<()>>>> = OnceLock::new();
        fn busy(attempt: i32) -> bool {
            if attempt == 0 {
                if let Some(tx) = BUSY_SIGNAL.get().unwrap().lock().unwrap().take() {
                    let _ = tx.send(());
                }
            }
            std::thread::sleep(Duration::from_millis(10));
            attempt < 1200
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hotel.db");
        let storage = SqliteGraphStorage::open(&path).unwrap();
        let graph = GraphDomain::new(Arc::new(storage.adapter()));
        let value = seed(&graph);
        let digest = endpoint_digest(&value).unwrap();
        let (started, ready) = mpsc::channel();
        *BUSY_SIGNAL.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(started);
        storage
            .raw_conn()
            .lock()
            .unwrap()
            .busy_handler(Some(busy))
            .unwrap();
        let blocker = rusqlite::Connection::open(&path).unwrap();
        blocker.execute_batch("BEGIN IMMEDIATE").unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let expiry = now + 4;
        let worker = std::thread::spawn(move || {
            graph.extend_native_preapprovals("pilot", "owner", &digest, expiry, "synthetic", now)
        });
        // A SQLite busy callback proves the CAS attempted its write transaction
        // while the other connection held the lock.
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
                < expiry
        );
        while SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            <= expiry
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        blocker.execute_batch("ROLLBACK").unwrap();
        assert!(worker.join().unwrap().is_err());
        let reopened =
            GraphDomain::new(Arc::new(SqliteGraphStorage::open(&path).unwrap().adapter()));
        let value: serde_json::Value = serde_json::from_str(
            &reopened
                .get_config_value("__mcp_endpoint__:pilot")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(value["preapproval_rules"][0]["expires_at"], 100);
        let index: serde_json::Value = serde_json::from_str(
            &reopened
                .get_config_value("__mcp_preapproval__:pilot")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(index, value["preapproval_rules"]);
        assert!(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
                > expiry
        );
    }

    #[test]
    fn native_maintenance_expiry_before_commit_rolls_back_both_records() {
        use std::time::{Duration, SystemTime, UNIX_EPOCH};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hotel.db");
        let graph = GraphDomain::new(Arc::new(SqliteGraphStorage::open(&path).unwrap().adapter()));
        let value = seed(&graph);
        let digest = endpoint_digest(&value).unwrap();
        let now = wall_now();
        let expiry = now + 4;
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (proceed_tx, proceed_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            crate::sqlite_storage::install_native_expiry_test_hook(ready_tx, proceed_rx);
            graph.extend_native_preapprovals("pilot", "owner", &digest, expiry, "synthetic", now)
        });
        ready_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_secs()
                < expiry
        );
        while SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
            <= expiry
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        proceed_tx.send(()).unwrap();
        assert!(worker.join().unwrap().is_err());
        let reopened =
            GraphDomain::new(Arc::new(SqliteGraphStorage::open(&path).unwrap().adapter()));
        let actual: serde_json::Value = serde_json::from_str(
            &reopened
                .get_config_value("__mcp_endpoint__:pilot")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        let index: serde_json::Value = serde_json::from_str(
            &reopened
                .get_config_value("__mcp_preapproval__:pilot")
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(actual, value);
        assert_eq!(index, value["preapproval_rules"]);
    }

    #[test]
    fn native_maintenance_replay_validates_without_writes() {
        let storage = SqliteGraphStorage::open_in_memory().unwrap();
        let graph = GraphDomain::new(Arc::new(storage.adapter()));
        let value = seed(&graph);
        let now = wall_now();
        let expiry = now + 200;
        let digest = endpoint_digest(&value).unwrap();
        let (next, _) = graph
            .extend_native_preapprovals("pilot", "owner", &digest, expiry, "approval", now)
            .unwrap();
        storage.raw_conn().lock().unwrap().execute_batch("CREATE TRIGGER reject_replay BEFORE UPDATE ON graph_nodes BEGIN SELECT RAISE(ABORT, 'replay wrote'); END;").unwrap();
        let (replayed, _) = graph
            .extend_native_preapprovals("pilot", "owner", &next, expiry, "approval", now)
            .unwrap();
        assert_eq!(replayed, next);
    }

    #[test]
    fn native_maintenance_storage_failure_rolls_back_first_write() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("hotel.db");
        let graph = GraphDomain::new(Arc::new(
            SqliteGraphStorage::open(path.to_str().unwrap())
                .unwrap()
                .adapter(),
        ));
        let value = seed(&graph);
        let now = wall_now();
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch("CREATE TRIGGER reject_index BEFORE UPDATE ON graph_nodes WHEN NEW.node_key='config:__mcp_preapproval__:pilot' BEGIN SELECT RAISE(ABORT,'synthetic failure'); END;").unwrap();
        assert!(graph
            .extend_native_preapprovals(
                "pilot",
                "owner",
                &endpoint_digest(&value).unwrap(),
                now + 200,
                "approval",
                now
            )
            .is_err());
        assert_eq!(
            graph
                .get_config_value("__mcp_endpoint__:pilot")
                .unwrap()
                .unwrap(),
            value.to_string()
        );
    }
    #[test]
    fn native_maintenance_owner_drift_is_checked_inside_snapshot() {
        let now = wall_now();
        let graph = graph();
        let mut value = seed(&graph);
        value["owner_agent_id"] = "new-owner".into();
        save(&graph, &value);
        // Even a current digest cannot let the previously authorized owner
        // mutate a snapshot belonging to a new owner.
        assert!(graph
            .extend_native_preapprovals(
                "pilot",
                "owner",
                &endpoint_digest(&value).unwrap(),
                now + 200,
                "approval",
                now
            )
            .is_err());
        assert_eq!(
            graph
                .get_config_value("__mcp_endpoint__:pilot")
                .unwrap()
                .unwrap(),
            value.to_string()
        );
    }
}

/// Pure validation shared with the membrane's conditional apply path.
/// This validates shape/parity, not caller authority or approval provenance.
pub fn memory_restore_value(current: &serde_json::Value, approved: &serde_json::Value, rules: &serde_json::Value) -> Result<serde_json::Value> {
    anyhow::ensure!(current["endpoint_id"]=="memory-recall" && current["owner_agent_id"]=="agent-beacon-01" && current["allow_unauthenticated"]==false,"endpoint scope");
    anyhow::ensure!(rules==&current["preapproval_rules"] && rules==&approved["preapproval_rules"] && rules.as_array().is_some_and(|a|a.len()==5 && a.iter().all(|r|r["expires_at"]==1799971200u64)),"rules drift");
    let old=approved["tools"].as_array().context("approved tools")?;
    let recalls:Vec<_>=old.iter().filter(|t|matches!(t["name"].as_str(),Some("muninn.recall"|"muninn.recall_personal"|"muninn.recall_claude"))).cloned().collect();
    anyhow::ensure!(old.len()==5 && recalls.len()==3 && current["tools"]==serde_json::json!(recalls),"recall drift");
    let names:std::collections::BTreeSet<_>=old.iter().filter_map(|t|t["name"].as_str()).collect();
    anyhow::ensure!(names==["muninn.recall","muninn.recall_personal","muninn.recall_claude","muninn.remember_personal","muninn.remember_claude"].into_iter().collect(),"tool scope");
    let mut next=current.clone();
    next["tools"]=serde_json::json!(old);
    Ok(next)
}
impl GraphDomain {
    /// Caller must enforce same-OS-account, owner-prefixed operator authority.
    /// Raw reviewed input hash is fixed by this release, never supplied by caller.
    pub fn restore_memory_tools_hot(&self, owner:&str, expected:&str, expected_rules:&str, approved_before:&str, backup:&str, attempt:&str, connection:&str, approval:&str, now:u64, expires:u64, reconcile:bool)->Result<(String,String,McpEndpointConfig)> {
        anyhow::ensure!(owner=="agent-beacon-01" && !approval.trim().is_empty() && approval.len()<=256 && uuid::Uuid::parse_str(attempt).is_ok() && uuid::Uuid::parse_str(connection).is_ok(),"authority/attempt scope");
        anyhow::ensure!(expires>now && expires<=now.saturating_add(120),"window");
        anyhow::ensure!(hex::encode(Sha256::digest(backup.as_bytes()))=="26c83a6baec982e66c0dd3db2d7194742ea300a4b77458eb8e84413c5a5f1b80","reviewed input hash");
        let wrapped:serde_json::Value=serde_json::from_str(backup)?;
        let approved=if let Some(s)=wrapped["value"].as_str(){serde_json::from_str(s)?}else{wrapped["value"].clone()};
        let key=Self::config_key("__mcp_endpoint__:memory-recall");let old=self.adapter.get_node(&key)?.context("missing endpoint")?;
        let value:serde_json::Value=serde_json::from_str(old.data["value"].as_str().context("endpoint")?)?;
        anyhow::ensure!(value["owner_agent_id"]==owner && endpoint_digest(&value)?==expected,"endpoint drift");
        let ikey=Self::config_key("__mcp_preapproval__:memory-recall");let index=self.adapter.get_node(&ikey)?.context("missing rules")?;
        let rules:serde_json::Value=serde_json::from_str(index.data["value"].as_str().context("rules")?)?;
        anyhow::ensure!(endpoint_digest(&rules)?==expected_rules && rules==value["preapproval_rules"],"rules drift");
        if reconcile {
            let intent=&old.data["memory_hot_restore_intent"];
            anyhow::ensure!(intent["attempt"]==attempt && intent["connection"]==connection && intent["approval"]==approval && intent["after"]==expected && intent["rules"]==expected_rules && intent["expires"]==expires && intent["before"]==approved_before && matches!(intent["state"].as_str(),Some("pending"|"accepted")),"intent mismatch");
            anyhow::ensure!(value["tools"]==approved["tools"] && rules==approved["preapproval_rules"],"reconcile drift");
            let original_before=intent["before"].as_str().context("intent before")?.to_owned();
            anyhow::ensure!(self.adapter.compare_exchange_nodes_before(&[(old.clone(),old),(index.clone(),index)],now,expires)?,"concurrent change");
            return Ok((expected.to_owned(),original_before,serde_json::from_value(value)?));
        }
        anyhow::ensure!(old.data.get("memory_hot_restore_intent").is_none(),"attempt already reserved");
        anyhow::ensure!(expected==approved_before,"protected approval before digest");
        let next_value=memory_restore_value(&value,&approved,&rules)?;
        let digest=endpoint_digest(&next_value)?;let config=serde_json::from_value(next_value.clone())?;
        let mut next=old.clone();next.data["value"]=serde_json::to_string(&next_value)?.into();
        next.data["memory_hot_restore_intent"]=serde_json::json!({"attempt":attempt,"connection":connection,"approval":approval,"before":expected,"after":digest,"rules":expected_rules,"expires":expires,"state":"pending"});
        anyhow::ensure!(self.adapter.compare_exchange_nodes_before(&[(old,next),(index.clone(),index)],now,expires)?,"concurrent change");
        Ok((digest,expected.to_owned(),config))
    }
}
#[cfg(test)]
mod hot_restore_tests {
 use super::*;
 fn values()->(serde_json::Value,serde_json::Value,serde_json::Value){
  let rules=serde_json::json!((0..5).map(|i|serde_json::json!({"expires_at":1799971200u64,"rule":i})).collect::<Vec<_>>());
  let old=serde_json::json!({"tools":[{"name":"muninn.recall"},{"name":"muninn.recall_personal"},{"name":"muninn.recall_claude"},{"name":"muninn.remember_claude"},{"name":"muninn.remember_personal"}],"preapproval_rules":rules});
  let current=serde_json::json!({"endpoint_id":"memory-recall","owner_agent_id":"agent-beacon-01","allow_unauthenticated":false,"port":8914,"future":"untouched","tools":old["tools"].as_array().unwrap()[..3],"preapproval_rules":rules});
  (current,old,rules)
 }
 #[test] fn exact_two_only_and_unrelated_immutable(){let (current,old,rules)=values();let next=memory_restore_value(&current,&old,&rules).unwrap();let mut parity=next.clone();parity["tools"]=current["tools"].clone();assert_eq!(parity,current);assert_eq!(next["tools"].as_array().unwrap().len(),5);assert_eq!(next["preapproval_rules"],rules);}
 #[test] fn changed_rule_or_recall_refused(){let(c,a,r)=values();let mut changed=r.clone();changed[0]["expires_at"]=0.into();assert!(memory_restore_value(&c,&a,&changed).is_err());let mut c=c;c["tools"][0]["name"]="other".into();assert!(memory_restore_value(&c,&a,&r).is_err());}
 #[test] fn wrong_owner_and_duplicate_save_refused(){let(c,a,r)=values();let mut wrong=c.clone();wrong["owner_agent_id"]="other".into();assert!(memory_restore_value(&wrong,&a,&r).is_err());let mut a=a;a["tools"][4]["name"]="muninn.remember_claude".into();assert!(memory_restore_value(&c,&a,&r).is_err());}
 #[test] fn concurrent_snapshot_refuses_and_preserves_winner() {
  let storage=crate::sqlite_storage::SqliteGraphStorage::open_in_memory().unwrap();
  let graph=GraphDomain::new(Arc::new(storage.adapter()));
  graph.set_config_value("__mcp_endpoint__:memory-recall","{\"version\":1}").unwrap();
  let key=GraphDomain::config_key("__mcp_endpoint__:memory-recall");
  let old=graph.adapter.get_node(&key).unwrap().unwrap();
  graph.set_config_value("__mcp_endpoint__:memory-recall","{\"version\":2}").unwrap();
  let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
  assert!(!graph.adapter.compare_exchange_nodes_before(&[(old.clone(),old)],now,now+60).unwrap());
  assert_eq!(graph.get_config_value("__mcp_endpoint__:memory-recall").unwrap().unwrap(),"{\"version\":2}");
 }
}
impl GraphDomain {
    pub(super) fn preserve_hot_intent_on_config_write(
        &self,
        key: &str,
        value: &str,
    ) -> Result<Option<()>> {
        if !matches!(
            key,
            "__mcp_endpoint__:memory-recall" | "__mcp_preapproval__:memory-recall"
        ) {
            return Ok(None);
        }
        let ek = Self::config_key("__mcp_endpoint__:memory-recall");
        let Some(endpoint) = self.adapter.get_node(&ek)? else {
            return Ok(None);
        };
        let mut next_endpoint = endpoint.clone();
        if endpoint.data.get("memory_hot_restore_intent").is_some() {
            next_endpoint.data["memory_hot_restore_intent"]["state"] = "invalidated".into();
        }
        let changes = if key == "__mcp_endpoint__:memory-recall" {
            next_endpoint.data["value"] = value.into();
            vec![(endpoint, next_endpoint)]
        } else {
            let ik = Self::config_key(key);
            let Some(old) = self.adapter.get_node(&ik)? else {
                anyhow::ensure!(
                    endpoint.data.get("memory_hot_restore_intent").is_none(),
                    "approval index missing with intent"
                );
                return Ok(None);
            };
            let mut next = old.clone();
            next.data["value"] = value.into();
            vec![(endpoint, next_endpoint), (old, next)]
        };
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs();
        anyhow::ensure!(
            self.adapter
                .compare_exchange_nodes_before(&changes, now, now + 5)?,
            "concurrent ordinary writer; intent retained"
        );
        Ok(Some(()))
    }
    pub fn acknowledge_memory_hot_restore(
        &self,
        attempt: &str,
        connection: &str,
        digest: &str,
        rules_digest: &str,
        applied: bool,
        now: u64,
        expected_expiry: u64,
    ) -> Result<()> {
        let key = Self::config_key("__mcp_endpoint__:memory-recall");
        let old = self.adapter.get_node(&key)?.context("endpoint")?;
        let v: serde_json::Value =
            serde_json::from_str(old.data["value"].as_str().context("config")?)?;
        let i = &old.data["memory_hot_restore_intent"];
        let expires = i["expires"].as_u64().context("expiry")?;
        anyhow::ensure!(
            now < expires
                && expires == expected_expiry
                && i["rules"] == rules_digest
                && i["attempt"] == attempt
                && i["connection"] == connection
                && i["after"] == digest
                && (i["state"] == "pending" || (applied && i["state"] == "accepted"))
                && endpoint_digest(&v)? == digest,
            "ack intent/config drift"
        );
        let ik = Self::config_key("__mcp_preapproval__:memory-recall");
        let index = self.adapter.get_node(&ik)?.context("rules")?;
        let rules: serde_json::Value =
            serde_json::from_str(index.data["value"].as_str().context("index")?)?;
        anyhow::ensure!(
            rules == v["preapproval_rules"] && endpoint_digest(&rules)? == rules_digest,
            "ack rule drift"
        );
        let mut next = old.clone();
        next.data["memory_hot_restore_intent"]["accepted_at"] = now.into();
        next.data["memory_hot_restore_intent"]["state"] =
            if applied { "accepted" } else { "refused" }.into();
        anyhow::ensure!(
            self.adapter.compare_exchange_nodes_before(
                &[(old, next), (index.clone(), index)],
                now,
                expires
            )?,
            "ack raced"
        );
        Ok(())
    }

    // "accepted" records Hotel acceptance of a staged table. The membrane may
    // never have received the reply. It is not evidence of public visibility.
    pub fn memory_hot_current(
        &self,
        attempt: Option<&str>,
        connection: &str,
        config: &serde_json::Value,
        now: u64,
    ) -> Result<bool> {
        let key = Self::config_key("__mcp_endpoint__:memory-recall");
        let old = self.adapter.get_node(&key)?.context("missing endpoint")?;
        let intent = &old.data["memory_hot_restore_intent"];
        let Some(expires) = intent["expires"].as_u64() else {
            return Ok(false);
        };
        let Some(accepted) = intent["accepted_at"].as_u64() else {
            return Ok(false);
        };
        // The short operator window bounds admission, not the lifetime of the
        // existing grants. The two named runner checks still require live rules.
        if intent["state"] != "accepted"
            || intent["connection"] != connection
            || intent["attempt"].as_str().is_none_or(str::is_empty)
            || attempt.is_some_and(|a| intent["attempt"] != a)
            || accepted >= expires
            || accepted > now
            || (attempt.is_some() && now >= expires)
            || intent["after"] != endpoint_digest(config)?
        {
            return Ok(false);
        }
        let value: serde_json::Value =
            serde_json::from_str(old.data["value"].as_str().context("config")?)?;
        let idx = self
            .adapter
            .get_node(&Self::config_key("__mcp_preapproval__:memory-recall"))?
            .context("missing rules")?;
        let rules: serde_json::Value =
            serde_json::from_str(idx.data["value"].as_str().context("rules")?)?;
        if value != *config
            || rules != value["preapproval_rules"]
            || intent["rules"] != endpoint_digest(&rules)?
        {
            return Ok(false);
        }
        // Both normal writers invalidate this node, even on an identical value.
        Ok(self
            .adapter
            .get_node(&key)?
            .is_some_and(|n| n.data == old.data))
    }
}

#[cfg(test)]
mod hot_ack_tests {
    use super::*;
    #[test]
    fn actual_ack_then_ordinary_writer_invalidates_without_erasing_attempt() {
        let storage = crate::sqlite_storage::SqliteGraphStorage::open_in_memory().unwrap();
        let g = GraphDomain::new(Arc::new(storage.adapter()));
        let value = serde_json::json!({"preapproval_rules":[1,2,3,4,5],"tools":["synthetic"],"updated_at":1});
        let rules = value["preapproval_rules"].clone();
        g.set_config_value("__mcp_endpoint__:memory-recall", &value.to_string())
            .unwrap();
        g.set_config_value("__mcp_preapproval__:memory-recall", &rules.to_string())
            .unwrap();
        let key = GraphDomain::config_key("__mcp_endpoint__:memory-recall");
        let mut node = g.adapter.get_node(&key).unwrap().unwrap();
        let digest = endpoint_digest(&value).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        node.data["memory_hot_restore_intent"] = serde_json::json!({"attempt":"synthetic-attempt","connection":"synthetic-connection","after":digest,"rules":endpoint_digest(&rules).unwrap(),"expires":now+60,"state":"pending"});
        g.adapter.upsert_node(&node).unwrap();
        assert!(
            g.acknowledge_memory_hot_restore(
                "synthetic-attempt",
                "wrong",
                &digest,
                &endpoint_digest(&rules).unwrap(),
                true,
                now,
                now + 60
            )
            .is_err()
        );
        g.acknowledge_memory_hot_restore(
            "synthetic-attempt",
            "synthetic-connection",
            &digest,
            &endpoint_digest(&rules).unwrap(),
            true,
            now,
            now + 60,
        )
        .unwrap();
        assert!(
            g.memory_hot_current(
                Some("synthetic-attempt"),
                "synthetic-connection",
                &value,
                now
            )
            .unwrap()
        );
        assert!(
            !g.memory_hot_current(None, "replacement", &value, now)
                .unwrap()
        );
        assert!(
            !g.memory_hot_current(
                Some("synthetic-attempt"),
                "synthetic-connection",
                &value,
                now + 60
            )
            .unwrap()
        );
        assert!(
            g.acknowledge_memory_hot_restore(
                "synthetic-attempt",
                "synthetic-connection",
                &digest,
                &endpoint_digest(&rules).unwrap(),
                true,
                now + 60,
                now + 60
            )
            .is_err()
        );
        g.set_config_value("__mcp_preapproval__:memory-recall", &rules.to_string())
            .unwrap();
        assert!(
            !g.memory_hot_current(
                Some("synthetic-attempt"),
                "synthetic-connection",
                &value,
                now
            )
            .unwrap()
        );
        let actual = g.adapter.get_node(&key).unwrap().unwrap();
        assert_eq!(
            actual.data["memory_hot_restore_intent"]["attempt"],
            "synthetic-attempt"
        );
        assert_eq!(
            actual.data["memory_hot_restore_intent"]["state"],
            "invalidated"
        );
        assert!(
            g.acknowledge_memory_hot_restore(
                "synthetic-attempt",
                "synthetic-connection",
                &digest,
                &endpoint_digest(&rules).unwrap(),
                true,
                now,
                now + 60
            )
            .is_err()
        );
    }

    #[test]
    fn identical_endpoint_writer_before_ack_prevents_acceptance() {
        let storage = crate::sqlite_storage::SqliteGraphStorage::open_in_memory().unwrap();
        let g = GraphDomain::new(Arc::new(storage.adapter()));
        let value = serde_json::json!({"preapproval_rules":[1,2,3,4,5],"tools":["synthetic"],"updated_at":1});
        let rules = value["preapproval_rules"].clone();
        g.set_config_value("__mcp_endpoint__:memory-recall", &value.to_string())
            .unwrap();
        g.set_config_value("__mcp_preapproval__:memory-recall", &rules.to_string())
            .unwrap();
        let key = GraphDomain::config_key("__mcp_endpoint__:memory-recall");
        let mut node = g.adapter.get_node(&key).unwrap().unwrap();
        let digest = endpoint_digest(&value).unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        node.data["memory_hot_restore_intent"] = serde_json::json!({"attempt":"synthetic-attempt","connection":"synthetic-connection","after":digest,"rules":endpoint_digest(&rules).unwrap(),"expires":now+60,"state":"pending"});
        g.adapter.upsert_node(&node).unwrap();

        g.set_config_value("__mcp_endpoint__:memory-recall", &value.to_string())
            .unwrap();
        assert!(
            g.acknowledge_memory_hot_restore(
                "synthetic-attempt",
                "synthetic-connection",
                &digest,
                &endpoint_digest(&rules).unwrap(),
                true,
                now,
                now + 60
            )
            .is_err()
        );
        assert!(
            !g.memory_hot_current(None, "synthetic-connection", &value, now)
                .unwrap()
        );
    }
}
