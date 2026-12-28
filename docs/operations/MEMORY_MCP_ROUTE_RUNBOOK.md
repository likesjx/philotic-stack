# Memory MCP at https://mcp.jaredlikes.com/memory/mcp — runbook

Status: PROPOSED, nothing applied. Each change step needs Jared's yes before it runs.
Owner of record for the beta: Priti (IntelliGraph `task:mcp-membrane-beta-live-20261207`).
Prepared by Nora for Valentine (Jared's Duet coordinator), 2026-12-08.

> **Retarget, 2026-12-08 08:31 UTC.** Priti (IntelliGraph,
> `priti_reply_retired_pilot_and_candidate_20261208`) says the native-memory
> pilot is **retired** and its Nov 28 nftables guard is intentional containment.
> Do not reissue its certificates or restore its reachability. `/memory/mcp`
> targets a distinct **December beta candidate** that Mateo is binding to a
> launcher; Nadia verifies it can stop without affecting `/mcp`; Leila holds the
> go. Until Mateo hands over the candidate's exact listener and transport, the
> route file's service `memory-beta-candidate` stays **unbound** and the file
> must not be installed. Steps 0 and 0b below are a record of the pilot
> diagnosis, not steps to run. The audience, scope and metadata contract for
> `/memory/mcp` is pinned by
> `native-memory` test `memory_route_binding_rejects_sibling_audiences_and_write`.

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

### Step 0 — historical record only: retired pilot reachability (do not run)

The pilot is retired and its block is intentional (see the retarget note
above). This step and "Step 0 diagnosis" record what was found on 2026-12-08;
nothing here should be applied. The check it used was:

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

The file adds only the `/memory` routers. Their service,
`memory-beta-candidate@file`, is left commented out and unbound until Priti and
Mateo hand over the December beta candidate's listener and mTLS transport; until
then the routers have no backend and `/memory` answers with an error, while
`/mcp` is unaffected. Do not point it at the retired pilot. Traefik's file
provider picks it up without a restart.

### Step 4 — firewall

`/memory` needs no new public port: Traefik reaches the candidate over the
Docker bridge. Any host rule for the candidate's listener comes with the
handover and must not reopen the retired pilot's port (19101), which the Nov 28
nft guard keeps closed.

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

**Correction, 2026-12-08 03:45 UTC.** The accept rule above was applied with
Jared's yes (live, and as line 72 of `rules.v4`, backup
`rules.v4.bak.20261208`), and its counter stayed at 0. The real drop is a
separate nftables table that runs before iptables:

```
table ip philotic_native_guard_20261128 {
  chain native_input {
    type filter hook input priority raw - 1; policy accept;
    ip daddr 172.18.0.1 tcp dport 19101 counter drop comment "philotic-native-19101-20261128"
  }
}
```

It looks deliberate (dated Nov 28) and is not in this repo. Before removing it,
find out who added it and why, and get Jared's yes. Removal, if approved:
`sudo nft delete table ip philotic_native_guard_20261128`, plus whatever unit or
script recreates it at boot. Undo: recreate the table with the rule above.

The iptables accept stays useful once the guard is gone. Its undo is
`sudo iptables -D INPUT -i br-d30072861a58 -p tcp -m tcp --dport 19101 -j ACCEPT`
and deleting line 72 from `/etc/iptables/rules.v4`.

## Step 0b: the 500 after the proxy rule (found 2026-12-08 04:25 UTC)

With the proxy-only accept added to the guard (handle 3, Jared's yes), Traefik
reaches 172.18.0.1:19101 and the public route returns 500. Cause: every
certificate on the Traefik-to-pilot hop has expired.

| File | Subject | Valid until |
|---|---|---|
| `ca.crt` (both sides, same file) | CN=Philotic native pilot CA | 2026-11-09 |
| `/etc/traefik/native-memory-client/traefik.crt` | CN=native-pilot-traefik, clientAuth | 2026-11-04 |
| `/opt/philotic/native-memory-pilot/config/membrane.crt` | CN=native-pilot-membrane, serverAuth, SAN IP:172.18.0.1 | 2026-11-04 |

Everything else checks out: same CA on both sides, the SAN matches, and the
pilot's `allowed_client_sha256` pin equals the old `traefik.crt` fingerprint.
`openssl s_client` from Traefik's network namespace fails with
"certificate has expired". `insecureSkipVerify` would not help, because the
pilot also rejects the expired client certificate. No script in this repo
issues these certificates, and the 2-day and 7-day lifetimes look like a
deliberate short test window.

### Proposed reissue (needs Jared's yes; creates keys and restarts the pilot guest)

Run as root on jane-vps. Keys are generated there and never leave it; nothing
prints key material. Match the old key type (`openssl x509 -noout -text` on the
old cert shows it); P-256 is shown here.

```sh
set -eu
umask 077
T=$(date -u +%Y%m%d%H%M)
D=/root/native-pilot-pki-$T; mkdir -p "$D"; cd "$D"
P=/opt/philotic/native-memory-pilot/config
C=/etc/traefik/native-memory-client
cp -a "$P" "$P.bak.$T"; cp -a "$C" "$C.bak.$T"

openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
  -keyout ca.key -out ca.crt -days 30 -subj "/CN=Philotic native pilot CA" \
  -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign"

leaf() { # name cn eku [san]
  openssl req -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes \
    -keyout "$1.key" -out "$1.csr" -subj "/CN=$2"
  { echo "basicConstraints=critical,CA:FALSE"; echo "keyUsage=critical,digitalSignature"
    echo "extendedKeyUsage=$3"; [ -n "${4:-}" ] && echo "subjectAltName=$4"; } > "$1.ext"
  openssl x509 -req -in "$1.csr" -CA ca.crt -CAkey ca.key -CAcreateserial \
    -days 30 -out "$1.crt" -extfile "$1.ext"
}
leaf membrane native-pilot-membrane serverAuth IP:172.18.0.1
leaf traefik native-pilot-traefik clientAuth

openssl verify -CAfile ca.crt membrane.crt traefik.crt
PIN=$(openssl x509 -in traefik.crt -outform DER | sha256sum | cut -d' ' -f1)
```

Then install, keeping each file's old owner and mode (`stat` the old file first):
the CA, `membrane.crt` and `membrane.key` into `$P` at the paths `tls.json`
names; the CA, `traefik.crt` and `traefik.key` into `$C`; set
`allowed_client_sha256` in `tls.json` to `["$PIN"]`. Restart the
`mcp-membrane-native-memory-pilot` guest (the hotel respawns it within 5 s), then
`touch /home/deploy/traefik/dynamic/native-memory-pilot.yml` so Traefik reloads
the transport. Check: the metadata URL returns 200 and an unauthenticated POST
returns 401.

Undo: copy `$P.bak.$T` and `$C.bak.$T` back, restart the guest, touch the
Traefik file. The CA key stays in `/root/native-pilot-pki-$T` (root only) for
the next reissue; who holds it is part of the production approval for
"proxy certificate custody".
