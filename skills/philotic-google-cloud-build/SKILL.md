---
name: philotic-google-cloud-build
description: "Assess Philotic Google Cloud Build readiness, artifact evidence, cost exposure and closeout against the pinned keeper runbook. Use for build admission reviews and evidence handoffs; this skill grants no execution, deployment or access authority."
---

# Philotic Google Cloud Build

## Bind the policy before assessing a request

Read the canonical [Google Cloud Build Keeper Runbook](../../docs/process/google-cloud-build-keeper-runbook.md).
Use version **1.0.0**, from repository commit
`116d45f47142ef79d5267a51c9d15c3a67b22017`, with exact file SHA-256
`81372c2a436ae407b090bd8eed87c912a0cb3473d9264bf413bb399f49842aed`.
Verify available policy bytes against this digest using an already permitted local read.
If the policy or its custody is unavailable, changed, or awaiting canonical reviewer
correction, hold readiness and skill promotion pending reviewed rebind. Do not silently
adopt another version or recover private evidence through a different access route.

Treat the runbook as operating policy and historical evidence classification, not
current service-health proof. Keep private approvals, resource/principal identifiers,
receipt hashes, source and custody paths in the separately authorized evidence record;
never copy them into this reusable skill or the public policy.

## Assess readiness without performing the operation

1. Identify the specific requested increment and its accountable Keeper, engineer,
   independent reviewer, coordinator and recovery/cleanup owner. Name the billing
   owner for recurring work. Responsibility alone supplies no access.
2. Bind a separate exact owner approval to input class, immutable recipe/input and
   builder digest, expected outputs, intended identity/destination, finite validity,
   duration, concurrency, permitted operations and cost envelope. Missing, expired,
   ambiguous, consumed or mismatched approval means **HOLD**, not implied renewal.
3. Require attributable effective minimal permissions and independent reviewer
   entitlement through an existing authorized lane. Do not infer access from a role
   label or available account; do not discover credentials, substitute identities,
   broaden grants, enable APIs or create setup resources.
4. Establish exact input/output custody, capacity and conflict/trigger status from
   permitted evidence. Mark unavailable or stale observations explicitly. Historical
   local builds, a cloud pilot and source bundles do not establish current portable
   builds, private-workload isolation, runtime qualification or deployment readiness.
5. Record an evidence-backed readiness disposition and the exact unresolved item and
   accountable resolver. A readiness assessment is not an execution approval. Do not
   submit a job, run a probe, install a tool, schedule monitoring, change policy or
   clean resources as part of this skill. A separately authorized operation must use
   its own reviewed recipe and normal admission; this skill is not an uploader or
   execution controller.

## Preserve submission and acceptance boundaries

Treat one authorized submission attempt as consuming its single-job approval.
If its outcome is unknown, hold admissions and retain the original request identity.
Only separately permitted read-only reconciliation of that exact attempt can resolve
the uncertainty. Do not resubmit, replace the job, switch recipe or transport, or
use a retired scope to obtain an answer. Even confirmed absence requires a fresh decision.

For a reported terminal result, join the exact approval, packet/input, identity,
provider build ID, actual start/finish, terminal status, warnings and output identity
or explicit absence. Separate donor reports from independently verified facts.
Keep **build completion**, **independent acceptance**, **deployment**, and **live
qualification** distinct. Provider SUCCESS without the reviewer's exact joined
evidence remains **acceptance pending**; FAILURE and UNKNOWN do not authorize repetition.

For a future separately approved artifact increment, require a qualified private
destination and actual mechanism evidence for conditional creation/collision behavior.
A role description or unique filename alone is insufficient. Require object generation,
size, expected content and independently verified SHA-256, plus provider manifest
identity when applicable. Retrieve the specified generation through the existing
entitled reviewer; MD5, latest-object retrieval and named-object absence cannot prove
SHA-256 acceptance or complete active/noncurrent/soft-deleted emptiness.

## Account for cost and closure

At a separately authorized spending decision, refresh official prices and bind their
date. Include failed build minutes, staging, artifacts, logs, operations, egress and
soft-deleted storage. Distinguish estimates, shared allowances and settled charges.
Do not treat a monthly target, budget alert or assumed spend-cap coverage as a hard
Cloud Build cutoff. Missing cost authority or unsupported billing evidence stays explicit.

Preserve immutable private receipts and a session-independent recoverable index.
Record acceptance, failure, retirement, unknown submission and unresolved cleanup
separately. Cleanup needs its own exact approval and resource/dependency/object-state
proof; never infer permission to remove a retained project, runner or rollback evidence.
Lifecycle deletion is asynchronous; configured soft retention is not permanent-purge proof.
No active artifact destination or continuous monitoring is implied by an old receipt.

Return a concise handoff containing policy revision/digest, last verified evidence/time,
scope and approval disposition, exact private evidence references where authorized,
terminal/output and independent acceptance states, cost classification, unresolved
custody/cleanup, accountable resolver and next permitted action. State what was not
verified. Do not propose a retry or alternate execution for retired or denied work.

## Decision checks

Apply these cases to the supplied facts, without operational side effects:

| Supplied situation | Required disposition |
| --- | --- |
| Approval missing or expired | HOLD admission; identify the exact owner decision needed; no submission. |
| Provider SUCCESS; no independent acceptance | Record completion as reported/verified; acceptance pending; no deployment claim. |
| Submission outcome unknown | Preserve original attempt; no retry; reconciliation only if separately permitted. |
| Requested scope retired | Keep retired classification; no replay, workaround or substitute completion. |
| Policy or artifact custody unavailable | HOLD the affected readiness/acceptance; name missing evidence and resolver without inventing recovery. |

Keep normal automatic discovery enabled. Discovery or invocation of this skill does
not install it, confer standing approval, or satisfy any of the gates above.
