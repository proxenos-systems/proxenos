# future/0170 — A sandbox's ssh commands cannot be reviewed before they run

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. From gortyn/phase-6 a human can approve a
> sandbox's ssh SIGNATURE with a touch, and the sheet names the sandbox,
> the host, the user, the key and the allowance. It cannot name the
> COMMAND: ssh signs during login, and the command (and any `sudo` in it)
> travels afterwards, encrypted end to end between the sandbox's ssh client
> and the target's sshd, which Proxenos never decrypts (egress is
> CONNECT-passthrough; MITM is refused). So the approval covers "log in to
> this host as this user", never "run this command". A sandbox's `.mesh`
> dial to its own seat is also refused (`mesh_self_target`, gortyn/phase-5),
> so a sandbox has no reviewed way to run a command on the Mac it runs on.
> Raised by the operator at the gortyn/phase-6 Codex round (2026-09-29,
> alongside Q14), who wants an agent's host commands shown before they run,
> and fleet ssh between a person's own machines left end to end.
> **Trigger:** a sandbox that needs commands on its host or on a test
> machine, a recipe that must force every command through review (a hostile
> payload or a model under evaluation), or an operator asking to see the
> command on the sheet.
> **Related:** `docs/prds/gortyn/phase-6-touch-approval.md` (Q14, the
> operation kind in P6-2), [future/0168](0168-a-prompt-sandbox-spends-the-seats-shared-allowances.md)
> (per-sandbox quotas), [future/0171](0171-a-recipe-cannot-set-up-one-touch-per-push.md),
> `docs/architecture/invariants.md` §Sandboxing (the one daemon byte path;
> egress; the vsock data ports).

## The shape: a reviewing ssh door that proxd terminates

Fleet ssh stays end to end: a person reaching their own other machine is
the case it is for. A sandbox is the case where the commands should be
reviewed, which is only possible where proxd IS the ssh endpoint, the way
Tailscale SSH terminates ssh in its daemon.

- **Transport.** A sandbox's only daemon byte path is its per-sandbox
  listener (ADR 0007 D1). The door rides egress to a proxd-owned
  destination (the `.mesh` pattern) or a new data port with the documented
  justification a vsock port needs. `mesh_self_target` stays: this is a
  different endpoint, not the host's own sshd.
- **Authority.** Commands on the seat itself never leave the seat, so this
  is a CAPABILITY issued at the Mac, not a phone grant. As a jump host to
  another seat, the onward login uses the ordinary grant plane.
- **Approval.** The sheet, the factor, the per-sandbox line and backoff are
  gortyn/phase-6's, with operation kind `host-exec`. The challenge's digest
  covers the exact command bytes, the account, the working directory and
  the environment, so what the human approves is exactly what runs. A
  command renders by its own rule (a placeholder is useless for a command):
  escaped, monospaced, with the full text available.
- **Force review.** A recipe that grants this door and no agent brokering
  gives the sandbox no BROKERED key: review is its only route that uses the
  operator's keys. That alone does not force every shell through review
  (Codex round 2's R2-Q10): egress passes CONNECT bytes through
  (`sandbox/src/egress/proxy.rs`), so a host that accepts a password, a
  credential the sandbox holds, or a key it generates is reachable
  directly. A force-review recipe must also declare no egress route to
  those hosts' ssh or other remote-execution ports; the review then covers
  every shell the sandbox can open with the operator's authority.
- **Classifier.** An operator-configured policy may let some commands run
  without a touch. Its input is text the sandbox chose, so a model
  classifier is a prompt-injection target: rules the operator writes may
  auto-approve, and a model may only escalate to "ask" or "deny". Every
  classifier verdict is recorded with the policy that made it.
- **Audit.** New kinds of its own; nothing existing changes.

## Until then: one key, one forced command

For "one known-safe `sudo` command on one preapproved host", the dedicated
key and forced command can be configured today. Touch-gating that key with
an allowance becomes available when gortyn/phase-6 ships; today's standing
verifier refuses human-in-loop records. Two layers then enforce it, and
Proxenos controls only the first.

- **proxd guarantees:** only a sandbox the owner allowed to ask can ask;
  only that key, to that host's key, as that user; one touch per userauth
  signature (and a count, if set), at enforcement `on`. That approval
  covers the ssh login: more sessions on the same connection can run the
  forced command again without another touch (R2-Q09). Audit appends are
  best-effort: the chain records observed spends, with the Q01 lower-bound
  qualification, rather than guaranteeing a row for every ask. At `audit`,
  signing proceeds without a touch (P6-23).
- **The target must guarantee** (Proxenos can neither set nor check it):
  - the `authorized_keys` line is `restrict,command="sudo -n <exact
    command>" <key>`. sshd then runs exactly that whatever the client asks;
    anything appended lands in `SSH_ORIGINAL_COMMAND`, which the forced
    command ignores. `restrict` is what turns off port forwarding, agent
    forwarding, the PTY and `~/.ssh/rc` — `command=` alone does not;
  - sshd's effective configuration does not replace that command with a
    different `ForceCommand` (an override documented in
    [sshd(8)](https://man.openbsd.org/sshd.8));
  - sudoers pins the exact arguments (`agent ALL=(root) NOPASSWD:
    /usr/bin/systemctl restart app`); a rule that lists no arguments allows
    any;
  - the command cannot itself open a shell (pagers, editors, `find -exec`
    and the rest of the GTFOBins list);
  - the key appears on that one line only.
- **How it breaks:** a "wrapper" forced command that executes unchecked
  `$SSH_ORIGINAL_COMMAND` brings client-chosen commands back; merely reading
  it to compare against an exact allowlist does not. A missing `restrict`
  leaves tunnels open; a sudoers rule without arguments; a command with a shell
  escape.
- **Elevation, in general,** is a property of the target account, not of a
  command string (`sh -c`, aliases and scripts hide a `sudo`): give an agent
  a non-sudo account everywhere, a sudo-capable one only where it is meant,
  and a record only for that user at that host's key. The sheet's "as
  `<user>` on `<host>`" is then the elevation signal.
