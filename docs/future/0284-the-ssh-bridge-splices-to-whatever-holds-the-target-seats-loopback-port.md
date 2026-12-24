# future/0284 — The SSH bridge splices to whatever holds the target seat's loopback port

> **Status:** Open
> **Kind:** hardening
> **Blocking:** **The first published Windows build, signed or not**
> (rr-windows-gate-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in
> `docs/security-posture.md`. On Windows proxd now connects an admitted SSH
> stream only to the process of the running service named `sshd`. The item
> stays open until the proof runs are cited here: the splices, and one good
> and one refused dial on a Windows seat with a real `sshd` service.
> **Trigger:** those runs.
> **Related:** the gortyn/phase-8 code security review's W7 (the record
> `docs/prds/gortyn/phase-8-code-security-review.md`; operator ruling
> 2026-10-16: a doc fix then, this item for the check);
> [future/0331](0331-on-macos-and-linux-the-ssh-bridge-does-not-ask-who-holds-the-target-seats-ssh-port.md)
> (macOS and Linux, which this check does not cover);
> [future/0147](0147-a-harnesss-own-ssh-options-override-the-injected-client-config.md)
> §"A loopback impostor on the target seat";
> [future/0271](0271-an-unelevated-windows-seat-cannot-read-the-ssh-host-public-keys.md)
> (the host keys' readability, the same seat posture).

## The gap

proxd on a target seat connects an admitted SSH stream to
`127.0.0.1:<target_port>` on its own machine. It did not ask who listens there,
and a counted grant's use was spent before the connect.

On Windows any local user can take `127.0.0.1:22` while sshd is stopped, and
beside a running sshd too, because sshd shares its address (measured on
2026-12-23, on one Windows build with OpenSSH 9.5p2). The dialer's ssh client
checks the host key against the pins and stops before it logs in, but by then
such an impostor had cost one counted use and had seen the client's banner and
key exchange. A harness that loosens its own host-key check reached it. proxd's
own pin checks do not help: they compare the host keys that the target proxd
serves, and those are the real ones.

## The check, as built

On Windows only (`crates/proxenos-daemon/src/ssh_listener.rs`; the rule is in
`docs/architecture/invariants.md`):

- **Whom it trusts:** the process of the running service named `sshd`, under
  whatever account that service runs (rr-ssh-port-owner-1). Not an account: any
  other process of that account would pass, and an unelevated proxd may not read
  another account's process. Only an administrator can create a service.
- **The first look,** before the verdict and so before a use is spent: every
  listener that could take a connection to `127.0.0.1:<port>` must be that
  process's. If not, the dial is refused with `target_service_unverified`
  (rr-ssh-port-owner-2), at every grant posture. Under `on` and `off` a peer
  that no grant covers still reads its own reason.
- **The second look,** after the connect and before any byte: the other end of
  that one connection must be that process's. If not, the connection is dropped
  unused.
- An answer that is missing, late or unreadable is a failure. A seat makes at
  most four looks at once, and a look has ten seconds.

## Its limits

- Between the two looks another program can take the port. It gets an empty
  connection, and the dialer loses one counted use.
- A local account can block mesh SSH to the seat by holding the port.
- A seat with a different SSH server is refused. No setting names another
  service.
- Windows answers questions about the service only to administrators, services
  and accounts with an interactive logon. A proxd without a signed-in user
  refuses every mesh SSH dial, and warns of it at its start
  (rr-ssh-port-owner-5).
- A peer whose uses are spent reads `target_service_unverified` first, and its
  own reason once sshd holds the port again.
- With OpenSSH 9.5p2 the service's own process holds the server's end of each
  connection. If a later version hands connections to another process, the second
  look refuses them.

## Where it came from

The gortyn/phase-8 code security review, finding W7 (unit U12, verified by
V6, whose working notes, kept outside the tree, hold the splice-target,
spend-order and pin-site links and the `SO_REUSEADDR` source read; the
record's W7 row is their summary). An uncounted grant spends nothing, so
the burned use needs a counted admission grant (V6's correction). The code
predates gortyn/phase-8, and gortyn/8.4 newly exposed it by making a Windows seat a
`serve_ssh` target.
