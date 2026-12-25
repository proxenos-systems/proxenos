# future/0041 — Phone-app packaging (one app or two) + third-party model surfacing

> **Status:** Open
> **Kind:** design-input
> **Severity:** low
> **Blocking:** None (operator, 2026-12-23, rr-recheck-gates-2): the triggers below decide when it
> comes up. It was hoisted 2026-10-06 to the track Apple-team cutover + the beta ring (T1+T2) of
> the release-readiness PRD (docs/prds/release-readiness/README.md), for its §1
> bundle-id question. The operator ruled 2026-10-05 to keep the production
> id with a separate `.beta` app record (the ids are `systems.proxenos.Root`
> and `systems.proxenos.Root.beta` since 2026-10-26), so the separate-app
> lean stands and §1 stays open. Recorded at the byzantion/1.5
> close: (1) one phone app or two — the "Proxenos Mesh" rename question; the
> root tool's smallness/zero-dep auditability is its strongest security property
> and staying separate is the reversible direction; (2) root-pub QR-DISPLAY as
> ceremony channel authentication (the M1.5 AirDrop channel was not
> independently authenticated) — build before any QR-scan input; (3) third-party
> model surfacing — RECONCILED PLAN recorded 2026-07-05 (two research rounds):
> phone-core crate behind a C ABI in an NE packet tunnel, loopback-only
> OpenAI-compatible adapter, the device-token admission gate (rotation-cost
> self-test; loopback-bind coupling = the named reopening condition on
> synthetic-IP), tracks A/B/C — Track A done at byzantion/4.3 (ADR 0017 + the
> ADR 0018 namespace); the iOS 27 September vehicle passed with Track B not
> started, so its iOS facts need re-verifying; surfacing is free (operator
> decision 2026-10-01; the one-token contract stands). Triggers: ~~phase-6 fleet
> UI~~ (EXAMINED at the phase-6 kickoff 2026-07-10 and re-deferred — the
> reconciled plan is phone-app product work, not the desktop fleet surface; the
> phase-6 PRD's non-goals record it) / the Android app / the first mesh-client
> phone app. The §1 PURCHASE-surface half resolved at the byzantion/phase-10
> kickoff (2026-07-22, ADR 0028 decision 5 — the bounded StoreKit exception in
> Root; see the §1 note); §1's one-app-or-two question otherwise stays open,
> §2/§3 unaffected.
> **Note:** (Original header text:) Deferred — trigger-bound (three named
> triggers below). Low — product/architecture decisions with a security
> argument; nothing broken today.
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
*Note 2026-10-26:* the production App ID that anchors the keychain item is
now `systems.proxenos.Root` (beta `systems.proxenos.Root.beta`), replacing
`systems.proxenos.ProxenosRoot` before any id was registered with Apple. The
house app keeps the old id until the release-readiness re-root (W3) mints a
fresh root under the new one.
**Triggers to decide:** the byzantion/phase-5 fleet UI, the Android app, or
the coordinator-era phone ceremony UX — whichever first forces a phone-app
strategy.

> **Partially resolved (2026-07-22, ADR 0028 decision 5 — the billing
> kickoff):** the PURCHASE-surface half. Proxenos Root gains a bounded
> StoreKit pane (byzantion/10.4): network egress ONLY to StoreKit + the
> entitlement-service origin; the signing/ceremony paths untouched and
> still offline; the pane UI-isolated from the custody surface. The
> operator's recorded call on the smallness trade: the FFI shim is
> well-quarantined, a second purchase-companion app is awkward product
> shape, and the purchase belongs in the app that owns the root (it
> computes `root_pub_hash` locally and binds in one call — `future/0043`
> §5's original assumption, restored). "Zero networking" is therefore no
> longer literally true of Root — the bounded-egress allow-list is the
> invariant that replaces it. The one-app-or-two question otherwise
> stays open.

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

## 3. Third-party model surfacing — the reconciled plan (2026-07-04/05)

Two research rounds (a clean-context deep-dive on post-cutoff iOS facts +
reconciliation against this repo's architecture) firmed the original sketch
into the plan below. The operator's release call: **iOS 27 (September GM) is
the vehicle for the third-party client feature** — the self-hosted/private
`LanguageModel` provider next to the launch cloud providers is the mindshare
play, and the original August target rolls into the Android v0 + iOS risk
retirement.

> **Operator decision (2026-10-01): surfacing is free.** The phone app and the
> local endpoint cost nothing to use. The reasons are the PBC charter and
> driving the network. There is no per-app metering and no developer revenue
> share, so the one-token-per-device contract below stands as written.
> Revenue comes from paid relays instead: ADR 0028's amendment, proposed
> 2026-10-01 and ratified 2026-10-15
> ([ADR 0028](../decisions/0028-relay-entitlement-and-subscription-tiering.md)).

> **Refreshed (2026-10-01): three facts in this section have moved.**
> - **Track A is done.** byzantion/4.3 bound `proxenos/inference/1`
>   ([ADR 0017](../decisions/0017-fleet-inference-data-plane.md)), and
>   [ADR 0018](../decisions/0018-cross-node-model-namespace.md) froze the
>   cross-node model namespace before any external read.
> - **The iOS 27 vehicle passed with Track B not started.** The September GM
>   came and went. No phone-core crate and no NE code exist in the tree, so
>   the release-vehicle framing above is history.
> - **The iOS facts below need re-verifying.** They come from the July
>   research rounds (2026-07-04/05), before the GM: the NE jetsam ceiling, the
>   cross-app loopback reachability, and the provider package's shape.
>   Re-check them before Track B starts.

**Architecture.** A lean **phone-core** Rust crate over the EXISTING seam
(`proxenos-ipc`'s `mesh` feature + `proxenos-mesh-cert`) behind a narrow
C ABI — the proven `ios/mesh-cert-ffi` pattern; NOT proxd feature-gated down,
NOT iroh-ffi's Swift bindings (one tokio runtime, one allocator, cert
handling never in Swift — the jetsam budget and the TCB both want this).
Hosted in an **NEPacketTunnelProvider** (the only sanctioned always-on
runtime on unmanaged iOS; jetsam ceiling ~50 MB soft with reported ~15 MB
regressions — treat as device-conditional). The adapter terminates HTTP
itself on **127.0.0.1** (loopback is exempt from local-network prompts;
inference traffic NEVER rides utun — no userspace TCP stack); hand-rolled
brutally-strict HTTP/1.1 + SSE relay (no axum in the extension), and it
forwards/synthesizes SSE keep-alive comments so long generations don't trip
client idle timeouts. The iOS 27 **`ProxenosLanguageModel` provider package**
wraps the loopback endpoint — SPM-distributed, no Apple gate, so the
September review risk concentrates entirely in the NE app (TestFlight covers
the developer audience if store review slips).

**The device-token contract (accepted, precisely framed).** A single
device-level bearer token is an **app-admission gate at the phone edge —
never principal attribution**. The host-listener invariant (one key that
names no caller, no seat/RBAC on proxd's listener; the IMDSv1 trap) governs
proxd; the phone differs
structurally (every installed app is a separate sandboxed principal on one
shared loopback). The built-in self-test is ROTATION COST: rotating = change
the string on the phone + re-paste in clients, nothing else moves; if
rotation ever touches mesh state, logs, or anything per-app, attribution has
crept in. Corollaries: ONE token per device (multiple tokens are per-app
attribution by the back door); constant-time compare; the adapter STRIPS
`Authorization` before anything crosses to the mesh path (the same posture
as the phase-7 ingress rule — client auth dies at ingress); token-derived
identifiers never leave the device; and the iOS 27 package's embedded
pairing must resolve to the SAME device token, never mint per-app
credentials — the SDK is the invisible violation point.
**Load-bearing coupling:** the token's safety rests on the LOOPBACK-ONLY
bind — chat apps sync provider configs to vendor clouds, so the token WILL
leak off-device, harmlessly only while it is remotely useless. The deferred
synthetic-IP/DNS item therefore carries a NAMED REOPENING CONDITION:
un-deferring it puts the listener on a routable address and silently
upgrades the knock into a remotely-usable credential — the token design
must be revisited in the same decision.

**Prerequisites and tracks.** The mesh cannot serve inference yet — M1.3
bound only `proxenos/presence/1`; `proxenos/inference/1` is reserved,
unbound. *Track A (the trunk):* byzantion/phase-2 coordination, then the
inference-over-mesh service + the cross-node model namespace (phase-4). The
namespace is **quasi-frozen the first time any external client reads
`/v1/models`** (model IDs escape into saved configs, presets, and chat
histories) — one-way-door treatment, its own ADR BEFORE any beta exposure;
keep `:` out of the canonical namespace (slash-delimited vendor-style IDs
are proven across clients; an Ollama-flavor surface can then render
`name:tag` without a lossy bijection). *Track B (spike workspace, hardware —
NE does not run in the simulator):* (1) skeleton NE tunnel embedding the
phone-core — two concurrent streams through fsn1 relay fallback + a
Wi-Fi→LTE migration, RSS high-water logged; >35 MB steady-state = redesign;
**run on the OLDEST supported device** (tail device TBD — the limits vary by
device and the tail is where an architecture-problem verdict comes from);
(2) extension-bound loopback reached from a DIFFERENT app with the container
app force-quit and the device locked — the day-one falsification test (the
cross-app-loopback reachability is precedent-inferred, not documented);
(3) end-to-end SSE through a real client — **single-upstream passthrough
ONLY, native model IDs verbatim, no aggregation**: a spike that aggregates
has invented a namespace under deadline pressure, the exact phase-4 failure
mode being guarded. *Track C (September):* the provider package + the NE v1
if Track B says engineering-problem. **The SPLICE is scheduled work, not
GM-week discovery:** a named early-September window re-points the phone
adapter from the spike ALPN onto the bound `proxenos/inference/1` + the real
namespace. From now: a stub provider package compiled against each iOS 27
beta (a scripted check on the dev Mac; hosted CI only once runners carry
beta Xcode) so GM is a diff, not a port.

**Resolved, no action:** the cert format needs NO change for any of this —
`key_provenance` (issuer custody, where variance lives and grows) and
`transport_key_kind` (the subject slot's type tag) are deliberately
orthogonal, and every current transport key is software-resident Ed25519
(the SE cannot hold Ed25519). The named trigger for revisiting: a
hardware-custodied TRANSPORT key (e.g. a YubiHSM-backed Ed25519 signer on a
server node) — genuinely new information, correctly a `format_version`/ADR
event. Anticipated ISSUER tokens (tpm2, pkcs11, fido2, piv) finalize in
`future/0038`.

**Android:** the mesh-client app is the first real cross-app UX (no jetsam
ceiling, no extension split): foreground service typed `specialUse` with the
Play declaration — NOT `dataSync` (Android 15 caps it at 6 h per 24 h) —
plus the battery-optimization exemption. Same two-app split as iOS (§1).
VpnService buys nothing without an overlay IP; skip it.

**Deferred-by-decision:** Ollama-native flavor + port 11434 squatting
(decide at Track C beta); synthetic-IP/DNS mapping (only on demonstrated
client demand — it drags in a TCP stack AND triggers the token reopening
condition above). This component is emphatically not Proxenos Root (§1).

## 4. Proposals under consideration (2026-10-26, NOT ruled)

The operator raised three linked proposals on 2026-10-26. They are recorded
here as design input. None of them is ruled. The first would reopen the
2026-10-01 "surfacing is free" decision (§3) and amend
[ADR 0028](../decisions/0028-relay-entitlement-and-subscription-tiering.md)'s
"free platform, paid relays" amendment, so it goes through the plan step
when Track B starts. Nothing here changes what ships at W1: surfacing is not
built.

**P1. Unlock surfacing with the BASIC purchase for an early period.** The
loopback endpoint (§3) would unlock with the one-time BASIC relay purchase
(T8.12) or the yearly plan. The stated intent is to make it free once the
security audits are funded, and early buyers keep BASIC relay access after
that.
- For: surfacing is the most visibly useful phone feature, and it gives the
  one-time purchase a clear early reason while the audit fund needs it.
- Against: a paywall slows the spread the feature is meant to drive. A free
  VPN to a home network (Tailscale and similar) is the comparison users make.
  The relay may sell on its own: a personal VPS relay costs more than either
  price.
- **The gate is weak by construction.** The mesh inference protocol
  (`proxenos/inference/1`, ADR 0017) is open, and a protocol can be
  re-implemented. A third-party app could join a user's mesh with a member
  cert from that user's Root, and serve its own loopback endpoint. It still
  rides the user's root and relays, so relay revenue still flows. That fits
  "paid relays", but it means a surfacing paywall can be routed around. Two
  things raise the cost of that: the AGPL (ADR 0009: a third party shipping our
  phone-core takes on its source obligations, which sit badly with App Store
  distribution), and the mark (no one else
  may call it Proxenos). Neither stops a clean-room client. Take this into
  account when weighing P1's revenue.
- Mechanics: a "free later" promise is worded as an intent, never a dated
  commitment. Grandfathering is natural: early buyers already hold the
  BASIC binding.

**P2. The yearly plan keeps BASIC access after it lapses.** A yearly
subscription that lapses without a refund would leave a BASIC entitlement
behind, indefinitely.
- StoreKit can't bundle a one-time purchase into a subscription, so this is
  entitlementd's own record. Reuse the T8.12 binding: the subscription's
  original transaction id becomes a BASIC binding with the same rebind,
  cooldown, refund and block rules. Its root carry-over is T8.12's rebind,
  so a re-root would not strand a "forever" grant.
- A refund revokes it, as for the one-time purchase.
- Check App Review guideline 3.1.2's current text before it's announced.
  No rule against a lasting benefit is known, and 3.1.2(a) argues for not
  taking away what users paid for.
- Cost: every lapsed subscriber joins the BASIC lifetime obligation
  (`t8-free-relay-tier.md`, the one-time purchase's sustainability bullet).

**P3. Ship the early surfacing inside Root; release the separate Mesh app
later** (for example, when surfacing becomes free). This reopens §1's lean,
for a period.
- For: the StoreKit purchase already lives in Root (ADR 0028 decision 5),
  and StoreKit purchases are per app. Inside Root, P1's gate reads the
  purchase locally. In a separate Mesh app, it needs a networked
  entitlement check that tolerates being offline. It also means one app
  review, one onboarding and one install.
- Against, and what keeps it safe:
  - The packet-tunnel extension is a SEPARATE process with its own bundle id,
    so by default its keychain group is its own. It can't read the root key
    unless it is given a shared keychain group, so it would not be given one.
  - Root's bounded-egress invariant (ADR 0028 decision 5;
    `ios/tools/assert-bounded-egress.sh`) holds for the app process only.
    The extension needs its own stated scope, and that is a normative
    wording change.
  - Root's "small and auditable" argument (§1) then applies to the
    containing app's code paths, not to the bundle.
- Unbundling later is not a re-root: the root stays in Root. Users would
  install Mesh, approve its VPN profile again, and paste the device token
  into their chat clients again.
- App Review: a VPN-capable app must come from an organization account (the
  PBC qualifies) and follow the VPN guidelines (5.4). A "root custody" app
  that is also a VPN may draw review questions. Plan the review notes.
