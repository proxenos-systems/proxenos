# future/0041 — Phone-app packaging (one app or two) + third-party model surfacing

> **Status:** Deferred — trigger-bound (three named triggers below).
> **Severity:** Low — product/architecture decisions with a security argument;
> nothing broken today.
> **Date:** 2026-07-04 (recorded at the byzantion/1.5 close, from the operator's
> product read + the close's adversarial review).
> **Related:** the byzantion/phase-1 PRD M1.5 close text (the honest-close gaps
> this note carries forward); ADR 0014 (recovery reservation); ADR 0016
> (self-attested custody); `future/0022` (the capability envelope);
> `future/0035` (onboarding/recovery UX); invariants.md "the seat boundary is
> the mesh ingress".

Three related decisions the M1.5 close deliberately did NOT make:

## 1. One phone app or two (the "Proxenos Mesh" rename question)

The operator's instinct: the app should perhaps be "Proxenos Mesh" (the
everyday mesh client), with the Secure-Enclave custody surface as a "Proxenos
Root" pane. The counter-argument recorded at close: **the root tool's
smallness IS its strongest security property.** Proxenos Root is ~600 lines
of Swift, zero third-party dependencies, one screen — everything in that
process is inside the trust root's TCB, and iOS keychain access groups scope
the SE blob per-app, so a separate fleet app structurally cannot touch the
root (hardware-wallet-app vs wallet-in-the-browser). There is also no trusted
display on iOS: user presence authorizes a signature, not its content, so the
app's auditability is the only mitigation for what-you-see-is-what-you-sign.

**The reversible direction is staying separate** (a display-name change is one
build setting; absorbing Root as a pane later is easy; un-merging a grown app
is not). The bundle id `systems.proxenos.ProxenosRoot` anchors the keychain
item and effectively cannot change without a re-root — display names can.
**Triggers to decide:** the byzantion/phase-5 fleet UI, the Android app, or
the coordinator-era phone ceremony UX — whichever first forces a phone-app
strategy.

## 2. Root-pub QR-display (ceremony channel authentication)

The M1.5 ceremony moved artifacts by AirDrop and never independently
authenticated the root public key — the Mac trusted whatever `root-pub.sec1`
arrived, and the operator was never asked to compare fingerprints. "QR codes"
split by direction: **QR-DISPLAY of the root pub (output-only) is channel
authentication, nearly risk-free, and survives the coordinator era** — build
it first. QR-SCANNING of requests (input) adds a camera/parser attack surface
to the trust-critical app where the file flow already works — resist longer.
Snapshot-export UX beyond this is likely obsoleted by the phase-2 coordinator
(the phone signs, the coordinator distributes).

## 3. Third-party model surfacing on the phone

The desired UX: once a phone joins the mesh, third-party LLM chat apps browse
and use the mesh's models. The idiomatic shape is NOT a system model catalog
(none exists for third-party providers as of the M1.5 close) but an
**OpenAI-compatible localhost endpoint on the phone**, relaying over the mesh
to proxd's phase-7 unified endpoint — third-party apps already speak "custom
base URL" + `/v1/models`. The hard part is lifecycle: iOS suspends backgrounded
apps, so persistence means a Network Extension packet-tunnel provider (the
Tailscale pattern) — with the constraint that the mesh has NO overlay IP
(ADR 0015): any IP/DNS illusion is a phone-LOCAL adapter at the edge, never
mesh addressing. Invariant carried over: a loopback listener cannot attribute
which app called — the DEVICE is the seat (the existing "seat boundary is the
mesh ingress" posture; no per-app auth theater on localhost). This component
is emphatically not Proxenos Root (see §1). Android likely lands first
(foreground services / VpnService are friendlier). **Trigger:** the first
mesh-client phone app (post-coordinator, when a phone can actually consume
mesh inference).
