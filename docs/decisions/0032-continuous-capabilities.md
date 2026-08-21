# ADR 0032 — Continuous capabilities as a second grant class

> **Status:** Draft
> **Date:** 2026-08-18
> **Depends on:** ADR 0031 (what a grant attaches to). This ADR specifies the
> *shape* of a continuous capability; ADR 0031 specifies its *subject*.
> Nothing here re-specifies the principal.
> **Related:** ADR 0034 (the approval tier a widening grant requires),
> `future/0097` (the suppression model and its scoping). That entry records
> that this ADR owes the teardown primitive for non-SSH continuous
> connections; decision 6 discharges that debt.
> **Provenance:** Recorded 2026-08-18 out of the Proxenos × nono assessment,
> where the question "could Proxenos grant audio in/out, display, SSH and
> models to a particular agent, revocable from a phone?" met a model that has
> a shipped answer for two of those four and no vocabulary at all for the
> other two.

## Context

### What the grant lattice assumes today

Every variant of `CapabilityGrant` mediates a **discrete act the daemon can see
and refuse individually**. `SandboxExec` gates one exec. `NetworkPolicy` is
re-checked by the egress proxy on *every* CONNECT. `CredentialUse` gates one
use of one credential through one operation. `MeshInference` gates a request.
The audit chain's strongest property — that an entry records *what authorized*
the act, not merely that the act happened — is a direct consequence: there is an
act to attribute, and the daemon was in a position to say no.

Grants also carry a **spend**. The grant plane holds a seat-local use-count
ledger, and `GrantPlane::verify` treats a spend as the last step of a
successful check. The abstraction assumes uses are countable.

A microphone does not fit any of that. Neither does a screen. Once a capture
stream is running it produces bytes indefinitely with no further decision point,
nothing to count, and — if the daemon has handed a device handle across the
sandbox boundary — nothing it can revoke short of destroying the sandbox.

### The precedent the model already contains

This is less novel than it first appears, and the ADR should not pretend
otherwise. **PTY attach (v1.0/8.1) is already a continuous stream**, and it was
resolved carefully:

- It extends the control frame oneof (`pty_output = 13`, `pty_input = 14`,
  `pty_resize = 15`, `pty_close = 16`) and takes **no new port**, on the grounds
  `invariants.md` §Sandboxing records — "PTY I/O is the same interactive-scale
  traffic class as `exec_output`."
- It adds **no new authority**: tag 91 is gated exactly like `SandboxExec`
  (tag 45), refusals answer before the mode switch, and the post-switch frames
  are deliberately minimal — terminal bytes and resizes only — so the property
  is structural rather than a runtime check.
- It audits through the **existing** `sandbox.exec_*` kinds with an append-only
  `tty` payload field. No new kind was registered.

So the system already accepts a continuous stream audited at
establishment-granularity rather than per-byte, and it already declined to spend
a port or a grant variant on one. Any argument that continuous capabilities are
categorically inadmissible has to explain why PTY attach was admissible.

The honest distinction is **direction**, not continuity. A PTY attach is the
owner observing a sandbox they created, over a channel they initiated, carrying
data the sandbox already had. A microphone grant is the *reverse*: the sandboxed
workload reaching outward to capture the owner's physical environment, including
people who never consented to anything and are not party to the trust model at
all. That reversal — not the byte rate — is what makes this its own ADR.

### What exists in the tree today: nothing

Verified at `005d054`/`0.24.1`. There is no audio, video, display, or device
plumbing anywhere: no `/dev/snd` or `/dev/video` handling, no PipeWire or
PulseAudio, no TCC or `AVCaptureDevice` or ScreenCaptureKit reference, no
capture crate. `Mount` has exactly four variants — `Bind`, `Tmpfs`,
`DaemonSocket`, `InferenceSocket` — and none of them is a device. `proxd`'s
macOS entitlements file requests exactly one entitlement,
`com.apple.security.virtualization`.

