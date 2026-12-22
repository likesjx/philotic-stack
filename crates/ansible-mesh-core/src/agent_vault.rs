//! Agent vault onboarding: one Muninn vault per agent family.
//!
//! An agent *family* is one OAuth app (client ID) on the Memory resource:
//! `claude`, `codex`, `grok`, `gemini`, `muse`. Each family gets exactly one
//! dedicated vault, shared by every agent on that family's roster; saves are
//! attributed per agent with an `agent:<name>` tag (see the memory runner), so
//! there is never a vault per agent.
//!
//! This module is only the decision. [`plan_onboarding`] takes the caller's
//! identity, the policy and what already exists (recorded bindings and the
//! vaults Muninn already holds), and answers one of:
//!
//! - [`OnboardingPlan::Reuse`]: the family already has its one binding.
//!   Reconnecting always lands here and never creates anything.
//! - [`OnboardingPlan::Adopt`]: a vault with the family's name already
//!   exists in Muninn but no binding records it (the shared `claude` vault
//!   made on Dec 21 is this case). Recording the binding needs the operator.
//! - [`OnboardingPlan::Create`]: no binding and no vault. Creating the vault
//!   and its keys is a live change and needs the operator.
//! - [`OnboardingPlan::Refused`]: anything ambiguous or unproven. The planner
//!   never picks between two bindings and never takes a vault another family
//!   holds.
//!
//! Nothing here talks to Muninn, writes a key or records a binding. An
//! executor that does must first turn an `Adopt` or `Create` plan into an
//! [`ApprovedChange`] with [`approve`], which only succeeds against an
//! operator approval naming the same family and vault.

use crate::mcp_route::valid_agent_name;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// How the Hotel knows which agent is calling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IdentityProof {
    /// The issuer vouched for the client ID; the agent name was checked
    /// against that client's roster but nothing signed it. This is what the
    /// Memory endpoint has today.
    RosterChecked,
    /// The agent's identity was signed (after the sign-in release that adds
    /// signed agent identity ships).
    Signed,
}

/// One onboarding (or reconnect) request, as the Hotel attests it. The
/// family is the issuer-vouched client ID, never a caller-chosen value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnboardingRequest {
    pub family: String,
    pub agent: String,
    pub proof: IdentityProof,
}

/// The binding of one family to its one vault, as recorded in IntelliGraph.
/// Key ids only: key values never leave the Hotel's secret store.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyVaultBinding {
    pub family: String,
    pub vault: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recall_key_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember_key_id: Option<String>,
    pub roster: Vec<String>,
    pub created_at: u64,
    pub approved_by: String,
}

/// Onboarding policy, from Hotel config.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnboardingPolicy {
    /// Refuse roster-checked callers. Off until signed agent identity ships;
    /// the flow is built so this is the only switch to flip.
    pub require_signed_identity: bool,
    /// Each family's roster: the agents it may onboard.
    pub rosters: BTreeMap<String, Vec<String>>,
    /// Families another operator owns end to end (e.g. `codex`). This Hotel
    /// reuses their recorded binding but never creates or adopts for them.
    pub externally_owned: BTreeMap<String, String>,
}

/// Why onboarding stopped. Every variant is a stop to report, never a
/// fallback to something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    InvalidFamily,
    InvalidAgent,
    UnknownFamily,
    AgentNotOnRoster,
    UnsignedIdentity,
    /// More than one binding names this family; someone must pick.
    DuplicateBindings {
        vaults: Vec<String>,
    },
    /// The vault this family would use is bound to another family.
    VaultHeldByOtherFamily {
        vault: String,
        family: String,
    },
    /// The family's vault name is reserved for Hotel-internal vaults.
    ReservedVaultName {
        vault: String,
    },
    /// Another operator provisions this family; nothing recorded yet.
    ExternallyOwned {
        owner: String,
    },
}

/// What onboarding should do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnboardingPlan {
    Reuse { binding: FamilyVaultBinding },
    Adopt { family: String, vault: String },
    Create { family: String, vault: String },
    Refused(Refusal),
}

