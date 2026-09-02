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

Our answer is no one — including our own compromised component. A compromised
target-side proxd can splice the stream to an impostor sshd, but the pinned
host-key check fails at the client: SSH's own verification chain stands guard
even when the adversary is us. In a terminating-agent model that sentence is
unwritable, because compromising the node agent *is* owning the endpoint.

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
  visible to exactly the vanilla set `{client, sshd}`; signatures mediated, not
  replaced, by the agent broker; host keys meaningful.
- **Blast radius.** Compromise of their control plane or IdP approximates
  fleet-wide SSH access (tailnet lock narrows rogue-node injection, but policy
  and identity still originate there). Compromise of our coordinator
  approximates nothing: it distributes and names, it never signs or enforces.
- **Concede honestly.** Their ACL UX — one policy file, central push, instant
  everywhere — is genuinely better for org-scale management until an
  organization key authority exists (`future/0038`). Their session recording
  is a real enterprise feature we structurally refuse: a different buyer, and
  the honesty line below sorts buyers early.

## Aperture — the same use case, the inverted thesis

Tailscale's AI gateway authenticates by tailnet identity so API keys are never
distributed; the gateway holds the credentials and forwards every request —
which means it necessarily sees every prompt and response in plaintext, and
revocation means removing a user from the tailnet. Proxenos brokers keys
locally under phone-rooted attenuation with a blind coordinator; revocation is
device detach; no party exists that can read the traffic. Aperture is the
strongest demand validation we could ask for (key sprawl, agent credentials,
MCP auth injection — a product generally available since 2026-08-26, proving
the pain) and the architecture our PBC charter exists to oppose. Expect both
objection scripts: theirs, "who manages policy centrally?" (today per-node
grants; tomorrow `future/0038`);
ours, "name the box where your prompts transit in plaintext, and who holds its
keys."

## The honesty line and the concession

**Decision 7, verbatim for sales use:** if session *content* recording is a
hard requirement, Proxenos is structurally the wrong product and Teleport is
the right one; what we offer instead is content-blind flow audit plus
per-signature auth audit with hostname context from the agent plane.

**Not an L3 VPN.** This is a single-protocol bridge, and a user who wants "all
my devices on one flat network, any TCP/UDP app" is better served by Tailscale
today — say so plainly when asked. Coexistence is fine: proxd runs happily
over a tailnet. The competition is for the trust root, not the packets —
theirs is the coordination server plus your IdP; ours is a Secure Enclave in
your pocket.

## Qualifications we state ourselves

Unrebuttable because we said them first (threat-model review N8):

1. **The pinning dividend holds against a compromised proxd, not a
   root-compromised target.** A target compromised at root reads its own sshd
   host key; the pin then verifies an impostor that holds the real key. What
   the pin defeats is our own component going bad — the case a terminating
   agent cannot survive.
2. **Delivery.** A courier that withholds a newer grant set extends every
   grant in the installed set for its remaining TTL. Not minting, widening, or
   extending — but authorization the operator has withdrawn. (The poll-bound
   delivery phase; coordinator carriage, `future/0102`, is what moves it.)
3. **Envelopes.** The no-minting guarantee is scoped to *grants*. Seat-signed
   capability envelopes are a different plane, and the mesh's node-to-node
   ingress is envelope authority: any member seat can read any peer's audit
   log on its own signature — the recorded flat-membership posture.
4. **The binary.** The guarantee is stated over *keys*. The enforcing code
   ships under a key Proxenos holds (one pinned update-signing key); whoever
   holds it ships a `proxd` whose verify call is a no-op. The release/updater
   key is a separate trust root and is named as one.

## What the real fleet showed (gortyn/2.4)

Stock `ssh`, `scp`, `sftp`, `rsync` and VS Code Remote-SSH through the bridge
on a four-seat fleet, both directions including one behind carrier CGNAT;
every seat's sshd bound to loopback only, reachable exclusively over the mesh;
a live session surviving a Wi-Fi-to-cellular flip; a revoked grant tearing
down a held session 0.5 ms after the set installed on the target. Numbers and
the three retained findings: `results/M2.4-real-fleet.md`.
