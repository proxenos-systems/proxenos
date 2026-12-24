# future/0284 — The SSH bridge splices to whatever holds the target seat's loopback port

> **Status:** Open
> **Kind:** hardening
> **Blocking:** **The first published Windows build, signed or not**
> (rr-windows-gate-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in
> `docs/security-posture.md`. The dialer's ssh client checks the KEX host key
> against the pins and aborts before user authentication. On a Windows
> target, though, the bridge's `127.0.0.1:<port>` is claimable by any local
> user while sshd does not hold it, and proxd splices an admitted stream to
> it without asking who listens. Such an impostor costs the dialer a use of a
> counted grant and sees the client's banner and key exchange first; a harness
> that loosens its own host-key check reaches it.
> **Trigger:** a Windows seat with `serve_ssh = true` shared with another
> local account, or the measurement below showing a second account can bind
> `127.0.0.1:22` while sshd runs, or the next change to the bridge's splice.
> **Related:** the gortyn/phase-8 code security review's W7 (the record
> `docs/prds/gortyn/phase-8-code-security-review.md`; operator ruling
> 2026-10-16: a doc fix now, this item for the check);
> [future/0147](0147-a-harnesss-own-ssh-options-override-the-injected-client-config.md)
> §"A loopback impostor on the target seat";
> [future/0271](0271-an-unelevated-windows-seat-cannot-read-the-ssh-host-public-keys.md)
> (the host keys' readability, the same seat posture).

## The gap

`proxenos-daemon`'s `destination_for` answers `127.0.0.1:<target_port>` for
the `ssh` service, and `proxenos_mesh`'s splice connects to it after the
admission. Nothing between the admission and the connect checks who owns
that listener, and the counted grant's use is spent before the connect.

- On Linux a port below 1024 needs root (or `CAP_NET_BIND_SERVICE`), so
  only a privileged process can hold `:22`. On macOS this is unverified.
- On Windows any standard user can bind `127.0.0.1:22` while sshd is down:
  stopped, restarting (the dead-man's arming restart is such a window), or
  not yet started at boot. It may be possible while sshd RUNS too. Public
  source for Win32-OpenSSH shows `sshd` setting `SO_REUSEADDR` before its
  bind and never `SO_EXCLUSIVEADDRUSE`, and a specific-address bind can
  coexist with a wildcard bind on Windows when the first socket did not
  take exclusive use. Unmeasured.

proxd's own pin checks (the host door's `pin_or_verify`, the egress proxy's
step 8) compare the host keys the target proxd SERVES, read from the
admin-owned `.pub` files. They pass against an impostor, which never shows
up in them.

## What the check would be

Before the spend and before the splice, look up the owner of the
`127.0.0.1:<port>` listener (on Windows: `GetExtendedTcpTable` for the
listening PID, then that process's token user) and refuse unless it is
`LocalSystem`, `BUILTIN\Administrators`, or the configured sshd service
account. The refusal names the owner it found. This is new `unsafe` Win32
code, ruled out of proportion for the review's fix round. It TIGHTENS: an
unusual seat whose sshd runs under another account would be refused, so
the admitted set needs a config knob or a stated rule.

## Measurements owed

- **The coexistence question.** On a test box (not mjolnir), as a SECOND
  standard account while sshd runs, attempt one plain bind to
  `127.0.0.1:22` and one with `SO_REUSEADDR`, closing each at once; record
  success, `WSAEACCES` or `WSAEADDRINUSE`. Then repeat with sshd stopped
  (expected: success, the known window). The review record lists this as
  not taken.
- **Read-only, any Windows seat:** `Get-NetTCPConnection -LocalPort 22
  -State Listen | Select LocalAddress,OwningProcess` shows the current
  holders only.

## Where it came from

The gortyn/phase-8 code security review, finding W7 (unit U12, verified by
V6, whose working notes, kept outside the tree, hold the splice-target,
spend-order and pin-site links and the `SO_REUSEADDR` source read; the
record's W7 row is their summary). An uncounted grant spends nothing, so
the burned use needs a counted admission grant (V6's correction). The code
predates gortyn/phase-8, and gortyn/8.4 newly exposed it by making a Windows seat a
`serve_ssh` target.
