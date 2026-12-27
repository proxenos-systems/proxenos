# Proxenos fleet SSH — the one-pager for design-partner conversations

> Extracted at the gortyn/phase-2 close (2026-09-01, workspace `0.25.0`) from
> the PRD's competitive analysis
> ([phase-2-ssh-stream-bridge.md](phase-2-ssh-stream-bridge.md) §Competitive
> analysis, §Honest limits, decision 7) and the threat-model review's
> qualifications ([threat-model-review.md](threat-model-review.md) N8). Every
> claim below is one the tree can back; the qualifications box is part of the
> pitch, not a footnote to it.

## Distilled contrast

Tailscale SSH works by **becoming the SSH server**: tailscaled answers the
connection, the control plane decides who may connect, and session recording
exists as a feature because a terminating agent can see everything.

Proxenos works by **becoming only the wire**: stock `ssh` authenticates to
stock `sshd`, both of SSH's trust anchors intact — real publickey auth against
real `authorized_keys`, real host keys pinned under channel auth — through a
stream we relay but cannot read.

Theirs is a guarantee of **policy**: nothing is seen unless configured. Ours
is a guarantee of **architecture**: there is nothing that can be configured
to see.

> **Their policy says won't. Our architecture says can't.**

## The wedge question

Ask any vendor: *"Who in your architecture **could** read a session if policy
allowed it?"*

Our answer is **nobody off your own machines**. There is no intermediary,
and no party off the two endpoints: the only components that could are the
two daemons on the endpoints themselves — ours on the machine that already
runs your `ssh`, and ours beside the `sshd` it fronts — the same trust you
already place in that `ssh` and that `sshd`. After an honest first pin, not
even our own target-side component going bad can read or redirect the
session: it can splice the stream to an impostor `sshd`, but the pinned
host-key check fails at your end, before a byte flows. In a terminating-agent
model that sentence is unwritable, because compromising the node agent *is*
owning the endpoint. The scope of that claim, stated first by us:
Qualifications 1.

Discipline: never claim Tailscale reads sessions — recording goes to
customer-run recorder nodes. The claim is **capability-existence**, which is
stronger and unrebuttable.

## Tailscale SSH, precisely

- **Not MITM.** No intermediate party sees anything; the wire is encrypted end
  to end *to the terminating agent*. The precise name is **endpoint
  substitution**: tailscaled owns the server end of the protocol, and both of
  SSH's native trust anchors are consumed — user-key possession is replaced by
  tailnet identity adjudicated at the control plane, and host-key verification
  becomes vestigial.
- **Why they had to.** Given their constraints — identity from control plane +
  IdP, zero host configuration, central policy, recording — owning the server
  end follows necessarily. Recording is a knob that exists because termination
  exists.
- **Our inversion** is transport substitution strictly *below* SSH: plaintext
  visible to exactly the vanilla set `{client, sshd}`; host keys meaningful.
  Today your signatures stay with stock `ssh` and your own agent; next, the
  agent plane brokers each signing decision without replacing SSH's
  signatures (gortyn/phase-3).
- **Blast radius.** Compromise of their control plane or IdP approximates
  fleet-wide SSH access (tailnet lock narrows rogue-node injection, but policy
  and identity still originate there). Compromise of our coordinator can
  delay, deny, and see who talks to whom — it can never grant, because it
  never signs and never enforces. We say the rest ourselves: a withheld
  snapshot stalls updates inside the poll bound, an absent coordinator costs
  availability, and the membership metadata it publishes is metadata it
  sees; optional grant-set carriage (`future/0102`) would add the joined
  access graph to that view. *(2026-12-27: it was built otherwise. Seats hand the
  set to each other and no coordinator carries it, so the graph does not join
  that view.)*
- **Concede honestly.** Their ACL UX — one policy file, central push, instant
  everywhere — is genuinely better for org-scale management until an
  organization key authority exists (`future/0038`). Their session recording
  is a real enterprise feature we structurally refuse: a different buyer, and
  the honesty line below sorts buyers early.

## Aperture — the same use case, the inverted thesis

