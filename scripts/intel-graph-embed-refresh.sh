#!/usr/bin/env bash
# Embed IntelliGraph work nodes that have no embedding yet, or whose text has
# changed since they were embedded. Meant to run unattended from launchd
# (scripts/install-intel-graph-embed-schedule.sh).
#
# - Calls graph_embed_batch on the running server's MCP endpoint, one kind at
#   a time, WITHOUT force: a node whose embedding already matches its text is
#   skipped, so a quiet hour does no sidecar work.
# - Writes only the embedding columns (and one summary mutation per batch
#   that embedded something). Never scans, never touches node properties.
# - Does nothing if the graph server is down; it does not start one.
set -uo pipefail

MCP_URL="${PHILOTIC_GRAPH_MCP_URL:-http://127.0.0.1:8901/mcp}"
KINDS="${PHILOTIC_GRAPH_EMBED_KINDS:-task decision proposal document seam slice session}"
LOCK_DIR="${TMPDIR:-/tmp}/philotic-intel-graph-embed.lock"

ts() { date -u +%Y-%m-%dT%H:%M:%SZ; }

# One run at a time: a slow run must not overlap the next one.
if ! mkdir "$LOCK_DIR" 2>/dev/null; then
    echo "[$(ts)] embed refresh: previous run still going ($LOCK_DIR), skipping"
    exit 0
fi
trap 'rmdir "$LOCK_DIR" 2>/dev/null' EXIT

if ! curl -s -m 5 -o /dev/null "${MCP_URL%/mcp}/"; then
    echo "[$(ts)] embed refresh: graph server not reachable at $MCP_URL, skipping"
    exit 0
fi

echo "[$(ts)] embed refresh start"
for kind in $KINDS; do
    start=$(date +%s)
    resp=$(curl -s -m 1800 "$MCP_URL" -H 'Content-Type: application/json' \
        ${PHILOTIC_GRAPH_TOKEN:+-H "Authorization: Bearer $PHILOTIC_GRAPH_TOKEN"} \
        -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"graph_embed_batch\",\"arguments\":{\"kind\":\"$kind\"}}}")
    secs=$(( $(date +%s) - start ))
    printf '%s' "$resp" | /usr/bin/python3 -I -c '
import json, sys
kind, secs = sys.argv[1], sys.argv[2]
try:
    d = json.load(sys.stdin)
except Exception:
    print("  %s: unreadable response after %ss" % (kind, secs))
    sys.exit()
if "error" in d:
    print("  %s: ERROR %s" % (kind, json.dumps(d["error"])[:300]))
    sys.exit()
r = d.get("result", {})
errs = r.get("errors") or []
print("  %s: processed=%s embedded=%s skipped=%s errors=%d time=%ss"
      % (kind, r.get("processed"), r.get("embedded"), r.get("skipped"), len(errs), secs))
for e in errs[:5]:
    print("    %s" % e)
' "$kind" "$secs"
done
echo "[$(ts)] embed refresh done"
