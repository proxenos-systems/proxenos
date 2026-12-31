# gortyn threat-model review — 2026-08-09

> **Status:** recorded. A multi-agent adversarial review of the grant plane
> ([ADR 0029](../../decisions/0029-factor-signed-grant-records.md)) and fleet
> SSH, run at gortyn/1.1 **before the grant format was frozen** — no golden
> vectors existed, no grant artifact had been signed, and ADR 0029 was still
> Proposed. Three adversary classes were analysed independently, each finding
> was then handed to a separate agent instructed to **refute** it, and a
> completeness pass looked for missed adversaries. Verdicts below are
> post-refutation: several findings were downgraded, and the ones that survived
> did so against a genuine attempt to kill them.
>
> **Read with:**
> [`docs/architecture/mesh-cert-crypto-review.md`](../../architecture/mesh-cert-crypto-review.md)
> (prior art + the cert plane's own adversarial review — findings there are NOT
> repeated here) · the three gortyn PRDs' own threat-model sections.

## What holds

The **minting half** of ADR 0029 decision 2 holds at code level, in this exact
scope: *no daemon, relay, or seat component can produce a grant record or grant
set that verifies under the pinned root, nor alter the class, binding, subject,
seat scope, or validity window of one that does.*

Verified: no production path constructs a signing root (every `MeshRoot::generate()`
outside `proxenos-mesh-cert` sits under `#[cfg(test)]`); the set's authority
field is a claim byte-matched against the pinned anchor, never a key source;
the class gate precedes the signature check, so an unknown class refuses by name
and cross-class relabelling is structurally impossible; mint-side shape guards
are re-run on the authenticated payload, so the external-signer seam cannot slip
a shape past the verifier; the authorizing binding is reachable only through the
`valid_at` clock gate; the scope gate sits after the signature so an unsigned
artifact cannot steer which error a seat reports; and the fail-closed asymmetry
is right in both directions — a tampered set is a hard error (tamper is not a
fleet-wide authorization-DoS lever) while bad and duplicate records drop, since
a set that cannot install is a set that cannot deliver revocations.

Also independently confirmed sound: a seat-local ledger reset is genuinely local
(an `ssh-admission` count lives on the *enforcing* seat, so a compromised dialer
cannot reach it); hosted pools never cross a node boundary; and the relay
ceiling never widens.

### Three qualifications on decision 2, which the ADR currently overstates

1. **Delivery.** A courier that withholds a newer set extends every grant in the
   installed set for its remaining TTL. Not minting, widening, or extending —
   but authorization the operator has withdrawn. (Gap **G6**.)
2. **Envelopes.** Decision 2 is scoped to *grants*. Seat-signed capability
   envelope authority is a different plane, and the a2a mesh ingress is
   envelope-authority: any member seat can read any peer's audit log on its own
   signature. That is the recorded flat-membership posture, not a violation —
   but the unqualified sentence is being lifted into competitive copy.
3. **The binary.** Decision 2 is stated over *keys*. The enforcing code ships
   under a key Proxenos holds (one pinned minisign pubkey; the private half is
   an Actions secret; the daemon helper updates with the app). Whoever holds
   that secret ships a `proxd` whose verify call site is a no-op — with no proxd
   key and no factor key. **The release/updater key is a separate trust root**
   and should be named as one.
   *(Note, 2026-12-26: "the daemon helper updates with the app" is about the
   file. An update replaces `proxd`'s file and leaves the running daemon as it
   is; the new one runs after the app's refresh, or on macOS after a restart.
   The point itself stands: whoever holds that key ships the binary.)*

## Freeze-sensitive gaps

These bind the wire format or the codec design. Cheap while zero grant artifacts
exist; a per-class `-v2` label plus reissue afterwards.