impl OnboardingPlan {
    /// True when carrying out the plan changes live state and so needs the
    /// operator's approval first.
    pub fn needs_approval(&self) -> bool {
        matches!(self, Self::Adopt { .. } | Self::Create { .. })
    }
}

/// Families are client IDs: same shape as agent names.
pub fn valid_family(family: &str) -> bool {
    valid_agent_name(family)
}

/// The one vault a family uses: its own name. Fixed, so a family can never
/// end up with a second vault under another name.
pub fn family_vault(family: &str) -> String {
    family.to_owned()
}

/// Vault names the Hotel keeps for itself (`self_*`, `user_*`, `default`).
pub fn reserved_vault(vault: &str) -> bool {
    vault == "default" || vault.starts_with("self_") || vault.starts_with("user_")
}

/// Decide what onboarding does for `request`. Pure: no I/O.
pub fn plan_onboarding(
    request: &OnboardingRequest,
    policy: &OnboardingPolicy,
    bindings: &[FamilyVaultBinding],
    muninn_vaults: &BTreeSet<String>,
) -> OnboardingPlan {
    use OnboardingPlan::Refused;

    // 1. Identity: a well-formed family the policy knows, an agent on its
    //    roster, and a signed proof once the policy asks for one.
    if !valid_family(&request.family) {
        return Refused(Refusal::InvalidFamily);
    }
    if !valid_agent_name(&request.agent) {
        return Refused(Refusal::InvalidAgent);
    }
    let Some(roster) = policy.rosters.get(&request.family) else {
        return Refused(Refusal::UnknownFamily);
    };
    if !roster.iter().any(|agent| agent == &request.agent) {
        return Refused(Refusal::AgentNotOnRoster);
    }
    if policy.require_signed_identity && request.proof != IdentityProof::Signed {
        return Refused(Refusal::UnsignedIdentity);
    }

    // 2. Existing binding: exactly one means reuse; more than one is a stop.
    let mine: Vec<&FamilyVaultBinding> = bindings
        .iter()
        .filter(|binding| binding.family == request.family)
        .collect();
    match mine.as_slice() {
        [binding] => {
            return OnboardingPlan::Reuse {
                binding: (*binding).clone(),
            };
        }
        [] => {}
        many => {
            let mut vaults: Vec<String> = many.iter().map(|b| b.vault.clone()).collect();
            vaults.sort();
            vaults.dedup();
            return Refused(Refusal::DuplicateBindings { vaults });
        }
    }

    // 3. No binding yet. Another operator's family is theirs to set up.
    if let Some(owner) = policy.externally_owned.get(&request.family) {
        return Refused(Refusal::ExternallyOwned {
            owner: owner.clone(),
        });
    }
    let vault = family_vault(&request.family);
    if reserved_vault(&vault) {
        return Refused(Refusal::ReservedVaultName { vault });
    }
    if let Some(other) = bindings.iter().find(|binding| binding.vault == vault) {
        return Refused(Refusal::VaultHeldByOtherFamily {
            vault,
            family: other.family.clone(),
        });
    }

    // 4. Adopt the family's existing vault, or create its one vault.
    if muninn_vaults.contains(&vault) {
        OnboardingPlan::Adopt {
            family: request.family.clone(),
            vault,
        }
    } else {
        OnboardingPlan::Create {
            family: request.family.clone(),
            vault,
        }
    }
}

/// The operator's yes to one change, for one family and one vault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperatorApproval {
    pub family: String,
    pub vault: String,
    pub approved_by: String,
    /// Unix seconds after which the approval no longer counts.
    pub expires_at: u64,
}

/// An `Adopt` or `Create` plan matched to an operator approval. The only
/// thing an executor may act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovedChange {
    pub plan: OnboardingPlan,
    pub approved_by: String,
}

/// Why an approval did not unlock a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalError {
    NothingToApprove,
    Mismatch,
    Expired,
}