Tailscale's AI gateway authenticates by tailnet identity and forwards every
request through one box. In its default/override mode that box stores and
injects a configured credential; in [passthrough mode](https://tailscale.com/docs/aperture/how-to/use-passthrough-mode)
it forwards each client's own credential, with an optional fallback to the
configured key. Whichever mode is on, the gateway necessarily sees every
prompt and response in plaintext — it is the box the request transits.
Revocation there is grant-shaped, to be fair: model and MCP access is
deny-by-default and
[revoked by narrowing or removing grants](https://tailscale.com/docs/aperture/how-grants-work),
not only by removing a user from the tailnet. Proxenos is the same grant
shape with no box: keys brokered locally under phone-rooted attenuation, a
blind coordinator, revocation by phone-approved grant omission or narrowing
or by device detach, and no remote gateway in the traffic path at all.
Aperture is the strongest demand validation we could ask for (key sprawl,
agent credentials, MCP auth injection — generally available since 2026-08-26,
proving the pain) and the architecture our PBC charter exists to oppose.
Expect both objection scripts: theirs, "who manages policy centrally?" (today
per-node grants; tomorrow `future/0038`); ours, "name the box where your
prompts transit in plaintext, and who holds its keys."

## The honesty line and the concession

**Decision 7, verbatim for sales use:** if session *content* recording is a
hard requirement, Proxenos is structurally the wrong product and Teleport is
the right one; what we offer instead is content-blind flow audit today, and
per-signature auth audit with hostname context when the agent plane lands
(gortyn/phase-3).

**Not an L3 VPN.** This is a single-protocol bridge, and a user who wants "all
my devices on one flat network, any TCP/UDP app" is better served by Tailscale
today — say so plainly when asked. Coexistence is fine: proxd runs happily
over a tailnet. The competition is for the trust root, not the packets —
theirs is the coordination server plus your IdP; ours is a Secure Enclave in
your pocket.

## Qualifications we state ourselves

Unrebuttable because we said them first (threat-model review N8):

1. **The pinning dividend is scoped to a target-side proxd compromised
   AFTER an honest first pin — not the first pin itself, not a
   root-compromised target, and not the daemon on your own dialing machine.**
   The first pin is silent: your dialing daemon records whatever host keys
   the target seat's daemon serves over the already mutually-authenticated
   stream, keyed by that seat's device identity — first connect trusts a
   named, authenticated seat's own daemon, not the path, and nothing prompts.
   A target-side daemon already compromised at first contact can therefore
   pin an impostor key. A target compromised at root reads its real `sshd`
   host key and passes the pin. And the daemon on your dialing machine serves
   both the byte stream and the known-hosts answer your `ssh` verifies
   against, so it can substitute both — it is on your own machine, it holds
   exactly the trust your `ssh` binary holds, and we name it as a local trust
   boundary rather than pretend otherwise. What survives all of that: after
   an honest pin, our own target-side component going bad cannot defeat an
   anchor it did not supply.
2. **Delivery.** A courier that withholds a newer grant set extends every
   grant in the installed set for its remaining TTL. Not minting, widening, or
   extending — but authorization the operator has withdrawn, still honoured
   until the file lands. Today the courier is a hand-carried file; coordinator
   carriage (`future/0102`) takes the courier out, and the shared poll
   interval is the other lever on how long that window stays open.
   *(2026-12-27: `future/0102` was built from seat to seat, not through a
   coordinator.)*
3. **Envelopes.** The no-minting guarantee is scoped to *grants*. Seat-signed
   capability envelopes are a different plane, and the mesh's node-to-node
   ingress is envelope authority: any member seat can read any peer's audit
   log on its own signature — the recorded flat-membership posture.
4. **The binary.** The guarantee is stated over *keys*. The enforcing code
   ships under a key Proxenos holds (one pinned update-signing key); whoever
   holds it ships a `proxd` whose verify call is a no-op. The release/updater
   key is a separate trust root and is named as one.

## What the real fleet showed (gortyn/2.4)

The full stock `ssh`, `scp`, `sftp` and `rsync` matrix ran through the bridge
in both directions on the mac-dev/odin-dev pair — one leg behind carrier
CGNAT — and to frigg from both dialers; VS Code Remote-SSH on both
mac-dev/odin-dev directions; paired bridge proofs to fulla. Every Linux/macOS
seat in the six-seat fleet had `sshd` bound to loopback only, reachable off
the box only over the mesh. A live session survived a Wi-Fi-to-cellular flip.
A revoked grant tore down a held session within a millisecond of the new set
installing on the target — two consecutive rows on the target's own audit
chain, install then close, 0.527 ms apart; ratified at ≤ 250 ms, with the
instrument's qualification stated in the record — and the held client on the
dialer exited (rc 255) on its own clock, never differenced against the
target's. Numbers and the three retained findings:
`results/M2.4-real-fleet.md`.
