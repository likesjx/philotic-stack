---
title: Google Cloud Build Keeper Runbook
doc_type: workflow
domain: tooling-execution
status: active
version: 1.0.0
keeper: Nadia
last_updated: 2027-01-01
review_date: 2027-01-01
supersedes: private draft r02
tags: [build-service, custody, admission]
related_docs:
  - WORKFLOW.md
  - ../architecture/ARCHITECTURE_STATUS.md
---

# Google Cloud Build Keeper Runbook

This is the canonical reusable operating policy, not a deployment recipe,
installed skill, standing access grant or authorization to submit a build.
Private evidence remains in the separately maintained custody record. Never
commit account identifiers, principal identities, private receipt hashes,
resource names, local custody paths or approval transcripts here.

## Accountability

The Keeper maintains evidence continuity, admission status, cost exceptions and
incident handoffs. Engineering owns recipes and implementation. An independent
reviewer accepts results; architecture approves operating boundaries. The
request coordinator obtains owner decisions. Name a billing owner before any
recurring work. These responsibilities do not confer credentials or permissions.

## Historical baseline

All classifications below were last verified through retained documentary
evidence reviewed on 2027-01-01; none is a current service-health observation.

| Capability | Evidence classification |
| --- | --- |
| Fixed local build | One independently accepted local platform-specific build; not proof of a cloud or portable runtime. |
| Public source-free cloud pilot | One successful independently accepted pilot using a dedicated keyless build identity and limited logging authority. |
| Artifact trial | Failed before issuing its intended output; an exact named-object absence check did not establish whole-bucket emptiness. No retry authority remains. |
| Native artifact proposal | Retired without qualifying uploader permissions or collision behavior. |
| Temporary artifact custody | Later cleanup evidence records removal of the empty pilot bucket and its writer binding, preserving the project and runner. Permanent purge of soft-deleted state was not verified. No active artifact destination is established. |
| Interrupted lifecycle qualification | Retired with readiness cause and cleanup unresolved; follow-on cases unrun. No replay, workaround or substitute completion is authorized. |

Private workloads, general artifact custody, hostile-input isolation,
hermeticity, production runtime qualification and deployment remain unqualified.
An available account, successful build or role label proves none of these.

## Pre-admission

1. Record a specific owner decision for one increment: input class, destination,
   identity, finite duration, concurrency, cost envelope and permitted operations.
   A monthly planning target is neither spending approval nor a hard ceiling.
2. Pin the full builder reference and digest, configuration bytes and hash,
   immutable input revision or exact source-free input, expected result and
   allowed outputs. Preserve the reviewed packet outside this policy.
3. Verify the intended project, region, keyless principal and effective minimal
   permissions through an already authorized lane. No default-account
   substitution, broader role, new credential, API enablement or access expansion
   is implied. Setup changes require separate approval.
4. Establish no conflicting attempt or unintended trigger. Select the independent
   reviewer and their existing effective permission before submission. Define
   failure, unknown-outcome, evidence and cleanup owners in advance.
5. Stop if any binding, authority, custody, capacity or spend prerequisite is
   unknown. Do not use another route around a denial or retired attempt.

## Actual start and consumed approval

Record approval scope, packet identity, project/region, principal, unique
attempt, actual provider build identifier and start time. A single-job approval
is consumed by that submission attempt. It grants no automatic retry, replacement
job, alternate recipe or subsequent build, including after failure.

If submission outcome is uncertain, hold admissions. Only separately permitted
read-only reconciliation of the exact attempt may establish whether it exists.
Do not resubmit to discover the outcome. A confirmed absence still requires a
fresh decision before another submission.

## Terminal evidence and independent acceptance

Preserve terminal state, start/finish/duration, approved minimal marker,
warnings, output identity or explicit absence, and estimated cost. Separate
reported evidence from independently verified evidence. Never include secrets,
raw sensitive logs or private source in ordinary handoffs.

Provider SUCCESS is not independent acceptance. The reviewer joins the exact
packet, input, identity and result, and records acceptance or a precise hold.
FAILURE and UNKNOWN preserve evidence and block automatic repetition. Escalate
implementation faults to engineering, evidence gaps to the reviewer and scope
changes to architecture. No currently running worker or monitoring coverage may
be inferred from an old receipt.

## Future artifact custody gate

Any future artifact increment needs separate approval and a qualified private
destination. Bind exact project ownership, public-access prevention, effective
writer/reviewer permissions, unique object names, size limits, retention and
final disposition. Prove create-only and collision behavior for the actual
upload mechanism; a role description alone is insufficient.

Require object generation, byte size, independently checked SHA256 and expected
content, plus provider-manifest identity where applicable. Retrieve the specified
generation rather than an unversioned latest object. A provider MD5 manifest is
not SHA256 acceptance. Listing or named-object absence does not prove complete
active, noncurrent and soft-deleted emptiness.

Lifecycle deletion is asynchronous. Soft-deleted bytes remain recoverable and
billable for their configured period. Record both active and soft retention;
never claim an exact expiry or permanent purge without evidence.

## Costs and ongoing health

Refresh official prices at each spending decision. Count failed/repeated build
minutes, staging, artifacts, logs, operations and egress; distinguish estimates,
available shared allowances and settled charges. Budget alerts do not guarantee
a Cloud Build spending cutoff. Do not assume a spend-cap product covers every
service or persistent charge.

After a separately approved run, and at an explicitly approved review cadence,
the Keeper uses an existing entitled read-only lane for build metadata, terminal
or queue state, effective-role drift and aggregate billing. Record last observation
time and unsupported fields. This policy installs no collector, schedule or
continuous monitoring and grants no billing access.

## Closure and continuity

Preserve private immutable receipts and an independently recoverable index.
Record accepted, failed, retired and unknown attempts separately, including
unresolved closure. Before separately approved cleanup, reconcile the exact
resource identity, dependencies and all relevant object states. Remove only the
approved temporary resources and bindings; never remove a retained project,
runner or release/rollback evidence by implication.

Every handoff states last verified evidence/time, active admission if any,
consumed approvals, unknowns, accountable resolver and next permitted action.
Uncertain cleanup stays held; it does not justify a new diagnostic or alternate
execution path. Update this policy only through reviewed versioned changes;
update private receipts independently as operational evidence changes.

## References

- [Cloud Build pricing](https://cloud.google.com/build/pricing)
- [User-managed build identity](https://cloud.google.com/build/docs/securing-builds/configure-user-specified-service-accounts)
- [Native artifact storage](https://cloud.google.com/build/docs/building/store-artifacts-in-cloud-storage)
- [Storage roles](https://cloud.google.com/storage/docs/access-control/iam-roles)
- [Lifecycle rules](https://cloud.google.com/storage/docs/lifecycle)
- [Soft deletion](https://cloud.google.com/storage/docs/soft-delete)
- [Spend-cap eligibility and limitations](https://docs.cloud.google.com/billing/docs/how-to/budgets-spend-caps)