/// Pair a plan that needs approval with the operator's approval for that
/// exact family and vault, still in date.
pub fn approve(
    plan: OnboardingPlan,
    approval: &OperatorApproval,
    now: u64,
) -> Result<ApprovedChange, ApprovalError> {
    let (family, vault) = match &plan {
        OnboardingPlan::Adopt { family, vault } | OnboardingPlan::Create { family, vault } => {
            (family, vault)
        }
        _ => return Err(ApprovalError::NothingToApprove),
    };
    if &approval.family != family || &approval.vault != vault || approval.approved_by.is_empty() {
        return Err(ApprovalError::Mismatch);
    }
    if now >= approval.expires_at {
        return Err(ApprovalError::Expired);
    }
    Ok(ApprovedChange {
        plan,
        approved_by: approval.approved_by.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> OnboardingPolicy {
        let mut policy = OnboardingPolicy::default();
        policy
            .rosters
            .insert("claude".into(), vec!["valentine".into(), "felix".into()]);
        policy.rosters.insert("grok".into(), vec!["bill".into()]);
        policy.rosters.insert("codex".into(), vec!["priti".into()]);
        policy
            .externally_owned
            .insert("codex".into(), "priti".into());
        policy
    }

    fn request(family: &str, agent: &str) -> OnboardingRequest {
        OnboardingRequest {
            family: family.into(),
            agent: agent.into(),
            proof: IdentityProof::RosterChecked,
        }
    }

    fn binding(family: &str, vault: &str) -> FamilyVaultBinding {
        FamilyVaultBinding {
            family: family.into(),
            vault: vault.into(),
            recall_key_id: Some("k-recall".into()),
            remember_key_id: Some("k-remember".into()),
            roster: vec!["valentine".into()],
            created_at: 1,
            approved_by: "jared".into(),
        }
    }

    fn vaults(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    #[test]
    fn reconnect_reuses_the_one_binding_and_never_creates() {
        let bindings = [binding("claude", "claude")];
        for agent in ["valentine", "felix"] {
            let plan = plan_onboarding(
                &request("claude", agent),
                &policy(),
                &bindings,
                &vaults(&["claude"]),
            );
            assert_eq!(
                plan,
                OnboardingPlan::Reuse {
                    binding: bindings[0].clone()
                }
            );
            assert!(!plan.needs_approval());
        }
    }

    #[test]
    fn the_existing_claude_vault_is_adopted_not_duplicated() {
        let plan = plan_onboarding(
            &request("claude", "valentine"),
            &policy(),
            &[],
            &vaults(&["claude"]),
        );
        assert_eq!(
            plan,
            OnboardingPlan::Adopt {
                family: "claude".into(),
                vault: "claude".into()
            }
        );
        assert!(plan.needs_approval());
    }

    #[test]
    fn a_new_family_gets_exactly_one_vault_named_for_it() {
        let plan = plan_onboarding(
            &request("grok", "bill"),
            &policy(),
            &[],
            &vaults(&["claude"]),
        );
        assert_eq!(
            plan,
            OnboardingPlan::Create {
                family: "grok".into(),
                vault: "grok".into()
            }
        );
        assert!(plan.needs_approval());
    }

    #[test]
    fn two_bindings_for_one_family_stop_instead_of_picking() {
        let bindings = [binding("claude", "claude"), binding("claude", "claude-2")];
        let plan = plan_onboarding(
            &request("claude", "felix"),
            &policy(),
            &bindings,
            &vaults(&[]),
        );
        assert_eq!(
            plan,
            OnboardingPlan::Refused(Refusal::DuplicateBindings {
                vaults: vec!["claude".into(), "claude-2".into()]
            })
        );
    }

    #[test]
    fn a_vault_bound_to_another_family_is_never_taken() {
        let bindings = [binding("muse", "grok")];
        let plan = plan_onboarding(
            &request("grok", "bill"),
            &policy(),
            &bindings,
            &vaults(&["grok"]),
        );
        assert_eq!(
            plan,
            OnboardingPlan::Refused(Refusal::VaultHeldByOtherFamily {
                vault: "grok".into(),
                family: "muse".into()
            })
        );
    }

    #[test]
    fn identity_is_checked_against_the_family_roster() {
        let p = policy();
        let none = vaults(&[]);
        assert_eq!(
            plan_onboarding(&request("claude", "bill"), &p, &[], &none),
            OnboardingPlan::Refused(Refusal::AgentNotOnRoster)
        );
        assert_eq!(
            plan_onboarding(&request("gemini", "nova"), &p, &[], &none),
            OnboardingPlan::Refused(Refusal::UnknownFamily)
        );
        assert_eq!(
            plan_onboarding(&request("Claude", "valentine"), &p, &[], &none),
            OnboardingPlan::Refused(Refusal::InvalidFamily)
        );
        assert_eq!(
            plan_onboarding(&request("claude", "Val entine"), &p, &[], &none),
            OnboardingPlan::Refused(Refusal::InvalidAgent)
        );
    }

    #[test]
    fn the_signed_check_switches_on_with_policy() {
        let mut p = policy();
        p.require_signed_identity = true;
        let bindings = [binding("claude", "claude")];
        let none = vaults(&[]);
        assert_eq!(
            plan_onboarding(&request("claude", "felix"), &p, &bindings, &none),
            OnboardingPlan::Refused(Refusal::UnsignedIdentity)
        );
        let mut signed = request("claude", "felix");
        signed.proof = IdentityProof::Signed;
        assert!(matches!(
            plan_onboarding(&signed, &p, &bindings, &none),
            OnboardingPlan::Reuse { .. }
        ));
    }

    #[test]
    fn externally_owned_families_reuse_but_are_never_provisioned_here() {
        let p = policy();
        assert_eq!(
            plan_onboarding(&request("codex", "priti"), &p, &[], &vaults(&[])),
            OnboardingPlan::Refused(Refusal::ExternallyOwned {
                owner: "priti".into()
            })
        );
        let bindings = [binding("codex", "codex")];
        assert!(matches!(
            plan_onboarding(
                &request("codex", "priti"),
                &p,
                &bindings,
                &vaults(&["codex"])
            ),
            OnboardingPlan::Reuse { .. }
        ));
    }

    #[test]
    fn reserved_vault_names_are_refused() {
        let mut p = OnboardingPolicy::default();
        p.rosters.insert("default".into(), vec!["a".into()]);
        assert_eq!(
            plan_onboarding(&request("default", "a"), &p, &[], &vaults(&[])),
            OnboardingPlan::Refused(Refusal::ReservedVaultName {
                vault: "default".into()
            })
        );
        assert!(reserved_vault("self_agent-x") && reserved_vault("user_likesjx"));
        assert!(!reserved_vault("claude"));
    }

    #[test]
    fn approval_must_name_the_same_family_and_vault_and_be_in_date() {
        let plan = OnboardingPlan::Create {
            family: "grok".into(),
            vault: "grok".into(),
        };
        let ok = OperatorApproval {
            family: "grok".into(),
            vault: "grok".into(),
            approved_by: "jared".into(),
            expires_at: 100,
        };
        assert_eq!(
            approve(plan.clone(), &ok, 50).map(|c| c.approved_by),
            Ok("jared".into())
        );
        assert_eq!(approve(plan.clone(), &ok, 100), Err(ApprovalError::Expired));
        let wrong = OperatorApproval {
            vault: "muse".into(),
            ..ok.clone()
        };
        assert_eq!(
            approve(plan.clone(), &wrong, 50),
            Err(ApprovalError::Mismatch)
        );
        let anonymous = OperatorApproval {
            approved_by: String::new(),
            ..ok.clone()
        };
        assert_eq!(approve(plan, &anonymous, 50), Err(ApprovalError::Mismatch));
        let reuse = OnboardingPlan::Reuse {
            binding: binding("grok", "grok"),
        };
        assert_eq!(
            approve(reuse, &ok, 50),
            Err(ApprovalError::NothingToApprove)
        );
    }

    #[test]
    fn bindings_round_trip_without_key_values() {
        let b = binding("claude", "claude");
        let wire = serde_json::to_value(&b).unwrap();
        assert_eq!(wire["recall_key_id"], "k-recall");
        assert!(wire.get("token").is_none());
        let back: FamilyVaultBinding = serde_json::from_value(wire).unwrap();
        assert_eq!(back, b);
    }
}
