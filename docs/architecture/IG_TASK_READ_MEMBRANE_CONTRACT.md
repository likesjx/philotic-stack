# `ig.task.read` v1: Membrane adapter contract (draft)

Status: **draft for review, design only.** Nothing here is wired, routed,
granted or deployed. No OAuth client, key, token, grant, firewall rule,
service unit or route is created by this document.

Owner of this contract: Nora (working session under Valentine, Jared's Duet
coordinator). Spec and grant source: Priti. Architecture: Amara.
Origin/security: Søren. Projection: Iona. Schema and adapters: Mina. First
runner slice: Mateo (keeps the Membrane adapter code; this contract is what
that code is reviewed against). Private lane: Nadia. Rollout: Leila.

Source spec: Priti's native IG runner build spec v0.1
(`priti_native_ig_runner_build_spec_v01_20261208`), pinned there at develop
`598d89ce`. This draft was written against develop `acc35af0` (docs-only
change since the pin; the code paths cited below are unchanged).

Memory MCP (track A, `/memory/mcp`) is separate and is not touched here.

## 1. What the Membrane does, and does not do

The Membrane is ingress and projection only. For `ig.task.read` it:

1. terminates MCP over HTTPS for one OAuth protected resource;
2. authenticates the bearer token against the issuer (introspection) and
   checks audience, scope, expiry and client;
3. validates the JSON-RPC envelope and the tool arguments against the
   enrolled descriptor;
4. hands the Hotel an **attested caller principal**, never a caller-chosen
   identity, and lets the Hotel's existing typed RunnerTool resolution decide;
5. projects the runner's answer to the exact v1 response shape and returns a
   strict JSON-RPC result or error.

It does **not**: hold record grants, enroll descriptors, talk to the IG
provider or SQLite, proxy any other IG MCP tool, cache task data, or make an
authorization decision the Hotel would not make on its own. It is not another
proxy to the full IG MCP.

## 2. Resource

| Item | Value |
|---|---|
| Path | `/intelligraph/mcp` on `mcp.jaredlikes.com` |
| Resource / audience (`aud`) | exactly `https://mcp.jaredlikes.com/intelligraph/mcp` |
| Protected-resource metadata | `/.well-known/oauth-protected-resource/intelligraph/mcp` |
| `authorization_servers` | the issuer Priti's side names (same issuer as Memory, separate resource) |
| `scopes_supported` | `["intelligraph:task.read"]` (proposed name; Priti confirms) |
| `bearer_methods_supported` | `["header"]` |

Rules:

- Audience match is exact string equality. `/mcp`, `/lifegraph/mcp`,
  `/agent/mcp`, `/memory/mcp`, `/native-memory/mcp`, `/personal/mcp` and any
  prefix, suffix or trailing-slash variant are rejected.
- A token carrying `native-memory:*` scopes is not accepted here, and an
  `intelligraph:*` token is not accepted on `/memory/mcp`. Resources do not
  share grants.
- `tools/list` on this resource returns exactly one tool, `ig.task.read`, or
  an empty list if the descriptor is not enrolled. It never lists `life.*`,
  `native-memory.*` or upstream `mcp:*` tools.

## 3. Tool

Exposed name, runner tool name and inbound `action` are all `ig.task.read`
(action == tool_name, no field mappings, as `resolve_runner_tool` already
requires). Version `1`, `read_only: true`.

Input schema (flat, matches what `RunnerToolDescriptor::validate_arguments`
can enforce today):

```json
{
  "type": "object",
  "properties": {
    "task_ref": { "type": "string", "minLength": 1, "maxLength": 200 },
    "expected_revision": { "type": "integer", "minimum": 1 }
  },
  "required": ["task_ref", "expected_revision"],
  "additionalProperties": false
}
```

The `task_ref` length bound and character set are Mina's call; 200 is a
placeholder that matches the fixture vectors seen so far. Unknown keys,
nulls, floats, negative or zero revisions, and strings for the integer are
`INVALID_PARAMS` at the Membrane, before any Hotel call.

