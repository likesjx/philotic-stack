# Ansible Mesh Architecture Separation Task List

## VPS accounts and approval-state isolation — 2026-11-14

Test-only. Specs: `proposal:bill-vps-account-separation-20261114` slice A1 and `proposal:bill-owner-approval-hotel-verifier-20261114` slice S0.

- [x] Ansible role `vps_account_separation` with `jared-admin`, `philotic-approval`, and one `agent-<name>` account per roster entry. Sudoers allowlist. Flags `vps_accounts_narrow_deploy` and `vps_accounts_harden_sshd` default off.
- [x] [Deploy user dependency audit](operations/DEPLOY_USER_DEPENDENCY_AUDIT.md).
- [x] Approval broker stub, burn store, guest env scrub, hotel unit `InaccessiblePaths`. No S1 verifier.
- [ ] Live steps in [the runbook](operations/VPS_ACCOUNT_CUTOVER_RUNBOOK.md). Each one needs Jared's approval. Not started.
- Muninn bootstrap was unreachable from this cloud session (no frontdoor token, local listener refused). Continuity for this slice is the exported spec plus the repo. Recheck Muninn before a memory-dependent decision.

## LifeGraph recall provenance — 2026-11-05

- Local follow-on from develop `4c30a79f`: retain typed ranked evidence, source/passage and retrieval provenance; preserve authority and differing evidence during deduplication under existing complete-record budgets. [Contract](architecture/LIFE_GRAPH_RECALL_PROVENANCE.md).
- Local qualification: 695 Philote, 44 memory-core, 228 graph-contract and 57 runner/provider tests, plus three protected actual-process acceptance tests passed. Independent review and publication coordinated separately. No memory migration, deletion, new gateway or deployment.

## Automatic recall outcome contract (2026-11-05)

