# Beacon build approvals (Face ID)

Jared approves a Beacon build on his iPhone with Face ID. The Philotic app
signs a short approval with a Secure Enclave P-256 key; Beacon checks it with
stock `ssh-keygen -Y verify`. Design:
https://claude.ai/artifact/P8aq71tuzxuyjYLmVVYvpr

Nothing here is installed on Beacon. Every step under "Rollout" changes the
host and waits for Jared's yes.

## Files

| File | Runs as | Purpose |
| --- | --- | --- |
| `philotic-build-approval-request` | deploy, no sudo | Prints the approval link for one uploaded build (real sha256, size, a fresh nonce). |
| `philotic-verify-build-approval` | root, called by `philotic-install-build` | Checks the pasted approval: format, host, name, SSH signature, file hash and size, 10-minute window, one-time nonce. |
| `tests/test_build_approval.sh` | normal user | 26 offline checks, including a Python stand-in for the phone (`tests/sshsig_p256.py`). |

## What is signed

Nine LF-terminated lines, in this order, under SSHSIG namespace `philotic-build`:

```
philotic-build-approval/v1
host=vps-beacon
name=aiua-60fc8ceb
sha256=<64 lowercase hex>
size=<bytes>
uploader=deploy
nonce=<32 lowercase hex>
issued=<unix seconds>
expires=<unix seconds, issued + 600>
```

The app hands back one block:

```
-----BEGIN PHILOTIC BUILD APPROVAL-----
<the nine lines>
-----BEGIN SSH SIGNATURE-----
...
-----END SSH SIGNATURE-----
-----END PHILOTIC BUILD APPROVAL-----
```

The same nine lines signed with `ssh-keygen -Y sign -n philotic-build` by an
SSH key in the signers file also pass, so a Mac approver key can be a backup.

## Run the tests

```
scripts/beacon-build-approval/tests/test_build_approval.sh
```

Needs OpenSSH 8.2 or later, python3 with `cryptography`, `flock` and
`sha256sum`. It refuses to run as root.

## Rollout (each step needs Jared's yes)

1. Install both scripts root-owned, mode 0755: the verifier in
   `/usr/local/sbin/`, the request script in `/usr/local/bin/`.
2. Write `vps-beacon` to `/etc/philotic/approval-host` (root, 0644).
3. Change the signed-approval branch of `philotic-install-build` to call
   `philotic-verify-build-approval "$NAME" "$BUILD" "$INCOMING/$NAME.approval"`
   and install only on exit 0. Keep the root-listed path as it is.
4. Add the phone's signers line (from the app's Settings > Build approvals)
   to `/etc/philotic/allowed-build-signers`, then read back
   `ssh-keygen -lf` on it and compare the fingerprint with the phone.
5. Record the change and an undo step next to the existing ones in
   `/root/beacon-deploy-setup-20261221/`.

Revoke a phone by deleting its line from the signers file.

## Through the IntelliGraph runner (`crates/ig-runner`)

When the Beacon Hotel and `ig-runner` run, the phone can list and approve
builds without a chat link. The runner serves two tools under scope
`ig:build.approve`, only for callers in a root-managed allowlist:

- `ig.build.pending.list`: builds in the incoming folder, with the sha256 and
  size the runner computed and a one-time nonce per build.
- `ig.build.approval.submit`: the approval block. The runner runs the same
  checks as the verifier (except burning the nonce), records it, and writes
  `incoming/NAME.approval`. It never installs; the root installer checks the
  file again.

Opt-in environment for the runner (all required once the first is set):

| Variable | Example |
| --- | --- |
| `PHILOTIC_IG_BUILD_INCOMING` | `/opt/philotic/releases/incoming` |
| `PHILOTIC_IG_BUILD_HOST_FILE` | `/etc/philotic/approval-host` |
| `PHILOTIC_IG_BUILD_SIGNERS` | `/etc/philotic/allowed-build-signers` |
| `PHILOTIC_IG_BUILD_APPROVERS` | `/etc/philotic/build-approvers.json` (root-owned, `{"approvers":[{"subject_ref":…,"client_id":…}]}`) |
| `PHILOTIC_IG_BUILD_DB` | a runner-owned path, e.g. `/var/lib/philotic-ig/build-approvals.db` |
| `PHILOTIC_IG_SSH_KEYGEN` | optional, default `/usr/bin/ssh-keygen` |

The runner's user needs read on the signers file and the incoming folder, and
write on the incoming folder for `NAME.approval` (a group shared with deploy).
Each of these is a Beacon change and waits for Jared's yes.
