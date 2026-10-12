# PRD — Pre-1.0 Release-Readiness (and the deferred 1.0.0 cut)

**Type:** Pre-1.0 release-readiness housekeeping + a versioning **decision
record**. **Not** a feature phase. **Not** the `1.0.0` SemVer cut — that is
**deferred to the first public release** (§1). **Not** the public-launch /
prerelease work (§4). **Not** the mesh epic (2.0, which opens with ADRs).

---

## 0. Context

The local-first inference-brokering product is **feature-complete** (since
`0.8.0`). Phases 5–10 (hosted adapters, the routing engine, the unified
OpenAI/Anthropic endpoint, the Tauri app on macOS + Linux, LM Studio, the
AppImage + systemd lifecycle) are closed; the tree is at `0.10.7`, audit kinds
**43**, and the wire/proto surface has been treated as stable throughout (proto
tag numbers preserved across the workspace/harness mount-role rename; kinds
frozen since phase-6). This PRD does the small amount of **release-readiness
housekeeping** that should land regardless of timing, and **records the decision
to defer the formal `1.0.0` SemVer cut to the first public release** (§1). It
lands as a patch, **`0.10.8`**. The **mesh** (the commercial thesis) is the
**2.0** thrust and is out of scope here.

---

## 1. When `1.0.0` cuts — and why not yet

`1.0.0` is a SemVer **commitment to consumers**: the public surface is frozen,
and a breaking change to it thereafter requires a `2.0` major bump. That
commitment has value only when someone *depends* on the surface — and pre-public,
single-operator, with no external API consumers, there is no one to make the
promise to. Cutting it now would freeze the surface for an empty audience while
spending the freedom to change it.

**So the cut is deferred to the first public release** (the first party we make
an API-stability promise to). Until then we stay `0.x`, which:

- **keeps the reversible direction open** — while `0.x`, a breaking change is a
  point bump and breaks no one's contract; after `1.0.0` it costs a major bump
  (and a pre-launch break would collide with mesh-is-`2.0`);
- **is the honest signal** — `0.x` says "complete but pre-launch, the surface may
  still shift," which is true;
- **realigns with our own convention** — CLAUDE.md already defines `1.0.0` as
  *"the first stable **public release**."* We are feature-complete and de-facto
  API-stable but **not** publicly released (§4 defers the launch), so by that
  convention `1.0.0` is not yet due. (The earlier "cut 1.0.0 now" framing was the
  drift; this realigns.)

**The trigger** for the cut: the first public release / the first external API
consumer. At that point `1.0.0` freezes exactly the surface that exists then —
which today is:

- the proto/wire contract (the `proxenos-*` proto enums and their preserved tag
  numbers);
- the audit-kind registry (43 kinds);
- the unified endpoint — the OpenAI/Anthropic request/response contract and the
  **model-id-rewrite-only body invariant** (`future/0026`, `endpoint.md`);
- the capability lattice + credential-broker **grant** format
  (`CapabilityGrant` / `CapabilityCheckPass` — the v1 trust artifact);
- the recipe / harness format (post the workspace/harness mount-role rename);
- the IPC / control-plane surface the app depends on.

The mesh (device certs, the coordinator, WireGuard, federation, naming) is **2.0**
and **adds rather than breaks** — the surface is forward-compatible with it by
construction (see §3).

---

## 2. In scope — the readiness work (lands as `0.10.8`)

1. **Patch bump `0.10.7` → `0.10.8`** (housekeeping, not a phase close). Workspace
   `Cargo.toml` + the `docs_cite_current_workspace_version` cite in CLAUDE.md.
   **The `1.0.0` cut is deferred (§1)** — record the decision + the trigger in
   CLAUDE.md's Versioning section (the `0.x` line continues; `1.0.0` is reserved
   for the first public release, NOT for feature-completeness).
2. **The `publish = false` guardrail** *(done)*. Production crates carried **no**
   `publish = false` — an accidental `cargo publish` to crates.io was a live risk.
   `publish = false` in `[workspace.package]` + `publish.workspace = true` on all
   21 members (verified via `cargo metadata`). Worth doing independent of the cut.
3. **Ship-flag audit** *(done)*. No dev/debug build flags ship in release
   artifacts. The `VITE_PROXENOS_CRITIC=0` pin was the template; swept for
   analogues and pinned the macOS DMG job for parity with the AppImage job.
4. **Docs finalization** *(done)*. `future/` index brought current (0031 added /
   Lemonade-deferred; 0030 corrected to resolved); this PRD reframed; the
   version-coupled doc statements move with the `0.10.8` bump.
