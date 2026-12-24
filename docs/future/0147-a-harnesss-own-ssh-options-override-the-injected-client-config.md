# future/0147 — A harness's own ssh options override the injected client config

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking, and not a hole: ADR 0037 decision 4 already
> says the injected client defaults "bound no authority" — the egress proxy
> and the signing broker's destination check are the controls. Recorded
> because the Hermes demo measured exactly how much a harness can loosen, and
> the answer has two layers. Hermes's SSH backend runs system `ssh` with
> `-o StrictHostKeyChecking=accept-new`, which overrides the injected
> `StrictHostKeyChecking yes`. Host-key checking still holds for a host the
> guest has a pin for; on a first contact it does not, and the
> destination-bound grant is the only backstop.
> **Trigger:** a harness whose ssh options also override `ProxyCommand` or
> `IdentityAgent`, or a seat that signs under a grant with
> `allow_unbound_destination true`, or the sandbox → mesh SSH candidate
> (which feeds pins for `.mesh` hosts).
> **Related:** [ADR 0037](../decisions/0037-ssh-egress-rides-connect.md)
> decision 4, `docs/prds/gortyn/results/hermes-demo.md` beat 4,
> [future/0105](0105-agent-broker-stricter-than-openssh.md).

## What the demo measured (2026-09-24, grant seq 8)

An impostor sshd, with its own host key, on the declared `localhost:2222`:

- **A — the guest holds a pin.** The per-sandbox `known_hosts`, derived at
  create from the operator's, carries the real host key. `accept-new`
  accepts only UNKNOWN hosts, so plain `ssh` and Hermes both stopped at
  `REMOTE HOST IDENTIFICATION HAS CHANGED` before any authentication; no
  `agent.*` or `grant.*` row was written.
- **B — first contact.** With the pin removed, `accept-new` added the
  impostor's key and offered K; the broker refused the sign
  (`grant.denied{no_matching_grant}`) because the grant binds the real host
  key's fingerprint.

So the pin is what keeps ssh's own layer, and the grant is what makes a
first contact safe. Two things weaken B: a grant with
`allow_unbound_destination true`, and a signing request a client does not
session-bind (the broker's `bound_by` field records which).

## What would tighten it

- **Pins for every declared host**, so no declared destination is ever a
  first contact from a sandbox — the sandbox → mesh SSH candidate does this
  for `.mesh` hosts from the pin store; a declared non-mesh host has only the
  operator's `known_hosts`.
- **Read-only client files**: on AVF and Firecracker the injected files are
  0644 on the guest tmpfs and guest root can rewrite them (ADR 0037 decision
  4). Harnesses override on the command line anyway, so this changes little.
- Nothing on the Proxenos side can stop a harness passing its own `-o`
  options; the controls stay outside the guest by design.

## The mesh trigger fired (gortyn/phase-5, 2026-09-28)

The sandbox → mesh SSH candidate shipped, and for `.mesh` hosts it does what
"Pins for every declared host" asks.
- **The pins come only from the host.** A declared seat's positive
  `known_hosts` lines come only from the host's pin store (gortyn/5.2 P5-3b).
- **An unpinned seat never reaches the guest.** Its CONNECT is refused
  `mesh_seat_unpinned` before any dial (P5-2c row 6d), so a harness's
  `accept-new` never meets a first contact for a seat.
- **A served-key impostor never reaches the splice.** The proxy verifies the
  admitted stream's served host keys against the pins, and never writes one,
  before it splices (step 8).

A harness can still loosen ssh's own checks for a seat, but a seat that
serves the wrong host keys is dropped by the proxy before the guest sees a
byte (pinned by `step_8_refuses_after_the_dial_and_never_writes_a_pin`). The
live gortyn/5.4 case in `results/M5.4-real-fleet.md` exercised the LOCAL
unpinned refusal, not a served-key mismatch. Declared NON-mesh hosts are
unchanged, so this entry stays open for them.

## A loopback impostor on the target seat (gortyn/phase-8 review W7)

The resolution above holds for a served-key mismatch only. It does not hold
for an impostor listening on the TARGET seat's loopback, where the bridge
splices an admitted stream (`127.0.0.1:<target_port>`). The served keys are
the real target proxd's, read from the admin-owned `.pub` files, so step 8
and the host door's `pin_or_verify` both pass: they compare the served keys,
and never see the listener behind the splice.

**On a Windows target** any local user can bind `127.0.0.1:22` while sshd is
not bound, and beside a running sshd too (measured on 2026-12-23, on one
Windows build with OpenSSH 9.5p2). So the target now asks who holds the port,
and splices only to the process of the running `sshd` service. It asks before a
counted use is spent, and again about the connection itself before any byte. An
impostor that takes the port between the two sees an empty connection and
costs one counted use.

**On macOS and Linux** the target asks nobody
([future/0331](0331-on-macos-and-linux-the-ssh-bridge-does-not-ask-who-holds-the-target-seats-ssh-port.md)).
What aborts such a session there
is the dialer's ssh CLIENT checking the KEX host key against the pins
(`StrictHostKeyChecking yes`): the impostor lacks the private host keys.
Before that it has burned a counted use and seen the client's banner and key
exchange. A harness that loosens its own host-key check (the `-o` overrides
above) gets past step 8 to the impostor, and the destination-bound grant
(case B) is the remaining backstop.

The check and its limits:
[future/0284](0284-the-ssh-bridge-splices-to-whatever-holds-the-target-seats-loopback-port.md).
