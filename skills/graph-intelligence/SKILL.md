---
name: graph-intelligence
description: HIGH PRIORITY. Use the project graph as the primary orientation and context source at session start, before any code change, and before any proposal or status change. Covers graph_status, graph_digest, graph_next_task, graph_context_for, graph_impact, and graph_decide (Claude sessions do not call session_start, session_activity or session_close). Query the graph before reading raw files, and record decisions after completing work.
---

# Graph Intelligence Skill

Use the project graph as your primary orientation and context source.
The graph contains the full codebase structure, all proposals, seams,
tasks, code types/functions, git state, decision history, and agent sessions.

## When to Use

- **Session start**: Query the graph BEFORE reading raw files. It's faster and more complete.
- **Before any code change**: Check what types, traits, and functions exist in the target module.
- **Before any proposal/status change**: Verify the current status and valid transitions.
- **After completing work**: Record your decisions with traceability.
- **When asked about architecture**: Query the graph, don't guess from memory.
- **When picking what to work on**: Use `graph_next_task` to get a scored recommendation.
- **When assessing change impact**: Use `graph_impact` before committing.

## Recommended Agent Workflow

This is the standard flow for an agent picking up and completing work:

```
1. graph_next_task           → scored recommendation for highest-priority unclaimed work
2. graph_context_for         → one-call context: proposal body + seams + code + verification + diagram + conflict check
3. ... do the work ...
4. graph_impact              → blast-radius analysis: file → proposals → seams → tests
5. graph_advance_verification → move SVER state (e.g. proposed → test-green)
6. graph_decide              → record what you did and why; the session receipt stays local
```