Implemented on `codex/automatic-recall-status`, based on merged develop `8fa2a79f`: bounded per-lane outcomes distinguish scoped no-match from incomplete recall without changing retrieval or candidate write authority. See [contract](architecture/AUTOMATIC_RECALL_STATUS.md). Integrated via [PR #691](https://github.com/likesjx/philotic-stack/pull/691) at develop `4c30a79f`; independent review and all eight exact-head checks passed. No deployment.

## Runner-owned native graph tools — 2026-11-05

- Local implementation: LifeGraph owns the `life.view.node@1` recall definition; the existing datasource lifecycle advertises it, the hotel validates enrollment/version/scope and routes directly, and MCP projects the authorized live subset. [Architecture, evidence and limits](architecture/NATIVE_GRAPH_TOOLS_PROPOSAL.md).
- Real-component composition passed through actual hotel/UDS, HTTP MCP, LifeGraph runner and disposable Memgraph, including denied access and runner/hotel restarts. Integration also fixed orphaned MCP listener tasks and epoch lease renewal.
- Integrated: [PR #690](https://github.com/likesjx/philotic-stack/pull/690), merge `8fa2a79f`, with all 13 exact-head CI checks passing. Pending: intended-client acceptance and separately authorized deployment. Semantic recall and cross-hotel descriptors remain follow-ups. No production access, credentials or endpoint changed; grant-file recovery belongs to the other workstream.
- Review qualification: token and endpoint revocation now hide discovery and deny calls even with stale membrane policy; the stale-token test exposed and fixed caller-unbound descriptor lookup. Local old/current hotel-runner binary matrix passes all four cells. Metadata-only native policy events and synthetic leakage canaries are qualified; no global redaction boundary or capture activation is claimed. Preserve pre-model Muninn/LifeGraph hooks; track explicit successful no-match and candidate-memory provenance as follow-on contracts in the proposal.

## Native endpoint preapproval maintenance — 2026-11-03

- Focused draft: hotel-owned atomic expiry update preserves guest/PID/generation/listener state; full provisioning now mints an incarnation to fence delayed maintenance across recreation. [Protocol, tests, limits and rollout](native-preapproval-maintenance.md).
- Qualification: local storage, IPC, actual-child/concurrent-supervisor and membrane negative cases; exact-head Linux qualification remains reported in PR checks. No production installation or grant extension in this work.
- Next: independently reviewed exact package, separate runtime replacement approval and live effective-state verification. OAuth connection evidence is separate from memory round-trip acceptance; no personal data was read. Muninn/graph bootstrap and harness telemetry deferred under task restrictions.

## Native memory capture vertical slice — 2026-10-29

- Scope: authenticated membrane → signed fixed request → destination router/guest → native observation remember/recall. First intended client Percival/dot, then Claude; no callable dot connector or live capture is claimed. Preserve source content, stable IDs, owner/subject/authenticated writer/provenance. No enrichment, confirmed fact/goal edits, consolidation or unrelated-agent recovery.
- Implemented in `crates/native-memory`, opt-in `NativeMemory` routing and local issuer configuration in membrane-mcp. Real Ed25519/SHA-256 and transactional SQLite replay/receipt state; no Muninn backend/auth hop or paid provider call. [Proposal/rollout effects](architecture/NATIVE_MEMORY_CAPTURE_PROPOSAL.md), [reproduction/limitations](../crates/native-memory/README.md).
- Verification: native signatures, tampering, scope/provider denial, idempotent retries/restart replay, expiry/revocation/policy changes, rollback/cancellation/malformed inputs; real membrane dispatch/router composition and temporary binary IPC smoke. Affected crate regression and Clippy results reported with exact publication SHA. Full aiua/network/connector/production acceptance remains open.
- Authority: user explicitly requested implementation/testing/publication and scoped draft PR. No merge, deployment, real keys/grants, private data, service restoration or network/security changes. Muninn recall/graph telemetry remain deliberately deferred under no-personal-memory/no-live-operation restrictions; repository/task evidence only, recheck before a memory-dependent decision.
- Qualification checkpoint: head 803af325 passed all eight CI workflows, including real aiua composition and disposable Memgraph snapshot/WAL crash recovery; 656 local tests passed plus explicit composition. See [qualification](architecture/NATIVE_MEMORY_QUALIFICATION.md). These do not qualify installed production or physical power loss.
- Packaging follow-up: required Linux native-memory release entry and exact-head candidate archive/checksum/provenance verification added to Native Memory Capture CI; artifact outcome reported by exact new SHA. No release tag or deployment. First pilot is VPS-local ingress/runner, pending live metadata. Port 8913 withdrawn. SSH metadata attempt blocked before connection; do not retry or route around it. Dot-specific availability and account auth remain unknown.
- B7 compatibility follow-up: real ProvisionMcpEndpoint replaces fixture endpoint injection; rejects wrong owner, preserves unrelated endpoint, and verifies startup replay plus capture/recall. B7 needs a five-line native route enum backport and hotel restart for deployment, not just new guests. Separate backport branch/CI owns that artifact; no broad hotel upgrade. Standard approved read-only SSH later succeeded; running executable inspection was denied and not retried. Existing personal discovery returns 502; no repair authorized.
- Next: resolve live owner/node/port/database/durability metadata and actual dot connection, then agree precise activation effects. Migration/sharding and LifeGraph semantic enrichment remain full-target later work. Original checkout's Telegram edit untouched.

## Bounded project-guidance repair — 2026-10-24

Publication phase: after local review at `6a8dfeadea82fe32268bf7284955b811cf4a5c1b`, the owner explicitly approved publishing this branch, a draft PR into develop, exact-revision CI/review, and merge only after those pass. Earlier local-only restrictions below describe the implementation phase; production, memory, graph, grants and unrelated-checkout restrictions remain in force. Current develop is integrated while preserving its concurrent task entries. `.github/workflows/guidance-contract.yml` adds a dedicated exact-head offline guidance gate; PR/merge evidence will be reported from GitHub rather than inferred from local checks.

- Implemented locally: conditional installed-runtime gate, bounded diagnosis, end-to-end closeout, approval handoff evidence, and Muninn restore/defer/reconcile guidance. See [AGENTS](../AGENTS.md), [closeout](../skills/philotic-slice-closeout/SKILL.md), and [memory recovery](../skills/muninn-memory-habit/SKILL.md#recovery-and-temporary-defer).
- Authority: owner request “Implement the skills and rules”, carried by the bounded delegation from thread `01a1576b-fa36-768d-bd1f-bab7704e800f`; refined by “I do want to push the use of muninn but there should be a clear defined way to get it back up and to know when to make sure it’s up versus when to defer it”. Scope: local guidance edits, isolated checks and scoped commit on mbp-jane. No SSH, production, credentials, personal memory, grants, deployment, restarts, external-agent contact, app approval-rule changes, push or merge. This is not authorization to retry the denied production action.
- Missing continuity: no Muninn recall or recovery was attempted under this task's restrictions. Owner: repository owner; recheck at the next meaningful checkpoint or before any memory-dependent decision, subject to fresh target-access authorization. Repository/task evidence supports only this repair. No memory delta written and no recovery/recall claim made.
- Validation: `python3 scripts/tests/test_guidance_contract.py` passes eight offline checks, including compiling the actual pure Rust client and Antigravity workspace-hook renderers, rejecting known contradiction/order mutations, comparing all six generated projections byte-for-byte with canonical renderer output, and Check Engine outage/read-only/healthy-closeout scenarios. `python3 scripts/render_guidance_projections.py` is the exact-output check; `--write` performs the bounded local refresh. Independent `rustfmt --check` and `git diff --check` also pass. Full application build/live acceptance remains untested; prose tripwires are not a proof of arbitrary future semantic consistency.
- Adoption: Codex discovers root AGENTS and its skill links; no `.agents/skills` exists in this snapshot. Claude's `.claude/skills/*` links resolve to canonical `skills/*`; root CLAUDE references the recovery contract and its checked-in harness projection is refreshed. The five checked-in Gemini workspace hooks are also refreshed. The managed `.claude/CLAUDE.md` import wrapper and settings are unchanged. Shared generator changes cover Codex, Claude, Gemini/Antigravity and Windsurf. Home-directory projections and graph desired/rendered/observed state were neither read nor changed. No default branch is changed and no running client adoption is claimed.
- Paired repository: inspected local `likesjx/jaredlikes-com` checkout at `37696c02564add6319c3d6ae7f74331d30d67a3d`; its tracked CLAUDE guidance has no conflicting Muninn bootstrap or installed-runtime gate and no tracked AGENTS/skill surface requiring this repair. No paired edit or machine-specific reference added. This is a local-snapshot assessment, not a claim about unpublished or newer remote guidance.
- Delivery status: implemented, isolated-tested and independently reviewed locally; not integrated, published, deployed or live-verified. Runtime/operator entrypoint/configuration/rollback are unchanged by this guidance slice. Exact existing CI workflow is not changed or run; offline command above is the validation entrypoint. Remaining steps: publish/PR to develop when authorized, CI on that exact revision, merge, then build/apply/verify generated harness projections in separately authorized environments. Live Claude recall remains outstanding and is not closed by this slice. No harness trial or graph/memory telemetry was run under the no-live-integration restriction.

Offline scenario review (synthetic evidence only; not production acceptance):

| Scenario/evidence | Required result under repaired guidance | Review |
|---|---|---|
| Existing qualified artifact/process/config; no release | Inspect unchanged runtime without install/restart prerequisite | Pass |
| Same PID after supported config reload, effective revision confirmed | Accept configuration proof; no binary replacement required | Pass |
| New binary on disk but old executable/process still serves | Fail running-artifact gate; do not claim deployment/live verification | Pass |
| Runtime slice tested but required CI workflow absent from release | Mark integration/release incomplete, name exact missing workflow | Pass |
| Approved action rejected by tool before execution | Record denial separately from consent; no alternate-tool retry | Pass |
| Owner-authorized Muninn repair; recall unavailable and prohibited | Repository/task evidence only, explicit scope/owner/recheck; no memory access | Pass |
| Code slice complete but Claude recall never observed | Slice may close locally; overall live objective remains open | Pass |
| Decision needs missing durable history | Pause dependent decision; independent checks may continue | Pass |
| Authorized local transient recovery; protocol and needed functional probe succeed | Recovery verified only for that target/operation; reconcile continuity | Pass |
| Auth/broker failure despite reachable service | Preserve category; seek authorized correction, no blind local restart | Pass |
| Independent isolated work during outage | Explicit temporary defer, owner and recheck before dependent work/checkpoint | Pass |
| PID exists or HTTP succeeds but protocol/recall fails | No healthy/recovered/live-recall claim | Pass |
| Wrapper hides helper's auth failure as generic timeout | Test assembled entrypoint and preserve category; revise hypothesis | Pass |

Independent native reviewer `independent_guidance_review` inspected commit `5d583a3ed8b193a07f7c472f224b008fae1e1d11` and requested four corrections: Antigravity gate ordering/coverage, recall delegation authority, canonical memory-protocol alignment, and contradiction detection. All were fixed and the reviewer confirmed commit `fd85ed9ea97794879d4aabb33ec3a845f1ea3b6b`. The first three affect safe bootstrap/memory-repair semantics: evaluate restrictions before bootstrap, never turn defer approval into memory-access authority, and permit only bounded independent work while dependent work stays paused. The fourth strengthens regression evidence. No external Claude contact or live operations were used. Memory recovery remains deferred under the unchanged access restrictions; recheck before any memory-dependent action.

### Offline projection refresh

The owner subsequently approved closing the local adoption gap. `scripts/render_guidance_projections.py --write` compiles only the canonical pure Rust renderers from `crates/philotic-web/src/harness.rs` in a temporary directory and refreshes exactly:

- `.claude/harness/claude-local.md`
- `.agents/workflows/gemini-antigravity-harness.md`
- `.agents/workflows/gemini-architect-harness.md`
- `.agents/workflows/gemini-implementer-harness.md`
- `.agents/workflows/gemini-reviewer-harness.md`
- `.agents/workflows/gemini-verifier-harness.md`

All six now match exact renderer output. Existing role/skills and Gemini reference strings are preserved; the tool does not follow the referenced home paths. It rejects redirected projection paths. No manual managed-wrapper edits, graph database, settings, memory, credentials, service or network operations are involved. This is a local content refresh, not live graph convergence. The independent native reviewer approved this refresh after rerunning seven checks, verifying preserved inputs, and confirming synthetic contradictory output is detected and symlink redirection is rejected; no concrete findings remain.

Remaining adoption: publish this branch and integrate through develop/CI only when authorized. Other checkouts then need the integrated revision. If registered runtime harness state or external projections must also converge, the existing `phil graph harness apply <harness-id>` followed by `phil graph harness verify <harness-id>` requires separate scope: the CLI opens the configured graph database, updates graph projection state, and writes adapter targets. For `claude-local`, apply also updates `.claude/settings.json` and may remove the stale hook from `.claude/settings.local.json`; none of that ran here. For `gemini-antigravity`, `gemini-architect`, `gemini-implementer`, `gemini-reviewer`, and `gemini-verifier`, apply writes `~/.gemini/antigravity/philotic/harnesses/<id>/GEMINI_HARNESS.md` and the workspace hook. Codex's registered harness target is `~/.codex/philotic/harnesses/<id>/AGENTS.md` and its managed home bootstrap block; inspect actual registered IDs during that separately authorized adoption. No external target's freshness or live Claude recall is asserted by this local refresh.

### Check Engine consistency follow-up

The owner's Check Engine clarification prompted a bounded alignment of `skills/check-engine/SKILL.md`, without running its operations. It now links to the canonical recovery/defer and approval-handoff rules before any side effect, preserves Muninn as default and direct durable-delta writes during authorized healthy closeout, and records unrun operations distinctly from failed/passed/not-applicable checks. Transcript verification/submission, personal MEMORY.md access, graph cleanup/embedding/test recording and session closure are conditional on their actual authorized scope and availability. Hooks and transcript storage were not redesigned or disabled.

The independent native reviewer approved these scenarios and reran the eight offline checks:

| Scenario | Required closeout behavior | Independent review |
|---|---|---|
| Muninn outage | Defer the exact memory action with target, owner/recheck; no transcript/local-memory workaround; independent review continues | Pass |
| Read-only task | No new memory/file/graph/transcript authority; proposed changes remain unapplied, unrun checks are not green | Pass |
| Healthy authorized closeout | Direct durable-delta writes, relevant checks and own-session closure proceed within scope; no duplicate confirmed transcript submission | Pass |

Discovery: `.claude/skills/check-engine` resolves to the canonical source, and `.claude/harness/claude-local.md` already lists the skill. No duplicate generated skill body was found. All six generated projections still exactly match their canonical renderers, so no refresh was required for this follow-up.

Actual task closeout status: transcript-hook submission/receipt verification to the intel-graph broker, Muninn recall/write-back, personal MEMORY.md resolution/read/sync, graph inspection/cleanup/embedding/test recording are **not run/deferred**, because live integrations and personal-memory access remain outside this task. The personal project-memory target was deliberately not resolved. Owner: repository owner; recheck at the next authorized continuity checkpoint or before a dependent decision, retaining current restrictions. Graph session closure is **not applicable: no graph session was started**. Local guidance tests are passed with evidence above; no live green or stored-memory claim is made. Publication/merge remains pending and conversational “continue” supplies no such authorization.

- [x] Verify local normal-loop inspection recovery candidate: actual default-path Philote, pinned two-file snapshot, transactional LocalWork receipt, fenced resume and bounded retries. Actual-process acceptance, 11 ledger tests, 3 protected-boundary tests and 25 checkpoint regressions passed; focused review correction resolved. No normal session recovery-policy change or publication; see [contract](architecture/LOCAL_WORK_RECOVERY.md#normal-loop-inspection-candidate).

- [x] Implement opt-in disposable IPC identity/commit boundary; see [contract](architecture/LOCAL_WORK_RECOVERY.md#follow-up-opt-in-disposable-ipc-commit-boundary). Local tests/review only; publication deferred. Feature-gated actual-Philote interruption/reconciliation fixture implemented; default runtime recovery remains unchanged.

- [ ] Release read-only LifeGraph issuer/gateway composition after exact binding approval, Linux owner acceptance, and issuer Mongo gates. Versioned delegated-binding resolver and local typecheck implemented: [implementation notes](../services/personal-mcp/LIFEGRAPH_READONLY_IMPLEMENTATION.md).

- [x] Inspect the `openclaw-plugin-ansible` repository and identify the rust port branch.
- [x] Understand the current architecture of the ansible mesh.
- [x] Design the separation of the stack into independently addressable units:
  - [x] chat/communication (including telegram)
  - [x] agent loop + context + session
  - [x] memory
  - [x] models
  - [x] mcp/tools
  - [x] context graph
- [x] Review code for communication and split points.
- [x] Create an implementation plan for the new services architecture.

## New Project: Primitives Crate Split

**CLOSED 2026-07-06** — the split was folded back. `philotic-primitives-mesh` (consumed by `ansible-mesh-core`) is the only primitives crate; the five empty stub crates were deleted (codex/crate-cleanup). See ARCHITECTURE_STATUS.md.

- [ ] ~~Review [PHILOTIC_PRIMITIVES_CRATE_STRUCTURE.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/PHILOTIC_PRIMITIVES_CRATE_STRUCTURE.md).~~
- [ ] ~~Map the current `ansible-mesh-core` modules to the target primitive crates and identify the first extraction boundary.~~
- [ ] ~~Extract the smallest safe primitive crate boundary once the interface map is stable.~~

## Current Work Item Split

### Preserved model catalog parsers

- [x] Extract pure OpenAI, Anthropic and Ollama listing parsers from preserved `model-graph-s123`; seven focused discovery tests and independent review pass. Unreported capability/pricing facts stay unknown. This source-only extraction adds no polling, credential access or network fallback.
- [ ] Review config-only multi-provider browsing separately; preserve governed discovery transport and last-good catalogs. Graph projection and authenticated polling from the archival branch are not integrated.

### Scripted Hotel Sensors

- [ ] Consolidate duplicate sensor branches in an isolated local candidate; both crates keep the nondefault `scripted-sensors` gate. Validate engine, injected provider I/O and cron routing before review and publication.
- [ ] Before any activation, separately review authenticated approval, full LifeGraph/config callback authority, delivery destinations and callback deadlines. No production scripts, jobs or services are installed by consolidation. See [scope and limits](architecture/SCRIPTED_HOTEL_SENSORS_PROPOSAL.md).

### LifeGraph capture Memgraph compatibility — runtime off (PR #668)

- [x] Preflight storage and constraint metadata before BEGIN on one reserved connection; retain strict snapshot checks and carry the constraint set into that transaction.
- [x] Keep readiness, resolution and writes transactional; require owner exclusion of schema/configuration/NEXT changes from the first metadata read through commit/rollback.
- [x] Add parser and Bolt sequencing regressions plus disposable-Memgraph missing-constraint/readiness rollback checks.
- [x] Correct replay re-planning in the real-engine fixture and release completed loop-action result streams before replay lookup, including a one-connection regression.
- [ ] Confirm pinned Memgraph acceptance on the exact follow-up commit before release. Runtime exports, grants, authenticated issuer installation and context DB permissions are outside this change.

See [capture integration contract](../crates/data-memorygraphrag/CAPTURE_COMMIT_INTEGRATION.md).

### CarPlay voice conversation foundation

Branch: `codex/carplay-foundation`; updated base: remote `develop`
`3144e42930d575532249e0133dc15e10b45afb58`. Original `3f8ce9e6` preserved on
`codex/carplay-foundation-before-update`.
Contract: [CarPlay foundation](../apps/philotic-apple/CARPLAY.md).

- [x] Verify Apple's iOS 26.4+ category, entitlement and voice-control template requirements; no eligibility/grant assumed.
- [x] Preserve current voice/provider privacy denial. CarPlay source and phone preparation remain fail-closed; disclosure cannot enable external routing.
- [x] Integrate exact PCM/session capture leases, pending permission cancellation, transport-scoped preparation, and existing `VoiceTurnGate` invalidation for late replies.
- [x] Updated-base verification: PhiloticKit 140 tests (one existing skip, zero failures); hosted macOS 55 passed; gated iOS simulator test build passed arm64/x86_64. Exact commands and retained logs are in the CarPlay contract. Default iOS simulator build also passed (feature flag absent).
- [ ] Execute simulator template tests: earlier attempt failed in Xcode's device-service/lockdown connection after boot. Updated diagnosis is read-only; no service restart/settings change.
- [x] Independent source review: no blocking findings for dormant foundation after lease/cancellation rechecks for VAD, stream completions and suspended transcript bookkeeping; no runtime/audio eligibility claims.
- [ ] Install and verify authoritative voice/privacy dispatch and correlated hands-free contracts before any capability activation. Entitlement request is deferred.
- [ ] Device/live-car verification remains separately approved future work; no real audio, credential or live hotel traffic used in this source slice.

### Synthetic local work recovery candidate

Contract: [local recovery](architecture/LOCAL_WORK_RECOVERY.md). Branch:
`codex/local-work-recovery`, base `60ca892d2db85573b953dbddf4f0db7e6803d50f`.
One builder, one independent review; synthetic local records only.

- [x] Preserve occupied checkout; create isolated worktree from tracking develop.
- [x] Implement durable claim, checkpoint, reconciliation, authority and evidence contract.
- [x] Deterministic harness: 9 integration tests and 17 library tests pass; focused Clippy denies warnings.
- [x] One independent review completed; its takeover-before-reconcile finding is fixed with dispatch-epoch and process-local execution permits plus regression tests.
- [x] Local candidate committed; focused rereview confirms stale-dispatch correction. Draft publication and hosted verification authorized separately; merge/deployment remain out of scope.

### Apple voice privacy and cancellation

Current remote source integration: `codex/voice-integrated-689bfc7d` is based on verified develop `689bfc7ddce26341cac994bb77d0027bea2ac98a`, preserving the original seven-commit checkpoint. See [integrated source evidence](../crates/philotic-web/src/serve/VOICE_INTEGRATION_CHECKPOINT.md). This integrates voice only; other owners' iPad/privacy/notch deltas remain separate.

Disposition (2026-10-08): **client source slice complete; correlated edge acceptance and mocked cancellation seam complete; full voice blocked**. Branches `codex/apple-voice-privacy` and `codex/voice-backend-contract`; commits `c4c3ff4d`, `46f871d2`, `9da6ba37`. [Proposal](architecture/VOICE_MACHINE_PROPOSAL.md#current-slice--apple-voice-2026-10-08).

- [x] Require available on-device STT; invalidate stale capture permissions, recognition callbacks and playback callbacks.
- [x] Add iOS duplex session settings, correlated client interruption/stale-chunk gates, provider preference, installed Apple voice selection and local preview/stop.
- [x] Disable external audio/transcription entry paths and handsfree until trusted privacy dispatch exists; preferences never grant eligibility.
- [x] Wire bounded correlated edge admission, accepted request_id echo before generation, pending cancellation seam and stale live/replay filtering; keep the production runtime adapter absent and capability unadvertised.
- [x] Record source verification: 19 app tests; 134 kit passes/one skipped; Mac source typecheck; generic iOS simulator build; 30 Rust protocol tests, 35 edge aggregate unit tests, ten ledger tests, three synthetic profile tests, 12 fake-hotel WebSocket tests and all-target web compile check. Test-green only, no live audio.
- [ ] **Blocked — IPC owner:** establish verified server-owned launch/session principal, opaque authority handles and complete immutable source provenance through direct/parked/reparked delivery and SDK. Incoming GuestIdentity is registration metadata, not authentication.
- [ ] **Blocked — privacy/model runtime owners:** install DispatchPrivacyAuthority/guarded_registry for STT/TTS and every retry/fallback; deny missing/stale/private external context and native-live bypasses. Privacy worker's 55 source tests are separate evidence, not runtime installation.
- [x] Make managed-turn publication/sealing reliable when broadcast observations are lost; test 300 completions with one active slot, malformed terminal completion and stale output rejection.
- [ ] **Blocked — voice/backend owner:** authenticated turn_cancel_v1 runtime adapter revoking pending/active provider generation; per-event/chunk barriers. No committed-tool rollback. Do not advertise capability before installation. Lifecycle cleanup now supports more than 256 completed/failed requests, preserves active turns, seals replay sequences and expires terminal metadata. Safe exhaustion of the 4,096 compact request-fingerprint budget still denies; durable epoch/replay authority remains an integration requirement.
- [ ] Complete eligible ElevenLabs expressive voice profiles/preview and actual same-philote spoken replies after authority; default fail closed, no external fallback.
- [ ] Implement macOS shared duplex audio engine/AEC; validate iOS/Mac permission denial, fresh session, reconnect, agent switch and audio routes with mocks first, then separately authorized device/live checks.
- [ ] Coordinate browser membrane parity after core integration; assess iPad without broad redesign.

No push, merge, deployment, restart, live credentials, security grants or real microphone/provider calls were authorized for this closeout. Shared integration belongs to the parent/owners; all edits remain isolated.

### Desktop hotel sessions

Branch: `codex/desktop-hotel-session`; seam: `operator-session-auth`.
Contract: [desktop gateway hotel sessions](../crates/philotic-web/DESKTOP_GATEWAY.md).

- [x] Implement distinct hotel user/session issuance after confidential gateway attestation; no shared root session or browser bearer forwarding.
- [x] Validate replay/expiry/gateway binding and real Node-to-Rust session/revocation flow on loopback with an isolated database.
- [ ] Provision and deploy compatible website, gateway and hotel artifacts privately; validate real invited admin/non-admin flows before opening the public tunnel.

### Cortex viewer

Native sign-in continuation: [handoff proposal](architecture/NATIVE_OPERATOR_SIGNIN_PROPOSAL.md),
branch `codex/native-signin`, seam `operator-session-auth`. Operator approved
Google and `https://desktop.jaredlikes.com` for the native read-only exchange.
Browser UI, pinned ephemeral client and distinct scoped gateway handle are
implemented locally. October 1: Swift 115 tests (one skipped), signed iOS build
and signature verification pass; website typecheck/build and 13 tests pass.
Gateway 18 tests passed September 30; four native tests passed again October 1.
Scoped deployment approved and live: initiation, real assets and anonymous denial
verified; general API/WebSocket routes remain blocked and desktop unchanged.
Hotel binary unchanged; distinct credential configured in a fresh running PID.
October 1 follow-up: fresh signed app installed and launched on the new phone;
invitation redeemed and gateway synchronized to the hotel-owned credential.
Operator confirmed Google sign-in succeeded and Cortex loaded. Exhaustive
pagination, partial outages and native Mac sign-in remain unverified.

Branch: `codex/cortex-viewer`; seam: `muninn-admin-observability-plane`.
Spec: [Cortex viewer](architecture/CORTEX_VIEWER_PROPOSAL.md).

- [x] Define and test the read-only Swift inventory/detail contract, including partial coverage and vault-qualified identities (6 tests).
- [x] Implement bounded operator-authorized Cortex inventory, pagination and detail reads; device enrollment grants no all-vault authority.
- [x] Add shared native viewer and pinned private client; nine Swift tests, two adapter tests, gateway authorization regression and Mac build pass.
- [x] Integrate current develop, merge PR #578, deploy both backend binaries with running-hash proof, and attest the inspected primary Cortex endpoint.
- [x] Live backend inventory (13 vaults / 1,464 memories), page/detail and second-page reads; temporary admin session revoked and token replay rejected (September 21).
- [x] Build and launch Mac viewer with existing notch/Desktop work preserved; observe Cortex connection screen.
- [x] Install and launch the signed app on the new iPhone; operator confirmed Google sign-in and Cortex loading October 1.
- [ ] Verify partial outages and exhaustive pagination, and authenticated native Mac UI.
- [ ] Follow up with native operator sign-in, durable access auditing and global search; current filtering covers loaded rows only.

### Apple memory workspace

Branch: `codex/apple-memory-workspace`; based on native sign-in plus current
develop. Spec: [graphical workspace](architecture/APPLE_MEMORY_WORKSPACE_PROPOSAL.md).

- [x] Add default LifeGraph Explore entry cards and stored-neighbor graph with fit/zoom and accessible relationship-list fallback.
- [x] Add Cortex vault/topic/memory tiles; explicit-tag and loaded-page coverage, no fabricated semantic edges.
- [x] Add explicit title-only OpenLoop export to a chosen Reminders list, including linked completed-item deduplication; never mutate graph status.
- [x] Install and launch the signed graphical workspace on the new iPhone (October 2); interactive graph and real EventKit export/repeat-export acceptance remain pending.
- [x] Implement audited device-authorized confirm/close/reopen with original-snapshot/revision guards and retry receipts; Mac/iOS builds, client/runner/authority tests and disposable Memgraph persistence/race checks pass (October 3).
- [ ] Merge/deploy the action endpoint and runner, install the updated app, and prove live save/read-back/audit plus phone UI acceptance; these new actions are not yet on the phone.
- [ ] Implement reviewed two-way Reminders reconciliation with a durable multi-device binding ledger; extend lifecycle revision discipline across existing writers.
- [ ] Add authorized Cortex association/search endpoints and focused semantic-neighborhood exploration.

### Native LifeGraph editor

Branch: `codex/lifegraph-editor`; seam: `lifegraph-lens-ui`.
Spec: [LifeGraph editor and relationships](../apps/philotic-apple/LIFEGRAPH.md).

- [x] Add a direct text editor with server-derived device audit identity, bounded fields, stale-write checks, atomic before/after audit, and a verified receipt.
- [x] Add a bounded one-hop relationship diagram with labeled directed edges and neighbor navigation.
- [x] Verify shared Swift contracts, Mac app build/tests, Rust contracts, and gateway authorization.
- [x] Prove real Cypher saves, stale-write rejection, and audit persistence against isolated Memgraph.
- [x] PR #545 merged; both server boundaries deployed in vps-jane `50e01247`. Running binaries verified; live API save/read-back, stale-write rejection, and persisted audit passed using the Mac app's enrolled credential and a disposable node (cleaned up).
- [x] Integrate and launch the Mac companion preserving notch/Desktop work; 57 app tests pass; relationship view and editor opening inspected.
- [x] Native Mac Save clicked and audited on 2026-09-18; disposable node and test audits removed. Updated companion iOS build installed over Wi-Fi on iPhone 13 Pro on 2026-09-19; developer trusted by operator and process launch confirmed. Phone Save interaction remains untested.
- [ ] Follow-ups: ontology-driven typed property editing, audit-history/undo, embedding refresh, graph-wide browsing, and granular device edit grants.


Stable seam refs live in [SEAM_REGISTRY.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/SEAM_REGISTRY.md).

### Primitives Refactor

**CLOSED 2026-07-06** — split folded back; the five stub crates (`-agent`, `-data`, `-hotel`, `-model`, `-tool`) were empty scaffolds and are deleted. Only the two completed extractions below remain true.

- [x] Extract mesh envelope primitives into `philotic-primitives-mesh`.
- [x] Extract the `ModelManagerInvoker` wiring out of `ansible-mesh-core`.
- ~~Extract hotel/runtime, graph/storage, agent/session, tool, and model-routing primitives into per-domain crates behind compatibility shims.~~ <!-- FOLDED BACK 2026-07-06: stubs deleted (codex/crate-cleanup); `ansible-mesh-core` stays the shared library. -->

## Current Mesh / Transport Pressure

- [x] Fix DEF-073's guest-supervisor stale-snapshot race so heal restarts cannot leave duplicate Telegram gateways or duplicate final delivery.
- [ ] Enforce the explicit mesh transport boundary from [MESH_SYNC_AND_TRANSPORT_BOUNDARIES_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MESH_SYNC_AND_TRANSPORT_BOUNDARIES_PROPOSAL.md):
  - [ ] keep UDP limited to compact state-sync/control traffic
  - [ ] remove any remaining routed execution or payload traffic that still leans on the beacon family
  - [ ] keep WebRTC as optional peer session transport after signaling, not the graph or membership sync plane
  - [ ] classify the canonical mesh-shared graph projection in code instead of relying on operator intuition
- [ ] Recover a single known-good live mesh runtime path across `bjork`, `mbp-jane`, and `jane-vps`.
- [x] Reject `EmitTask` synchronously with `TARGET_NODE_UNREACHABLE` when a remote node has no registry entry or peer socket; retain a classified heal record and do not append a phantom ledger event.
- [x] Make response return routing core according to [RESPONSE_RETURN_ROUTE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/RESPONSE_RETURN_ROUTE_PROPOSAL.md):
  - [x] patch `philote` to emit `reply_guest_id` for model-driven and direct LifeGraph tool calls
  - [x] patch `datasource` to target `reply_guest_id` for success and failure responses
  - [x] patch `aiua` to infer explicit guest targets for response-like `agent` payloads before normal role routing
  - [x] add a focused regression for `datasource_response` returning to the originating agent guest
  - [x] migrate remaining runners to a shared typed `ReturnRoute`
  - [x] reject unrecoverable broad `agent` responses with structured routing errors
  - [x] expose response-route failures as structured IPC errors and heal queue entries
  - [ ] deploy `ReturnRoute` compatibility slice across live hotels and remove flat reply fields after rollout
  - [ ] expose response-route heal entries in first-class operator diagnostics
- [ ] Redeploy `jane-vps` through Ansible with a real Linux build and re-smoke mesh visibility from Bjork.
- [ ] Prove roaming peer auto-reconnect live by validating observed-endpoint reconciliation against stale peer graph records.
- [ ] Feed hotel-owned router traces and mesh events into the desktop event log through `philotic-web` so mesh/routing failures are visible without live journal spelunking.

## New Project: Model Graph Catalog Refresh

Proposal: [MODEL_GRAPH_CATALOG_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MODEL_GRAPH_CATALOG_PROPOSAL.md)

Seam IDs: `model-catalog-schema`, `model-catalog-seed`, `model-catalog-projection`, `turn-routing-catalog-input`

- [ ] Treat `origin/codex/model-graph-catalog` as stale source material, not a merge target.
- [ ] Audit the stale branch and classify changed files as catalog schema, catalog projection, unrelated runtime drift, test-only update, or obsolete conflict.
- [x] Re-slice the provider-neutral model catalog schema onto current `develop`.
- [x] Reuse existing provider/model metadata instead of adding another provider table:
  - `ProviderKeySpec` for provider ids, env/config/ref names, and allowed roles
  - `ModelProfileRecord` for live per-node operational health
  - model-router provider ids for execution identity
- [x] Seed the minimal supported provider families: Gemini, OpenAI, OpenRouter, Ollama-compatible, ElevenLabs, ONNX, and MLX.
- [x] Add focused schema/seed tests and run touched-crate checks before merging.
- [x] Add one read-only projection surface before any routing integration:
  - show static catalog facts
  - join live `ModelProfileRecord` status/latency/error-rate when present
  - do not alter provider selection or fallback behavior in this slice
- [x] Share live model profile facts across hotels through hotel-state sync:
  - advertise only the sender hotel's own `ModelProfileRecord` entries
  - replicate remote profiles into each receiving hotel graph
  - keep the static catalog code-owned and provider-neutral
- [x] Add seeded trust guidance to the model catalog projection:
  - public data may use proxy providers
  - personal data blocks proxy providers by default
  - LifeGraph and secret data require local providers by default
  - trust decisions are explainable records, not hidden router behavior
- [ ] Route through the shared model graph only via an explicit routing-policy slice:
  - local healthy providers remain preferred for ordinary turns
  - explicit provider hints stay authoritative
  - cross-hotel model selection must verify peer reachability and return-route support
  - model-router fallback should stay provider-local until hotel capability routing owns remote dispatch
- [ ] Build the follow-on centralized `model-graph-controller`:
  - ingest OpenRouter model/pricing/context metadata
  - ingest Hugging Face model/task/license metadata
  - ingest llm-stats-style benchmark/ranking feeds when a stable source is chosen
  - normalize external facts into model catalog provenance and trust inputs
- [ ] Move active development posture toward `mbp-jane`:
  - treat `mbp-jane` as the preferred development seat for new implementation work
  - keep Bjork/mac-jane available for local runtime verification and operator desktop work
  - keep Beacon/vps-jane as the hosted durability and remote-service target
- [ ] Delete `origin/codex/model-graph-catalog` after valid catalog work lands or is explicitly abandoned.
- [x] Mesh freshness (2026-09-24, `codex/model-graph-mesh-freshness`): DEF-202 (catalog refresh stalled on sleeping Macs — wall-clock due check), DEF-203 (vps `PHILOTIC_GRAPH_DB_PATH` pointed at retired `graph-runner.db`, stranding vps model health), DEF-204 (one legacy `model_profile` row emptied vps's gossiped profile list). Code + template test-green.
  - [ ] Deploy: aiua to all 3 hotels; `deploy_hotel.yml` (config) + hotel restart on vps-jane; delete the 2 legacy vps rows.
  - [ ] Watched-live proof: a `model_profile:*:vps-jane-aiua-01` row appears in mac-jane's/mbp-jane's `context.db`; mac-jane `model_catalog.openrouter` refreshes within 6 h wall time without a restart.
- [x] Heal-queue drain/organize H0+H1 (2026-09-24, `codex/heal-queue-organize`): stale-escalation sweep, `occurrences` count, ANSI strip, recurrence on row time (DEF-205/208); decisions fallback for rows Ollama cannot classify (DEF-206). Test-green.
  - [ ] Deploy all 3 hotels; set `PHILOTIC_HEAL_DECISIONS_FALLBACK=1` on mac-jane's heal-dispatcher (Ollama 93% errors there) after `aiua auth sync-roles --provider openrouter --db ~/.philotic/bjork/context.db`; watch `heal-dispatcher --decision-summary` and new `telegram_poll_conflict` rows.
  - [ ] H2 cluster triage (`heal.triage`), H3 digest + D4 calibration — see DECISIONS_MODEL_PROPOSAL "Heal-queue drain and organize".
  - [ ] DEF-207 Telegram 409 second poller (mac-jane + vps-jane).
- [ ] Jev as model router — assessed 2026-09-24 in `DECISIONS_MODEL_PROPOSAL.md` ("Assessment: Jev as a model router"): not an inline router; R0 Seam A (per-ask tier) → R1 route features + token estimate → R2 shadow `route.difficulty` (blocked on operator class-B opt-in, or local classifier first) → R3 promote on evidence.

## New Project: Cypher-First Graph Datasource

Proposal: [GRAPH_DATASOURCE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/GRAPH_DATASOURCE_PROPOSAL.md)

Seam IDs: `embedded-cypher-provider`, `central-graph-provider`, `graph-runner-migration`

- [ ] Keep the current SQLite `graph.query` transpiler as an explicit compatibility bridge, not the target Cypher implementation.
- [ ] Deploy Memgraph on `vps-jane` in Docker/Compose with persistent volume, backup procedure, and mesh-visible endpoint/config.
- [ ] Add a Memgraph/Bolt-backed `graph-datasource` provider behind the provider boundary.
- [ ] Prove Beacon-style graph writes against Memgraph: `MATCH`, `MERGE`, relationship creation from matched variables, and bounded `RETURN`.
- [ ] Decide auth, network exposure, and whether the Memgraph MCP sidecar is useful for operator-facing tools.
- [ ] Keep Kuzu as a deferred embedded-provider experiment for local hotel graphs.
  - [ ] Resolve Kuzu Rust binding/linker issue on macOS Tahoe/Rust 1.94, or switch the spike to a maintained fork/alternate binding.
- [ ] Define the `GraphStore`/provider contract around `query`, `schema`, `validate`, and graph-shaped results.
- [ ] Decide whether centralized graph authority is Memgraph, Kuzu-per-hotel with mesh sync, or a tiered model with both.

## New Project: Life Graph OS

Proposal: [LIFE_GRAPH_OS_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/LIFE_GRAPH_OS_PROPOSAL.md)

Seam IDs: `life-graph-schema`, `life-graph-memorygraphrag-runner`, `life-graph-attention-steward`, `life-graph-agentic-growth-loop`, `life-graph-semantic-retrieval`, `life-graph-evidence-conflict`, `life-graph-paracrine-heartbeat`

- [ ] Keep `graph-datasource` generic and define `data-memorygraphrag` as the Life Graph / MemoryGraphRAG runner/toolset layer.
  - [x] Add the first `data-memorygraphrag` runner planning surface for `life.observe`, `life.recall`, `life.recall.feedback`, `life.commit`, `life.resolve`, and `life.patch.propose`.
- [ ] Define the first Life Graph schema for `Role`, `Goal`, `System`, `Habit`, `Commitment`, `OpenLoop`, `NextAction`, and `GrowthExperiment`.
- [ ] Decide whether Life Graph records live as a dedicated datasource partition, central graph labels, or a tiered model.
- [ ] Add the first Life Graph tool surface: `life.observe`, `life.recall`, `life.recall.feedback`, `life.commit`, `life.resolve`, and `life.patch.propose`.
  - [x] Define the tool catalog and typed runner requests/plans in `data-memorygraphrag`.
  - [x] Wire runtime/hotel projection: `life.recall.feedback` in `philote`'s tool catalog, abstract tool/skill seeding, toolset-profile `remote_tool_runners` bindings, and `aiua`'s `tools_for_allowed_class("life_graph")`.
  - [x] Hydrate a fresh session's bindings (`effective_toolset`/`on_demand_skills`/`allowed_classes`/`remote_tool_runners`) from its role's toolset profile on first activation, so cold sessions get correct LifeGraph tool access from turn zero instead of relying on partial defaults.
  - [x] Harden `project_tools_for_turn`'s conversational-filler gate: an `on_demand_relevant` escape valve keeps LifeGraph (and other on-demand-skill) tools visible when the turn matches the skill's keywords even if it also looks like a question/filler phrase, and `life.steward`/`lifegraph.truth_summarizer` keyword matching now tolerates the "live graph" typo of "life graph"/"lifegraph". Root-caused from a real production denial spiral where Jane lost all tool access on every question-containing turn and hallucinated LifeGraph contents instead.
  - [x] Implement provider handlers for `life.commit`, `life.resolve`, `life.conflict`, and `life.patch.propose`, mirroring `handle_observe` with runner gates and Memgraph MERGE/SET writes.
  - [x] Add a clean external MCP surface: keep Perplexity `context.capture` routed to Muninn continuity memory, add `mcp-surface-hygiene`, enforce auth on config-driven `membrane-mcp` tools, and provide a separate LifeGraph endpoint provisioner for governed `life.recall` / opt-in `life.observe`.
  - [x] Deploy and smoke the LifeGraph MCP endpoint against the live `life-graph-runner` before claiming `watched-live-green`.
  - [x] Harden the model-facing LifeGraph tool contracts: `life.recall` now supports the advertised text-only auto-embed path, governed patch approval defaults safely to false, and every `life.steward` implied tool has a concrete catalog schema.
  - [x] Separate LifeGraph review patches from their executable actuators (DEF-097): `SkillPatch` now points to `skill.register` + `skill.assign`, executable `SchemaPatch` payloads expose `ontology_extension`, `not_applicable` responses explain the real next action, and approval follow-ups retain the skill-authoring tool surface.
  - [ ] Deploy DEF-097 to `vps-jane`, have Beacon register and assign the four proposed music skills through the installed runtime, and watch the catalog/role projection before upgrading beyond `test-green`.
- [ ] Add semantic indexing for Life Graph nodes with a `768`-dimension baseline, explicit embedding model generation, vector space, and source-text hash metadata.
- [ ] Define the embeddings flywheel: retrieval outcome capture, useful/stale/missing/noisy feedback, ranking/bridge tuning, and re-embedding triggers.
  - [x] Add `life.recall.feedback` contracts/provider handler to record retrieval reward/friction as `Signal` nodes and emit governed improvement-candidate steps from usefulness, staleness, missing context, noise, overconfidence, and low connectivity.
  - [x] Consume `life.recall.feedback` improvement-candidate steps into concrete bridge/ranking/attention patch proposals.
- [ ] Implement one MemGraphRAG-inspired retrieval strategy: semantic pivot, bounded graph expansion, memory-aware ranking, policy filtering, and context packet projection.
  - [x] Land the first `data-memorygraphrag` semantic retrieval contracts for semantic pivots, bounded expansion, policy filters, ranking weights, and evidence-backed context packets.
  - [x] Add provider dispatch for the five named retrieval strategies from `SEMANTIC_RETRIEVAL.md`: `open_loops_by_context`, `goals_and_next_actions`, `commitments_approaching`, `re_entry_context`, and `cross_domain_entanglement`.
- [ ] Add the first `EvidencePacket` and conflict handoff contract between `data-memorygraphrag` and Muninn.
  - [x] Land the initial `data-memorygraphrag` contract crate with validated `EvidencePacket` and `ConflictHandoff` wire types.
  - [x] Add provider `handle_conflict` and `handle_resolve` execution paths for ConflictHandoff persistence and resolution status updates.
  - [x] Route LifeGraph resolve plans for `contradiction_review` and `trust_update` through the implemented `memory.true_up` surface instead of phantom Muninn tools, preserving the requested action in payload metadata.
- [x] Define the cron-backed heartbeat job shape for Life Graph maintenance, using the existing distributed cron subsystem as the first durable clock source.
- [x] Define the paracrine heartbeat signal shape for Life Graph maintenance, including scope, target role-type, priority, expiry, and policy tags.
- [ ] Build the Attention Steward paracrine subscriber in observe-only mode before broad notifications or autonomous follow-up.
  - [x] Land the first runtime boundary: cron payloads with top-level `paracrine_signal` emit `action = "paracrine_signal"` envelopes, and philotes observe them without entering the conversational model path.
  - [x] Add the canonical `ParacrineHeartbeatTemplate` registration payload for cron-backed Life Graph signals, including `source_hotel`, ISO `observed_at`, target role-type, subject refs, policy tags, and observe-only heartbeat metadata.
  - [x] Add the observe-only Attention Steward policy decision path: valid signals record observations, new-pattern signals propose SIL entries, expired/non-target/anti-policy signals defer, and philote logs the decision without model re-entry.
- [ ] Define the Attention Steward SIL as reinforced, situation-aware stewardship instructions with evidence, exceptions, friction, and reinforcement counters.
- [ ] Define the agentic growth loop for skills, tools, schema, and policy patches with risk-tiered confirmation gates and negative-drift checks.
  - [x] Add `data-memorygraphrag` growth-loop policy contracts for observed needs, drift findings, capability gaps, growth experiments, patch gates, and drift checks.
  - [x] Wire retrieval feedback into the growth-loop policy so disconnected/missing/noisy/stale packets reinforce safe maintenance while overconfident packets require operator confirmation.
- [ ] Wire Beacon as the first Life Graph steward / chief-of-staff role once schema and retrieval are test-green.
- [ ] Let specialized roles such as Coach consume and contribute to Life Graph OS through governed tools without owning the canonical cross-domain graph posture.

## New Project: Muninn Memory Core

Proposal: [MUNINN_MEMORY_CORE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MUNINN_MEMORY_CORE_PROPOSAL.md) — consolidates the create/recall/disperse gaps + adds the admin observability plane (2026-08-27/28 audit).

Seam IDs: `fleet-knowledge-recall-scope`, `memory-write-routing-completeness`, `deterministic-memory-capture`, `memory-cultivation-mutations`, `muninn-replication-repair`, `muninn-admin-observability-plane`

Sequence: **S6a → S1 → S2 → S3/S4 → S6b → S5** (one slice per branch/PR).

- [x] **S6a** — Muninn admin observability (reporting). Landed (PR #466): `memory_report.rs` honest-sourcing model + `assemble_live_memory_report`; a safe **windowed** `count_recent_session_events_by_kind` (DEF-080-guard) sources recall effectiveness (completed/skipped); wired end-to-end as the admin-gated `memory.report` tool (`IpcRequest::GetMemoryReport` → aiua handler → philote tool_exec → catalog + local_agent_tools + runtime; granted on admin/orchestrator profiles, class-less so it doesn't leak via the `memory` class). test-green + clippy clean. **Follow-up (S6a extras):** multi-node vault counts + divergence + contradictions/soft-deleted + disk (currently honest `unavailable`).
- [x] S1 — `SharedFleet` MemoryScope → `fleet_knowledge` vault in default recall scope; `VaultResolver` + `is_fleet_shared_vault` + tool-arg + `memory.remember` schema updated. Curated at write time. test-green (PR #466). Non-inert: `scope=fleet` writes are usable now; S4 adds auto-promotion.
- [x] S2 — write-routing completeness: `apply_forwarded_write` op-dispatches remember/evolve/forget/remember_batch (pure `ForwardedWriteOp` parser); `forward_shared_memory_write` returns `ForwardOutcome` so a stranded shared write is surfaced loudly. test-green (PR #466). **Remaining:** durable auto-reconcile queue for stranded writes.
- [x] S3 — deterministic operator-fact capture: high-precision `classify_operator_fact` (imperative/`my X is Y`/preference/name; never on questions), targeting the `user` scope so captures reach the shared store; importance 0.4. test-green (PR #466). **Remaining:** attend-hook wiring (fire when `memory_candidate` is None) — deferred until live-validated to not over-capture.
- [x] S4 — promotion criterion + posture gate: `PromotableSignals::is_promotable` (high-importance, durable-type, non-sensitive, self_/user_ source) + `promotion_action` (ProposalOnly/ConfirmFirst propose only; only AutoWithAudit writes to `fleet_knowledge`). test-green (PR #466). **Remaining:** sweep integration (fetch candidates + gated write) + the consolidate/dedup/archive mutations — deferred until live-validated before mutating the store.
  - **S4 input landed in muninndb:** `feat/self-knowledge-surface` merged into `integration/observer-replication` (`c7ec040`, binary `v0.11.2-rc1`). Opt-in `self_knowledge:true` recall returns `contradicts_ids` (model-free contradiction pass over the returned set) + always-on `superseded_by` staleness. **Philote wiring DONE (PR #466):** memory-core sends `self_knowledge:true` on every activate, parses `contradicts_ids`/`superseded_by`/`possibly_superseded_by` into `metadata.annotations`; `project_recalled_memory` renders explicit ⚠ CONTRADICTS / ⚠ STALE lines. Consuming them as cultivation mutations (evolve/resolve/archive) is the S4 sweep-integration step.
- [ ] **S6b** — reporting fields needing a **muninndb** API (replication lag, peer/streamer state, backlog depth). Cross-repo (Go project at ~/code/muninndb) + deploy; out of scope for an in-repo code slice.
- [ ] **Phase 2 (2026-09-16 audit)** — philote memory efficiency, sleep, repair. See proposal § Phase 2. Sequence M1 → M2 → M3 (one PR rebased on develop) → M4 → M5 → M6 → M7.
  - [x] **M1** (test-green, PR #466) recall query + relevance gate: drop `role:` prefix (one memory dominates 93% of Beacon recalls), follow-up/continuation seeding, honour `relevance_band`, 0–5 items, skip empty/failing vaults, partial-401 heal.
  - [x] **M2** (test-green) projection budget: slim item format, ~300-char preamble, fix ns timestamps, drop duplicate annotations + superseded items, LifeGraph own lane, stable prefix for prompt caching (today 97–99.5% of blocks truncated and re-sent on 73–89% of later calls).
  - [x] **M3** (test-green; also fixed `memory.report` counting the wrong event field — it always read 0) engine hygiene + honest telemetry: shared engine, 1.5 s timeout, `memory_auto_recall_failed` event, band/score/latency in events, fix `memory.report` hit rate (reads ~100% vs real 91.6%), access feedback to Muninn.
  - [x] **M4** (test-green; Cortex hotel provisions tokens for forwarded self vaults on first sight; token heal for observer READS still cannot mint) write routing: every philote write + token mint targets the Cortex via `memory.write_forward` (Mac Attend-hook writes get 421 today; last Björk memory 07-11); durable retry queue (S2 remainder).
  - [x] **M5** (test-green; S3 capture wired, 10/agent/day) remember volume/quality: replace keyword gate on `memory.remember`, wire S3 capture after M4, collision-safe concept slugs, keep probes/self-heal out of persona vaults.
  - [x] **M6** (test-green; deterministic dedupe + probe forget, proposal-only unless `PHILOTIC_MEMORY_SLEEP_MUTATE`; removed from shutdown drain. Ops at deploy: `PHILOTIC_DREAM_SWEEP_ENABLED` on vps, `--metrics-addr` on nodes) sleep on the Cortex hotel only: contradictions, consolidate (fix `dream.rs` vault discovery), expire dated events, enrichment backfill, tombstone purge, cross-node diff alert, `--metrics-addr` on all nodes. Never the `muninn dream` CLI.
  - [x] **Deploy** 2026-09-16: PR #466 → develop `98e742b0`, deployed vps-jane (CI artifact), mac-jane, mbp-jane. **Live-verified on mac-jane only**: auto-recall query without role prefix, band gate (weak dropped), 62 ms; forwarded `self_agent-bjork-01` write → vps provisioned a token on first sight → Cortex write → replicated to both observers → forwarded forget soft-deleted it everywhere. vps/mbp: binaries verified by literal strings; natural-traffic evidence and a `memory.report` failure-count read still owed.
  - [x] **Memory tools for all philotes** (operator decision 2026-09-16). Root cause of the Björk smoke failure was NOT a missing grant (orchestrator grants both): a task with no `agent_id` created an unbound session whose snapshot had no role, so the turn ran on the always-on minimum toolset. Fixed: restored sessions with no role and no toolset now run default-role activation; `codex`/`research`/`utility`/`scheduler`/`virtuoso` profiles grant `memory.recall` + `memory.remember` (reaches hotels via seed reconcile on restart); `memory.remember` is no longer behind a write-intent keyword gate; smoke driver sends `agent_id`. `companion` (vixen) stays tool-free by design (its model has no tool endpoint).
  - [x] **M6 sleep enabled** on vps-jane (PR #542; live drop-in until the next ansible deploy). First on-demand proposal run: 3 vaults, 232 memories, 0 duplicates, 9 diagnostic (all genuine May test probes in Björk's vault), 0 contradictions, 4 tombstones. Mutate stays off pending operator. Diagnostic tag rule tightened after a false positive (a real procedure memory tagged `smoke`).
  - [x] **M7** repair — **done 2026-09-17**. Full inventory: mbp missing default 49 / Beacon 50 / Astrid 1; mac missing Beacon 19. Observer-only memories rescued to the Cortex first (mbp 5, mac 174; skipped memories deleted on the Cortex and empty ones). Both observers restored from fresh Cortex checkpoints by the operator (`~/.muninn/resync-mbp.sh`, `~/.muninn/resync-mac.sh`; rollback copies at `~/.muninn/data/pebble.pre-resync-*`) and **verified complete: 0 missing across all vaults on both observers**; recall live on mbp.
  - [x] **Follow-up from M7 — done 2026-09-17**: the Muninn admin credential now lives encrypted in each Mac hotel's vault (`muninn_admin_secret_ref`); `aiua load` prefers it and never persists `admin_password` (PR #547). Plaintext removed from `config:muninn` and `mesh-config.json` on both Macs; mbp's config load succeeds again. Also 2026-09-17: memory sleep mutation enabled on vps-jane (first run forgot exactly the 9 flagged probes), and pre-0.11.0/pre-resync Muninn backups deleted on both Macs.
  - [ ] **Prevention (M7)**: raise `max_log_backlog`, upstream an applier contiguity guard + per-vault digest + real snapshot wiring to muninndb, linux rc1 Cortex build.
  - [ ] Security: rotate Muninn admin credentials stored plaintext in mac-jane `config:muninn`.
- [ ] **S5** — replication repair (LIVE-OPS, needs operator): merge fix/observer-cache-invalidation (#869) + fix/replication-log-retention into muninndb develop; pin binaries (kill mac dev skew); repair observer apply + :8490; reconcile 179 mac-only up BEFORE any reseed. Restarts the live memory daemon + fleet deploy — not an autonomous background action.

## New Project: Native Apple Location Context

Proposal: [NATIVE_APPLE_APP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/NATIVE_APPLE_APP_PROPOSAL.md)

- [x] Add a manual Core Location snapshot surface to the Swift app with approximate sharing as the default, precise sharing as an explicit choice, and no background tracking.
- [x] Encode each share as a unique, timestamped LifeGraph `Signal` so agents can prefer recent evidence without a second current-location authority.
- [x] Add macOS-hosted unit coverage for coordinate precision and the outbound observation contract; keep it in `just app-test`.
- [x] Build macOS and iOS Simulator targets and watch the Location sheet render on an iOS 27 Simulator.
- [x] Connect, unlock, trust, sign, and install the app on Jared's iPhone; wireless install and launch confirmed 2026-09-05 (Personal Team, iOS 27).
- [ ] Share one real snapshot to the configured hotel, query the LifeGraph, and verify an agent recalls the newest snapshot with its observation time and accuracy.
- [ ] Persist structured `EvidencePacket.metadata` in the `life.observe` compiler, then decide whether a governed derived `current location` projection is warranted; the immutable snapshot stream remains canonical meanwhile.

## New Project: Native Apple HealthKit Context

Proposal: [NATIVE_APPLE_APP_PROPOSAL.md](architecture/NATIVE_APPLE_APP_PROPOSAL.md)
Seam: `device-tool-plane`; branch: `codex/ios-healthkit` (based on the location branch).

- [x] Replace synthetic health uploads with selected-type read-only capture and an ephemeral local preview; metrics start unselected.
- [x] Separate Apple read permission from exact-preview and destination-bound external-sharing confirmation; no background sync or Health writes.
- [x] Bound reads to yesterday or seven completed local days; preserve missing/error states, clip and union sleep overlaps, and emit unique timestamped proposed Signals with durable metric/window text.
- [x] Decode nested observe acknowledgments and prevent failed/unknown/partial uploads from being reported as complete; no automatic retries after uncertain writes.
- [x] Cover service consent/invalidation/error/time-window contracts and transport responses; run app tests on macOS and iOS Simulator and inspect the Health UI.
- [x] Sign and install on the trusted physical iPhone over Wi-Fi; build 2 installed and launched 2026-09-05.
- [x] Fix missing packaged ATS policy with an exact private-server exception; built-host iOS regression test passes. See [connection setup](../apps/philotic-apple/CONNECTION.md). Operator subsequently reported successful enrollment and uploads; newest server observations and agent recall still need independent verification.
- [x] Fix LifeGraph lens decoding for the server's string-valued `fallback_used`; preserve legacy boolean support and reject unknown values. Regression reproduced the reported type mismatch; shared package suite passes (95 passed, 1 skipped), 2026-09-08.
- [x] Build and sign iPhone build 4 with the decoder fix and new icon; verify signature, icon declaration, and exact-host ATS policy in the resulting bundle (2026-09-08).
- [x] Install and launch build 4 on the physical iPhone over private Wi-Fi (2026-09-12); operator subsequently confirmed the LifeGraph fix works.
- [ ] Exercise selected/denied/revoked Health permissions, compare readings with Apple Health, and confirm one operator-approved live share plus agent recall.
- [ ] Decide server-enforced health-only role/provider access, named-provider disclosure, retention/deletion, and App Store privacy requirements before widening distribution or adding passive ingestion.

## Native Apple Companion

Proposal: [Native Apple program](architecture/NATIVE_APPLE_APP_PROPOSAL.md).
Design: [Apple Companion](../apps/philotic-apple/COMPANION.md).
Branch: `codex/apple-companion`, based on the working iPhone branch `codex/ios-healthkit`.

- [x] Combine the agent command center and personal dashboard in one shared Today/Agents/Life shell, with a Mac Ask/Today panel using the existing session.
- [x] Add local read-only Reminders preview, opt-in map of the last shared location, navigation-only App Intents, and availability-gated on-device note summaries.
- [x] Retain separate consent for Health/location sharing; no passive collection or remote Reminders actions.
- [x] Validate hosted app tests on Mac and iOS Simulator and shared package tests; inspect Mac screens and run local inference with synthetic input.
- [ ] Renew expired personal development signing through Xcode Accounts, then install the companion build on the reachable trusted iPhone.
- [ ] Exercise real permission/revocation behavior, snapshot map, Siri/Shortcuts launch, and Mac display/lock transitions; independently verify approved server observation and agent recall.
- [ ] Design governed EventKit actions and opt-in system indexing before expanding beyond local preview/navigation.

## New Project: Memory Cultivation and True-Up

Proposal: [MEMORY_CULTIVATION_TRUE_UP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MEMORY_CULTIVATION_TRUE_UP_PROPOSAL.md)

Seam IDs: `memory-spacetime-frame`, `memory-shaping-context`, `memory-cultivation-loop`, `graph-muninn-true-up`, `memory-promotion-gates`

- [x] Implement `MemorySpacetimeFrame` and `MemoryShapingContext` for Philote memory recall shaping.
- [x] Project temporal scope, spatial scope, authority, validation level, and space anchors into recalled memory sections.
- [x] Attach graph-derived anchors as Muninn entities/relationships during `memory.remember`.
- [x] Add `memory_candidate_policy` to cognitive response contracts so model-router/provider prompts ask for only atomic durable memory candidates.
- [x] Add the first low-risk `memory.cultivate` path for closeout and staleness review.
- [x] Add graph-intelligence true-up finding records using existing node/mutation primitives before introducing new node kinds.
- [x] Gate promotion from Muninn into AgentGraph/docs/code behind validation evidence or explicit operator approval.
- [x] Deploy and watched-live verify on `mbp-jane` and `vps-jane` before claiming runtime truth.

## New Project: Memory Transparency

Proposal: [MEMORY_TRANSPARENCY_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MEMORY_TRANSPARENCY_PROPOSAL.md)

Seam IDs: `memory.hygiene` (AutonomyGrant lane)

- [x] M4 `memory.hygiene` lane, first slice (`codex/memory-m4-hygiene-lane`): nightly per-hotel Muninn contradiction sweep + age-based staleness proxy, aggregated annotation-only filing via a new `memory.hygiene` `AutonomyGrant` lane, opt-in `CronJob` scheduling intercepted in-process by `CronTicker`, with a per-hotel fire-time opt-in re-check so mesh `CronJobSync` replication can't silently sweep peer hotels. Test-green (25 new unit tests); not yet deployed/watched-live.
  - [ ] Deploy + operator opt-in on one hotel; watch a real nightly cycle.
  - [ ] Land M1 `provenance-envelope` so M4 filings carry richer evidence.
  - [ ] Consider a real MuninnDB REST addition for access-recency staleness (current proxy is `created_at` age only — see `crates/aiua/src/memory_hygiene.rs` module doc).

## Muninn v0.7 Capability Adoption

Proposal: [MUNINN_V07_CAPABILITY_ADOPTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MUNINN_V07_CAPABILITY_ADOPTION_PROPOSAL.md)

Seam IDs: `muninn-scoped-client-keys`, `muninn-tagged-recall-lanes`, `muninn-concept-evolution-hygiene`, `muninn-hotel-cluster-authority`

- [ ] Adopt scoped Muninn API keys for external clients.
  - [x] Create one short-lived `observe` key for retrieval testing.
  - [x] Verify observe-mode keys can recall but cannot write.
  - [x] Document key labels, modes, expiries, and revocation path without storing raw tokens.
  - [x] Add MCP credential lifecycle rules for external bearer grants, rotation, revocation, and UAT evidence.
  - [x] Remove raw bearer-token terminal echoing from the Perplexity `context.capture` provisioner.
  - [x] Add token-backed `just mcp-client-uat live` modes for positive-path `context.capture` and `life.recall` calls without printing bearer material.
  - [x] Make `just mcp-client-uat live` fail loudly when required bearer tokens are not exported, while `all` remains safe/opportunistic.
  - [x] Add explicit token-file inputs for live UAT so large bearers can be supplied without shell history exposure.
  - [x] Add `phil mcp uat` as the operator-facing wrapper around the MCP client UAT gate.
- [ ] Add tag-filtered recall lanes.
  - [x] Add `tags_all`, `tags_any`, and `tag_filter` support to the shared Muninn helper.
  - [x] Smoke filtered recall against known Perplexity and Muninn-upgrade memories.
  - [x] Update repo-local Muninn guidance with the lane vocabulary if the smoke improves retrieval.
- [ ] Trial `muninn_evolve` concept cleanup.
  - [x] Pick a small candidate list of low-risk vague memory labels.
  - [x] Evolve labels while preserving lineage.
  - [x] Compare recall before/after and record whether the cleanup helped.
- [ ] Evaluate Muninn cluster mode as a lab slice, not production continuity authority.
  - [x] Draft the isolated test-vault/data-dir checklist.
  - [x] Add `just muninn-cluster-preflight` for non-mutating cluster CLI/health/binding readiness checks before cluster enablement.
  - [x] Run `RUN_REMOTE=1 just muninn-cluster-preflight all` across local, `mbp-jane`, and `vps-jane`.
  - [x] Prove disposable same-host Muninn daemon isolation with alternate REST/UI/MCP/MBP/gRPC bindings and `/tmp` data.
  - [x] Record the current cluster enablement blocker: the CLI reaches the admin endpoint but does not attach an admin session cookie, so unauthenticated enablement fails with HTTP 401.
  - [ ] Validate failover, returning-primary deference, and no accidental secret replication.
  - [ ] Record a decision before enabling cluster mode for real continuity vaults.

## Cross-Agent Knowledge Architecture

Proposal: [KNOWLEDGE_ARCHITECTURE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/KNOWLEDGE_ARCHITECTURE_PROPOSAL.md)

Seam IDs: `muninn-native-client-access`, `lifegraph-muninn-promotion`, `cross-agent-context-packet`

- [x] Define the authority split between Muninn continuity memory, LifeGraph structured life truth, Intel Graph project truth, and the Philotic MCP frontdoor.
- [x] Add a private direct-client runbook for native Muninn MCP over loopback or SSH/private-overlay tunnel.
- [x] Add Codex local `muninn-local` MCP config using Muninn's stdio proxy.
- [x] Add a typed `ContextPacket` contract that carries Muninn memory IDs, LifeGraph node IDs, and Intel Graph references with explicit authority labels.
  - [x] Return a `cross_agent_context_packet` from `life.recall` alongside the LifeGraph retrieval packet.
  - [x] Validate that Muninn engram refs cannot claim LifeGraph truth authority.
  - [x] Deploy to `vps-jane` and live-smoke `life.recall` through `/run/philotic/vps-jane.sock`, confirming `cross_agent_context_packet` is returned by the installed runner.
  - [x] Add `ContextPacket::from_muninn_recall` and `scripts/muninn_mcp.py recall --context-packet` so Muninn helper recall can emit `muninn_continuity` context refs for cross-agent use.
- [x] Decide whether remote trusted native Muninn access should standardize on SSH tunnels, Tailscale-only routing, or private HTTPS ingress with scoped keys.
  - [x] Standardize current remote trusted native path on SSH tunnel to loopback.
  - [x] Add `just muninn-private-smoke` to prove local health, remote private binding, and tunneled MCP health.
  - [x] Add `just mcp-client-uat` to prove local Codex/Muninn posture and token-scoped external MCP tool projection when live bearers are supplied.
  - [x] Run `just mcp-client-uat remote-native` against `vps-jane`, confirming loopback-only native binding and SSH-tunneled MCP health.
  - [ ] Revisit Tailscale-only/private HTTPS only after credential lifecycle and client config are explicit.

### WI 1: Session Management

Seam IDs: `session-leases`

- [x] Decide that session state has one canonical home in the Context Graph; apartment checkpoints are derived recovery projections, not a second source of truth.
- [x] Generalize session as a cross-component coordination envelope rather than an agent-only transcript.
- [x] Add graph-modeled session entities for session lifecycle, participants, and turns.
- [x] Bind transport identities in `membrane` to stable `session_id` values.
- [ ] Add session leases / ownership semantics for active work.
- [x] Persist session timeline/progress events while keeping the IPC plane general.
- [x] Support recovery flows at the session layer.
- [x] Support approval flows at the session layer.
- [ ] Define the canonical compact session envelope so session compaction targets:
  - live status and pending work
  - active role/incarnation
  - bounded local working memory
  - bounded recent-turn/control window
  - compact session-local facts only
- [ ] Define the first `CompactSessionEnvelope` shape:
  - `session_identity`
  - `live_status`
  - `active_role`
  - `working_state`
  - `recent_local_window`
  - `session_facts`
  - `checkpoint_metadata`
- [ ] Explicitly keep durable continuity out of the session envelope by default:
  - autobiographical memory
  - durable user relationship memory
  - general long-term topic memory
  - transcript archives

### WI 2: Agent Logic

Seam IDs: `session-compaction`

- [ ] Implement the bounded ZeroClaw-style loop in `philote`.
- [ ] Build context from session snapshot plus memory apartments.
- [ ] Execute tools with approval-aware flow control.
- [x] Keep local working turn state in the agent during execution.
- [x] Use `SyncApartment` as periodic derived snapshot/checkpoint sync back to the Context Graph, not as canonical session ownership.
- [ ] Add compaction/checkpoint policy so apartment sync stays structured and reasonably small.
- [ ] Make compaction preserve live session actuality rather than transcript bulk:
  - active commitments
  - unresolved tool/approval state
  - role-local working state still in play
  - smallest recent-turn window needed for coherence
  - session-local facts still live in this session
- [ ] Make compaction target `CompactSessionEnvelope` explicitly instead of freeform transcript summaries.
- [x] Add slash-command short-circuiting for deterministic agent/system commands before the normal model loop.
- [x] Add approval interrupts with explicit history and a pre-approval runtime path.
- [x] Extend the shared cross-component task error envelope beyond the current model/TTS path so tool-runner, membrane, and other routed components return structured failures instead of silent fallback strings.

## Atlas Follow-Through (2026-10-05)

Six work items from the 2026-09-30 Philotic Stack Atlas assessment, each with a detailed plan. Operator approved implementing all of them with the recommended option at every decision point (2026-10-07). Cloud sessions so far could not download crates (`static.crates.io` not allowlisted) or push `.github/workflows/*` (GitHub App lacks `workflows` permission). The parked workflow patches 0001–0003 were applied from mac-jane on 2026-10-07 (PR into develop); Rust slices proceed from mac-jane per [HANDOFF-2026-10-07-atlas-followthrough-mac-jane.md](HANDOFF-2026-10-07-atlas-followthrough-mac-jane.md).

- [ ] Mesh delivery guarantees (L1–L7): [MESH_DELIVERY_GUARANTEES_PROPOSAL.md](architecture/MESH_DELIVERY_GUARANTEES_PROPOSAL.md). DEF-182/184/192/059/211/185.
  - [x] L1 loud inbound (2026-10-07, test-green): per-event batch decode, gossip/undecodable/dropped-task heal tags, `DeliveryOutcome`, error reply to the originator of a dropped task. Live chaos check (`mesh_event_undecodable` within one tick) pending deploy.
  - [x] L2 gossip budget (2026-10-07, test-green): roster-size alarm `hotel_state_budget` (75%/100%), `hotel_state_send_failed`, `hotel_state.last_wire_bytes` persisted. Active-only gossip NOT done: receivers route to dormant guests.
  - [x] L3 doctor checks (2026-10-07): `mesh.ledger-backlog`, `mesh.hotel-state-budget`, `mesh.dead-letters`, `mesh.nonce-store`; live on mac-jane (found mbp-jane 2,195-row backlog and DEF-224 misaddressed rows; DEF-185 nonce proof green). vps-jane/mbp-jane runs owed.
  - [x] L6 option (a) (2026-10-07): dead cron broadcast emitters/handlers/builders deleted (DEF-184, IPC split P-d); behavior-neutral, tests unchanged.
- [ ] Watch-live burn-down (W0–W7): [WATCH_LIVE_BURNDOWN_PROPOSAL.md](architecture/WATCH_LIVE_BURNDOWN_PROPOSAL.md). Inventory, status vocabularies, procedure/hygiene/relocation proofs, doctor readiness.
  - [x] W0 inventory + vocabulary (2026-10-07): [process/WATCH_LIVE_BACKLOG.md](process/WATCH_LIVE_BACKLOG.md) seeded (22 items, due 2026-11-04); DEFECTS status vocabulary tightened and every row normalized (new DEF-223, renumbered from DEF-214 at merge — develop had already used 214); `scripts/docs-metadata-check.py` lints proposal and DEFECTS statuses (`--warn-only`, non-blocking `pr-check.yml` step (workflow patch 0001, applied 2026-10-07); make blocking after one week).
  - [x] W4 enablement (2026-10-07): ansible `philotic_memory_hygiene_enabled` (on for jane-vps). Proof window starts at the next vps deploy.
  - [ ] W1, W3, W5, W6 need hotel access; W3 step 5 and W7 are Rust.
  - [x] W2 proposal status reconciliation (2026-10-07): frontmatter `status`/`disposition` aligned with landed code across ~30 proposals; LIFE_GRAPH_ACTIVE gained frontmatter. Lint warnings cleared. Graph rescan (`phil graph scan`) pending from the main checkout after merge.
- [ ] IPC dispatch split (S0–S6): [IPC_DISPATCH_SPLIT_PROPOSAL.md](architecture/IPC_DISPATCH_SPLIT_PROPOSAL.md). `ipc.rs` → `ipc/` family modules, plus park-path fixes.
  - [x] S0 skeleton (2026-10-07): `service/ipc/mod.rs` + `ipc/tests.rs`, orphan doc removed, `await_holding_lock` denied outside tests; aiua tests 654 → 654 (PR #626).
  - [x] S1 pure free functions (2026-10-07): `tool_assembly`, `cron`, `surfaces`, `procedures`, `skills`, `agent_context` — verbatim, double-checked per commit; aiua tests 654 → 654.
  - [x] S2 small leaf families (2026-10-07): `components`, `memory`, `media_setup` (method moves); `cron`, `surfaces`, `hotel_status` arms → handlers; rule-4 test added; aiua tests 654 → 655.
  - [x] S3a (2026-10-12): skills/procedures arms, heal_autonomy, routing_policy, integrations, mcp_upstream, config_vault, mesh_invite; mod.rs 14,244 → 10,495. S3b (mcp_endpoint, session_snapshot, agent_bundle, remote_handoff, subagents, leases) open.
- [ ] Release train (R0–R7): [RELEASE_TRAIN_PROPOSAL.md](architecture/RELEASE_TRAIN_PROPOSAL.md). Sync main, `v0.2.0`, release artifacts, versioned installs, rollback, rollout proof.
  - [x] R0 runbook ([process/RELEASE.md](process/RELEASE.md)); `release/packages.toml` + `scripts/release-packages.sh`; `scripts/release-manifest.py`; R4 `just vps-deploy-release` + ansible release/rollback tasks; R5 `scripts/install-release-mac.sh`; R6/R7 `just rollback`, `just verify-release` (2026-10-07, validated locally: actionlint, shellcheck, ansible syntax + fake-tarball runs, 16 unit tests).
  - [x] R3 workflow changes: patches 0002 + 0003 applied 2026-10-07 (manifest package list re-verified identical: 16 `-p` flags after merging develop @ `36466d8b`).
  - [ ] R3 rehearsal: tag `v0.2.0-rc.1` on develop after R2.
  - [ ] R1 main sync, R2 version stamp (Rust), live installs + rollback drill per platform.
- [ ] Perimeter enforcement (P1–P8): [PERIMETER_ENFORCEMENT_PROPOSAL.md](architecture/PERIMETER_ENFORCEMENT_PROPOSAL.md). IPC identity, config ACL, vault AAD, MAC v2, signed placement, egress policy.
  - [x] P1 step 4: provisioning scripts register as `operator` via shared `scripts/philotic_ipc.py` (also DEF-209).
  - [x] P7 firewall: nftables `inet philotic` hotel-port filter (on for jane-vps, validated with `nft -c`); ONNX ufw allow narrowed to tailnet; dead `PHILOTIC_MESH_PSK` removed.
  - [x] P1 Rust (2026-10-07, test-green): socket 0600 + peer-uid check, no /tmp fallback, MCP owner refuses unregistered, `seq` u64, exec-plane accept allowlist. Live proof owed after deploy.
  - [ ] P2–P6 Rust slices; P7 mesh-config plaintext scrub (Rust `aiua load`), DEF-089, blob quota.
- [ ] Agent frontdoor next slices (F1–F7): [AGENT_FRONTDOOR_PROPOSAL.md § Next slices](architecture/AGENT_FRONTDOOR_PROPOSAL.md). DEF-211 rest, DEF-209, caller tags, schemas, rotation.
  - [x] F2 DEF-209 script framing fix; F5 schema export/import in `provision-agent-frontdoor.py` (2026-10-07). Live re-provision pairs with the F6 rotation drill.
  - [ ] F1, F3, F6 (Rust/doctor); F4 operator decision; F7 after F1+F6.

Cross-plan coordination: mesh L5 ⟷ frontdoor F1 (same change); IPC split S3/S5 must not run concurrently with perimeter P2/P3 or mesh L5; release R2 feeds watch-live W7.

## New Project: Agent Frontdoor (remote agents → Muninn + intel-graph)

Proposal: [AGENT_FRONTDOOR_PROPOSAL.md](architecture/AGENT_FRONTDOOR_PROPOSAL.md). Handoff: [HANDOFF-2026-09-30-agent-frontdoor-mac-jane.md](HANDOFF-2026-09-30-agent-frontdoor-mac-jane.md).
Seam IDs: `mcp-upstream-route-target`, `agent-frontdoor-endpoint`, `remote-muninn-bootstrap`, `frontdoor-proxy-loopback-trust`

- [x] S2 `scripts/muninn_mcp.py` frontdoor mode (`PHILOTIC_FRONTDOOR_URL` / `PHILOTIC_AGENT_MCP_TOKEN`); mock-frontdoor verified.
- [x] S1 compiled + tested on mac-jane after merging develop (5 new tests green, `just check` green).
- [x] S3 upstreams `muninn-cortex` (vps-jane) + `intel-graph` (mac-jane) registered with grants; endpoint provisioned; Traefik `/agent/mcp` + iptables live.
- [ ] S4 Hardening: proxy loopback trust DONE (#597, `is_trusted_loopback`); response-shape DONE (#601, no double-wrap); Mac-offline fast-fail = DEF-211 (30 s hang); endpoint config pushes dropped = DEF-212 (fixed #601); caller tag on writes: v1 relies on clients tagging (`claude`/`codex`), per-agent principal is in the endpoint audit.
- [x] S3 endpoint `agent-frontdoor` provisioned on vps-jane (:8912, mesh, 16 tools, tokens for claude-cloud/codex-cloud in mac Keychain `philotic-agent-frontdoor`); loopback smoke green (`muninn_mcp.py bootstrap` → `transport: frontdoor`).
- [x] S5 `.mcp.json` `philotic` server + AGENTS.md/CLAUDE.md remote-agent bootstrap (PR #605); cloud env settings are operator-side. Handoff back: `docs/HANDOFF-2026-10-01-agent-frontdoor-cloud.md`.
- [x] S6 credential class + `mcp-client-uat.sh agent-frontdoor` (#597); live 2026-10-01 after #601 deploy: public 16 tools, recall/graph round trips single-wrapped, live grant revoke refused immediately (no guest restart).

## New Project: Agent Loop Gap Closure

- [x] Review [AGENT_LOOP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/AGENT_LOOP_PROPOSAL.md).
- [x] Build real tool catalog with proper descriptions and schemas (Gap 3 — prerequisite for Gap 4).
  - [x] Add `class: Option<String>` field to `ToolDefinition` in `philote`.
  - [x] Create static `tool_catalog()` in `agent-core/src/catalog.rs` with real descriptions and schemas for `session.status`, `echo`, `workspace.list`, `workspace.read`.
  - [x] Add `AbstractToolRecord` to `ansible-mesh-core/src/graph.rs` as the context graph entity.
  - [x] Add `upsert_abstract_tool` / `get_abstract_tool` / `list_abstract_tools` to `GraphStorage` trait and `SqliteGraphStorage` impl.
  - [x] Seed catalog into context graph at hotel startup via `seed_abstract_tool_catalog`.
  - [x] Update both `default_tool_assembly_for_bindings` and `tool_assembly_from_allowed_incarnations` to look up from catalog before falling back to stubs.
- [x] Implement `preapproved_tools` and `preapproved_classes` evaluation in `approval_policy_allows` (Gap 4a).
  - [x] `tool_class()` and `tool_requires_approval()` added to `catalog.rs`.
  - [x] `approval_policy_allows` evaluates all three conditions in order: `auto_approve_all`, `preapproved_tools`, `preapproved_classes`.
  - [x] `handle_tool_call` enforces `approval_required` from `ToolPolicyAnnotation` before dispatch — agent-level gate independent of model intent.
  - [x] Policy annotations derive `policy_class` and `approval_required` from catalog.
  - [x] `agent.configure` tool: class `"config"`, `approval_required: true`. Handles `approval_policy.*`, `profile.*`, `bindings.*` paths with set/append/remove. Rebuilds tool assembly when bindings change.
- [x] Inject operator steering notes from `/approve`/`/deny` back into the model prompt (Gap 4b).
  - [x] `/approve <note>` re-submits to model with `[User approval steering]` prefix appended to turn context.
  - [x] `/deny <note>` re-submits as a new model turn with `[User denied the proposed action. Do this instead]` prefix.
  - [x] `/deny` without note fails the turn (existing behavior preserved).
  - [x] `resume_turn_with_steering` appends the note to `active_turn.user_content`, increments iteration, rebuilds prompt, re-submits to model.
- [x] Add `working_tool_history` to `WorkingTurn` and implement multi-turn tool re-entry loop with iteration cap (Gap 1).
  - [x] `working_tool_history: Vec<(ToolCall, ToolResult)>` added to `WorkingTurn`; serialized into checkpoint and rehydrated from it.
  - [x] `push_tool_history` and `build_reentry_prompt` added to `SessionState`.
  - [x] `build_reentry_prompt` appends `[Tool call history]` section with numbered call/result pairs; directs model to continue or respond.
  - [x] `handle_tool_result` rewritten: pairs result with `pending_tool_call`, pushes to history, checks `MAX_TOOL_ITERATIONS` (10), increments `iteration`, re-submits `generate_text` to model. Loop exits only on `Respond`, `Fail`, `RequestApproval`, or iteration cap.
  - [x] `interpret_tool_result` (old early-close stub) no longer called.
- [x] Add `MediaRoutingPolicy` to `AgentProfile` and make media action selection configurable per agent (Gap 2).

## New Project: Agent Incarnation Model

Model revised: same-self role incarnations now default to context shifts with shared durable memory, while spawned subagents remain the default path for delegated parallel labor. See [AGENT_INCARNATION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/AGENT_INCARNATION_PROPOSAL.md) and [ROLE_CONTEXT_SHIFT_AND_DELEGATED_SUBAGENTS_WHITEPAPER.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/ROLE_CONTEXT_SHIFT_AND_DELEGATED_SUBAGENTS_WHITEPAPER.md).

Seam IDs: `role-incarnation-records`, `active-membrane-routing`, `handoff-skill`

### Skill Catalog + Toolset Profiles (prerequisite for role provisioning)
- [x] Add `AbstractSkillRecord` to `ansible-mesh-core/src/graph.rs` (parallel to `AbstractToolRecord`).
- [x] Add `upsert_abstract_skill` / `get_abstract_skill` / `list_abstract_skills` to `GraphStorage` trait and `SqliteGraphStorage`.
- [x] Add `ToolsetProfileRecord` to the context graph (`toolset_profile` node kind).
- [x] Add `upsert_toolset_profile` / `get_toolset_profile` / `list_toolset_profiles` to `GraphStorage` trait and `SqliteGraphStorage` impl.
- [x] Seed the first built-in handoff/governance abstract skills at hotel startup.
- [x] Seed built-in toolset profiles at hotel startup: `orchestrator`, `codex`, `research`, `utility` via `seed_toolset_profiles`.
- [x] Update session binding assembly to expand skill grants into `implied_tools` when building `tools_for_model`.

### Role Incarnation Records
- [x] Add `RoleIncarnationRecord` and `TurnLoopConfig` to the context graph (`role_incarnation` node kind).
- [x] Add `upsert_role_incarnation` / `get_role_incarnation` / `list_role_incarnations` to `GraphStorage`.
- [x] Add `ConfigureRole` IPC action (orchestrator → hotel); hotel enforces orchestrator-only writes for the same agent identity.
- [x] Define the first rigid orchestrator-owned role creation/update workflow contract, with `role.authoring` narrowed to cognitive payload assembly and `role.create_or_update` seeded as the governed workflow home over the existing `role.configure` execution surface.
- [x] Seed session bindings from the role's `toolset_profile` when a role incarnation session is initialized.
- [ ] Define the canonical shared-self role contract:
  - base identity and durable memory remain shared
  - role addendum is additive
  - working memory is role-local
  - effective toolset and skillset are role-scoped overlays
- [x] Define the first compatibility-first `RoleActivation` contract and thread it through hotel snapshot -> `SessionState` -> context projection:
  - activation reason
  - requested_by
  - role addendum
  - toolset profile reference
  - effective skillset
  - working memory policy
  - memory projection policy
- [x] Expand `RoleActivation` beyond the first compatibility slice:
  - base identity reference
  - explicit skillset profile reference
  - richer activation requester semantics
  - tighter role activation policy ownership

### Active Membrane Routing
- [x] Add `active_incarnation_id` to `SessionRecord` in the Context Graph.
- [x] Update IpcServer task routing to read `active_incarnation_id` before routing inbound agent tasks.
- [x] Default to orchestrator incarnation if active ID is unregistered.
- [x] Park inbound agent tasks and request on-demand materialization when a configured active role is missing locally.
- [ ] Buffer inbound during explicit handoff/materialization before switching active route ownership.
- [ ] Define when same-identity handoff should activate a role in-place versus waking or materializing a separate role process.

### Handoff Skill + Membrane Switching
- [x] Implement `HandoffToRole { role_name, handoff_bundle }` and `HandoffBack { summary, return_to? }` IPC actions.
- [x] Define the first generic orchestrator-owned `handoff.to_role` workflow skill: trigger patterns, target-role selection, context bundle assembly, role-local cleanup steps, return conditions, and context-shift semantics.
- [x] Decide what role metadata the generic handoff workflow reads so we do not regress into per-role bespoke skill-pair manifests unless the generic approach proves too weak.
- [x] Define the first compatibility-first `SameIdentityHandoffPacket` through the existing `HandoffBundle` wire path:
  - handoff_reason
  - active_goal
  - active_constraints
  - relevant_session_facts
  - working_summary
  - suggested_memory_refs
  - expected_return_mode
  - cleanup_actions
- [ ] Expand `SameIdentityHandoffPacket` into its fuller contract:
  - from_role / to_role
  - tighter session-fact ownership
  - workflow-owned assembly rules
  - explicit return-mode semantics beyond the current compatibility slice
- [x] Add `/role <name>` and `/back` slash commands for manual membrane switching.
- [x] Add `/roles` or equivalent status surface so operators can inspect configured roles and the active routed incarnation without guessing.

### Governed Workflow Skills
- [x] Write [GOVERNED_WORKFLOW_SKILLS_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/GOVERNED_WORKFLOW_SKILLS_PROPOSAL.md).
- [x] Define the first `WorkflowSkillRecord` boundary and decide when it should supersede plain `AbstractSkillRecord` for governed flows (added to `ansible-mesh-core` graph/storage traits).
- [x] Specify target-boundary classes and rules for:
  - same-agent role handoff / context shift (`handoff.to_role` updated with required `target_focus_framing`)
  - peer Philotic agent delegation (added `delegate.to_peer`)
  - external cognitive peer handoff (added `delegate.to_external_cognitive_peer`)
- [x] Define bounded context packaging and return contracts for peer/external workflows so they do not quietly inherit same-identity handoff assumptions.

### Inactive TTL + On-Demand Rematerialization
- [x] Add `inactive_ttl_seconds` to `RoleIncarnationRecord`.
- [x] Extend supervisor loop TTL check: reclaim inactive non-membrane-owner role processes after TTL.
- [ ] On rematerialization: hotel sends session snapshot to restore working memory from Tier 2.
- [ ] Keep concurrent role materialization explicitly conditional; do not let TTL/rematerialization policy silently become the default role ontology.

### Workers / Subagents
- [x] Implement `SpawnSubagent` execution and async result routing back to parent incarnation (Block D — lease + hook registries; `SpawnSubagentOk`/`SpawnSubagentProposal` responses).
- [x] Thread the first compatibility-first `SpawnSubagent` request boundary through shared IPC with explicit structured `SUBAGENT_NOT_IMPLEMENTED` hotel rejection.
- [x] Split `philote` into lib + `philote` (persona) + `philote-worker` (subagent worker) binaries; define `AgentDriver` trait (Block E).
- [x] Add `skill.register` IPC handler in hotel (`RegisterSkill` → Layer 1 validate → `AbstractSkillRecord` persist → `SkillRegistered` response) (Block F).
- [x] Add `skill.register` and `subagent.spawn` tools to abstract tool catalog + `is_local_agent_tool()` + `execute_local_agent_tool()` IPC dispatch (Block F).
- [x] Fix subagent spawn path: add `PHILOTIC_AGENT_ID` to worker env in `config_json`; add `set_guest_active` to `GraphStorage`; deactivate guest on `ReleaseSubagent` to stop supervisor respawn loop. (`PHILOTIC_AGENT_MODE=subagent` superseded by the `philote-worker` binary split in Block E.)
- [x] Add `/abandon` slash command; fires `FireSubagentHook(TurnCompleted, completed=false)` when `PHILOTIC_PARENT_GUEST_ID` is set; handles all 4 match sites in runtime.rs.
- [x] Define the first compatibility-first `SubagentDelegation` contract and parent-side builder:
  - parent role
  - goal
  - context packet
  - allowed tools
  - allowed skills
  - memory allowance
  - write-back allowance
  - iteration budget
  - ttl
  - completion contract
- [ ] Expand `SubagentDelegation` beyond the compatibility-first slice:
  - explicit parent turn/task provenance
  - workflow-owned context-packet assembly rules
  - richer completion artifact semantics
  - tighter policy ownership for memory and write-back rights
- [ ] Define delegation policy inputs that determine spawned subagent tool access, skill access, memory allowance, and write-back rights.
- [ ] Make subagents explicitly lightweight by default:
  - bounded mission packet
  - no direct membrane ownership
  - little or no durable memory by default
  - report-back contract to the parent role

### Memory
- [ ] Add `session_facts` apartment type and `UpdateMemory` IPC with hotel-side rate/size enforcement.
- [ ] Add Muninn tool surface (`memory.search`, `memory.store`) as hotel-mediated tools with auto-injection into prompt context.
- [ ] Add `/memory show` and `/memory reset` slash commands.

### Inter-Agent Communication
- [ ] Add `known_peers` (local hotel, role=agent) to session snapshot.
- [ ] Validate same-hotel peer task emission via existing `EmitTask` before designing `DelegateToPeer`.

## New Project: Agent Context Management

- [x] Pin the need for a dedicated management plane for agent-owned and operator-owned context graph mutations instead of continuing to rely on `mesh-config.json` edits plus restart cycles.
- [x] Accept the first implementation target as a hotel-mediated self-update path that writes canonical `AgentIdentityRecord` state rather than only mutating `philote` session-local profile data.
- [ ] Define the first request/response contract for `agent.context.update`, including:
  - self-only scope
  - path/update semantics
  - refreshed canonical profile projection on success
  - structured denial/validation failures
- [ ] Implement hotel-side validation and patching for the first bounded allowlist:
  - `identity_text`
  - `user_context_text`
  - `memory_summary`
  - `voice_response_policy.*`
  - `media_routing_policy.*`
- [ ] Refresh live runtime profile state from the hotel response after successful update instead of continuing to treat local `agent.configure` mutation as canonical.
- [ ] Define the first hotel-mediated self-management tool for bounded agent profile updates:
  - `identity_text`
  - `user_context_text`
  - `memory_summary`
  - `voice_response_policy.*`
  - `media_routing_policy.*`
- [ ] Define the first admin/operator management surface for inspecting and mutating any agent's context graph-backed profile/config.
- [ ] Decide which profile fields are self-editable vs admin-only, especially:
  - `soul_text`
  - transport config
  - model defaults
  - role/incarnation definitions
- [ ] Make the shared-identity boundary explicit in context management:
  - agent identity fields remain canonical at the agent layer
  - role addenda are additive posture only
  - role governance must not replace or fork the base identity layer
- [ ] Make runtime/profile updates flow through hotel-owned validation, authorization, persistence, and audit logging rather than direct file edits.

## New Project: Context And Memory Engines

Seam IDs: `context-engine-contract`, `deterministic-context-assembly`, `memory-engine-contract`, `graph-muninn-memory-dual-path`, `philotic-native-memory-integration`

- [ ] Review [PLUGGABLE_CONTEXT_ENGINE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/PLUGGABLE_CONTEXT_ENGINE_PROPOSAL.md).
- [ ] Review [MEMORY_ENGINE_ABSTRACTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MEMORY_ENGINE_ABSTRACTION_PROPOSAL.md).
- [x] Define the first context-engine contract for deterministic turn context assembly.
- [x] Lock the canonical vocabulary for context assembly scope:
  - `conversation turn` for the external exchange boundary
  - `cognitive step` for internal reasoning/action within that boundary
- [ ] Define the first memory-engine contract for `search`, `store`, and provenance.
- [x] Define the first five context layers with owner, authority, mutability, and projection budget:
  - identity
  - relationship
  - session
  - working
  - knowledge
- [x] Publish the first compact layer contract table for:
  - canonical owner
  - authority level
  - refresh timing
  - promotion target
- [x] Define the first mutability classes for context layers:
  - `static_for_turn`
  - `refreshable`
  - `live_local`
- [x] Define the first concrete context-engine payload shapes:
  - `ConversationTurnScope`
  - `CognitiveStepScope`
  - `LayerContribution`
  - `ContextProjection`
  - `LayerPayload`
- [x] Prove one current context path and one current memory path behind those abstractions.
- [x] Thread the first structured `ContextProjection` path from `philote` into outbound model requests and through `model-router` prompt composition.
- [x] Carry session `active_incarnation_id` through the canonical snapshot, context projection, and model-router prompt composition so agent identity and active role posture stop being silently conflated.
- [ ] Review [MEMORY_RELATION_LIFECYCLE_WHITEPAPER.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MEMORY_RELATION_LIFECYCLE_WHITEPAPER.md).
- [ ] Define the first memory-formation contract:
  - candidate capture checkpoints
  - candidate payload shape
  - admission/promotion authority
- [ ] Define the first provisional relation-layer contract:
  - relation sources
  - relation lifetimes
  - confidence/authority semantics
  - promotion vs decay rules
- [ ] Define the first sleep/consolidation cycle contract:
  - reinforce
  - merge
  - weaken
  - archive/forget

## New Project: Admin Role And Surfaces

Seam IDs: `admin-posture-model`, `session-admin-elevation`, `cli-tui-admin-surface`, `action-grant-contract`

- [ ] Review [ROLE_POSTURE_AND_ADMIN_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/ROLE_POSTURE_AND_ADMIN_PROPOSAL.md).
- [ ] Review [CONTROL_PLANE_ADMIN_SURFACE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/CONTROL_PLANE_ADMIN_SURFACE_PROPOSAL.md).
- [ ] Make the admin role a first-class posture in role/incarnation records and operator UX.
- [ ] Define the first elevation model explicitly:
  - principal requests elevation
  - session carries elevated posture
  - hotel decides eligibility
  - dangerous actions use short-lived action grants
- [ ] Define the first admin action-grant contract:
  - `grant_id`
  - `principal_id`
  - `session_id`
  - `hotel_id`
  - `action_class`
  - optional `action_target`
  - TTL / expiry
  - one-time-use / nonce semantics
- [ ] Keep the conversational role intentionally narrow and membrane-facing by default.
- [ ] Define the first deterministic context-graph manager surface in the main CLI.
- [ ] Define the first TUI-backed admin workflow on top of that control plane.
- [ ] Define the first membrane-brokered admin workflow for secret add/rotate initiation where:
  - `membrane` starts the authenticated operator flow
  - hotel control plane owns authorization and mutation
  - vault owns secret persistence
- [ ] Make channel-agnostic admin ingress explicit so hotels without `membrane` remain fully manageable through CLI/TUI control-plane surfaces.
- [ ] Define eligibility rules for admin elevation:
  - trusted principal
  - approved channel/surface
  - hotel policy allows elevation
  - bounded TTL / expiry / revocation
- [ ] Prove one first grant-backed admin flow for vault secret add/rotate initiation before broadening admin mutations.

## New Project: Agent Plugin Hooks

Seam IDs: `agent-hook-registry`, `transcription-hook-extraction`

- [ ] Review [AGENT_PLUGIN_HOOKS_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/AGENT_PLUGIN_HOOKS_PROPOSAL.md).
- [ ] Define the first bounded hook families for context, memory, transcription, and response post-processing.
- [ ] Align hook timing and scope to the context-engine vocabulary:
  - run per `conversation turn` where appropriate
  - refresh at named `cognitive step` checkpoints where needed
- [ ] Define the first explicit hook checkpoints:
  - `conversation_turn.start`
  - `cognitive_step.context_build`
  - `checkpoint.before_model`
  - `checkpoint.after_model`
  - `checkpoint.after_tool`
  - `checkpoint.before_reply`
  - `conversation_turn.end`
- [x] Define the first concrete hook payload/result shapes:
  - `HookRequest`
  - `HookResult`
  - `RefreshRequest`
  - `PromotionAction`
- [ ] Move one live seam behind the hook model before broadening the design story.

## New Project: Local Admin Fallback Model

Seam IDs: `local-admin-capability-envelope`, `onnx-admin-fallback-path`

- [ ] Review [LOCAL_ADMIN_FALLBACK_MODEL_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/LOCAL_ADMIN_FALLBACK_MODEL_PROPOSAL.md).
- [ ] Define the first bounded local-admin capability envelope.
- [ ] Decide how ONNX fits for embeddings, tool-calling support, and local degraded-mode admin workflows.
- [ ] Prove one local fallback path without external models.

## New Project: EmbeddingGemma Swap

Seam IDs: `embeddinggemma-swap-validation`

- [x] Add [EMBEDDINGGEMMA_SWAP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/EMBEDDINGGEMMA_SWAP_PROPOSAL.md) and register seam.
- [x] Start graph workstream for this session and claim the seam.
- [ ] Switch graph embedding default from MiniLM to EmbeddingGemma in the active sidecar path.
- [ ] Run embedding smoke validation: `graph_embed`, `graph_embed_batch(kind=proposal)`, `graph_semantic_search`.
- [ ] Record session decision and verification status in graph before close-out.

## New Project: Multi-Agent Coding Fleet

Proposal: [MULTI_AGENT_CODING_FLEET_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MULTI_AGENT_CODING_FLEET_PROPOSAL.md)
Seam IDs: `cross-agent-seam-ownership`, `role-charter-contract`, `verification-custody`, `handoff-packet-shape`

- [x] Open proposal for multi-agent parallel coding topology across Codex, Claude Code, Gemini/Antigravity, and Copilot.
- [ ] Define first role charters with explicit authority boundaries:
  - orchestrator
  - implementer
  - explorer/reviewer
  - verifier
  - docs/state maintainer
- [ ] Define and enforce first delegation packet schema:
  - `seam_id`
  - `truth_level`
  - `in_scope`
  - `out_of_scope`
  - `success_condition`
  - `output_contract`
  - `verification_expectation`
- [ ] Run first pilot with two parallel implementation lanes plus independent verifier lane.
- [ ] Capture at least one observed coordination failure and codify it into a standing workflow rule.

## New Project: OpenClaw Parity And Migration

- [ ] Review [OPENCLAW_PARITY_MIGRATION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/OPENCLAW_PARITY_MIGRATION_PROPOSAL.md).
- [ ] Build the first explicit parity matrix for OpenClaw capability vs Philotic owner/confidence/gap.
- [ ] Identify the minimum migration-critical seams beyond simple feature demos.

## New Project: Agent Loop Gap Closure

- [x] Review [AGENT_LOOP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/AGENT_LOOP_PROPOSAL.md).
- [x] Build real tool catalog with proper descriptions and schemas (Gap 3 — prerequisite for Gap 4).
  - [x] Add `class: Option<String>` field to `ToolDefinition` in `philote`.
  - [x] Create static `tool_catalog()` in `agent-core/src/catalog.rs` with real descriptions and schemas for `session.status`, `echo`, `workspace.list`, `workspace.read`.
  - [x] Add `AbstractToolRecord` to `ansible-mesh-core/src/graph.rs` as the context graph entity.
  - [x] Add `upsert_abstract_tool` / `get_abstract_tool` / `list_abstract_tools` to `GraphStorage` trait and `SqliteGraphStorage` impl.
  - [x] Seed catalog into context graph at hotel startup via `seed_abstract_tool_catalog`.
  - [x] Update both `default_tool_assembly_for_bindings` and `tool_assembly_from_allowed_incarnations` to look up from catalog before falling back to stubs.
- [x] Implement `preapproved_tools` and `preapproved_classes` evaluation in `approval_policy_allows` (Gap 4a).
  - [x] `tool_class()` and `tool_requires_approval()` added to `catalog.rs`.
  - [x] `approval_policy_allows` evaluates all three conditions in order: `auto_approve_all`, `preapproved_tools`, `preapproved_classes`.
  - [x] `handle_tool_call` enforces `approval_required` from `ToolPolicyAnnotation` before dispatch — agent-level gate independent of model intent.
  - [x] Policy annotations derive `policy_class` and `approval_required` from catalog.
  - [x] `agent.configure` tool: class `"config"`, `approval_required: true`. Handles `approval_policy.*`, `profile.*`, `bindings.*` paths with set/append/remove. Rebuilds tool assembly when bindings change.
- [x] Inject operator steering notes from `/approve`/`/deny` back into the model prompt (Gap 4b).
  - [x] `/approve <note>` re-submits to model with `[User approval steering]` prefix appended to turn context.
  - [x] `/deny <note>` re-submits as a new model turn with `[User denied the proposed action. Do this instead]` prefix.
  - [x] `/deny` without note fails the turn (existing behavior preserved).
  - [x] `resume_turn_with_steering` appends the note to `active_turn.user_content`, increments iteration, rebuilds prompt, re-submits to model.
- [x] Add `working_tool_history` to `WorkingTurn` and implement multi-turn tool re-entry loop with iteration cap (Gap 1).
  - [x] `working_tool_history: Vec<(ToolCall, ToolResult)>` added to `WorkingTurn`; serialized into checkpoint and rehydrated from it.
  - [x] `push_tool_history` and `build_reentry_prompt` added to `SessionState`.
  - [x] `build_reentry_prompt` appends `[Tool call history]` section with numbered call/result pairs; directs model to continue or respond.
  - [x] `handle_tool_result` rewritten: pairs result with `pending_tool_call`, pushes to history, checks `MAX_TOOL_ITERATIONS` (10), increments `iteration`, re-submits `generate_text` to model. Loop exits only on `Respond`, `Fail`, `RequestApproval`, or iteration cap.
  - [x] `interpret_tool_result` (old early-close stub) no longer called.
- [x] Add `MediaRoutingPolicy` to `AgentProfile` and make media action selection configurable per agent (Gap 2).

## New Project: Agent Incarnation Model

Model revised: three-kind taxonomy (conversational/worker/subagent) replaced with role incarnations + workers/subagents. See [AGENT_INCARNATION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/AGENT_INCARNATION_PROPOSAL.md).

### Skill Catalog + Toolset Profiles (prerequisite for role provisioning)
- [x] Add `AbstractSkillRecord` to `ansible-mesh-core/src/graph.rs` (parallel to `AbstractToolRecord`).
- [x] Add `upsert_abstract_skill` / `get_abstract_skill` / `list_abstract_skills` to `GraphStorage` trait and `SqliteGraphStorage`.
- [x] Add `ToolsetProfileRecord` to the context graph (`toolset_profile` node kind).
- [x] Add `upsert_toolset_profile` / `get_toolset_profile` / `list_toolset_profiles` to `GraphStorage` trait and `SqliteGraphStorage` impl.
- [x] Seed built-in toolset profiles at hotel startup (see main section above).
- [x] Update session binding assembly to expand skill grants into `implied_tools` when building `tools_for_model`.

### Role Incarnation Records
- [ ] Add `RoleIncarnationRecord` and `TurnLoopConfig` to the context graph (`role_incarnation` node kind).
- [ ] Add `upsert_role_incarnation` / `get_role_incarnation` / `list_role_incarnations` to `GraphStorage`.
- [x] Add `ConfigureRole` IPC action (orchestrator → hotel); hotel enforces orchestrator-only writes.
- [x] Seed session bindings from the role's `toolset_profile` when a role incarnation session is initialized.

### Active Membrane Routing
- [ ] Add `active_incarnation_id` to `SessionRecord` in the Context Graph.
- [ ] Update IpcServer task routing to read `active_incarnation_id` before routing inbound agent tasks.
- [ ] Default to orchestrator incarnation if active ID is unregistered; buffer inbound during materialization.

### Handoff Skill + Membrane Switching
- [x] Implement `HandoffToRole { role_name, handoff_bundle }` and `HandoffBack { summary, return_to? }` IPC actions.
- [x] Define the first handoff skill shape: trigger patterns, context bundle assembly, cleanup steps.
- [x] Add `/role <name>` and `/back` slash commands for manual membrane switching.
- [x] Fix handoff turn termination: call `complete_local_command` on success to prevent model continuation hallucinations.
- [x] Exempt `handoff.back` from mandatory operator approval for fluid returns.

### Inactive TTL + On-Demand Rematerialization
- [x] Add `inactive_ttl_seconds` to `RoleIncarnationRecord`.
- [x] Extend supervisor loop TTL check: reclaim inactive non-membrane-owner role processes after TTL.
- [ ] On rematerialization: hotel sends session snapshot to restore working memory from Tier 2.

### Workers / Subagents
- [x] Implement `SpawnSubagent` IPC and async result routing back to parent incarnation (see main Workers section above).
- [x] Fix subagent spawn path (see main Workers section above).
- [x] Add `/abandon` slash command (see main Workers section above).

### Memory
- [ ] Add `session_facts` apartment type and `UpdateMemory` IPC with hotel-side rate/size enforcement.
- [ ] Add Muninn tool surface (`memory.search`, `memory.store`) as hotel-mediated tools with auto-injection into prompt context.
- [ ] Add `/memory show` and `/memory reset` slash commands.

### Inter-Agent Communication
- [ ] Add `known_peers` (local hotel, role=agent) to session snapshot.
- [ ] Validate same-hotel peer task emission via existing `EmitTask` before designing `DelegateToPeer`.

## New Project: Philotic Agent Loop

- [x] Write a dedicated proposal for the Philotic loop architecture using Pi as the core turn-engine reference. → Superseded by COGNITIVE_LOOP_PROPOSAL.md
- [x] Write an implementation spec for loop state, events, checkpoints, tools, and approval interrupts. → Covered in COGNITIVE_LOOP_PROPOSAL.md
- [ ] Define the provider boundary (`transformContext`, `convertToLlm`, tool/result records, structured outputs).
- [ ] Define the bounded execution loop and checkpoint boundaries.
- [ ] Define approval interrupt/resume semantics.
- [ ] Define loop event streaming and tracing payloads.

## New Project: Cognitive Loop Architecture

Proposal: [COGNITIVE_LOOP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/COGNITIVE_LOOP_PROPOSAL.md)
Seam IDs: `context-envelope-contract`, `memory-local-tools`, `active-plan-streaming`, `rules-tier`

### Slice 1 — Context Envelope Fix (unblocks everything else)
- [x] Add `build_reentry_context_envelope()` to `session.rs` — returns full `(prompt, context, context_projection, tools)`.
- [x] Ensure all cognitive calls (initial + re-entry) send `context: Some(...)`, `context_projection: Some(...)`, `response_contract: Some(...)`.
- [x] Add `tool_history` as a context envelope section in `model_context_from_projection` — always present, empty on initial turn, populated on re-entry.
- [x] Add `ToolHistoryEntry` to `ContextEnvelope` in model-router; parse and render `[Tool call history]` in `composed_prompt_text()`.
- [x] `handle_tool_result` now uses `build_reentry_context_envelope()` — model-router receives full structured envelope on every re-entry.
- [x] Keep `build_reentry_context_envelope()` on the same cognitive tool-projection policy as initial turns, so low-intent re-entry does not bypass affordance suppression.
- [ ] `active_plan` as context section (deferred to Slice 4).

### Slice 2 — Settings Tree
- [x] Add `AgentSettings`, `ContextWindowPolicy`, `MemoryPolicy`, `ExecutionPolicy` structs to `session.rs`.
- [x] Create `docs/architecture/AGENT_SETTINGS_CATALOG.md` — full catalog with types, defaults, valid ranges.
- [x] Expand `agent.configure` config paths to `settings.*` prefix (9 new paths, all clamped).
- [x] Add dialogue window char-budget filtering in `model_context_from_projection`.
- [x] Wire `settings.memory.memory_window_size` into `complete_active_turn` (replaces hardcoded `8`).
- [x] Wire `settings.execution.iteration_cap` into `handle_tool_result` (removes `MAX_TOOL_ITERATIONS` constant).
- [x] Time-based dialogue window filtering: `created_at: u64` on `TurnRecord`; time-first roll-off (minutes), then char-budget pass on what remains.

### Slice 3 — Memory Local Tools ✓
- [x] Add `memory.recall` to `catalog.rs` — class `"memory"`, approval: false, local-agent execution.
- [x] Add `memory.remember` to `catalog.rs` — class `"memory"`, approval: false, local-agent execution.
- [x] Wire `memory.recall` handler in `runtime.rs` → `engine.activate(query, SelfOnly, limit)`.
- [x] Wire `memory.remember` handler in `runtime.rs` → `engine.remember(SelfOnly, ...)`.
- [x] Add `memory` skill entry in `skill_implied_tools` (implies `memory.recall` + `memory.remember`).
- [x] `is_local_agent_tool` recognises `memory.recall` and `memory.remember` — routes as `local_agent`.
- [ ] Add `memory_summary` response channel to Gemini schema (alongside `memory_concept`). (deferred)

### Slice 4 — Active Plan + Streaming ✓
- [x] Add `ActivePlan` + `PlanStep` structs; `active_plan: Option<ActivePlan>` + `consecutive_step_failures: u32` on `WorkingTurn`.
- [x] Capture plan from model response in `handle_model_response`; emit `plan_ready` on first capture.
- [x] Turn events: `step_started` (handle_tool_call), `step_completed` / `step_failed` / `loop_recovering` (handle_tool_result). Gated by `stream_tool_events` setting.
- [x] Stall detection: `consecutive_step_failures >= stall_detection_threshold` → `fail_active_turn` with "Stall detected" message. Failures reset to 0 on any successful step.
- [x] `active_plan` added to context envelope (model sees current plan on re-entry) and Gemini response schema (`active_plan` channel in response_contract).
- [x] `active_plan` threaded through `serialize_text_result` and `ProviderOutput::Text` in model-router.

### Slice 5 — Rules Tier ✓
- [x] Add `RuleRecord` to context graph in `ansible-mesh-core/src/graph.rs` (alongside `AbstractToolRecord`).
- [x] Add `upsert_rule` / `get_rule` / `list_rules` to `GraphStorage` trait and `SqliteGraphStorage` impl.
- [x] Add `rule.propose` tool to `catalog.rs` — class `"config"`, always requires operator approval (bypasses preapproval like `is_admin_role_creation`).
- [x] Inject rules into `instructions` section on session snapshot (fetched at session init via `IpcRequest::ListRules`; stored in `SessionState.rules`; rendered as `[Rules]` block in `project_session_context`).
- [x] Wire `CognitiveOutcome` → Rule elevation pathway via hotel IPC: `ProposeRule`/`ListRules` IpcRequest variants; `RuleProposed`/`RuleList` IpcResponse variants; `execute_local_agent_tool` dispatches `rule.propose` → hotel → `upsert_rule`; operator-confirmed via always_require_human gate.

## New Project: Guest Binary Resolution

- [ ] Review [GUEST_BINARY_RESOLUTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/GUEST_BINARY_RESOLUTION_PROPOSAL.md).
- [x] Replace hardcoded `target/debug/<name>` paths in `guest_seed_for_profile` with configurable absolute paths or binary names resolved via `PHILOTIC_BIN_DIR`.
- [x] Align seeded guest binary names with actual compiled binary names (`model-router` instead of `model-controller-gemini`/`model-controller-elevenlabs`).
- [x] Define the dev-mode vs deployed-mode binary resolution contract so the same seed logic works in both environments without shims.
- [x] Remove the `target/debug/` Ansible shim task once the Rust code is fixed.
- [x] Define placeholder policy for unimplemented guests (e.g. `tool-runner`) — skip or warn rather than fail spawn.

## New Project: Red Hat Ansible / VPS Deployment Boundary

Seam IDs: `secret-handling-hardening`, `watched-live-vps-smoke`, `artifact-distribution-rollout`

- [x] Pin the architecture boundary between Red Hat Ansible as the outer deployment orchestrator and Philotic `aiua` as the inner hotel runtime authority.
- [x] Define the first Linux/VPS deployment contract:
  - host prerequisites
  - filesystem layout
  - service manager shape
  - config/secrets inputs
  - binary/artifact placement
- [ ] Remove plaintext secret-file assumptions from the VPS deployment path:
  - no raw secrets in `mesh-config.json`
  - no plaintext `secrets.env`
  - encrypted bootstrap material or platform secret-store handoff only
- [x] Define the first peer inventory/rendering contract for deployed hotels so cross-host mesh no longer depends on loopback assumptions.
- [ ] Prove a first VPS deployment smoke for one hotel.
- [ ] Prove a first multi-host or local-to-VPS two-hotel roundtrip.
- [ ] Render and deploy the canonical `vps-jane` hotel on `jane-vps` with a Beacon agent profile, VPS-local `import_workspace`, and hotel-scoped Telegram credentials so Beacon can be UATed on the VPS test stack.
- [ ] Standardize canonical hotel naming across the active mesh:
  - local desktop default hotel should migrate from legacy `default` to `mac-jane`
  - MacBook Pro hotel remains `mbp-jane`
  - VPS hotel should migrate from transitional `beacon-test-hotel` to `vps-jane`
  - deploy paths should clean stale previous-name graph records so old identities do not persist as phantom peers after rename
  - complete the live graph/profile/invite migration without losing existing trust edges or operator surfaces

## New Project: Native Overlay / VPN

- [x] Decide that Philotic should separate UDP control-plane gossip from point-to-point execution transport rather than treating one datagram path as the final carriage for all inter-hotel work.
- [x] Capture the migration constraint that hotel identity must be independent of current host VPN reachability so Tailscale/WireGuard can be replaced without a routing-schema rewrite.
- [ ] Define the first tower execution-transport contract:
  - transport negotiation inputs
  - reachability advertisement shape
  - reliability / streaming expectations
  - blob handoff boundary
- [ ] Define the first application-layer trust contract for a future native overlay:
  - hotel identity keys
  - mutual authentication
  - authorization
  - rotation / revocation
- [x] Add execution-plane reachability advertisement to the hotel capability registry.
- [x] Implement the first point-to-point hotel execution transport for routed tasks.
- [x] Move remote model/tool/task execution off raw UDP Beacon payload bodies.
- [ ] Define NAT traversal / relay requirements explicitly before committing to a self-hosted overlay transport.

## New Project: Perimeter Egress Control

Seam refs and the implemented slice detail live in [PERIMETER_EGRESS_CONTROL_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/PERIMETER_EGRESS_CONTROL_PROPOSAL.md).

- [x] Close the `bash.exec` egress bypass (shell egress fence): compiled-in `exec_guard::detect_network_egress` detector + `McpEgressPolicy` decision at both raw-shell dispatch points (tool-runner, philote runtime); loopback/tailnet allowed, all else denied and redirected to `http:<binding>.request`; `PHILOTIC_SHELL_EGRESS_ALLOW` env widening. Verified: test-green (exec-guard net_egress suite + tool-runner boundary tests). `Slice: codex/governed-egress-skilldag`.
- [x] Plug governed egress into the SkillDAG: seed a validated `net.http` skill (pure eligibility gate, implies no tools) and assign it to every philote toolset profile so bindings may gate on `grant_skills: ["net.http"]`. Scoped-eligibility (necessary-not-sufficient with `grant_agents` + host allowlist + approval); no blanket binding seeded. Reconciler unions it into deployed profiles on next boot. Verified: test-green (`net_http_egress_skill_is_seeded_and_held_by_every_philote_profile`). Seam: `skilldag-egress-capability`.
- [ ] Unify the shell egress allowlist into a hotel config node alongside `mcp_egress_policy` (retire the transitional `PHILOTIC_SHELL_EGRESS_ALLOW` env var); give operators a first-class place to register `net.http`-gated bindings. Seam: `shell-egress-fence`.
- [ ] macOS network enforcement gap: `Direct`-mode tool-runner has no kernel-level network sandbox, so the fence is the only shell-egress control on Macs. Decide whether a macOS sandbox profile (or forcing Sandboxed mode) is in scope.
- [ ] Widen the detector's honest scope as needed (base64/written-then-run/`exec 3<>/dev/tcp` are known regex-evadable; `ssh`/`scp`/`git`/package-managers deliberately out of the current slice).
- [ ] Deploy + watched-live-green the fence across the fleet (mac-jane, vps-jane; mbp-jane blocked on Tailscale re-auth).

## New Project: Hotel Perimeter Trust

- [ ] Review [HOTEL_PERIMETER_TRUST_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/HOTEL_PERIMETER_TRUST_PROPOSAL.md).
- [x] Define hotel membership records so “inside the perimeter” is explicit rather than implied by peer discovery.
- [ ] Define hotel identity/auth material beyond transitional dev PSK assumptions.
- [ ] Finish hotel identity/auth material beyond transitional mesh PSK:
  current slice ships `phil mesh invite` / `phil mesh accept` with graph-backed membership records and HMAC-signed acceptance, but not per-hotel PKI.
- [ ] Finish join / invite / revoke lifecycle for hotel membership:
  invite/accept now exists; revoke, rotation, and deny-list behavior are still open.
- [ ] Require authenticated control-plane traffic outside explicit dev mode.
- [ ] Define authorization scope for which trusted hotels may receive which routed capability classes.

## New Project: Blob and Execution Plane Perimeter Hardening

- [ ] Review [BLOB_EXECUTION_PERIMETER_HARDENING_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/BLOB_EXECUTION_PERIMETER_HARDENING_PROPOSAL.md).
- [ ] Slice 1 — merge PR #479 (blob bind/declaration consistency, DEF-104); correct its "no cross-hotel transfer to break" claim before/at merge.
- [ ] Slice 2 — restore authenticated cross-hotel blob transfer (`agent.deploy_bundle` migration path) by reusing `mesh_auth_key_for_node`; widen the blob bind only to the mesh interface, never `0.0.0.0`; add an aggregate storage quota.
- [ ] Slice 3 — harden the execution port's connection layer (cap claimed frame length before allocation, add a connection accept limit + read timeout, move `NonceTracker` open out of the per-connection hot path); add the missing Ansible firewall rule for the execution port.
- [ ] Slice 4 — fix firewall-rule parity on hosts without `ufw` installed (confirmed silently no-op on `vps-jane`); harden `PHILOTIC_ENABLE_RUST_AUTH` from a plain boolean global kill switch to a loudly-logged, non-default opt-out (or exclude it from release builds), matching the existing `PHILOTIC_MESH_DEV_MODE` open decision in MESH_PKI_HOTEL_IDENTITY_PROPOSAL.md.

## New Project: Inter-Hotel Routing And Placement

Seam IDs: `placement-policy-broadening`, `multi-host-watched-validation`

- [x] Decide that inter-hotel routing should extend the same route contract already used for intra-hotel execution rather than creating a second remote-only routing abstraction.
- [x] Decide that hotels must advertise capabilities plus live incarnations and remain authoritative for the incarnations they materialize.
- [x] Decide that incarnation identity is hotel-scoped and deterministic: `<hotel_name>:<guest_id>`.
- [x] Decide that unpinned remote routing should resolve by deterministic placement scoring rather than first-match or broadcast behavior.
- [x] Close the first placement inputs for remote selection:
  - latency
  - available capacity / CPU headroom
  - deterministic tiebreak by canonical incarnation id
- [x] Define the first capability advertisement payload and hotel-side registry shape for hotel-scoped incarnations.
- [x] Add heartbeat emission / refresh / TTL rules for the capability advertisement plane.
- [ ] Extend current session/tool/model/membrane route records so the shared routing schema carries remote-capable incarnation metadata consistently.
- [x] Extend placement-based remote selection into model capability routing for `text.generate` and `media.analyze` while keeping membrane reply delivery session-owned.
- [x] Build the first live capability registry view across hotels.
- [x] Implement the first placement-based remote selection for unpinned capability routes on tool fallback when no local runner is available.
- [ ] Extend placement-based remote selection beyond the first tool/model fallback paths to broader routed component classes without breaking session-owned membrane reply routing.
- [ ] Move mesh ACK emission to a strict post-commit boundary.
- [x] Replace routed execution over raw UDP with the first point-to-point execution channel for routed inter-hotel task traffic.
- [ ] Add execution-plane transport negotiation so routing can choose among multiple point-to-point transports instead of assuming one TCP path.

## New Project: Multi-Hotel Component Distribution

Seam IDs: `multi-hotel-route-consistency`, `cross-host-distributed-validation`, `remote-materialization-ceremony`, `capacity-relief-placement`

- [ ] Review [MULTI_HOTEL_COMPONENT_DISTRIBUTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MULTI_HOTEL_COMPONENT_DISTRIBUTION_PROPOSAL.md).
- [ ] Extend remote-capable route metadata consistently across remaining routed component classes beyond the first tool/model paths.
- [ ] Preserve session-owned membrane reply routing while proving broader distributed component placement.
- [ ] Concentrate Telegram-facing membranes on `jane-vps` as an explicit placement policy instead of an ad hoc deployment habit:
  - define “membrane home hotel” posture and failover expectations
  - keep laptop hotels mesh-visible and reachable without making them poller perimeters by default
  - prove reply/approval routing when ingress lives on `jane-vps` and cognition lives elsewhere
- [ ] Implement [MEMBRANE_TRANSPORT_HOME_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MEMBRANE_TRANSPORT_HOME_PROPOSAL.md) as the transport-agnostic version of that placement policy:
  - [x] add graph-owned `membrane_transport_home` records for agent/transport/resource bindings
  - [x] add governed `transport.set_home` control-plane mutation separate from `role.set_home`
  - [x] make Telegram lease acquire/renew enforce active-home plus lease authority before acting
  - [ ] make all membrane startup paths expose standby state before acting — Telegram seat done (Relocation Ceremony R2, `StandDownReason::Standby`, 2026-09-05); Discord / desktop / MCP membranes pending
  - reconcile deployment/materialization from graph truth so YAML cannot resurrect old membrane homes
- [ ] Define the first remote materialization ceremony:
  - mesh-visible intent
  - deterministic winning target selection
  - targeted materialization request to the winner
  - readiness publication before parked work is released
  - explicit distinction between routeable-ready and lease-authorized when the component family is singleton-scoped
- [ ] Land the next singular-mesh membership slice:
  - propagate revocation mesh-wide instead of pairwise folklore
  - move member-record sync from “first converged path” to audited canonical mesh authority
  - make cross-hotel philote / role transport consume the converged membership view directly
  - close the retroactive convergence gap so already-paired hotels learn the full current circle without requiring a fresh admission ceremony
- [x] Sync the canonical mesh catalog across hotels instead of seeding hotel-local tool/skill/profile folklore:
  - replicate `abstract_tool`, `abstract_skill`, and `toolset_profile` records on change and periodic full sync
  - use the built-in `admin` profile as the first proving profile
  - let newly admitted hotels receive the current canonical catalog as part of the singular-mesh convergence path
- [ ] Decide whether ad hoc `skill.register` writes are canonical mesh-catalog truth or hotel-local overlays, then implement that authority boundary instead of leaving dynamic skill propagation to vibes.
- [x] Expose the first hotel-owned placement judgment API:
  - add `hotel.best_place_to_run`
  - respect explicit role home pins first
  - fall back to ghost-mirror health, reachability, tool affinity, and locality ranking
- [ ] Define the first capacity-relief placement flow:
  - stressed hotel help signal
  - candidate offers
  - winning offer selection
  - drain/retire contract instead of immediate kill-by-panic
- [ ] Move inter-hotel ACK behavior toward strict post-commit truth before claiming multi-hop reliability.
- [ ] Build the first watched local multi-hotel vertical slice:
  - membrane on one hotel
  - agent on another
  - model on another
  - tool runner on another
- [ ] Build the first cross-host version of that distributed slice once perimeter trust is in place.

## New Project: Router-Native Observability

- [ ] Review [ROUTER_NATIVE_OBSERVABILITY_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/ROUTER_NATIVE_OBSERVABILITY_PROPOSAL.md).
- [ ] Define the first structured observability event envelope for routed runtime events.
- [ ] Define attachable listener registration and filter semantics.
- [ ] Keep a minimal bootstrap/fatal emergency sink outside the router so pre-router failures are still visible.
- [ ] Prove one console listener and one persistent event sink.
- [ ] Decide how observability events can later feed eval/reinforcement datasets without becoming a second logging ontology.

## New Project: Proposal Organization

- [ ] Review [PROPOSAL_ORGANIZATION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/PROPOSAL_ORGANIZATION_PROPOSAL.md).
- [ ] Decide the first folder/tag/backlink strategy for organizing growing proposal volume in `docs/architecture/`.
- [ ] Define which proposals should be grouped by domain versus lifecycle.
- [ ] Add lightweight backlink conventions so active proposals can point to adjacent work without turning into wiki sprawl.

## New Project: Model Controller

Seam IDs: `structured-model-envelope`, `hotel-gemini-oauth-flow`

- [ ] Review [MODEL_CONTROLLER_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MODEL_CONTROLLER_PROPOSAL.md).
- [x] Land the first `voice.synthesize` request envelope with `display_text`, `spoken_text`, `voice`, `model`, and `provider_options`.
- [x] Add an upstream producer example that emits the richer `voice.synthesize` envelope through the hotel.
- [x] Move the first task failure contract into the shared protocol layer (`philotic-client`) so `model-router` and `philote` can exchange structured errors without making `philote` the accidental owner of reality.
- [ ] Emit structured task failures consistently from all model-controller capability paths and log provider/code/component fields during watched runs.
- [ ] Define the canonical capability envelope for:
  - `text.generate`
  - `voice.synthesize`
  - `voice.dialogue`
  - `sound.generate`
  - `music.generate`
  - `response.generate`
- [x] Add `request_class` to the canonical model-controller envelope and define the first legal classes:
  - `cognitive`
  - `transform`
  - `synthesis`
  - `embedding`
- [x] Define which envelope fields are expected vs usually avoided for each request class so embeddings/transforms do not inherit cognitive baggage by accident.
- [x] Propose the first structured model request envelope split:
  - `response_contract`
  - `context`
  - `affordances`
  - `routing_hints`
  - `provider_options`
- [x] Implement the first compatibility-first structured model envelope seam in `model-router`.
- [x] Thread `request_class` through the current live model request paths:
  - `text.generate` agent reasoning -> `cognitive`
  - `media.analyze` / `voice.transcribe` -> `transform`
  - `voice.synthesize` -> `synthesis`
- [x] Add and run a startup-driven cognitive smoke that proves the structured cognitive prompt path reaches the fake Gemini provider envelope.
- [x] Propose the first structured model response envelope split:
  - `result`
  - `artifacts`
  - `trace`
  - `provider_output`
- [x] Define optimization-oriented response channels:
  - `display_text`
  - `spoken_text`
  - `working_memory_delta`
  - `follow_up_questions`
  - `intent_summary`
  - `state_updates`
  - `delivery_hints`
- [x] Define canonical context layers for model requests:
  - `instructions`
  - `identity`
  - `memory`
  - `dialogue_window`
  - `active_turn`
  - `attachments`
- [x] Decide that tools and skills should project separately from semantic context under `affordances`.
- [x] Implement the first compatibility-first structured model response seam in `model-router`.
- [x] Preserve a first-class minimal prompt-response path with the structured envelope fields remaining mostly optional.
- [x] Add initial `response_contract.channels` handling for text-generation requests.
- [x] Add first structured response fields for:
  - `display_text`
  - `spoken_text`
  - `working_memory_delta`
  - `follow_up_questions`
- [ ] Add `spoken_text` / expressive speech projection alongside user-visible text.
- [ ] Define ElevenLabs default-voice pinning plus upstream voice override behavior.
- [~] ~~Add Eleven v3 model selection and expressive-tag support~~ — superseded by Eleven v4 (2026-10-05, `codex/elevenlabs-v4`):
  - [x] Spike: `eleven_v4` **and** `eleven_v4_turbo` both work on the existing HTTP `/v1/text-to-speech/{voice}/stream` path (live through mac-jane `model.elevenlabs`; bogus model id → 400 control). v4 accepts `speed`/`style` without error (docs say ignored). No new transport needed.
  - [x] model-router honours `elevenlabs_default_model` / `elevenlabs_base_url` (+ `PHILOTIC_ELEVENLABS_*` env); batch STT default `scribe_v1` → `scribe_v2`.
  - [x] philotic-web REST operator chat accepts `message_kind: "voice"`; browser desktop (jaredlikes-desktop `codex/voice-chunk-playback`) consumes `operator_chat:reply|voice_chunk|error` and plays persona voice (toggle, ordered chunk queue, barge-in). Live: voice turn → `voice_chunk` with audio + `reply` via local philotic-web on mac-jane.
  - [x] mac-jane (2026-10-05): `model-controller-elevenlabs` from `c4a510de` installed alone (new inode, re-signed; backup `Cellar/aiua/0.1.0-alpha/single-backup-model-controller-elevenlabs-20261005`), controller-only respawn, hotel `elevenlabs_default_model="eleven_v4_turbo"`. Smoke-green: no-model synth → `eleven_v4_turbo`; explicit `--model eleven_multilingual_v2` still wins; bjork operator-chat voice turn → `voice_chunk` voiced by `eleven_v4_turbo`. Rollback: reinstall the backup or `phil config set --hotel mac-jane elevenlabs_default_model '"eleven_multilingual_v2"'` + kill the controller (never set it empty).
  - [ ] Same rollout on mbp-jane / vps-jane; watched-live listen in the browser (needs jaredlikes-desktop PR #20 + philotic-web from develop on the serving hotel).
- [x] Gemini capped for October 2026, so mac-jane moved to OpenRouter only and newest models (2026-10-05):
  - hotel config `openrouter_default_model=z-ai/glm-5.3` (was glm-5.2); `openrouter_fallback_models=["z-ai/glm-5.3-flash","qwen/qwen3.8-flash"]` (OpenRouter server-side `route: fallback`, read per task, so no restart).
  - Model-only `ConfigureRole` over IPC for all 8 mac-jane role incarnations: ladder `[model.openrouter, model.ollama]` (Gemini `model` tier removed). bjork orchestrator binding `deepseek/deepseek-v3.2` → `deepseek/deepseek-v4.1-flash`. Backup: `~/.philotic/bjork/role_and_identity.bak-20261005T1500.json`.
  - Coach `voice_response_policy.model` `eleven_v3` → `eleven_v4` (agent_identity bundle DB patch + Coach philote respawn; not live-verified, see DEF-217).
  - Smoke-green: a fresh bjork session's text came from `deepseek-v4.1-flash` and its voice from `eleven_v4_turbo`. An existing session refreshes with `/role theoretician` then `/role orchestrator` (verified); don't use `/model` there (DEF-218).
  - [~] vps-jane (2026-10-07): config only — `openrouter_default_model=z-ai/glm-5.3`, `openrouter_fallback_models`, `default_fallback_tiers`; Beacon orchestrator/Chronos, beacon-01 and default-01 ladders → `[model.openrouter, model.ollama]` (Beacon had been `[model, model.ollama]`, failing every turn on the Gemini cap). Hotel acknowledged every write; DB read-back was blocked by the harness, and there's no live Beacon turn yet. Still owed: deploy develop binaries (`just vps-deploy-ci`, which `default_fallback_tiers` needs) and the Beacon/Coach voice-model pins.
  - [ ] mbp-jane: offline since its 2026-10-05 reboot (FileVault, no auto-login → nothing starts, Tailscale included, until someone logs in). After login: deploy, move Jane/Astrid/Ariel/Aria off Gemini, live-check.
  - [x] Fixed in code, `codex/model-routing-defects` (deploy pending): DEF-214 (first turn dropped; the hotel moved session ownership on a mid-turn vps reply), DEF-217 (coach operator-chat rerouted to vps), DEF-218 (`/model` wrote a stale ladder back), DEF-216 (new hotel config `default_fallback_tiers`).
  - [ ] v4 audio tags in `spoken_text` (strip before Kokoro + captions). Optional: Text-to-Dialogue websocket client for lower first-audio than per-sentence HTTP.

### Workstream: Model Graph Decision Layer

Seam IDs: `model-graph-decision-layer`, `context-1-lookup`, `capability-aware-tool-approval`

- [ ] Review [MODEL_GRAPH_AND_CONTEXT_1_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MODEL_GRAPH_AND_CONTEXT_1_PROPOSAL.md).
- [ ] Map the current provider-selection and approval paths that this layer will sit on top of:
  - `crates/model-router/src/controller.rs` `ProviderRegistry::resolve`
  - `crates/model-router/src/controller.rs` `ControllerTask`
  - `crates/philote/src/session.rs` `approval_policy_allows`
  - `crates/philote/src/runtime.rs` `handle_approval_request`
- [ ] Define the first graph record shape for models, benchmark observations, and task-fit edges.
- [ ] Define the first `context-1` lookup request/response contract:
  - task type
  - request class
  - tool/class risk
  - context budget
  - latency budget
  - provider hint
  - ranked candidates
  - reason codes
- [ ] Thread lookup results into model selection before provider fallback.
- [ ] Use model capability as an advisory input for tool-call approval while keeping `philote` policy enforcement as the final authority.
- [ ] Seed the first model facts from `llm-stats.com` plus local runtime observations.

### Workstream: Provider-Native Response-Mode Routing

This workstream includes a quick look at the OpenAI websocket/realtime API because it informs the same routing seam, not a separate auth story.

- [x] Add the first OpenAI realtime websocket transport slice behind `response_mode=realtime_websocket`.
- [x] Add an explicit shared response-route bucket for `text_only`, `image_multimodal`, `audio_multimodal`, and `realtime_websocket`.
- [x] Add an explicit canonical `response_route` field to the model-call envelope and populate it from the runtime before routing.
- [x] Add an agent-configurable `response_route_policy.default_route` surface so the runtime default can be set from `agent.configure` and the desktop onboarding/config projection.
- [x] Expose `response_route_policy.default_route` in the desktop agent editor so it can be changed after onboarding, not just during config generation.
- [ ] Define the provider-native response-mode routing seam so reflex routing can choose between `text_only`, `image_multimodal`, `audio_multimodal`, and `realtime_websocket` without leaking provider shape into the agent loop.
- [ ] Define how native-audio multimodal models emit text plus audio without being forced through TTS.
- [ ] Decide whether Ollama needs a native adapter boundary or stays in the OpenAI-compatible adapter family.

- [ ] Define Gemini auth modes:
  - hotel-managed OAuth
  - API key fallback
  - possible ADC path
- [x] Add the first Gemini guest auth abstraction that prefers OAuth bearer config over API key fallback.
- [x] Add `ansible --test` startup harness support for:
  - `text-roundtrip`
  - `gemini-oauth-roundtrip`
  - `telegram-roundtrip`
  - `voice-sample`
- [x] Add a startup-driven model-controller smoke script for the text round-trip path.
- [x] Add a startup-driven Gemini OAuth smoke through the materialized model-controller guest.
- [x] Add a hotel-startup Telegram controller smoke via `ansible --test telegram-roundtrip` using a local fake Telegram API.
- [x] Extend the startup Telegram smoke so it simulates text, photo, and voice-note ingress and exercises fake-Gemini multimodal requests on top of blob-backed media transport.
- [x] Make the startup Telegram smoke honestly green end-to-end by fixing `PhiloticClient` frame reads to survive `tokio::select!` cancellation during the final voice reply handoff to `membrane`.
- [x] Prove watched-live Telegram text/photo/voice/document delivery through membrane -> agent-core -> Gemini and normalize markdown-ish document MIME for Gemini media analysis.
- [x] Make materialized Telegram/agent guests configurable enough for separate hotel/persona stacks (for example Jane vs Aria) instead of hardcoding one Jane-shaped membrane.
- [x] Remove Jane/Aria-specific built-in hotel/agent profile selection from `aiua` startup so agent identity, persona naming, and guest targeting resolve from hotel config or generic hotel-derived fallback rather than persona-specific Rust tables.
- [x] Make hotel-local node identity explicit across startup/runtime smokes and materialized guests so Jane and Aria can both pass local `/ping` and startup text round-trips without hidden `local-aiua-01` assumptions or legacy `model` role registration.
- [x] Make inter-hotel mesh dispatch node-aware by carrying `target_node_id`, discovering peer hotels from the Context Graph, and returning real mesh ACK packets for local multi-hotel development.
- [x] Prove a first local two-hotel remote model smoke over the new TCP execution plane after remote model placement resolves through the live registry.
- [ ] Seed `hotels.default.agents.aria.telegram.bot_token` (and tokens for beacon, hermes, astrid) in local `mesh-config.json` and run the first multi-agent Telegram smoke with all five agents in the default hotel.
- [ ] Tighten inter-hotel mesh reality gaps: preserve target guest specificity across hotels, move ACK emission to a true post-commit boundary, and replace loopback-only peer addressing with explicit host authority.
- [x] Support `hotels.<hotel>.agents.<agent>.import_workspace` so startup can seed the selected agent identity bundle from a declared workspace path.
- [x] Make agent-level media routing policy configurable so text/media/voice decisions are owned by the agent/session profile instead of one hardcoded runtime branch.
- [x] Investigate splitting voice-note transcription/understanding toward ElevenLabs or another speech-specialized provider while keeping richer text reasoning in the agent/model loop.
- [x] Add `VoiceResponsePolicy` to `AgentProfile` so the agent has its own voice identity and TTS is policy-driven, not tool-driven.
- [ ] Make the default local Jane/Aria voice UX honest: `mode=auto` should mirror voice-input turns with voice-only replies, while `/tts on` should escalate to voice+text delivery.
- [x] Route `voice.transcribe` results back into the normal agent reasoning loop before `voice.synthesize`, so voice turns stop parroting the transcript and instead speak the post-reasoning answer.
- [x] Carry an explicit staged `TurnRoutingPlan` on active voice turns so ingress transcription, cognitive generation, and voice egress are visible as one session-owned execution contract instead of an ad hoc branch.
- [x] Make staged routing operational in model request assembly: trim ingress context envelopes and forward stage-derived routing hints into model-controller requests.
- [x] Make stage policy influence affordances and output contracts: suppress tools on non-cognitive stages and request slimmer response channels for low-intent cognitive turns.
- [x] Extend stage-aware affordance policy into prompt/context projection: hide skill guidance and detailed approval posture on non-cognitive and low-intent turns.
- [x] Make approval interrupts stage-aware: redirect low-intent free-form approval asks back to direct response and reject non-cognitive approval interrupts while preserving real scripted/tool gates.
- [x] Define a governed `routing.policy.propose` tool and companion `routing.refinement` skill so the agent can reflexively suggest cognition/routing policy updates under operator approval and memory write-back.
- [x] Add first-class agent-graph routing preferences plus active `agent.graph.read`/`agent.graph.write` tool definitions so routing posture can be stored in agent-local graph state instead of only prompt text.
- [x] Feed stored agent-graph routing preferences into live `TurnRoutingPlan` compilation by projecting them through hotel session bindings and applying advisory provider/model hints per stage.
- [x] Project an explicit `effective_rights` key ring through hotel session bindings and enforce it in tool/component assembly so lower execution layers stop widening visibility just because a runner or route exists.
- [x] Add the first shared abstract-right catalog substrate and carry `effective_rights` into model-controller requests so lower execution layers can validate tool visibility against the hotel's key ring.
- [x] Carry opportunistic `agent_graph_snapshot` continuity on transported agent-directed task payloads and hydrate it before local delivery so an agent that lands on another aiua can bring its graph with it even before background mesh sync catches up.
- [x] Prefer explicit routed `agent_id` hints for transported graph continuity when the source hotel cannot infer ownership from a local session or guest incarnation, starting with remote operator-chat and peer-delegation paths.
- [x] Carry `authority_hotel` alongside transported `agent_id` hints and only attach authoritative `agent_graph_snapshot` continuity when the sending hotel is the agent's actual home authority, so transport placement does not masquerade as durable identity ownership.
- [x] Persist agent runtime provenance into session state and canonical session snapshots on the receiving hotel so `authority_hotel` and current delivery placement stay visible after transport instead of disappearing once the task is delivered.
- [x] Add typed placement markers (`marker_kind`, `marker_source`) to runtime provenance so transport continuity, handoff, receptor ingress, and later routing enzymes can be distinguished instead of all staining the same way.
- [x] Use persisted local delivery provenance to influence local agent routing and materialization when a session has no usable active incarnation, so foreign-owned sessions can keep executing on the intended local guest instead of immediately collapsing back to generic orchestrator fallback.
- [x] Treat persisted local delivery provenance as a freshness-based placement hint with TTL-based apoptosis, so stale local placement dies cleanly instead of haunting routing/materialization forever.
- [x] Supersede older local placement provenance immediately when fresher active-incarnation truth appears, so the runtime has a `p53`-style conflict kill switch instead of waiting for TTL alone.
- [x] Differentiate placement-marker apoptosis by marker class so short-lived `receptor_ingress` continuity dies faster than transport or handoff markers instead of every marker pretending to have the same half-life.
- [x] Differentiate placement-marker supersession posture by marker class so newer local active-incarnation truth kills weak `receptor_ingress` markers immediately but explicit `transport_continuity` and `role_handoff` markers can preserve their placement target under conflict.
- [x] Add placement-marker strength (`marker_strength`) so weak receptor clues can still steer live delivery but cannot trigger parking/materialization on their own, while stronger continuity markers retain that authority.
- [x] Derive `placement_risk_level` from placement provenance and project it into session posture so elevated-risk sessions suppress remote execution routes without mutating the hotel's underlying rights key ring.
- [x] Split posture-derived right policy by class so guarded sessions can still use remote model/component execution while denying remote tool execution and shrinking credential scope instead of collapsing all remote reach into one boolean.
- [x] Adopt `effective_reflexes` naming for fast posture-derived runtime behavior (`remote_tool_reflex`, `remote_component_reflex`, `credential_scope_reflex`) while keeping `effective_right_policy` as a transitional compatibility bridge.
- [x] Add the first governable reflex record shape with session-level `reflex_overrides` and `reflex_evaluations`, and project overrides back onto `effective_reflexes` instead of keeping reflex behavior purely inferred.
- [x] Give reflex governance a first-class policy stack via ordered `effective_reflex_policy` layers and explicit `reflex_policy_records` carrying scope/source/precedence metadata, instead of relying on ad hoc merge order between inferred posture and override blobs.
- [x] Distinguish reflex policy origins so hotel-projected `reflex_policy_defaults` from bindings become `hotel_default` layers beneath explicit session `reflex_policy_records`, instead of treating all reflex policy records as the same kind of override.
- [x] Add mesh-synced agent-graph `reflex_preferences` and project them into session bindings as `agent_learned` reflex-policy layers, so durable adaptive posture lives with the agent rather than being smuggled into hotel/session override state.
- [x] Let approved `routing.policy.propose` calls optionally write a learned reflex payload back into agent-graph `reflex_preferences` and record a `reflex_evaluations` audit trace, so accepted refinement becomes durable posture instead of only durable prose.
- [x] Replace the transitional durable-rule bridge behind `routing.policy.propose` with routing-specific policy records, evaluation history, and operator disposition state.
- [x] Add a real operator lifecycle for routing-policy records: list them, revise disposition later, and append durable disposition evaluations instead of freezing governance at birth approval.
- [x] Make rejected routing-policy disposition actually inhibit linked `agent_learned` reflex projection during session binding assembly, and surface suppression markers for observability.
- [x] Add a hotel-side reward system for linked `agent_learned` reflexes: approved routing-policy disposition now reinforces projection with a precedence boost and explicit reward markers.
- [x] Feed hotel-projected reward and immune markers into live cognition-stage turn-routing-plan ranking in `philote`, so reinforced or suppressed agent-learned reflex posture can bias explicit provider/model preference selection without becoming a second router.
- [x] Fold shared model-catalog metadata into live turn-routing-plan ranking via hotel-projected `abstract_model` markers, so shared graph truth can bias stage-aware provider/model selection without becoming mutable preference storage.
- [x] Project shared `abstract_tool` / `abstract_skill` markers through hotel bindings and use shared tool ligands at the runner boundary to shape tool schema, approval sensitivity, and `local_only` routing suppression without widening rights.
- [x] Add a first explicit turn-routed capability taxonomy in `philote`, distinguishing stage-local species from collapsible native-live species like `response.generate` and `voice.dialogue`.
- [x] Extend `model-router` controller parsing and validation so native-live species like `response.generate` and `voice.dialogue` are first-class task kinds even before providers are wired.
- [x] Let native-live species actually influence real `TurnRoutingPlan` compilation under policy, so eligible voice turns can collapse ingress into `voice.dialogue`/`response.generate` when shared model markers and routing preferences express that ligand, and carry the chosen cognition species through outbound request assembly plus cognitive re-entry.
- [x] Wire the first provider implementation for native-live species honestly, starting with explicit `response.generate` / `voice.dialogue` behavior instead of a magical realtime bypass.
- [x] Add a session-shaped native-live provider seam under `model-router` for Gemini 3.1 Flash Live style execution, covering Live API connection lifecycle, streamed PCM audio I/O, sequential tool-response turns, and resumable session markers instead of pretending `ModelProvider::invoke` is already the right shape.
- [x] Wire the actual Gemini Live session transport on that seam for the first honest slice: websocket setup, native text `response.generate`, PCM-gated `voice.dialogue`, partial text/transcription mapping, live tool-call parsing, and session-resumption markers.
- [x] Extend the Gemini Live seam with upstream PCM conversion for transported voice blobs, using a transitional ffmpeg-backed enzyme so current OGG voice ligands can cross the Live receptor.
- [x] Let `philote` consume cognitive-stage audio artifacts from native-live model results on voice turns, so returned audio can be delivered directly instead of reflexively invoking a second synth pass.
- [x] Extend the Gemini Live seam further with provider-kept in-session tool-response continuation, so live `functionCall.id` survives the tool round-trip and the next `toolResponse` returns over the same websocket receptor instead of restarting the turn.
- [x] Add a startup-driven `smoke-gemini-live` path that proves the binary-level `response.generate -> tool_call -> toolResponse -> final reply` continuity against a fake local Gemini Live websocket receptor.
- [x] Make stage-derived provider hints update stage controller dispatch too, so an ingress `voice.transcribe` preference for ElevenLabs actually targets `model.elevenlabs` instead of asking the generic `model` controller to impersonate the wrong provider.
- [x] Point Gemini `voice.transcribe` fallback traffic at `gemini-3-flash-preview` instead of the generic latest alias, so the Bjork voice ingress experiment can test the preview transcription receptor directly.
- [x] Add `aiua import-config --file ... --hotel ...` as the first stable config-delta graft for long-running hotels, so operators can update graph config and agent identity bundles without reseeding guests or treating `just uat` startup like configuration management.
- [x] Suppress approval-gated tools from generic cognitive tool projection unless they are explicitly named, so ordinary voice/text turns do not surface workflow scalpels like `handoff.to_role` by default.
- [x] Give role incarnation workers a real readiness loop: `ConfigureRole` now eagerly materializes new role workers as separate `philote` processes, `SubscribeInbox` marks the role route `Routable`, and `HandoffToRole` returns `HandoffPending` until the role inbox is genuinely live instead of mistaking configured records for active workers.
- [x] Reclassify same-self `handoff.to_role` / `handoff.back` out of the generic high-risk bucket and let role-shift intent project them as lower-friction workflow reflexes when authority and rights do not widen.
- [x] Remember successful same-self role handoffs as agent-owned reflex posture so matching work can naturally surface `handoff.to_role` again without turning the hotel into the memory organ.
- [x] Add governed habit formation for remembered same-self role handoffs: successful handoffs now accumulate evidence in the hotel-side receptor, candidate habits stay advisory, and only reinforced or explicitly rewarded role reflexes auto-project for matching work.
- [x] Make same-self handoff explicitly workflow-skill- and manifest-informed: seed `handoff.to_role` with target-role field sourcing, preserve target role manifest/toolset lens data in remembered role reflexes, and carry that target-role lens into same-identity handoff bundles instead of treating roles as bare names.
- [x] Replace the remaining trigger-class heuristics for remembered role handoff with role-manifest, skill-marker, and toolset-marker receptors so role shifts are learned from declared scope and abilities rather than only implementation/research substring biochemistry, while keeping legacy `trigger_class` only as a backward-compatible fallback for older reflex records.
- [x] Make the role authoring/workflow catalog stop depending on hand-maintained duplicate seed prose: `role.authoring` and `role.create_or_update` now seed from repo-local markdown frontmatter embedded into `aiua`, so installed hotels stay self-contained while the repo files remain the actual catalog source.
- [x] Lift `role.create_or_update` into the actual prompt-facing workflow surface: orchestrator/toolset/skill expansion now grants the workflow tool directly, `philote` projects it instead of the low-level `role.configure` alias when both are available, and execution still resolves through the existing `ConfigureRole` hotel path as a transitional enzyme.
- [x] Add the first distinct hotel-side workflow execution plane for the role seam: `philote` now invokes `ExecuteWorkflow { workflow_name: "role.create_or_update" }`, while the hotel resolves that workflow through the current role mutation machinery instead of pretending prompt-surface workflowing is the same thing as a runtime workflow plane.
- [x] Tighten the same-self role seam so specificity counts as approval for explicit non-admin role authoring, and role workers now carry their real guest incarnation through handoff activation plus canonical snapshot merge instead of materializing one role and locally narrating another.
- [ ] Decide whether native-live session continuity should stay as a provider-local pool inside `model-router` or graduate into a broader governed substrate without turning session continuity into a stealth second router.
- [x] Land the first narrow shared `media-prep` substrate for audio ligand preparation and move Gemini Live PCM adaptation onto it, so repeated provider/media pressure has a real shared enzyme without pretending we needed a giant generic interceptor framework first.
- [x] Extend the new `media-prep` seam into the first shared artifact-interception path by standardizing the `audio_artifact` envelope across `model-router`, `philote`, and `membrane`, including legacy payload tolerance for older `data_b64` residue.
- [ ] Extend `media-prep` further into additional artifact classes or provider/media adaptation paths only where repeated pressure proves the extra anatomy is real.
- [ ] Define the shared catalog layer for models, tools, skills, and rights as reference knowledge outside hotel-owned mutable state.
- [ ] Extend the hotel's projected key ring beyond `effective_rights` for tools/skills/component capabilities into scoped execution credentials and richer right classes.
- [ ] Audit `model-router` and runner dispatch beyond current tool/component assembly so lower execution layers consume projected rights but never inject or widen them.
- [x] Add a rebuild-first local watched-UAT workflow so stale materialized binaries and stale sockets do not masquerade as runtime regressions.
- [ ] Define hotel CLI OAuth UX:
  - browser launch
  - temporary localhost callback listener
  - token exchange
  - token storage/refresh
  - guest handoff
- [x] Add a transitional `ansible auth google start --provider gemini` flow with browser launch, localhost callback, token exchange, and access-token persistence.
- [x] Add a hotel-side Gemini OAuth validation command that performs a real model call with the stored auth path.
- [x] Refresh model-controller provider config per task so updated Gemini auth takes effect without a guest restart.
- [ ] Run a Keychain-backed Gemini OAuth smoke with `PHILOTIC_VAULT_MASTER_KEY` unset.
- [x] Run a full guest-path Gemini OAuth smoke through the materialized model-controller, not just hotel-side validation.
- [ ] Wire refresh-token persistence and refresh lifecycle behind the hotel vault.
- [x] Deliver an honest ElevenLabs end-to-end voice path beyond inline-audio/testing mode, including watched-live confirmation that `voice.synthesize` produces canonical audio artifacts instead of a model-router policy refusal.
- [x] Add `OpenAIProvider` to `model-router` on the existing provider seam:
  - `text.generate`
  - structured outputs
  - tool calling
  - image-aware text input where supported
  - `text.embed`
- [x] Extend provider config/auth loading for OpenAI:
  - API key path
  - OAuth/bearer compatibility path
  - endpoint-scoped key refs owned by the hotel vault
- [x] Define hotel CLI key-management UX for OpenAI:
  - endpoint-scoped API-key onboarding
  - vault secret-ref storage
  - validation command
  - project ID / endpoint metadata handoff
  - guest handoff
- [x] Add the first OpenAI startup smoke through the materialized model-controller guest.
- [x] Define provider capability overrides for specialized OpenAI model features:
  - reasoning effort / depth
  - verbosity
  - background mode
  - built-in tools gated behind explicit provider options
  - realtime/audio kept as a follow-on slice, not part of the first parity path
- [x] Add a first-class OpenRouter model-controller path:
  - separate `openrouter` provider id for routing traces and health
  - `model-controller-openrouter` guest on role `model.openrouter`
  - OpenRouter-specific config keys for API key, base URL, default model, fallback model list, and route
  - pass-through request fields for OpenRouter fallback routing (`models`, `route`, `provider`)
- [x] Add operator key/config management for provider credentials:
  - `phil keys configure <provider>` stores API keys through hotel vault IPC and writes provider config refs
  - `phil keys status [provider]` reports configured/missing state without exposing secret values
  - desktop backend exposes `GET/POST /api/provider-configs/:provider` plus provider status inventory
  - OpenRouter appears as a first-class component template with vault-only key guidance
- [x] Close provider API-key at-rest plaintext gap:
  - shared `ProviderKeySpec` owns provider vault names, ref keys, env overrides, config keys, and allowed roles
  - model controllers resolve API keys from env or `*_api_key_ref` only; plaintext `*_api_key` config is migration input
  - aiua load/startup migrates legacy plaintext provider keys into vault refs and removes the plaintext config entry
  - desktop mutable provider-config keys derive from the shared provider spec instead of a second hand-written table
- [x] Define the provider-family strategy for OpenAI-compatible endpoints:
  - OpenAI remains the canonical first-class provider path
  - OpenRouter and similar hosted endpoints should usually ride the same adapter family with different endpoint/auth settings
  - Ollama should be treated as an adapter or compatibility mode unless its lifecycle or protocol truly requires a separate controller boundary
  - add explicit `provider`, `base_url`, and auth-shape config for the shared adapter path

## New Project: Key Vault

Seam IDs: `vault-secret-refs`, `remote-vault-delegation`

- [ ] Review [KEY_VAULT_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/KEY_VAULT_PROPOSAL.md).
- [x] Define the first vault record schema and context-graph secret references.
- [x] Begin removing new OAuth access-token storage from plain `node_config` by storing secret refs instead.
- [x] Define and implement the first hotel-local secret fetch API for guests.
- [x] Add first operator UX for API-key secrets:
  - CLI provider setup writes raw keys only via `AddVaultEntry`, then persists secret refs in config
  - desktop provider config endpoints reuse the same vault/config boundary
  - secret inventory includes provider API-key refs without returning values
- [x] Add one-time legacy provider-key migration:
  - plaintext `gemini/openai/openrouter/elevenlabs_api_key` config values are stored through `store_secret`
  - migrated secrets are registered in `vault_registry`, ref config is written, and plaintext config is deleted
  - when a ref already exists, stale plaintext is deleted and the existing ref remains authoritative
- [x] Define and implement the first envelope-encryption and root-key strategy:
  - OS keychain / TPM / Secure Enclave preferred
  - cloud KMS/HSM for hosted hotels
  - operator master key only as fallback
- [ ] Replace the current local root-key bootstrap with stronger platform-native backing beyond basic macOS Keychain item storage.
- [ ] Define secret lifecycle:
  - create
  - stage
  - rotate
  - revoke
  - rollback
- [ ] Define explicit secret classes and exposure policy:
  - `provider-runtime`
  - `provider-root`
  - `admin`
  - `transport`
- [ ] Define mesh-visible vault metadata:
  - ownership
  - state/version
  - rotation/health status
  - no raw secret material
- [ ] Define the first mesh-visible vault metadata record shape:
  - `secret_ref`
  - `owning_hotel`
  - `secret_class`
  - `state`
  - `version`
  - rotation/health fields
- [ ] Enforce the rule that admin key material never flows to model-facing components or prompt-visible tool output.
- [ ] Define admin-key workflows as hotel-owned control-plane operations rather than raw key release wherever possible.
- [ ] Move Gemini OAuth refresh tokens behind vault references.
- [x] Move Gemini OAuth access tokens behind vault references for model-controller consumption.
- [ ] Define Telegram-safe secret onboarding:
  - control-plane command in chat
  - Mini App or secure browser handoff
  - no plaintext secret entry in normal chat messages
- [ ] Define Telegram-safe rotation UX and operator approvals.
- [ ] Define the membrane/admin split for secret workflows explicitly:
  - `membrane` as operator entry point
  - hotel control plane as mutation authority
  - vault as secret authority
- [ ] Define remote vault admin delegation:
  - local admin surface may broker
  - owning hotel validates and executes
  - structured outcome returns across the mesh
  - no default raw secret export
- [ ] Define the first remote vault admin delegation envelope:
  - `request_id`
  - `source_hotel`
  - `target_hotel`
  - `principal_id`
  - `session_id`
  - `grant_id`
  - `action_class`
  - structured payload

## New Project: Mesh Visibility And State Placement

Seam IDs: `mesh-visible-state-contract`

- [ ] Review [MESH_VISIBILITY_AND_STATE_PLACEMENT_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MESH_VISIBILITY_AND_STATE_PLACEMENT_PROPOSAL.md).
- [ ] Define the first shared state-classification rubric:
  - hotel-local only
  - hotel-owned canonical with remote query/delegation
  - mesh-visible metadata
  - single-writer leased state with mesh-visible owner
  - replicated/federated state
- [ ] Define the first common mesh-visible record envelope:
  - `record_type`
  - `record_id`
  - `owning_hotel`
  - `canonical_writer`
  - `state`
  - `version`
  - `updated_at`
  - optional health/lease/delegation fields
- [ ] Inventory the first current candidate record families:
  - Telegram poll lease authority
  - vault metadata
  - agent-home authority
  - routed capability availability
- [ ] Define the first decision checklist for when local SQLite/file-db truth is too cumbersome and needs a mesh-visible projection or a stronger state-plane boundary.
- [ ] Decide the first publication/query mechanism for mesh-visible records without treating raw SQLite rows as a network contract.
- [ ] Reclassify existing active seams against the shared rubric:
  - [TELEGRAM_POLL_LEASE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/TELEGRAM_POLL_LEASE_PROPOSAL.md)
  - [KEY_VAULT_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/KEY_VAULT_PROPOSAL.md)
  - [MULTI_HOTEL_COMPONENT_DISTRIBUTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MULTI_HOTEL_COMPONENT_DISTRIBUTION_PROPOSAL.md)

## New Project: Runtime Authority Leases

Seam IDs: `runtime-authority-leases`

- [ ] Review [RUNTIME_AUTHORITY_LEASES_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/RUNTIME_AUTHORITY_LEASES_PROPOSAL.md).
- [ ] Define the shared lease contract fields:
  - `lease_type`
  - `lease_scope`
  - `authority_hotel`
  - `owner_guest_id`
  - optional `owner_hotel`
  - `lease_epoch`
  - `lease_expires_at`
  - `last_heartbeat_at`
  - `status`
- [x] Compare [SESSION_LOOP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/SESSION_LOOP_PROPOSAL.md) session leases and [TELEGRAM_POLL_LEASE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/TELEGRAM_POLL_LEASE_PROPOSAL.md) poll leases against the shared archetype and note field/behavior convergence.
- [x] Define the first clear boundary contract between:
  - lease authority
  - materialization
  - supervision
  - routing
  - vault/secret access
- [x] Distinguish authority leases from retention leases so downscaling policy does not force exclusive authority semantics onto replicated capacity.
- [ ] Apply that boundary contract to the next concrete runtime seam so route demand, standby materialization, and lease grant order are proven in one non-Telegram path.
- [ ] Classify the first component families by authority profile and lease family:
  - agents / session actors
  - Telegram pollers
  - model workers
  - tool runners
- [x] Implement the first shared lease abstraction:
  - shared `LeaseEnvelope`
  - provider contract
  - observer hook vocabulary
  - event hooks for owner-change, expiry, revoke, and stale-owner cleanup
- [x] Adapt Telegram poll lease to the shared abstraction.
- [x] Restore startup dual-poller smoke to green under the shared lease abstraction.
- [x] Harden the startup dual-poller handoff so clearing dead guest PIDs cannot accidentally reactivate a retired poller.
- [ ] Decide which next non-Telegram runtime seam should adopt the lease archetype first.

## New Project: Desktop Membrane

Seam IDs: `desktop-membrane-boundary`, `desktop-membrane-lease`, `desktop-membrane-view-models`

- [x] Analyze the current `philotic-web serve` and embedded `jaredlikes-desktop` coupling.
- [x] Write [DESKTOP_MEMBRANE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/DESKTOP_MEMBRANE_PROPOSAL.md).
- [x] Define the first `desktop_membrane` authority lease scope and owner identity.
- [x] Acquire the desktop membrane lease before `philotic-web serve` exposes privileged routes.
- [x] Renew the lease while an authenticated local operator session is active.
- [x] Release the lease on clean shutdown and fail closed on lost lease or hotel disconnect.
- [x] Remove unauthenticated token injection from the embedded desktop bootstrap.
- [x] Replace websocket query-string token auth with a bounded same-session attach mechanism.
- [x] Stop persisting injected desktop session credentials by default.
- [ ] Replace direct SQLite/config reads in `serve` with the first hotel-owned read models for:
  - [x] service lifecycle commands (`install`, `start`, `stop`, `restart`, `status`)
  - [x] guests
  - [x] redacted agents
- [x] Decide that apartment inspection does not belong in the default desktop membrane surface; if it returns later, it should come back only as a shaped hotel-owned diagnostic view.
- [ ] Define the first mesh-aware desktop routing contract for:
  - [x] local-hotel reads
  - [x] remote single-target inventory routing with source/freshness attribution
  - mesh-aggregate reads
- [ ] Define the first target selection and attribution model so desktop views can show:
  - [x] source hotel
  - [x] freshness
  - pending remote action state
- [ ] Define the first remote-target read models for:
  - [x] target inventory / mesh targets
  - [x] target hotel status (local-canonical, remote-canonical when query succeeds, heartbeat-observed fallback when it does not)
  - [x] target guest inventory
  - [x] bounded target agent inventory
- [ ] Extract the plug-and-play membrane boundary before adding more operator surface:
  - [x] write [OPERATOR_MEMBRANE_PLUGIN_BOUNDARY_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/OPERATOR_MEMBRANE_PLUGIN_BOUNDARY_PROPOSAL.md)
  - [x] define reusable operator surface planes separate from desktop-specific route names
  - [x] define the first target-oriented operator surface family:
    - `operator.targets.list`
    - `operator.targets.status`
    - `operator.targets.guests`
    - `operator.targets.agents`
  - [x] define caller-aware redaction/posture/grant semantics so agents and automation can query the same surfaces when allowed
  - [x] define the first router-mediated handoff envelope for non-local operator surface execution
  - [x] land the first generic operator target IPC contract for:
    - `operator.targets.list`
    - `operator.targets.status`
    - `operator.targets.guests`
  - [x] identify which current `desktop_membrane.*` IPC/query contracts are acceptable transitional adapters versus core-boundary drift
    - acceptable transitional adapters:
      - desktop HTTP route shapes in `philotic-web` for targets, target status, and target guests
    - unacceptable core-boundary drift:
      - new desktop-specific shared IPC variants where generic operator surface names can be used
      - new desktop-specific daemon worker/action families for operator surface execution
      - resuming remote agent inventory or operator chat on fresh `desktop_membrane.*` contracts
  - [ ] move desktop-specific operator feature assembly out of `aiua` bootstrap and shared IPC enums
    - first extraction foothold landed:
      - routed target status/guest queries now use shared `OperatorSurfaceQueryHandoff`
      - daemon worker role is now generic `management.operator_surface_query`
      - remote target status/guest execution no longer depends on desktop-named action aliases
      - shared target payload structs are now operator-owned, with `DesktopMembraneTarget*` names retained only as compatibility aliases
      - `operator.targets.agents` now exists as a bounded redacted target-agent inventory surface with local canonical reads and routed remote queries
    - still remaining:
      - move more operator feature assembly out of `aiua` bootstrap
      - reduce desktop-specific shared IPC view naming beyond the remaining compatibility aliases
  - [x] resume remote agent inventory only after the extracted operator seam exists
  - [ ] resume operator chat only after the extracted operator seam exists:
    - [x] define routed operator chat as a membrane ingress into the same canonical agent conversation path used by Telegram
    - [x] require local and remote chat turns to hand off through the router rather than desktop-specific transport choreography
    - [x] keep operator control-plane queries (`operator.targets.*`) separate from agent conversation surfaces
    - [x] preserve the same chat surface even if backing authority moves from hotel-local state to a graph-runner-backed authority
    - [x] land the first thin desktop adapter route:
      - `POST /api/mesh/targets/:target_node_id/agents/:agent_id/chat`
      - routes through `SendOperatorChatTurn`
      - reuses the canonical agent conversation path via routed `EmitTask`
    - [x] add first turn-event observation for operator chat replies
      - `SendOperatorChatTurn` now keeps listening for `turn_event` messages before the final reply
      - observed events are returned in the `OperatorChatTurnReply` envelope
    - [x] add live push reply streaming for operator chat while the turn is still in flight
      - desktop chat route now returns `202 Accepted`
      - `philotic-web` streams `operator_chat:turn_event`, `operator_chat:reply`, and `operator_chat:error` over `/ws` while the routed turn is active
      - `operator_chat:partial_reply` is now preserved as a non-terminal websocket frame too
    - [x] prove remote-hotel routed operator chat end-to-end
      - targeted `aiua` test now runs a local hotel, a remote hotel, and bidirectional bridge relays so a routed operator chat turn leaves local authority, reaches a remote agent, and returns through the local reply inbox
    - [x] let the lower conversation/model path emit optional partial reply chunks without treating them as final completion
      - `model-router` can now carry optional `partial_replies` in `model_result.result`
      - `philote` emits those as `partial_reply` frames before the final `send_reply`
      - default providers still emit no partial chunks unless they explicitly supply them
- [x] Make the target guest inventory seam explicit:
  - local target guest inventory uses canonical local hotel reads
  - remote target guest inventory now attempts a direct target-hotel management query over the mesh
  - when that query cannot complete, the membrane returns an explicit `remote-query-failed` state instead of inventing guest truth from registry observation
- [ ] Keep remote target truth hotel-owned:
  - no direct local cache treated as canonical
  - no browser-direct remote `aiua` protocol
  - no local mutation simulation standing in for target execution
- [ ] Define the first desktop-aware operator session posture flow for mesh-wide admin work.
- [~] Define the first hotel-owned user identity and operator auth slice.
  - [x] canonical `UserRecord`, `RootUserKeyRefRecord`, and `OperatorSessionRecord` tables created in the hotel context DB
  - [x] no-view-before-auth rule for the always-on desktop: keep operator work surfaces locked until a hotel-issued operator session exists
  - [x] first login/bootstrap path: hotel-issued startup bootstrap token exchanged for a bounded operator session cookie
  - [x] move the bootstrap UX into `System Settings > Aiua Membrane` while the embedded desktop shell stays live before auth
  - [x] shell-level operator-session gate: before auth, non-settings workspace app launch/focus is blocked and redirected through the desktop event bus into `System Settings > Aiua Membrane`
  - [x] seed and project hotel-local `root_user_key_refs` from the current vault key source (keychain/env) with non-secret fingerprint metadata
  - [x] define canonical bootstrap direction: OIDC primary, membrane-assisted single-use challenge for step-up/recovery, passkeys later
  - [x] persist hotel-local `operator_auth_challenges` and expose first challenge issuance endpoint for membrane/OIDC ceremony groundwork
- [x] implement first OIDC start/callback flow for hotel-issued operator sessions, with hotel-config-backed public callback base URL / provider client IDs and vault-backed provider secret refs as the intended canonical configuration path (env fallback remains transitional); loopback/local membranes now intentionally prefer bootstrap/back-door auth unless a public OIDC base URL is explicitly configured, and `vps-jane` should standardize on `brain.jaredlikes.com` as its public operator ingress
- [x] document the operator-auth onboarding flow for both first-admin bootstrap and fresh-operator OIDC setup in [docs/process/OPERATOR_AUTH_ONBOARDING.md](/Users/jaredlikes/code/philotic-stack/docs/process/OPERATOR_AUTH_ONBOARDING.md), so local bootstrap, provider config, and new-user enrichment stop depending on folklore
- [ ] wire the desktop System Settings auth surface to read and mutate the bounded OIDC config surface (`/api/config/oidc`, `oidc_*` keys) instead of relying on env-era operator folklore
  - [ ] move from current root-key source inspection to a richer hotel-local identity/step-up authority path with real vault-backed login ceremony
  - [ ] implement membrane proof verification and single-use challenge redemption into operator sessions
  - [x] persist the first normalized provider identity linkage on the hotel-local root user record using provider subject as the canonical link key and email/login as aliases
  - [~] expand hotel-local user onboarding beyond the first root-user link so local-first `User Settings` can curate a richer canonical user graph
    - [x] add a first bounded `GET/PATCH /api/auth/user` surface for canonical hotel-local operator user settings and onboarding state
    - [x] wire desktop `User Settings` onto the canonical hotel-owned auth-user surface so `System Settings > Aiua Membrane` can actually author local-first user graph fields and linked identities instead of only hosting the auth bootstrap
  - [~] mesh-visible ghost mirror projection for non-secret user identity and audit attribution
    - [x] land first graph-backed `ProjectedUserIdentityRecord` seam with stable provider-backed `principal_id` and hotel-auth-store sync
    - [x] propagate projected user identity across hotels through explicit durable `ProjectedUserIdentitySync` mesh events instead of assuming full graph replication already exists
    - [x] use that propagated projected identity during remote user resolution/onboarding by exact provider subject or unique verified email alias instead of treating every hotel as socially amnesiac until login
  - [x] philote-visible bounded user context projection instead of raw root-user secret access
  - [ ] secure always-on desktop-server posture on `vps-jane` as a hotel-authenticated operator surface rather than a second ambient authority source
  - [ ] passkey-backed local-first operator login after OIDC and membrane step-up are landed
- [ ] Define which remote actions require explicit target-scoped grants versus elevated session posture alone.
- [ ] Launch the operator identity and dangerous-action ceremonies effort:
  - [x] write [OPERATOR_IDENTITY_AND_DANGEROUS_ACTION_CEREMONIES_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/OPERATOR_IDENTITY_AND_DANGEROUS_ACTION_CEREMONIES_PROPOSAL.md)
  - [ ] define the first desktop operator identity/session model
  - [ ] define posture transitions and expiry for `normal` and `admin_elevated`
  - [ ] classify current dangerous actions by ceremony tier
  - [ ] define the first target-scoped grant record and lifecycle
  - [ ] prove one end-to-end grant-backed remote admin action
- [x] Define the first remote dangerous-action confirmation policy:
  - reads and bounded non-secret config remain admin-posture only
  - remote component restart/delete require typed `guest_id` confirmation
  - remote secret rotation requires typed `secret_ref` confirmation
  - remote vault entry creation requires typed `vault_name` confirmation
  - remote role-home moves require typed `{agent_id}:{role_name}` confirmation
- [ ] First-class remote hotel admin parity so the Philote desktop can manage a remote `aiua` through the same hotel-mediated control plane:
  - [x] write [REMOTE_HOTEL_ADMIN_PARITY_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/REMOTE_HOTEL_ADMIN_PARITY_PROPOSAL.md)
  - [x] add remote parity for component inventory/detail
  - [x] add remote parity for component mutations (`create`, `update`, `delete`, `enable`, `disable`, `restart`)
  - [x] add bounded remote config read/mutate parity for operator-approved keys
  - [x] add remote secret/vault-ref inventory and rotation workflows without normalizing plaintext fetches
  - [x] add remote placement and role/philote transport actions through the same operator control plane
  - [x] define the first confirmation boundary for dangerous remote actions
- [ ] Define the first high-trust remote action ceremonies for:
  - secret rotation
  - node shutdown/restart
  - mesh topology mutation
  - guest migration
- [ ] Define the first mesh-aggregate read models for:
  - node inventory
  - topology view
  - cross-node operation progress
  - grant/elevation status summaries
- [ ] Define the desktop UI asset source-of-truth split between:
  - `jaredlikes-desktop` source ownership
  - `philotic-web` embedding/runtime ownership
  - release pipeline provenance ownership
- [~] Define the desktop workspace component model.
  - [x] document the current desktop substrate: application registry/manager, window manager, desktop manager, event bus, widget manager
  - [x] document the system-settings vs workspace-app split
  - [x] document the philote-published app/customization direction and artifact/catalog boundary
  - [ ] formalize the first graph-canonical desktop app schema for philote-published apps
  - [ ] define widget/app publication permissions and artifact verification rules
- [ ] Define the frontend development workflow for:
  - frontend-first local iteration
  - integrated membrane development
  - embedded release-shape verification
- [ ] Define the UI asset build contract:
  - deterministic `dist` expectations
  - asset manifest format
  - embedded build metadata surfaced at runtime
- [ ] Teach `philotic-web` embedding to record and expose:
  - UI build id
  - desktop source revision
  - asset hash
  - build timestamp
- [ ] Define release gating for embedded desktop assets so stable releases reject:
  - placeholder UI
  - stale `ui-dist`
  - missing provenance metadata
  - unknown/dirty desktop source state
- [ ] Define the CI/release workflow for acquiring desktop UI assets explicitly rather than relying on opportunistic sibling-repo discovery.
- [ ] Add integrated release-shape verification that proves the embedded assets served by `philotic-web` match the recorded asset manifest.
- [x] Write and pass `smoke-desktop-membrane` covering: lease acquisition, core REST endpoints, auth rejection (401 no-token + wrong-token), apartment not returning 200, and clean SIGTERM shutdown.
- [x] Add agent cognitive drill-down endpoints: `GET /api/agents/:id/roles`, `GET /api/agents/:id/rules`, `GET /api/skills`.
- [x] Add hotel config read endpoints: `GET /api/config`, `GET /api/config/telegram`, `GET /api/config/gemini`.
- [x] Add component management surface (Slice 3): `GET /api/components`, `GET /api/components/:guest_id`, `POST /api/components/:guest_id/enable|disable|restart` — via new `ListComponents`, `SetComponentActive`, `RestartComponent` IPC variants. Fixed serde untagged enum ordering hazard (`MemoryConfig` all-optional fields moved to last position).
- [x] Add graph runner instance inventory (Slice 4): `GET /api/graphs`, `GET /api/graphs/:graph_id` — via new `ListGraphInstances` IPC variant.
- [x] Add secret refs read-only inventory (Slice 4): `GET /api/secrets` — vault registry entries + known config-key ref presence flags; no values exposed.
- [x] Add skill assignment mutations (Slice 4): `POST /api/agents/:agent_id/roles/:role_name/skills`, `DELETE /api/agents/:agent_id/roles/:role_name/skills/:skill_name` — management-role bypass added to `AssignSkill`/`RevokeSkill` authority checks.
- [x] Add desktop component authoring parity (Slice 5): `POST /api/components`, `PATCH /api/components/:guest_id`, backed by the canonical `ComponentManifest` contract and hotel-owned manifest-complete inventory/detail reads instead of partial desktop-only shape guessing.
- [x] Add schema-driven component templates (Slice 6): `GET /api/component-templates`, backend-owned template metadata for known component families, structured desktop rendering for representative fields, and explicit vault-only guidance for secrets/config refs.
- [x] Expand desktop agent editing (Slice 7): agent settings now surface editable base persona/identity fields (`identity_text`, `soul_text`, `user_context_text`, `system_prompt`), roles show richer role posture details, and the same agent editor exposes durable rules in a first-class tab instead of making the persona spine disappear behind nickname-only edits.
- [x] Move graph-owned base agent persona editing into a dedicated desktop window launched from the agent graph/persona object, with labeled fields plus explicit Cancel/Save, instead of burying those edits inline inside the list panel.

## Next Project: Tool Assembly and Routed Execution

- [ ] **Attachment evidence + batch ids (2026-09-17, `codex/media-evidence-carry`)** — operator review of bjork's morning ("Fuck! You didn't update the hymns from that image"). DEF-163 re-entries carry the refused draft so an attachment's reading survives the say-do gate; DEF-164 a caption-less attachment with an open operator request re-enters as INPUT instead of being described back; DEF-165 batch items get their ids synthesized. Watched-live gates: (a) a photo + instruction caption whose first reply is refused still writes what the photo says, not a recalled older value; (b) a caption-less photo after "send me X again" performs X; (c) a model-authored `life.observe.batch` with no packet_id lands on the FIRST attempt. Left over from the same review: duplicate practice logs for 09-16 night to be tidied by bjork (Beacon's `life:event:music_practice_20260916_tonight` vs bjork's `organ_practice_20260916_hymns` + `piano_practice_20260916_classical`); `properties.kind`/`notes` still undeclared for CreativeWork/Event (R1 typed properties needs the music keys declared); agent-coach's `life.recall` hung 301 s (watchdog evicted); Muninn token heal 421 for vault `user_likesjx` degrades recall.

- [ ] **T1 tool catalog file (2026-09-16, `codex/tool-catalog-file`)** — operator: "i don't like hard-coding the tool stubs - we should have an external json/yml that we can update, that should get loaded into the hotel graph". `catalog/tools.yaml` (121 tools, `defs` + `$ref`) → hotel loader (embedded floor + `~/.philotic/<profile>/tool-catalog.yaml` + `PHILOTIC_TOOL_CATALOG`) → `abstract_tool` records → philote `GetToolCatalog` registry → tool definitions, argument repair and plan verification. First data relationship: `batch_of` (DEF-147). Watched-live gate: edited override description appears in bjork's prompt after a hotel restart; a `life.observe`-bound plan verifies from one `life.observe.batch` call. Follow-ons in TOOL_MANAGEMENT_PLANE_PROPOSAL.md § Tool Catalog File.

- [ ] Review [TOOL_ASSEMBLY_EXECUTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/TOOL_ASSEMBLY_EXECUTION_PROPOSAL.md).
- [ ] Review [TOOL_MANAGEMENT_PLANE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/TOOL_MANAGEMENT_PLANE_PROPOSAL.md).
- [ ] Review [RUNNER_ARTIFACT_BUILD_DISTRIBUTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/RUNNER_ARTIFACT_BUILD_DISTRIBUTION_PROPOSAL.md).
- [x] Define the computer-use/CUA runner boundary as a pinned desktop task-runner family rather than desktop membrane execution authority.
- [x] CUA runner observe-only scaffold (`desktop-runner-materialization`): advertise one low-agency `desktop.observe` tool with runner/hotel/environment/desktop-session attribution.
- [ ] CUA observation contract (`desktop-observation-contract`): define screenshot/artifact redaction, provenance fields, and shaped model-facing observation results.
- [ ] CUA action approval policy (`desktop-action-approval-policy`): keep click/type/key/scroll unavailable until explicit approval posture and high-agency input gating are implemented.
- [x] Introduce a first-class `ToolAssembly` model with model-facing tool definitions and runtime-facing execution routes.
- [ ] Formalize the system tool management plane in the Context Graph:
  - known tool runners
  - runner incarnations
  - abstract tools
  - discovered hotel environments
  - agent default toolsets
  - session narrowing/hiding rules
- [x] Move real tool execution out of `philote` and behind routed tool runners/toolset components.
- [ ] Add runner readiness/materialization checks during tool assembly.
- [ ] Add environment-aware runner routing and materialization policy so tools can target non-IPC execution environments when needed.
- [x] Keep local config/session mutation commands in `philote`, but externalize real tool execution.
- [x] Let session-scoped allowed runner incarnations derive visible tools and preassembled execution routes.
- [x] Add execution taxonomy for routed tools:
  - `local_agent`
  - `capability`
  - `pinned`
- [x] Land the first basic tool-family split:
  - `session.status` as `local_agent`
  - `echo` as `capability`
  - `workspace.list` and `workspace.read` as `pinned`
- [ ] Return to skill design after tool assembly and routed execution boundaries are in place.
- [x] Add agent-specific runner routing:
  - preferred environment
  - preferred hotel/node
  - preferred runner
  - route selection reason in `tool_assembly`
- [ ] Add runner fallback policy and smarter reroute behavior when the preferred route cannot materialize or should be bypassed.

## Next Project: Personality and Context

- [ ] Review [PERSONALITY_AND_CONTEXT_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/PERSONALITY_AND_CONTEXT_PROPOSAL.md).
- [ ] Review [ZEROCLAW_TO_PHILOTIC_BRIDGE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/ZEROCLAW_TO_PHILOTIC_BRIDGE_PROPOSAL.md).
- [ ] Review [HEURISTIC_MIND_AND_CONTEXT_PAPER.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/HEURISTIC_MIND_AND_CONTEXT_PAPER.md).
- [x] Refactor `philote` prompt assembly into turn-time projection functions:
  - `project_agent_self`
  - `project_user`
  - `project_knowledge`
- [x] Make skill and tool exposure goal-scoped turn projections instead of full inventory dumps when the goal is clear.
- [ ] Compose those projections with explicit context layers:
  - soul
  - identity
  - user context
  - memory context
  - session context
- [x] Add initial agent-level personality fields for:
  - `soul_text`
  - `identity_text`
  - `user_context_text`
  - `memory_summary`
- [ ] Define the import path from `openclaw.json`.
- [ ] Import legacy workspace bootstrap files when present:
  - `SOUL.md`
  - `IDENTITY.md`
  - `USER.md`
  - `MEMORY.md`
- [ ] Define how user continuity should follow an identified person across sessions.
- [ ] Define memory retrieval layers for:
  - context graph
  - knowledge graph
  - hippocampal / episodic memory
  - heuristic memory backends
  - tool-runner local indexes
- [ ] Define projection profiles for:
  - conversational agents
  - workers
  - subagents
- [ ] Define the four-layer memory split and datasource boundary:
  - working memory (turn window / role-local)
  - heuristic memory (relevance-ranked recall)
  - rote memory (durable references / pointers / dates / standing facts)
  - work product (datasource truth, shareable polished records)
- [x] Replay the smallest honest `datasource-core` slice on current `develop`:
  - add shared `datasource` task/provider/runtime contracts
  - add placeholder `graph-datasource` guest shell without renaming current runners yet
- [ ] Define how agent-shared and role-scoped durable references should coexist with heuristics and work-product datasource records.
- [ ] Keep the first implementation slice personality-first; do not try to solve the full memory backend story in the same change.
- [ ] Build the first ZeroClaw/OpenClaw bridge slice:
  - [ ] import one agent from `openclaw.json`
  - [x] ingest `SOUL.md`, `IDENTITY.md`, `USER.md`, and `MEMORY.md`
  - [x] store them as Philotic compatibility inputs
  - [x] expose the imported Jane profile through the canonical session snapshot
  - [ ] materialize the imported agent in the Philotic web
  - [ ] verify recognizable identity continuity

## Next Work Item: Muninn Heuristic Memory Experiment

Seam IDs: `wider-client-adoption`, `philotic-native-memory-integration`

- [ ] Review [MUNINN_MEMORY_PROTOCOL_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MUNINN_MEMORY_PROTOCOL_PROPOSAL.md).
- [ ] Review [MUNINN_CLIENT_MEMORY_PROTOCOL.md](/Users/jaredlikes/code/philotic-stack/docs/reference/MUNINN_CLIENT_MEMORY_PROTOCOL.md).
- [x] Validate the local Muninn MCP handshake and core tool calls.
- [x] Establish a default Muninn retrieval/write-back habit for Codex.
- [x] Create a shared helper script for Muninn MCP transport and tool invocation.
- [x] Create a shareable client skill/instruction package for adopting the helper-backed Muninn protocol.
- [ ] Wire the helper into at least one additional cognitive client beyond Codex.
- [ ] Measure whether Muninn materially improves continuity, personalization, and decision recall over repeated sessions.
- [ ] Decide whether Muninn remains an external heuristic memory service or should inform a future Philotic-native memory layer.

## New Project: Dev Engine Optimization

- [x] Review [DEV_ENGINE_OPTIMIZATION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/DEV_ENGINE_OPTIMIZATION_PROPOSAL.md).
- [x] Port 9 specialized skills from `~/.codex/skills` to `skills/` and make them repo-local.
- [x] Establish mandatory session bootstrap in `CLAUDE.md` and `AGENTS.md`.
- [x] Implement `just engine-check` for one-command verification of Muninn, repo-local bootstrap assets, and the cargo check/test baseline.
- [x] Implement `just session-start` as the mandatory Muninn bootstrap gate for meaningful sessions and the graph-board claim path when the graph server is reachable.
- [x] Require explicit user/operator approval before continuing without Muninn when the bootstrap gate fails.
- [ ] Deploy Muninn "Truth Cache" to `vps-jane` with automated sync from local.
- [ ] Formalize semantic "Optimization Loop" to update `AGENTS.md` rules based on recurring "Reality Gaps."

## New Project: Homebrew Distribution

- [x] Research current Homebrew distribution guidance for taps, formula acceptance, and bottles.
- [x] Inspect Philotic binary/release shape and identify packaging constraints.
- [x] Write [HOMEBREW_DISTRIBUTION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/HOMEBREW_DISTRIBUTION_PROPOSAL.md).
- [ ] Decide the first public Homebrew binary name and install surface.
- [ ] Add tagged release automation for the chosen public binary.
- [ ] Create a dedicated tap repository and first formula.
- [ ] Add bottle automation for supported platforms.

## New Feature: `/hotel` Operator Command

- [x] Add `/hotel` slash command to philote — a quick "where am I running" readout (hotel name, node id, agent id, active role, composed guest identity). Threaded through `commands.rs` parsing/manifest and every `SlashCommand` dispatch site in `runtime.rs` and `tool_exec.rs` (mirrors `/status`/`/context` read-only, turn-bypassing treatment). Merged develop c0b94593 (PR #471), deployed vps-jane, binary checksum-verified against the CI build before handoff.
- [x] Confirm live against a running hotel that `/hotel` reports the real hotel name, not the `"unknown"` fallback — **watched-live-green: operator-confirmed on Beacon (vps-jane) 2026-08-30.**

## New Project: Lyra Travel Specialist

Seam ID: `lyra-travel-agent` — proposal: [LYRA_TRAVEL_AGENT_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/LYRA_TRAVEL_AGENT_PROPOSAL.md)

- [x] Slice 1 — charter seeding: `lyra_charter.rs` seeds the three role incarnations (`vera`/`atlas`/`astra`) on an operator-configured agent (`PHILOTIC_LYRA_CHARTER_ENABLED` + `PHILOTIC_LYRA_AGENT`), plus the `travel` toolset profile (LifeGraph + memory classes, `capability.request`). Test-green.
- [x] Activate on the chosen hotel (mbp-jane, 2026-08-09, smoke-green): `lyra` agent stanza in mesh-config, env vars in the hotel plist, deployed + restarted; DB shows `orchestrator`+`vera`/`atlas`/`astra` on the `travel` profile and the `agent-lyra` philote guest registered live with the 4-role delegation roster. Muninn vault `self_agent-lyra` provisioned **via the Cortex through an SSH tunnel** (the local observer 421s vault-creation writes — the known mint-not-Cortex-aware seam; vault visible on the local observer after replication, endpoint restored to local).
- [ ] Watched-live: one research→structure→steward pass over a real trip idea; verify the trip lands as `Project`/`Commitment`/`Event`/`NextAction` in the LifeGraph. First live turn also proves whether the Cortex-minted token is honored by the local observer for `memory.*` reads.
- [x] Direct membrane surface (2026-08-12): `@LyraPhiloteBot` live — token under `agents.lyra.telegram` (allowed user `likesjx`), `membrane-gateway-lyra` holds the poll lease and is long-polling; voice policy set (ElevenLabs `Lily` / `eleven_v3`, captions + text fallback). Voice render itself is proven on Lyra's first spoken reply.
- [x] Ship-time closure: `idea:lyra-travel-agent` → `shipped` in the LifeGraph (2026-08-09); Aria's closure digest delivers it.
- [ ] Fleet seam (recurring): new-agent Muninn provisioning on the Macs requires the Cortex tunnel workaround — teach `provision_muninn_vaults` to follow the 421 Cortex redirect (the error body names the Cortex address).
- [ ] Deferred (named in the charters): live research tooling for Vera (web/fares — via `capability.request` until granted); paracrine heartbeat subscription for Astra (day-of proactive nudges).

## Deferred Design Threads

- [ ] Agent workflow formalization: adopt a standing Codex process for context gathering, slice sizing, verification ladders, watched live runs, proposal disposition updates, per-slice commit/push discipline, and assumption-vs-reality capture.
- [ ] Proposal lifecycle hygiene: add concise `Disposition` sections and task/work-item links to active architecture proposals.
- [ ] Skill/rules optimization loop: define a lightweight end-of-slice review for instruction gaps, reusable skills, and recurring reality-gap lessons.
- [x] Add executable workflow commands for the trusted vertical slice and operator checklist.
- [ ] Command Center / architect continuity: define how architecture-impact work should be surfaced to Aria once the new home is ready.
- [ ] Fresh onboarding flow: design repo/bootstrap onboarding from scratch for a new operator or agent entering Philotic.
  - [x] Hand the interactive onboarding flow off to `phil service install` on macOS so first-run setup can root the daemon immediately.
  - [x] Capture the agent workspace/import path and initial skillset during onboarding so tool-runner roots and skill posture start out correct.
  - [x] Expose the agent workspace/import path in the desktop agent editor so existing agents can be retargeted to a new working directory without re-running bootstrap.
- [ ] `openclaw.json` ingestion: define a migration/import path that can consume legacy agent manifests and materialize Philotic agents.
- [ ] Context graph deployment model: decide local-first vs cloud-backed vs hybrid graph ownership, sync, and operational model.
- [ ] Context graph decentralization: decide how much of the graph can be replicated/federated across hotels versus kept locally authoritative.
- [x] Outbound integration fabric Slice 0 (`egress-policy-object`,
  `exit-hotel-placement-policy`): define canonical traffic classes and
  local/preferred/required/deny exit decisions; make `hotel.egress.check`
  authorization-only so resolved credential headers never return to philotes.
- [x] Outbound integration fabric Slice 1
  (`http-egress-execution-boundary`): add a bounded `egress-http-runner`,
  typed request/response envelopes, redirect rechecks, limits, sanitization,
  and audit; migrate one non-model HTTP path.
- [x] Outbound integration fabric Slice 2 (`exit-hotel-placement-policy`):
  route preferred/required Internet integration execution to `vps-jane` and
  prove local, fallback, and fail-closed behavior in a watched two-hotel run.
  - [x] Implement reachability-aware local/preferred/required/deny placement,
    remote runner materialization, routed execution, audited fallback, and
    fail-closed decisions.
  - [x] Install and watched-live prove preferred/required execution on
    `vps-jane`.
- [x] Outbound integration fabric Slice 3 (`mcp-egress-policy`): move MCP HTTP
  exchange behind the shared egress executor while retaining the existing MCP
  manager's registry, catalog, grants, and stdio policy; isolated binary smoke
  proves the credentialed MCP lifecycle and durable egress audit.
- [x] Outbound integration fabric Slice 4 (`integration-binding-contract`):
  compile reviewed SkillDAG requirements into local integration bindings,
  grants, and `ToolExecutionRoute` records.
- [x] Orchestrator skill administration plane (`codex/skill-admin-plane`,
  2026-08-13): skill management and the SkillDAG are administrable by philote
  orchestrators over governed IPC — `skill.register` persists SkillDAG edges
  (`allowed_skills`), classes, subagent kind, goal template, and provenance
  instead of discarding them; session snapshots resolve the transitive DAG
  closure with cycle diagnostics; `skill.set_state` makes
  suspended/deprecated/active reachable and gates projection;
  `require_skill_admin` centralizes the orchestrator/management gate; every
  mutation is audited fail-closed and `skill.audit` reads the trail;
  exact-boundary agent ownership fixes the `aria2`-administers-`aria` prefix
  hole. Open seams: on-demand skill administration, data-driven turn
  relevance, `profile.*` ops, harness/repo catalog reconciliation (see
  DATA_DRIVEN_TOOL_GRANTS_PROPOSAL).
- [ ] Outbound integration fabric Slice 5 (`outbound-fleet-enforcement`):
  deployment inventories now install `membrane-mcp-client` and
  `egress-http-runner`; inventory remaining direct clients and migrate general
  API traffic class by class while keeping model/provider and communication
  exceptions explicit.
  - [x] Install the exact merged outbound binaries on `mbp-jane` and
    `vps-jane`, restart both supervised hotels, and prove required VPS
    execution in a watched two-hotel run.
  - [x] Publish the durable outbound authority/runtime reference with rendered
    binding, direct HTTP, and MCP-over-HTTP sequence diagrams.
  - [x] Inventory 33 production direct-client files with machine-checked
    traffic classes and dispositions.
  - [x] Migrate the hotel-owned OpenRouter model-catalog sync behind a narrow
    system `IntegrationBinding` and prove catalog persistence plus durable audit
    in an isolated binary smoke.
  - [x] Install and watched-live prove the catalog path from the launchd-managed
    `mbp-jane` caller through `vps-jane-aiua-01`, including HTTP 200 audit and
    source-hotel compact catalog persistence.
  - [x] Remove the Philote direct OpenRouter catalog fallback now that installed
    hotel rollout proof is green.
  - [x] Define and implement a credential-safe operator OIDC egress contract:
    `philotic-web` retains state, PKCE, identity linking, and session issuance;
    the hotel compiles an exact local-only binding; `egress-http-runner`
    resolves the client secret, consumes access/refresh tokens internally,
    returns allowlisted userinfo claims only, and persists one content-free
    audit per back-channel leg. An isolated binary smoke proves the complete
    IPC, vault, token, userinfo, response, and audit round-trip.
- [x] Perimeter egress control (`egress-policy-object`): define the first
  canonical policy and placement types; finding schema remains part of the
  HTTP executor/audit slice.
- [x] Perimeter egress inventory (`outbound-classification`): classify current
  direct outbound HTTP paths into controlled boundaries, named/temporary
  exceptions, and future violations; enforce inventory completeness in CI.
- [x] Perimeter egress first implementation: route one non-model outbound HTTP path through a perimeter-controlled boundary while keeping model/provider egress as an explicit exception for now.
- [ ] Review [MEMBRANE_EXTERNAL_AGENT_AND_EVENT_TRANSPORT_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/MEMBRANE_EXTERNAL_AGENT_AND_EVENT_TRANSPORT_PROPOSAL.md).
- [ ] External membrane transport contract (`a2a-membrane-contract`, `nostr-membrane-contract`): define the first normalized inbound/outbound envelope and session-binding inputs for `A2A` / `Nostr` membranes.
- [ ] External principal trust records (`transport-edge-trust-gates`): define the first shared trust record for external agent peers, pubkeys, and relays, including trust classes, allowed capability classes, quarantine state, and policy refs.
- [ ] Membrane sentinel findings (`membrane-sentinel-checks`): define the first `SentinelFinding` schema and enforcement modes (`allow`, `allow_audit`, `deny`, `quarantine`, `require_review`) for membrane-edge auth, replay, schema, attachment, capability, destination, and anomaly checks.
- [ ] External membrane v1 choice: choose one narrow first transport slice (`membrane.nostr` addressed-event/DM mode or one trusted-peer `membrane.a2a` slice) instead of proving both at once.
- [ ] Approval UX evolution (`session-preapproval-ux`): add `/preapprove`, `/approval status`, `/approval reset`, and richer session policy editing for constrained transports like Telegram.
- [ ] Review [TELEGRAM_INTEGRATION_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/TELEGRAM_INTEGRATION_PROPOSAL.md).
- [ ] Review [TELEGRAM_POLL_LEASE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/TELEGRAM_POLL_LEASE_PROPOSAL.md).
- [ ] Review [PERIMETER_EGRESS_CONTROL_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/PERIMETER_EGRESS_CONTROL_PROPOSAL.md).
- [ ] Review [VOICE_MACHINE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/VOICE_MACHINE_PROPOSAL.md).
- [x] Telegram slash-command elevation (first slice): `/ping` handled in `membrane` before agent-core — `handle_membrane_command` short-circuits the `EmitTask` dispatch and replies directly.
- [ ] Telegram slash-command elevation (next): `/new` resets session_id in membrane (start fresh conversation without round-trip); `/help` lists available commands from membrane directly.
- [x] Telegram bot command registration/UI: call Telegram `setMyCommands` from `membrane` startup so supported slash commands show up in the Telegram client command UI instead of existing only as hidden transport behavior.
- [ ] Telegram provider binary (`telegram-provider-binary`): materialize Telegram hotels with `membrane-telegram` instead of the compatibility `membrane` wrapper, and keep rollout/install recipes aware of the provider binary.
- [x] Telegram poll ownership (first slice): add a hotel-owned poll lease per bot token fingerprint so only one local membrane long-polls `getUpdates` for a token at a time, and fail closed when lease acquisition is denied.
- [x] Telegram poll ownership (authority slice): anchor agent identity to `authority_hotel` and deny poll-lease acquisition when the current hotel is not that agent's home authority.
- [x] Telegram poll delegated authority (transitional slice): allow a non-home hotel to acquire the poll lease only when the agent identity bundle explicitly lists that hotel in `telegram_poll_delegate_hotels`.
- [x] Telegram poll failover (renewal slice): teach `membrane` to renew the poll lease, expire stale owners, and stop polling immediately on lost renewal or stale epoch.
- [x] Telegram poll graceful release: explicitly release the poll lease on intentional membrane shutdown instead of relying only on disconnect cleanup.
- [x] Telegram poll lease smoke: prove only one of two membranes sharing a bot token polls at a time, then prove standby takeover after release or expiry.
- [ ] Telegram poll lease mesh authority: move poll-lease truth from local hotel runtime state toward canonical mesh-visible authority so two hotels cannot race the same bot token.
- [ ] Telegram approval card UX (`approval-card-ux`): include request IDs, tool/action names, args summaries, and resolution messages in a more native Telegram approval experience.
- [x] Telegram streaming Layer 1: add typing indicator heartbeat to `membrane` — `ActiveTurn` map, `sendChatAction(typing)` on dispatch, 4-second refresh loop, cancel on `send_reply`.
- [ ] Telegram streaming: add message length chunking to `membrane` — split at paragraph boundaries before `sendMessage`, shared `send_formatted_text` helper.
- [x] Telegram streaming Layer 2 protocol: add `TurnEventPayload` to `agent-core/src/protocol.rs` and `emit_turn_event` helper to `AgentRuntime`; emit `waiting_tool`, `waiting_approval` events back to membrane via the existing `EmitTask` path.
- [x] Telegram streaming Layer 2 membrane: handle `action = "turn_event"` in `InboundTask` dispatch — maintain or cancel typing heartbeat per event type; stop typing on `waiting_approval`.
- [x] Telegram streaming partial reply: teach the lower conversation/model path to emit real `action = "partial_reply"` content chunks, then implement edit-based progressive delivery in `membrane`.
  - [x] preserve `partial_reply` as a non-terminal transport frame across operator chat and Telegram membrane handling so future producers do not get mistaken for `send_reply`
  - [x] allow `model-router` / `philote` to carry optional `partial_replies` through the lower conversation path
  - [x] edit the active Telegram draft message on `partial_reply` and final text completion when possible
  - [ ] upgrade providers from optional batch partials to native incremental generation
- [ ] Voice machine design: define STT, TTS, speech-to-speech, transcript generation, and media artifact/session handling.
- [ ] Nostr communication-plane investigation (`nostr-membrane-contract`): evaluate Nostr as a decentralized/event-native membrane with relay trust classes, addressed-event gating, signature verification, replay defense, and perimeter/sentinel integration before any implementation.
- [ ] A2A membrane investigation (`a2a-membrane-contract`): evaluate `A2A` as an external agent interoperability membrane with explicit peer trust records, bounded capability exposure, approval semantics for privileged actions, and no inheritance of internal mesh trust.
- [ ] Tool runner lifecycle policy (`runner-materialization-policy`): define idle retention, sleep/teardown timing, wake-up thresholds, and environment-specific materialization rules for routed tools.
- [ ] Runner artifact plane: define builder trust, sandboxing, testing, signing, release, and distribution policy for executable tool runners.
  - [x] Expose shell execution through the `tool-runner` `bash.exec` surface and back it with `philotic-sandbox` when sandbox mode is configured; a UDS smoke test proved the delegation path.
- [ ] Memory consolidation / dreaming: define how short-term session state becomes long-term memory, including sleep/dream cycles, compaction, and candidate memory backends such as `scryper/miniminddb`.

## MVP 1: Single-Node Mesh & Basic Tools

- [x] Scaffold the `ansible-mesh-core` crate.
- [x] Define the UDP `BeaconMessage` transport envelope.
- [x] Implement the beacon daemon listener.
- [x] Implement the `AgentBundle` struct and a basic `AgentRuntime`.
- [x] Build a simple `ToolInvoker` with local mock tools.
- [x] Set up a hard-coded `node_capabilities.json` for testing.

## MVP 2: Multi-Node Mesh + Model Manager + Ansible

- [x] Implement `node_capabilities` sync and simple health/heartbeat.
- [x] Build the initial Component Model Manager node exposing `model.manager.list` and `model.manager.route`.
- [x] Integrate the Rust Ansible port as `ansible.mesh.*` tools on a designated node.
- [x] Update the Zeroclaw orchestrator adapter to call remote tools (e.g., `mesh.tool_call("ansible.mesh.broadcast")`).

## MVP 3: Context Graph & Edge Client

- [x] Scaffold the memory primitives (`MemoryApartment` struct and queries) inside `crates/ansible-mesh-core/src/graph.rs`.
- [x] Expose `memory.read@1`, `memory.write@1` over the ToolInvoker interface.
- [x] Define `ios_capabilities.json` outlining HealthKit, iOS Contacts, and a localized on-device Swift LLM `ModelRef`.
- [x] Refactor the existing ZeroClaw `src/memory/mod.rs` to query the `MeshAdapter` for episodic persistence.

## MVP 4: Infrastructure Provisioning (Red Hat Ansible)

- [x] Initialize `ansible/` directory structure (inventory, playbooks, roles).
- [x] Create `roles/mesh_node/` to install dependencies (Rust, systemd).
- [x] Create `deploy_mesh_node.yml` playbook to compile and run ZeroClaw `mesh run` as a service.

## Phase 1: Making it Ours (The Membrane Workspace)

- [x] Initialize new Rust crates to build the Philotic architecture alongside the legacy code.
- [x] Formalize the Cargo Workspace (Monorepo) structure:
  - `crates/ansible` (The Hotel Manager / local UDP/IPC Event Bus).
  - `crates/membrane` (The primary CLI and routing logic).
  - `crates/philotic-ipc` (The IPC client library for child processes).
- [x] Port the essential `ansible-mesh-core` MVP 3 logic into the new `crates/ansible` bin.
- [x] Leave the legacy `src/` monolith untouched for reference and gradual migration.

## Phase 2: Universal Materialization (The Hotel, Guests, & Context Graph)

- [x] Implement a concrete, disk-backed `ContextGraph` store (e.g. SQLite/RocksDB/Sled) to hold the entire system configuration, identities, and memory apartments.
- [x] Scaffold the `PhiloticClient` (IPC) to allow external Guests (MCP Wrappers, Agent Personas) to connect to the local Ansible.
- [x] Connect the `Membrane` Telegram poller to the Philotic Web via the new IPC trait.
- [x] Close the UDP Request/Response loop (Ansible Echoes back `MsgType::Result` to Membrane).
- [x] Write a sample Python and Rust MCP wrapper that registers tools dynamically with the local Ansible.
- [x] Implement Agent Materialization: Refactor the runtime to spawn child OS processes dynamically from graph data.

## Phase 3: The End-to-End Philotic Stack (Telegram -> Agent -> Model)

We will materialize the core ZeroClaw pipeline as three completely independent binaries that communicate exclusively over the Ansible's UDP IPC:

### 1. The Gateway (Telegram Membrane)

- [x] Port the legacy `TelegramChannel` struct from `src/channels/telegram.rs` into the `crates/membrane` binary.
- [x] Connect the `Membrane` Telegram poller to the Philotic Web via the `UdpPhiloticClient`.
- [x] Ensure inbound messages over Telegram are translated to `IpcRequest::EmitTask` and routed to the Agent persona.
- [x] Refactor the long-polling loop to read the `bot_token` via an IPC config pull rather than the static `config.toml`.

### 2. The Persona (Agent Core)

- [x] Create a new `crates/agent-core` binary in the workspace.
- [x] Implement the core agent loop (receiving a prompt, building context) checking in as a Guest.
- [x] When the agent receives a task from Telegram, it queries the Model capabilities via an IPC `EmitTask`.

### 3. The Mind (Model Router)

- [x] Create a new `crates/model-router` binary in the workspace.
- [x] Implement the Gemini API payload constructor for text generation.
- [x] Subscribe to Model invocation tasks over IPC, trigger inference, and pass the text back to Membrane.uter receives an inference task from the Agent, it calls the Gemini API and routes the text response back via IPC.

## Phase 4: The Philotic Split & Metaphor Visualization

Now that the End-to-End Philotic architecture is complete, we need to separate it from the legacy monolith and create visual documentation.

### 1. Repository Separation

- [x] Create a new repository for the Philotic architecture.
- [x] Migrate the `aiua`, `membrane`, `philote`, `model-router`, `philotic-ipc`, and `ansible-mesh-core` crates to the new repository.
- [x] Ensure the legacy ZeroClaw/OpenClaw code remains accessible in the original repository as a reference for migrating future capabilities (tools, MCPs).

### 2. Veo3 Metaphor Video

- [x] Brainstorm the visual concepts for the Veo3 video explaining the system metaphors in motion.
- [x] Draft a storyboard artifact documenting the scenes (The Universal Materialization, The Hotel, The Ansible, The Guests).
- [x] Refine prompts for Veo3 video generation based on the storyboard.

## Documentation Process And Architecture Truth

Seam IDs: `active-proposal-frontmatter-rollout`, `architecture-doc-metadata-rollout`, `proposal-disposition-rollout`

- [x] Define architecture documentation domains as a lightweight organization layer instead of adding deep proposal folders immediately.
- [x] Create a living architecture status snapshot that acts as the single source of truth for implemented behavior, transitional seams, and currently active work.
- [x] Make the docs index point to an architecture hub and status snapshot before deeper reference or proposal reading.
- [x] Define a lightweight tagging and frontmatter strategy for active architecture/process docs, including controlled `domain`, `doc_type`, and `status` vocabularies.
- [x] Define stable seam IDs in [docs/architecture/SEAM_REGISTRY.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/SEAM_REGISTRY.md) so proposals and the task surface can share one seam vocabulary.
- [ ] Apply the frontmatter schema to the highest-value active docs first:
  - [x] [docs/architecture/ARCHITECTURE_STATUS.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/ARCHITECTURE_STATUS.md)
  - [x] [docs/architecture/ARCHITECTURE.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/ARCHITECTURE.md)
  - [x] current active repo-local proposal set
- [x] Align model-controller and key-vault proposal docs with the same frontmatter discipline in this repository.
- [x] Create a scope-first architecture domain catalog for navigating current truth and active proposals by domain.
- [x] Decide that seam docs remain exception-based artifacts and only graduate from proposal + registry + task surfaces when cross-cutting complexity or repeated confusion justifies their own boundary doc.
- [x] Tighten [docs/architecture/ARCHITECTURE.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/ARCHITECTURE.md) against current execution-transport and current session-authority reality.
- [x] Audit historical docs and clearly mark any remaining non-authoritative architecture narratives as legacy or historical.
- [x] Add graph-native proposal management in intel-graph so proposal status/disposition updates can be recorded with mutation history and a structured `agent_work_focus` record for the agent's active stance toward the proposal.
- [ ] Define reintegration tracking for worktrees and branches in intel-graph/SVER so operators can see:
  - whether a slice is only on a side branch
  - whether it is merged to `develop`
  - whether local `develop` is behind `origin/develop`
  - whether watched-live verification is about to run from stale local truth
  - proposal: [docs/architecture/WORKTREE_REINTEGRATION_TRACKING_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/WORKTREE_REINTEGRATION_TRACKING_PROPOSAL.md)

## New Project: Self-Improvement Loop

Proposal: [docs/architecture/SELF_IMPROVEMENT_LOOP_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/SELF_IMPROVEMENT_LOOP_PROPOSAL.md) (proposed 2026-09-03; amends Autopoiesis A7).

Order: L5 → L1 → L2, then L3/L4/L6/L7 independently.

- [x] L5 `prompt-guard` crate (exec-guard shape) + gate points on `skill.register` (both sides), `memory.promote_candidate` — **test-green** 2026-09-03 (`codex/self-improvement-l5-l1`, 50/50 corpus). MCP catalog annotation + `phil doctor` counts deferred to a follow-up.
- [x] L1 `skills.distill` lane: three turn-close predicates at `deliver_text_reply`, lookaside distill whisper (`ParacrineRouting::Discard`, fixed tool allowlist), `Draft`-only output via `RegisterSkill.origin`, 3/day budget via `ConsumeAutonomyAction { filing: true }`, kill switch — **test-green** 2026-09-03; **watched-live 2026-09-04 on mac-jane** — user_correction trigger → grant + pending audit → whisper to own role → `DISTILL: nothing` → Discard, 3 s, nothing surfaced. Second drill (tool_count, 5 tools) exposed that the lookaside was offered no `skill.register` (Bjork incarnated as `architect`; on-demand gating) — fixed: whisper targets the agent's `orchestrator` by scoped routing key when the current role lacks `skill.register`, and distill turns project the allowlist bypassing keyword/on-demand gates. **WATCHED-LIVE-GREEN 2026-09-04 18:46 UTC**: after DEF-105 and the clean-context fix, a real six-tool turn produced Draft `music.weekly-practice-review` (`origin=distill:tool_count`, registered by `agent-bjork-01:orchestrator`, nothing surfaced) in 4 s.
- [x] L1 follow-up: distill lookaside turns now run on a clean context — no dialogue window, no recalled memory, no Muninn auto-recall, no LifeGraph prefetch/injection (2026-09-04; the persistent lookaside session was echoing its own earlier `DISTILL: nothing` and a refused register back into each new review).
- [ ] L2 `skills.curate`: `provenance` / `last_invoked_at` / `invocation_count` on `AbstractSkillRecord`, nightly sweep after the `fire_memory_hygiene` pattern, never deletes, `pinned` marker — smoke-green + `phil skill list --stale`
- [ ] L3 `skill.patch` tool + `skill_registration_pending` nodes + philotic-web `/api/skills/pending` approve/reject
- [ ] L4 standing-notes: `agent_notes` 2,200 / `operator_profile` 1,375 chars, `notes.add|replace|remove`, fail-loud cap, usage header — first task: audit what `InjectionBudget.memory_snapshot_chars` feeds today
- [ ] L6 cron `continuity` + `cron_scratch` node injected as `[Previous run]` — **unbuilt (proposed; taken off the watch-live backlog 2026-10-07)** — acceptance once built: watched-live on the vps Chronos check-in
- [ ] L7 `session_turn_fts` FTS5 table + `SearchSessionTurns` IPC + `session.search` tool — smoke-green on vps-jane Beacon history

## New Project: Procedural Graphs

Proposal: [docs/architecture/PROCEDURAL_GRAPHS_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/PROCEDURAL_GRAPHS_PROPOSAL.md) (accepted 2026-09-12; adopts arXiv 2609.09153 on the existing plan-eval validator, distill whisper, and reflex-preference suppression; gives Autopoiesis A7's "≥3 completed plans" hint a concrete object).

Order: P0 → P1 → P2 ∥ P3 → P4. P5 deferred.

- [x] P0 `procedure-graph-record`: `ansible-mesh-core/src/procedure.rs` (`ProcedureGraphRecord`, `validate()`, `linear_backbone()`/`backbone_from()`, `locate()` with predecessor disambiguation, `tool_overlap()`, `outcome-reflex` seed); node kinds `procedure` / `procedure_run` / `procedure_patch`; `GraphDomain` CRUD + fill-only `seed_procedure`; IPC `RegisterProcedure` (skill-admin gate, prompt-guard, agent origin → Draft, wire provenance → Operator, version bump) / `GetProcedure` / `ListProcedures` / `RecordProcedureRun` / `ListProcedureRuns`; boot seed; `effective_procedures` in session bindings carried by `merge_snapshot_bindings`; `phil procedure list|show|runs` — **test-green** 2026-09-12 (`codex/procedural-graphs`)
- [x] P1 `procedure-run-ledger`: `ActivePlan.procedure_id`; `philote/src/procedures.rs` attribution (stamped id, else Jaccard ≥ 0.5, deterministic tie-break) + `build_procedure_run`; `plan_followup_after_turn` stashes the row only on terminal branches (Complete / Blocked / budget or lifetime stop / continuation-disabled), never `Continue`; `deliver_text_reply` drains it and appends via `RecordProcedureRun` (5 s timeout, best-effort); hotel derives the score server-side — **test-green** 2026-09-12
- [x] P2 `procedure-localized-guidance`: `procedures.rs` localizes on the last matching tool call (entry node before the procedure starts, predecessor disambiguation), renders `Next/when/do/avoid` from the active node's out-edges (incoming pitfalls when the last call failed), 900-char cap, `PHILOTIC_DISABLE_PROCEDURE_GUIDANCE`; appended after `reentry_hint` in both prompt builders and to `plan_continuation_brief` (localized on the carryover's verified steps) — **test-green** 2026-09-12
- [x] P3 `procedure-seeded-plans`: `ProcedureEdge.branch` tag; `seed_plan_from_procedure` projects the chosen branch's backbone (`{target}` substituted, operator excerpt on step 1, `procedure_id` stamped); `seed_outcome_plan` uses it when a procedure with trigger `reports_an_outcome` is bound, literal fallback retained — **test-green** 2026-09-12 (all four existing seeding tests unchanged). Deferred: a `lifegraph.gardening` seed (the gardener's real shape needs reading on vps-jane before it is encoded).
- [x] P4 `procedure-refiner-gate`: `ProcedurePatchOp` / `apply_patch()` (copy, re-validate) / `ProcedurePatchRecord` (never deleted, `base_snapshot` for revert) / `decide_trial()`; IPC `ProposeProcedurePatch` (any registered guest, dry-run + prompt-guard, Pending, refused while on trial) / `ListProcedurePatches` / `DecideProcedurePatch` (skill-admin; approve → `v+1` with `trial_of` + Refiner provenance; reject retained); `evaluate_procedure_trials` on every `RecordProcedureRun` (accept clears the marker, reject reverts and records both means); lane `procedures.refine` 3/day + `PHILOTIC_AUTONOMY_DISABLE_PROCEDURES_REFINE`; philote tools `procedure.get|register|patch` (under `skill.authoring`, distill allowlist, lookaside filings skip approval), `DistillTrigger::ProcedureContrast` fired once per (failed, success) pair at the current version via the shared `emit_distill_whisper`, contrast prompt = triplets + both trajectories + last five rejected patches; distill YES path also registers a linear Draft procedure; `phil procedure patches|approve|reject` — **test-green** 2026-09-12. **Watched-live pending**: one real `Pending` patch from a Beacon plan failure on vps-jane, approved, trialled, decided without a deploy.
- [ ] P5 `procedure-generative-guidance` — deferred until P2 has a watched-live baseline
- [x] Deploy: mac-jane hotel already carried P0-P4 (prior deploy); vps-jane hotel already carried it too (02:54 UTC build), but its `phil` CLI was stale (Sep 7, predates `procedure` subcommand) — refreshed via `just vps-deploy-ci` 2026-09-16 (ansible ok=42 changed=2 failed=0). `phil procedure list` confirms `outcome-reflex` v1 (repo, 4 nodes/4 edges, `life.steward`/`reports_an_outcome`) live on **both** hotels — verified via `sudo -u philotic ... procedure list` on vps (socket is philotic-owned) and a direct socket override on mac-jane (installed `phil` predates the `procedure` subcommand; use the synced-checkout build).
- [ ] Watched-live remainder (NOT fabricated — needs a real operator outcome report): an Icebreaker-style report seeds a plan with `procedure_id` and lands one `procedure_run` row (`phil procedure runs outcome-reflex`) on either hotel; both currently show zero rows.
- [ ] P4 trial gate watched-live: needs a real failed-and-successful run pair of the same procedure at one version — cannot be forced, wait for it to occur naturally.

## New Project: Desktop Generative Surfaces

Proposal: [DESKTOP_GENERATIVE_SURFACES_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/DESKTOP_GENERATIVE_SURFACES_PROPOSAL.md) (proposed 2026-09-14; **accepted 2026-10-01 with the cross-membrane amendment**: one Philotic-owned web renderer served by `philotic-web`, hosted by the desktop, an Apple `WKWebView`, Telegram Mini Apps, and an MCP App; AG-UI investigated as its own membrane).

Order: A0 → S0 → S1 → S2 → S3 → S4; AG-UI investigation independent. The uncommitted `jaredlikes-desktop` work gates only the desktop embed (S4).

- [ ] A0 `approval-action-ids`: compact approval id in Telegram `callback_data` (`approve:<id8>`, `deny:<id8>`, `trust:<id8>`) built from `ApprovalRequest.approval_id`; philote refuses a tap whose id is not the pending approval ("no longer pending") before any trust pre-approval is set; bare legacy callbacks and typed `/approve` keep working; edge `ApprovalResolve` routing follows — watched-live-green (stale tap refused, fresh tap resolves on a live hotel).
  - [x] Telegram + philote half — **test-green** 2026-10-01: `philote::approval_ref` (FNV-1a 10-hex ref, ≤64-byte callbacks, collision-free for prefixed ids); keyboard built from the normalized `approval_id`; `SessionState::pending_approval_id()`; runtime refuses a mismatched ref before trust is set ("That approval is no longer pending."); membrane-telegram unchanged (already maps `verb:` prefixes and preserves raw `callback_data`). Tests: `stale_approval_tap_is_refused_and_current_approval_stays_pending`, `stale_trust_tap_does_not_preapprove_session`, `matching_trust_tap_resolves_and_preapproves`, `legacy_bare_approval_tap_still_resolves` + 7 unit tests.
  - [ ] Edge `ApprovalResolve` routing (philotic-web `serve/edge.rs` only logs it today) and edge `ApprovalRequest` emission.
  - [x] **Watched-live-green 2026-10-02 (operator, Beacon on vps-jane)**: PR #607 deployed mac-jane 2026-10-01 12:51 and vps-jane 22:41 UTC (run 36914247499, `failed=0`). Two `bash.exec` echo approvals: a tap on the superseded card's Approve and its Trust were refused with "no longer pending" (session stayed untrusted), and the current card resolved.
  - [ ] Gap found while scripting the test: `/approval reset` clears only `preapproved_tools`/`preapproved_classes`, never `auto_approve_all`, so no command undoes "Trust for session".
- [ ] S0 `surface-schema-and-types`: vendor the A2UI v0.9 JSON Schema subset for catalog `philotic.desktop.v1`; `typify` Rust types into `ansible-mesh-core::surface`; `validate()` with catalog allowlist + size ceilings; fixtures for every allowed and every excluded component — test-green.
- [ ] S1 `surface-persistence-rehydrate`: hotel-owned `ui_surfaces` records (`ListSurfaces`/`GetSurface` IPC, `GET /api/surfaces/:id`); `OutboundReply::Surface` / `EdgeMessage::Surface` with a native-lowering hint; delivery outcome `displayed`/`offered_link`/`rejected` back to the philote — test-green.
  - [x] S1a storage + IPC + GET — **test-green** 2026-10-03:
    - `surface::record` defines `SurfaceRecord` (owner = base agent id, source hotel, session, seq, active/deleted status).
    - `apply_surface_messages` mints the `s`+ULID surface id, normalises every message's `surfaceId`, mints action ids, enforces owner-only writes, and applies the batch atomically (root required).
    - Records are `ui_surface` graph nodes (`GraphDomain::{upsert,get,list}_surface`).
    - IPC `ApplySurfaceMessages` / `GetSurface` / `ListSurfaces` answer through `Standard` (no new `IpcResponse` variant).
    - philotic-web serves `GET /api/surfaces` and `GET /api/surfaces/:id` (authenticated; returns the record plus replay messages).
    - Tests: 8 in mesh-core, plus aiua `apply_surface_messages_creates_stores_and_enforces_ownership`.
  - [x] S1b render tools, native lowering and delivery outcome — **test-green** 2026-10-03:
    - **Tools.** `ui.surface.create|update|delete` live in `catalog/tools.yaml`, the philote fallback catalog, and the `desktop.surfaces` skill. That skill is seeded with implied tools and is on-demand for the orchestrator, admin and architect profiles; seeds reconcile into live profiles on boot. The relevance gate fires on surface, dashboard, interface, buttons, table, form and `[surface action]`.
    - **Native lowering.** `surface::lower::lower_to_chat` turns the subset Text, Column, Row, List, Card, Divider and Button into Telegram text plus an inline keyboard with `sa:<action_id>` callbacks. Inputs, Modal, Table and templated buttons refuse honestly.
    - **Delivery outcome (say-do).** The result reports `outcome=displayed|rejected|deleted`, and a rejection says "the operator has NOT seen it".
    - **Taps.** A `sa:` tap is acked by membrane-telegram, and philote resolves it, via `ListSurfaces`, into a `[surface action]` turn with resolved context and no leaked action id. A dead button gets "That button is no longer active."
    - **Tests.** `surface_create_lowers_to_telegram_and_a_tap_returns_as_an_action` (real apply logic in the mock hotel), plus unit tests.
  - [ ] Moved to S2 (it needs a renderer): `OutboundReply::Surface` / `EdgeMessage::Surface`, and showing a surface on non-Telegram channels.
  - [ ] Watched-live: ask Beacon for a status card with buttons on Telegram, tap a button, and confirm Beacon handles the `[surface action]`.
- [ ] S1 `surface-render-tools`: `ui.surface.create|update|delete`, `ui.data.update`; `desktop.surfaces` abstract skill seeded and SkillDAG-implied; replies bound to the reported delivery outcome (say-do) — test-green.
- [ ] S2 `surface-web-renderer`: A2UI→DOM renderer bundle in philotic-stack served at `/s/:surface_id`; catalog map, JSON Pointer binding, validation, card/list/table primitives; host action bridge — test-green.
  - [x] S2a — **test-green** 2026-10-07:
    - **Cross-hotel reach.** Surfaces live on the authoring hotel, while philotic-web runs on vps-jane. `IpcRequest::QueryOperatorTargetSurface` answers locally, or else through the read-only operator handoff `operator.surfaces.get` (allowlisted, with a remote worker arm).
    - **Routes.** philotic-web serves `GET /api/mesh/targets/:target/surfaces/:id`. It is authenticated, accepts a node id or hotel name, and returns 404 for an unknown target or surface and 502 for remote failure.
    - **Page.** `/s/:target/:id` is a static shell with no data, under a strict CSP: `script-src 'self'`, no inline script, `frame-ancestors 'none'`.
    - **Renderer.** `/surface-ui/{surface.js,surface.css,catalog.json}` serves a vanilla renderer with no npm step. It covers every catalog component, writes text only via `textContent`, checks components against the same catalog allowlist as the hotel, supports two-way input binding, and exposes a host bridge `window.PhiloticSurfaceHost.sendAction`. The standalone page posts actions to an endpoint that lands in S4 and says so.
    - **Tests.** Route and CSP tests, plus guards that the renderer never parses HTML or evaluates code and covers every catalog component.
    - **Not yet verified.** No browser smoke test yet. Locally, `edge_ws_e2e` times out on server start when run from the external target drive (environmental; it passes singly).
  - [ ] S2b `surface-https-edge`: Tailscale Serve HTTPS. Fix the loopback-trust fence first, because Serve proxies arrive from loopback.
    - [x] Fence fix — **test-green** 2026-10-07. `edge_fence_allows` treats any request carrying proxy headers (`X-Forwarded-For`/`-Proto`/`-Host`, `Forwarded`, `X-Real-IP`, `Tailscale-User-Login`) as remote. Such a request gets neither the loopback bypass nor the Local-tier pass, so Serve-relayed HTTPS always needs an operator session. Plain loopback tooling keeps both. Test: `fence_treats_proxied_loopback_requests_as_remote`.
    - [ ] Enable (operator first turns on HTTPS certificates in the Tailscale admin console, under DNS):
      - On vps-jane run `sudo tailscale serve --bg --https=443 http://100.64.212.8:7700`. That gives `https://<vps-machine>.<tailnet>.ts.net/`.
      - **Serve only, never `funnel`.**
      - The S3 Mini App reads that base URL from `web_public_base_url`, so moving to the native Philotic VPN only changes config.
    - [ ] Smoke-green: from the phone on the tailnet, `https://…/s/mac-jane/<surface_id>` renders after operator login, and `/api/*` without a session returns 401.
- [ ] S2 `surface-https-edge`: Tailscale Serve HTTPS for `philotic-web`; `web_public_base_url` so the transport can move to the native Philotic VPN — smoke-green.
- [ ] S3 `surface-telegram-miniapp`: `web_app` Open button from the emitting philote's bot; `initData` Ed25519 third-party validation, `auth_date` freshness, operator user-id allowlist, operator-bot check; surface-scoped session — watched-live-green.
- [ ] S3 `surface-apple-webview`: `WKWebView` host loading the server renderer; `WKScriptMessageHandler` → existing `EdgeMessage` connection; no web credential in the page — smoke-green on the operator's iPhone.
- [ ] S4 `surface-stream-projection` + `surface-action-return`: desktop embeds the served renderer; `operator_chat:ui_surface` live frames; `ui_action` through `SendOperatorChatTurn` sharing A0's id correlation — watched-live-green.
- [ ] S4 `surface-mcp-app`: `membrane-mcp` serves the fixed renderer as a `ui://` MCP App — smoke-green from one MCP Apps host.
- [x] `surface-agui-adapter` — **investigation: AG-UI as a membrane**. Report done 2026-10-02 (proposal § "AG-UI membrane investigation"). Recommendation: defer; when a client is wanted, build `POST /api/agui/agents/:agent/run` (SSE) inside philotic-web with hand-mapped events, approvals mapped to AG-UI interrupt/resume, and A2UI carried as `ACTIVITY_SNAPSHOT`. Operator decision pending.
- [x] S0 `surface-schema-and-types` — **test-green** 2026-10-02 (25 tests):
  - Vendored the A2UI v0.9 schemas plus `philotic_desktop_v1.json` (the single allowlist) under `crates/ansible-mesh-core/specs/a2ui/`.
  - `ansible-mesh-core::surface` provides:
    - a strict `SurfaceMessage` parse (exactly one operation, no unknown fields, v0.9 only, our catalogId only);
    - per-component catalog validation that refuses every function call;
    - `validate_tree` (root present, references resolve, no cycles, depth and count limits);
    - `SurfaceState` that applies atomically and can replay as messages;
    - an RFC 6901 pointer set/remove;
    - hotel-minted `assign_action_ids`;
    - client `SurfaceAction`.
  - The proposal's wire example was corrected to the real spec shapes.
- Superseded: S1c `surface-renderer-catalog` (renderer moved from `jaredlikes-desktop` into `surface-web-renderer`).

## New Project: MCP Endpoint Steward

Skill: [skills/mcp-endpoint-steward/SKILL.md](/Users/jaredlikes/code/philotic-stack/skills/mcp-endpoint-steward/SKILL.md) (`mcp.endpoint_steward`, seeded 2026-09-05). Amends `mcp-membrane-gateway` (deterministic-first dispatch for philote targets) and closes DEF-109. Related: `mcp-membrane-hardening` (H1–H4 landed; S4 identity check already enforced at `ProvisionMcpEndpoint`).

Goal: any philote can safely put an MCP endpoint in front of itself and answer inbound `tools/call` requests deterministically first, by model inference only as the declared fallback.

- [x] Shared contract: `McpToolSpec.handler` → `McpHandlerPolicy { validate_input, steps: [static | reflex(echo|memory.recall|memory.capture, args template, escalate_on_empty)], fallback: model{instructions} | error{message} }`; `McpHandlerPolicy::validate()` (closed reflex list, non-empty error message) — **test-green** (`ansible-mesh-core` 346/346).
- [x] membrane-mcp forwards `handler`, `input_schema`, and raw `args` in `raw_transport` for philote-targeted calls — **test-green** (`tools_call_forwards_handler_policy_schema_and_args_to_philote`, membrane-mcp 28/28).
- [x] `send_error` reply → `OutboundReply::Error` → `isError: true` tool result (previously philote errors could only surface as successful text) — **test-green** (membrane 16/16).
- [x] philote `mcp_ingress` (parse config + legacy shapes, JSON-Schema `required`/`type`/`enum` validation, `${payload.x}` templating, model-fallback prompt) — **test-green** (7/7); `mcp_handling` ladder runs before `handle_user_message`; reflexes skipped on approval-gated calls; `context.capture` uses the shared parser (DEF-109).
- [x] Provision-time policy validation on both sides (`mcp.provision` handler in philote, `ProvisionMcpEndpoint` in aiua → `INVALID_HANDLER_POLICY`).
- [x] Skill: `mcp.endpoint_steward` seeded (`seed_abstract_skill_catalog`), in `tools_for_skill` + keyword gate, on-demand for `orchestrator`, `admin`, `architect`; other roles via `skill.assign`. `mcp.provision` schema documents `handler`.
- [x] Smoke on live mac-jane (2026-09-05, endpoint `steward-smoke` :8919, deployed build): (b) static `ping` answered in 37 ms with no model turn; (a) `strict` with a wrong-typed arg → `isError` in 19 ms, and its `error` fallback → `isError` in 33 ms; the ladder logged `escalating` → `falling through to cognitive loop` for an empty `memory.recall`. **Found DEF-110**: every call was answered by all 8 philotes (role-broadcast `CreateTask` + unscoped agent id) — fixed on this branch (membrane pins local philote targets via `EmitTask`; hotel resolves an unscoped id to one incarnation).
- [x] Re-smoke after the DEF-110 fix (2026-09-05 17:0x, redeployed build, endpoint re-materialized from persisted config on boot): static 22 ms, schema reject 17 ms, error fallback 20 ms, `recall_note` answered by **bjork's own** `memory.recall` reflex in 114 ms; every ladder counter in the hotel log rose by exactly one — **smoke-green**. Smoke endpoint revoked afterwards.
- [ ] Limitation found: `memory.recall` cannot judge relevance — `memory_core::ActivationResult` carries no score, and Muninn's activate returns nearest neighbours even for a nonsense query, so `escalate_on_empty` fires only on zero hits (empty vault / backend down). Follow-up: surface Muninn's `relevance_band`/score through memory-core and add a `min_relevance` knob to the reflex.
- [ ] Watched-live: re-provision `lifegraph-readonly` on vps-jane unchanged (datasource target, no handler) and add one philote-targeted descriptor tool with a static handler; `phil mcp uat live` from off-host — **watched-live-green** target. Blocked in the authoring session: no network to vps-jane or GitHub.
- [ ] Follow-ups: `Template` transforms (B5) remain unimplemented; `McpPreapprovalRule.target` still inert (routing matches action only); `phil mcp list|status|revoke` operator CLI (C5).

## New Project: Integration Steward

Skill: [skills/integration-steward/SKILL.md](/Users/jaredlikes/code/philotic-stack/skills/integration-steward/SKILL.md) (`integration.steward`, seeded 2026-09-06; on-demand for orchestrator, admin, architect). Amends `outbound-integration-fabric` with the agent-side doctrine. Trigger: coach's Hevy attempt on 2026-09-05 — wrong path prefix (`/v1/webhooks` is a 404 at Hevy), no credential declared and no key in the vault, remote placement that black-holed the first call (DEF-111), "integration is live" announced after a bare bind, then Tailscale and Muninn blamed for the hang.

Goal: any philote can connect to an external HTTP API by instinct — audit, read the contract, bind the narrowest surface with the credential declared and local placement, hand the secret step to the operator (`phil integration set-credential`), smoke one call and read the status code honestly, then automate with a polling cron.

- [x] Skill doctrine + seeded `AbstractSkillRecord` (`integration.list`, `integration.bind_http`, `integration.unbind`, `session.status`, `cron.list`, `cron.register`), `tools_for_skill` group, keyword gate (vendor words, mechanism words, and the failure vocabulary so the triage rules project on the turn where the agent is about to blame the network).
- [x] `integration.bind_http` description now states that a bind is a permission grant, not a connection; names the 401/404/timeout meanings; points to `phil integration set-credential`; says webhooks need an ingress the stack does not have.
- [x] Hevy binding re-registered live on mac-jane (2026-09-06): paths `/v1/workouts` + `/v1/webhook-subscription`, `api-key` credential header from `pending:integration/hevy-webhook-api`, placement local, `phil integration list` reports ExecuteLocal at `mac-jane-aiua-01`, reachable.
- [ ] Operator: provision the Hevy key — `phil integration set-credential hevy-webhook-api --owner agent-coach --credential-file <file>` — then coach smokes `GET /v1/workouts?page=1&pageSize=1` (expect 200) and registers a polling cron on `/v1/workouts/events?since=…` writing `life.observe` — **smoke-green** target.
- [ ] Watched-live: a fresh "connect me to <vendor>" request handled by a philote end to end using only the skill (no operator correction) — **watched-live-green** target.
- [ ] DEF-111: root-cause why a `prefer_hotel: vps-jane` egress TaskInvoke never arrived at vps-jane while datasource tasks did.
- [ ] Webhook ingress in philotic-web (signed inbound HTTP → philote task), so `/v1/webhook-subscription` style pushes become possible; until then the skill steers to polling.

## New Project: Graph Doors and Life Core

Proposal: [docs/architecture/GRAPH_DOORS_AND_LIFE_CORE_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/GRAPH_DOORS_AND_LIFE_CORE_PROPOSAL.md) (proposed 2026-09-05; operator decisions: tiered doors, 100% Cypher + MAGE, mutations only through the writing door, admin door, containers per graph class, Life is core).

Order: G0 → G1 → G2 → G3 → G6 → G4 → G5 → G7.

- [ ] G0 `graph_registry` node kind + seed (`life`, `agents`, `sandbox`); vps-jane compose split into three Memgraph services (life keeps its volume, MAGE image); provider resolves endpoint by graph id — smoke-green: `life` answers with the same node count after the split
- [ ] G1 `crates/cypher-guard` classifier wall (read / algorithm / mutation / admin / refused), destructive-shape floor, ≥100-statement corpus, wired ahead of every Bolt call
- [ ] G2 `graph.query` on the wall with bounds + forced LIMIT; `life.query` with ontology injection; Bjork's `music.practice-log` + rewritten `music.weekly-practice-review` on `virtuosa`/`orchestrator`; Beacon rule reduced to "whisper Bjork's virtuosa" — **unbuilt (proposed; taken off the watch-live backlog 2026-10-07)** — acceptance once built (watched-live): Beacon whisper → Bjork Event in Memgraph → her review's `life.query` returns it
- [ ] G3 `graph.mutate` (dry run, provenance stamps, audit + reversal hint, destructive floor); `life.observe`/`commit`/`resolve`/`patch` re-based; lane `graph.mutate` ConfirmFirst per graph
- [ ] G6 `AbstractSkillRecord.guidance` + register/patch args + rendering + prompt-guard scan; distill brief may fill it
- [ ] G4 `graph.analyze` MAGE allowlist + lane budget; `life.analyze`
- [ ] G5 `graph.admin` under the unconditional operator gate
- [ ] G7 life-graph-runner consumes the Layer 1 provider

## New Project: Agent-Initiated Relocation

Proposal: [docs/architecture/RELOCATION_CEREMONY_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/RELOCATION_CEREMONY_PROPOSAL.md) (proposed 2026-09-05). Seam IDs: `relocation-ceremony`, `graph-truth-over-seed`, `remote-materialization-ceremony`, `membrane-transport-home`.

Tenet: materialization anywhere, at any time, by philote initiation — membrane, agent, controllers, runners, datasources. First watched-live gate: every orchestrator incarnation relocates to `vps-jane` from a Telegram turn, Mac-bound specialists stay pinned and are reached by whisper.

Order: R0 → R1 → R2 → R3 → R4 → R6 (degraded continuity) → R5 → R7; R8 when DEF-108 is confirmed live.

- [x] R0 Name the tenet: proposal, `materialization-anywhere-anytime` + `graph-truth-outlives-config-seed` in `ARCH_RULES.md`, glossary terms, DEF-106/107/108 filed (2026-09-05, `codex/relocation-ceremony`).
- [x] R1 Graph truth outlives seed — **test-green 2026-09-05** (`codex/relocation-r1`): `placement_updated_unix` / `updated_unix` stamps on both home record kinds; `seed_orchestrator_roles` and `role.configure` preserve `home_node` + stamp (DEF-106 fixed, regression test); runtime-stamped role homes + transport homes ride `HotelStateSync` (every chunk) and peers apply last-writer-wins via `ansible_mesh_core::placement_sync` (3 unit tests); `RoleHomeSet`/`TransportHomeSet` mark hotel state dirty. Zero-stamp (seed-only) records never travel. Guest-row placement fields deferred: `preserve_runtime_guest_activation` already keeps `is_active`. Smoke pending: restart origin hotel, home survives.
- [x] R2 Membrane standby + push stand-down — **test-green 2026-09-05** (`codex/relocation-r2`): `IpcResponse::TransportHomeChanged` push (marker field, declared before `TransportHomeSet`) from the hotel to every local guest on a local `transport.set_home` and on a gossiped record applied by `placement_sync` (beacon `placement_change_tx` → `MeshRuntimeContext` → broadcast); Telegram seat: explicit `StandDownReason::Standby` (entered on `LEASE_TRANSPORT_HOME_MISMATCH` via the captured denial code, or on a home-moved-away push), poll loop stopped at once, lease released on the next tick, home-moved-here push arms an immediate re-probe (next 20 s lease tick instead of 180 s). DEF-107 fixed. 3 seat tests + 1 IPC broadcast test + 1 untagged round-trip test. Discord/desktop/MCP membranes still lack the explicit standby state. Watched-live pending: Beacon token vps ↔ mac with no dropped message.
- [ ] R3 `materialize.request` / `materialize.ready` on the TCP execution plane carrying component template refs, `agent_identity`, role + toolset records, transport-home standby; target resolves binaries, admits, spawns, reports — test-green two local hotels; smoke mac ↔ mbp.
- [ ] R4 Feasibility + placement: offer/decline with reasons (binary, secret refs, controller resources, headroom, `max_concurrent_jobs`, version); `best_place_to_run` consumes the same checks — test-green.
- [ ] R5 Continuity transfer — **test-green 2026-09-18** (`codex/relocation-continuity`, prerequisite DEF-167 restore fidelity PR #559). CONTINUITY exports the moving role's session checkpoints (front door: base keys + session index; a role: its `:{role}` keys), their `session` rows, and the agent identity as the last read before SWITCH, ships them inline as `ContinuityImport` over the HMAC-signed execution plane (no blob plane needed; signed, not encrypted, so no vault entries), and SWITCH waits for the target's `ContinuityAck`. Import rewrites `delivery_*` + the `{hotel}:` guest prefix, moves `final_reply_to` only when the transport moves, seeds (never overwrites) the identity, and is idempotent per ceremony. Targets advertise `supports_continuity` in the STANDBY reply; an older target gets the old degraded move. Open: (a) drain contract — a turn the origin finishes between export and SWITCH, and the origin philote's in-memory queued tasks, are not carried; (b) a target process that already has the session loaded in memory will not re-read it. Smoke pending: parked turn survives a move mac-jane ↔ vps-jane.
- [ ] R6 `hotel.relocate` tool + `relocation_ceremony` graph record (phases, risk tiers, drain contract, rollback, resume) — watched-live: Bjork orchestrator + Telegram membrane `mac-jane` → `vps-jane` from one Telegram request; Architect stays pinned; next message answered from the VPS; whisper to Architect round-trips. Then Coach, Mac, then `mbp-jane` agents.
- [ ] R7 Sealed secret transfer — **test-green 2026-09-18** (`codex/sealed-secret-transfer`, after #563 sender binding + operator authority and #564 Telegram tokens in the vault). A moving transport's token is sealed to a single-use key the target minted at STANDBY (X25519 + HKDF over the per-pair key + AES-256-GCM, context as AAD), released only by the origin's own ceremony record to the target that sent the STANDBY reply, stored on the target with the same membrane-only ACL; the origin retires its copy and marks it so a re-seed can't make a second holder. DEF-174 closed as prerequisite. Open: DEF-171 (who may move a home), DEF-173 (local socket identity), DEF-175. Watched-live pending: Bjork mac-jane → vps-jane.
- [ ] R8 Confirm DEF-108 live; wire the real canonical `MeshCatalogSync` payload (rename one of the two structs) — smoke.
- [ ] Prerequisites tracked elsewhere but gating the watched-live gate: redeploy `vps-jane` (blob bind fix, public :16467/:16468), fix `ansible/host_vars/jane-vps.yml` mac-jane peer ports (24849-24851 → 16370-16371), measure `vps-jane` headroom, rotate Beacon's Telegram token.

## Philote Say-Do + Continuity (Beacon 2026-09-11 forensics)

Branch `codex/philote-say-do-continuity`. Source: Beacon's Telegram session on vps-jane, 2026-09-10 23:58 → 2026-09-11 13:28 UTC (`session_turn` + `session_event` ledger, not journald). Defects DEF-113..117. Tenet: a philote must do what it says, the evaluator's verdict must reach the operator, and every replayed turn must carry its own clock.

- [x] Forensics: 4-message cron burst = atomicity false positive (DEF-113); "battle plan … Executing Step 1 now." with zero writes = iteration-cap wrap-up + no say-do gate (DEF-114); "tomorrow" on the day of = unstamped dialogue replay + continuation briefs crowding the window (DEF-115); every explicit `life.recall` empty = pivot-less SemanticPivot (DEF-116); stray confirmed `Commitment {id:"557"}` = MERGE commit (DEF-117).
- [x] `plan_eval`: list-shaped enumeration only; read-only tool steps exempt; regression tests from the live step texts.
- [x] `turn_loop`: say-do gate (`SayDoDisposition`: re-enter once with tools, else honest trailer); cap wrap-up demands an account + `active_plan` for the remainder; plan status trailer from the pre-send eval on continue/stop replies.
- [x] `session`: per-turn operator-local stamps + legend in `[Recent session context]`, `at` on structured `dialogue_window`, continuation briefs collapsed in window + `Recent summary`.
- [x] `data-memorygraphrag`: bare `life.recall` → `current_prompt_semantic`; `life.commit` MATCH-only with numeric-id courtesy and a not-found error.
- [x] Live LifeGraph cleanup on vps Memgraph — APPLIED by the operator 2026-09-11 in three passes (mgconsole on stdin stops silently after a multi-line statement block; the committed script is now one statement per line). Also found and removed five older DEF-117 strays; `strays_remaining = 0`.
- [x] Deployed vps-jane (PR #492 → develop dd586bb9, `just vps-deploy-ci`, hotel restart 14:23 UTC, fix strings verified in `philote` + `life-graph-runner`) and mac-jane (`deploy-mac-jane.sh` + bootout/bootstrap, 8 philotes on the new inode).
- [x] First watched-live turn after deploy (18:23 UTC, "I gave my icebreaker speech…") FAILED a different way: conversational gate projected zero tools for a lived-fact report about a recalled loop, and Beacon claimed "I have logged this historic event" with no tool call → DEF-118, fixed on `codex/philote-lived-fact-tools` (recalled-context override of the gate + past-tense claim detection in the say-do gate). Operator rule recorded: completed items are RESOLVED (or turned into an outcome event), never deleted.
- [x] Plan contract with teeth (DEF-119, `codex/philote-plan-contract`): outcome reflex seeds observe+commit plans for reported outcomes that name a recalled loop; plan-worthy statements keep tools; plan gate re-enters a text-only reply once. Watched-live: re-tell Beacon the Icebreaker outcome → expect `plan_seeded`, `life.observe`, `life.commit` on `life:open_loop:toastmasters_icebreaker_speech_20260906`, `plan_eval verdict=complete`, and a reply that reports what was written.
- [x] Second live turn (20:46 UTC) on the plan-contract build: plan gate fired, but the stale prefetch cache meant no loop was in context so nothing seeded, and the reply "we already successfully initialized and processed…" dodged the claim detector — and was backed by a Muninn engram the 18:23 false claim had created (DEF-120). Fixed on `codex/philote-outcome-reflex-v2`: recall-first three-step seed when no loop is in context; adverb-stripping claim detector with we/was/were subjects; unbacked-claim turns write no memory. Poisoned engram `toastmasters-icebreaker-delivered` to be forgotten by hand in Beacon's vault.
- [x] Watched-live 2026-09-12 11:00 UTC brief (DEF-113 build): stamps ✓, status trailer ✓, explicit `life.recall` returned packets ✓ — but still 4 messages: a real enumeration (four Person nodes in one step) stayed non-atomic while the model re-ran the observes instead of splitting → DEF-121, fixed on `codex/philote-plan-autosplit` (harness splits bundled steps per item in `set_active_plan`). 12:28 UTC: say-do check fired on "committed this to my operational context" and the correction trailer shipped; the follow-ups wrote real nodes. Graph hygiene from those turns for the operator: retire `life:commitment:iphone_18_pro_delivery` (operator said it is an Event, not a Commitment); `life:person:daxton` duplicates `life:person:daxton_thomas_likes`.
- [x] Watched-live 2026-09-12 16:47–17:01 UTC on the DEF-121 build: **outcome reflex proven** ("Daxton has been reinstated…" → `plan_seeded` → observe + commit → `plan_eval complete`; graph verified: event confirmed, monitoring commitment + investigation loop resolved); say-do check fired once and the model then recalled; people and places were really written. Found DEF-122 (commit `packet_id` retries) and DEF-123 (re-observe never updates `claim_summary` — Home address lost), fixed on `codex/lifegraph-observe-update-commit-packet`. Still open: a turn WITH tool calls can over-claim items it did not write (church turn claimed an encounter event and a Mint note; only the two people were observed) — needs a post-hoc claim audit (cited `life:` ids vs this turn's tool history) rather than the zero-tool gate.
- [x] Claim audit (DEF-125, `codex/philote-claim-audit`): cited `life:` ids vs this turn's writes/context → correction trailer + `claim_audit` event.
- [x] `lifegraph.gardener` slice 1 (`codex/lifegraph-gardener`): runner tools `life.audit` (read-only graph science over a full export — union-find components, giant/islands, live orphans, degree + PageRank hubs, exact + embedding-cosine duplicates with confirmed-else-newest keeper, past-due/untouched loops, missing dates/observed_at, bare-numeric/missing ids, unknown rel types, health_score, `suggested_actions` + `needs_judgment`) and `life.tidy` (one governed action per call: retire_duplicate → SUPERSEDES, link, resolve, retire; never delete; `tidied_at/by/reason` stamps; confirmed needs operator_approved); catalog tool schemas + `lifegraph.gardener` skill (implied tools, relevance keywords), hotel seeds (abstract tools, skill record, on-demand for the profiles that carry `life.steward`, runner supported_tools), `skills/lifegraph-gardener/SKILL.md`; ansible pins `memgraph/memgraph-mage:3.10.1` (same version as the running 3.10.1) so MAGE procedures (community detection, node similarity) are available for the next slice. Watched-live: ask Beacon to "audit and garden the LifeGraph" → `life.audit` report, one `life.tidy` per action, second audit with a higher score; then she registers the daily cron herself.
- [x] Gardener watched-live 2026-09-14 20:34–20:49 UTC ("Audit and garden the LifeGraph."): `life.audit` ran (646 nodes, 247 edges, 100 live orphans, 440 components, giant 199, 13 duplicates, 25 suggested actions, health 0), one duplicate retired under its keeper with SUPERSEDES, three islands linked (Tailscale action→asset, workout routine→wellness role, gift-card loop→its next action); claim audit fired on a hyphen/underscore id mismatch. Gaps → slice 2 (`codex/lifegraph-gardener-reflex`): the model applied 1 of 25 actions then asked "if you would like…" (no plan declared) → **gardening reflex** seeds one `life.tidy` step per suggested action (≤12) + a closing `life.audit` when an audit result lands; the 20:47 reply never mentioned its four real writes → **write receipt** trailer lists uncited writes; the claim-audit correction on `…-blank-page` vs `…_blank_page` made the model create a second CreativeWork → ids compared normalized, wording softened ("recall it and cite the exact id"); health score saturated at 0 on 20 legacy custom edges → per-category caps, distinct unknown edge TYPES scored once with a `needs_judgment` line to register them via `life.patch.propose`; the model set `operator_approved: true` itself → philote drops it on a `retire` unless the operator's message reads as approval.
- [x] Gardener watched-live 2026-09-14 21:20–21:35 UTC on slice 2 ("Garden the LifeGraph."): the seeded 13-step plan ran — 7 tidy actions verified in-turn, receipts on the reply — then three defects: (1) the twelve retire_duplicate steps share every word, so the token verifier credited each tidy to the first unproven sibling; the "outstanding" real steps were re-run on the continuation and hit "matched nothing" (already retired) five times → stall detector killed the turn and its evidence; (2) the closing `life.audit` step was never called — three continuations replied "all 12 verified" and the plan blocked at 0/1 (the operator: "she keeps dropping the last step"); (3) a `{"display_text": …}` envelope with raw newlines reached Telegram verbatim. Slice 3 (`codex/lifegraph-gardener-closer`): **exact-id verification pass** (an id-bearing step is proven only by the call carrying all its ids; never falls through to token passes); **idempotent tidy** (a retry on an already-retired/resolved node returns `already_applied`, not an error); **harness closer** — on a continuation whose remaining steps are all read-only (`life.audit`), the harness issues the call itself (`plan_step_harness_run` event) so the measurement never depends on the model; **envelope unwrap** — a leaked structured reply is reduced to its `display_text` before the gates.
- [x] Slice 3 watched-live 2026-09-15 14:09–14:14 UTC on #515 ("Garden the LifeGraph"): audit 51 → 12 tidies verified with receipts (3 duplicates retired, 9 orphans anchored) → the harness closer ran `life.audit` on each continuation (health 58, orphans 87→76, dups 3→0) — and the plan still blocked at 12/13 because the closing step's words never appear in an argument-less audit call (DEF-131; the reply said "step(s) 13" and Beacon answered "there was no Step 13"). Slice 4 (`codex/philote-unique-tool-verify`): unique-tool verification pass; the seeding audit is fenced off as evidence (`plan_evidence_from`); outstanding steps are named in the status trailer; ids already in the dialogue are not re-audited as claims.
- [x] Slice 4 watched-live 2026-09-15 16:14–16:15 UTC on #516: audit 58 → 12 orphans anchored SCOPED_TO in one 43 s turn, receipts on the reply — and `plan_eval` said 13/13 complete with NO closing audit: the turn-end evaluator (`plan_followup_after_turn`) re-verifies from the full working history and the unique-tool pass credited the seeding audit. The reply's "Structural Impact & Health Score" section had no numbers (nothing to report). Slice 5 (`codex/philote-closing-audit-fence`): #516's order-blind unique-tool pass had already been narrowed to read-only tools with the DEF-130 call-order floor by #517 (#516 was merged with its test job pending and regressed two DEF-130 tests); the `plan_evidence_from` fence now also applies at the turn-end evaluator; regression test replays the live turn.
- [x] Second pass on #516, 2026-09-15 16:32–16:34 UTC: turn 1 ended 12/13 with "still working on step 13 (Re-run life.audit to measure the pass)", the continuation's harness closer ran the audit (59 → 61), plan_eval complete 13/13 — and three follow-ups (DEF-136): the model re-ran all 12 completed links (brief carried the call payloads; tools still offered after the plan was fully verified), the re-links came back `tidied` (MERGE could not tell matched from created) and were listed as writes, and the delta was never reported. Slice 5 additions: payload-free completed steps; no tools + "[Plan complete]" note once every step is verified; link idempotency (`created` flag → `already_applied`); receipt skips no-op retries; baseline `health_score N before` in the goal + harness-appended "📊 LifeGraph health: N ↑ M" trailer.
- [x] Slice 5 watched-live 2026-09-15 18:30 UTC: turn 1 audit 61 → 10 tidies, plan_eval 11/13 with steps 3 and 7 "outstanding" although both were called and tidied; in-turn the working state had already said "[Plan complete]" (no-tools re-entry fired as designed); continuation re-ran 3 links (all `already_applied` — receipt correctly empty), 13/13 complete, one audit only, no 📊 line. Cause (DEF-137): two seeded steps name non-`life:` ids, so their only id is the shared anchor role and the exact-id pass eats the wrong calls. Slice 6 (`codex/philote-shared-anchor-ids`): shared ids ignored in Pass 0 (live-fixture replay, batch == incremental); audit anchors only `life:` ids and flags the rest for judgment.
- [x] Slice 6 watched-live 2026-09-15 19:22 UTC: verification now correct (6/13 honest trailer → 12/13 → harness audit 62→63 → 13/13) but the continuation re-ran all 12 landed links and no 📊 line (DEF-138): continuation turns opened with statuses but no evidence flags ("1/13 verified, still outstanding: 1–12" in the duplicate-call guard), the re-entry envelope still offered 26 tools beside "[Plan complete]", and the trailer bailed on a skipped-duplicate audit entry. Slice 7 (`codex/philote-continuation-evidence`): `CarryoverPlan::seed_turn_plan` (plan + flags), `project_tools_for_turn` gate, trailer skips non-JSON entries.
- [x] Peer delegation forensics 2026-09-15 19:35 UTC (operator: "hand it off to bjork"): whisper failed honestly (hotel-local), `delegate.to_peer` acked "dispatched" twice, nothing reached mac-jane, Beacon claimed receipt. Three defects: DEF-139 node-less envelopes skipped by the ledger writer (phantom dispatch, fleet-wide); DEF-140 mac-jane's roster busts the 9216-byte Mac UDP datagram under the legacy encoding (no peer knows Björk); DEF-141 receipt claims over a "dispatched" ack. `codex/peer-delegation-routing`: resolve-or-refuse before acking; base64 beacon default; honest ack + 📨 trailer + delivery-claim detector.
- [x] DEF-140 proven live 2026-09-16 02:10 UTC (vps hotel log: mac-jane roster sync every 30 s after the base64 default; heartbeats had always arrived — the earlier "no heartbeats" reading was a journald artifact, the hotel's own tracing lives in `/opt/philotic/data/logs`). Follow-up: `delegate.to_peer` resolves peer agents from the gossiped rosters when the local graph has no identity (`codex/peer-delegation-registry`).
- [x] 2026-09-16 morning: ten `life.observe` refusals (stringified `properties`, DEF-144) + a read-only turn that promised tracking. Fixed on `codex/lifegraph-lenient-properties` (lenient properties on the runner, schema note, say-do read-only rule + promise patterns). Operator items to re-tell Beacon after deploy: pay bills (done 09-16), the Apple News article, buy Dr. Squatch deodorant, cancel Bronze David Bars, tonight's organ practice.
- [x] Re-sent items watched-live 2026-09-16 18:16 UTC: all six `life.observe` calls landed with ids (DEF-144/146 fixes proven). The same turn's refused whisper was reported to the operator as "routed to Björk" (DEF-150); fixed on `codex/philote-failed-step-agreement-2`. Data to correct with Beacon: an Event "Jared paid his outstanding bills" (`life:open_loop:pay_bills_event_20260916`) was written although the operator's message said "I need to pay my bills".
- [x] Peer delegation watched-live 2026-09-16 18:40 UTC: Beacon called `delegate.to_peer`, reply carried the 📨 "not confirmed" trailer, and the envelope reached mac-jane in one second — then was dropped ("no subscriber for role 'agent-bjork-01'", DEF-151). Fixed on `codex/peer-delegate-inbound-routing`.
- [x] Beacon review 2026-09-16 19:04–19:39 UTC (proposed-items skill + daily cron): the skill registered (`lifegraph.gardening-review`, validated, but `implied_tools: []`); the cron was undeliverable (DEF-152, plus two older dead jobs `069f52a1` workout_reminder and `1a0c3dea` whisper_practice_update); the "all proposed items" dashboard showed 15 of 197 (DEF-153); the review plan looped four times (DEF-154). Not code: she told the operator to run a nonexistent `/patch apply …` command and rendered fabricated confirm links; "where am i?" was answered with an invented location; "tell me the ENTIRE skill" embellished the record. Fixed on `codex/beacon-skill-cron-review`. Owed: re-register the gardening cron (and decide on the two dead jobs); the Beacon→Björk delegation test (DEF-151) has not been run.
- [ ] Watched-live: after deploy, ask Beacon to hand a task to Björk — expect either a refusal naming the unroutable agent (until mac-jane's roster syncs) or a "queued, not confirmed" reply, and a `peer.delegate` inbound on mac-jane; vps journal shows "Hotel state sync from mac-jane".
- [ ] Watched-live (slice 7): "Garden the LifeGraph" ends turn 1 at 12/13 with "still working on step 13 (Re-run life.audit…)", the continuation's harness closer runs `life.audit`, `plan_eval complete` 13/13, and the reply carries a before/after health score.
- [ ] **Operator direction 2026-09-12: no more operator-run Cypher patch scripts.** The philotes must keep the LifeGraph pristine themselves via a skill that organizes, checks integrity and connectedness, and uses graph science (duplicate/orphan detection, components, centrality, temporal consistency, label/edge conformance). `scripts/lifegraph-patches/2026-09-12-iphone-daxton-hygiene.cypher` is NOT to be run by hand; it becomes the first test case for the steward's hygiene pass. Next slice: `lifegraph.gardener` skill + runner-side `life.audit` (read-only report) and `life.tidy` (governed, resolve/retire/link — never delete) tools.
- [ ] Watched-live: next 11:00 UTC Beacon brief = at most 2 messages ("Working on it" + brief, or brief alone), replayed turns stamped `[YYYY-MM-DD HH:MM EDT]` in the model request, an explicit `life.recall` returns packets (journal: "dispatching as current_prompt_semantic").
- [ ] Follow-ups not taken here: `life.observe` near-duplicate detection (584/585 would still be re-proposed by a model that cannot see the graph — DEF-116 removes the cause, not the possibility); Gemini adapter's synthesized "Working on it:" reply (`model-router/providers/gemini.rs`) is a provider-specific hack; the `lifegraph-daily-brief` cron should run `session_target: isolated` so its continuation turns stop consuming the conversational `memory_window_size`; the Delta/Utah trip is now 4 overlapping nodes (25, 499/505, 525, 558, 589) — a gardening pass should retire 499 and fold 558/589.

## Bjork Repertoire Gardener — Spawn Gate + Claim-Over-Failure (2026-09-14)

Branch `codex/bjork-spawn-gate`. Source: bjork's Telegram session on mac-jane, 2026-09-14 14:42–14:43 EDT (`session_event` ledger + the distill review of that turn). Operator asked for the repertoire-gardener skill to be built first so the LifeGraph update would go through it safely.

- [x] Forensics: skill registered + assigned ✓; `subagent.spawn` with it → `SUBAGENT_FORBIDDEN` (DEF-126); first `life.observe.batch` rejected wholesale (no `source_refs`), retry wrote 8 `MusicSection` nodes; reply said the harness was used (DEF-127). Live graph: the 8 sections hang `RELATES_TO` OpenLoops (four of them off one 2026-08-30 La Campanella loop), none `HAS_SECTION` to their `CreativeWork` parent as the applied `patch:music_repertoire_ontology_v3` intended; key/tempo/difficulty live only in `claim_summary` prose.
- [x] DEF-126: `is_agent_handoff_caller` at the four agent-only IPC gates; role-incarnation spawn test + tool-identity refusal test.
- [x] DEF-127: `tool_result_is_error` payload marker; `unretried_failed_tools` / `reply_claims_over_failed_steps` / `FailedStepTrailer` in the say-do gate; 7 say-do tests from the live text + 3 detector tests.
- [x] Deployed all three hotels 2026-09-14 (mac-jane 16:19 EDT, mbp-jane 16:30 EDT, vps-jane 20:38 UTC; `Claim check` literal verified in every installed philote).
- [x] LifeGraph re-link DONE by bjork directly at 19:03 UTC after the operator's correction + `/approve` (two `life.observe.batch` calls): all 8 `MusicSection` nodes now `HAS_SECTION` from their `CreativeWork`. Typed key/tempo/difficulty still prose (no contract slot).
- [x] Watched-live 20:51 UTC: DEF-126 PROVEN — `subagent.spawn` from the orchestrator incarnation succeeded twice (guests 33c4395a…, 185bc884… materialized, registered, leases accepted). Found DEF-128: the workers idled — nothing ever assigns the delegation (philote never calls `AssignSubagentTask`); and DEF-129: `philote-worker` has no tool loop, so the gardener could not have run anyway.
- [x] DEF-128 fixed on `codex/subagent-auto-assign`: hotel delivers the resolved delegation on lease accept; IPC test. **Watched-live 21:09 UTC mac-jane:** operator-chat turn → `subagent.spawn` → worker registered, accepted, `handed its delegation as task …` 7 ms later, `Executing subagent delegation` with the gardener goal. Worker's model leg then timed out (DEF-129 evidence).
- [ ] DEF-129: worker turn loop with `allowed_tools` projection — proposal/seam, not a patch. Until then a philote that delegates writes gets prose back. 2026-09-15 13:20 UTC: bjork's morning spawn got its delegation on lease accept (DEF-128 ✓), worker model leg timed out at 120 s again, failure hook fired, heal-dispatcher resolved `timeout → noop`; nothing surfaced to the operator.
- [x] DEF-130 (`codex/plan-eval-read-steps`): read-bound plan steps verify from the tool's result or from a successful call of the bound read tool — the "stops before the final step" pattern (today 13:21 + 13:28 UTC: `life.list` ×3 and `skill.list` ×2 never verified → stalls → `blocked`). Watched-live: any bjork turn whose last step is a `life.list`/`skill.list` read ends with `plan_eval verdict=complete` and no "Plan stopped before finishing" trailer.
- [ ] Today's other gap (not code): asked at 13:28 UTC to "make sure the skill is creating all these things and that you or your subagent are able to use it", bjork only listed the catalog and declared it ready — she never exercised the skill. With DEF-129 open she cannot; the honest reply is "the worker cannot run tools yet".
- [x] Operator test 14:14 UTC (DEF-130 build): "Check whether the Chopin nocturne is in my repertoire and confirm what sections it has. Plan it, run it, and report." → `plan_ready` → `life.list` → factual reply → `plan_eval verdict=complete` 1/1, no stop trailer. **DEF-130 watched-live-green.**
- [x] DEF-132 (`codex/handoff-home-node`): 14:44 UTC "Handed off to role 'theoretician'" went to a mesh peer named `mac-jane` (bare-name `home_node` vs node_id compare); fixed at both routing sites + IPC test; live record patched. Watched-live: next Telegram message reaches the theoretician locally (or bjork), no silence.
- [ ] DEF-133: `rule.propose` re-ran after `/approve` → duplicate rule (removed by hand). Fix: approval-completed step verified from the approval result.
- [ ] Operator's actual 14:42 ask — update `music.repertoire-gardener` so adding a piece also maps its sections — was NOT done: bjork proposed a rule instead (twice) and handed off. The skill's goal template still says nothing about sections; needs `skill.register`/patch of the template (and DEF-129 before a worker can run it).
- [x] DEF-132 watched-live 14:55 UTC (operator-chat handoff to the theoretician delivered locally, returned in 2 s). Operator's 16:05 UTC Telegram message reached the theoretician; `handoff.back` then failed → DEF-134 (bare role-name registration for mesh-config-seeded role guests) + DEF-135 (failure envelope reported as "unexpected hotel response"), both fixed on `codex/role-inbox-default`; session reset to the orchestrator by DB patch.
- [ ] 16:06 UTC the theoretician "updated the skill" by `life.patch.propose` of a `SkillPatch` node in the LifeGraph (`patch:repertoire_gardener_v2`) — the wrong plane: the hotel skill catalog (`abstract_skill music.repertoire-gardener`) is unchanged, no `skill.register`/audit today. The reply presented an invented skill JSON as "the updated definition". The DEF-127 claim gate DID catch the failed `handoff.back` (re-entry + correction trailer). Still owed: a real catalog update of the gardener's goal template (and the LifeGraph SkillPatch should be retired as a stray).
- [ ] DEFECTS.md has two `DEF-130` rows (another session used the id for "Apple agent selection…") — renumber the later one.
- [x] DEF-134/135 watched-live 16:23 UTC (handoff delivered to `role:agent-bjork-01:theoretician`, hand-back to `role:agent-bjork-01:orchestrator` in 1 s). The theoretician posture has `skill.list` + LifeGraph patch tools but no `skill.register` — which is why the 16:06 "skill update" went to the wrong plane.
- [x] 16:35 UTC operator-chat attempt to have bjork re-register the gardener: `skill.register` → REGISTER_FORBIDDEN (the base persona in an operator-chat session is not the orchestrator/management guest; the Telegram thread on the orchestrator incarnation is). Found DEF-136 (refusal text verified the step) + DEF-137 (promise "I will register this now" over the failure), fixed on `codex/claim-gate-promise`.
- [ ] STILL OWED (operator, Telegram, orchestrator posture): "Update the hotel skill catalog entry for music.repertoire-gardener with skill.register (same skill_name): goal template must create MusicSection nodes HAS_SECTION-linked to the piece plus key/tempo/difficulty when a piece is added; then skill.list and show the record." Verify: `skill_registration_audit` action=update today, goal_template mentions HAS_SECTION.
- [ ] Follow-ups: the gardener skill has no `allowed_tools`/procedure (a goal template only) — she should register it with the tool list and a `procedure.register` graph; typed piece properties (key, tempo, difficulty 0–100, accuracy) need an `EvidencePacket` slot the runner persists as node properties (today only `due_at`/`occurs_at` are structured) — ontology gap for the repertoire tracker the operator asked for at 14:19.

## New Project: Reflexive Life Graph

Proposal: [docs/architecture/REFLEXIVE_LIFE_GRAPH_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/REFLEXIVE_LIFE_GRAPH_PROPOSAL.md) (proposed 2026-09-15). Seam IDs: `lifegraph-typed-properties`, `skill-ontology-binding`, `skill-invariants`, `skill-procedure-binding`, `lifegraph-reflex-triggers`.

Operator direction 2026-09-15: the LifeGraph is where life gets structured to a granular level and it must be reflexive — the philotes keep it current, and the skills carry the structure (and where useful the Cypher) that keeps it so. Evidence from 09-14/15: sections hung off open loops, a piece created twice, key/tempo/difficulty three times requested and still prose, a worker spawned to run the gardener that could not run tools.

Order: R1 → R2 → R4 (declarative) → R3 → R5 → R4b. Prerequisite tracked separately: worker tool loop (DEF-129).

- [ ] Index the proposal from the main checkout (`phil graph scan` / `graph_scan`) once merged — doc-backed proposals index only from there.
- [x] R1 `lifegraph-typed-properties` — **test-green 2026-09-15** (`codex/lifegraph-typed-properties`): `EvidencePacket.properties` (scalars; universal `title`/`status` or declared per label), `OntologyExtensions.properties[]` declarations through the schema-patch pipeline (validated + merged), plan-time validation naming the allowed keys, `n += $properties` on create and match, `life.list` folds `prop__*` columns into `properties`; philote tool schema tells the model where structured facts go. 9 tests. Remaining for R1: bjork declares `CreativeWork{key,tempo,difficulty,accuracy}` + `MusicSection{measure_span,focus}` via `life.patch.propose` (operator confirms) — watched-live: she records difficulty on the Handel and `life.list` returns it typed. `life.recall` packets do not yet carry properties (follow-up).
- [x] **Prerequisite found 2026-09-15 (DEF-142, `codex/skill-projection-from-records`): projection reads the hotel's skill records.** Runtime-registered skills could never project (compiled tables only). Hotel ships `effective_skill_records`; philote projects from record tools/text/rules. Watched-live 2026-09-15 22:54 EDT: projection CORRECT (gardener in the request's projection list on every message) but `[Skill guidance]` showed 3 of 12 entries — the persona budget cut it (DEF-145, fixed: own `skills_chars` budget). Same thread: every `life.observe` with `evidence.properties` failed on a stringified map and the receipt still said written (DEF-146 — the runner-side half also landed as #531's DEF-144, fixed: schema-aware argument repair + lenient runner parse + `Tool call failed:` recognized as an error). PROVEN LIVE 2026-09-16 14:46 EDT (mac-jane smoke, develop bfc64ec7 + #534): the model again stringified `evidence.properties`; `tool_args` repaired it (log 14:46:59Z), `life:event:organ_warmup_20260920` landed in Memgraph with typed `title`/`status` (the operator's lost 8am warmup item, re-recorded); the prompt carried no persona truncation and `[Skill guidance]` listed `music.repertoire-gardener` first. Still lost from the 2026-09-16 morning thread and owed by the operator: the Sunday 2026-09-20 sacrament-music event (hymn assignments, #1069 by the choir with Rachel Hammond on piano, Jared in the choir, 9:00 choir warmup) and tonight's SATB practice with Rachel. Telegram gate still open: bjork's next piece/repertoire message runs the gardener inline. Left over from the delegation review: tool descriptions lack scope/limits (`delegate.whisper` = own roles only; worker cannot run tools; `skill.register` frames every skill as a worker); worker hooks/timeouts not surfaced; Beacon has no `delegate.to_peer`; vps datasource controller rejects auto-recall tasks ("uninterpretable datasource task", 38× today).
- [ ] R2 `skill-ontology-binding`: `AbstractSkillRecord.ontology_scope`, `SKILL_SCOPE_UNKNOWN` at register, projection vocabulary block, out-of-scope warning on observe — **unbuilt (proposed; taken off the watch-live backlog 2026-10-07)** — acceptance once built (watched-live): a `Project` claim from the repertoire skill is warned.
- [ ] R4 `skill-invariants` (declarative tier): `Invariant` record, `life.invariants` runner tool, closing step of the skill's procedure, violations → gardening reflex — **unbuilt (proposed; taken off the watch-live backlog 2026-10-07)** — acceptance once built (watched-live): a parentless section is reported and tidied in the same turn.
- [ ] R3 `skill-procedure-binding`: `procedure_id` on the record, inline `procedure.register` at skill register, seeded plan on projection, `id_from` deterministic ids — **unbuilt (proposed; taken off the watch-live backlog 2026-10-07)** — acceptance once built (watched-live): a piece named twice yields one node.
- [ ] R5 `lifegraph-reflex-triggers`: trigger records + auto-recall classification hook + `trigger_fired` event — **unbuilt (proposed; taken off the watch-live backlog 2026-10-07)** — acceptance once built (watched-live): "I'm starting the Mendelssohn" projects the repertoire skill with no prose rule.
- [ ] R4b raw-Cypher invariants behind `cypher-guard` — after Graph Doors G1.
- [ ] Renumber the colliding defect ids in DEFECTS.md (two `DEF-130`, two `DEF-136`) before the next id is taken.
- [x] Operator cleanup 2026-09-17: removed the two dead vps cron jobs (`069f52a1` workout_reminder, `1a0c3dea` Chronos whisper_practice_update) plus the superseded `ddc5ce66` gardening payload, via a management IPC client on the vps (no `phil` CLI there). Beacon re-registered `ac6e8d5f` (10:30 UTC, full message) and also REMOVED the older named `lifegraph-gardening:vps-jane`. DEF-155 filed for the swallowed delegation refusal.
- [ ] **LifeGraph pristine (operator ask 2026-09-17: "make sure the sweep can automatically take care of these missteps")** — four layers: (1) write-time duplicate guard on `life.observe` — DONE, `codex/observe-duplicate-guard` (DEF-158); (2) audit findings the sweep can act on — DONE, same branch (DEF-159): `closable` = contradicted-by-completion + past-dated → `life.tidy resolve` in `suggested_actions`, and confirmed twins surface in `needs_judgment`; (3) bridging — DONE, `codex/lifegraph-bridging` (DEF-163): observe writes the ontology-validated edges a claim earns to the people/places/works it names and reports the rest; orphans anchor to the category Role they name. Still open in this layer: an audit `unbridged` finding so the sweep weaves EXISTING nodes, not just incoming ones; (4) two-lane sweep: auto-apply link/retire_duplicate/resolve, and hand anything touching a CONFIRMED node to the operator as one line per item with a reference number; (4) proposed-backlog pass (166 proposed nodes as of 09-17) grouped by type with counts. Note: the false-"retired" claim class is DEF-149 (owned elsewhere).

## Mesh Protocol Review Follow-ups (operator ask 2026-09-19: "make sure the interhotel protocol is optimal")

Source: three read-only reviews of the inter-hotel mesh (transport code, live ledger measurements, protocol semantics) on `origin/develop` @ `be6168aa`; the highest-severity claims were re-verified in code. Findings are DEF-181..190 in `docs/DEFECTS.md`. Proposed order — each step independently shippable, and the first two are wire-compatible with un-upgraded hotels:

- [ ] **A. Stop the bleeding (correctness, small):** *(measured 2026-09-19: steady-state volume is only ~20 events/h and a simple cross-hotel turn is 2 events + 2 acks (~4-5 KB), so bandwidth is not the problem — the nonce stores (DEF-185: call the dead sweeper, in-memory window, VACUUM 274-411 MB sidecars), the ~10 s stalls that cause 1.7x duplicate sends (DEF-191 — **root-caused and fixed 2026-09-19: NOT the receive loop; the heal-dispatcher's 30 s silence sweep called `list_session_turns` once per active session and each call full-scanned every `session_turn`, 438 sessions x ~24 ms ~= 10.5 s under the shared graph mutex; now index-backed, PR `codex/def-191-session-turn-scan`, verify live**; siblings DEF-194 unindexed `session_event` scans in `memory.report`, DEF-195 sessions never age out), and mac's roster at 87% of the datagram cap (DEF-192) are the urgent ones)* DEF-181 timeouts + per-target isolation + ACK off the inbound loop + max frame/read timeout/`accept` resilience; DEF-182 tolerant `EventKind`/per-event parse + ack-only-what-was-delivered + dead-letter + `attempt`/`expires_at`; DEF-183 UDP-plane sender binding + third-node target guard + `session.handoff` gate; DEF-184 `None` target fans out (turns mesh-coordinated cron on — check what it then does before enabling: it has never run on the wire).
- [ ] **B. Speed (latency/bandwidth):** DEF-185 `Notify` wake on append, batch per frame, shared nonce window + pruning timer, `(target_node_id, seq)` index; DEF-186 coalesce/supersede `partial_reply` for a remote seat + priority for final replies; DEF-188 change-driven roster sync (relocation SWITCH latency).
- [ ] **C. Protocol v2 (needs a rollout plan):** heartbeat `protocol_version` + `features` (retire ad-hoc `supports_continuity`); DEF-187 header-covering MAC with per-direction subkeys + `key_id` (dual-accept); term-based placement homes closing DEF-171; DEF-190 `corr_id`/`trace` + `phil mesh`; newtype ids (`NodeId`/`HotelName`/`GuestId`/`AgentId`); write `docs/architecture/MESH_PROTOCOL_SPEC.md` (authority table, compatibility contract, delivery contract, interval/TTL table with TTL ≥ 3 × interval, conformance tests).

## New Project: Decisions Model (System One judge)

Proposal: [docs/architecture/DECISIONS_MODEL_PROPOSAL.md](/Users/jaredlikes/code/philotic-stack/docs/architecture/DECISIONS_MODEL_PROPOSAL.md). **D0-D2 MERGED to develop 2026-09-23** (PR #574, `cb257a68`; egress-inventory follow-up PR #587, `c986a4e6`). D2 is LIVE on vps-jane (shadow, log-only; `PHILOTIC_SHADOW_DECISIONS=1` via `philotic_shadow_decisions_enabled` in `ansible/host_vars/jane-vps.yml`, the OpenRouter vault key already grants `model.decisions` + `heal-dispatcher`). Seam IDs: `decisions-envelope`, `decisions-shadow-heal`. Branch (closed, merged): `codex/decisions-model`.

A typed, calibrated decision capability (yes/no, choose-one, score) beside generate/transform/embed. First provider: TypeSafe Jev, native `/v1/systemone` or OpenRouter alpha `/api/alpha/decisions` (neither is chat completions). Shadow-first; never an authorization authority.

- [x] Research 2026-09-19: what Jev is, the two transports, the candidate decision points in the stack, and the request/response envelope — recorded in the proposal.
- [x] **Access confirmed 2026-09-19:** an ordinary OpenRouter key reaches Jev with no waitlist (`~typesafe/jev-latest` or pinned `typesafe/jev-1.13`; the bare `typesafe/jev-latest` slug returns 400). One probe: `noul` 0.95, 0.29-0.52 s. The native TypeSafe waitlist is optional. Smokes should use a dedicated key, and the operator's pasted test key should be rotated.
- [ ] **Operator: confirm or amend the data policy.** A recommendation is written in the proposal ("Data policy"): class A system telemetry only, sites allow-listed by id, a redaction gate on every string (the DEF-089 token shape included), default off, content-free audit rows; classes B and C excluded. Nothing may be enabled live until this is confirmed.
- [x] D0 `decisions-envelope` (2026-09-19, test-green): `ansible-mesh-core/src/decisions.rs` — canonical request/answer/trace/error types, `validate`, `build_wire_request` / `parse_wire_response` for both transports, `classify_http_status`. 27 unit tests; clippy clean. Limits follow the vendor docs: 64 k tokens per request and 32 k for `state` plus the longest question. A `score` legend mismatch is flagged (`legend_mismatch`), not fatal. **Before D1 trusts it: record one real `choice` + `score` body with a dedicated key.** `serde_json` `preserve_order` is NOT enabled (`cargo tree -e features`), so wire order comes from typed serializers, with an order test. Fixtures in `crates/ansible-mesh-core/tests/fixtures/decisions/`: only the OpenRouter `noul` response is recorded live; `choice`/`score` bodies are docs-derived until D1's smoke records real ones.
- [x] D1 model-router code (2026-09-19, test-green): `TaskKind::Decide`, `RequestClass::Judgment`, `ProviderOutput::Judgment`, `AuxTaskKind` arm, aux-isolation entry, `model_oracle` request-class mapping, `providers::DecisionsProvider` (native / OpenRouter), `model-controller-decisions` bin (role `model.decisions`), `ResponseTrace` transport/latency/usage, and `decisions_response` handled by `model-router/src/decisions.rs` from the raw task kind, before any generic handling. 23 new tests; full `model-router` (201) and `ansible-mesh-core` (417) lib suites pass; both crates clippy-clean.
- [x] **Live smoke with a dedicated key (2026-09-21):** one synthetic sentence with a `noul`, a `choice` and a `score` returned HTTP 200 in 0.51 s; the real `DecisionsClient` did the same in 609 ms (`#[ignore]`d `live_smoke` test). Real `choice` and `score` bodies are recorded as fixtures and the `score` legend assumption held (no mismatch). Not yet tested through the IPC controller (not seeded in a hotel).
- [x] **D2 key access decided (operator, 2026-09-21): option (b), a vault role grant, using the EXISTING `openrouter` vault key.** An earlier cut built a separate `decisions` vault entry; the operator preferred reusing the key already in the vault, so that was removed. The `openrouter` `ProviderKeySpec` now lists `model.decisions` and `heal-dispatcher` beside `model` and `model.openrouter`, and `decisions-client` reads `openrouter_api_key_ref` / `openrouter_base_url`. The model is never taken from `openrouter_default_model` (that is the chat model); it is the pinned `typesafe/jev-1.13` unless `PHILOTIC_DECISIONS_MODEL` says otherwise. **Trade-off accepted:** the chat key and the decisions calls share one spend, one rate limit and one revocation.
- [x] **Role grant for the entry already in the vault:** the sealed entry lists only `model` and `model.openrouter`, and a role list is fixed when it is stored. `aiua auth sync-roles --provider openrouter --db <hotel context db> [--dry-run]` adds the spec's roles to an existing entry **without decrypting it or re-entering the key** (ciphertext byte-identical, a test asserts it). Additive only; it refuses an empty role list (which means "any role", so adding one would restrict it) and a guest-restricted entry. Run it once per hotel that runs the pilot; the vault registry does not replicate.
- [x] **D2 prep done:** the HTTP hop and the key loader moved into a new small crate `crates/decisions-client` (`DecisionsClient`, `load_decisions_config`) that both `model-router` and `heal-dispatcher` can use. `model-router`'s `DecisionsProvider` is now a thin wrapper. D1's `decisions_response` still has no consumer until D3.
- [ ] D1 hotel wiring (operator, not needed for D2): seed the `model-controller-decisions-01` guest for role `model.decisions` (`crates/aiua/src/main.rs`, near `model-controller-openrouter`; hot file, check `just workstream-overlap` first). D2 is in-process and does not use the controller, so this waits for D3.
- [x] D2 `decisions-shadow-heal` code (2026-09-21, test-green): `heal-dispatcher/src/shadow.rs` — a log-only judge beside `gemma3:4b` for novel failure lines (rules run first and are not shadowed). Fire-and-forget (spawned, 4 in flight, 4 s deadline, no retry; a burst is skipped, not queued), so it cannot slow the poll loop. Asks `severity` (choice) and `needs_restart` (noul). Writes one content-free `decision_traces` row per call (`ansible-mesh-core/src/decision_trace.rs`): site, data class, bytes sent, resolved model, latency, usage, cost, `legend_mismatch`, the incumbent's verdict, the judge's answers, per-question agreement, and the **error class as its own column**; `summarize()` keeps errors out of agreement. The data-policy gate is at the client's single egress point: an allow-list of sites (only `heal.classify` and `smoke.live`, both class A), a fail-closed screen that refuses state resembling a conversation payload (`policy_refused`, recorded as a `skipped` row), and redaction of every string in `state` (the DEF-089 bot-token shape included). The pilot also never sends model-controller failure lines (a provider error body can echo the request) and asks only about the last 500 characters. `bytes_sent` is measured at the wire. `heal-dispatcher --decision-summary` prints errors, skips and agreement on separate lines. **Residual risk is not zero; see the proposal.** Off unless `PHILOTIC_SHADOW_DECISIONS` is set and the dedicated key loads. Tests: 26 in `decisions-client` (gate, redaction, egress), 9 in `shadow.rs` (including an end-to-end run against a local socket and a hung provider), 4 for the trace store.
- [x] **Data policy confirmed by the operator (2026-09-21).**
- [x] **D2 live on vps-jane (2026-09-23).** Operator chose option (B): ran `phil keys configure openrouter` on the vps themselves (creates the entry with `model.decisions` + `heal-dispatcher` already on `allowed_roles`, since it's a fresh entry — no `sync-roles` needed there). Flag applied durably via `ansible/host_vars/jane-vps.yml` (`philotic_shadow_decisions_enabled: true`) + a new `philotic-hotel.service.j2` conditional block, not a raw DB patch (survives future hotel restarts). Found and fixed along the way: `deploy_hotel.yml --tags config` matched zero tasks (no task carried that tag, despite the playbook's own header comment); the vault-loading `pre_task` also needed `tags: always` since any `--tags` filter skips untagged tasks. `ansible/vault/*.yml` is not in git — a worktree needs `cp -r` from the main checkout. **A concurrent session's routine develop deploy silently overwrote the branch-specific binaries mid-rollout** (confirmed via `strings <binary> | grep <marker>` and mtime) — the reason this got merged to develop rather than staying an unmerged branch. **Not yet checked:** whether `decision_traces.db` has real rows — read with `heal-dispatcher --decision-summary` on vps-jane.
- [ ] **Rotate the vault master key and mesh PSK** — the operator pasted the full decrypted contents of `ansible/vault/jane-vps.yml` into a session transcript while debugging (2026-09-23). Includes `vault_philotic_vault_master_key` (encrypts every secret in every hotel's context graph) and `vault_philotic_mesh_psk`, plus Beacon's Telegram token and the Gemini/ElevenLabs keys and Muninn credentials. Master-key rotation needs a real re-encryption migration across 3 hotels — no such tool exists yet. Deferred by the operator ("we can work through that later").
- [ ] D3 in-process client + local fallback; shadow `memory.recall` reflex relevance (`philote/src/mcp_handling.rs:166`) and the say-do gate (`philote/src/turn_loop.rs:2915`), non-blocking.
- [ ] D4 calibrate per question from `decision_traces` / `router_traces` / approve-deny events / `life.recall.feedback`; promote through the autonomy postures only on earned agreement.
- [ ] D5 (optional) make the provider the first production producer of `Context1Advisory` (`philote/src/session/types.rs:398`, currently test-only).
- [ ] Re-verify vendor claims before relying on them: 70–500 ms latency, 67.8 % agreement, 193.6×/444.6× benchmark.

## New Project: Memory Graph RAG Audit Fixes (S1–S10)

Audit 2026-09-30 (full read: philote Muninn lane, `data-memorygraphrag` runner, Muninn↔LifeGraph overlap, live probe — findings on `doc:life-graph-os` via graph_decide and in Muninn). All ten ranked recommendations implemented on `codex/memory-rag-fixes`, one commit per slice, PR #599 → develop. Test-green: philote 641/641, data-memorygraphrag 222/222, memory-core 43/43, workspace check + fmt clean.

- [x] S1 `life.commit` promotion gate: provider checks the STORED node's `validation_state`; philote drops model-set `operator_approved` on `life.commit`/`life.patch.apply` (same guard as tidy-retire). Closes the self-attestable confirmation hole.
- [x] S2 Ownership clarity: LifeGraph added to both Muninn skills' ownership tables; `KNOWLEDGE_ARCHITECTURE_PROPOSAL` Overlap Ownership Rules (preferences, people, lived facts, ideas).
- [x] S3 Muninn lineage through the auto-fork: `life_capture` derives the Attend `{vault}:{concept}` key (lockstep-tested) → `muninn_engram` source ref → `origin_engram_id`/`origin_trust` populate on real traffic (agent-inference trust; the ≥0.7 bonus stays reserved).
- [x] S4 Attend hardening + curation: inline 401-heal/retry/enrich on Attend's local write; memory-core uses MuninnDB's NATIVE evolve endpoint (`POST /api/engrams/{id}/evolve` — the shim comment was stale); new `memory.evolve` tool, cluster-routed.
- [x] S5 Hygiene sweep default-ON (opt out `PHILOTIC_LIFE_HYGIENE_ENABLED=0`); gardener skill gains the proposed-backlog confirm-or-retire triage lane (backlog was 210/856 nodes). NOTE: the gardening cron is ALIVE (`ac6e8d5f`, Beacon reports 2026-09-30) — the audit's "dead cron" finding was corrected live.
- [x] S6 Entities in MuninnDB's first-class write fields (inline enrichment) instead of the opaque metadata blob. Read-side entity return from activate is the named follow-up seam.
- [x] S7 Health & fitness domain: `Workout`/`Measurement` labels + V007 vector indexes (**apply migration on vps Memgraph BEFORE runner rollout**) + `scripts/lifegraph-ingest-hevy.py` (first real ingestion lane; deterministic ids, `imported_record`/`inferred` provenance).
- [x] S8 Recall resilience: 60s Unreachable circuit breaker in the vault skip registry; partial token heals deferred to post-reply; `[Memory status]` degraded-recall prompt marker (outage ≠ empty history).
- [x] S9 `memory_core::admin::AdminClient` canonical; dream sweep ported; remaining hand-rolled clients tracked as DEF-210 (hygiene+delta first, then the two memory_explain copies onto `MemoryEngine::activate`).
- [x] S10 Docs true-up: MEMORY_TRANSPARENCY stale promotion-seam claim corrected; MEMORY_CONTEXT superseded; REFLEXIVE_LIFE_GRAPH slice-1 status fixed.
- [ ] Deploy: apply V007 on vps Memgraph, then standard 3-hotel rollout; watch one live turn for the auto-recall marker and one auto-capture carrying `origin_engram_id`.
- [ ] Follow-ups (ranked): DEF-209 client ports; activate-side entity return; positive reinforcement in `life.recall.feedback`; Measurement importer (HealthKit); life.audit O(n²) → MAGE.

## Cron Turn Policy — operator-owned tools/approvals per cron job

Branch `codex/cron-turn-policy`; decision on `doc:distributed-cron-proposal` (graph_decide 2026-10-04). Operator rule: a cron job's tool/approval policy is set only by the operator or on the operator's behalf; agents may create jobs, never grant them tools or approvals.

- [x] Slice 1 (test-green): typed `CronJob.policy: Option<CronTurnPolicy>` (`allowed_tools`/`allowed_classes`, `preapproved_tools`/`preapproved_classes`, `approval_mode` ask_or_deny|deny); writable only via `cron_policy_authority` (operator / cli / philotic-web / desktop / bare `management` — NOT orchestrator incarnations) on `RegisterCronJob` and new `SetCronPolicy` IPC; a guest edit of a job clears its policy; register checks ownership; replicated jobs drop policy. Ticker attaches `cron_policy` (legacy operator payload `preapproved_tools` folded in). `EmitTask` strips CronTicker-only keys (DEF-220). Philote applies the policy to the turn only (allowlist at projection + dispatch; preapproval in `approval_policy_allows`; unattended deny instead of 300 s park), scrubs stale `cron:` session grants (DEF-221). Operator surfaces: `phil cron list|policy`, `POST /api/cron/:id/policy`, `policy` on `POST /api/cron`. `skills/cron-manage/SKILL.md` payload example fixed (DEF-152 shape).
- [x] Deploy + watched-live (2026-10-06, PR #620 → develop 56b0cdc2): mac-jane WATCHED-LIVE — a throwaway operator job (allow+preapprove `session.status`, approval `deny`) fired; every model call of the fire AND its plan continuation offered only `session.status`, which ran unprompted; `bash.exec` was never offered and the agent reported it unavailable. vps-jane deployed (run 37516336072, failed=0, restart 19:25:57 UTC) and `lifegraph-daily-brief:vps-jane` migrated to a typed policy (preapprove life.recall, life.recall.feedback). On vps run `sudo -u philotic PHILOTIC_HOTEL_SOCKET=/run/philotic/vps-jane.sock /opt/philotic/bin/philotic-web cron ...` (`/opt/philotic/bin/phil` is a stale July copy without `cron`).
- [ ] mbp-jane: deploy (offline on the tailnet since 2026-10-05) and migrate Aria `58baebb2…` (bash.exec) with `phil cron policy`.
- [ ] Slice 2: agent REQUESTS a policy → job held disabled/pending → operator approval card; the tap must land on an operator-only hotel IPC (not a philote claim). Plus a sub-hour schedule floor for agent-created jobs (Gemini/Ariel 15-min poll incident, 2026-10-02).
- [ ] Later: per-job model tier + iteration cap; explicit approval chat on the job instead of payload `chat_id`.