5. **Copyright headers — done (`0.16.1`).** *(Original deferral, recorded here
   at `0.10.8`: the PBC was formed but the founder→PBC IP assignment was not yet
   executed, and clean title is the prerequisite for the header change — so
   headers stayed `Copyright … Dustin Douglas`, tracked as the high-priority
   pre-release item in `docs/release-engineering-followups.md` item 2.)*
   Superseded 2026-07-09: the assignment was effected by **RSPA §2 ("Purchase;
   Assignment of IP and Other Assets"), executed 2026-06-22** (Exhibit C
   Excluded IP: "None") — the anticipated standalone TAA proved unnecessary —
   and the workspace-wide flip to **Proxenos Systems PBC** landed at `0.16.1`
   with a CI holder-line check.
6. **Release artifacts — DEFERRED to the public-release cut.** The macOS DMG
   (notarized) + Linux AppImage (EGL-repacked, type-2 runtime) + updater manifests
   are produced at the **release that cuts `1.0.0`**, not at `0.10.8` — they are a
   public-release deliverable and ride the founder-signing / CI-secrets gate
   (`docs/release-engineering-followups.md`). The build plumbing exists and is
   exercised per phase; no signed artifact is cut for this readiness pass.
7. **Masked dependency advisories — re-disposition at the cut** *(added
   2026-08-07 with the advisories-lane split; cut-gated, not `0.10.8` work)*.
   Advisory checking is the scheduled non-blocking `advisories.yml` lane, and
   `deny.toml`'s `[advisories]` ignore list masks the advisories with no
   in-req fix path — each entry carries a written reason + revisit trigger. A
   mask is a pre-release loan, not a disposition: the release that cuts
   `1.0.0` re-runs the disposition and clears the set — as of 2026-08-07 that
   is RUSTSEC-2024-0437 (protobuf 3.2.0, a REAL vulnerability riding the
   invariant-pinned `libcontainer =0.6.0`; the youki bump security review is
   the fix path), RUSTSEC-2024-0436 (paste, same pin), and the five rust-unic
   advisories (RUSTSEC-2025-{0075,0080,0081,0098,0100}) riding `tauri-utils`'s
   `urlpattern ^0.3`. Any mask that survives the cut needs an explicit
   per-entry accepted-risk decision, not a silent carry. Current posture +
   backlog: `docs/release-engineering-followups.md`. Re-dispositioned
   2026-10-12 (release-readiness T9): the per-entry table, the four
   surviving masks and their rulings (accepted, operator 2026-10-12) live
   in that doc's advisory-posture item; the list above is the 2026-08-07
   set.

---

## 3. The cert-format question — RESOLVED (no freeze risk)

The mesh epic will reserve four DeviceCert one-way-door fields (mesh-IP-in-cert,
`allowed_routes`, role claims, chain-depth-≥-2). The question was whether any of
that must be reserved **before** the eventual `1.0.0` cut freezes the surface.

**It does not.** Verified against the tree: v1 ships **no** `DeviceCert` /
mesh-identity-cert format and **no** `FleetPeer` / cross-host code; the only trust
artifact is the local capability lattice. Therefore the device-cert format and its
four reserved fields are a **clean 2.0 concern** — first defined at the mesh
**cert-format ADR** that opens the mesh epic, with nothing to retrofit into a
frozen v1 format. `1.0.0` (whenever it cuts) freezes only the surface that exists,
and the mesh adds to it. (Recorded so a future session does not re-open the
question or assume a v1 cert exists.)

---

## 4. Out of scope — deferred (per the owner)

- **The public-launch / prerelease items** (marketing, the trademark/domain
  go-live, the public release) — deferred until **mesh works and is a demonstrated
  differentiator**. **The `1.0.0` SemVer cut and the signed release artifacts
  (§2.6) ride with this release** (§1), not before it.
- **The mesh epic** (coordinator, WireGuard, device certs, federation, naming,
  discovery): the **2.0** thrust. It opens with the **coordinator open/closed ADR**
  (the gating one-way door, flagged in both architecture threads), the
  **cert-format ADR** (reserving the four fields), and the written
  **zero-knowledge boundary** commitment — documents, not code, and not in this PRD.
- **Optional parallel tracks** the owner may pursue independently: additional
  harness integrations; Linux microVM isolation. Genuinely independent of the mesh
  one-way doors (good leaf work alongside the serialized mesh trunk); not gating
  this readiness pass.

---

## 5. Acceptance

`0.10.8` builds clean on both platforms; the gate is green (fmt, clippy `-D
warnings`, nextest, doctests, doc, doc-cite at `0.10.8`, audit kinds **43**);
`publish = false` is present on every non-publishable crate; no dev/debug flags
ship in the release path; the `future/` index and the as-built docs are
reconciled; the §1 **defer decision + trigger** are recorded in CLAUDE.md; and the
§3 cert-format resolution is recorded (it is, above). Everything here is low-risk
and reversible — the one decision that matters is §1 (defer the cut; stay `0.x`
until the first public release), and the housekeeping (§2.2 / §2.3) that shouldn't
trail a version regardless of when `1.0.0` lands.