The VM tiers make the gap structural rather than incidental: a `DnsAllowList`
sandbox on macOS is a **NIC-less AVF guest** with only `lo`, and the
cross-platform VMM survey (`future/0053`) states the ask plainly — "the guest is
NIC-less with no GPU/display." The `SeparateKernel` tier has no device to pass
even if the model wanted to pass one.

### The port bar is documented and strict

`invariants.md` §Sandboxing states it in terms this ADR must argue against
rather than around:

> **Opening any further port requires the same data-plane justification** — a
> documented design decision, never casual; the default for new operations
> remains "extend control frames."

The bar itself is "high-throughput, concurrent, opaque bytes" that would
head-of-line-block control I/O. Egress (52001) and inference (52002) cleared it.
PTY deliberately did not, being interactive-scale. Continuous media is the first
candidate since inference that clears it on arithmetic: 48 kHz 16-bit stereo PCM
is ~1.5 Mbit/s sustained per stream and screen capture is an order of magnitude
above that, both concurrent with control traffic and both indefinite.

### Why this is the most dangerous capability in the system

A microphone or screen grant is the one authority where the blast radius extends
beyond the operator's own data to third parties, where the operator is least
likely to remember what they granted six weeks ago, and where the harm from a
forgotten grant is silent and continuous. It deserves a stricter posture than
the lattice's uniform treatment would give it, and this ADR says so explicitly
rather than leaving it to a future UI decision.

## Decision

### 1. The class exists, and the axis is mediation, not duration

Define two grant shapes and use these words in the codebase and the docs:

- **Act-mediated** — the daemon observes and may refuse each consequential use.
  Every grant variant shipped today.
- **Stream-mediated** — the daemon observes establishment and teardown, and may
  terminate, but does not adjudicate each byte. PTY attach is the first member,
  retroactively; continuous device capabilities would be the second.

Framing the class by *mediation* rather than by *continuity* keeps PTY attach
inside the model instead of an unexplained exception, and it makes the
security-relevant question explicit: what does the daemon still retain?

**Rejected framing:** "continuous vs discrete." It puts PTY on the wrong side of
the line by byte rate and tells you nothing about what enforcement survives.

### 2. The daemon stays in the path. Device-handle passthrough is refused

A stream-mediated capability is admissible **only** where the daemon carries the
bytes. Passing a file descriptor, device node, or platform capture handle across
the sandbox boundary is refused — typed at create, never a silent downgrade,
matching the ADR 0026 posture for unenforceable mounts.

The rationale is that everything the class retains depends on it. With the
daemon relaying, it keeps: the ability to stop mid-stream on revocation, the
open/close events worth auditing, a place to run the heartbeat of decision 3, a
byte counter, and the guarantee that the sandbox's view of the device is
whatever the daemon chose to send. With a handle passed across, it keeps none of
those, and revocation collapses to destroying the sandbox — which is not
revocation of a capability, it is termination of a workload.

This is also what makes decision 4 possible, so it is load-bearing twice.

### 3. Audit at establishment and denial; a heartbeat re-checks, and does not log

- **Audited:** stream open (with the authorizing grant, per the existing
  attribution discipline), stream close with a reason, and **any heartbeat that
  denies**. Denials are the interesting events and they are rare.
- **Not audited:** the heartbeat's successful re-checks. The invariants already
  record the reasoning for an adjacent case — polling "would buy staleness
  insurance with indefinite audit growth" — and an audio stream open for an hour
  at a 15-second cadence would write 240 identical entries whose only content is
  "still permitted."
- **Audit kinds:** extend the existing `sandbox.*` family with a new
  registered kind rather than overloading `sandbox.exec_*`. PTY attach was right
  to reuse `exec` — an attach *is* an exec-shaped act against a sandbox the
  owner made. A capture stream is not, and conflating them would make the one
  authority an operator most wants to review indistinguishable in the log from
  routine command execution. This is the one place this ADR spends a new kind.