| ID | Finding | Residual | Status |
|---|---|---|---|
| **G1** | **The phone cannot render the part that matters.** It *can* render the grant id, subject, seat scope, class name, window and use count — but not the **binding**, the field naming what is actually authorized. The approval screen reads "an ssh-admission grant, seat odin-dev, 90 days, binding `a1b2c3…`": the operator approves a **category, not a decision**. The serious version is that the composer is untrusted *by design* (Principle 17), so a compromised composer swaps `mac-dev → odin-dev` for `mac-dev → every-seat` and the phone renders an **identical screen** — and the factor signature is the only authority with no second line of defense. | high | **Accepted, with a larger fix than first proposed.** Structured per-class fields across the FFI are necessary but not sufficient; what makes approval trustworthy is the membership plane's existing mechanism — **the phone holds a baseline and approves a DIFF, not an inventory**. Since revocation *is* omission, a grant-set ceremony is inherently a delta operation. **This also discharges G2**: a phone holding grant state owns `seq` naturally, exactly as it owns `epoch`. Sequence it first; it constrains commit 2's codecs (every binding must be expressible as structured fields the phone can render *and diff*). |
| **G2** | **Nobody owns grant-set `seq`.** The membership plane makes the *signer* own epoch monotonicity (the phone signs `lastSignedEpoch + 1` against its own baseline); the grant plane takes `seq` from the caller and the phone's `Baseline` has no grant counter. One signed set near `u64::MAX` **permanently bricks the grant plane** — nothing installs on top ever again, so revocation-by-omission becomes impossible while every grant stands to its TTL. Also the one path that genuinely falsifies decision 2 from a non-factor component. | high | **Accepted.** Fix: grant counter in the phone `Baseline`; signer owns `seq`; state the rule in ADR 0029 decision 4. |
| **G3** | `ssh-signing` has **no requester dimension** — the record names only a subject user and the *enforcing* seat. Its sibling `ssh-admission` carries a dialer dimension, proving the model can express it. Phase-3 increment 2 makes the agent an ALPN tenant reachable by any fleet seat, with requester scoping = membership alone. | low today, codec freezes | **Accepted.** Required requester dimension, set-valued, narrow-only, reserved self-scope so "any requester" is never the default. |
| **G4** | `ssh-signing` **binds a hostname the wire protocol does not carry.** `session-bind` carries a host *key*; the userauth blob carries no hostname either. The binding would name a field the enforcement point synthesizes. | medium (spec defect) | **Accepted.** Bind a **hostkey fingerprint set**. Independently confirmed by the [session-bind survey](../../../spikes/ssh-session-bind-survey/README.md), which found the hostbound method carries the server host key inside the signed blob. |
| **G5** | **`device_uuid` uniqueness is asserted everywhere and enforced almost nowhere.** It *is* the operator-typed member name; uniqueness is checked only per-request in Swift, never across epochs; `AuthorizedSet::from_snapshot` does a bare `insert` (silent last-writer-wins) while relay entries in the same file get explicit keep-first with a WARN. **Name reuse across epochs is a silent grant transfer** — and the phone renders it as a routine `KeyChange`. | medium | **Open.** Dedup + diagnostic in `from_snapshot` mirroring the relay keep-first idiom; phone-side cross-epoch name check; a written name-reuse policy. |
| **G6** | **Grant sets carried no freshness.** Install-iff-greater blocks rollback but not *freeze*: a seat at `seq=7` cannot distinguish "newest" from "the operator signed 8 revoking me an hour ago". The uncovered case is honest seat + honest dialer + hostile-or-broken courier — the ordinary deployment shape, which both adversary passes deflected into each other's scope. | medium | **FIXED at review time** — `GrantSetPayload::issued_at_unix` (tag 6). Still owed: a seat-configurable max-staleness that fails closed, and per-class effective windows well below the 365-day format ceiling. |
| **G7** | **The scoping decision silently decides privacy and visibility.** Coordinator publish in hosted mode means the relay operator's own process holds the joined access graph; and under per-seat scoping the **dialer holds no artifact naming its own admission**, so it cannot explain a failed dial. | medium (policy) | **Decided 2026-08-09** — see below. |
| **G8** | **Binding cardinality.** Pairwise `ssh-admission` under a 1024-record ceiling makes full-mesh N(N−1); minting is a human ceremony, so the marginal cost of a *narrow* grant is human time, which pressures toward few/broad/long-lived grants and makes G3 and G6 worse. | low direct, compounding | **Accepted.** Specify bindings **set-valued** from day one (subset = narrow-only, provable with the promised prover predicate). |
| **G9** | The cross-family label guard (`every_domain_label_is_distinct_and_non_prefixing`) is a **hand-maintained array** the grant family is not in; the family's own guard checks only within itself. Any future signed family can be added without appearing in it. | low | **Open.** Replace the array with an exported `ALL_DOMAIN_LABELS` slice so a family cannot exist without appearing in the guard. Land with the grant freeze rows. |

### G7 decision (2026-08-09)

Two independent axes, and the privacy exposure lives almost entirely on the
second:

- **Scoping** (what the composer produces): **default fleet-wide**;
  `scope_device_uuid` stays available and is chosen per ceremony, not by a
  persistent knob. Per-seat is deferred because of the dialer-visibility
  corollary above — revisit when a fleet with mutually-distrusting members
  exists.
