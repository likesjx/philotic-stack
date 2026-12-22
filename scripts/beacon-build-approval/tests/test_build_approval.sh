#!/usr/bin/env bash
# Offline tests for philotic-verify-build-approval and
# philotic-build-approval-request. Needs bash, ssh-keygen (OpenSSH >= 8.2),
# python3 with `cryptography`, flock, sha256sum. Runs as a normal user only.
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
verify=$here/../philotic-verify-build-approval
request=$here/../philotic-build-approval-request
signer=$here/sshsig_p256.py
[[ $EUID -ne 0 ]] || { echo "run tests as a normal user" >&2; exit 2; }

t=$(mktemp -d); trap 'rm -rf -- "$t"' EXIT
export PHILOTIC_APPROVAL_TEST=1
export PHILOTIC_APPROVAL_SIGNERS=$t/signers
export PHILOTIC_APPROVAL_HOST_FILE=$t/host
export PHILOTIC_APPROVAL_NONCES=$t/state/nonces
export PHILOTIC_INCOMING=$t/incoming
echo vps-beacon > "$t/host"
mkdir -p "$t/incoming"
head -c 4096 /dev/urandom > "$t/incoming/aiua-60fc8ceb"
build=$t/incoming/aiua-60fc8ceb

python3 -I "$signer" keygen "$t/phone.pem" "$t/signers"
python3 -I "$signer" keygen "$t/other.pem" "$t/other-signers"

pass=0 failn=0
ok()  { if "$@" >/dev/null 2>"$t/err"; then pass=$((pass+1)); else failn=$((failn+1)); echo "FAIL (expected ok): $*"; cat "$t/err"; fi; }
bad() { local why=$1; shift
        if "$@" >/dev/null 2>"$t/err"; then failn=$((failn+1)); echo "FAIL (expected refusal: $why)";
        elif ! grep -q -- "$why" "$t/err"; then failn=$((failn+1)); echo "FAIL ($why) got: $(cat "$t/err")";
        else pass=$((pass+1)); fi; }