The **heartbeat cadence is the design parameter that sets revocation latency**,
and it must be stated as a number in the implementing PRD, not left to
implementation. It bounds the worst case in decision 6.

### 4. Both tiers, identically — because the guest never gets a device

Decision 2 makes the tier question dissolve. The guest does not need a device;
it needs a stream. A NIC-less AVF guest with no display can receive relayed
capture bytes over a daemon-carried channel exactly as a container can, because
in both cases the daemon is the one holding the platform capture handle on the
host side.

This is the decision this ADR most wants on record, because the alternative was
genuinely bad: a container-tier-only answer would hand **the most invasive
authority in the system to the weakest boundary**, and would push any operator
who wanted audio to drop out of the VM tier to get it. Refuse that shape
outright. If a platform cannot support the relay on a given tier, the capability
is refused typed on that tier — never silently downgraded, and never quietly
available only where isolation is weakest.

### 5. Transport: one media data-plane port, argued when built, not reserved now

Continuous media meets the documented data-plane bar on throughput and
concurrency in a way PTY explicitly did not, so a dedicated per-sandbox listener
is the defensible answer rather than multiplexing PCM into
`SandboxControlFrame`. But:

- It is **one** media port for all device classes, multiplexed by a typed
  stream header — not a port per device. The 9p plane's port-per-share choice
  (52003–52006) is the wrong precedent here; the vp9fs single-port-multiplexed
  choice is the right one.
- The port is **not reserved by this ADR**. Reserving numbers for unbuilt
  features is how a port range becomes archaeology. The implementing phase makes
  the argument against the bar in its own decision record, with measured
  throughput, and takes the next free number then.
- The in-guest side is a socket the entrypoint exposes at a fixed loopback
  address, following the inference channel's shape rather than inventing a
  second idiom.

### 6. The daemon closes its own relay. This ADR owns the teardown primitive

Revocation of a stream-mediated capability means the daemon closes the relay,
writes the close with a revocation reason, and does not reopen.

**The mesh supervisor sweep is not the mechanism, and an earlier draft of this
decision wrongly credited it.** Two facts from the tree:

- The sweep's grant-coverage clause is **scoped to `ConnKind::Ssh`** (the sweep
  in `proxenos-mesh`'s `supervisor`). Its first two clauses — membership loss and
  relay de-authorization — are kind-agnostic, but grant-coverage loss tears down
  only SSH connections. The scoping is deliberate and correct: presence, a2a,
  coord and inference are not grant-covered in the general case, so an unscoped
  clause "would close nearly every connection on the mesh."
- More to the point, **a local media relay is not a mesh connection at all.**
  Decision 2 puts the daemon in the path: host capture API → proxd → per-sandbox
  media channel → workload. Both ends are local. The sweep operates on the
  registry of *peer* connections and has no jurisdiction here.

So the teardown primitive this class needs is not an extension of the sweep, it
is **the daemon closing a relay it already owns** — which decision 2 guaranteed
it can always do. That is the second time decision 2 pays for itself, and it is
why device-handle passthrough had to be refused: with a handle passed across
there would be no relay to close, and this decision would have nothing to offer.

The paths, corrected:

- **Primary** — the daemon's own verdict re-check (the decision-3 heartbeat)
  observes the authority is gone and closes the relay. This is not a backstop;
  for a local stream it is *the* mechanism, and the cadence is therefore the
  revocation-latency guarantee rather than a safety margin. Decision 3's demand
  that the cadence be a stated number is load-bearing for exactly this reason.
- **Immediate, where available** — a suppression arriving while a stream is open
  should close it on arrival rather than waiting for the next heartbeat. The
  daemon is already the party notified; the heartbeat bounds the worst case if
  that notification is missed.
- **Membership loss** — kind-agnostic in the sweep, so a peer losing membership
  still tears down anything cross-seat.