- **Coordinator carriage** (how sets are distributed): a **deployment config,
  default OFF** (file-only at launch), sanctioned ON for a **self-hosted**
  coordinator. What carriage buys is timely revocation propagation — without it,
  revoking means hand-carrying a file to every seat, which is weak revocation.
  Self-hosted, you run the coordinator, so the cost is near zero; hosted, the
  cost is the joined access graph.
  *Superseded (2026-12-27, future/0102):* no coordinator carries a grant set.
  Seats hand it to each other, on by default. Every seat that proves its
  capability key can read the whole set.

**Correction worth recording:** per-seat scoping does **not** protect against an
aggregating coordinator, which necessarily holds every per-seat set and can
rejoin the graph. Only not-publishing protects against the coordinator; per-seat
scoping protects against a *compromised seat*. These defend different things and
should not be traded for one another.

## Non-freeze-sensitive findings

Real, fixable any time. **Several are live in `main` today and are not gortyn
work** — they need filing into `docs/future/` or
`docs/release-engineering-followups.md`.

| ID | Finding | Residual |
|---|---|---|
| **N1** | **The ZDR dependency guard fails open** (CONFIRMED, reproduced). `cargo tree … \| grep …` as an `if` condition means the step's verdict is *grep's* exit status — if `cargo tree` errors, grep sees empty input and the step prints "ZDR guard holds" and exits 0. The ADR 0020 layer-1 control then rests on review alone with a green badge on top. Fix: `set -euo pipefail`, capture into a variable, assert non-empty. **Under an hour.** | medium |
| **N2** | **`cargo deny check sources` is never run** (CONFIRMED). `deny.toml` has no `[sources]` section and `[bans]` is warn-only with no deny list; the only blocking invocation is `check licenses`. A `git = "https://…"` dependency, a build.rs, or a proc macro passes every blocking gate on license metadata alone. cargo-deny's own defaults would deny unknown-git the moment the subcommand is added. | medium |
| **N3** | **Vendored `third_party/` trees are read by no gate**, and the `.patch` files are documentation — never compared against anything. The sharp version is not a new vendored crate but **drift inside the two existing vendors**: a one-line edit in `third_party/p9`'s server (the ADR 0027 symlink-containment path) is invisible to every gate. | medium |
| **N4** | A **relay-authored boolean reaches a control path** and the docstring says it does not: `classify_deny` sets `health.gated` from the relay's own refusal string, which for a managed relay triggers an entitlement refresh whose fresh voucher forces a full endpoint rebind, dropping every live connection. Bounded by two 600 s floors and loud. Real deliverable is correcting the comment and the invariant text. *2026-12-31: bounded further. A fresh voucher alone no longer forces a rebind; it must be one that a relay could answer differently.* | low |
| **N5** | **`audit_entries` is fleet-readable** and neither gortyn data inventory says so. `QueryAudit` needs only a `SystemMetadata` envelope a peer mints with its own capability key. Phase-2 routes SSH flow rows and phase-3 routes verdict rows (incl. key fingerprints) into that table with indefinite retention. Amend both data inventories; consider a `serve_audit_read` flag mirroring `serve_inference`. | low-med |
| **N6** | **Fleet-view merge is last-writer-wins on peer-chosen backend ids** (a byzantion/4.2 correctness defect, not grant-plane). Bounded: `use_fleet_inference` defaults false, hosted never crosses. Key `remote_backends` on `(origin_device_uuid, id)`. | low |
| **N7** | **Six bare `compile_fail` doctests** (the `Secret` guards + a byzantion freeze-item-④ transport guard). A bare `compile_fail` passes if the snippet fails for *any* reason, so a doc tidy-up can neuter the guard with identical CI output. Pin error codes on all six. | low |
| **N8** | **ADR 0029 decision 2 is stated wider than it is true**, and the one-pager amplifies it. Three corrections, all *stronger* than the current phrasing because they are unrebuttable — see "qualifications" above. Also qualify the phase-2 pinning dividend (a target compromised at root reads its own sshd host key; the honest sentence already exists 55 lines earlier), and correct decision 9's "auditable, not preventable": the chain is unkeyed with a public genesis constant, so a local root rewrites it undetectably — the control's real value is bounding **remote and sandboxed** actors. | strategic |
| **N9** | ~~**There is no read surface for installed grants.**~~ **RESOLVED (gortyn/1.1 Chunk C)** — both halves landed: tag 99 `QueryInstalledGrants` enumerates the installed set (metadata, drop diagnostics, and every verified record with its window and, inside that window, its binding), `SystemMetadata`-gated and strictly local; and the Grants pane renders it, decoding each in-window binding with the enforcement codecs so the *signed binding coverage* — which dialers, which keys, which providers and models a record was signed to cover — is inspectable rather than opaque. (Coverage, not a verdict: a readable binding still authorizes nothing until seat, subject, class, membership, posture, freshness and budget all agree.) The phase-1 terminal artifact — IPC read *plus* pane — is complete. Note what a live read structurally cannot do, which the pane does not change: it surfaces the frozen-set case well (issuance, evaluation instant, age, effective ceiling, verdict), but one current response carries no lineage, so it cannot prove who advanced a sequence or that a `device_uuid` was reused. Those stay the phone's UUID/tombstone baseline plus correlation with tag 98. | resolved |
| **N10** | **Relay-visible keystroke timing is conceded nowhere.** Splicing bytes end-to-end means an interactive session's one-packet-per-keystroke cadence transits a relay as a distinct flow between a known pair. Inside ADR 0012's already-conceded metadata envelope and not SSH-specific (the same relay sees it on `proxenos/inference/1` today) — but phase-2's threat model is silent on traffic analysis. One paragraph, written for the mesh. | low |
| **N11** | **The direct-path lever is all-or-nothing** — forbidding relay transit means *unreachable* for the CGNAT seat phase-2 exists to serve. Free improvement: retain `last_path` for non-presence connections and surface path kind per live SSH session, so an operator can see when their shell rides a relay. | low |
| **N12** | **Phase-2 never threat-models the sandbox.** `proxenos-ssh enable` writes two host-side executable hooks (`ProxyCommand`, `KnownHostsCommand`) into a well-known path, invoked as the operator on every subsequent `ssh`, in a product that ships writable host binds. Separately, `inference-egress` has **no per-sandbox dimension**, so one hostile sandbox burns the seat's whole budget. | medium |
| **N13** | **CI cache persistence on the self-hosted lane** — a persistent `${CACHE}/root:/root` mount with `label=disable` lets a PR run plant `ghrunner`-owned state that outlives the PR's rejection. Cannot reach a shipped artifact (releases pin `ubuntu-22.04`). | low |

