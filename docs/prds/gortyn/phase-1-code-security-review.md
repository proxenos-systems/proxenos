# gortyn/1.1 code security review — 2026-08-12

> **Status:** recorded, **no findings**. A multi-agent security review of the
> `gortyn/1.1-grant-plane` branch code-complete — 45 commits / 141 files
> against `main` — run **before the A3 golden-vector cut**, so that anything
> found could still be fixed without a format-version bump. 25 agents across
> two passes with different lenses; every candidate finding was handed to two
> independent adjudicators, one instructed to refute it and one to write the
> end-to-end exploit. One candidate reached adjudication and was refuted by
> both.
>
> **Read with:** [`threat-model-review.md`](threat-model-review.md) — the
> **design-level** pass run 2026-08-09 against the same plane while ADR 0029
> was still Proposed and no grant artifact had been signed. That review's
> findings (G1–G7) are **not** repeated here; this one is its code-complete
> counterpart and assumes it. Also
> [`docs/architecture/mesh-cert-crypto-review.md`](../../architecture/mesh-cert-crypto-review.md)
> (the cert plane's own adversarial review + prior art) ·
> [ADR 0029](../../decisions/0029-factor-signed-grant-records.md) ·
> [ADR 0030](../../decisions/0030-device-identity-returns-to-uuid.md).

## What the branch actually changes

The first durable result is a reframing, because the diffstat is misleading.
Most of the per-crate deltas are **test-only** — the ADR 0030 canonical-UUID
fixture migration plus `sign_snapshot` becoming fallible. Every changed hunk
was located relative to its file's `#[cfg(test)]` boundary:

| File | Changed | Production hunks |
|---|---:|---|
| `crates/proxenos-agora/src/{access,store,slots,boot}.rs` | +305 | **none** (tests at 458 / 431 / 836 / 37) |
| `crates/proxenos-daemon/src/a2a.rs` | +146 | **none** (tests at 483) |
| `crates/proxenos-daemon/src/inference.rs` | +39 | **none** (tests at 482) |
| `crates/proxenos-ipc/src/transport.rs` | +32 | **none** (tests at 825) |
| `crates/proxenos-mesh/src/supervisor.rs` | +395 | **two**, at 2532 and 2963 |

The two supervisor hunks are `mesh_status` reporting the seat's own **live**
capability *public* key on the tag-98 read, and one `tracing::info!` field
rendering the key-binding confirmation words at key load. Neither is a control.

So the real production surface of this branch is: `proxenos-grants` (new),
`proxenos-mesh-cert`, those two supervisor hunks,
`app/src-tauri/src/ceremony.rs`, `ios/**`, and one appended proto field
(`bytes local_capability_pubkey = 9`, `proto/ipc.proto:458`; prior max tag 8,
no reuse).

## Reachability ground truth

**`proxenos-grants` has zero production consumers at this commit.** The only
Cargo edges naming it are the workspace-root path registration
(`Cargo.toml:373`) and the crate's own dev-dependency self-edge
(`crates/proxenos-grants/Cargo.toml:38`, which turns on `test-memory-ledger`
for its own tests — deliberately not available to production). No
`proxenos_grants` reference exists in any Rust source outside the crate's own
tests. Every `pub` item in `proxenos-mesh-cert/src/grant.rs` is called only
from that file's tests, the grants integration tests, or the re-export list;
`mod grant;` links into proxd, agora, entitlementd and the app because they all
depend on `proxenos-mesh-cert`, but nothing calls in.

This bounds the review in **both** directions, and the distinction is the one
to carry forward:

- A defect in the grant plane has **no runtime attack path today**. Pure
  exploitability findings against it would be premature.
- A defect in the signed **format** becomes **permanent at the A3 cut**
  regardless of reachability. Format defects were therefore *not* discounted
  for unreachability — the adjudicators were instructed on the distinction
  explicitly.

Live-and-changed, by contrast: `proxenos-mesh-cert/src/lib.rs` and
`envelope.rs`, which the running mesh verifier uses and which the epoch-18
re-enrollment exercised in production.

## What holds

Each line below is the check that decides the rule, verified against the tree
at this commit rather than against the diff.

**The weak-key refusal (0e53326) is complete.** Exactly one Ed25519 key slot
exists in the workspace — `CertPayload.capability_pubkey` (tag 9) — and exactly
one production Ed25519 signature check, `envelope.rs:435`, now `verify_strict`.
`is_valid_capability_pubkey` (`lib.rs:338-346`) enforces exactly-32 bytes via
`<[u8;32]>::try_from`, decompressability, then `!vk.is_weak() &&
vk.to_edwards().is_torsion_free()` — both order clauses present and neither
redundant, since the identity point is torsion-free and a mixed-order `A+T` is
not weak. Applied at `MeshRoot::mint` (`lib.rs:1203`), at
`external_cert_signing_bytes` (`lib.rs:1413`, the path the phone's Secure
Enclave actually mints through, surfaced over FFI as
`PXM_ERR_WEAK_CAPABILITY_KEY`), **and** at `verify_cert` (`lib.rs:1704`) — so a
raw root-signed payload that never passed a mint guard still fails. Every other
`.verify(` in the workspace is P-256/P-384 ECDSA, where the low-order class
does not exist.

**Binding canonicality is enforced at decode, not just encode.**
`decode_binding` (`binding.rs:504`) decodes with prost, re-encodes, and requires
byte equality — refusing unknown tags, non-minimal varints, explicitly-encoded
proto3 defaults and out-of-order fields. `check_set` additionally pins
strictly-increasing set order, which the byte-compare alone cannot see (prost
preserves repeated-field order). `encode_binding` runs the same validator it
verifies against, so it cannot emit bytes the verifier refuses. The three
committed refusal vectors make all three rules executable for a second
implementation.

**Unknown-field acceptance is not a cross-version escalation path.** All six
permissive verifiers check the signature over the *received* payload bytes,
never a re-encoding, so an appended field is reachable only by the legitimate
signer. Every payload's `format_version` is gated *before* the signature check,
so a restriction arriving under a bumped version refuses by name
(`UnsupportedVersion`) rather than being accepted-and-ignored.

**Domain separation.** All 16 labels are NUL-terminated, mutually distinct and
prefix-free — which is precisely what makes the absence of a length prefix in
`labeled()` safe. Grant labels are keyed on `(class, format_version)` and
selected from the *signed* class field before the signature check, so a class
or version swap changes the preimage and fails.

*Reading note (2026-10-30):* 16 was the count at this review. Release-readiness
T8.4 added a 17th, `RELAY_REGISTRATION_DOMAIN_LABEL`
(`proxenos-relay-registration-v1\0`), which this review did not cover; it is
enlisted in `ALL_DOMAIN_LABELS`, whose table pins every label distinct and
non-prefixing.

**Outer-scope binding (c129323).** The seat identity is proved by a *forward*
`device_uuid → EndpointId` lookup against the installed snapshot, never from a
caller-supplied string. `candidates()` is private with exactly two callers,
both strictly after the proof, so there is no third path to a binding.

**Affirmative bits (df8a5b5).** Every binding wildcard is an affirmative bit,
and every otherwise-defaultable binding dimension denies or narrows when
absent; no binding widening is expressible as a deletion. Record/set constraint
fields deliberately differ: `scope_device_uuid`, `issued_at_unix`,
`use_count`, `human_in_loop` and `refresh_interval_secs` fail open to a
verifier that predates them. The latter three landed before this review with
literal wire pins; the independent A3 pass identified and closed the same gap
for set scope and issue time before the cut. Empty binding bytes refuse in all
three launch classes.

**The restore witness (1aea189 / f27b473).** The witness is a keychain item at
`kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly` — the class Apple excludes
from every backup — while baseline and anchor ride at
`WhenUnlockedThisDeviceOnly`, so "records present + witness absent" is the
restore signal, and `restoreWitnessPresent()` maps any keychain error to
`false` (fail-closed). The gate fires before `recoveryBaseline` runs, so the
corrupt-baseline recovery path is not a bypass of it; recovery is reachable
only with an empty `existing` list, seeds the epoch from the anchor high-water,
and re-arms both the replay ledger and the tombstones.

**Ceremony v4's existing/new split.** A `new` member carrying a uuid is
structurally inexpressible (no such initializer parameter) *and* the decoder
refuses it **by name** on the key's presence — including the explicit
`"uuid": null` spelling — rather than silently dropping it. `installed_epoch`
is required, and the floor is `max(composer value, human-confirmed)`, so the
composer can only push it up into a visible refusal.

**Confirmation words.** The 32-bit (4-word) rendering appears only over
phone-CSPRNG-allocated UUIDs and phone-held baseline data; the
attacker-relevant key-binding form is 64-bit (8 words) with both halves
fixed-length. All five rendering sites were enumerated; none takes an
attacker-authored preimage, so the documented grindability rule holds as
shipped.

**The FFI boundary.** No exported function changed — the delta is two appended
status constants. `write_out` is the only writer of out-params and runs only on
success; Swift's single return path `takeBuffer` checks `code == PXM_OK`
*before* any pointer dereference, and `MeshCertFFIError(code:)` falls through to
`.unknown(code)`, so a status the shim never learned about still throws.

**The spikes are not in the trust path.** `spikes/iroh-mesh` is its own
workspace and links into no shipped binary; its offline verifier calls the real
`AuthorizedSet::from_snapshot` with `VerifierPolicy::Production` by default and
exits non-zero on refusal, so the runbook's offline check is not vacuous.
Composer-side artifacts are re-verified at install on every seat.

## The one adjudicated non-finding

**`refresh_interval_secs` — doc/code tense mismatch.**
`proxenos-mesh-cert/src/grant.rs:340-349`,
`proxenos-grants/src/verify.rs:133-137` and ADR 0029 decision 4 describe the
`min(signer_declared, locally_configured)` narrowing in the present tense,
while `verify()` compares only against `ctx.max_set_staleness_secs`. Refuted as
a finding on four independent grounds: the descope is named explicitly in
commit 9291402's body and in the PRD's G6 close text; the wire format — the
half A3 freezes — is complete (tag 7, present-⇒-nonzero at mint and verify,
wire-byte-pinned); the direction is a *tightening* against a control that did
not previously exist, so it cannot widen a prior posture; and nothing links the
crate.

Worth one clause of doc correction before the cut, since the vector READMEs and
these doc comments are the normative prose a second implementation reads:
*the enforcement layer, not `verify()`, applies this today*. Recorded so
whoever writes the first enforcement point does not inherit the trap.

*Correction applied 2026-08-13, at all four sites that stated the narrowing in
the present tense: `GrantSetPayload::refresh_interval_secs`'s field doc, ADR
0029 decision 4, `VerifyCtx::max_set_staleness_secs` (which had never mentioned
the signer-declared half at all, so a reader took the local ceiling for the
whole rule), and the phase-1 PRD's G6 entry. The narrowing itself remains
UNIMPLEMENTED by ratified descope — only the tense changed. The G6 entry needed
more than a tense fix: its `covered()`-consults-staleness clause is a
recommendation for the enforcement increment, and the shipped `covered()` skips
staleness deliberately, so the two were reconciled explicitly.*

## The A3 freeze-gate review — same day, different question

Run immediately after the above, on the reasoning that "nothing is exploitable
today" and "nothing is wrong in the bytes about to become permanent" are
different claims and only the first had been tested. Eight assessors sorted
every observation into: **(A)** frozen at A3, **(B)** fails open if deferred —
absent from the format and silently ignored in the *permissive* direction if
appended later, the `refresh_interval_secs` precedent — or **(C)** revisable
after, since verifier policy is strictness-only. Fourteen candidates were
adjudicated by a skeptic and a freeze adjudicator whose only question was
whether the post-freeze fix is genuinely more expensive. Six were rejected.

**The blocker — `use_count` (record tag 9).** Four assessors found it
independently. The repo had correctly identified two fields whose proto3
default is wire-absent and whose omission widens — `refresh_interval_secs`
(set tag 7) and `human_in_loop` (record tag 10) — and given each a literal
wire-byte pin plus a place in the A3 required-vector list. `use_count` has the
identical property and had neither, while failing open the hardest of the
three: `None` means *unbounded uses within the window*, `verify.rs`'s `None`
arm returns `Allow` without reaching `try_spend`, and `mint_compare` already
classifies `(None, Some(_))` as a `BudgetWiden`. The polarity was recorded in
two places and pinned in none.

Established by experiment rather than by reading, in both directions:
renumbering `use_count` 9 → 13 ran **246/246 green** — mint and verify share
`GrantRecordPayload`, so every round-trip test moves with the renumbering — 
while the same splice against tag 10 fails loudly on its own pin, which is
what showed the gap was specific rather than a gap in the mechanism. Compounding
it, both fixtures that would seed the A3 record vector mint `use_count: None`,
so the frozen vector would have pinned nothing: a second implementation could
byte-match every committed vector, implement no budget field, and pass.

**All four items landed before the cut** — `cc294c4` (the tag-9 pin + the
required-vector bullet), `1e04290` (the grant family's five domain labels, two
version constants, four class discriminants and five ceilings, which alone
among the signed families had no literal-value pin), `def1c53` (three passages
stating the binding-append rule backwards — they had the *record* plane's
accept-and-ignore rule applied to the *binding* plane, which refuses), and
`688331c` (three binding vectors carrying the wildcard bits, the SSHSIG arm and
the requester set, with the `any_destination`/`allow_unbound_destination` pair
deliberately differing so a tag transposition cannot encode identically).

Each new pin was proved to discriminate by splicing the defect back in and
watching it fail — including the demonstration that under a 7↔9 transposition
the three pre-existing binding vectors stay byte-identical and pass, and only
the new one fails.

## Standing caveats

1. **The staleness gap becomes live the moment any enforcement point is wired
   to `verify()`.** It is inert only because nothing calls it. G6's seat-side
   half must land with the first consumer, not after it.
2. **The A3 required-vector list is now four items, and the cut must honour
   all four.** A record vector minted from either in-tree fixture still carries
   `use_count: None` and `human_in_loop: false`; the list exists precisely
   because the defaults pin nothing, so the cut has to build the vector
   deliberately rather than from the fixtures as they stand.
3. **Re-review the fix diff, not just the finding.** Standing repo practice —
   a null result here does not exempt whatever lands next.

## Method

Two passes, both fan-out-then-adjudicate, each candidate finding handed to two
independent agents — a skeptic instructed to refute it and an exploit engineer
instructed to write the concrete chain. A finding survived only if **both**
confirmed at confidence ≥ 8.

- **Pass 1 — 12 surface finders** (0 findings): grants binding codec · grants
  verify path · `mesh-cert/grant.rs` · `mesh-cert/lib.rs` v3 core · envelope +
  voucher · daemon a2a/inference · agora · mesh supervisor · iOS ceremony v4 ·
  iOS identity/baseline/FFI · app composer + IPC/proto · cross-cutting
  unknown-field acceptance.
- **Pass 2 — 11 auditors** (1 candidate, refuted): a deliberately different
  lens, on the reasoning that a clean first sweep over a diff this size is more
  often a decomposition failure than an absence of bugs. Each auditor took one
  of the branch's own **security-fix commits**, stated the invariant it
  establishes in one sentence, and enumerated every sibling site that must
  uphold it — incomplete fixes being the usual residue on a security-conscious
  branch. Plus a coverage critic (what the 12-way split missed; seams between
  components; whether any spike or tool produced an artifact shipped code now
  trusts) and the reachability ground-truth agent whose result reframed the
  whole review.

The `#[cfg(test)]`-boundary table and every `file:line` in this document were
re-derived by hand against the tree, not taken from agent output.
