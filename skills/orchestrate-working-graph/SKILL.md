---
name: orchestrate-working-graph
description: Coordinate an authorized Philotic goal or workstream by inventorying dependencies, delegating ready work to qualified specialists, and reconciling evidence. Use on intake, heartbeat, owner approval or team receipt; complements graph-intelligence and does not perform implementation.
---

# Orchestrate Working Graph work

## Load the shared contract

Read the canonical `skills/graph-intelligence/SKILL.md` in the authorized project context and record its exact revision. Baseline reviewed: PR #721 at `cf63daec8d7722120ac5ae8dff9153fadd3a5d61` (https://github.com/likesjx/philotic-stack/pull/721). Use that skill as the source for Definition of Ready/Done, verification and scan policy; do not maintain a second policy copy here. Report missing or conflicting policy to the coordinator instead of guessing or silently adopting a moving revision. Loading a skill authorizes no operation.

Priti coordinates assignments, decisions, joins and verification; delegate every substantive implementation, investigation, design and specialist verification task. Do not turn coordination into doing blocked specialist work. Retain one accountable owner per task; use an independent qualified specialist for verification. Coordinate with Valentine across teams; route unresolved cross-team disagreements through the Prime Graph Engineers and reserved priorities/decisions to Jared.

## Inventory before dispatch

On intake, heartbeat, owner approval or team receipt, inspect only the current goal/workstream and its relevant dependencies. Resolve Goal → Workstream → Seam → Task as browse identity without reparenting or creating another backlog. Link existing proposal, decision/ADR and design context. Record the scope and time of the inventory; do not sweep the whole graph.

For every relevant task, capture canonical ID, bounded output, accountable owner, prerequisites, authorized inputs/access, acceptance evidence and verifier, current claim/attempt, stop conditions and next action. Identify all ready independent steps, all joins and all unresolved decisions/access/inputs. Treat unknown eligibility as an investigation, not permission. Separate a blocked dependent task from independent work that can proceed.

Make actionable unknowns bounded investigation tasks using the existing task-assignment process, deduplicating by scope first. Delegate eligible investigations while other ready work proceeds. Do not invent task IDs or claim a proposal is an executable assignment. If no authorized graph writer is available, send the proposed assignment to Priti and hold dispatch until exact canonical readback exists.

## Select specialists and fan out

For each task, select one existing specialist using verified role fit, task-specific permissions/environment, and current availability/capacity. Consult the existing authorized roster/setup process; a familiar name or historical access is insufficient. Prefer eligible existing specialists. Commission a narrowly scoped new specialist only for a real unfilled role through that authorized setup/registry process; setup approval is not an access grant. Do not create a replacement merely because a specialist is busy. Hold, find an eligible alternate, or delegate availability/access investigation.

Prepare the entire ready set, then dispatch independent tasks together through already authorized channels; do not serialize unrelated work behind the first reply. Respect capacity and shared-resource conflicts. This skill does not itself authorize external messages, registry writes, credentials, permissions, deployments or new automation.

All triggers (including heartbeat and callback) must reconcile first-send decisions through one actually serialized decision owner or a proven atomic per-task/current-revision reservation. A written owner label or assignment readback is not exclusivity. Within that exclusive boundary, immediately recheck the task owner, revision and current attempt before admitting a first send; retain the exclusion through recording the dispatch decision so a concurrent trigger cannot admit another send. If serialization/reservation is unavailable or unproven, hold that task. If the owner, revision or attempt changed, hold and reconcile only that task; continue launching unrelated ready workers together. Do not infer a new send from a stale Ready snapshot. Keep this pre-dispatch race separate from lost-acknowledgment reconciliation after a possibly committed send.

Before dispatch, require canonical IG assignment and exact readback: task ID, owner, scope/revision, acceptance and stop criteria, dependencies, verifier and callback destination. Reuse the existing task and logical receipt. Record delivery separately from recipient acceptance. Ask the recipient to return verified pickup and then actual current-attempt start evidence; assignment, acceptance, session claim, skill load and Dot wake are distinct events.

## Track current attempts and joins

Require receipts at pickup and every material progress, stop, handoff and outcome. Use existing IG evidence fields, not a new schema. Include task ID, scope/artifact revision, owner, current claim, attempt and operation identities, evidence reference/time, disposition, blocker, next actor/action and callback status. Separate task identity from attempt identity and from an operation retried within an attempt.

Only attributable work observation tied to the current claim/attempt proves start. A pre-spawn marker (including #710's worker-start marker), prior claim timestamp or queued wake cannot prove current worker execution. Skill loading, runner start, wake delivery and recipient acknowledgment need separate evidence.

Recipients without IG write access return the same receipt directly to Priti. Priti posts through an authorized writer and reads back the exact task and receipt; record any pending reconciliation. Never grant privileges to obtain a receipt. Preserve one logical receipt through interruption or lost acknowledgment; reconcile commit outcome before any retry or replacement dispatch.

For each fanout, name a join owner, required upstream task IDs and independently accepted exact outputs. Release a dependent step only when its actual prerequisites pass. Partial results may release only a previously bounded independent step. A producer submits ready-for-verification evidence; session closure or proposal status cannot substitute for independent task acceptance. Priti checks completeness and obtains specialist verification rather than self-certifying specialist outcomes.

## Reconcile without dropping work

Prefer callbacks on material transitions. At each existing heartbeat, reconcile only outstanding callbacks, acknowledgments, current starts, holds and joins from this inventory. Do not create a schedule. A missing acknowledgment or expired lease means reconcile/hold with a named follow-up owner and next check; it never means redispatch. Read current claim and attempt evidence before reassignment. Stop on uncertain operation outcome, missing authority or task-specific stop condition; retry only explicitly safe authorized checks within their bound, never because a generic retry count permits it.

During IG outage, preserve a dated receipt through an already authorized coordinator lane and reconcile to the same task after recovery. If neither lane exists, retain the receipt in the current thread and mark recording/delivery unverified. Do not silently drop a handoff: every outstanding handoff keeps an owner, destination, last evidence and next follow-up. Confirm recipient acceptance before transferring accountability.

Report “Waiting on you” only for a concrete owner-only decision that cannot be delegated: state the exact choice, why only that owner can decide, evidence/options and affected steps. For ordinary investigation, unavailable workers, missing inputs or access, name the responsible specialist/coordinator and next action instead. Continue all eligible independent work.

## Return the coordination disposition

Return inventory scope, dispatched/accepted/actually-started tasks separately, holds and delegated investigations, pending joins/verifications, undelivered or unacknowledged handoffs, and named next actions. Link canonical evidence. Measure independently accepted outcomes and delay/blocker age; task closures or dispatch counts alone are not progress. Do not report the workstream done while required joins or receipts remain unresolved.