## Ratified from this review (2026-08-09)

Recorded here so no load-bearing decision lives only in a working note. The
mechanism decisions sit in the gap table above; these are the ones that came out
of the discussion around it.

- **The phone's `Baseline` holds grant state and approves a diff.** G1's fix and
  G2's fix are the same change — see the G1 row. Sequence it before the binding
  codecs, which it constrains.
- **Petnames live on the signing device, never as a label field on the wire.**
  An `ssh-signing` binding names a key fingerprint no human reads, and the
  tempting fix — a label field in the record — puts free text into a distributed
  signed artifact, which is a display-trust problem we would own forever (the
  `gate_reason` precedent). The phone keeps its own local fingerprint→nickname
  map, established when a key is first approved: trustworthy because it is the
  operator's own device, and it costs the format nothing.
- **Narrow grants must be cheap to express.** Minting is a human ceremony
  measured in minutes, so the marginal cost of a *narrow* grant is human time —
  which quietly pressures toward few, broad, long-lived grants, the opposite of
  what the model wants. Countermeasures, all cheap: set-valued bindings (G8),
  composer-side templates, and one ceremony carrying many changes, so the
  operator taps once per session of work rather than once per grant.
- **The ceremony must not be the only moment of truth.** N9's read surface makes
  an approval mistake recoverable and auditable rather than invisible; and the
  desktop composer should render the same diff the phone will show *before* the
  hand-off, because catching an error on the big screen is cheaper and a
  disagreement between the two views is itself a signal. The phone's view stays
  authoritative.

## Process outcome