**The debt `future/0097` records against this ADR is discharged as follows: for
local relays the primitive is daemon-side relay close, specified above, and the
sweep is deliberately not extended.** If cross-seat media is ever built — an
agent on one seat capturing a device on another — that stream *is* a mesh
connection and inherits the SSH-only gap. Extending the clause would not be
deleting a conjunct: it fires on a non-empty `admitted_services`, and that list
is written in exactly one place, the `Event::SshAdmitted` arm, which refuses a
non-`Ssh` entry. A media connection kind would need its own admission event, its
own recorded services, and a `retains`-equivalent on its handler. That cost
belongs to the phase that builds cross-seat media; this ADR does not pre-pay it.

One inherited property to carry forward if that day comes: the clause kills the
**whole connection** when any admitted service loses coverage, because there is
no per-stream teardown primitive at that layer. A media stream sharing a
connection with anything else would take it down too — an argument for the
dedicated media channel of decision 5 over multiplexing onto an existing mesh
connection.

### 6a. Revocation is subtractive, and the approval tier follows its scope

Align with `future/0097`'s model rather than describing a second one. Revocation
is **not** expressed on the fast path by installing a grant set that omits the
capability: `GrantPlane::install_if_greater` refuses any candidate whose `seq`
is `<= installed` (`RollbackRefused`), so revocation can never be a rollback,
and composing a fresh higher-`seq` set is a phone ceremony — the slow path this
ADR is trying to avoid for an in-flight microphone. Omission in a newer set
remains the durable expression; a suppression is the fast one.

Effective authority is `installed ∩ ¬suppressed`, where a suppression is a
separate signed artifact with **no encoding for *add***. A media capability is
suppressed, and the relay closes.

The approval tier follows `future/0097`'s scoping, and an earlier draft of
this decision overstated it:

- **Touch alone** — suppression scoped to the endpoint the human is physically
  at. Sufficient to stop a microphone *on that machine*, which is the common
  incident-response case: you are standing in front of the seat that is
  listening.
- **PIN + touch** — fleet-wide suppression, distributed to every seat. Required
  to stop a stream on a *different* machine than the one being touched.
- **Phone** — required to *lift* any suppression, and required to grant the
  capability at all per decision 7. A screenless factor may set a suppression
  and may never clear one.

The asymmetry is deliberate and correct: the operation you want trivially easy
is the one that takes authority away.

### 7. Widening requires the phone, expiry is mandatory and finite

Continuous device capabilities are the strictest case in the lattice:

- **Phone-tier approval always.** A screenless token may never *grant* one. This
  follows from the direction-of-authority rule, but it is worth restating here
  because the temptation to make "just let it hear you" a one-touch convenience
  will be strong.
- **A finite expiry is mandatory** — the grant format must make an indefinite
  continuous capability unrepresentable, not merely discouraged. A capability
  that captures a room should not be expressible as "forever" in a signed
  artifact; if the operator wants it next month they can approve it next month.
  The set-level staleness ceiling is *not* a substitute: it expires the whole
  set on a cadence the signer chose for unrelated reasons.
- **Approval must name the device class in terms the approver understands**, and
  the phone's diff must render a change *to* a capture capability as prominently
  as it renders a new one. Widening a grant from "microphone" to "microphone and
  screen" is the change most likely to be skimmed.

### 8. The in-use indicator must be the operating system's, never ours

An indicator drawn by the Proxenos app is worthless against the threat it
purports to address: anything that has compromised the app can suppress it, and
the app is by design an ordinary IPC client with no authority. The trustworthy
indicator is the platform's own — the macOS orange dot and menu-bar entry, drawn
by the window server outside any application's reach — because proxd cannot
forge it.

Therefore: **rely on the OS indicator, do not build a competing one**, and treat
its absence as a property of the capability rather than a gap to paper over. The
app may *explain* the OS indicator and attribute it to a named agent, which is
genuinely useful and is not a security claim. On a platform with no trustworthy
indicator, the capability is weaker, and that must be said in the approval
surface rather than discovered later.

### 9. Platform asymmetry is a labelled partial, not a hidden one

