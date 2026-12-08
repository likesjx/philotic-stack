#!/usr/bin/env bash
# Install Ezra (agent:ezra, team valentine): Claude Code as its own unprivileged
# user on jane-vps. Run as root on the VPS:  sudo bash install-agent-ezra.sh
# Approved by Jared on Dec 8 2026. Priti informed on
# task:mcp-membrane-task-handoff-review-priti-20261207.
#
# What it does:
#   1. Locks down four world-readable env files under /home/deploy (o-rwx).
#   2. Creates group agent-readonly and user agent-ezra (uid/gid 972), no sudo,
#      no deploy/docker/systemd-journal, password locked, no ssh keys, home 0700.
#   3. Adds an egress filter (nft table inet philotic_agent_ezra, own systemd unit):
#      agent-ezra may only use DNS and TCP 443; no loopback, private,
#      tailnet or docker-bridge addresses; on this host only 443 (Traefik).
#   4. Installs Claude Code with Anthropic's native installer, as agent-ezra.
#   5. Verifies the limits as agent-ezra (names only, never file contents).
# Undo: systemctl disable --now philotic-agent-ezra-egress; rm the unit and
#   /etc/philotic-agent-ezra-egress.nft; userdel -r agent-ezra; groupdel agent-readonly.
set -euo pipefail
[ "$(id -u)" -eq 0 ] || { echo "run as root"; exit 1; }

U=agent-ezra; ID=972; HOST_IP=31.97.130.98

echo "== 1. world-readable env files under /home/deploy"
for f in \
  /home/deploy/releases/philotic-gateway-20261001/gateway/deployment.env \
  /home/deploy/jane-monitor/state.env \
  /home/deploy/jaredlikes-com-test/.env \
  /home/deploy/clawdbot/deployment/.env; do
  if [ -e "$f" ]; then chmod o-rwx "$f"; stat -c '%a %U:%G %n' "$f"; fi
done

echo "== 2. user"
getent group agent-readonly >/dev/null || groupadd --system agent-readonly
getent group "$ID" >/dev/null || groupadd --gid "$ID" "$U"
if ! getent passwd "$U" >/dev/null; then
  useradd --uid "$ID" --gid "$ID" --groups agent-readonly --create-home \
    --home-dir "/home/$U" --shell /bin/bash \
    --comment "Ezra, Claude Code (team valentine)" "$U"
fi
passwd -l "$U" >/dev/null
chmod 700 "/home/$U"
id "$U"

echo "== 3. egress filter"
# DNS servers the host uses (systemd-resolved stub, or whatever resolv.conf lists).
NS=$( { echo 127.0.0.53; awk '/^nameserver/ && $2 ~ /^[0-9.]+$/ {print $2}' /etc/resolv.conf; } | sort -u | paste -sd, - )
cat > /etc/philotic-agent-ezra-egress.nft <<NFT
#!/usr/sbin/nft -f
# agent-ezra (uid $ID) egress: DNS and TCP 443 only. Managed by install-agent-ezra.sh.
# Only packets from a socket owned by uid $ID enter chain ezra; nothing else is touched.
table inet philotic_agent_ezra
delete table inet philotic_agent_ezra
table inet philotic_agent_ezra {
  chain output {
    type filter hook output priority filter; policy accept;
    meta skuid $ID jump ezra
  }
  chain ezra {
    ct original ip daddr { $NS } meta l4proto { tcp, udp } th dport 53 accept
    meta l4proto != tcp counter drop comment "agent-ezra: tcp only"
    ct original proto-dst != 443 counter drop comment "agent-ezra: 443 only"
    ct original ip daddr $HOST_IP accept comment "agent-ezra: this host's Traefik"
    ct original ip daddr { 0.0.0.0/8, 10.0.0.0/8, 100.64.0.0/10, 127.0.0.0/8, 169.254.0.0/16, 172.16.0.0/12, 192.168.0.0/16 } counter drop comment "agent-ezra: no local or private"
    ct original ip6 daddr { ::1, fc00::/7, fe80::/10 } counter drop comment "agent-ezra: no local or private v6"
  }
}
NFT
nft -c -f /etc/philotic-agent-ezra-egress.nft
cat > /etc/systemd/system/philotic-agent-ezra-egress.service <<UNIT
[Unit]
Description=Egress filter for agent-ezra (nftables table inet philotic_agent_ezra)
After=network-pre.target
Wants=network-pre.target

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/sbin/nft -f /etc/philotic-agent-ezra-egress.nft
ExecStop=/usr/sbin/nft delete table inet philotic_agent_ezra

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable --now philotic-agent-ezra-egress.service
nft list table inet philotic_agent_ezra >/dev/null && echo "egress table loaded"

echo "== 4. Claude Code (native installer, as $U)"
sudo -iu "$U" bash -c 'curl -fsSL https://claude.ai/install.sh | bash'
grep -q '.local/bin' "/home/$U/.bashrc" || echo 'export PATH="$HOME/.local/bin:$PATH"' >> "/home/$U/.bashrc"
sudo -iu "$U" bash -lc '~/.local/bin/claude --version'

echo "== 5. checks as $U"
as() { sudo -u "$U" -H bash -c "$1"; }
as 'sudo -n true 2>/dev/null && echo "FAIL: has sudo" || echo "ok: no sudo"'
as 'test -r /var/run/docker.sock && echo "FAIL: docker.sock readable" || echo "ok: no docker socket"'
echo "-- secret-like files $U can read under /home /opt /srv /etc/philotic* (names only):"
as 'find /home /opt /srv -xdev \( -name "*.env" -o -name ".env" -o -name "*.pem" -o -name "*.key" -o -name "id_*" -o -name "auth.json" -o -name ".credentials.json" -o -name "*token*" -o -name "*secret*" \) -type f -readable 2>/dev/null | grep -v "^/home/$U/" | head -50' || true
echo "-- unix sockets $U can write (names only):"
as 'find / -xdev -type s -writable 2>/dev/null | grep -v "^/home/$U/" | head -30' || true
echo "-- egress:"
as 'curl -sS -m 8 -o /dev/null -w "api.anthropic.com %{http_code}\n" https://api.anthropic.com/ || echo "FAIL: api.anthropic.com"'
as 'curl -sS -m 8 -o /dev/null -w "mcp.jaredlikes.com/mcp %{http_code}\n" https://mcp.jaredlikes.com/mcp || echo "mcp.jaredlikes.com unreachable"'
as 'curl -sS -m 4 -o /dev/null http://127.0.0.1:9100/ 2>/dev/null && echo "FAIL: loopback 9100 reachable" || echo "ok: loopback 9100 blocked"'
as 'curl -sS -m 4 -o /dev/null http://127.0.0.1:8912/ 2>/dev/null && echo "FAIL: loopback 8912 reachable" || echo "ok: loopback 8912 blocked"'
as 'curl -sS -m 4 -o /dev/null http://172.17.0.1:9001/ 2>/dev/null && echo "FAIL: docker bridge reachable" || echo "ok: docker bridge blocked"'
echo "== done. Sign-in is Jared's: ssh in, sudo -iu $U, run claude, follow the login link."
