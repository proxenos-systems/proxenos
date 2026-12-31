# PRD: release-readiness T8 — the free relay tier, for the test period

> **Status:** OPEN. T8.1, T8.4 and T8.5 are built, and T8.3 but for the phone's
> choice of a shorter lifetime, with their records in `results/`; T8.2, T8.6,
> T8.7, T8.8 and T8.10 are not, and of T8.9 only the README's billing bullet is
> done (#968). State of 2026-12-30. Planned 2026-10-15. Written by the T8 S0b
> session (Opus 5.5) after ADR 0028's amendment was ratified on 2026-10-15
> (#653, merged at `b63e7072`). One full design review ran in-session (Opus
> 5.5, fresh context: 1 blocker, 12 majors, 11 minors, all applied or put to
> the operator); one cross-model round follows. Every mechanism and every
> number below is a HYPOTHESIS until a builder executes or measures it.
> **Scope:** the free relay tier for the **test period** (ADR 0028 decision
> 17: from the first free relay to the public release), and the named
> decisions the public release needs (§Named decisions). Gate RELEASE item
> REL-6 closes on T8.1–T8.10, plus T8.11 (invite codes) only if the operator
> rules it in. T8.12 (the one-time purchase) does not gate the first public
> release and is built only when the operator decides to offer it (ADR 0028
> decision 21).
> **Not in scope:** a device gate (decision 10 is the recorded fallback,
> D3); the Android Root app; any change to paid relays beyond binding rule
> 1 and RT2-03 (D4's connection ceilings are built; its budget in bytes
> waits for T8.2's measurement); `future/0190` §14 item 2's delete cooldown
> (device-gate only) and item 4's StoreKit config (owned by the beta
> track's W1/R-items).
> **Read with:** [ADR 0028](../../decisions/0028-relay-entitlement-and-subscription-tiering.md)
> §Amendment (the decisions and the binding rules govern; this PRD
> sequences them) · [`future/0190`](../../future/0190-a-free-relay-tier-design-input.md)
> (design input: §2 iroh-relay, §3 bounds, §6 logging, §7 data inventory,
> §8 approval surface, §9 custody, §10 copy, §11 evidence, §12 findings,
> §14 build items) · [`future/0188`](../../future/0188-the-relays-default-journal-records-client-addresses.md),
> [`future/0189`](../../future/0189-the-entitlement-service-logs-each-roots-voucher-fetches.md),
> [`future/0130`](../../future/0130-member-cert-validity-is-an-unexamined-constant-in-the-signer.md)
> · [README.md](README.md) §T8, REL-6 ·
> [`docs/plan-template.md`](../../plan-template.md).

## Thesis

Free relays let an unpaid mesh connect off-LAN at a capped rate, while
holding nothing per mesh beyond its live connections, the operator's
deny-list and, only if the operator rules them in, RAM-only rolling counters
(D1) and revocation entries (D7). They are testing-grade:
the structural limits and the deny-list are the only abuse bound in the test
period. The test period produces the evidence the operator needs to rule on
the public release's gate. *(2026-12-27: the gate is ruled, none. The evidence
now answers whether the free relays can be sustained and whether abuse needs a
gate; ADR 0028 decision 21.)*

Three goals, each answered once in §Warrant:
- **G1. Free admission.** A seat with a FREE voucher and its own DeviceCert
  is admitted to a free box by a stateless check (decision 12).
- **G2. The bulk guard.** A per-connection receive rate and a per-root
  connection cap constrain sustained traffic on established connections.
  Fresh connections receive fresh burst credit, so their product is not
  an unconditional per-mesh throughput bound. The rate balances the
  measured floor of ssh, signing and inference traffic with the operator's
  egress budget; the box's `tc` cap bounds total spend (§The cost bound).
- **G3. The release evidence.** The test period yields what decision 17's
  release ruling and the numbers need, without a durable per-mesh record.
  *(2026-12-27: now for the two questions above; ADR 0028 decision 21.)*

## Decision

### What this PRD commits to

- **The order.** The preconditions first (`future/0188`, `0189`), RT2-03's
  `(rail, plan)` table in the FIRST build session, the member-cert ceiling
  before free admission (decision 20), then the formats, the free routes,
  stateless admission, the budgets and the deny-list, the seat and Root
  surfaces, the fair-use page and disclosure, and the evidence and close
  (§Milestones).
- **The bulk guard is structural (item a).** Free boxes set
  `Limits.client_rx` and our `AccessControl` holds a per-root live-connection
  cap. No iroh change. Its numbers come from T8.2's measurement of ssh
  interactive, signing and inference token streams.
- **The iroh-relay hook is a decision for the operator (item b, §Named
  decisions D1).** It has two halves (operator ruling, 2026-10-15):
  - **tenant tags,** so a free relay forwards only between connections of
    the same root. The warrant is privacy and abuse attribution, NOT bulk:
    devices of one mesh share a root.
  - **per-connection relayed-byte counters,** sent and received, readable
    while the connection is live. The warrant: a block should rest on
    evidence, and today iroh-relay exposes only process-wide totals, so
    "which mesh is heavy" can't be answered. They feed RAM-only rolling
    per-mesh counters (binding rule 8's shape: no IPs, no time series).
- **The root-signed revocation note is a design item for the operator
  (item c, §D7).** It closes what same-root forwarding leaves open. Its
  tension with decision 12's stateless free boxes is an open ruling.
- **The abuse lever is volume** (operator ruling, 2026-10-15). The relay
  never sees content, so heavy scp or tunneled video is judged by volume
  only, from the counters, and acted on with the on-box deny-list plus rule
  2a's sweep: a temporary block by root.
- **Rulings are test-period rulings.** Every ruling of 2026-10-15 is scoped
  to the test period. The public release's gate is decision 17's open
  ruling, taken before REL-6 on this PRD's evidence (§Named decisions D3).
  *(Settled 2026-12-27: no gate, ADR 0028 decision 21.)*
- **Normative text changes only in the operator's words:** ADR 0028, ADR
  0012's note, `invariants.md` and `.claude/rules/mesh.md` (T8.9).
- **Dependencies.** One possible new dev-dependency: `cargo-fuzz`'s
  `libfuzzer-sys` for a new `proxenos-mesh-cert/fuzz` crate, on the
  `crates/proxenos-ssh-agent-broker/fuzz` pattern (flagged in T8.4's
  kickoff before it is added). A vendored `third_party/iroh-relay` (D1,
  ruled option 2), a security review at each re-vendor.

### Calls worth vetoing

1. **No integration branch.** Each build session lands its own READY PR to
   `main` (the release-readiness branch model). Partial work on `main` must
   serve no one, so every surface lands dark:
   - agora's free mode is off unless a box is configured for it;
   - entitlementd's free routes are inert unless a FREE key is configured;
   - Root's free-registration UI sits behind a build flag until T8.10.

   The alternative is a `release-readiness/t8` integration branch with
   sub-PRs; it buys nothing while every surface stays dark.
2. **RT2-03 includes the voucher-expiry clamp.** RT2-03's fix list also
   clamps a PAID voucher's expiry to the row's period end plus a grace, so
   a refund or lapse doesn't buy up to ~8 days. The grace is the operator's
   number (§Numbers N15). Drop the clamp and RT2-03 is the table alone.
3. **The ratification's owed prose sweep lands in T8.1.** `future/0190` §11
   says the ratifying change attaches a classified `scripts/prose-grep.sh`
   sweep (`2.99`, `29.99`, `subscription-or-nothing`, `paid feature`,
   `purchase-gated`, `LAN-only`, `free tier`, `VOUCHER_TIER_PAID`). #653 did
   not. T8.1 runs it and classifies every hit.
4. **The measurement runs early and attended (T8.2).** It needs the
   operator's own seats and a rig box, and nothing in T8.3–T8.6 waits on it;
   T8.7 does.
5. **The rig is key-coupled, by compiled-in keys.** Every pre-launch
   free-box test runs as a rig: a process with no production FREE issuer
   key pinned (binding rule 9). Rig runs may log identifying lines; serving
   boxes never do. For the binary to tell a production key from a rig key,
   the production FREE public keys are COMPILED IN (a config file can't
   bind it: an operator could pin a production key and still call it a
   rig). So the production key set exists before the free-box release
   build (T8.10's entry), and adding a key is a release.
   - **A release build trusts ONLY its compiled-in set.** It refuses any
     configured BASIC issuer key at startup, and has no identifying-line
     lift at all.
   - **Rig keys exist only in a rig/test build:** a separate build whose
     trusted production set is EMPTY. It reads its rig key from config,
     but accepts it only if it matches a test-only public key compiled
     into that rig artifact. An arbitrary configured key is not authority:
     in particular, copying a production public key into rig config must
     refuse startup. Rig keys are generated separately and never promoted
     to production issuers; changing the rig's allowed key needs a rebuild.
     The identifying-line lift exists only in this artifact.
   - **Build selection is explicit and exclusive.** Mixed production/rig
     features fail the build; a release artifact with an empty production
     set refuses startup. Neither `debug_assertions` nor an empty set
     selects the rig or enables its lift. The release packaging check
     rejects a rig artifact and any overlap between production and test
     issuer keys.
   - So no config edit on a serving box can add an issuer key or turn the
     lift on.

### Warrant

- **G1, free admission:** not a fix · who needs it: test-period users
  (beta testers and the operator's own meshes), then the public release
  (REL-6, ruled 2026-10-05) · the commitment: a FREE value in the signed
  voucher format, three root-signed proof artifacts and their domain label,
  the connect token's unsigned shape, three entitlementd routes and one
  table, a free-box mode in `proxenos-agora`, and new invariants (all under
  ADR 0028's amendment) · the cheapest alternative, no free tier (decision
  1), loses: the operator reversed decision 1 under the PBC charter
  (ratified 2026-10-15).
- **G2, the bulk guard:** not a fix · who needs it: every free mesh, and
  the operator's spend · the commitment: two values on free boxes (a rate
  and a per-root cap), no wire field, no ADR text beyond rule 7 · the
  cheapest alternative, the per-box byte cap alone, loses: one mesh could
  spend a whole box with steady traffic. A block alone loses too: it is
  reactive, and rule 7 makes the rate the bulk control. Reconnect churn
  remains a measured residual of the chosen controls (§The cost bound).
- **G3, the release evidence:** not a fix · who needs it: decision 17's
  release ruling, and the Q4 numbers · the commitment: evidence records
  only, counts-only, never per mesh · the cheapest alternative, ruling the
  gate without test-period data, is what the operator declined on
  2026-10-15, when they scoped the rulings to the test period because the
  release's needs aren't known yet. *(2026-12-27: ruled, no gate; see the
  thesis.)*
- **RT2-03, the `(rail, plan)` table:** the deployed service produces the
  state by configuration. The voucher route mints PAID for any active row
  without reading its plan, so any product id the deployment adds to
  `PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS` (a tip jar, `relay.monthly`)
  redeems as a paid relay. Ruled first in README §T8 · who needs it:
  revenue integrity once any second product or rail exists · the commitment:
  no permanent mechanism (an internal table; refusals reuse existing
  strings) · the cheapest alternative, rule 6's separate free table (which
  `root_status` never reads), already closes the free half; the plan half
  (a tip jar or `relay.monthly` row minting PAID) still needs the table, so
  the table stands. *(Built in T8.1, #666, merged 2026-10-16.)*
- **The member-cert ceiling (decision 20):** not a fix · who needs it: free
  relays (rule 2 reaches it through `verify_cert`) and every seat · the
  commitment: a verifier refusal, strictness-only · the cheapest
  alternative, #19's relay-only `not_after` cap, loses: the operator ruled
  the seat-side ceiling (decision 20; `future/0130`'s release half). Its
  form is a remaining-life bound (§D8, ruled 2026-10-15): Root mints every
  cert with `not_before = 0`, so its issuance lifetime can't be recovered
  from the cert's fields.
- **The iroh-relay hook (D1), tenant tags:** not a fix · who needs it: free
  meshes' privacy (cross-mesh liveness probes and pushes) and the
  operator's abuse attribution (a block rests on a mesh's own endpoints) ·
  the commitment: a per-connection tenant tag inside iroh-relay; upstream,
  or a vendored patch with a security review per re-vendor · the cheapest
  alternative, drop it and keep the residual disclosed by rule 12, is D1's
  option 3.
- **The iroh-relay hook (D1), byte counters:** not a fix · who needs it: the
  operator's block decisions (evidence instead of a guess) · the
  commitment: RAM-only rolling per-mesh counters, keyed by root fingerprint
  only, never joined with `ee/`, read on-box only (finding #10's form), and
  a ZDR pass on that read surface before it ships · the cheapest
  alternative, blocks on cert-proven connection counts alone (rule 7 as
  written), stays the test-period default until the counters exist.
- **The revocation note (D7):** not a fix · who needs it: every free mesh
  that removes a device (its former device stops spending the allowance,
  probing, or pushing at its former seats) · the commitment: a new signed
  ceremony artifact (a domain label, vectors), a seat-delivered input on
  free boxes, a RAM-only per-root list, and a departure from decision 12
  that the operator rules on · the cheapest alternative: a shorter cert
  lifetime (decision 20's phone choice) plus a relay-side lower ceiling,
  which shrink the window without closing it.

### Data inventory

Every stream the test period adds or changes. Numbers marked N are in
§Numbers.

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Free registration, renewal, delete | root public key, a single-use server nonce, the root's proof-of-possession, the source IP of the TCP connection | Root → entitlementd (via its reverse proxy) | the nonce and a per-source rate bucket in RAM; no log line on these routes, nor at the proxy (rule 10) | nonce: until spent or its TTL (N12); bucket: its window (N13); a restart ends both |
| The free-registration row | `root_pub_hash` and an expiry, nothing else (rule 6) | entitlementd only | SQLite `WITHOUT ROWID` table, `secure_delete=ON`, WAL truncated periodically (finding #8) | until its expiry (rounded up, N10) or a proven delete; a tick deletes expired rows; the volume is not backed up, or its backup retention ≤ the rounding |
| FREE voucher fetch | root public key, source IP; the FREE token in the reply | seat → entitlementd's FREE route, daily cadence (rule 3) | nothing per request; no per-root identifier in any log line on the free routes | n/a; log retention named in days (N17) |
| Connect token at a free box | the FREE voucher; the DeviceCert (root key, custody class, device keys and id, user id, role, routes, `not_after`; it carries no signing time, D8); the client IP | seat → free box | a RAM record per live connection: root fingerprint, endpoint id, connection id, `expires` | until `on_disconnect` (rule 2a); a restart ends all |
| Per-root live-connection count | root fingerprint → count | free box | RAM | until the root's last connection closes |
| Same-root tenant tag (only if D1 builds it) | root fingerprint per connection, compared per forward | inside the relay | RAM, beside the connection | until `on_disconnect` |
| Revocation notes (only if D7 is ruled in) | root, removed endpoint ids (or cert serials), each revoked cert's `not_after`, a monotonic counter, the root signature; reveals that and when a mesh removed a device | phone (a ceremony file) → seats → free box (a rate-limited route) | free box RAM, per root, bounded (N21) | each entry until its revoked cert's `not_after`; a restart ends all until seats re-deliver |
| Per-connection byte counters (only if D1 builds them) | bytes sent and received per live connection | inside the relay → our `AccessControl` | RAM, beside the connection | until `on_disconnect` |
| Rolling per-mesh counters (only if D1 builds them) | root fingerprint → bytes over the rolling window (N18); no IPs, no endpoint ids, no time series | free box; read on-box only (finding #10's form) | RAM | the window rolls over; a restart ends it; never written to disk or the journal |
| Relayed datagrams | end-to-end-encrypted QUIC payloads, source and destination endpoint ids | seat → free box → seat | RAM queues | transit only |
| Relay QUIC address discovery (a free box runs agora with `[relay.tls]`, so it serves it on UDP 7842) | a prober's source IP and UDP port as the box sees them, and the QUIC/TLS connection state; no endpoint id, no voucher and no certificate (the prober presents none), though the box could join the UDP port to a seat's relay connection by IP and timing | any prober → the free box, which returns that address to the prober | box RAM only; not the journal | the connection's life: a seat keeps one connection per address family open while that box is in its map; it ends when the seat stops, when the box restarts, or after 35 s without traffic |
| iroh-relay's `sent_to` map | source endpoint id → destinations it sent to (`server/clients.rs:36,215`); D1 binds each relation to the admitted tenant/connection so a later endpoint owner gets no cross-root departure notification | inside the relay | RAM | at most until the SOURCE's last connection closes; D1 may discard stale relations earlier |
| The deny-list | root fingerprint and expiry per entry | operator, on-box CLI → file → relay (read-only) | a file on the box: not version-controlled, excluded from snapshots | the relay ignores an entry past its expiry (N14); the file keeps it until the CLI prunes, which the box contract runs on a timer at most every N14b, so file retention ≤ N14 + N14b |
| Free-box journal | info: summary counts only; identifying lines at `debug`, which a serving box never emits | free box → journald | volatile journal, or a stated `MaxRetentionSec` (N16) | volatile: until reboot; else N16 |
| Relay-wide metrics | process totals (bytes, connections, `bytes_rx_ratelimited_total`, `conns_rx_ratelimited_total`) plus our aggregates (§Observability); labels: box and tier only | free box → the operator's Prometheus, over a private interface | RAM on the box; the operator's Prometheus | box: process lifetime; Prometheus: N26 |
| Public dashboards (only if the operator publishes) | daily totals, rounded, delayed (N27); never per mesh | the operator's Grafana → the public | the published panels | permanent once published; a ZDR pass precedes each panel |
| Rig journal (pre-launch tests only) | identifying lines (roots, endpoint ids, IPs) from synthetic meshes and the operator's own seats | rig box → journald | the rig box's journal | volatile, or deleted at the rig run's close step; the record keeps no identifiers |
| The seat's FREE token cache | the FREE voucher (root key, tier, expiry, issuer signature) | entitlementd → seat | its own file in the seat's state dir, never `voucher.b64` (finding #12) | until replaced by the next daily fetch, or its expiry |
| nftables per-IP rate meter | source IP and a counter | kernel on the free box | kernel RAM, no `log` | the meter's timeout (N13b) |
| Box byte cap | box-wide byte totals | `tc` egress shaping on the box; the provider's traffic graph | kernel counters; the provider's graph | kernel: until reboot; provider: its retention (disclosed; outside our control) |
| Paid relays after `0188` | access lines without span fields; slot-less lines at `debug` | agora → journald | journald | the stated `MaxRetentionSec` (N16) |
| entitlementd paid routes after `0189` | no per-root identifier at info or above | entitlementd → container log | the log driver | named days (N17) |
| T8.2/T8.7 measurements | stream-class rates, configured limits, measurement intervals, aggregate admission/byte counts and total egress; no payload, root ids or endpoint ids, and no D1 per-mesh counter export | operator seats and rig clients, plus box totals → the measuring session | the evidence records `T8.2.jsonl` and `T8.7.jsonl` (permanent, in the repo) | permanent; aggregate measurements and their parameters only |
| Registration-rate counter (T8.5) | an aggregate count of new free registrations per period; no roots, no IPs | entitlementd, read on-box | RAM | the period rolls over; a restart ends it |
| The purchase binding (only if T8.12 is built) | `(rail, original transaction id) → current stable root`; verified product/plan and environment; current entitlement/refund state and latest verified store-event order; a block flag with its expiry (Q-d ruled (i): no reason); the lifetime restore-rebind count and last restore's date (for the cooldown) | Root → entitlementd; verified lifecycle notifications from the store | entitlementd's store, beside the subscription rows, kept apart from usage; fixed bookkeeping per purchase, no accumulated root-move history | binding/bookkeeping: the purchase's life; refund revokes entitlement, not an unexpired purchase block; beta (sandbox) eligibility and bindings end at the release cutoff; the block flag ends at its own expiry (≤ N14) |
| Release evidence (T8.10, D3) | counts only: registrations, blocks, box totals, rate-limit hits; never per mesh | on-box reads and the entitlementd row count | the evidence record | permanent; counts only |

### Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| FREE issuer key: generation | the entitlementd host, at T8.10's entry, by the operator, before the free-box release build (its public half is compiled in) | software P-256 | the service operator |
| FREE issuer key: at rest | entitlementd, a file of mode 0600, zeroized in use | plaintext file, software | the service operator |
| FREE issuer key: public halves | a PLURAL set compiled into the free-box build (finding #17; §Calls 5) | public | anyone; trusted only on free boxes |
| FREE issuer key: rotation | release and roll a build pinning old + new public keys, then switch entitlementd's mint; after old vouchers expire, release and roll a build removing the old key (a compromise may require immediate removal) | private key as at rest; public pins in the two release artifacts; no config-pinned addition | the service operator |
| FREE issuer key: backup | none (hypothesis H5: FREE vouchers are short-lived, so a lost key is replaced by rotation); the key file lives off any backed-up volume | — | — |
| FREE issuer key: leak | mints FREE admission for any root; recovered by rotation; never trusted on paid boxes (rule 13) | — | — |
| Rig FREE key (T8.5–T8.10 tests) | generated for tests separately; private half on the rig only, public half compiled into its rig artifact and matched against config; never promoted to a production issuer | software private key; public build pin | the session's builder |
| Mesh root private key | the phone's Secure Enclave; signs the three root proofs | hardware-held | no one else (decision 8) |
| Device transport keys | unchanged | unchanged | unchanged |

The DeviceCheck, App Attest and Play Integrity rows of `future/0190` §9 are
release-gate design input, not test-period custody (decision 17).

### Approval surface

**Root's three proofs-of-possession (registration, renewal, delete).**
- *What the approver sees:* Root's copy naming the action and the mesh, then
  Face ID for the root key.
- *Can a compromised composer change what is signed without changing what
  is seen?* Not if the action is bound into the signed bytes. T8.4 fixes the
  binding IN THE SIGNED BYTES (a per-action field or label), so a nonce
  fetched for "renew" can't be spent on "delete". `future/0190` §8 left this
  open; this PRD picks signed-bytes binding over server-side nonce scoping,
  because the latter trusts the server's bookkeeping.
- *Diff or inventory?* A single action.
- *Naming:* Root's copy; nothing on the wire names the action for display.

**Free relays entering the phone-signed relay list (finding #14, T8.8).**
- *What the approver sees:* the relay-list change as a diff (the free
  suffix added or removed), beside §10's "what a free relay sees" copy.
- *Compromised composer:* the list is root-signed on the phone; Root renders
  the diff from the bytes it signs (the ADR 0019 rule).
- *Diff or inventory?* A diff.
- *Naming:* the suffix itself, rendered by Root; no label field.

**The member-cert lifetime choice (decision 20, T8.3).**
- *What the approver sees:* the lifetime in days at the ceremony, with the
  copy on what a shorter lifetime costs (more renewals, an always-on aging
  warning).
- *Compromised composer:* the signed `not_after` is computed on the phone
  from the shown choice; verifiers refuse anything over the ceiling.
- *Diff or inventory?* A single value per ceremony.
- *Naming:* none on the wire.

**The FREE voucher** (machine-signed): as `future/0190` §8.

**The operator's block** (nothing signed): as `future/0190` §8, except that
§8's "there is no volume" no longer holds if D1 builds the counters. Then
the operator sees a root fingerprint, its live-connection count and its
volume over N18, on the box only. The block itself is still a diff of one
entry and its expiry, never automatic.

**The revocation note (only if D7 is ruled in).**
- *What the approver sees:* the ceremony's membership diff, which already
  shows the removal.
- *Compromised composer:* the note is assembled through the FFI from that
  same diff, so it can't list a device the approver didn't remove, or omit
  one they did.
- *Diff or inventory?* A diff (the removals).
- *Naming:* Root's petnames for the devices; the note carries only ids.

### Disclosure

- **Rule 12's list,** before the first free relay serves: Root, the desktop
  Fleet pane, the pricing page and the release note (T8.8, T8.9).
- **The fair-use page** (T8.9): testing-grade, the per-connection and
  per-mesh limits in plain words, blocks and their expiry, "box full".
- **The speed limit's words** (operator ruling, 2026-12-27,
  rr-operator-3058): `future/0190` §10's "Speed" line, letter for letter, on
  the fair-use page and in each place of rule 12's list. A user meets it
  first in Root's ceremony that adds a free relay (T8.8), before any traffic
  uses one.
- **Changelog fragments** per user-visible change: the RT2-03 clamp (if
  kept), the member-cert ceiling, the lifetime choice, the free relays.
- **Public dashboards,** if published: what they show (daily totals,
  rounded, delayed) on the fair-use page.
- **BYO relay as a first-class path** in the docs and on the fair-use page
  (D3).
- **The test period's terms** in the release note: free relays may change
  or end, and the public release may add a gate (decision 17). *(2026-12-27:
  no gate at the public release, but bad-faith usage can lead to one later.
  The limits can change with actual usage, and the free relays end only with a
  notice period; ADR 0028 decision 21.)*

### Evidence

- **T8.2, the measurement:** clause 2 (the rate, burst, per-root cap,
  per-box cap and budget are derived from it) and clause 1 (live seats).
  Record `docs/prds/release-readiness/results/T8.2.jsonl`.
- **T8.6, admission on a rig box:** clause 1 (the sweep and caps on a live
  box, the journal check by fixture values per finding #4, the metrics
  export) and clause 3 (the splices that prove each check discriminates).
  Record `T8.6.jsonl`.
- **T8.7, the bulk guard and the box cap:** clause 1 (a rebuilt client on
  a live rig), clause 2 (stable-connection and churn measurements informing
  the budget) and clause 4 (the applied `tc` byte cap leaves no code).
  Record `T8.7.jsonl`.
- **T8.10, the first free relay and the close:** clause 1 (the operator's
  own meshes on a serving box; the simulation load on the rig) and clause 4
  (the box contract applied). Record `T8.10.jsonl`.
- **T8.1, T8.3, T8.4 and T8.5:** clause 3. Their accept checks cite
  splices proved to discriminate, and T8.4 a locally-run fuzz time; CI
  doesn't re-run either, so each pins its head in a record
  (`T8.1.jsonl`, `T8.3.jsonl`, `T8.4.jsonl`, `T8.5.jsonl`). A splice that
  runs under CI (a committed `panoptest` integrity file) needs no record.
- **T8.6's vendored iroh-relay patch** (D1, option 2) is in `T8.6.jsonl`
  too:
  - a splice that drops the tenant-tag compare must turn the cross-root
    test RED;
  - a splice that breaks a byte counter must turn the counter test RED;
  - the rig run shows a cross-root forward dropped on a live box;
  - the Fable security review's verdict on the vendored diff;
  - the ZDR pass on the counters' read surface.
  This is also the acceptance contract for EVERY re-vendor and for replacing
  the patch with an upstream equivalent. The upgrade reruns the forwarding
  and counter tests, their discriminating splices and the live cross-root
  rig check on its own CI-accepted head, with a fresh security verdict and
  ZDR assessment of the read/export surfaces. Its own registered evidence
  record carries those proofs (clauses 1 and 3), the upstream version and
  the patch/artifact identity. `T8.6.jsonl` remains the historical first
  build's record; it cannot certify a changed forwarding implementation.
- **T8.8's two sessions:** B7's live D6 coordination run is clause 1,
  recorded in `T8.8a.jsonl`; B8's local bounded-egress assertion and its
  discriminating splice are clause 3, recorded in `T8.8b.jsonl`.
  Since owed/release-readiness/t9/23 (2026-10-29), CI's `agent-hooks` job
  also runs `assert-bounded-egress.sh` on the real tree (`invariants.md`,
  Root's egress rule); B8's local run stays that session's own clause-3
  evidence. Each session collects on its OWN
  CI-accepted head and registers its own close block, so neither inherits
  proof from the other's earlier or independently built tree.
- **The plumbing** (`tools/evidence/README.md` is the contract). The
  results registry's `require_registered`, `^[A-Z]\d+[a-z]?\.jsonl$`,
  doesn't admit dotted names. So the first collector (M1, or B1 if it
  collects first) widens it to
  `^(?:[A-Z]\d+[a-z]?|T8\.\d+[a-z]?)\.jsonl$`.
  Each `T8.N` record entry (including `T8.8a` and `T8.8b`) carries its OWN
  `file` (this PRD) and
  `id_pattern` (`T8-\d+[a-z]?|REL-6|\d{4}`), and the anchor
  `*Close texts (<date>, release-readiness/T8.N — ` in §Close texts below.
  Each milestone's accept criteria are the numbered item `T8-N` (T8.8
  splits into `T8-8a` and `T8-8b`), which its close text cites. The anchor
  includes that same suffix for a split record.
- **No record:** T8.9. Its gate tests and approved text express the claims.
- **Sweeps:** T8.1 runs the ratification's owed sweep. Any measurement that
  corrects a stated fact (a rate, a lifetime, a bound) closes with a
  classified `scripts/prose-grep.sh` sweep, per the template.

## Named decisions

Each is the operator's. None is decided here.

### D1. The iroh-relay hook: tenant tags and byte counters (RULED: option 2)

**What is being decided.** How we get one small hook into iroh-relay, which
has two halves (operator ruling, 2026-10-15):
- **Tenant tags.** A free relay forwards a datagram only between
  connections admitted under the same mesh root. iroh-relay 1.2.0 forwards
  to any connected destination (`client.rs:524` → `Clients::send_packet`,
  `clients.rs:200`), and `AccessControl` sees only connect and disconnect,
  so this can't be built on top. The shape: an immutable tag returned from
  `on_connect`, carried with that connection's guard and compared with the
  actual destination connection in `send_packet` (drop on mismatch).
  A synchronous policy hook is equivalent only if it receives those
  CONNECTION identities/tags, not just endpoint ids.
  - The source tag comes from the sending actor, including when it is an
    inactive duplicate. One endpoint can hold certs under two roots;
    `clients.rs:81-93` parks the old connection without stopping its sends.
    Looking up the source's currently active connection would let an
    inactive connection borrow another root's tag.
  - The destination tag check and enqueue use the same selected connection,
    with no lookup between them that could select a replacement. Missing
    tags refuse in free mode; the existing paid/BYO paths retain their
    forwarding behavior.
  - The boundary also covers `PeerGone`: `clients.rs:149-152` sends it to
    the destination's CURRENT active connection, although `sent_to` can
    predate that connection. Bind the relation to its original tenant and
    connection and drop stale/cross-root notifications; otherwise a
    destination that reconnects under another root learns when the old
    mesh's source disconnects, despite the datagram compare.
- **Per-connection relayed-byte counters,** sent and received, readable
  while the connection is live: a stats handle with the connection guard,
  or `stats(ConnectionId)`. Attribute them to those same admitted
  connections, including inactive senders and replacement destinations.
  Today the actor's byte metrics count datagram payload bytes
  (`client.rs:464`, `:509`), not every frame: pings/pongs have separate
  counters, and the byte increments do not prove successful delivery.
  T8.6 defines received, forwarded and dropped bytes explicitly and tests
  failed/cross-root sends, so a block never charges a destination for bytes
  that were refused before enqueue.

The coordinator sized the tenant-tag half at a few dozen lines plus tests
(2026-10-15). The counters are of similar size (hypothesis H8).

**What tenant tags close, and what stays open.**
- Closed: pushes from other meshes, and liveness probes from other meshes
  (`future/0190` §12 residual a).
- Closed: a removed device relaying with an accomplice OUTSIDE the mesh;
  the accomplice would need a cert under the same root.
- Closed: misattribution. Traffic that counts against a mesh runs between
  that mesh's own endpoints, so a block rests on them.
- **Open: a removed device's reach into its own mesh.** It still holds a
  cert under the mesh's root until `not_after`, so the relay keeps
  forwarding between it and the current devices (which drop its traffic),
  and between it and any other holder of an old cert of that root. Closing
  this would need the relay to know current membership, which free relays
  deliberately don't hold (decision 12).
- Open: bulk traffic between two devices of one mesh. They share a root.
  That is G2's job.

The ADR text says the same (amended on #653, 2026-10-15): same-root
forwarding stops a removed device relaying to anyone outside the mesh, and
a root-signed revocation note (D7) would close the rest.

**What the counters give, and what they cost.**
- They give a block its evidence: per-mesh volume over a rolling window
  (N18), read on-box only.
- They are a per-mesh usage value, so they must stay RAM-only, keyed by
  root fingerprint only, never joined with `ee/`, with no IPs and no time
  series (binding rule 8), and their read surface takes finding #10's form
  and a ZDR pass.
- **Rule 8 tension.** Rule 8 says counters wait for upstream, with a
  patched pin "only on real abuse". Option 2 (ruled below) vendors the
  counters before any abuse, so rule 8 changes in the operator's words.
  - **Draft for rule 8's amendment** (for the operator to word; not ADR
    text): "Per-connection relayed-byte counters come from a vendored
    iroh-relay patch (`third_party/iroh-relay`), offered upstream and
    dropped once upstream lands an equivalent. The patched pin is a
    security review at each re-vendor. The counters stay RAM-only, keyed
    by root fingerprint only, never joined with the `ee/` linkage, and
    never exported as a metric label."
- **Open ruling: the counters and decision 12.** Rolling per-mesh counters
  hold per-root state beyond a live connection, the same tension D7 names.
  Does rule 8's "if counters are ever built" settle decision 12 for the
  counters? The operator rules on it alongside D7. This PRD doesn't
  pre-decide it.

**Ruled 2026-10-15: option 2.** Build and vendor iroh-relay (tenant tags
and live byte counters) under `third_party/` in T8.6, and offer the patch
upstream.
- The operator contacts n0 directly, to share the project and the features
  it needs, and lets n0 set their own timeline.
- Upstream landing gates nothing. The vendored copy is dropped if and when
  an equivalent lands.
- Filing upstream is the operator's, never a session's.

The options as they were put:

**Option 1 — upstream first (the coordinator's recommendation).** File the
iroh-relay issue and offer the PR for both halves, in the shape above.
Vendor under `third_party/` only if upstream hasn't landed by the check at
B9's entry (V1 then runs before B9, so the normative lines it changes get
an attended session).
- Pros: if it lands, no vendored crate to keep; it helps every multi-tenant
  embedder; rule 8 holds as written.
- Cons: upstream timing is not ours; if it misses, we vendor anyway, late,
  under launch pressure. Filing is outward-facing: the operator files.

**Option 2 — build and vendor now.** Patch iroh-relay under
`third_party/iroh-relay` in T8.6, and offer the same patch upstream.
- Pros: certain, and in place before any free relay serves; the rig tests
  exercise it from the start; blocks rest on volume from day one.
- Cons: a second vendored iroh crate from now on, with a security review per
  re-vendor and a rebase per iroh release (the `third_party/iroh` #4390
  precedent); conflicts with any upstream shape that differs; rule 8 needs
  the operator's words.

**Option 3 — drop it and accept the residuals.** Keep rule 12's disclosure
and `future/0190` §12 a; blocks rest on connection counts (rule 7).
- Pros: no cost; `client_rx` and the per-root cap constrain steady traffic
  (§The cost bound qualifies bursts and churn), and these residuals already
  exist on paid relays.
- Cons: free relays answer cross-mesh probes; a block can rest on traffic an
  outsider generated with a removed device; "which mesh is heavy" stays
  unanswerable.

**Reversibility.** Options 1 and 2 were reversible: a relay-side drop rule
and RAM-only counters, with no wire change. The normative lines above change
in the operator's words.

### D2. The tier value (RULED 2026-10-15: option a)

Stop-and-ask, a signed format (binding rule 14).

**Ruled 2026-10-15 (final): option (a).**
- BASIC = 2, in the voucher's existing closed tier enum, under the
  existing label `proxenos-relay-voucher-v1\0`. There is no new label.
- The existing PREMIUM (formerly PAID) = 1 vectors stay byte-identical,
  and a BASIC vector set is added.
- Separation comes from three layers:
  1. a separate BASIC issuer key, never trusted by premium boxes;
  2. a distinct typed verify (`verify_basic_voucher`, returning
     `VerifiedBasicVoucher`);
  3. the tier byte (`verify_voucher` stays PREMIUM-only).
- It ships with the fuzz target and the cross-tier property tests (binding
  rule 14).
- The three `tier = 2` "unknown" tests in `voucher.rs` move: the mint-side
  test (`:756`) goes to another unknown value; `:826` and `:1000` stay, as
  the pins that `verify_voucher` refuses BASIC (`future/0190` §5).

**The names (ruled 2026-10-15, D3 Q-c and with it).**
- The new tier's identity is BASIC, not FREE: "free" names the test
  period's price, not a tier. *(2026-12-27: the free offer keeps the BASIC
  identifier, but it is an offer of its own with the lowest limits; ADR 0028
  decision 21.)*
- The existing paid tier's identifier PAID becomes PREMIUM. It is a name
  change only: value 1 and its frozen golden vectors stay byte-identical.
  Once BASIC is purchased too, "PAID" no longer separates the tiers.
- ADR 0028's binding rules 1, 13 and 14 named the FREE issuer key, the
  FREE-only route, `verify_free_voucher` and `VerifiedFreeVoucher`. B3's
  step 0 renamed them in the operator's words (2026-10-30), before any
  code name froze.
- Identifiers stay plain and descriptive. Branding sits above the format
  and never enters spec text, the ADR or code names.
- This PRD's prose was written with "FREE", the ADR's word until
  2026-10-30: read its FREE tier identifier as BASIC and its PAID as
  PREMIUM. Code names follow the BASIC/PREMIUM identity from B3 on.

### D3. The gate, staged (needed before broad testing and before REL-6)

**Settled 2026-12-27 (ADR 0028 decision 21), in place of stages 2b and 3:** no
purchase and no gate is required at the public beta or the first public
release. A paid tier can be added at any time if there is demand. T8.10's
counts answer whether the free relays can be sustained. Stage 2a (invite codes)
stays open.

Decision 17's open ruling. As ratified, the test period has no gate, and
bad-faith usage triggers one earlier. On 2026-10-15 the operator set out a
TENTATIVE three-stage direction, sent for the PRD as options. None of it is
decided here. Each stage that adds a gate amends normative ADR text (decision
17, and decisions 10 and 11) in the operator's words.

**Stage 1 — friends and early testers (now): no gate, as ratified.**
- The bounds: the per-box budgets; the per-root cap and `client_rx` for
  steady traffic, with the burst/churn residual in §The cost bound; the
  deny-list and the sweep; and the abuse catalog's box-level triggers, all
  three N25 tiers.

**Stage 2a — the private beta (invited TestFlight): invite codes.**
- The operator issues codes, and each is bound to a root at redemption. The
  source is either App Store Connect offer codes or codes Proxenos mints.
- Pros: they bound Sybil with no platform mark, and the operator controls
  the rate.
- Cons: a code-to-root link at entitlementd (a data inventory row, with a
  retention); codes can be shared; it changes decision 17's "no gate in
  the test period" for this stage, in the operator's words.
- **Unverified:** whether App Store Connect offer codes redeem under
  TestFlight. If they don't, Proxenos-minted codes are the path.
- If ruled in, invite codes become a T8 milestone (T8.11), placed before
  the private beta opens.

**Stage 2b — the public beta (a public TestFlight link): the one-time
purchase, with no invite codes.**
- Under TestFlight the purchase is a free sandbox purchase. The bound comes
  from **binding each purchase's original transaction id to exactly ONE
  root** (a REQUIRED rule in the operator's direction). A non-consumable is
  bought once per Apple ID, and a restore returns the same original
  transaction id. So the bound is one basic root per Apple ID, even in
  sandbox.
- entitlementd therefore redeems sandbox purchases for this plan during
  the beta, through the narrow sandbox exception below. The exception lives
  ONLY in entitlementd: its per-plan bind policy and its redemption rule
  (`subscribe.rs:355`, `routes.rs:446-453`). Relays never
  see a store receipt: they verify vouchers only (ADR 0012). The rule
  exists because sandbox rows minted on a production deployment are free,
  so the exception covers BASIC only.
- **To verify in the stage-2 session, before any build:**
  - a sandbox non-consumable can be bought only once per Apple ID;
  - a restore returns the same original transaction id;
  - Google Play's equivalent of both.
- During the public beta, the Sybil bound is the number of Apple IDs, not
  money.

**Stage 3 — the public release (App Store and Play): the one-time purchase
at its real price.** This is the operator's stated direction (option A
below), and it remains their ruling at review.

**The one-time purchase ("basic managed relay access"): the operator's
direction.**
- **Price:** $2.99 to start, with fair-use terms. After the store's 15–30%
  cut, that nets about $2.09–2.54.
- **What it buys:** lifetime access to Proxenos-managed relays at the basic
  tier (a capped per-connection rate, fair use) for a mesh that can't
  connect directly. It is NOT unlimited and NOT a subscription. Direct
  peer-to-peer connections never need it.
- **Tiers by throughput:**
  - The basic tier's rate (N2) is set to be usable at low latency for
    inference, ssh and signing, and impractical for bulk transfer (file
    copies, video). It is measured from real traffic (T8.2), never guessed.
  - Premium relays (the $9.99/yr plan) have much higher limits, higher
    availability and more locations.
- **Sustainability:** §The cost bound's steady-connection estimates (from
  ~$1.30 to ~$10 a month across the rows still open), together with
  T8.2/T8.7's burst and reconnect measurements, inform N2 and the $2.99
  lifetime purchase. The table is not a worst-case per-mesh cost under
  churn. Even the lowest of them spends the net price within two months at
  full use, so sustainability
  rests on typical use being far lower, plus fair use and the deny-list
  (H12); the box cap is the unconditional spend control.
- **Why a purchase rather than a device ID (privacy shape):** it has the
  same shape the paid plan already has. Apple or Google see a purchase,
  and entitlementd holds a receipt-to-root link, kept apart from usage
  (ADRs 0012 and 0020). It links less over time than a renewing
  subscription. A device ID would add NEW marks at Apple and Google, plus
  the timing-join residual (`future/0190` §7).
- **Why it works:**
  - every root costs money at release, which is an economic Sybil bound;
  - a block follows the purchase, so evading it means paying again
    (the binding rules below);
  - it reuses in-app purchase and RT2-03's `(rail, plan)` table as one more
    plan row;
  - it works the same on both stores.
- **Costs:**
  - a lifetime cost obligation;
  - the store's cut;
  - the fair-use copy;
  - an open question: a purchase rail for desktop-only users.
- **It changes decision 11** ("avoid a $0.99 purchase unless strictly
  necessary") and decision 17, in the operator's words.
- **Proposals, 2026-10-26 (NOT ruled):** unlock phone surfacing with this
  purchase for an early period, and let a lapsed (unrefunded) yearly plan
  keep BASIC access through this purchase's binding rules. Both are recorded
  with their mechanics in [`future/0041`](../../future/0041-phone-app-packaging-and-third-party-surfacing.md)
  §4 (P1, P2). Neither changes T8.12 until ruled.
- **Rulings on this PRD's questions (2026-10-15, as recommended):**
  - **Q-a. Beta purchases END at release.** The sandbox exception switches
    off then. A trusted-tester ring (free managed access in return for
    feedback and debug payloads) is recorded as a possible LATER option,
    separate from BASIC. Nothing is built for it.
  - **Q-c. The tier's identity is BASIC,** in the signed format and the
    copy. "Free" names the test period's price, not a tier. *(2026-12-27: the
    free offer keeps the BASIC identifier, but it is an offer of its own with
    the lowest limits; ADR 0028 decision 21.)*
  - **Q-b. One active root per Apple Account.** The binding rules are
    below.

**The purchase binding (the operator's rules, 2026-10-15).**
- **The binding.** entitlementd binds `(rail, original transaction id) →
  root`, under `UNIQUE (rail, original transaction id)` (the precedent:
  migration 0001's `UNIQUE (rail, rail_subscription_id)`). The app presents
  StoreKit's signed transaction plus the root's proof-of-possession.
- **Refunds.** A refund notification revokes the binding.
- **Family Sharing** is OFF for the product. To verify: how Family Sharing
  treats original transaction ids.
- **A rebind moves the binding.** The old root stops getting vouchers, and
  lapses at its current voucher's expiry.
- **A block follows the purchase.** A block is recorded against the
  original transaction id as well as the root, and entitlementd refuses
  vouchers to any root bound to a blocked transaction. The relay's root
  deny-list still does the immediate disconnect.
  - **Open (Q-d): this crosses the privacy split.** Until now a block lived
    only on the relay box: a fingerprint and an expiry, recording "nothing
    outside its entry" (binding rule 11). Recording it at entitlementd puts
    an abuse judgment next to a purchase id that Apple can tie to a person,
    durably. The 2026-10-01 ruling and binding rule 8 kept usage-derived
    data away from the `ee/` billing linkage, and nothing yet gives the
    block an expiry.
  - Options:
    - (i) keep it, holding only a flag and an expiry equal to the relay
      entry's (N14), with no reason and no evidence; disclose it; amend
      rule 11 in the operator's words;
    - (ii) don't record blocks at entitlementd, so a block binds the root
      only, and a restore-only rebind (counted and cooled down) is the
      evasion bound;
    - (iii) as (i), but in a separate store with no join key except the
      transaction id.
  - **Ruled 2026-10-15: option (i).** A block on a purchase is a flag only,
    with no reason, expiring with the relay entry (N14). It is disclosed,
    and rule 11 is amended in the operator's words before T8.12 builds.
    - The operator's reasoning: it applies mainly to basic relays, though
      heavy premium use could trigger it too.
    - Users who want no record at all can self-host on a free cloud VM.
      That needs an account, which is why no-account managed access is a
      feature, not a privacy gap.
  - **Draft for rule 11's amendment** (for the operator to word; not ADR
    text): "A block on a purchased BASIC or paid mesh is also recorded at
    entitlementd as a flag on the purchase's binding: no reason, no
    evidence, and the same expiry as the relay entry. While it stands,
    entitlementd mints no voucher for any root bound to that purchase."

- **Three kinds of move:**
  1. **The stable identity survives.** The binding keys on the mesh's
     STABLE root identity (the trust anchor its certs chain to), never an
     operational signer below it. So a `future/0035`-style rotation of the
     operational signer under a recovery root needs NO rebind. The rule is
     stated now, so the binding stays compatible with 0035. Today the
     phone's root key is both the anchor and the signer.
  2. **Signed succession** (`future/0063`-style: the old root, or a grant it
     signed in advance, vouches for the successor). Continuity is proven,
     so the rebind is immediate and uncounted, with no cooldown. A block on
     the transaction carries over.
  3. **Restore only** (a dead root and an ADR 0014 re-pair; today's only
     path; `future/0173`). Apple's restore of the same original transaction
     id, plus the new root's proof. It is COUNTED, with a cooldown (N28,
     about 30 days: a hypothesis) and a lifetime cap (N29). A block stays
     on the transaction. Support-assisted recovery is the exception path.
- **Bookkeeping belongs to the purchase.** "Uncounted" means no increment,
  not a reset: stable-identity rotation and signed succession preserve both
  the restore count and the last restore's date. The subscription store's
  per-period reset (`store.rs:655`) is not the lifetime rule for this plan.
  A succession must prove continuity from the currently bound identity;
  the new root's own signature alone cannot turn a restore into succession.
  Every move atomically preserves the block flag and its original expiry,
  even when the succession proof is signed after the block. A refund stops
  eligibility without erasing a block that has not expired.

  T8.12's acceptance matrix covers those three moves while blocked, a
  restore followed by succession then another restore (the first restore
  still counts and its cooldown still applies), and a refunded transaction
  replayed at a new root. Restoring or reactivating the SAME original
  transaction keeps its bookkeeping. A genuinely NEW purchased transaction
  is the already-stated economic escape (paying again), not a rebind.
  Family Sharing stays off; the store checks above must confirm that it
  cannot supply additional usable purchase identities for this product.
- **The sandbox exception (stage 2b, only if T8.12 is ruled in).**
  *(2026-12-27: stage 2b is replaced, so this exception is looked at again when
  T8.12 is planned. Q-a's ruling stands: beta purchases end at release. If
  T8.12 is built after the first public release, neither this exception nor its
  release acceptance applies. ADR 0028 decision 21.)* One per-plan policy at
  entitlementd's bind and mint doors:
  - sandbox rows redeem for the BASIC plan only;
  - they only ever mint BASIC vouchers;
  - the exact signed product and environment are stored with the purchase
    and preserved across every rebind; a caller cannot change either by
    choosing a route, a tier or a new root;
  - the exception switches off at a server-enforced beta cutoff, fixed
    before the first sandbox BASIC mint and no later than release (Q-a).
    Without an explicit future cutoff the exception is off. Each sandbox
    BASIC voucher's expiry is clamped to that cutoff; every later fetch
    re-checks it, including for rows created before a deployment change.

  The first-bind door currently enforces deployment environment equality
  (`subscribe.rs:355`, `appstore/mod.rs:89`'s `AppStorePolicy::admits`), so
  changing redemption alone cannot admit a new sandbox BASIC purchase on a
  production service. T8.12 applies the same narrow plan/environment policy
  there, retaining the signed-transaction, root-proof and first-bind
  liveness checks, with the rail client using the verified environment.
  PREMIUM keeps its existing environment guard at BOTH doors. Unknown
  products/environments and local Xcode receipts gain no exception.

  **Release acceptance:** with the same database and both tiers present,
  test immediately before, at and after the cutoff; replay and rebind a
  sandbox purchase after a restart; assert no sandbox BASIC mint at/after
  cutoff and no sandbox-derived PREMIUM mint under production policy.
  Assert every previously issued sandbox BASIC voucher is expired by the
  cutoff. Release waits for that cutoff and the existing expiry sweep; an
  earlier release must first stop sandbox minting and wait out the vouchers
  already issued. A client release flag alone cannot end server eligibility.

  The product/environment and cutoff tests are T8.12 acceptance gates, not
  authorization to build that tentative milestone.
- If ruled in, the one-time purchase, with its binding rule, is built
  before the public beta opens, as its own milestone (T8.12) with its own
  Warrant. *(2026-12-27: no longer tied to the public beta. It is built when
  the operator decides to offer it; ADR 0028 decision 21.)*

**The other release options** (the operator leans to A):
- **B. Keep invite codes into the release.** Pros: no purchase, and no
  platform marks. Cons: the bound is the issue rate, and the codes are a
  growth bottleneck.
- **C. Device ID** (decision 10; `future/0190` §4). The operator leans AWAY
  from it. It is the recorded fallback: new platform marks, the
  timing-join residual, and no Android Root app yet.
- **D. No gate.** Sybil is bounded only per box (abuse catalog entry 1).

**Self-hosting is a first-class path.** Privacy-maximal users run their own
relay (for example on a free cloud instance). The docs present BYO relay as
a first-class path, so a purchase is never the price of privacy (T8.9). The
public aggregate dashboards (§Observability) add transparency.

**The evidence the ruling gets (T8.10, counts only):**
- registrations (the aggregate counter) and blocks over the test period;
- the box-level trigger signals (§The abuse catalog), with any crossing;
- each box's byte totals against its budget;
- rate-limit hits (`bytes_rx_ratelimited_total`, `conns_rx_ratelimited_total`);
- "box full" refusals;
- the number of blocks and their durations; no per-block description
  (rule 11: a block records nothing outside its entry).

None of it is per mesh. If D1 builds the per-mesh counters, they inform
the operator's blocks on the box; they never enter an evidence record. A
stage-3 gate's build is a successor PRD (or a new section) with its own
Warrant.

### D4. Paid budgets and caps (Q2)

Read as per box. Does a per-root connection cap apply on paid boxes too?
**Ruled 2026-10-15:** wait for T8.2's measurement. Until then, paid boxes
are unchanged.

**Ruled again 2026-12-25 (rr-operator-2834):** a cap may come before that
measurement, set well above real use. Built as fixed ceilings for one mesh
on a hosted relay: 512 connections, and 8 for one machine. A budget in
bytes still waits for T8.2.

### D5. The numbers (Q4)

Each number in §Numbers is either ruled, derived from a named measurement,
or a hypothesis the operator confirms. None is guessed into code.

### D6. Free-mesh coordination (Q11)

Does embedded (ADR 0020) or peer coordination work for a typical phone +
laptop free mesh? M1 runs the desk check, which needs no code, so a "no"
returns before B3–B6 build anything. B7 confirms it with a rig run.

### D7. The root-signed revocation note (item c; ruled before T8.4)

**What is being decided.** Whether free relays learn which endpoints a mesh
has removed, from a note the mesh root signs, so that a removed device
loses free-relay access when the seats deliver the note, not at its cert's
`not_after` (operator ruling, 2026-10-15, to design it as an item).

**The shape (a hypothesis).**
- When the phone removes a device, the ceremony also signs a note: the
  root, and the removed device's endpoint id (or cert serial), each with
  the revoked cert's `not_after`.
- Current seats deliver the note to the free relays they use.
- The relay verifies the root signature, then holds the entries in RAM
  until each revoked cert's `not_after`.
- At connect it refuses a listed endpoint (after the proof, like the
  deny-list), and rule 2a's sweep disconnects a live one. This reuses the
  deny-list machinery.

**What it closes.** What same-root forwarding (D1) leaves open:
- pushes to the former seats;
- traffic with other old-cert devices of the same root (when they too are
  listed);
- spend of the mesh's free allowance;
- liveness probes through the relay.

It does not replace D1: an endpoint of another mesh is never on this
mesh's note. The two are complements.

**What it costs.**
- A bounded, RAM-only, per-root list of endpoint ids, which the relay
  already sees at connect (N21: the per-root entry bound).
- One more seat-delivered input: a route on the free box, rate-limited,
  verified before anything is held. Replays are ordered by a monotonic
  counter in the note.
- Latency: the note reaches a relay only when a seat that holds it comes
  online. A relay restart loses the list until the seats re-deliver it.
- It is a new signed artifact (a domain label, golden vectors, FFI-only
  assembly), and a new disclosure line: the relay learns that a mesh
  removed a device, and when.

**Where it travels.** A3's root-signed proof list (Root's NETWORK egress:
challenge-responses to a server nonce) does not carry it. The note is a
ceremony artifact. It leaves the phone as a file, as certs and snapshots
do, and seats carry it onward. Root's two-origin egress bound is unchanged.
The ceremony's approval surface already shows the removal (the
membership diff). The note must be assembled from that same diff, so a
compromised composer can't list a device the approver didn't remove.

**Open ruling: the tension with decision 12.** Decision 12 rules free
boxes stateless: nothing held per mesh beyond a live connection. A held
per-root list, even RAM-only, bounded and expiring, departs from that. The
operator settles it when this item is reviewed. This PRD doesn't
pre-decide it.

**Where it would land.** If ruled in before B3, the note's format rides
T8.4, Root's emission rides B8, the seat's delivery rides B7, and the
relay's list rides B5/B6. If it is ruled in later, it gets its own milestone
after T8.7.

**Complements, not alternatives.**
- **A shorter cert lifetime.** Decision 20 already lets the phone choose
  one (T8.3).
- **A relay-side lower ceiling** (cf. `future/0190` finding #19's 31-day
  idea). It contradicts decision 20 ("free relays enforce the same
  ceiling"), so it needs an ADR 0028 change in the operator's words. With
  the default 90-day lifetime, it would refuse every default mesh, so it
  pairs only with a shorter default. Its number is N22.
- **OPEN QUESTION (unmeasured):** can a seat refuse a known-revoked
  endpoint before the iroh handshake completes, so that pushes to former
  seats cost less? Nothing is measured yet.

### D8. The member-cert ceiling's form (RULED 2026-10-15: option A; S ruled 2026-10-18)

Root mints every member cert with `not_before = 0`
(`ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift:472`; R4 keeps it),
and the cert carries no signing time. Before #653, decision 20's "validity
window" and rule 2's "at most 90 days after signing" could not be checked
from the cert. Those lines now state a remaining-life check. A window check
would refuse every live cert (a window of decades): a silent git outage
under enforcement `on`.

- **Option A — a remaining-life bound (recommended).** `verify_cert`
  refuses `not_after > now + N1 + S`, with S a clock-skew allowance (N23).
  - At a successful check, expiry is at most N1 + S ahead of THAT
    verifier's clock. This is not a deadline measured from removal: the
    cert has no signing time, and the free relay knows no removal time.
  - Without S, a seat whose clock runs behind the phone's refuses a fresh
    90-day cert, because the default lifetime equals the ceiling.
- **Option B — Root stamps `not_before` = signing time,** and the window is
  checked. It would implement the former window wording, but every live
  cert must be re-minted before any seat runs the check: a ceremony
  ordering constraint on the fleet.

**Ruled 2026-10-15:** option A. The operator approved the remaining-life
wording for decision 20 and rule 2 before #653 merged.

**S ruled 2026-10-18 (N23): S = 86,400 s (1 day).** The basis, paraphrased:
- The fleet's clocks agree within ±5 s in steady state (measured
  2026-10-18).
- One measured first-boot event ran 7 hours behind: a fresh Windows
  install, before it had a network.
- Cited mechanisms that cause larger offsets: RTCs kept in local time (up
  to 12 hours off), Windows' 15-hour cap on a time correction, boards with
  no RTC, and paused VMs.
- Cost: S is about 1.1% of N1, added to D8's residual.

With the ruling, a seat behind by more than S refuses a fresh cert with a
typed refusal that names its clock (D-b). The seat re-verifies the same
installed bytes once the clock would admit the cert, so it heals when its
clock corrects (D-c). The status-read figure (D-d) and the Linux unit's
time-sync ordering (D-e) are owed:
`owed/release-readiness/t8/01` and `owed/release-readiness/t8/02`.

**Qualification approved 2026-10-15:** option A stays; a bound measured
from removal additionally depends on every retained cert having been
minted with a conforming lifetime, a stated bound on clock differences,
and the expiry sweep/disconnect delay (N11). The ceiling alone cannot
establish those assumptions. For example, an already-signed cert expiring
180 days after removal first passes this check about 90 days later; a
removed device can wait and reconnect with it while the root remains
registered. With expiry `R + N1 + 2S`, a verifier whose clock is `R + S`
accepts at removal time R, and an accurate relay accepts from `R + S`
onward: access can outlast `R + N1 + S`. The normal 30/90-day fleet fixtures
do not cover either case. This is a residual of the remaining-life form,
not a proposal to change option A or decide D7.

The operator's corresponding normative wording remains pending: ADR 0028
decision 12 and rules 2/12, and ADR 0012's removed-device paragraph still
say "at most 90 days". T8.9 must reconcile those disclosures before a free
box serves. This PRD does not silently amend them.

## The cost bound

The rate (N2) is set between two bounds (operator ruling, 2026-10-15):
- **the floor:** T8.2's measured peaks for ssh interactive, signing and
  inference token streams, which the rate must carry;
- **the ceiling:** the operator's egress budget, at their figure of about
  $1 per TB of egress (N19). A per-mesh share (N24) gives a steady-connection
  planning ceiling, `N2_max = N24 ÷ (N4 × the month)`. That division does
  not account for new-connection credit; it cannot reserve N24 for a mesh
  under arbitrary reconnect churn.

**The lowest N2 is 125 kB/s (operator ruling, 2026-12-27,
rr-operator-3058).** The table's 50 kB/s row is out. While a device sends
bulk through a capped relay, ssh to or from it waits in the same queue
(`owed/release-readiness/t13/20`): up to 9.9 s at 125 kB/s and 46 s at
50 kB/s, measured on a loopback rig with iroh 1.2.0. A higher rate shortens
the wait and does not end it, so the limit is documented instead, in the
words of `future/0190` §10 ("Speed"). D3's "usable at low latency for
inference, ssh and signing" holds while the device sends no bulk. The final
N2 and N3 still come from T8.2, whose readings may raise the 125 kB/s.

**Steady-connection estimate per mesh.** A relay forwards only what a
sender pushed, and every sender's connection has a `client_rx` bucket
(H7). For a fixed set of at most N4 connections over T seconds, relayed
bytes are bounded by `N2 × N4 × T` plus initial burst credit and limiter
read overshoot. The base term over a 30-day month (2,592,000 s), before
that credit and protocol/transport overhead:

| `client_rx` (N2) | per-root cap (N4) | steady rate | base TB / month | at ~$1/TB |
|---|---|---|---|---|
| 50 kB/s (0.4 Mbit/s), ruled out 2026-12-27 | 4 | 200 kB/s | 0.52 | ~$0.52 |
| 125 kB/s (1 Mbit/s) | 4 | 500 kB/s | 1.30 | ~$1.30 |
| 125 kB/s (1 Mbit/s) | 8 | 1 MB/s | 2.59 | ~$2.59 |
| 500 kB/s (4 Mbit/s) | 8 | 4 MB/s | 10.37 | ~$10.37 |

**Qualification approved 2026-10-15:** each new connection starts with a
full bucket (iroh-relay 1.2.0 `server/streams.rs:413-431,486-496`), and a
read returns its bytes before the limiter waits (`:603-616`). A root can
send a burst, disconnect, wait for `on_disconnect`, and reconnect without
exceeding N4. The cumulative credit therefore grows with connections
admitted during the interval, not just concurrent connections. The IP
meter does not establish a per-root arrival bound across multiple IPs.
The chosen controls and N25 thresholds stay; no retained per-root bucket
or new arrival limit is added here. T8.2 and T8.7 measure this residual,
including burst credit and read overshoot, before the estimate informs
the lifetime purchase or the release ruling.

Every row is a hypothesis (H9) until T8.2 measures the floor and churn,
and the operator confirms N2 and N4. For scale, a paid mesh pays $9.99 a
year, about $0.83 a month. Holding every connection flat out for a month
already reaches the base estimate; churn can exceed it, and the deny-list
is reactive.

**The per-box total is OS shaping.** `client_rx` is per connection, so it
can't bound a box. A provider's bandwidth plan bills overage rather than
stopping traffic, so it sets the budget, not a cap. The cap is `tc` egress
shaping on the box's interface, at N20 = the monthly budget (N7) divided by
the month. That bounds a box's monthly egress by construction; "box full"
(N6) bounds its connections. The provider's DDoS protection and the
nftables meter sit in front of both.

## The abuse catalog

Operator ruling, 2026-10-15: each entry carries its bound, its mitigation
and its trigger. In the test period there is no gate (decision 17), so a
root is just a keypair, and anyone can make as many as they like.

**1. Sybil: unlimited free roots.**
- *What it is.* Every per-root control can be evaded by rotating roots:
  the per-root cap (N4), the rate (N2 per connection, so per root only
  through N4), the counters (D1) and the deny-list. A client that isn't
  Proxenos can register a root, sign DeviceCerts for its own endpoints, and
  use a free box as a generic low-bandwidth iroh relay.
- *Bound.* Only the per-box budgets bind it: the `tc` egress rate (N20) and
  the per-box connection cap (N6).
- *Who it hurts first.* Honest users' availability ("box full", a shared
  egress rate), before it hurts the operator's costs (the egress is capped).
- *Mitigation.* None per root. The fix is a gate: decision 17's release
  ruling, or an earlier gate on the trigger below. *(2026-12-27: that ruling
  was no gate; a gate comes only on the trigger. ADR 0028 decision 21.)*

**2. Connection and handshake floods.**
- *What it is.* Each connect costs two signature verifications, and
  iroh-relay 1.2.0 doesn't implement `accept_conn_limit`.
- *Bound.* The nftables per-IP rate meter (timeout, no `log`; N13b) and the
  provider's DDoS protection (`future/0190` §12 residual b). Both are in
  T8.7's box contract.
- *Mitigation.* The length cap (N8) and the prefix-free refusal run before
  any signature check (rule 2, rule 3).

**3. Registration and voucher-route spam.**
- *Registration* (root proof only, rule 4). The nonce and a RAM-only
  per-source rate limit (N13) run before the signature check, and the free
  routes are rate-limited apart from paid refresh (rule 4; T8.5).
  - Free rows expire unless renewed: the expiry is rounded up (N10), and
    renewal only extends a live row (rule 6).
  - Spam therefore grows the table only for one rounding period.
- *The paid `/v1/voucher` route* is unauthenticated by design. It is
  rate-limited per client IP today (`routes.rs:427`), and it answers a
  FREE-only root as unknown (rule 1).
- *Bound.* The per-source rates times the rounding period.

**4. Idle connection hoarding (slots, descriptors).**
- *Bound.* The per-box connection cap (N6), with "box full" after the proof.
  The per-endpoint cap (N5) stops one endpoint from holding many.
- *Weakness.* Under Sybil, many roots fill N6 with idle connections. That
  is the same availability failure as entry 1, with the same fix.

**5. Covered elsewhere.**
- Cross-mesh pushes and probes: D1 (tenant tags).
- Removed devices: D7 (the revocation note), plus the approved residual.
- Per-mesh bulk: G2 (§The cost bound).
- The tier oracle on the FREE route: disclosed (rule 12).

**The trigger for an earlier gate** (operator ruling, 2026-10-15): BOX-LEVEL
signals only, never per mesh.
- Total egress near the box's budget (the `tc` counters, the provider's
  graph).
- Live connections near N6, and "box full" refusals.
- The rate of new free-root registrations, as an aggregate count with no
  roots. The row has no `created_at` (rule 6) and the free routes keep no
  log (rule 10), so it comes from a RAM-only aggregate counter in
  entitlementd (T8.5), read on-box. It holds one number per period, with
  no roots and no IPs, and resets on restart. The operator ruled on
  2026-10-15 that it is consistent with rule 10: an aggregate, not a log.

These are aggregates, so they are ZDR-clean. One heavy root is a deny-list
case, not a gate trigger: under Sybil, abuse looks like many small roots.

**The thresholds (N25; operator ruling, 2026-10-15; hypotheses until
measured).** The three signals are measured as follows:
- *bandwidth:* projected monthly egress against the box's egress budget,
  from a trailing 7 days;
- *connections:* live connections against the per-box cap (N6), sustained
  for 24 h;
- *new roots:* registrations per day against a baseline.

Three tiers:
- **Early warning:** bandwidth > 50%, connections > 50%, new roots > 2× the
  baseline, or > 10 a day while invite-only. It means LOOK and evaluate:
  the operator may take no action if it matches expectations.
- **Balanced:** bandwidth > 70%, connections > 70%, new roots > 3× the
  trailing-14-day median, or > 25 a day while invite-only. It puts the gate
  question to the operator.
- **Permissive:** bandwidth > 90%, connections > 85%, new roots > 5× the
  median. It puts the gate question to the operator.

Nothing gates automatically. The thresholds are re-baselined from measured
data after the first weeks of T8.10. Decision 17's release ruling is not
pre-decided here. *(Settled 2026-12-27: no gate, ADR 0028 decision 21.)*

## Observability

Operator ruling, 2026-10-15: aggregate metrics in Prometheus, for Grafana.

**What exists.** iroh-relay 1.2.0 serves Prometheus when `metrics_addr` is
set (`server.rs:118`, the `iroh_metrics` server at `:700`). Its counters
are process-wide: bytes sent and received, `send_packets_*`, accepts,
disconnects, `unique_client_keys`, `bytes_rx_ratelimited_total` and
`conns_rx_ratelimited_total` (which show `client_rx` biting), and the HTTP
and QAD connection counts. agora sets no `metrics_addr` today.

**What we add** (aggregates only):
- the registration-rate counter (entitlementd, T8.5);
- the live free-root count (a number, not a set);
- the deny-list size;
- sweep disconnects;
- connections and bytes by tier (free or paid);
- per-box budget utilization;
- the three threshold states (§The abuse catalog).

**The hard rule.** No metric label carries a root, an endpoint, a device,
an IP or anything else per mesh. Labels name the box and the tier only.
- A per-root label would make a durable per-mesh usage record in the
  operator's time-series store. That is ADR 0028 decision 7's reopening
  event for ADRs 0012 and 0020.
- D1's rolling per-mesh counters are therefore never exported. They stay
  on the box's own read surface.
- A test enumerates every exported metric's label set and refuses any label
  outside {box, tier}. Each milestone that adds a metric extends it.

**Exposure.** The metrics endpoint binds a private interface only, never a
public one. The operator's Prometheus scrapes it. Retention is the
operator's Prometheus setting (N26).

**Public dashboards** (the operator is considering them, for transparency).
Before any panel is published:
- a ZDR pass covers the published panels;
- they show coarse data only: daily totals, rounded, and delayed (N27).

There are two reasons. With only a few testers on a box, small numbers
expose individuals. And a live headroom graph tells an attacker when a box
is saturated.

## Numbers

| # | Number | Source |
|---|---|---|
| N1 | member-cert ceiling: 90 days of remaining life | ruled (decision 20, as reworded 2026-10-15) |
| N2 | `client_rx` bytes/s per connection | derived from T8.2 (ssh interactive, signing, inference token streams); at least 125 kB/s (ruled 2026-12-27, §The cost bound) |
| N3 | `client_rx` burst | derived from T8.2 |
| N4 | per-root live-connection cap | the operator's (devices per free mesh is a product number) × rule 7's one active + one inactive; QUESTION FOR OPERATOR |
| N5 | per-endpoint cap: 1 active + 1 inactive | ruled (rule 7) |
| N6 | per-box live-connection cap | derived from T8.2's RAM per connection |
| N7 | per-box byte budget | derived from fsn1's real monthly egress (T8.2) and the operator's spend |
| N8 | connect-token length cap | ruled 2026-10-30: 4096 base64url characters (`CONNECT_TOKEN_MAX_LEN`), computed in T8.4 from the encoding's maximum sizes (fixed part 623 characters; the cert's three free-length fields share 2605 encoded bytes, each non-empty field and each route entry spending its own tag and length bytes, so `user_id` alone gets 2602; S2 suggested 2–4 KiB: hypothesis H1) |
| N9 | FREE voucher validity | ruled 2026-12-27 (rr-operator-3074): 7 days |
| N10 | row expiry rounding | ruled 2026-12-27 (rr-operator-3074): a 30-day grid, rounded up; a registration lasts 90 to 120 days |
| N11 | sweep tick | hypothesis H3; bounded by how late an expiry may be enforced |
| N12 | registration nonce TTL | ruled 2026-12-27 (rr-operator-3074): 120 seconds |
| N13 | per-source rate limits on the free routes; N13b nftables meter rate and timeout | routes ruled 2026-12-27 (rr-operator-3074, rr-operator-3083), an hour: 10 registrations, renewals and deletes together and 60 voucher fetches from one IPv4 address or IPv6 /64, 30 and 300 from one IPv6 /48; N13b: hypothesis H6, the operator confirms at T8.7 |
| N14 | deny-list entry expiry | the operator's |
| N14b | the deny-list CLI's prune timer (box contract) | hypothesis; the operator confirms at T8.7 |
| N15 | RT2-03 clamp grace | the operator's (§Calls 2) |
| N16 | journal `MaxRetentionSec` (if not volatile) | the operator's |
| N17 | entitlementd log retention in days | the operator's |
| N18 | the per-mesh counters' rolling window (if D1 builds them) | hypothesis H8b; the operator confirms |
| N19 | egress price: about $1/TB | the operator's figure (2026-10-15); confirm against the provider's price at T8.7 |
| N20 | per-box `tc` egress rate | derived: N7 ÷ the month |
| N21 | revocation entries held per root (if D7) | hypothesis H11; the operator confirms |
| N22 | a free-relay cert ceiling below 90 days (D7's complement) | the operator's, only with an ADR change and a shorter default |
| N23 | the ceiling's clock-skew allowance S (D8 option A): 86,400 s (1 day) | ruled 2026-10-18 (D8) |
| N24 | the per-mesh share used to plan N2 for steady connections; not a guaranteed share under churn | QUESTION FOR OPERATOR |
| N25 | the gate-trigger thresholds, three tiers (§The abuse catalog) | ruled 2026-10-15 as hypotheses; re-baselined after the first weeks of T8.10 |
| N26 | Prometheus retention for the free boxes' metrics | the operator's |
| N27 | public dashboards' rounding and delay | the operator's, with the ZDR pass |
| N28 | the restore-only rebind cooldown (D3) | hypothesis: about 30 days; the operator confirms |
| N29 | the lifetime cap on restore-only rebinds (D3) | the operator's |

## Milestones

Track milestones are `T8.N` here and `release-readiness/T8.N` outside this
file. B-numbers are build sessions (§Session plan).

### T8.1 — preconditions and RT2-03 (B1)

- **`future/0188`:** agora's subscriber prints no span fields;
  `iroh_relay` filtered to `error`; slot-less access lines at `debug`. On
  every agora box, fsn1 included.
- **Rule 1's paid-box change:** a tier mismatch refuses with the one
  generic invalid-voucher string, never logged with the tier.
- **`future/0189`:** no per-root identifier at info or above on any
  entitlementd route; retention configured in `compose.yaml` (N17).
- **RT2-03:** redemption becomes a pure `(rail, plan) → (tier, signer)`
  table; a row whose pair isn't in it mints nothing. Apply that mapping,
  the route's requested tier, the row's activity and its environment
  policy BEFORE selecting a row. `root_status` currently takes the first
  redeemable row in id order (`store.rs:446-453,919-924`); mapping only that
  returned row would let an older non-relay row hide a valid PREMIUM row.
  The tier, signer, environment and expiry clamp all come from the SAME
  qualifying row, never from separate root-level existence checks.
  `/v1/voucher` selects PREMIUM only and still answers a BASIC-only root
  as unknown, including when BASIC purchase rows later share the store.
  Tests: a non-relay plan mints nothing; a `comp` row still mints PAID;
  mixed non-relay/BASIC/PREMIUM rows in both insertion orders select only
  the requested tier; a sandbox BASIC row cannot supply eligibility to an
  inactive or environment-refused PREMIUM row; plus the clamp (§Calls 2)
  if kept. BASIC cases join when that plan is added; the non-relay and
  PREMIUM cases land in T8.1.
- **The owed sweep:** the eight-term classified sweep (§Calls 3), every hit
  classified.
- **T8-1** Accept: 0188 and 0189 Resolved with close lines; the RT2-03
  tests proved to discriminate (a splice that maps a non-relay plan to
  PREMIUM fails them), with the splice head pinned in the record
  `T8.1.jsonl` (clause 3); the sweep table in the PR body.

### T8.2 — the measurement (M1, attended, any time after T8.1 starts)

- On the operator's own seats over a relay path (fsn1, or a rig box running
  paid-mode agora; free mode doesn't exist before B5), record
  PER-ENDPOINT AGGREGATE send rates at the layer `client_rx` counts (relay
  frames, including the 32-byte destination id per datagram frame).
  `client_rx` limits one relay connection, and an endpoint's one home-relay
  connection carries all its streams to all peers, so the floor is a
  per-endpoint total. Cases: a serving seat streaming tokens to two peers
  while an ssh session runs; a large-prompt inference upload; signing
  (agent-forward bursts); mesh control traffic (keepalives, the embedded
  coordinator's exchange). Peak and sustained, per direction.
- Added 2026-12-27 (operator ruling, rr-operator-3058): two more cases, an
  ssh session through a rate-limited relay while one bulk transfer runs, and
  while three run at once, on the iroh version we ship. Each case runs with
  the bulk on a connection other than the ssh one, once in each direction,
  and has an open session and a new ssh dial while the bulk runs: it is a new
  dial that closes a silent cached connection, with the sessions on it. If
  125 kB/s cuts running sessions there, the lowest N2 goes up. A new dial
  that only fails is what the approved words already say; it is recorded and
  brought to the operator with N2.
- D6's desk check (no code): can a phone + laptop free mesh coordinate?
- fsn1's real monthly egress (the provider graph).
- A rig box's RAM per connection and its throughput (the byzantion H3c
  method).
- On that rig, measure a fixed set of rate-limited connections and rapid
  reconnects at the same concurrent count. Record the configured N2/N3,
  measurement interval, admission count, relayed payload and total egress;
  account for fresh burst credit, read overshoot and protocol/transport
  overhead. This measures the limiter before free mode exists; T8.7
  repeats the churn cases with actual per-root admission enabled.
- **Derive** N2, N3, N6 and N7 with the arithmetic shown (N4 and N24 are
  the operator's); set N3 explicitly (unset, iroh-relay bursts at rate ÷
  10); distinguish steady-connection estimates from observed churn cost;
  flag any stated fact the readings correct (and sweep it).
- **T8-2** Accept: the record `T8.2.jsonl` committed on a CI-green head
  (clauses 1 and 2); the derivations in the PR body; the operator confirms
  the numbers.

### T8.3 — the member-cert ceiling (B2)

- The ceiling as ruled (D8, option A): `verify_cert` refuses
  `not_after > now + N1 + S`, on seats and (later) free relays alike.
  Strictness-only. S = 1 day (N23, ruled 2026-10-18).
- Root: an optional SHORTER lifetime chosen at the ceremony (90 the
  default and the maximum), with the cost copy.
- Sequencing: Root's `CeremonyEngine` change follows R4 (`55c113b2`, the
  90-day default on `release-readiness/beta`) into `main`, or rebases on it.
- **T8-3** Accept: table and proptest twins for the boundary (`now + N1 +
  S` passes and one second more refuses), proved to discriminate, with the
  splice head pinned in the record `T8.3.jsonl` (clause 3); every live
  fleet cert (`not_before = 0`, 30-day and R4's 90-day lifetimes) passes;
  `future/0130` Resolved for its release half.
  Include both clock-skew directions, a fresh 90-day cert at the permitted
  skew boundary, expiry itself, overflow-safe ceiling arithmetic, and an
  overlong signed cert that is refused now but accepted when time advances
  into its final N1 + S. Those tests pin D8's actual remaining-life
  guarantee and its residual, not an unprovable deadline from removal.

### T8.4 — the wire formats (B3; after step 0's naming)

- Step 0: the BASIC and PREMIUM renames, worded in the ADR by the operator
  first (D2's names).
- The BASIC tier value (2) and its vectors, existing (PREMIUM = 1) vectors
  byte-identical; `verify_basic_voucher` → `VerifiedBasicVoucher`;
  `verify_voucher` unchanged and PREMIUM-only (rule 13).
- The root-proof domain label, with the action bound in the signed bytes
  (§Approval surface), and golden vectors for each action.
- The connect token: encoding, its length cap N8 computed, composite
  vectors.
- A new `proxenos-mesh-cert/fuzz` crate: decode and both verify functions.
  Cross-tier proptests: BASIC never passes `verify_voucher`, PREMIUM never
  passes `verify_basic_voucher`, under any key pairing.
- **T8-4** Accept: gate green; the fuzz targets run for a stated time with
  no finding, and that time plus the splice head are pinned in the record
  `T8.4.jsonl` (clause 3); one cross-model (Codex) round on the format
  before merge.

### T8.5 — entitlementd's free routes (B4)

- Registration, renewal and delete, each with the root proof (rules 4 and
  6; decisions 14 and 18): nonce and per-source limit before the signature
  check, single-flight, renewal only extends, a paid root's registration is
  a no-op.
- The `WITHOUT ROWID` row with finding #8's hygiene.
- The FREE mint on its own route, under the FREE key, plural pinned set
  (finding #17); `/v1/voucher` answers a FREE-only root as `404
  unknown_root`.
- No logs on the free routes, nor at their proxy (rule 10).
- The aggregate registration-rate counter (§The abuse catalog; ruled
  2026-10-15), exported to Prometheus on a private interface
  (§Observability), with the label-set test.
- **T8-5** Accept: the §11 gate tests for these routes, each proved to
  discriminate, with the splice head pinned in the record `T8.5.jsonl`
  (clause 3).

### T8.6 — stateless free-box admission (B5)

- Free mode in `proxenos-agora`: relay-only (no coordinator, slots or
  warming); the four checks with `verify_cert` as one call; the length cap
  before decode; the one prefix-free refusal before the proof; the
  deny-list read after it; the sweep (rule 2a); the per-root and
  per-endpoint caps (N4, N5).
- **Metrics** (§Observability): agora sets `metrics_addr` on a private
  interface, and adds the live free-root count, the deny-list size, sweep
  disconnects, and connections and bytes by tier. The label-set test
  refuses any label outside {box, tier}.
- Rule 9's logging: the INFO ceiling in code, `iroh_relay` at `error`, no
  span fields, `events_jsonl` unset. The rig lift is key-coupled through
  the two exclusive artifact kinds (§Calls 5). The rig's compiled test-key
  allow-list constrains its config; an empty production set alone never
  authorizes a configured key or enables identifying lines.
- **D1 (ruled option 2):** vendor iroh-relay under `third_party/iroh-relay`
  with the patch (tenant tags and live byte counters) kept as a `.patch`
  beside it, under a security review. Wire the tag, and wire the rolling
  per-mesh counters (N18) with their on-box read. Before the counters
  merge: the operator words rule 8, the counters-vs-decision-12 ruling is
  taken (with D7), and a ZDR pass runs on the read surface. Draft the
  upstream offer for the operator to send.
- **T8-6** Accept: each check refuses alone (table + splices); the sweep
  against a fake clock including re-target until `on_disconnect`; the
  vendored patch's proofs (a tag-compare splice and a counter splice each
  go RED; a cross-root forward dropped on the rig; the Fable security
  review; the ZDR pass); all in the record `T8.6.jsonl`, collected from a
  rig box (the expiry sweep, caps, journal by fixture values, metrics
  export) on a CI-green head. The deny-list arm moves to `T8.7.jsonl` (it
  needs B6's reload).
  The forwarding/counter table includes two connections with one endpoint
  id but different roots, sends from the inactive connection, destination
  replacement between policy evaluation and enqueue, and a `PeerGone`
  after a destination changes roots. Same-root traffic still passes;
  cross-root traffic/notifications drop and cannot charge the other root.
  Each guard has a discriminating splice recorded with the patch's proofs.
  Build/startup tests cover both artifacts: a release refuses every
  configured issuer and cannot lift logging; a rig refuses production
  public keys (including a rotated overlap set) and any unlisted test key;
  mixed features and release packaging of a rig fail. Splicing out the
  rig-key comparison must turn its production-key fixture RED. Rotation
  exercises old-only, old + new, and new-only release artifacts.

### T8.7 — the budgets and the deny-list (B6; after T8.2)

- **The bulk guard:** `client_rx` (N2, N3) on free boxes and the per-root
  cap (N4), set between T8.2's floor and the egress budget (§The cost
  bound); the per-box connection cap (N6); the per-box `tc` egress rate
  (N20).
- **Budget metrics:** per-box budget utilization and the three threshold
  states (N25), with the label-set test extended.
- **The deny-list:** the read-only reload with in-RAM expiry; the on-box
  authoring CLI that alone rewrites and prunes the file; the read surface
  per finding #10 (terminal only, per-fingerprint or top-N, no export).
- **The box contract** and its in-repo assertion: nftables per-IP meter
  (timeout, no `log`), provider DDoS protection, the `tc` cap as ONE
  aggregate class (per-IP classes or filters would be per-IP accounting),
  no conntrack accounting, no flow export, no packet capture, a metrics
  listener bound to a private interface only (§Observability), a volatile
  journal or `MaxRetentionSec`, snapshot exclusion, and the deny-list
  prune timer (N14b). The contract states what a box must hold;
  provisioning stays outside the repo.
- **T8-7** Accept: the record `T8.7.jsonl` (clauses 1, 2 and 4): a rebuilt
  client sends flat out on a stable connection, with rate, burst credit and
  read overshoot accounted for over a stated interval; a synthetic mesh
  never exceeds N4 live connections. Repeat with same-endpoint reconnects,
  changing endpoints under one root, and active/inactive overlap, waiting
  for `on_disconnect` before reusing a slot. Measure the resulting egress
  against the steady estimate and the box cap; retain aggregate counts
  only, without root or endpoint identifiers. Use rig-client measurements
  and box totals, never an export of D1's per-mesh counters. The deny-list
  reload disconnects a listed root; the byte cap record pins N20's
  enforcement.

### T8.8 — the seat, the app and Root (B7 seat + app, B8 Root)

- **Seat:** per-tier tokens on disjoint suffixes; nested suffixes refused
  in config (finding #12); the FREE token in its own cache file, never
  `voucher.b64`; the free connect token; local expiry diagnosis, no forced
  refresh, daily fetches; the free refusals classified. D6's rig run
  first (M1 did the desk check).
- **App:** `FleetPane.svelte` and `fleet.rs` `classify_gate` learn the free
  tier.
- **Root:** registration, renewal and delete with the root proof; free
  relays enter the relay list only through a ceremony that shows §10's copy
  (finding #14); `assert-bounded-egress.sh` covers the new root-signed
  proofs; the decision 20 lifetime copy if T8.3 didn't land it.
- **T8-8a** Accept (B7, seat + app): gate green; D6's live coordination
  check on a rig passes, recorded in `T8.8a.jsonl` (clause 1) on B7's
  CI-accepted head, with counts-only results.
- **T8-8b** Accept (B8, Root): iOS CI green; the local egress assertion is
  proved to fail on an unlisted proof. Its run and discriminating splice
  are pinned in `T8.8b.jsonl` (clause 3) on B8's CI-accepted head, and the
  assertion's output also goes in the commit body.

### T8.9 — the fair-use page, disclosure and normative text (B9)

- The fair-use page, with BYO relay presented as a first-class path (D3);
  rule 12's copy in Root, the Fleet pane, the pricing
  page, the release note (finding #16's "box full" line included); §10's
  "Speed" line, letter for letter, on the fair-use page and in those places.
- Normative text in the operator's words: `invariants.md`'s free-box rules
  (the hosted-relay text is paid-only), Root's egress lines, "nothing
  root-signed leaves except …", `.claude/rules/mesh.md`.
- The removed-device lines (decision 12's residual, rules 2 and 12, the ADR
  0012 note) if D1 or D7 builds what they call "an open design item";
  decision 12 itself if D7 or the counters are ruled in; rule 8 if D1
  vendors the counters. (Decision 20 and rule 2 were reworded on #653.)
- Independently of D1/D7, the removed-device "at most 90 days" disclosures
  need the operator's pending qualification from D8: a check-time bound
  is not an unconditional bound from removal. The copy must account for
  issuance assumptions, clock differences and sweep/disconnect delay.
- ADR 0028 rule 12's "when the device's certificate was last signed":
  the cert carries no signing time (D8), so that disclosure line is
  re-worded in the operator's words.
- `README.md`'s stale billing bullet; ADR 0036 decision 4's lapse note.
- **T8-9** Accept: the operator approves every normative line; the "Speed"
  line stands letter for letter on the fair-use page and in rule 12's places;
  `tracker.mjs lint` OK. No record.

### T8.10 — evidence and close (B10, attended)

- **The live order, each step the operator's:**
  1. every paid box runs a T8.1-or-later build (checked by the generic
     tier-mismatch refusal), so paid boxes change first (rule 1);
  2. entitlementd runs with T8.1's 0189 change;
  3. the production FREE key is generated and its public half compiled into
     the free-box release build;
  4. entitlementd's free routes are enabled (a FREE key configured);
  5. a Root build with free registration ENABLED ships (the flag is a BUILD
     flag, §Calls 1). It goes through TestFlight review, a multi-day lead
     time, so it is submitted ahead;
  6. the operator's seats are updated to a T8.8-or-later build (the free
     connect token, the per-tier suffixes);
  7. the first free box is provisioned to the T8.7 contract.
- Then the operator's own meshes on it, and the simulation load on the rig.
- `T8.10.jsonl`; D3's counts-only evidence plan armed (what is read, when,
  by whom); the threshold states watched in the operator's Grafana.
- Public dashboards, only if the operator publishes them: the ZDR pass over
  every panel first, and coarse data (N27).
- **T8-10** Accept: the record `T8.10.jsonl` (clauses 1 and 4) on a
  CI-green head; close texts for every T8 acceptance item (including
  T8-8a and T8-8b) in §Close texts; REL-6
  closes; README §T8 updated.

## Alternatives considered

- **Membership-based admission** (rejected 2026-10-02): ADR 0028
  §Alternative considered.
- **A frame-parsing proxy, or a relay process per root, for same-root
  forwarding:** both hacks around a missing hook (coordinator sizing,
  2026-10-15); D1's options use the hook.
- **Per-mesh byte counters AS the bulk guard** (block on a volume
  threshold): an automatic, threshold-triggered block is a durable
  usage-derived record (rule 11), and counters need the D1 hook. The chosen
  rate and connection cap constrain steady traffic, with churn measured as
  a residual; the counters only inform the operator's manual blocks.
- **One integration branch for T8:** §Calls 1.

## Risks

- **The rate is set too low for inference bursts,** or too high to bound
  video. Noticed: T8.2's derivation shows the margin; the operator's own
  tests at T8.10. Bounded: N2 is one value per relay process, changed live
  through iroh-relay's `set_client_rate_limit` for current and future
  connections.
- **The vendored iroh-relay drifts from upstream (D1 option 2).** Noticed
  at each iroh bump: the re-vendor repeats §Evidence's patch acceptance
  contract, with its own head and record, as well as the security review.
  Bounded: the patch is small and kept as a `.patch` file; dropping it for
  an upstream equivalent requires the same proofs before that build serves.
- **Step 0's naming slips (D2's names).** T8.4 waits, and T8.5–T8.7 wait
  with it. Bounded: T8.1–T8.3 and T8.2 don't depend on it, and D2's value
  is ruled.
- **A seat-side ceiling refuses a live fleet cert.** Every live cert has
  `not_before = 0`, so a window check would refuse them all (D8). Noticed:
  T8.3's accept check reads every live cert. Bounded: the ruled form checks
  remaining life with a skew allowance.
- **Abuse in the test period outruns the deny-list.** Noticed: rate-limit
  and box-full counts; the operator's blocks. Bounded: the per-box cap; the
  operator rules a gate earlier (decision 17).
- **A serving box logs an identifying line.** Noticed: T8.6/T8.10's journal
  check by fixture values. Bounded: the in-code ceiling has no bypass; the
  journal is volatile or bounded.
- **Rollback:** free boxes can be turned off at any time; nothing on a seat
  trusts them (ADR 0012 §1). A FREE value once shipped in signed vouchers
  is permanent (D2).

## Hypotheses

- **H1** the connect token fits in 2–4 KiB (S2's suggestion).
- **H2** a FREE voucher's validity like the PAID one's (7 days) is right.
- **H3** a sweep tick of seconds, not minutes, is cheap enough.
- **H4** a registration nonce lives a few minutes.
- **H5** the FREE key needs no backup.
- **H6** per-source and nftables limits like the paid route's suffice.
- **H7** `client_rx` with N4 supplies the steady-connection estimate, not
  an unconditional per-mesh rate bound. T8.2/T8.7 measure fresh-bucket
  credit, read overshoot and churn as well as stable flat-out traffic,
  including iroh's own frames (pings, disco) on the same connection and
  the difference between relayed payload and total egress.
- **H8** the byte counters are about as small as the tenant tag; **H8b** a
  rolling window of about a day answers "which mesh is heavy".
- **H9** the cost-bound table's rates and caps.
- **H10** the provider bills egress, not ingress, so relayed bytes cost once.
- **H11** a mesh removes few devices per 90 days, so a per-root bound in the
  tens suffices.
- **H12** typical basic-tier use is a small fraction of `N2 × N4`, so a
  $2.99 lifetime purchase covers its mesh's egress under fair use.

## Session plan

Rules for every session: §Common build rules below. Kickoffs are written
now, from this session (`.claude/kickoff-rr-t8-<session>.md`), and carry
their items' Warrant lines.

| Session | Milestone | Commits (est.) | Why the cut is here | Pace |
|---|---|---|---|---|
| B1 | T8.1 | 4–5 | the preconditions and RT2-03 are paid-side and must land first | unattended-OK |
| M1 | T8.2 | 1–2 | needs the operator's seats; runs in parallel from B1 | ATTENDED |
| B2 | T8.3 | 3–4 | a verifier change on every seat; small, reviewed alone | N23 ruled 2026-10-18 |
| B3 | T8.4 | 4–6 | the signed formats; one Codex round before merge | D2 ruled; starts with step 0's naming (attended) |
| B4 | T8.5 | 4–5 | entitlementd only | after B3 |
| B5 | T8.6 | 5–7 | agora free mode; the D1 work | rig run attended |
| B6 | T8.7 | 3–4 | needs T8.2's numbers | rig run attended |
| B7 | T8.8 seat + app | 4–5 | needs T8.4's token, T8.5's route shape, T8.6 for the rig run | rig run attended |
| B8 | T8.8 Root | 3–4 | iOS; needs T8.5's routes | unattended-OK |
| B9 | T8.9 | 2–3 | normative text in the operator's words | ATTENDED |
| B10 | T8.10 | 2–3 | the first free box and the close | ATTENDED |

B2 may run in parallel with B1's review. B4 follows B3 (after D2). B7 and
B8 may run in parallel with each other.

### Common build rules

- Each session opens its PR at its first push: READY if the session
  finishes the milestone, DRAFT if a later session continues it.
- An evidence record is collected only on a head every CI lane accepted:
  push → green → collect → commit the record → push.
- Every background loop has a deadline or a stop command, confirmed
  stopped at close. A rig relay process started on a fleet box is one:
  its stop command goes in the session's close step.
- Live ops (a box, fsn1, a seat) are the operator's, in an attended window.
  Rig runs use a rig FREE key, never a production one.
- Normative text changes only in the operator's words. Rulings are cited as
  dated paraphrases.
- `/review` at PR open per the review process; effort and model on merit,
  reported.

## Close texts

Each milestone's close opens a block
`*Close texts (<date>, release-readiness/T8.N — ` here (including the
`a`/`b` suffix for T8.8's split records), registered as its
record's anchor (§Evidence, the plumbing), with one close-text line per
`T8-N` item: what shipped, the deviation, and the pinning test proved to
discriminate.

*Close texts (2026-10-16, release-readiness/T8.1 — the referenced form: the
item below is indexed by `results/T8.1.jsonl`, registered in
`results/evidence-registry.json`.)*

- **T8-1 — the preconditions and RT2-03 shipped (B1; future/0188 and
  future/0189 Resolved)** Five parts.
  - **0188**, as three measures on agora's journal layer that no
    `RUST_LOG` can move (`crates/proxenos-agora/src/logging.rs`):
    - an allow-list: below `error`, only agora's own targets;
    - no span fields;
    - only allow-listed, identity-free fields (`peer`, `endpoint_id`,
      `slot`, `connection_id` are never listed; agora's own id prints as
      `coordinator_id`).

    Access lines are also at `debug` (`events.rs`). proxd's embedded
    coordinator is unchanged (operator ruling, 2026-10-16). An identifier
    in a message's text is not caught; the operator's build-time gate is
    T8.6's.
  - **Rule 1's paid-box change:** a non-PAID tier is refused as
    `invalid voucher (unknown_issuer)`, byte for byte, with no tier in any
    line (`access.rs`).
  - **0189:** no `info`+ line on any entitlementd route carries a root hash,
    row id or transaction id. The rail error drops reqwest's URL. An active
    row whose plan buys nothing gets a counts-only warning.
    `compose.yaml` logs to journald, with the 14-day bound (N17, ruled
    2026-10-15) held by the host's `MaxRetentionSec` (`future/0283`).
  - **RT2-03:** redemption is the compiled-in `(rail, plan) → tier` table
    `store::redemption_tier`: comp and both yearly ids buy PAID, and
    nothing else buys anything. It is applied before activity, scope and
    selection. The tier and the expiry clamp, `min(now + 7 d, period_end +
    48 h)` (N15, ruled 2026-10-15), come from the one selected row. The
    clamp bounds a lapse at period end. It does not bound a refund that
    lands mid-period: a voucher already issued still admits new
    connections to its 7-day ceiling and live ones a day more, ~8 days
    worst case. This is the residual byzantion/phase-10 decision 7
    accepted, and the operator ruled it stays (2026-10-16). Apple's Billing
    Grace Period stays off; modelling it is `future/0264`.
  - **The owed sweep:** classified in PR #666. The runbook's price, its
    rider and `compose.yaml`'s monthly id were corrected. ADR 0028's title
    is deferred, by the operator's ruling, to the ADR 0028 wording batch.
  - **Deviation (operator-approved, 2026-10-15):** the table returns the
    tier only; the signer column joins with the second signer (B4).
  - **Pinning tests, proved to discriminate:**
    - `local_twin::the_journal_names_no_client` (the allow-list removed);
    - `logging::tests::{no_line_carries_an_enclosing_spans_fields,
      only_agoras_targets_reach_the_journal_below_error_whatever_rust_log_says,
      only_listed_fields_reach_the_journal}` (the default formatter; the
      target allow-list removed; the field allow-list removed);
    - `publish_pushes_notify_and_tears_down_the_revoked_member` (the field
      allow-list removed);
    - `access::tests::a_tier_mismatch_is_refused_as_an_unknown_issuer`
      (its arm removed);
    - `entitlementd::no_route_logs_a_per_root_identifier` (the root spliced
      back into the mint and bind lines);
    - `appstore::client::tests::a_rail_transport_error_names_no_transaction`
      (`without_url` removed);
    - the RT2-03 five (`a_plan_outside_the_table_mints_nothing`,
      `a_comp_row_still_mints_paid`,
      `mixed_rows_select_only_the_paid_row_in_either_order`,
      `another_plans_active_row_does_not_revive_a_lapsed_paid_row`,
      `the_expiry_is_clamped_to_the_period_end_plus_grace`). They fail
      under each of four splices: a non-relay plan mapped to PAID, the tier
      filter removed, the tier applied after selection, and the clamp
      removed. The splices' head is pinned in the record.

*Close texts (2026-10-21, release-readiness/T8.3 — the referenced form: the
item below is indexed by `results/T8.3.jsonl`, registered in
`results/evidence-registry.json`.)*

- **T8-3 — the member-cert ceiling shipped (B2, PR #709; future/0130's
  release half Resolved)** Three parts, plus what was deferred.
  - **The ceiling (D8 option A).** `verify_cert` refuses a member cert
    whose `not_after` is more than N1 + S past the verifier's clock
    (`MEMBER_CERT_MAX_REMAINING_LIFE_SECS` = 90 days,
    `MEMBER_CERT_CLOCK_SKEW_SECS` = 86,400 s, N23 ruled 2026-10-18).
    - It is a remaining-life bound, never a window, and the last check.
    - Its sum is checked: overflow passes.
    - It is refused by name, `CertError::RemainingLifeExceedsCeiling`,
      in the operator-approved text.
    - `AuthorizedSet::from_snapshot` drops such a cert, never the
      snapshot, with a WARN that carries `behind_signer_at_least_secs`.
    - It reaches every seat and the agora relay. The phone runs no
      verifier.
  - **The heal (D-c).** A seat whose installed set holds a ceiling drop
    rebuilds from the SAME installed bytes once its clock admits the
    cert. The epoch doesn't move. The heal is audited
    `snapshot_installed{source=reevaluate}` and commits through the gate's
    one tail (`commit_candidate`). A refused rebuild is latched per epoch.
    invariants.md names it as install-iff-greater's one same-epoch
    exception (the operator's words, 2026-10-21).
  - **Records.** S is recorded in D8 and N23. future/0130's release half
    is Resolved. ADR 0028 decision 20 names the one-day allowance and the
    hosted relay. The agora README states the relay's clock contract. The
    dev signer refuses a validity over N1.
  - **Deviations (operator-ruled, 2026-10-21):**
    - Root's shorter-lifetime choice waits for R4 to reach `main`.
    - The relay heal is the next PR (D2 (b)); until it lands, relays get
      the ceiling without the heal, under an order constraint the
      coordinator tracks.
    - Owed: t8/01–t8/05.
  - **The live fleet passes** (clause 1, read-only): all 5 certs of epoch
    30 pass under `Production` at 2026-10-21T23:07:38Z, with
    `not_before = 0` and 23.9 days left (`transcripts/T8.3/
    fleet-certs-2026-10-21.txt`).
  - **Pinning tests, proved to discriminate** by a non-author splice run
    at `58d2979e` (19/19 killed, `transcripts/T8.3/
    splices-58d2979e.jsonl`):
    - `ceiling_boundary_table` and its proptest twin
      `ceiling_admits_exactly_the_ruled_range` fail under the check
      removed, `<=` → `<`, S dropped, and overflow refusing;
    - `ceiling_ignores_not_before_so_live_certs_pass` fails under the
      window form;
    - `remaining_life_ceiling_is_the_last_check` fails when the check is
      moved before the key checks;
    - `overlong_cert_is_admitted_late_the_residual` pins the residual;
    - `snapshot_drops_an_over_ceiling_cert_and_reports_when_it_heals` and
      `heal_due_is_the_ceiling_at_that_clock` fail under heal-predicate
      drift and an unrecorded drop;
    - `ceiling_constants_are_the_ruled_values` fails when the error text
      is changed;
    - the supervisor's `a_ceiling_drop_heals_on_the_same_bytes_without_a_new_epoch`,
      `a_non_ceiling_drop_stays_sticky`,
      `the_tick_heals_once_the_real_clock_admits`,
      `a_refused_heal_keeps_the_set_and_is_not_retried`,
      `a_heal_refuses_installed_bytes_of_another_epoch` and
      `a_heal_prunes_a_removed_member_from_the_serving_directory` fail
      when the heal is unscoped, unwired, unlatched, has its latch
      unset, has its skew guard removed, or has its prune removed.

*Close texts (2026-10-30, release-readiness/T8.4 — the referenced form: the
item below is indexed by `results/T8.4.jsonl`, registered in
`results/evidence-registry.json`.)*

- **T8-4 — the free tier's wire formats shipped (B3, PR #789)** Four
  formats, the fuzz lane, and the reviews.
  - **The tiers (D2, ruled 2026-10-15, option a).** `VOUCHER_TIER_PAID`
    is `VOUCHER_TIER_PREMIUM` (the same value, 1), and BASIC = 2 under
    the existing `proxenos-relay-voucher-v1\0` label; every earlier
    vector is byte-identical. `verify_voucher` (PREMIUM) and
    `verify_basic_voucher` (BASIC) share one private tier check, and a
    tier mismatch is refused `unknown_tier`, which a paid relay reports
    as `unknown_issuer` (binding rule 1). `VerifiedBasicVoucher` has no
    public constructor and cannot feed a `VerifiedVoucher` gate (two
    `compile_fail` doctests).
  - **The root proof (decisions 14 and 18).** The signed bytes are
    `proxenos-relay-registration-v1\0 ‖ action ‖ nonce(32) ‖
    root_pub_sec1(65)`, with Register = 1, Renew = 2 and Delete = 3, so a
    nonce signed for one action can't be spent on another. The label
    (the operator's, 2026-10-30) is one of the 17 labels in
    `ALL_DOMAIN_LABELS`.
    Golden vectors per action; the verifier is T8.5's, in `ee/`.
  - **The connect token (rule 14).** An unsigned container of the BASIC
    voucher and the seat's cert, base64url without padding. Its tag-1
    wire type keeps it and a bare voucher token mutually undecodable;
    both artifacts must carry a payload and a signature.
  - **N8 = 4096 characters** (ruled 2026-10-30), checked before any
    decode. Measured (`connect_token_cap_derivation`): the fixed part is
    623 characters, and the cert's three free-length fields share 2605
    encoded bytes (`user_id` alone: 2602). Today's token is 599
    characters.
  - **The fuzz lane.** `crates/proxenos-mesh-cert/fuzz` (`libfuzzer-sys
    =0.4.13`): `voucher_decode`, `verify_voucher`, `verify_basic_voucher`.
    CI's `fuzz` job replays their seeds, and the weekly explore lane runs
    them beside the broker's three (the operator, 2026-10-30). panoptest
    gained `discriminate-doc`, so a `compile_fail` guard's proof carries
    a run id (the operator, option b).
  - **Fuzzed** on odin at `0aa6f0c5`, the three targets in parallel
    under the operator's stopping rule (stop at 60 min iff the 45→60
    window shows no new `cov` and `ft` up less than 1%, else run to 120):
    `voucher_decode` and `verify_basic_voucher` stopped at 60 min (no new
    `cov`; `ft` +0.25% and +0.27% over 45→60; 813/2761 and 1080/2524 at the
    end; 354 M and 12.6 M executions). `verify_voucher` gained one edge
    (1058→1059), so it ran the full 120 min, with no edge after 60
    (1059/2554 at the end; 25.9 M executions). odin (Aurora 44, x86_64),
    `nightly-2026-09-01`, cargo-fuzz 0.13.2, ASan, the default
    `-rss_limit_mb`; the lock held 19:53:30Z–21:54:03Z. No finding
    (`transcripts/T8.4/fuzz-0aa6f0c5/`).
  - **Reviews.** A Fable 5.1 format review before the first push (no
    MAJOR; two MINORs fixed). `/review` high (9 MINOR) and its one delta
    (8 MINOR), the cap: every finding fixed or answered on its thread,
    except half of the delta's #7 (whether panoptest's local
    `fuzz-replay` gate gains the mesh-cert members), which is the
    operator's, held for the merge words.
    The Codex round (GPT-6 Astra, Ultra effort, the operator's pick, run
    2026-10-30 at `0aa6f0c5` against main `3cb23dba`) came back CLEAR with no new findings: it
    confirmed the exact signed-byte vectors, the domain and action
    separation, BASIC/PREMIUM isolation and the cap before decode. Its one
    note, the paid voucher decoder's missing cap, is owed t8/06.
  - **Deviations and records.** D7 (the revocation note) was ruled out of
    this session. Owed: t8/06. Reading notes, not rewrites, on the
    closed byzantion/10.1 text and the gortyn/phase-1 security review;
    ADR 0012's FREE lines read BASIC (the operator, 2026-10-30).
  - **Pinning tests, proved to discriminate** at `0aa6f0c5` (panoptest
    0.5.0, mac-dev; `transcripts/T8.4/splices-0aa6f0c5.jsonl`; nextest
    control `20261030-191710Z-75332-000000` VIOLATED, 15/15 passed):
    - `verify_for_tier` admitting either tier fails the cross-tier table
      and proptest twins, `basic_round_trip_and_each_verifier_admits_only_its_own_tier`,
      `verify_refusal_matrix` and `ordering_tier_gate_precedes_expiry`
      (`20261030-191456Z-69349-000000`, 5/5);
    - `mint_voucher` admitting any tier fails
      `mint_and_signing_bytes_admit_exactly_the_two_tiers` and
      `mint_refuses_malformed_shapes_at_the_source`
      (`20261030-191521Z-70457-000000`; the one pass is envelope's
      same-named test, which the name also selects);
    - a constant action byte fails `layout_is_label_action_nonce_root`,
      the golden-vector test and the cross-action proptest
      (`20261030-191546Z-71712-000000`). The cross-family table stays
      green: it pins the committed vector files, not the builder;
    - dropping the cap before decode fails `the_cap_runs_before_any_decode`
      and its proptest twin (`20261030-191613Z-73007-000000`);
    - dropping the empty-artifact check at decode fails `refusal_arms`
      (`20261030-191641Z-74170-000000`);
    - the two doctests, through `discriminate-doc`, whose grade reads
      "weak" by construction (an exit-code parser; the command checks
      selection itself): `VerifiedBasicVoucher` as a `VerifiedVoucher`
      fails E0308 (`20261030-191727Z-76136-000000`, "selected 2, failed
      1"), a public field fails E0451 (`20261030-191728Z-76255-000000`,
      "selected 2, failed 1"); control `20261030-191730Z-76338-000000`,
      "selected 2, failed 0".

*Close texts (2026-12-27, release-readiness/T8.5 — the referenced form: the
item below is indexed by `results/T8.5.jsonl`, registered in
`results/evidence-registry.json`, and its cited runs' verdicts are
`results/transcripts/T8.5/evidence/verdicts.jsonl`. The fault of each cited
run is a patch in `results/transcripts/T8.5/splices/`, named by the run.)*

- **T8-5 — the entitlement service can register a mesh for the free relays (B4, PR #1134 and PR #1139)**
  Five routes under `/v1/basic/`, off until a second issuer key is
  configured.
  - **What shipped.** `nonce`, `register`, `renew`, `delete` and `voucher`.
    The three actions each carry the root's signature over a nonce and that
    one action. A BASIC voucher comes from a key of its own, and `serve`
    refuses to start when that is the paid key. The table holds a root's hash
    and an end date. The clean-up deletes ended rows and writes the others
    again in the order of their hashes. Two totals of the last finished day
    are on a separate address, off by default. PR #1139 added the test of the
    cheap checks and put the `hex` library in place of two functions of the
    service.
  - **The numbers** (N9, N10, N12, N13) are the operator's, 2026-12-27
    (rr-operator-3074, rr-operator-3083). None is measured.
  - **Pinning tests, proved to discriminate.** Two runs on a Mac with
    panoptest's `discriminate-ee`, each at the head that CI accepted for its
    pull request, a control first, then each fault alone in a clean clone:
    - at `57edc345a43bf18b8ee8c745fc638ee7d5457a48` (PR #1134): control
      `20261228-043329Z-89118-000000` VIOLATED, 71 of 71 passed; 118 of 118
      faults MET, each failing every test named for it;
    - at `00bbb592ed236e5568d22f952d0ff67efc9d006e` (PR #1139): control
      `20261228-062502Z-39595-000000` VIOLATED, 77 of 77 passed; 13 of 13
      faults MET.
  - **The accept list** (future/0190 §11 and T8.5's own points), each with the
    runs in which its test failed:
    - single-flight: register, renew and delete wait for the one turn.
      `every_action_waits_for_the_turn`: `20261228-043417Z-96290-000000`,
      `20261228-043417Z-96376-000000`, `20261228-043406Z-94471-000000`;
    - the cheap checks before the turn: a bad proof and a caller over the
      limit are refused while another holds it.
      `a_held_turn_delays_no_refusal`: `20261228-062515Z-41025-000000`,
      `20261228-062515Z-41028-000000`, `20261228-062515Z-41027-000000`,
      `20261228-062532Z-47212-000000`;
    - renewal never creates a row: neither for an absent mesh nor for an ended
      one.
      `renewing_extends_a_live_registration_and_creates_none`:
      `20261228-062520Z-41788-000000`, `20261228-043450Z-1934-000000`;
    - the paid voucher route: `/v1/voucher` answers a mesh with only a free
      registration as `404 unknown_root`.
      `the_paid_voucher_route_answers_a_free_mesh_like_an_unknown_one`:
      `20261228-062531Z-47054-000000`;
    - the root proof (decision 14): a signature for one action is refused at
      the other two.
      `a_proof_for_one_action_is_refused_at_the_other_two`:
      `20261228-043403Z-93825-000000`, `20261228-043402Z-93687-000000`;
    - the nonce: one attempt spends it, good or bad.
      `a_nonce_is_spent_by_the_first_attempt_good_or_bad`:
      `20261228-043357Z-92800-000000`, `20261228-043349Z-91190-000000`,
      `20261228-043730Z-22130-000000`;
    - the limit before the signature check: a caller over the limit spends no
      nonce.
      `a_limited_caller_spends_no_nonce`: `20261228-043345Z-90612-000000`,
      `20261228-043358Z-92922-000000`;
    - a paid mesh: its free registration is a no-op.
      `a_paid_root_is_not_registered_and_an_unredeemable_one_is`:
      `20261228-043422Z-97104-000000`, `20261228-043440Z-106-000000`,
      `20261228-043439Z-99911-000000`;
    - the row (finding #8): a hash and an end on a 30-day grid, no rowid.
      `the_table_holds_a_hash_and_an_end_and_nothing_else`:
      `20261228-043500Z-3535-000000`;
    - the clean-up (finding #8): an ended row goes with its bytes.
      `the_clean_up_deletes_expired_registrations_and_their_bytes`:
      `20261228-043455Z-2755-000000`, `20261228-043455Z-2671-000000`,
      `20261228-043443Z-617-000000`;
    - the order of registration (finding #8): after a clean-up the file does
      not show it, tried with up to 3,000 rows.
      `the_clean_up_leaves_no_trace_of_the_order`:
      `20261228-043509Z-5022-000000`, `20261228-043527Z-7645-000000`;
    - no log line (rule 10): our code on these routes writes none, at any
      level.
      `the_free_routes_log_nothing_at_any_level`:
      `20261228-043426Z-97769-000000`, `20261228-043433Z-98719-000000`,
      `20261228-043802Z-26354-000000`, `20261228-043820Z-28506-000000`,
      `20261228-043737Z-23223-000000`, `20261228-043810Z-27302-000000`;
    - the totals: two samples, none with a label.
      `the_page_has_two_samples_without_a_label`:
      `20261228-043504Z-4197-000000`;
    - hex: a sign is no digit on the paid routes.
      `a_sign_is_no_digit_on_the_paid_routes`:
      `20261228-062544Z-51554-000000`, `20261228-062530Z-46874-000000`.
  - **Deviations.** The part of rule 10 that concerns the front proxy comes
    with T8.10, before any deployment. The plural pinned set of BASIC keys
    (finding #17) is the free relay's side, T8.6; the service signs with one.
    A build from before PR #1134 does not start on a database that a build
    with it has opened.
  - **Known limit.** A copy of the disk can show the order of the changes
    since the last clean-up, up to an hour, and in a large table which hashes
    filled a page earlier.
  - **Reviews.** Reviewed locally, with a second reader for each pull request.
