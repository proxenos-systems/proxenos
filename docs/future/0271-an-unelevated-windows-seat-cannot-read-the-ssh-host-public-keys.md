# future/0271 — An unelevated Windows seat cannot read the ssh host public keys

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** Not blocking the house fleet: mjolnir's seat account was
> granted read on the three files by hand (2026-10-15), and its `serve_ssh`
> now depends on that grant. Host-key files that are regenerated (deleted and
> re-created, and likely a reinstall of the OpenSSH capability) come back
> without it. The installer-time grant below is the product fix; the
> readability check detects a lost grant and drives an honest refusal. It blocks
> `serve_ssh` on any other Windows seat until someone does the same: the
> inbox OpenSSH install lets only SYSTEM and Administrators read
> `C:\ProgramData\ssh\ssh_host_*_key.pub`, the seat runs unelevated, so
> every admitted stream's acceptance carries no host keys and the dialer
> refuses before any ssh bytes cross. It fails closed. The dialer's text
> blames version skew, which misleads.
> **Trigger:** packaging proxd for Windows (the installer is where the grant
> belongs), or the next change to `read_host_keys` or the dialer's
> "acceptance carried no host keys" refusal, or a second Windows seat with
> `serve_ssh = true`.
> **Related:** the gortyn/phase-8 PRD's P8-23 (the `C:\ProgramData\ssh`
> default this finding qualifies) and its close text; the phase-2 runbook's
> §4b preconditions; `crates/proxenos-daemon/src/ssh.rs` `read_host_keys`.

## Where it came from

gortyn/8.4's live check (M8.4, 2026-10-15), card step 2. mjolnir's seat had
just moved to the phase-8 build with `serve_ssh = true` and no
`ssh_host_keys_dir`, so P8-23's default applied. The first dial from mac-dev
was admitted by the `ssh-admission` record, and the seat logged, once per
file:

```
WARN grants: ssh host public key unreadable; skipping
  path=C:\ProgramData\ssh\ssh_host_ed25519_key.pub error=Access is denied. (os error 5)
```

The dialer then refused:

```
proxenos-ssh: internal: ssh dial protocol fault: a2a protocol error: ssh
acceptance carried no host keys (version-skew fail-closed; upgrade the target)
```

The target was current. The three `.pub` files carry `NT AUTHORITY\SYSTEM`
and `BUILTIN\Administrators` only, with inheritance off. The directory itself
grants `Authenticated Users` read. The seat runs as the logged-on user at
`Limited` (the Interactive logon task: it needs the user's session for DPAPI
and a Windows Hello prompt). After `icacls … /grant "MJOLNIR\Dustin:(R)"` the
same dial answered `Mjolnir`, and mac-dev's pins matched the three files byte
for byte.

## What the product needs

- **An installer-time grant.** The installer runs elevated and knows the seat
  account. Grant that account read on `ssh_host_*_key.pub`. Narrow (one
  account), and these are public keys, so nothing secret widens.
- **A readability check that names the problem.** Today the seat finds out per
  admission, at WARN. Startup and the mesh-status read should say that the
  host keys are unreadable and why, while `serve_ssh` is on.
- **A refusal text that names the cause.** "version-skew; upgrade the target"
  sent the operator to the wrong fix. The acceptance cannot carry the target's
  reason today; at least the dialer's text should list "the target could not
  read its host keys" beside version skew.
- **The grant can be lost.** Host-key files that are deleted and re-created
  come back with the inbox ACL and without the grant; a reinstall of the
  OpenSSH capability likely does the same (not measured). `ssh-keygen -A`
  alone only creates missing keys. The check above has to catch it.

## Rejected

- **Copying the keys into proxd's state:** stale after a key rotation, and
  every dialer then refuses on a pin mismatch.
- **Asking sshd for its key over loopback** (a keyscan): needs no ACL and never
  goes stale, but vouches for whatever answers on `127.0.0.1:22`. Windows has
  no privileged ports, so the admin-only files are the stronger anchor.
- **Granting `Authenticated Users`:** works, wider than needed.