The flow ends at `graph_decide`. Do not scan afterwards — see
[Scan Policy](#scan-policy-manual-only).

⚠️ **Claude sessions do not call `session_start`, `session_activity` or `session_close`.**
`session_start` opens a workstream per seam, `session_close` closes that whole linked workstream (even if another session is still working it) and adds the session's usage to it again on every close, and `session_activity` adds usage on every call. Record the outcome with `graph_decide` instead. The unattended graph runner
is the one exception: it reports `session_activity` on its own session only (see
`graph-task-runner`). See `session-hygiene` for the details.

Use `graph_agent_dashboard` at any time to see who else is working and on what.

**Telemetry**: for seam-scoped implementation slices, prefer a measured harness
trial — `just harness-trial-start <seam-id>` claims
the work AND records per-slice tokens/elapsed/lines telemetry; close it at
slice end with `just harness-trial-close completed <verification-level>`.
Mechanics live in the `sver-harness` skill.

## Scan Policy (manual only)

- **Agents never run graph scans**: not `graph_scan`, not `phil graph scan`, not
  any other scan command. This includes `POST /api/scan` and recipes that scan,
  such as `just intel-graph-maintain`.
- Use the graph MCP tools instead to read and update the graph.
- **Only Jared runs a scan**, by hand.
- The existing 6-hourly scheduled scan stays for now.

The scan entries in the tool, CLI, REST and maintenance references below
describe what exists; they do not permit agents to run them.

## Available Tools (MCP)

If the graph server is running (`just intel-graph-start`), these MCP tools are available at `http://127.0.0.1:8901/mcp`:

### Orientation & Query

| Tool | Use When |
|---|---|
| `graph_status` | First thing in a session — node/edge counts, proposal pipeline |
| `graph_query` | Find nodes by kind (proposal, crate, type, function, seam). Use `compact: true` to save tokens. |
| `graph_node` | Deep dive on a specific node — see all its edges |
| `graph_search` | Full-text search across code and docs |
| `graph_proposals` | Proposal pipeline with disposition, verification level, and active seams |
| `graph_digest` | Compressed domain→proposal→seam→verification overview in one call |

### Context & Planning

| Tool | Use When |
|---|---|
| `graph_context_for` | **One-call context assembly**: proposal body + seams + code signatures + verification + decisions + active sessions + PlantUML diagram |
| `graph_next_task` | **Scored work recommendation** with conflict avoidance (checks active sessions) |
| `graph_impact` | **Blast-radius analysis**: walks edges from a file or node to affected proposals, seams, and tests |

### Code Inspection

| Tool | Use When |
|---|---|
| `graph_skeleton` | PlantUML class diagram of a crate's types before modifying it |
| `graph_snippet` | Function signatures (or full bodies) without reading entire files |
| `graph_diagram` | Generate any PlantUML diagram: `c4_context`, `c4_container`, `c4_component`, `proposal_architecture`, `seam_detail`, `sequence`, `state`, `module_interaction`, `crate_classes` |

### Session Lifecycle

Claude sessions do not call these three; see the rule under Recommended Agent Workflow.

| Tool | What it does |
|---|---|
| `session_start` | Creates Session + Workstream nodes, one workstream per seam, linked to the seam/proposal |
| `session_activity` | Adds progress and usage to the session on every call (the graph runner uses it on its own session only) |
| `session_close` | Closes the session and its whole linked workstream, adding the session's usage to it again on every close |

### Mutation & Decisions

| Tool | Use When |
|---|---|
| `graph_decide` | Record a traced decision (ALWAYS do this for status changes) |
| `graph_advance_verification` | Move a proposal through the SVER ladder |
| `graph_mutate` | Direct node/edge mutations when the graph needs updating |
| `graph_scan` | Trigger a full rescan (also auto-persists PlantUML diagrams to `docs/architecture/generated/`) |

### Export & Persistence

| Tool | Use When |
|---|---|
| `graph_export_docs` | Sync graph state back to doc file frontmatter (supports `dry_run: true`) |
| `graph_export_sver` | Export SVER verification state to markdown |
| `graph_persist_diagrams` | Write canonical PlantUML diagrams to `docs/architecture/generated/` |
| `graph_agent_dashboard` | See all agent sessions, verification progress, per-agent summaries |

### Semantic (requires ONNX sidecar)

| Tool | Use When |
|---|---|
| `graph_embed` | Embed a single node |
| `graph_embed_batch` | Batch embed by kind (e.g. all proposals) |
| `graph_semantic_search` | Similarity search across embedded nodes |
| `graph_verify_semantic` | Check proposal↔code semantic alignment |

## Available CLI

If MCP isn't available, use the CLI:

```bash
phil graph status             # orientation — counts and proposal pipeline
phil graph proposals          # all proposals with status
phil graph seams              # all registered seams
phil graph skeleton <crate>   # PlantUML for a crate
phil graph search "<text>"    # find nodes and snippets
phil graph scan               # rescan after changes
```

## REST API

The REST API is at `http://localhost:8900`. Agents without MCP can use these endpoints directly.

```
# Read-only orientation
GET  /api/status              # overall stats
GET  /api/proposals           # all proposals
GET  /api/nodes?kind=type     # all types in the codebase
GET  /api/nodes/:id           # single node with edges
GET  /api/snippets/:node_id   # code snippets for a node
GET  /api/skeleton/:crate     # PlantUML diagram
GET  /api/search?q=text       # full-text search

# Agent workflow (full lifecycle via REST)
GET  /api/next_task           # recommended next work item
GET  /api/context/:target_id  # one-call context assembly (equivalent to graph_context_for)
GET  /api/dashboard           # agent activity dashboard (sessions, verification, per-agent)
GET  /api/impact/:target      # blast-radius analysis for a node or file
POST /api/session/start       # start a session (body: session_id, agent, seam_id, ...)
POST /api/session/close       # close a session (body: session_id, summary, files_touched)
POST /api/session/cleanup     # auto-close stale sessions (body: max_age_hours)
POST /api/decide              # record a decision (body: target_node, action, reason, agent, ...)
POST /api/test-run            # record test results (body: target_id, test_count, pass_count, ...)
POST /api/scan                # trigger a full rescan

# Health monitoring
GET  /api/health              # combined system health (sessions + proposals + graph)
GET  /api/health/sessions     # session hygiene: stale, orphaned, overloaded
GET  /api/health/proposals    # proposal pipeline: dispositions, verification, embeddings
```

## Idea Sweep (LifeGraph → intel-graph)

Operator ideas texted to Aria live as LifeGraph `GrowthHypothesis` nodes with
id `idea:<slug>` (ARIA_IDEA_PIPELINE_PROPOSAL). Surface them during
orientation — `just session-start` runs the sweep automatically; run it
manually with:

```bash
just idea-sweep                # pending (captured) ideas
just idea-sweep all            # every idea with lifecycle status
```

Triage each pending idea (operator approves promotion unless standing
approval exists for the target — manual for the first ~10 ideas):

- **promote**: create the intel-graph node first (`graph_create_node` — a new
  proposal, or a seam on an existing proposal when the idea belongs there),
  then `just idea-sweep promote idea:<slug> <graph-ref>`. The LifeGraph node
  stays the provenance anchor; the intel-graph node owns execution state.
- **decline / defer**: `just idea-sweep decline idea:<slug> "<reason>"` — the
  reason must reach the operator through Aria, never silence.
- **shipped** (closure, at slice closeout): `just idea-sweep ship idea:<slug>`
  — see `$philotic-slice-closeout`.

## Session Protocol

1. **Orient**: `graph_status` or `graph_digest` → understand the current state
   (and triage any pending ideas the bootstrap sweep surfaced — see Idea Sweep)
2. **Pick work**: `graph_next_task` → scored recommendation with conflict check
3. **Load context**: `graph_context_for` → proposal + seams + code + diagram in one call
4. **Work**: Make your changes, use `graph_snippet` and `graph_node` as needed
5. **Check impact**: `graph_impact` → see what your changes affect
6. **Record**: `graph_decide` → trace what you did and why; the session receipt stays local
7. **Advance verification**: `graph_advance_verification` → move SVER state

Claude sessions do not claim with `session_start` or release with `session_close`.

Do not rescan at the end of a session: agents never run graph scans
([Scan Policy](#scan-policy-manual-only)).

## Decision Recording

EVERY significant decision MUST be recorded in the graph. This creates
the audit trail that makes the system self-documenting.

```
graph_decide({
  target_node: "proposal:desktop-membrane",
  action: "status_change",
  from_value: "proposed",
  to_value: "in-progress",
  reason: "Starting seam 4 — provider-native streaming",
  agent: "aria",
  session: "aria-2026-03-28-002"
})
```

Categories of decisions to record:
- Proposal status changes
- Architectural choices ("chose X over Y because Z")
- Seam completion
- Deferred work with rationale
- Bug discoveries linked to the affected module

## Traceability Rules

- Always include your agent name and session ID in decisions
- Link decisions to the specific proposal, seam, or module they affect
- Include a human-readable reason — future agents will read this
- The graph writeback will auto-commit frontmatter changes with your provenance

## Starting the Graph Server

```bash
just intel-graph-start       # start ONNX sidecar + graph intelligence server
just intel-graph-status      # check if running
just intel-graph-health      # health check both services
just intel-graph-ui          # open the web UI
```

The MCP endpoint is `http://127.0.0.1:8901/mcp`. The REST API is `http://127.0.0.1:8900`.
The web UI provides a visual dashboard at `http://127.0.0.1:8900`.

## Maintenance & Hygiene

Use these justfile recipes for ongoing graph health:

```bash
just intel-graph-health-check       # combined health: sessions + proposals + graph
just intel-graph-session-health     # session hygiene report
just intel-graph-session-cleanup    # auto-close stale sessions (default 4h)
just intel-graph-session-cleanup 8  # custom max age in hours
just intel-graph-proposal-health    # proposal pipeline health
just intel-graph-embed-proposals    # batch embed all proposals
just intel-graph-embed-all          # batch embed all embeddable node kinds
just intel-graph-maintain           # full maintenance: scan + cleanup + health + embed
```

Related skills:
- [$session-hygiene](../session-hygiene/SKILL.md) — session lifecycle monitoring and cleanup
- [$verification-orchestrator](../verification-orchestrator/SKILL.md) — SVER state and test-run pipeline
- [$proposal-pipeline](../proposal-pipeline/SKILL.md) — proposal lifecycle and metadata hygiene