macOS TCC, Linux PipeWire/PulseAudio/ALSA, and Windows WASAPI plus Graphics
Capture share no abstraction worth pretending to. A first implementation will
cover one platform. That is acceptable; presenting it as complete is not. Per
the standing convention, cross-platform coverage lands as numbered end-of-phase
milestones, and the capability reports itself unavailable — typed — on
platforms not yet covered.

**The macOS TCC problem is the hard one and is called out now rather than
discovered:** TCC grants are per-`(binary, resource)`, so the operating system's
grant is "proxd may use the microphone" — strictly coarser than any capability
Proxenos would issue. Three consequences follow. The capability lattice becomes
the *only* subdivision of that grant, so a proxd compromise yields the
microphone for every agent at once. `proxd` is a background per-user daemon and
cannot reasonably drive a TCC consent prompt, which today only requests
`com.apple.security.virtualization` — so the prompt has to come from the app,
and the daemon has to behave correctly when the app has never run. And the OS
attributes the capture to *Proxenos*, not to the agent, so the OS indicator can
say "something in Proxenos is listening" but never which agent. Decision 8's
attribution UI is the only thing that closes that gap, and it is advisory.

## Hard-requirement blocks

### Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| Capture media (audio/screen frames) | The operator's physical environment and screen contents, including third parties | Host platform capture API → proxd relay → per-sandbox media channel → the workload | **Not stored by proxd.** Relayed in memory, never written to disk, never to the audit chain | Lifetime of the stream; buffers dropped at close |
| Stream lifecycle events | Open, close, close reason, authorizing grant, agent principal, device class | proxd → the audit chain | `audit_entries` | Audit-log retention; append-only, never rewritten |
| Heartbeat denials | Grant id, denial reason, timestamp | proxd → the audit chain | `audit_entries` | As above |
| Byte counters | Per-stream totals, no content | proxd memory; reported on close | The close audit payload | As above |

The load-bearing row is the first: **captured media is never persisted by
Proxenos and never enters the audit chain.** Recording what a microphone heard
in order to prove a microphone was used would be a far worse outcome than the
problem it solves.

### Custody table

Not applicable — no key material or credential custody is in scope. The captured
media is sensitive but it is not key material, and it is covered by the data
inventory above.

### Approval surface

Mandatory here: this changes what a human authorizes.

| Question | Answer |
|---|---|
| What exactly does the approver see? | The agent principal by its approver-side name, the device class in plain words ("microphone", "screen"), the isolation tier, and the mandatory expiry as a wall-clock date — not a duration, which is easy to misread |
| Can a compromised composer change what is signed without changing what the approver sees? | It must not be able to. The device class and expiry must be structural fields the phone renders directly, never opaque bytes the composer summarizes — this is the gortyn/1.1 lesson (a renderable class over an opaque binding) and it applies with more force here than it did there |
| Is it a diff or an inventory? | A **diff**. Adding a capture capability to an agent that already holds others must render as an addition, not as a list of N capabilities in which one is new |
| Where does human-readable naming come from? | Approver-side. The agent's petname is held on the signing device per ADR 0031; the device class is a closed enum rendered by the phone from its own strings, never free text carried on the wire |

### Disclosure

**No user-visible change** — this ADR proposes and decides nothing built. When
an implementing phase lands, it discloses in the changelog and in the release
note, and the OS-level consent prompt it necessarily triggers is itself the most
visible disclosure surface.

## Consequences

- The grant lattice gains a documented second shape, and PTY attach is
  retroactively explained by it rather than standing as an exception.
- One new `sandbox.*` audit kind, taking the registered total to 58 when built.
  The kind set stays append-only.
- One new data-plane port when built, argued in its own decision record against
  the documented bar, multiplexed across device classes.
- The VM tier keeps parity with the container tier for this class, which
  preserves the property that choosing stronger isolation never costs
  capability — a property worth more than the feature itself.