Response, exact projection (`structuredContent`, and the same object as the
single `text` content item):

```json
{ "id": "task:...", "revision": 7, "status": "open" }
```

`title` is added only when the record grant carries an explicit `title`
allowlist entry, and the Hotel says so in the runner reply; the Membrane
never adds it on its own. No properties, neighbors, search, paths, owner,
timestamps or provenance. Any extra key in the runner reply is dropped by the
projection and counted in telemetry as `projection_dropped_keys`, never
passed through. `mcp_call_result_passthrough` must not apply to this tool.

## 4. Caller principal handoff (Membrane → Hotel)

After introspection succeeds the Membrane builds:

```json
{
  "scheme": "oauth_resource",
  "iss": "<issuer>",
  "sub": "<subject>",
  "client_id": "<client>",
  "aud": "https://mcp.jaredlikes.com/intelligraph/mcp",
  "scope": ["intelligraph:task.read"],
  "exp": 1765200000,
  "grant_version": "<issuer grant/version id if introspection returns one>"
}
```

and sends it to the Hotel in a dedicated trust field on the resolve and
invoke requests, never inside `arguments` and never as free text. The Hotel,
not the Membrane, checks it against the endpoint's OAuth binding (section 7,
mismatch 1), derives the trust context, and runs the record grant check
before provider dispatch. The runner sees only the Hotel-built trust context.

