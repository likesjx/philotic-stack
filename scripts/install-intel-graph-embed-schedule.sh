#!/usr/bin/env bash
# Install the launchd LaunchAgent that keeps IntelliGraph embeddings current.
#
# WHAT IT SCHEDULES
#   scripts/intel-graph-embed-refresh.sh, copied to ~/.philotic/bin so the job
#   does not depend on any checkout. It embeds work nodes that are new or whose
#   text changed, through the running graph server. It never scans.
#
# Behavior:
#   - macOS only. Non-Darwin hosts print a note and exit 0.
#   - Runs every PHILOTIC_GRAPH_EMBED_INTERVAL seconds (default 3600) and
#     survives reboots. RunAtLoad is FALSE: installing does not run it.
#   - Idempotent: re-running rewrites the plist and re-bootstraps cleanly.
#
# Turn it off:
#   launchctl bootout gui/$(id -u)/com.philotic.intel-graph-embed
#   rm ~/Library/LaunchAgents/com.philotic.intel-graph-embed.plist
#
# Usage: scripts/install-intel-graph-embed-schedule.sh
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "install-intel-graph-embed-schedule: non-macOS host ($(uname -s)) — nothing to do."
    exit 0
fi

LABEL="com.philotic.intel-graph-embed"
SRC="$(cd "$(dirname "$0")" && pwd)/intel-graph-embed-refresh.sh"
DEST="${HOME}/.philotic/bin/intel-graph-embed-refresh.sh"
PLIST="${HOME}/Library/LaunchAgents/${LABEL}.plist"
LOG="${HOME}/.philotic/logs/graph-embed.log"
INTERVAL_SECONDS="${PHILOTIC_GRAPH_EMBED_INTERVAL:-3600}"

if [[ ! -f "${SRC}" ]]; then
    echo "install-intel-graph-embed-schedule: ${SRC} not found." >&2
    exit 1
fi

mkdir -p "$(dirname "${DEST}")" "$(dirname "${LOG}")" "$(dirname "${PLIST}")"
install -m 0755 "${SRC}" "${DEST}"

cat >"${PLIST}" <<PLIST_EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>${LABEL}</string>
    <key>ProgramArguments</key>
    <array>
        <string>/bin/bash</string>
        <string>${DEST}</string>
    </array>
    <key>EnvironmentVariables</key>
    <dict>
        <key>PATH</key>
        <string>/usr/bin:/bin:/usr/sbin:/sbin</string>
    </dict>
    <key>StartInterval</key>
    <integer>${INTERVAL_SECONDS}</integer>
    <key>RunAtLoad</key>
    <false/>
    <key>LowPriorityIO</key>
    <true/>
    <key>StandardOutPath</key>
    <string>${LOG}</string>
    <key>StandardErrorPath</key>
    <string>${LOG}</string>
</dict>
</plist>
PLIST_EOF

launchctl bootout "gui/$(id -u)/${LABEL}" 2>/dev/null || true
launchctl bootstrap "gui/$(id -u)" "${PLIST}"
echo "Installed ${LABEL} (every ${INTERVAL_SECONDS}s). Log: ${LOG}"
echo "Run it once now with: launchctl kickstart gui/$(id -u)/${LABEL}"