- The grant format must be able to express a mandatory finite expiry, which is
  a v6-or-later schema concern and should be checked against whatever ADR 0031
  and ADR 0035 land, since they are already cutting one schema event.
- **Revocation latency for this class is a daemon-side property, not a mesh
  one.** The heartbeat cadence of decision 3 *is* the guarantee, so it becomes a
  reviewable security parameter rather than an implementation detail, and it
  must be exercised in isolation at close (acceptance criterion 1a). The mesh
  supervisor's grant-coverage sweep stays `ConnKind::Ssh`-scoped and is
  untouched by this ADR.
- Cross-seat media is deliberately out of scope and carries a named, priced debt
  (its own admission event, recorded services, and a `retains`-equivalent) that
  its implementing phase inherits rather than discovers.
- A macOS implementation makes proxd a TCC subject for the first time, which
  changes its install and consent story and touches the signing posture.
- Proxenos would hold, for the first time, a capability whose misuse harms
  people who are not its users. That deserves to be stated in the consequences
  and not only in the design.

## Alternatives considered

**Refuse continuous capabilities entirely.** Clean, and it keeps every grant
act-mediated. Rejected because PTY attach already breached it and the model is
better off naming the class than maintaining an unexplained exception — and
because the capability is genuinely wanted, so refusing it here means it arrives
later without a design.

**Pass a device handle into the guest.** Simplest to build, best latency, and
how essentially every desktop sandbox does it. Rejected in decision 2: it
forfeits revocation, mid-stream termination, and the audit events, leaving
sandbox destruction as the only lever. The performance argument is real and does
not outweigh losing the enforcement point.

**Container tier only.** Tempting because the platform APIs are closer to hand
there. Rejected in decision 4 as the worst available outcome — it inverts the
relationship between isolation strength and capability, and it would quietly
push operators toward the weaker tier.

**Per-sample or per-frame auditing.** Would preserve literal per-act
attribution. Rejected on the same grounds the invariants already reject polling:
indefinite audit growth, for entries whose content never varies. The heartbeat
plus open/close plus denial-logging captures the decisions without the volume.

**Reserve the port number now.** Rejected in decision 5. Reserved-but-unused
numbers accumulate and then constrain later designs for no benefit.

**Build our own in-use indicator.** Rejected in decision 8 — forgeable by
exactly the adversary it would be defending against, and it would compete
visually with the trustworthy OS indicator.

**Treat these as `FilesystemRead` over a device path.** Rejected: it would make
the most sensitive authority in the system indistinguishable from reading a
file, both in the grant and in the audit.

## Acceptance criterion

When an implementing phase is proposed, it closes against:

1. A recorded capstone on real hardware: a grant issued from the phone, a stream
   established into a **`SeparateKernel`** sandbox, capture flowing, then two
   suppressions recorded separately — **touch-only at the capturing seat**, and
   **PIN + touch from a different owned endpoint** (fleet-wide, per
   `future/0097`'s scoping) — each terminating the stream, with the elapsed time
   from press to last byte recorded as a number in both cases. The second is the
   one that exercises delivery; the first is the one that must be fastest.
1a. A recorded run of the heartbeat path in isolation: the suppression
   notification suppressed, proving the stream still closes within one stated
   cadence. Without this the primary teardown path of decision 6 is untested and
   the latency guarantee is a claim rather than a measurement.
2. A demonstration that device-handle passthrough is refused typed, on a
   platform where it would otherwise be the easy path.
3. Zero new IPC oneof tags in the RPC plane; exactly one new `sandbox.*` audit
   kind; the data-plane port argued in its own decision record with measured
   throughput.
4. An indefinite continuous grant proven unrepresentable in the signed format —
   a refusal test, not a validation rule.
5. The tier-unavailable and platform-unavailable states each exercised as
   first-class tested outcomes, not left as untested error paths.
6. The approval-surface answers above re-verified against the format as built,
   including a demonstration that a swapped device class changes what the phone
   renders.