The verifier was reviewed end to end — labels, ordering, fail-closed direction —
and the **approval surface was not**. G1 surfaced only because this review ran
before the format froze and a completeness pass went looking for what the
adversary passes had missed. That gap is now closed as a standing convention:
`docs/plan-template.md` gains an **approval surface** hard-requirement block
(named from CLAUDE.md's workflow conventions) requiring any plan that adds or
alters a signed format — or changes what a human authorizes — to state what the
approver sees, whether it is a diff or an inventory, where human-readable naming
comes from, and above all **whether a compromised composer could change what is
signed without changing what the approver sees**.

## Found later, in the area this review disclaimed (2026-08-10)

The completeness note below was right, and the first thing found in that area
was the most serious finding of the cycle.

| ID | Finding | Residual |
|---|---|---|
| **M1** | **A weak capability key in a root-signed cert forged any envelope, and the envelope verifier was non-strict.** Cert tag 9 was opaque bytes to the entire cert plane (`!is_empty() && != endpoint_id` was the only content constraint; `verify_cert` never parsed it), and envelope clause 3 called dalek's permissive `verify()`. Under a low-order key, `S = 0, R = A` verifies **any** message with no private key — reproduced end to end. All-zeros is not inert (`y = 0` is a point of order 4), so a zeroed provisioning buffer produces a forgeable key by bug, not only by malice. The approval surface could not have caught it: confirmation words render a low-order key exactly like a sound one. Reachability needed a root-signed weak key plus fleet-member handshake — but **nothing anywhere prevented the first**, on the mint side this review did not analyse. | **FIXED at gortyn/1.1.** Prime-order validation at both mint sites and `verify_cert`; `verify_strict` at clause 3; FFI code 9 so the phone's mint path refuses too. Strictness-only, no format bump. Detail + the order-predicate subtlety: [`mesh-cert-crypto-review.md`](../../architecture/mesh-cert-crypto-review.md) finding 6. |
| **M2** | **`installed_epoch` — the one control covering a full same-device restore — was composer-controlled.** The decision-16 anchor deliberately cannot see a full restore (both keychain items move together); that case was assigned to the floor, whose value the untrusted composer supplies (Principle 17). ADR 0030 d5's "untrusted only in the safe direction … because the phone's own baseline already floors what it signs" is circular exactly there: the baseline is what rolled back. Understating the floor let a restored phone sign a divergent snapshot, then an installable successor from stale membership and a stale TOMBSTONE set — retired identities and their grants revived. Reproduced as a `withKnownIssue` (session G), severity HIGH. | **FIXED at gortyn/1.1 session H.** The restore witness: a third keychain item under `WhenPasscodeSetThisDeviceOnly` — the one class never in any backup — re-armed by every save; records-present-plus-witness-absent refuses (`restoreUnreconciled`) until the operator confirms the fleet's installed epoch from a trusted seat, and the floor becomes max(composer, human). Platform facts: `mesh-cert-crypto-review.md` → "Platform custody". Hardware drill `future/0069`, resolved 2026-09-30 ([`results/restore-drill-0069.md`](results/restore-drill-0069.md)): the witness fired after encrypted and unencrypted same-device restores; on iPadOS 27 Finder's "Restore Backup" erased first and the restored SE root failed at Sign, so a Finder-restored phone could not sign. |
| **M3** | **Corrupt-baseline recovery bricked the store.** Recovery correctly treated corruption as loss and signed once, but rebuilt a bare baseline (empty ledger, no tombstones) while `save()` advances the anchor by UNION — the anchor kept what the rebuild dropped and every later load threw `.regressed`, permanently. Same defect one door over for an absent blob beside a surviving anchor. Severity MEDIUM (a self-inflicted availability brick on the recovery path; the union instinct itself was correct). | **FIXED at gortyn/1.1 session H.** Recovery seeds the rebuild from the anchor's monotonic quantities (`recoveryBaseline`): epoch = max(anchor, confirmation) — the manual confirmation honored only upward; ledger keys under sentinel epoch 0 (replay protection now SURVIVES the loss); tombstone uuids with nil petnames (display-only loss). Membership stays non-recoverable — the all-`new` identity-reset shape stands (ADR 0030 d9). |

Three things this says about *method*, all worth carrying into the next review:

- **The verifier was reviewed; the values it verifies were not.** The same shape
  as G1 (the approval surface was not reviewed) one layer down — and the same
  cause: everything that *looked* like the security boundary got read, and the
  inputs crossing it did not.
- **Test fixtures encoded the defect.** Every golden vector carried a filler
  byte pattern where a capability key belongs, which was legal precisely
  because the slot was unvalidated. Fixture placeholders in a signed format
  are worth auditing as a class: they are an executable statement of what the
  format is believed to permit.
- **The test double determined what was observable.** `InMemoryBaselineStore`
  models one keychain item — its `corrupt` is a bool a save heals — which is
  right for asserting how the engine ROUTES each error and structurally blind
  to anything arising from the INTERACTION of the two stored items across a
  save/reload cycle. Both M2's premise and all of M3 lived in that blind spot;
  neither was findable until the two-item `AnchorBackedBaselineStore` existed.
  When a guard spans multiple stored artifacts, at least one double must store
  all of them as the real bytes.

## Not covered by this review

The completeness pass flagged that the three adversary classes cover **couriers
and code** but not the **mint side**: the phone itself, the ceremony/AirDrop
rail, and the composer — plus **the vendor as a principal** (N8's third
qualification is the one piece of that which did get analysed). A stolen or
coerced phone, a hostile App Store / distribution channel, a malicious harness
inside a sandbox, and a hostile coordinator (as distinct from a hostile relay)
were not analysed. Those are the next review's scope.