now=1797900000
export PHILOTIC_APPROVAL_NOW=$now
sha=$(sha256sum "$build" | awk '{print $1}'); size=$(stat -c %s "$build")
# payload FILE [field=value ...] -> writes nine-line payload with overrides
payload() { local out=$1; shift
  declare -A v=([host]=vps-beacon [name]=aiua-60fc8ceb [sha256]=$sha [size]=$size [uploader]=deploy
                [nonce]=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n') [issued]=$now [expires]=$((now+600)))
  for kv in "$@"; do v[${kv%%=*}]=${kv#*=}; done
  { echo "philotic-build-approval/v1"
    for k in host name sha256 size uploader nonce issued expires; do echo "$k=${v[$k]}"; done; } > "$out"; }
sign() { python3 -I "$signer" bundle "${3:-$t/phone.pem}" "$1" > "$2"; }

# 1. Good approval passes once, then is refused as a replay.
payload "$t/p1"; sign "$t/p1" "$t/a1"
ok  "$verify" aiua-60fc8ceb "$build" "$t/a1"
bad "already used" "$verify" aiua-60fc8ceb "$build" "$t/a1"

# 2. CRLF / indented paste still verifies.
payload "$t/p2"; sign "$t/p2" "$t/a2"; sed -e 's/$/\r/' -e 's/^/  /' "$t/a2" > "$t/a2crlf"
ok  "$verify" aiua-60fc8ceb "$build" "$t/a2crlf"

# 3. Wrong key.
payload "$t/p3"; sign "$t/p3" "$t/a3" "$t/other.pem"
bad "does not verify" "$verify" aiua-60fc8ceb "$build" "$t/a3"

# 4. Payload edited after signing (hash swapped to a different build's).
payload "$t/p4"; sign "$t/p4" "$t/a4"
sed -i "s/^sha256=.*/sha256=$(printf x | sha256sum | awk '{print $1}')/" "$t/a4"
bad "does not verify" "$verify" aiua-60fc8ceb "$build" "$t/a4"

# 5. Signed approval for different bytes than Beacon holds.
payload "$t/p5" sha256="$(printf x | sha256sum | awk '{print $1}')"; sign "$t/p5" "$t/a5"
bad "hash does not match" "$verify" aiua-60fc8ceb "$build" "$t/a5"
payload "$t/p5b" size=1; sign "$t/p5b" "$t/a5b"
bad "size does not match" "$verify" aiua-60fc8ceb "$build" "$t/a5b"

# 6. Renamed build / other host.
cp "$build" "$t/incoming/aiua-other"
payload "$t/p6"; sign "$t/p6" "$t/a6"
bad "not aiua-other" "$verify" aiua-other "$t/incoming/aiua-other" "$t/a6"
payload "$t/p6b" host=mbp-jane; sign "$t/p6b" "$t/a6b"
bad "for host mbp-jane" "$verify" aiua-60fc8ceb "$build" "$t/a6b"

# 7. Time window.
payload "$t/p7" issued=$((now-700)) expires=$((now-100)); sign "$t/p7" "$t/a7"
bad "expired" "$verify" aiua-60fc8ceb "$build" "$t/a7"
payload "$t/p7b" issued=$((now+600)) expires=$((now+900)); sign "$t/p7b" "$t/a7b"
bad "issued in the future" "$verify" aiua-60fc8ceb "$build" "$t/a7b"
payload "$t/p7c" expires=$((now+3600)); sign "$t/p7c" "$t/a7c"
bad "window is longer" "$verify" aiua-60fc8ceb "$build" "$t/a7c"
payload "$t/p7d" expires=$now issued=$now; sign "$t/p7d" "$t/a7d"
bad "not after issue" "$verify" aiua-60fc8ceb "$build" "$t/a7d"

# 8. Format strictness.
payload "$t/p8"; { cat "$t/p8"; echo "extra=1"; } > "$t/p8x"; sign "$t/p8x" "$t/a8"
bad "9 lines" "$verify" aiua-60fc8ceb "$build" "$t/a8"
payload "$t/p8b" uploader='de;ploy'; sign "$t/p8b" "$t/a8b"
bad "bad characters" "$verify" aiua-60fc8ceb "$build" "$t/a8b"
payload "$t/p8c" nonce=abc; sign "$t/p8c" "$t/a8c"
bad "bad nonce" "$verify" aiua-60fc8ceb "$build" "$t/a8c"
printf 'garbage\n' > "$t/a8d"
bad "malformed" "$verify" aiua-60fc8ceb "$build" "$t/a8d"
sed '/END SSH SIGNATURE/d' "$t/a2" > "$t/a8e"
bad "malformed" "$verify" aiua-60fc8ceb "$build" "$t/a8e"

# 9. A signature from an SSH key over the same nine lines also works
#    (the Mac approver key, if Jared ever adds it, as a backup).
ssh-keygen -q -t ed25519 -N '' -C mac -f "$t/mac" </dev/null
echo "beacon-build-approver namespaces=\"philotic-build\" $(cut -d' ' -f1,2 "$t/mac.pub")" >> "$t/signers"
payload "$t/p9"; ssh-keygen -q -Y sign -f "$t/mac" -n philotic-build "$t/p9" >/dev/null 2>&1
{ echo "-----BEGIN PHILOTIC BUILD APPROVAL-----"; cat "$t/p9" "$t/p9.sig"; echo "-----END PHILOTIC BUILD APPROVAL-----"; } > "$t/a9"
ok "$verify" aiua-60fc8ceb "$build" "$t/a9"
# ...but not with the wrong namespace.
payload "$t/p9b"; ssh-keygen -q -Y sign -f "$t/mac" -n philotic-owner-approval "$t/p9b" >/dev/null 2>&1
{ echo "-----BEGIN PHILOTIC BUILD APPROVAL-----"; cat "$t/p9b" "$t/p9b.sig"; echo "-----END PHILOTIC BUILD APPROVAL-----"; } > "$t/a9b"
bad "does not verify" "$verify" aiua-60fc8ceb "$build" "$t/a9b"

# 10. Empty signers file means nothing is approvable.
: > "$t/empty"; PHILOTIC_APPROVAL_SIGNERS=$t/empty bad "no approver keys" "$verify" aiua-60fc8ceb "$build" "$t/a2"

# 11. Old nonces are pruned after a day; recent ones kept.
lines_before=$(wc -l < "$t/state/nonces")
payload "$t/p11" issued=$((now+90000)) expires=$((now+90300)); sign "$t/p11" "$t/a11"
PHILOTIC_APPROVAL_NOW=$((now+90000)) ok "$verify" aiua-60fc8ceb "$build" "$t/a11"
lines_after=$(wc -l < "$t/state/nonces")
if [[ $lines_after -eq 1 && $lines_before -ge 3 ]]; then pass=$((pass+1)); else failn=$((failn+1)); echo "FAIL prune: $lines_before -> $lines_after"; fi

# 12. Request link carries the real hash and size.
link=$("$request" aiua-60fc8ceb deploy)
[[ $link == "com.philotic.apple.ios://approve-build?v=1&host=vps-beacon&name=aiua-60fc8ceb&sha256=$sha&size=$size&uploader=deploy&nonce="* ]] \
  && [[ ${link##*nonce=} =~ ^[0-9a-f]{32}$ ]] && pass=$((pass+1)) || { failn=$((failn+1)); echo "FAIL request link: $link"; }
bad "no such build" "$request" missing-build

# 13. Root never honours the test overrides (static check).
grep -q 'EUID} -ne 0 && \${PHILOTIC_APPROVAL_TEST' "$verify" && pass=$((pass+1)) || { failn=$((failn+1)); echo "FAIL root override guard"; }

echo "passed=$pass failed=$failn"
[[ $failn -eq 0 ]]
