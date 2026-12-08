# Memory MCP at https://mcp.jaredlikes.com/memory/mcp — runbook

Status: PROPOSED, nothing applied. Each change step needs Jared's yes before it runs.
Owner of record for the beta: Priti (IntelliGraph `task:mcp-membrane-beta-live-20261207`).
Prepared by Nora for Valentine (Jared's Duet coordinator), 2026-12-08.

## What exists (read-only checks, 2026-12-08 01:47 UTC)

- The native-memory pilot is installed on vps-jane: membrane guest
  `mcp-membrane-native-memory-pilot` (TLS on `172.18.0.1:19101`, ingress config
  `/opt/philotic/native-memory-pilot/config/ingress.json`), runner
  `native-memory-pilot`, its authority process, and the hotel started with
  `--native-authority-config /opt/philotic/native-memory-pilot/config/runtime.json`.
- Traefik routes `/native-memory/mcp` and its protected-resource metadata path to
  that guest (`/home/deploy/traefik/dynamic/native-memory-pilot.yml`, mTLS
  serversTransport with `/run/native-memory-client/{ca,traefik}.crt`).
- From the internet, both pilot paths time out (504). Step 0 below fixes that.
- The issuer (`https://www.jaredlikes.com`) publishes metadata with scopes
  `memory:recall`, `native-memory:recall`, `native-memory:remember`; PKCE `S256`;
  token endpoint auth method `none` (public clients only); no
  `registration_endpoint`. So Claude's connector uses a pre-registered **public**
  client: Jared enters the client ID in the connector dialog and leaves the
  secret empty.
- `/personal/mcp` stays routed to the old personal discovery service; this
  runbook does not touch it, `/mcp`, `/lifegraph/mcp` or `/agent/mcp`.

## The resource string must match everywhere

The membrane validates that `metadata_url` is the resource URL's
`/.well-known/oauth-protected-resource` + path on the same origin, and every
check compares the token's `aud` to the configured `resource` exactly
(`crates/native-memory/src/oauth.rs`). Moving from `/native-memory/mcp` to
`/memory/mcp` therefore changes, together:

| Where | Field | New value |
|---|---|---|
| membrane `ingress.json` | `oauth.resource` | `https://mcp.jaredlikes.com/memory/mcp` |
| membrane `ingress.json` | `oauth.metadata_url` | `https://mcp.jaredlikes.com/.well-known/oauth-protected-resource/memory/mcp` |
| every pilot binding (runner policy, authority config) | `resource` | `https://mcp.jaredlikes.com/memory/mcp` |
| issuer native resource + Claude client admission | resource / audience | `https://mcp.jaredlikes.com/memory/mcp` |

Find every pilot file that holds the old string (read-only, prints file names only):

```bash
sudo grep -rl 'native-memory/mcp' /opt/philotic/native-memory-pilot/config/
```

## Steps

### Step 0 — make the pilot reachable through Traefik (needs Jared's yes)

Cause and exact fix: see "Step 0 diagnosis" below, filled in from the
read-only checks. Done when, from outside:

```bash
curl -s -o /dev/null -w '%{http_code}\n' https://mcp.jaredlikes.com/.well-known/oauth-protected-resource/native-memory/mcp   # 200
```

### Step 1 — issuer: Memory resource and Claude client (Priti, needs Jared's yes)

In jaredlikes-com (not attached to this session; spec only):

- Native memory resource (`nativeMemoryResource`) = `https://mcp.jaredlikes.com/memory/mcp`.
- One pre-registered public client for Claude:
  - redirect URI exactly `https://claude.ai/api/mcp/auth_callback`
  - PKCE `S256` required, token endpoint auth `none`
  - access tokens at most 900 s, rotating refresh tokens
  - admission `native-memory:access` for Jared only, with `nativeScopes`
    `["native-memory:recall"]` first; `native-memory:remember` is added later (A9).
- Pick one client ID. The templates on main e408c470 disagree
  (`claude_percival_synthetic_recall_v1` vs `claude_muninn_recall_v1`); the same
  ID must go into the pilot bindings' `client_id`.
- Replace the stale `memory:recall` in the templates with `native-memory:recall`.
- The introspection client the membrane uses stays distinct from Claude's client.

Done when the issuer's conformance tests pass and its metadata is unchanged
apart from the new resource.

### Step 2 — membrane and pilot bindings (Priti builds the diff, Jared applies)

Edit the files found by the grep above, changing only the fields in the table.
`ingress.json` is reread on every native call, so the membrane needs no restart;
if the runner or authority config is read only at start, restart that guest
through the hotel (not the hotel itself). Keep a copy of each file before editing:

```bash
sudo cp -a /opt/philotic/native-memory-pilot/config /opt/philotic/native-memory-pilot/config.bak.$(date +%Y%m%d%H%M)
```

### Step 3 — Traefik route (Jared)

```bash
cp ansible/files/vps-jane-edge/traefik-memory-oauth.yml /home/deploy/traefik/dynamic/memory-oauth.yml
```

The file reuses the pilot's service and mTLS transport and adds only the
`/memory` paths. Traefik's file provider picks it up without a restart.

### Step 4 — firewall

See "Step 0 diagnosis": the pilot listens on the Docker bridge address
`172.18.0.1`, not the public interface, so `/memory` needs no new port. Only
the rule from Step 0 applies, if any.

### Step 5 — checks from outside

```bash
curl -s https://mcp.jaredlikes.com/.well-known/oauth-protected-resource/memory/mcp
# 200; "resource" is exactly https://mcp.jaredlikes.com/memory/mcp;
# "authorization_servers" is ["https://www.jaredlikes.com"]

curl -s -D - -o /dev/null -X POST -H 'content-type: application/json' \
  --data '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"probe","version":"0"}}}' \
  https://mcp.jaredlikes.com/memory/mcp
# 401 with WWW-Authenticate: Bearer resource_metadata="https://mcp.jaredlikes.com/.well-known/oauth-protected-resource/memory/mcp"
```

Also confirm `/mcp`, `/lifegraph/mcp` and `/agent/mcp` answer as before.

### Step 6 — connector (Jared, in claude.ai)

Settings → Connectors → Add custom connector. URL
`https://mcp.jaredlikes.com/memory/mcp`, OAuth client ID from Step 1, no secret.
Sign in; the consent page should ask for recall only.

### Step 7 — proofs (Claude)

Recall with a harmless query returns a result; `native-memory.remember` is
denied on the recall-only grant with the observation count unchanged; any other
tool is refused; a token revoked at the issuer is refused and its refresh gets
`invalid_grant`; an incumbent bearer token is refused on `/memory/mcp`.

## Rollback

1. `rm /home/deploy/traefik/dynamic/memory-oauth.yml` — `/memory/mcp` returns 404.
2. Restore the pilot config from the `config.bak.*` copy (Step 2).
3. Revoke Claude's admission at the issuer.
4. Remove the connector in claude.ai.
5. Keep Memgraph observations and receipts. Delete nothing.

## Step 0 diagnosis

Read-only checks, 2026-12-08 02:43 UTC:

- Traefik (`deploy-traefik-1`) is on `traefik_default` (`172.18.0.0/16`,
  bridge `br-d30072861a58`) as `172.18.0.2`; the pilot membrane listens on that
  bridge's gateway `172.18.0.1:19101`. The mTLS client files are mounted at
  `/run/native-memory-client`. Routing and config are right.
- A TCP connect to `172.18.0.1:19101` **times out** from inside Traefik and from
  the host itself. It is neither refused nor a TLS error.
- The repo copy of the host firewall (`iptables-mcp.rules`) admits only 8911,
  8912 and 9100 from Docker bridges; 19101 is not listed.

Follow-up read, 2026-12-08 03:39 UTC (`sudo -n iptables -S INPUT`, `ss`):

- The listener is healthy: `ss` shows Recv-Q 0 of 4096.
- INPUT policy is ACCEPT, then `ts-input`, then the MCP accepts for
  8911, 8912 and 9100 on `br+` and `docker0`, then the `ufw-*` chains. No rule
  mentions 19101, so traffic from Traefik's bridge falls through to ufw, which
  drops it silently (a timeout, not a refusal). The exact ufw rule was not printed.

**Cause: host firewall.** Fix (needs Jared's yes), narrowest form, Traefik's bridge only:

```bash
# live, takes effect at once; inserted next to the existing MCP accepts
sudo iptables -I INPUT 2 -i br-d30072861a58 -p tcp -m tcp --dport 19101 -j ACCEPT
```

Persist it by adding the same rule as an `-A INPUT ...` line next to the 8911/8912/9100
lines in `/etc/iptables/rules.v4`. Do not reload the whole file with
`iptables-restore`, because ufw's chains live in the same tables.

Check from outside afterwards:

```bash
curl -s -o /dev/null -w '%{http_code}\n' https://mcp.jaredlikes.com/.well-known/oauth-protected-resource/native-memory/mcp   # 200
```

Rollback:

```bash
sudo iptables -D INPUT -i br-d30072861a58 -p tcp -m tcp --dport 19101 -j ACCEPT
```

and remove the line from `rules.v4`.

Open question: the host's own connection to `172.18.0.1:19101` also timed out,
which ufw usually lets through on `lo`. If the outside check still fails after
the rule, read `sudo iptables -S ufw-before-input` and `ufw-user-input` next.