`agent_id: "mcp:{caller_id}"` (today's bearer form) stays as it is for
bearer endpoints. For this resource the caller id is derived by the Hotel
from `iss` + `sub` + `client_id`, so a client cannot choose it.

## 5. Order of checks and zero-call denials

Every denial below happens with **zero** IG provider calls and **zero** runner
dispatches. Tests assert both counters.

| # | Where | Check | Failure |
|---|---|---|---|
| 1 | Membrane | HTTP method, path, content type, body size | HTTP 4xx, no JSON-RPC |
| 2 | Membrane | JSON-RPC 2.0 envelope, `method` known | `INVALID_REQUEST` / `METHOD_NOT_FOUND` |
| 3 | Membrane | bearer present, introspection active | 401 + `WWW-Authenticate` with `resource_metadata` |
| 4 | Membrane | `aud` exact, scope present, not expired, client allowed | `PERMISSION_DENIED` / `TOKEN_EXPIRED` |
| 5 | Membrane | tool name is `ig.task.read` | `TOOL_NOT_FOUND` |
| 6 | Membrane | arguments against descriptor | `INVALID_PARAMS` |
| 7 | Hotel | membrane identity and lease, endpoint config, OAuth binding | `PERMISSION_DENIED` |
| 8 | Hotel | route target, runner active and enrolled, descriptor name and version | `TOOL_NOT_FOUND` |
| 9 | Hotel | finite target-bound preapproval | `PERMISSION_DENIED` |
| 10 | Hotel | record grant for principal × task_ref × read × expiry | `PERMISSION_DENIED` (same message as not-found) |
| 11 | Runner | `expected_revision` vs current | `revision_conflict` result (section 6) |

Denials at 7 to 10 must not reveal whether the task exists: one message,
"task not readable", for both no-grant and no-such-task.

## 6. Error mapping

Strict JSON-RPC: every response has exactly one of `result` or `error`, never
both, and never `"error": null` (the Dec 6 IG build bug).

- Auth, scope, grant, preapproval, unknown tool, bad arguments: JSON-RPC
  `error` with the codes above.
- Revision conflict is a business answer, not a fault: `result` with
  `isError: true` and `structuredContent` `{ "error": "revision_conflict",
  "current_revision": <n> }`. `current_revision` is included only when the
  caller already passed the record grant check.
- Runner timeout or IPC loss: `DISPATCH_ERROR`.
- `APPROVAL_REQUIRED` never occurs on this tool: without a finite
  preapproval it is denied at step 9, it never waits for an operator.

## 7. Seam mismatches with today's code

These are the places where the contract above does not yet match develop.
Each names who owns the change.

1. **OAuth cannot reach a RunnerTool today (main blocker).**
   `membrane-mcp` OAuth mode is hardwired to native memory: it serves only
   `native-memory.remember`/`recall`, builds `CallerIdentity{scopes: []}` and
   rejects other targets with "native resource only". The RunnerTool path
   needs `McpAuthScheme::BearerToken` grants and caller scopes containing the
   tool name; `McpAuthScheme` has only `BearerToken` and `None`.
   *Recommendation:* add `McpAuthScheme::OAuthResource { issuer, resource,
   scope, allowed_clients, allowed_subjects }` to the endpoint config, checked
   in `resolve_runner_tool`/`invoke_runner_tool` against the principal in
   section 4. Do not loosen the native-memory branch and do not mint bearer
   grants for OAuth callers. Owner: Hotel side (Mateo), reviewed by Søren.
2. **Runner role and prefix are hardcoded.** `advertise_runner_tools`,
   resolve and invoke accept only role `life-graph-runner` and the `life.`
   prefix. `ig.task.read` needs an IG runner role (for example
   `intel-graph-runner`) with an `ig.` prefix, and the check should be per
   role, not a global allowlist widening. Owner: Priti's enrollment side
   (Mateo).
3. **Caller identity is a config token id.** Today the trust context is
   `agent_id: "mcp:{token_id}"`. For OAuth it must come from the attested
   principal (section 4), carried in a dedicated field. Owner: Hotel (Mateo);
   Membrane sends the field.
4. **Tool naming.** The spec uses `ig.task.read` as the exposed and runner
   name and `graph.intel.task.get` as the internal IG operation. This
   contract assumes both: the runner maps `ig.task.read` to
   `graph.intel.task.get` internally, and the Membrane never sees the internal
   name. Priti to confirm.
5. **No output schema on `RunnerToolDescriptor`.** The descriptor has
   `input_schema` only. Until it gains an `output_schema`, the Membrane
   enforces the section 3 projection itself, keyed on tool name and version.
   Owner: Mina (schema); Membrane enforces either way.
6. **Result passthrough.** `mcp_call_result_passthrough` returns any
   `CallToolResult`-shaped value as is. It must be bypassed for this tool so
   the projection always runs. Owner: Membrane.
7. **Resource metadata is native-memory only.** The well-known handler
   returns native-memory scopes for every suffix. It needs per-resource
   metadata so `/intelligraph/mcp` advertises only `intelligraph:task.read`.
   Owner: Membrane.

## 8. Telemetry

Per call, redacted: tool name and version, endpoint id, decision step that
ended the call (1 to 11), outcome code, latency, provider call count,
`projection_dropped_keys`. The principal and `task_ref` appear only as blake3
refs, matching today's `NativeToolObservation`. No token, no token prefix, no
`sub` in clear, no response body.

## 9. Tests the adapter must ship with (offline)

- Zero provider calls and zero dispatches for every row 1 to 10 in section 5.
- Strict envelopes: result-only or error-only, and no `"error": null`.
- Audience exactness, including every sibling resource and slash variants.
- `tools/list` returns only `ig.task.read` (or nothing).
- Projection drops extra keys, adds `title` only with the allowlist flag.
- Revision conflict shape, and no `current_revision` leak before the grant.
- Same denial text for no-grant and no-such-task.
- Telemetry contains no clear principal, token or `task_ref`.
- LifeGraph regression: `life.*` RunnerTools over bearer endpoints behave
  exactly as before.
- Native memory regression: `/memory/mcp` OAuth behaviour is unchanged.

## 10. Out of scope

Clients, keys, grants, issuer changes, routes, Traefik/firewall rules, VPS or
Pro services, the private VPS↔Pro lane, and the canary rollout. Those follow
Priti's rollout order (offline fixture → local guest → private lane →
read-only canary) and each needs Jared's yes.
