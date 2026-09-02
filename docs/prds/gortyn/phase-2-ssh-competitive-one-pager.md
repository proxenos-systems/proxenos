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

In the honest architecture our answer is no terminating intermediary. After
an honest first pin, the pin adds a narrower compromise dividend: a
later-compromised target-side proxd can splice the stream to an impostor sshd,
but the dialer's host-key check fails.
The dialer-side proxd is an explicit local trust boundary because it controls
both the ProxyCommand stream and tag 103's pin response; compromising it can
substitute both. In a terminating-agent model, compromising the target agent
itself owns the endpoint.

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
- **Our shipped phase-2 inversion** is transport substitution strictly *below*
  SSH: plaintext visible to exactly the vanilla set `{client, sshd}`;
  signatures remain with stock SSH and its existing agent; host keys stay
  meaningful. gortyn/phase-3 plans to mediate signing decisions without replacing
  SSH's signatures.
- **Blast radius.** Compromise of their control plane or IdP approximates
  fleet-wide SSH access (tailnet lock narrows rogue-node injection, but policy
  and identity still originate there). Compromise of our coordinator confers
  no SSH mint or admission authority: it never signs or enforces. It can still
  withhold membership state and impair availability, and it observes the
  coordination metadata it necessarily handles; optional future grant-set
  carriage would additionally disclose the joined access graph (`future/0102`).
- **Concede honestly.** Their ACL UX — one policy file, central push, instant
  everywhere — is genuinely better for org-scale management until an
  organization key authority exists (`future/0038`). Their session recording
  is a real enterprise feature we structurally refuse: a different buyer, and
  the honesty line below sorts buyers early.

## Aperture — the same use case, the inverted thesis

Tailscale's AI gateway authenticates by tailnet identity and forwards every
request. Its default/override provider mode stores and injects a configured
credential; [passthrough mode](https://tailscale.com/docs/aperture/how-to/use-passthrough-mode)
forwards each client's credential instead, optionally with a configured
fallback. Either way the gateway necessarily sees every prompt and response in
plaintext. Model and MCP access is deny-by-default and
[revoked by narrowing or removing grants](https://tailscale.com/docs/aperture/how-grants-work),
not only by removing a user from the tailnet. Proxenos brokers keys locally
under phone-rooted attenuation with a blind coordinator; revocation is a
phone-approved grant omission/narrowing or device detach, and no remote gateway
sits in the traffic path. Aperture is the
strongest demand validation we could ask for (key sprawl, agent credentials,
MCP auth injection — a product generally available since 2026-08-26, proving
the pain) and the architecture our PBC charter exists to oppose. Expect both
objection scripts: theirs, "who manages policy centrally?" (today per-node
grants; tomorrow `future/0038`);
ours, "name the box where your prompts transit in plaintext, and who holds its
keys."

## The honesty line and the concession

**Decision 7's sales line, with the shipped/planned boundary explicit:** if
session *content* recording is a hard requirement, Proxenos is structurally the
wrong product and Teleport is the right one. gortyn/phase-2 ships content-blind flow
audit; per-signature authorization audit with hostname context belongs to the
still-open phase-3 agent plane.

**Not an L3 VPN.** This is a single-protocol bridge, and a user who wants "all
my devices on one flat network, any TCP/UDP app" is better served by Tailscale
today — say so plainly when asked. Coexistence is fine: proxd runs happily
over a tailnet. The competition is for the trust root, not the packets —
theirs is the coordination server plus your IdP; ours is a Secure Enclave in
your pocket.

## Qualifications we state ourselves

Unrebuttable because we said them first (threat-model review N8):

1. **After an honest first pin, the pinning dividend holds against a later-
   compromised target-side proxd, not every proxd and not a root-compromised
   target.** First connection is trust on first use: an already-compromised
   target-side proxd can supply and pin an impostor key. After an honest pin, a
   target compromised at root can still read its sshd host key, and a
   compromised dialer-side proxd controls both the stream and the pin response,
   so either can substitute both. The narrower dividend is that a later-
   compromised target-side transport component alone cannot defeat the
   previously supplied SSH trust anchor.
2. **Delivery.** A courier that withholds a newer grant set extends every
   grant in the installed set for its remaining TTL. Not minting, widening, or
   extending — but authorization the operator has withdrawn. Coordinator
   carriage (`future/0102`) removes hand-carried distribution; lowering the
   shared poll interval is a separate delivery-latency lever.
3. **Envelopes.** The no-minting guarantee is scoped to *grants*. Seat-signed
   capability envelopes are a different plane, and the mesh's node-to-node
   ingress is envelope authority: any member seat can read any peer's audit
   log on its own signature — the recorded flat-membership posture.
4. **The binary.** The guarantee is stated over *keys*. The enforcing code
   ships under a key Proxenos holds (one pinned update-signing key); whoever
   holds it ships a `proxd` whose verify call is a no-op. The release/updater
   key is a separate trust root and is named as one.

## What the real fleet showed (gortyn/2.4)

The full stock `ssh`, `scp`, `sftp`, and `rsync` matrix ran through the bridge
in both directions on the mac-dev/odin-dev pair — including one leg behind
carrier CGNAT — and to frigg from both dialers. VS Code Remote-SSH ran on the
two mac-dev/odin-dev directions; fulla had paired SSH bridge proofs. Every
Linux/macOS seat in the six-seat fleet had sshd bound to loopback only and was
reachable off-box only over the mesh. A live session survived a Wi-Fi-to-
cellular flip. In the revocation run the target's install and served-close
audit appends were 0.527 ms apart on one hash chain — the install row lands
after the sweep wake and the close row after the teardown, so that spacing
bounds revoke → teardown (RATIFIED ≤ 250 ms; the instrument qualification is
in the narrative); the held client separately exited rc 255 on the dialer,
whose clock is never differenced against the target's. Numbers and the three
retained findings: `results/M2.4-real-fleet.md`.
