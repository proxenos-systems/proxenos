# future/0074 — mutation-survivor ledger: grants, capabilities, credentials, kernel, mesh-cert

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Nothing shipped. These are **test gaps, not defects** — the
> code is correct as written; what is missing is a test that would notice if it
> stopped being. Every line below is a mutation that survived the crate's own
> suite, i.e. a change to shipped behaviour that turns nothing red.
> **First flagged:** M4 (2026-08-16), the first real use of the mutation
> instrument adopted in `future/0072`.
> **Owner:** founder

## Scope

Opened as a grants-only note at M4. M5 (mutation hardening, 2026-08-17)
widens it into the running ledger for **five** pass-1 crates: `proxenos-grants`,
`proxenos-capabilities`, `proxenos-credentials`, `proxenos-kernel`,
`proxenos-mesh-cert`. Each crate gets its own `##` section below as it is
swept; a crate not yet listed has not been swept under M5 yet. Status as of
this commit:

| crate | status |
|---|---|
| `proxenos-grants` | **CLOSED** — 44 survivors found (package sweep), all fixed; 0 remaining |
| `proxenos-capabilities` | **CLOSED** — 53 survivors found, 52 fixed, 1 genuinely unkillable (documented) |
| `proxenos-credentials` | **CLOSED** — 36 survivors found, 33 fixed, 3 ignore-gated (real-keychain smoke tests, documented) |
| `proxenos-kernel` | **CLOSED** — 222 survivors found (the valid post-hang-fix baseline); 213 killed, 9 classified (each with its reasoning + where applicable a discriminate proof, below); final package sweep 354 / 314 caught / 9 missed / 0 timeout |
| `proxenos-mesh-cert` | **CLOSED** — 31 survivors found (first-ever sweep), 26 killed, 5 classified; full evidence pair + the four-binary attribution tables below. Closes the pass-1 list. |

**Measured throughput** (grants' first sweep, `mutants-crate-parallel --jobs
4`): 303 mutants in 234.26s ≈ **77.6 mutants/min** — far above the `testing`
skill's single-job baseline of ~3.5/min (grants' scratch-tree build is small;
larger crates should be expected to measure lower). Used to plan the
remaining crates' budget for the night.

## `proxenos-grants` — CLOSED

### How the M4 pilot's 17 differ from M5's 44

The M4 pilot ran three **file-scoped** `mutants-file` sweeps
(`verify.rs`/`lib.rs`/`ledger.rs`) and never swept `binding.rs` (157 mutants,
the crate's largest file) at all — this is exactly the gap `suggested order`
item 1 in the M5 kickoff called out. M5's first sweep was the **package**
sweep (`mutants-crate-parallel`, `--jobs 4`, run
`20260817-081239Z-78135-000000`): 303 generated (304 minus the M5 step-0
`exclude_re`), **242 caught, 44 missed**, 17 unviable, 0 timeout. The 17
previously-known survivors (`verify.rs` 6, `lib.rs` 11) are a strict subset;
the other 27 are all in `binding.rs`, swept for the first time.

### The 44, by file

- **`verify.rs` (6)** — `binding_covers`'s SSHSIG arm (`327:50`, `328:69` `==`→`!=`;
  `328:29` `&&`→`\|\|`) had **no test at all** driving `SignKind::Sshsig`
  through `verify`. `peer_is_member`'s self-borrow guard (`421:14`, match
  guard → `true`) and `DenyReason::max_by`'s tie-break (`660:31`, `>`→`>=`)
  are both **equivalent through every reachable public-API call site**: both
  of `peer_is_member`'s callers (`verify`, `covered`) only invoke it after
  `local_device_uuid(ctx)` has already confirmed the local seat IS a current
  snapshot member, so the guard's two branches resolve to the identical
  membership-lookup answer whenever a peer names the local seat's own uuid;
  and `max_by`'s only real call sites compare strictly-increasing specificity
  tiers, so `self`/`other` are never equal-but-different-variant in practice.
  Both are private fns, so the ONLY way to observe the difference at all is a
  direct call — added as `#[cfg(test)] mod tests` inside `verify.rs` itself
  (the crate's first in-src tests; its lib binary is no longer empty as of
  this commit — see the M5 kickoff's per-binary table, now stale on this one
  row). `620:19` (`>`→`>=`, the class-window ceiling) had a ceiling+1 case but
  no exact-boundary case.
- **`lib.rs` (11)** — `GrantClass::as_str`/`from_discriminant` had no
  string-value or round-trip pin; `class_max_validity_secs`'s four `N * DAY`
  products had no exact-value pin (only `*`→`+` mutated, same shape as 0072's
  `GATE_REASON_MAX` case); `mint_compare`'s outer `ProfileMismatch` OR-chain
  (`242:9`, `243:9`) only ever had its CHILD-side clauses exercised, never the
  PARENT-side ones; its use-count widen guard (`264:31` guard→`true`,
  `264:33` `>`→`>=`) had no case pairing two COUNTED records at an EQUAL
  budget (only strictly-wider cases existed).
- **`binding.rs` (27, all new)** — `check_set`'s is-empty/too-long guard
  (`285:25` `\|\|`→`&&`, `285:36` `>`→`==`/`>=`) had no member-level
  empty-string or exact-length-boundary case on a dimension with no secondary
  grammar check (`users`) to mask it. `SshSigningBindingV1::validate`'s
  `!allow_unbound_destination` guard (`402:20`, delete `!`) had no
  unbound-only-is-legal case; its kind-scoped-dimension refusal (`415:13`,
  `416:13`, `417:13`, three separate `\|\|`→`&&`) only ever had all three
  destination bits set together, never isolated one at a time.
  `InferenceEgressBindingV1::validate` had no boundary case for its own
  `provider_scopes.len()` ceiling (`451:39`), no empty/length case for
  `provider` (`455:42`/`455:66`) or `endpoint_host` (`465:50`), and its `rows`
  arithmetic (`497:13` `+`→`*`, `502:13` `+`→`-`, `503:17` `>`→`>=`) had
  no case sensitive to the formula's SHAPE, only its ceiling. `Binding
  ::canonicalized`'s six `..b.clone()`-backed `sorted_dedup` calls on
  `SshSigningBindingV1` (`620`–`625:17`) plus `ProviderScopeV1::models`
  (`633:25`) and `InferenceEgressBindingV1::request_classes` (`646:21`) are
  each individually deletable (the struct literal still compiles via the
  spread base) with no test feeding an unsorted/duplicate value through
  `encode_binding` to notice. `is_at_most_as_permissive_as`'s egress
  pinned-host match arm (`744:41`, delete `!`) had no REFLEXIVITY case for a
  host-pinned scope — every existing case compared a pinned scope against an
  any-host or a differently-pinned one, never against itself.
  `base64_value`'s digit branch (`337:31`, `-`→`+`) is **equivalent through
  `check_fingerprint`, the only caller**: the digit branch's mutated and
  correct values differ by exactly 96 (`2 * b'0'`), a multiple of 4, and
  `check_fingerprint` only ever consults the returned value's low two bits —
  so the mutation is invisible to any pad-bit-only observation. Fixed the
  same way as the two `verify.rs` equivalents: a direct `#[cfg(test)]` call
  inside `binding.rs` pinning the function's exact return value, not just its
  residue.

### Excluded by config (not counted above)

`ledger.rs:96:9` — `Debug for MemoryLedger` returning `Ok(Default::default())`.
Genuine noise: `MemoryLedger` is test-support behind `test-memory-ledger`, and
pinning a `Debug` string is not a test worth keeping. As of M5 step 0 this
mutant is no longer generated at all — excluded via `.cargo/mutants.toml`'s
`exclude_re`, alongside `proxenos-kernel`'s `SessionJobs` Debug impl
(`crates/proxenos-kernel/src/jobs.rs:124`, an internal daemon type with the
same shape of noise). The full exclusion list, so nothing vanishes silently:

```toml
exclude_re = ["impl .*Debug.* for MemoryLedger", "impl .*Debug.* for SessionJobs"]
```

A broader blanket exclusion (`impl .*Debug.* for .*::fmt`, which would also
drop 10 mutants: grants 1, credentials 6, kernel 1, mesh-cert 2) was
considered and rejected — three of those ten sit on key- or secret-bearing
types (`Secret`, `CapabilityKey`, `VoucherIssuerKey`) where CLAUDE.md makes the
redaction behaviour normative, and a surviving `Debug` mutant there is a real
finding, not noise. Only the two benign types above are excluded; a surviving
`Debug` mutant on any secret- or key-bearing type found during the M5 sweeps is
a TRUE gap, to be classified and fixed like any other survivor.

### The proof

Before/after pair, identical suite and params
(`mutants-crate-parallel`, `{package: proxenos-grants, jobs: 4}`), on
immutable commits:

| | run id | generated | caught | missed | unviable | timeout |
|---|---|---|---|---|---|---|
| before | `20260817-081239Z-78135-000000` | 303 | 242 | 44 | 17 | 0 |
| after | `20260817-084221Z-45427-000000` | 303 | 286 | **0** | 17 | 0 |

`caught` rose by exactly 44 (the count `missed` dropped by); `unviable` did
NOT rise in their place; `timeout` stayed 0; `verdict.kind` on the after run
is `met`. All 44 targeted violation strings confirmed present in the after
run's `mutants.out/caught.txt` (spot-checked the three private-fn/equivalent
cases — `peer_is_member`'s `421:14`, `DenyReason::max_by`'s `660:31`,
`base64_value`'s `337:31` — by name; the aggregate count accounts for the
rest). An intermediate sweep between the two (not shown) caught 43 of the 44
and left only `base64_value`'s `337:31`, which needed the direct-call fix
above; it is not part of the evidence pair per the "never compare a package
'before' against a file 'after'" rule — the pair above is two full,
identically-scoped package sweeps.

## `proxenos-capabilities` — CLOSED

Package sweep (`mutants-crate-parallel`, `--jobs 4`, run
`20260817-084951Z-74785-000000`, 242.53s): 287 generated, **179 caught, 53
missed**, 55 unviable, 0 timeout. Almost the entire survivor list is
whole-method-body stubs (`Ok(vec![])`, `Ok(None)`, `Ok(0)`) on four engine
methods — `issue_from_template`, `find_session_template`,
`instantiate_session_capabilities`, `revoke_session_capabilities` — that had
**zero** test coverage before M5 (confirmed by grep across
`tests/integration/`), plus `list_for_session` (the third `list_for_*`
method, its two siblings tested, it was not) and `emit_attenuated`'s audit
emission (never asserted, unlike `emit_issued`'s).

### The 53, by file

- **`engine.rs` (25)** — the four untested methods above account for 12 of
  these directly, plus their private helpers
  (`binding_matches_template_kind`, `binding_label`, `label_uniquifier`,
  reachable only through those methods' callers). `attenuate`'s expiry guard
  (`292:20`) had no case with a parent carrying a FUTURE `expires_at` (every
  existing case used `None`, never entering the `if let Some` branch at
  all). `revoke`'s own cascade-audit `idx == 0` distinction (`335:39`) was
  asserted only by count, never by per-entry payload content.
  `check_binding`'s TASK-bound arm (`730:24`, `730:26`) had no coverage —
  every existing `check_*` test uses a session-bound capability.
  `revoke_session_capabilities` (`496:21`, `498:41`, `516:43`, `522:19` x2)
  is the one place `mark_descendants_revoked`'s idempotency actively MASKS
  a naive count-based kill: an `&&`→`||` widening of the roots filter adds a
  redundant, already-covered "root" whose second pass revokes nothing new,
  so the aggregate `count` and audit-count stay identical to the correct
  run regardless of mutation. Two dedicated tests avoid the masking by
  construction — one seeds an ALREADY-REVOKED root with a still-live child
  (unreachable except by a wrongly-included root), the other a child whose
  PARENT belongs to a DIFFERENT session (a root only under the correct
  `!contains` reading) — both deterministic, independent of SQLite's
  unspecified row-return order.
- **`grant.rs` (17, one UNKILLABLE)** — `HttpMethod`'s nine `1 << N`
  discriminants had no value pin (only boundary presence via
  `HttpMethodSet` insert/contains, never the raw number). **`125:13`
  (`Get = 1 << 0` → `1 >> 0`) is not a test gap — it is a true equivalent
  mutant**: `1 << 0` and `1 >> 0` both evaluate to `1`, the identical
  compile-time constant, for every possible observation, direct or
  indirect. This is a different shape from grants' M5 findings
  (`peer_is_member`/`max_by`/`base64_value` were equivalent only through
  *current callers*, and a direct private-fn test discriminated each one
  for real); here no test, however written, could ever discriminate it —
  see the survivor sweep confirming it's the ONLY one still `missed` after
  every other kill landed. `HttpMethodSet::contains` (`171:*`, 5 mutations)
  had a subset test but no direct membership test isolating `contains`
  itself. `A2ATask`'s two-clause narrowing (`598:21`) only had cases
  narrowing both dimensions together. `glob_pattern_is_subset`'s three-way
  `parent == …` disjunction (`689:42`) had no case isolating each disjunct;
  its suffix-star boundary (`700:40`, `700:56`) had no case at the
  degenerate "child equals the prefix plus a bare slash" boundary.
- **`pass.rs` (1)** — `audit_sequence()`'s only existing assertion
  (`> 0`) is satisfied by a constant-`1` stub on a fresh store (the FIRST
  real check's sequence is already 2, since `issue()` wrote entry 1); two
  checks in a row, asserting the second's sequence is strictly greater,
  is the boundary a constant return cannot pass.
- **`store.rs` (10)** — `mark_revoked` (the non-cascading single-row
  primitive) had no test at all. `ctx_msg`'s 7 arms + 2 whole-body
  stubs are reachable ONLY via a stored UUID column that fails
  `Uuid::parse_str` — and `parent_id`, `owner_user`, `bound_to_session`,
  `issued_by_session` all carry a real SQLite `FOREIGN KEY`, so an ordinary
  write can never produce that state in a schema with FK enforcement on
  (confirmed live: the naive version of this test failed at INSERT with
  `FOREIGN KEY constraint failed`). The fix disables FK enforcement on a
  dedicated connection for the corrupting `UPDATE` — the honest model of
  the only way such a row could exist (a tool reaching around the app
  entirely, or file-level corruption), not a workaround for the test.

### Excluded-by-config vs. genuinely-equivalent — two different shapes

Step 0's `exclude_re` and grant.rs's `125:13` are NOT the same kind of
"can't be killed": `exclude_re` mutants (the two `Debug` impls) are never
even *generated*, a deliberate choice that a human could reverse by editing
config. `125:13` IS generated, IS a real mutant cargo-mutants produced, and
is *provably* impossible to kill by any test — the two source expressions
it toggles between are mathematically identical. Nothing to configure away;
nothing to test around. Recorded here, not excluded, so the ledger's
`missed` count for this crate reads `1` honestly rather than `0` by
definition.

### The proof

| | run id | generated | caught | missed | unviable | timeout |
|---|---|---|---|---|---|---|
| before | `20260817-084951Z-74785-000000` | 287 | 179 | 53 | 55 | 0 |
| after | `20260817-091045Z-21933-000000` | 287 | 231 | **1** | 55 | 0 |

`caught` rose by exactly 52 (missed's drop from 53 to 1); `unviable`
unchanged; `timeout` stayed 0. The one remaining violation is exactly
`grant.rs:125:13: replace << with >>` — the documented equivalent, targeted
by no test on purpose. Spot-checked the hardest-to-kill set
(`revoke_session_capabilities`'s five internal mutations,
`issue_from_template`, `find_session_template`,
`instantiate_session_capabilities`) present by name in the after run's
`mutants.out/caught.txt`; the aggregate count accounts for the rest.

## `proxenos-credentials` — CLOSED

Package sweep (`mutants-crate-parallel`, `--jobs 4`, run
`20260817-091956Z-58096-000000`, 144.40s): 174 generated, **95 caught, 36
missed**, 43 unviable, 0 timeout.

### The 36, by file

- **`broker.rs` (12)** — `acquire_lock`/`sweep_lock` are `pub(crate)`
  (invisible to the integration-test crate boundary) and `use_denied_reason`/
  `map_capability_error` are fully private — all four needed a direct in-src
  test, the only legal destination for a private-fn-only survivor.
  `acquire_lock` had no test proving repeated calls with the SAME id return
  the SAME `Arc` rather than a fresh mutex each time. `sweep_lock` had no
  test at all — neither its uncontended-removal path nor its contended-skip
  path (the `==`→`!=` on the strong-count check). `use_denied_reason` and
  `map_capability_error` each had zero direct coverage of their match arms
  (every existing test observes the broker's outer error variant, never
  these two formatting helpers). `backend_kind` and `Debug for BrokerImpl`
  had no test of their own — `Debug`'s matters because it must name the
  backend kind while never leaking a stored secret, which the new test
  asserts explicitly. `get_handle` (the `Broker` trait method, not the
  store-level one) was never called directly by any existing test — every
  other test reaches handle state via the store or `issue_handle`'s own
  return value. `issue_handle`'s `expires_at` computation (`710:13`, `+`→`-`)
  was untested at the one input that can distinguish addition from
  subtraction of a `Duration`: every existing TTL was a whole number of
  seconds, whose nanosecond component is zero regardless of sign; the new
  test uses a 1.5s TTL to cross that boundary.
- **`store.rs` (11)** — `Debug for CredentialStore` had no test. `ctx_uuid`'s
  7 match arms + 2 whole-body stubs are reachable only via a stored UUID
  column that fails `Uuid::parse_str` — and `credential_id`,
  `authorizing_capability`, `granted_to_session`, `granted_by_session` (on
  handles) and `owner_user` (on credentials) all carry a real SQLite
  `FOREIGN KEY`, so an ordinary write can never produce that state with FK
  enforcement on. Same shape as capabilities' `ctx_msg` finding: FK
  enforcement OFF on a dedicated connection is the honest model of the only
  way such a row could exist (a tool reaching around the app, or file-level
  corruption), not a workaround for the test. `credentials.id`,
  `credential_handles.id`, and `granted_to_task` carry no FK and corrupt
  directly — no bypass needed for those three cases.
- **`backend/keyring.rs` (11, 3 UNREACHABLE ON THE DEFAULT SWEEP)** —
  `with_service`, `service`, `account_for`, `Debug`, and `kind` had no direct
  test (the file had no `#[cfg(test)]` block before M5); each needed only a
  direct call, no OS keychain involved. `put` and `delete` (3 mutations
  across the two) are NOT gaps: both are exercised exclusively by the
  pre-existing `tests/integration/keyring_smoke.rs`'s round-trip tests,
  which are `#[ignore]`-gated by design (they touch the real OS keychain —
  macOS Keychain / Linux Secret Service) and never run under the default
  `cargo nextest run`. Confirmed `keyring_smoke.rs` predates M5 (untouched by
  this pass, not in the diff) and its four `#[ignore]` tests do cover
  `put`/`get`/`delete` end to end.
- **`backend/memory.rs` (1)** — `Debug for MemoryBackend` had no test
  asserting its entry-count field actually changes after a write (only that
  it contains the type name).
- **`resolver.rs` (1)** — `Debug for CredentialResolver` had no test; the new
  one also asserts the cached secret's bytes never appear in the formatted
  output, same discipline as the broker's Debug test.

### A third "can't kill it here" reason: ignore-gated, not platform-cfg'd

Credentials adds a reason distinct from both platform-cfg'd (wrong HOST) and
doctest-only (wrong TEST KIND, since nextest skips doctests): `put`/`delete`
on `KeyringBackend` are wrong RUN MODE. Real tests exist, exercise exactly
these lines, and would kill these three mutants — they are `#[ignore]`-gated
because they touch a live OS keychain, and the default sweep, like the
default `cargo nextest run`, never passes `--ignored`. Not equivalent, not
noise, not untestable — just outside what an unattended sweep on this host
runs. Left as `missed` rather than folded into `.cargo/mutants.toml`'s
`exclude_re`, since excluding would also suppress mutation coverage on a
devbox that DOES run with `--ignored` against a real keychain; recorded here
instead so the ledger stays honest.

### The proof

| | run id | generated | caught | missed | unviable | timeout |
|---|---|---|---|---|---|---|
| before | `20260817-091956Z-58096-000000` | 174 | 95 | 36 | 43 | 0 |
| after | `20260817-093700Z-84639-000000` | 174 | 128 | **3** | 43 | 0 |

`caught` rose by exactly 33 (missed's drop from 36 to 3); `unviable` and
`timeout` unchanged. The three remaining violations are exactly
`keyring.rs:116:9` (`put`, both stub variants) and `keyring.rs:165:9`
(`delete`) — the ignore-gated real-keychain survivors documented above, no
others.

> **What the uncovered lines were actually hiding** (added by the
> repo-correctness hardening effort, finding M2b). This ledger recorded the
> *coverage* consequence of the `#[ignore]` gate correctly and then stopped
> there. The uncovered `put` in fact carried a live defect: `account_for` was
> unconditional, so `Broker::rotate` — which passes back the reference `put`
> itself returned — wrote to `cred-cred-<uuid>` while every reader kept
> resolving the original account with the OLD bytes. The lesson generalises:
> "these lines are only reachable in a run mode we do not run" is a statement
> about the sweep, never a statement that the lines are correct. The fix makes
> the derivation idempotent inside the backend and adds a PURE, default-gate
> guard (`account_for_is_idempotent_so_a_rotate_reuses_the_enrolled_account`)
> so this class cannot hide behind the run-mode gap again. The three survivors
> above are unchanged.

## `proxenos-kernel` — CLOSED (2026-08-17; 213 killed, 9 classified)

### The instrument-blocking hang (fixed, committed)

The first package sweep (`mutants-crate-parallel --jobs 4`) came back
`instrument_error`/`mutant_timeout`, not a survivor verdict — 15 of 354
mutants timed out (`caught=86, missed=222, timeout=15, unviable=31`). Per
the evidence rules, a timeout poisons the WHOLE run's verdict; no mutant in
this crate could be measured until every timeout was eliminated. All 15
localized to `dispatch/{mod,capabilities,grants,mesh,shared}.rs` — every one
a mutation replacing a handler body with `Ok(())`, deleting a `!` on a gate
check, or stubbing `send_error`/`require_session_grant`/`require_grant_read`
— i.e. every one is "the handler silently stops writing a response frame."
Traced the mechanism: `crates/proxenos-kernel/tests/integration/handshake.rs`
drives the kernel over a real `Connection` (UDS) and reads responses via a
raw `conn.recv().await.unwrap().unwrap()` with no bound. `Connection::recv`
(`proxenos-ipc`) has no internal timeout of its own. When a mutated handler
never calls `conn.send(...)`, the peer's `recv()` blocks forever — not a
slow-but-finite test, a genuine unbounded hang that no amount of raising
cargo-mutants' per-mutant timeout budget would resolve (it would only take
longer to reach the same timeout verdict).

Fix: wrapped all 38 occurrences of `conn.recv().await.unwrap().unwrap();` in
`handshake.rs` (the only file with this pattern; `grant_ledger.rs` and
`recipe_launch.rs` don't use it) in a bounded
`tokio::time::timeout(Duration::from_secs(5), conn.recv())`. Purely
mechanical and uniform — every occurrence used the identical tail, so this
is a single `replace_all`, not 38 individual judgment calls. Test-file-only,
strengthens nothing away: on correct code every response arrives in
milliseconds (confirmed: `cargo nextest run -p proxenos-kernel` — 53 tests,
0.741s total, all under the 5s bound), and on a hang-inducing mutation the
test now fails fast and deterministically instead of blocking until an
external timeout kills the whole sweep. Re-ran the package sweep after the
fix: `caught` rose from 86 to 101 (exactly the 15 that were timing out),
`timeout` dropped to 0, verdict is now a valid `violated` — confirming the
fix's effect was precisely scoped, nothing else moved. This is the crate's
now-valid "before" baseline: run `20260817-100207Z-38853-000000` — 354
generated, 101 caught, **222 missed**, 31 unviable, 0 timeout.

### Why kernel is not being closed tonight

Paged the full 222-item violation list. Roughly 180 of them are not
edge-case gaps in already-tested code (the shape grants/capabilities/
credentials all were) — they are **whole handler functions with zero
existing test exercise**, concentrated in seven dispatch modules that no
integration test touches at all:

- `dispatch/credentials.rs` (~44) — enroll/list/get/rotate/revoke credential,
  issue/revoke handle, and an 18-arm error-code mapping match, all untested.
- `dispatch/pools.rs` (~36) — register/remove/list/get backend, list/get
  pool, calibrate, class-override get/set, all untested.
- `dispatch/recipes.rs` (~24) — register/remove/list/get/launch recipe,
  network-policy read, all untested.
- `dispatch/sandbox.rs` (~30) — create/destroy/signal/exec/attach/list/get
  sandbox, network-event listing, all untested.
- `dispatch/routing.rs` (~15) — dry-run, alias set/remove/list/get, all
  untested.
- `dispatch/jobs.rs` (~6) — async job submit/status/list, untested.
- `dispatch/capabilities.rs` (~20 of its total) — get/issue/attenuate
  capability handlers untested (list/revoke were already covered).

Only a thin slice of the kernel's dispatch surface — ping, identity,
session lifecycle, local QueryAudit, peer-audit (tag 96), fleet-view (tag
97), mesh-status (tag 98), installed-grants (tag 99), and the recipe-launch
flow — has any integration coverage at all (`handshake.rs`,
`grant_ledger.rs`, `recipe_launch.rs`). This was not visible from the
crate's mutant COUNT alone (355, in the kickoff's original inventory,
looked comparable to mesh-cert's per-binary slices) — it only became visible
after paging every violation and grouping by file.

Several of the untested checks are owner-scoping security boundaries
(`c.owner_user == user_id` guards repeated across capabilities/credentials/
sandbox handlers) — exactly the kind of code that needs carefully-designed,
correctly-reasoned tests, not a mechanical "assert whatever it currently
does" pass done at volume under time pressure. Writing real IPC-level
coverage for seven previously-untested subsystems — happy path, gate-denial
path, and error-mapping path per handler, each requiring a live `Kernel` +
`Connection` harness the way `handshake.rs`'s does — is a multi-day
engineering effort scoped correctly, not an overnight mutation-hardening
pass. Per the kickoff's own instruction ("I would much rather find two
crates properly done... than five crates half-done or a tree I have to
untangle"), and per the plan-template convention for non-trivial scope
changes, this needs a proposed plan and the founder's sign-off before a
large volume of new security-relevant test code lands unsupervised — not a
unilateral overnight decision. Stopping here rather than either rushing 180
tests or leaving the timeout-fix uncommitted.

### The proof (partial — instrument fix only, no survivors killed yet)

| | run id | generated | caught | missed | unviable | timeout |
|---|---|---|---|---|---|---|
| first sweep (invalid) | `20260817-094413Z-2288-000000` | 354 | 86 | 222 | 31 | 15 (instrument_error) |
| after timeout fix (valid baseline) | `20260817-100207Z-38853-000000` | 354 | 101 | **222** | 31 | 0 |

`caught` rose by exactly 15 (the timeout count dropping to 0); `missed`
unchanged at 222, confirming the fix touched only the previously-unmeasurable
mutants and nothing else. No evidence sweep has been run against a fixed
`missed` count — that's the next crate session's first step, once the scope
above has a plan.

### Part A — the 31 edge-case survivors in already-tested files (closed 2026-08-17)

The kernel-dispatch kickoff's warm-up half: survivors in files that already
had real coverage (`grant_ledger.rs`, `grant_plane.rs`, `jobs.rs`,
`sandbox_create.rs`, `recipe_launch.rs`, `dispatch/mod.rs`,
`dispatch/shared.rs`). **23 killed, 5 classified, 3 deferred** into the
Part B modules that own their machinery. File-scoped evidence (one combined
`mutants-file` sweep over the seven files, brace-glob):

| | run id | generated | caught | missed | unviable | timeout |
|---|---|---|---|---|---|---|
| baseline (these files' slice of the package sweep) | `20260817-100207Z-38853-000000` | — | — | 31 | — | 0 |
| after Part A | `20260817-180846Z-14891-000000` | 124 | 97 | **8** | 19 | 0 |

`caught` = 97 against the baseline's 74 for the same slice (124 − 31 − 19):
+23, exactly the kill count; `timeout` 0; `unviable` unchanged.

**Classified (5)** — all flavors of the established
genuinely-unkillable-equivalent / platform-cfg'd shapes:

- `dispatch/mod.rs:262` guard `seat.id == user.id` → `true` —
  equivalent-through-current-callers. The guarded state (`seat_user()`
  answering a sole user ≠ the connecting user) is unreachable through
  dispatch: by the re-read, `get_or_create_local_user` has put the
  connecting user IN the table, so the sole row is that user or the table
  is ambiguous (`None`). The existing
  `the_handshake_latches_the_grant_plane_subject` comment records the same
  fact ("the different-user branch cannot be reached through a real
  listener"); the guard is defence in depth, and its `→ false` twin IS
  caught (the latch stops latching).
- `dispatch/shared.rs:63` `>` → `>=` — boundary-instant equivalent: differs
  only when a capability's `expires_at` equals the sampled
  `OffsetDateTime::now_utc()` to the nanosecond; dispatch has no clock
  seam. The `→ <` and `→ ==` siblings are killed by the new
  expired-grant/future-expiry pair.
- `recipe_launch.rs:282` `==` → `!=` (the `supplied` closure) —
  platform-cfg'd: `launch_realization` consults `path_supplied` only on
  Linux/Windows × `NativeVm` (every other cell early-returns `HostBind`),
  so on this host the closure's value is dead. **Killed on the Linux lane
  2026-08-17** (the container dev loop, `proxenos-dev:bookworm`): the
  splice probe first proved the then-current suite could not see it even
  on Linux (spliced `==`→`!=`, all 111 kernel tests green — every launch
  test used `Native`, never `NativeVm`), then
  `native_vm_launch_realizes_workspace_by_supplied_path` was added
  (cfg-gated to linux/windows; NativeVm × workspace, both directions:
  supplied ⇒ `bind` + the supplied host path, unsupplied ⇒ `tmpfs`,
  asserted through the recipe.launched mount records) and
  discriminate-proved in the same lane — clean run green (112 tests),
  spliced run fails exactly that test. Recorded as container `cargo test`
  before/after runs, not panoptest (no registry on that lane). On macOS
  the mutant remains cfg-dead, so this host's package residue stays 9 and
  the evidence pair below is unaffected; the Linux-owned remainder is now
  EMPTY.
- `recipe_launch.rs:505` `<` → `<=` (the ready-wait deadline) —
  boundary-instant equivalent: the two differ only when a poll attempt
  lands exactly ON the deadline instant. Real-clock jitter makes that
  unobservable, and the fully-paused clock that could observe it is
  unavailable here: sqlx registers acquire-timeout timers and tokio's
  paused-clock auto-advance jumps straight to them (`PoolTimedOut`), so
  the give-up test pauses the clock only after the poll loop starts —
  killing the guard→`true` (never-give-up) twin and pinning the
  151-attempt arithmetic, but leaving the exact-instant comparison
  undecidable by construction.
- `sandbox_create.rs:44` delete arm `Native | Wasm` in `tier_of` —
  genuinely-equivalent: the arm is shadowed by the `_ =>
  IsolationTier::Container` wildcard; deleting it changes no output for
  any input. (The arm exists for readability; the wildcard exists because
  `SandboxKindRequest` is `#[non_exhaustive]`.)

**Deferred (3)** — killable, but their machinery belongs to Part B modules:

- `dispatch/shared.rs:143` `check_supplied_capability` → `Ok(None)` —
  unreachable from `handshake.rs`'s surface (nothing currently covered
  supplies a capability id); dies with the credentials module's first
  gated happy path.
- `sandbox_create.rs:134` owner-guard → `true` — the cross-user
  supplied-capability opacity on the create path; needs the sandbox
  module's cross-user fixture.
- `sandbox_create.rs:258` delete `!` — the non-egress
  `network_policy_capability_id` refusal; needs `handle_sandbox_create`.

**A finding, not a fix — `proxenos-audit` doc-vs-impl drift on
`since_sequence`.** `AuditQuery.since_sequence`'s doc comment
(`crates/proxenos-audit/src/lib.rs:111`) promises strictly-greater
(`sequence > since_sequence`); the SQLite impl filtered `sequence >= ?`
(`sqlite.rs:161`) and the store's own test pinned the INCLUSIVE semantics
(`query_filter_by_since_sequence_and_limit` expected `entries[0].sequence ==
3` for `since_sequence: Some(3)`). Surfaced by the new dispatch filter test,
which queries from `min_seq + 1` so it discriminates the field-deletion mutant
under either reading. Left un-fixed under the M5 no-src-changes rule.

> **RETRACTED, 2026-08-19 (repo-correctness hardening, R10b).** This note
> concluded "behaviour is self-consistent and shipped as inclusive; the doc
> comment is the drifted artifact", and recommended fixing the DOC. That
> conclusion was wrong, because this note examined only the store and its own
> test — not the two cursor consumers. `app/src-tauri/src/audit.rs:44-46`
> (`query_all_of_kind`) and `app/src/lib/panes/PoolsPane.svelte:122-127`
> (`pollFeed`) both advance to the LAST sequence received and re-query, i.e.
> both are written to the EXCLUSIVE contract; `route_decisions_recent`'s own
> doc (`audit.rs:54`) states it a third time. Under the inclusive SQL every
> poll re-delivered the cursor entry, and `PoolsPane.svelte:485` renders the
> feed through a KEYED `{#each feed as d (d.sequence)}` — Svelte 5.56.8 throws
> `each_key_duplicate` on both branches (not dev-gated), and the app declares
> no `svelte:boundary` anywhere. So the inclusive reading was not a harmless
> doc drift: it was a hard, deterministic crash of the Pools pane on the second
> poll against any daemon with `route.decided` history. The SQL is now `>` and
> `query_filter_by_since_sequence_and_limit` was flipped to match, with a new
> `paging_by_the_last_sequence_never_re_delivers_a_row` pinning the consumers'
> actual loop. The lesson worth keeping: "self-consistent" was established over
> the store plus its own test, and the contract's real users were two crates
> away.

Part A also landed two pieces of shared infrastructure the Part B modules
build on: every new test reads responses through a bounded (5 s) recv — a
handler-body mutant that stops responding must fail fast, never hang the
sweep (the 82d6946 lesson, made a day-one rule) — and `tokio`'s dev-only
`test-util` feature (paused-clock tests; see the ready-wait note above).

### Part B / dispatch-credentials — closed (43 baseline survivors: 41 killed, 2 classified)

The first zero-coverage dispatch module, and the harness decision it forced
(the kickoff's "make it explicitly in your first commit"): **one shared
harness** — `handshake.rs`'s `Harness` and its wire helpers went
`pub(crate)` and every new module drives the same live kernel over the same
UDS listener (`tests/integration/credentials.rs` is the first consumer).
The kickoff's fallback of a small dedicated harness for `capabilities.rs`
is dropped as strictly-more-drift now that the shared one is importable. A
`seed_user_b` helper (the `capabilities_e2e.rs::pre_seed_user_b` raw-SQL
identity trio over the harness's own pool) is the standing cross-user
fixture; rows user B owns are then minted through the REAL engine/broker
under B's ids, never raw-inserted.

New coverage mirrors `credentials_e2e.rs`: the enroll/get/list round-trip,
rotate+revoke of an own credential, handle issuance with the
use-count-limit sentinel (wire `0` = stored `None`, non-zero stored as-is —
the `:422` comparison), handle revocation through the credential-ownership
chain, the DuplicateLabel broker refusal mapped to `bad_request`, and the
ownership-opacity sweep (existing-but-B-owned credential/handle/capability
ids all answer the same `not_found` a nonexistent id does, and A's probes
leave B's rows untouched). In-src: the full `credential_error_wire_code`
table (16 constructible variants pinned) and a field-exact
`credential_to_metadata` projection test.

File-scoped evidence, `dispatch/{credentials.rs,shared.rs}` (shared.rs
re-swept because its deferred `check_supplied_capability -> Ok(None)`
could only die here): run `20260817-182506Z-31311-000000` — 60 generated /
54 caught / **3 missed** / 3 unviable / 0 timeout. The deferral is
confirmed killed; the 3 remaining are `shared.rs:63` `>` → `>=` (classified
under Part A) plus two new classifications:

- `credentials.rs:608` delete arm `BackendError::Other(_)` and
  `credentials.rs:619` delete arm `AuditWrite(_) | Storage(_)` — both
  wildcard-shadowed equivalents: each deleted arm falls through to a
  catch-all producing the identical `(internal, "internal error")` wire
  pair; the only difference is which diagnostic `warn!` line fires
  ("internal credential error" vs "unhandled … variant"), which is not a
  contract any test should pin (unlike `grant_plane.rs`'s second-user
  warning, which IS documented behaviour and got a subscriber-counting
  test in Part A).

### Part B / dispatch-capabilities — closed (23 baseline survivors: all 23 killed)

The first fully-clean module: file-scoped run
`20260817-183443Z-41815-000000` — 32 generated / 30 caught / **0 missed**
/ 2 unviable / 0 timeout. Wire coverage in
`tests/integration/capabilities.rs` (the list scopes incl. the
bogus-scope grammar message that discriminates a `task:`-guard flipped to
`true`; own-vs-B get; attenuate narrowing / widening-refusal /
B-parent-opacity; B-capability revoke answering `not_found` and leaving
B's row live); in-src, the `capability_error_wire_code` table and
`parse_binding_string`'s accepted spellings. The issue/attenuate gate
mutants were finished off by Part A's expiry pair + the happy paths here.

### Part B / dispatch-pools — closed (45 baseline survivors: 44 killed, 1 killed-by-another-crate, discriminate-proved)

The `HarnessSeams` extension lands here (real `SqlitePoolRegistry` /
`SqliteRecipeRegistry` / `SqliteRouteAliasRegistry` by flag — they need the
store pool + audit that exist only inside the constructor — plus
caller-built fakes for the sandbox registry and backend adapters). Pool
fixtures go through the registry's own probe write surface
(`record_backend_probe` + `upsert_pool_from_probe`) — the "pools are
created only by the probe write surface" invariant holds in fixtures too.

Wire coverage in `tests/integration/pools.rs` (mirrors `pools_e2e.rs`):
the registry-absent `unavailable` arm; gate denials on a read and a manage
door (unknown-cap opacity + a held-but-wrong grant's engine refusal);
backend register/list/get/remove with both parse/absent refusals; the ADR
0012 loopback refusal (env hatch unset, nothing lands in the registry);
pool list/get, the enablement axis flipping routability, the routable
filters, both class-override encoding refusals and the set/clear
round-trip; calibrate driving a kind-matched `FakeAdapter`
(`kind`+`trigger_bench` only — `ensure_loaded`/`trigger_bench` defaults
make the fake smaller than the kickoff planned), the sample recorded
through throughput's only writer with `last_probed_at` stamped, and a pool
on an adapter-less backend kind answering `unavailable` (which
discriminates a flipped kind-equality in the adapter finder). In-src: the
`pool_error_wire_code` + `adapter_error_wire_code` tables and the id
parsers.

File-scoped evidence: run `20260817-184517Z-50995-000000` — 47 generated /
44 caught / **1 missed** / 2 unviable / 0 timeout. The one:

- `pools.rs:205` `allow_nonlocal_backends` → `false` —
  **killed-by-another-crate**, with the classification's two structural
  reasons and a discriminate proof. In-crate, the `OnceLock` caches the
  env read for the process's whole life and edition-2024 `env::set_var`
  is `unsafe` (which the no-unsafe rule keeps out of kernel test code),
  so only the env-unset direction is observable here — the new loopback
  test kills the security-relevant `→ true` (hatch stuck open); `→ false`
  is the hatch stuck CLOSED, whose only clean observer sets the env on a
  child process. The `mutants-one-workspace` probe could not measure it
  (cargo-mutants auto-sets a 20 s per-mutant test timeout from a 1 s
  baseline, and the daemon-spawning e2e suite cannot fit it —
  `InstrumentError(mutant_timeout)`, run `20260817-185126Z-58279-000000`),
  so the proof is the discriminate splice instead: with `-> false`
  hand-spliced, `proxenos-daemon`'s
  `loopback_guard_hatch_admits_nonlocal_backend` (which spawns the daemon
  with `PROXENOS_ALLOW_NONLOCAL_BACKENDS=1`) FAILS — run
  `20260817-185443Z-63912-000000`, `discriminate` MET, 1 run / 1 failed.
  Splice reverted; the cross-crate pin is proved to fire.

The mid-point full package sweep after pools (run
`20260817-185839Z-67486-000000`): 354 generated / 234 caught / **89
missed** / 31 unviable / 0 timeout — the 89 are exactly the four unswept
modules (sandbox 35 · recipes 26 · routing 13 · jobs 6) plus the 8
classifications above and the one remaining deferral
(`sandbox_create.rs:258`). A bonus: `sandbox_create.rs:134`'s owner guard
was killed CROSS-MODULE by the credentials opacity test — the shared
supplied-capability gate delegates to it, so "naming B's capability id"
exercised the connection-free twin.

### Part B / dispatch-routing — closed (13 baseline survivors: all 13 killed)

File-scoped run `20260817-191356Z-12090-000000` — 14 generated / 13
caught / **0 missed** / 1 unviable / 0 timeout. Wire coverage in
`tests/integration/routing.rs`: the registries-absent arm; the alias CRUD
round-trip with the idempotent `existed` and an empty-name validation
refusal through the route-error mapper; the three dry-run outcomes over a
probe-seeded routable pool (Decided / NoEligible under an over-sized
`min_context` — which discriminates the dropped-constraint mutation — /
Unresolved) plus alias resolution; and the byzantion/4.2 fleet-merge
branch nothing else in the repo exercised — a NON-empty `FleetView` with
`route_merge: true` makes a peer-only model routable and the decision
carries `remote_device_uuid` attribution.

### Part B / dispatch-recipes + dispatch-jobs — closed (26 + 6 baseline survivors: all 32 killed)

One combined file-scoped sweep (`dispatch/{recipes.rs,jobs.rs}`): run
`20260817-192917Z-28441-000000` — 34 generated / 32 caught / **0 missed**
/ 2 unviable / 0 timeout. An instructive first-round miss on the way: the
first sweep (run `20260817-192239Z-19601-000000`) left both recipe gate
wrappers' `→ Ok(true)` alive, because the module's only denial test went
through the LAUNCH door — whose gate is `check_supplied_capability_value`
directly, bypassing `gate_recipe_read`/`gate_recipe_manage`. An
always-authorized wrapper needs a denial through a wrapped door; the fix
adds unknown-capability denials on a read (ListRecipes) and a manage
(RegisterRecipe) door.

Recipes (`tests/integration/recipe_dispatch.rs`, mirrors `recipes_e2e.rs`;
`recipe_launch.rs`'s fake registry + fixtures went `pub(crate)` for
reuse): registry-absent arm; both gate denials; register/get/list/remove
with the duplicate-name conflict riding the recipe-error mapper and both
parse/absent refusals; the tag-60 network-policy preview returning the
recipe's own policy; the sync launch door (tag 84) against the fake with
the full pre-issue triple asserted and an opaque gate denial. In-src: the
`recipe_error_wire_code` + `recipe_launch_error_wire_code` tables (the
launch table pins the delegating arms and the setup-failure Display).

Jobs (`tests/integration/jobs.rs`, mirrors `jobs_e2e.rs`): the tag-92
submit round-trip — job completes, the payload decodes as the SYNC door's
response, the snapshot carries every field; gate-at-execution — an
unknown recipe fails INSIDE the job with the sync door's exact wire pair;
`job_list` in submission order; the tag-93 calibrate submit failing like
the sync door (`unavailable` on a registry-less kernel); the
missing-embedded-request refusal and both status-read refusals. The
kickoff's 256-job-cap instruction was dropped: no such mutant exists in
the baseline missed list (a kickoff correction, noted at planning time).

### Part B / dispatch-sandbox (+ the create-core deferral) — closed (35 + 1 baseline survivors: 34 killed, 2 classified)

The last module. `FakeSandboxRegistry` grew the six lifecycle arms the
launch tests never drove (`get`/`list`/`destroy`/`signal` backed by a
planted-sandbox store, canned limit-honoring `list_recent_network_events`,
`insert_sandbox` as the cross-user fixture — a `CapabilityCheckPass`
cannot be constructed outside the engine, so B's sandbox cannot arrive
through `create`), and `attach_in` became a MODELED transport failure
(`FeatureUnsupported`) instead of `unimplemented!` — the relay success
path stays unbuildable by design.

Wire coverage (`tests/integration/sandbox.rs`, mirrors `sandbox_e2e.rs`):
the all-doors registry-absent sweep (create's entry carries a REAL
lifecycle capability — authorization runs BEFORE the availability guard,
so an unauthorized caller never learns whether the host has a backend);
the create happy path + the `sandbox_create.rs:258` non-egress
np-capability refusal pair (the last deferral, now killed) + both decode
refusals; get/list/destroy/signal/exec on an OWN sandbox with field-exact
summaries and the signal grammar; ownership opacity on all five lifecycle
doors for B's EXISTING sandbox (nothing destroyed/signalled, B's box
absent from A's list); the attach refusal ladder (parse, empty argv,
opacity, the modeled `attach_in` failure) each answering BEFORE any mode
switch — pinned by a follow-up ping still dispatching; the network-events
rendering incl. the NULL→empty conventions and the limit sentinel (0 =
server cap; an explicit 1 truncates — the first sweep left the sentinel
comparison alive because the fake ignored `limit`; it now honors it).
In-src: the `sandbox_error_wire_code` (7 constructible arms) +
`create_refusal_wire_code` (all 5) tables, `signal_from_str`,
`parse_sandbox_id`.

File-scoped evidence, `{dispatch/sandbox.rs,sandbox_create.rs}`: first
sweep `20260817-194712Z-48079-000000` = 49 / 39 / 3 missed (the limit
sentinel above); after the fake honors `limit`, run
`20260817-195355Z-57757-000000` — 49 generated / 40 caught / **2 missed**
/ 7 unviable / 0 timeout. The 2 are both already-classified:
`sandbox_create.rs:44` (wildcard-shadowed `tier_of` arm, Part A) and
`dispatch/sandbox.rs:747` `run_attach_relay` — the anticipated
**success-path-unreachable-without-crate-external-plumbing** entry:
reaching the relay body requires `registry.attach_in` to return
`Ok(AttachSession)`, and `AttachSession::new` + its fields are
`pub(crate)` to `proxenos-sandbox` (`attach.rs:81-100`); no fake in this
crate's test binary can construct one. Killing it would need test-only
plumbing added to `proxenos-sandbox` itself — out of scope per the
kickoff; the PTY relay's behavioral coverage lives in the daemon's live
attach e2e.

**Correction (2026-12-10, owed/release-readiness/t13/151):** the relay's
success body is no longer unreachable from this crate. The unit pin
`dispatch::sandbox::tests::attach_relay_reads_output_while_input_waits`
builds an `AttachSession` through a real `LiveControlChannel`'s public
`start_attach` and runs `run_attach_relay` to the program's exit. No
mutation sweep has been re-run, so the classification above still names
the survivor as it stood on 2026-08-17.

### The proof — the full before/after pair

| | run id | generated | caught | missed | unviable | timeout |
|---|---|---|---|---|---|---|
| baseline (post-hang-fix) | `20260817-100207Z-38853-000000` | 354 | 101 | 222 | 31 | 0 |
| close | `20260817-195932Z-64830-000000` | 354 | **314** | **9** | 31 | 0 |

Identical suite (`mutants-crate-parallel`, jobs 4), identical
`.cargo/mutants.toml`, no `--iterate`. `caught` rose by exactly 213 —
every killable survivor; `unviable` and `timeout` unchanged. The 9
remaining missed are byte-for-byte the 9 classifications recorded in the
subsections above: `mod.rs:262` (unreachable defensive state),
`shared.rs:63` `>=` and `recipe_launch.rs:505` `<=` (boundary-instant
equivalents), `recipe_launch.rs:282` (platform-cfg'd — the one
Linux-devbox remainder — killed on the Linux container lane 2026-08-17,
see the Part A entry; still cfg-dead on this host, so the local residue
count is unchanged), `sandbox_create.rs:44` and `credentials.rs:608`
/ `:619` (wildcard-shadowed equivalents), `pools.rs:205` `→ false`
(killed-by-another-crate, discriminate-proved), and `sandbox.rs:747`
`run_attach_relay` (success-path unreachable without crate-external
plumbing). The crate's own test count went 53 → **111** across eight
commits, all in the one consolidated integration binary plus in-`src`
blocks.

## proxenos-mesh-cert — CLOSED (2026-08-17; 26 killed, 5 classified)

### Baseline and the four-binary attribution round

First-ever sweep of the crate. Per the mesh-cert kickoff, a 7-reader parallel
architectural survey (cert mint/verify · snapshot/AuthorizedSet · grant
profiles+wire · grant mint/verify · envelope · voucher+subscribe_bind · the
freeze suites+vectors) ran DURING the baseline; every survey claim below was
reconciled against the violation list and re-verified against source. The
four binary-attribution sweeps ran against the same baseline tree (a
deliberate, recorded deviation from the kickoff's "at crate close" placement:
the proptest-exception rule needs all four in hand BEFORE candidates can be
worked, and running them early costs only reading-time wall-clock — the close
still re-measures all five on the final commit). Sweeps at `--jobs 8` are the
operator-approved concurrency experiment (2026-08-17): ~30% faster than
jobs 4 on this host with `timeout` still 0; the close package sweep stays at
jobs 4 so the evidence pair's parameters match the baseline's exactly.

| sweep | filter | run id | jobs | duration | caught | missed |
|---|---|---|---|---|---|---|
| package (baseline) | — | `20260817-203252Z-14385-000000` | 4 | 856s | 455 | **31** |
| lib (169 tests) | `kind(lib)` | `20260817-204735Z-90561-000000` | 4 | 856s | 437 | 49 |
| format_freeze_table (31) | `binary(format_freeze_table)` | `20260817-210225Z-60911-000000` | 8 | 600s | 342 | 144 |
| format_freeze_proptest (12) | `binary(format_freeze_proptest)` | `20260817-211259Z-3750-000000` | 8 | 669s | 124 | 362 |
| grant_vector_reference (9) | `binary(grant_vector_reference)` | `20260817-212428Z-38913-000000` | 8 | 599s | **0** | 486 |

534 generated / 48 unviable / 0 timeout on every row. The attribution is
exactly additive: the lib binary kills 437 of the package's 455, the freeze
table kills the other 18 (computed by artifact-file set math, never paged),
and the proptest and vector binaries contribute ZERO unique kills. The
vector-reference null is by design and now measured: its own
`the_reference_imports_neither_prost_nor_project_code` test pins that it
imports no project code, so it can never kill a src mutant — it is a corpus/
conformance guard, not a mutant killer. **The proptest-exception candidate
set (package-caught ∧ lib-missed ∧ table-missed ∧ vector-missed) is EMPTY**:
all 18 integration-only kills intersect table-missed as ∅, so every mutant
the random binary can kill already has a deterministic killer. No
`format_freeze_table` conversion rows are needed.

The 18 table-only kills, for the record (the lib-blind families): the two
scalar-rule functions (6 mutants — pinned solely by the exhaustive UCD
fixture test), const-expression arithmetic in `envelope.rs`
`*_VALIDITY/TTL_SECS` and `grant.rs` ceilings (7 — the `N * DAY` shape grants
hit in M4, pinned by the freeze table's constant tests), the external cert
builder's accepting-direction gates (2), `SubscribeBindError::reason` strings
(2), and `VerifiedGrantRecord::not_before_unix -> 1` (1, pinned by the golden
vector's `valid_at` knife-edge).

### The 31, by disposition

**Kill (26)** — every fix is an in-src `#[cfg(test)]` addition; no new test
binary, no vector regeneration:

- `lib.rs:1695`/`:1698` (`<`→`<=` in `verify_cert`) — both validity bounds
  are documented INCLUSIVE but no test verifies AT `now == not_before` or
  `now == not_after`; extend `validity_window_is_enforced_both_ends` with the
  two at-boundary accepts.
- `lib.rs:2028` (`AuthorizedSet::is_empty`→`true`) — no test anywhere asserts
  the non-empty direction; one `assert!(!set.is_empty())` beside the existing
  `len() == 2`.
- `grant.rs:141`/`:262` (`format_version`→`1` on both profile accessors) —
  equivalent-through-current-callers (class 1): every PRODUCTION profile is
  v1, and the resolver tests compare profiles by derived `PartialEq` (field
  reads), so the accessor is never observed on a v2 profile; a direct
  accessor assert on the synthetic v2 profiles the tests already build
  discriminates it.
- `grant.rs:920` (`>`→`>=` in `check_record_shape`) — the validity-window
  ceiling is the ONE ceiling missing the crate's own both-edges convention
  (records `:4008` and binding `:4064` have it); add window ==
  `GRANT_MAX_VALIDITY_SECS` legal at mint AND verify, +1 refused at verify
  via the raw-signed mirror.
- `grant.rs:1257` (`<`→`==`/`<=`) and `:1263` (`<`→`>`) in `walk_grant_wire`
  — the fixed-width bounds checks have no exact-edge or mid-buffer fixtures:
  a 64-bit unknown field ending the buffer (remaining exactly 8), a
  truncated 64-bit body, a 32-bit field mid-buffer, and a truncated 32-bit
  body, all as direct `scan_canonical_grant_wire` calls.
- `grant.rs:1856`–`:1897` (15 accessor stubs on `CurrentGrantRecord`) — only
  `binding()`/`human_in_loop()`/`profile()` were ever read; extend
  `mint_and_verify_round_trips_every_class` to assert the full `current.*`
  surface with distinctive values, plus a `Some(5)` use-count record.
- `grant.rs:2158` (`>`→`>=` in `verify_grant_set_with_profiles`) — the
  verify-side seq ceiling: the mint test proves seq == `GRANT_SET_MAX_SEQ`
  legal but drops the set unverified; capture it and `verify_grant_set` it.
- `voucher.rs:457` (`VerifiedVoucher::tier`→`1`) — equivalent through the
  verifier (class 1): `verify_voucher` refuses `tier != VOUCHER_TIER_PREMIUM`,
  so every verifier-produced value carries tier 1 and the constant stub is
  unobservable through the public API; a direct in-src construction with
  tier 7 discriminates it.

**Classify (5)**:

- `grant.rs:237` ×3 (`<`→`==`/`>`/`<=`) and `:239` (`<`→`>`) — a NEW
  classification flavor: **compile-time-guard mutants**. These are the loop
  bounds of the `const _: ()` duplicate-class assertion over
  `MINT_CURRENT_GRANT_PROFILES` (:235–248). All four mutations leave the
  assertion PASSING on the correct production table (`==`/`>` make the loops
  no-ops; `<=` runs one extra outer iteration whose inner loop body is
  unreachable at `i == len`, so nothing is indexed out of bounds). The
  guard's only observable effect is refusing a hypothetical future WRONG
  table at compile time, and no runtime test can execute a `const` block's
  control flow — unkillable by any test, by construction. The property
  itself remains enforced twice: at compile time for the production table by
  this guard, and at runtime for synthetic tables by the resolver's
  ambiguity refusal (`two_mint_current_profiles_for_one_class_refuse_the_mint`).
- `grant.rs:1170` (`|`→`^` in `walk_grant_wire`) — genuinely equivalent
  (class 2, the `1<<0`→`1>>0` shape): `key = (u64::from(tag) << 3) |
  wire_type` where `decode_key` admits only `wire_type <= 5`, so the two
  operands never share a set bit and `x | y == x ^ y` identically for every
  reachable input. Verified by hand, not by probe.

### Beyond-instrument hardening (survey findings outside the mutant set)

cargo-mutants swaps `!=`↔`==` and permutes the four orderings, but never
crosses an equality into an ordering — several survey findings are
refusal-strength gaps whose regression shape the generator cannot express.
Recorded here so they don't vanish; the contract-relevant ones ship as
deterministic rows with the family work (hand-splice `discriminate` proof
where marked ✱):

1. ✱ `voucher.rs` verify has no `tier = 0` case (the proto3-default value —
   a billing-adjacent refusal resting on a single `!=`) and no raw
   `format_version = 0` case; both become `verify_refusal_matrix` rows.
2. ✱ `subscribe_bind.rs` — every bad-root fixture is SHORTER than 65 bytes;
   an over-length (97-byte) root row lands in-src and as the freeze table's
   fifth refusal-table row.
3. `grant.rs` verify doors (record, set, set-signing-bytes) have no
   compressed-SEC1 (33-byte) authority-key fixture → `BadAuthorityKey`.
4. Record-assemble's version-only mismatch (`:1636`, class matches / version
   differs) has no refusing-direction arm → extend the stale-signer test.
5. Voucher verify-side zero/inverted validity window (reached via
   `check_voucher_shape` from verify) — matrix rows via `sign_raw_voucher`.
6. Duplicate-grant-id multiplicity: every existing case has exactly one
   duplicated pair; add two distinct dup ids + a triplicate.
7. `external_cert_signing_bytes`'s weak-capability-key gate has no
   refusing-direction test (`lib.rs:1421` dies today only via the accepting
   direction) → drive `weak_capability_slots()` through the external seam.
8. kind(lib)-blindness pins (attribution hygiene, not new coverage): in-src
   STRONGBOX accept arm, in-src scalar-rule spot cases.
9. Recorded-only, no test: the `with_capacity` arithmetic sites
   (`envelope.rs:294` and kin) are capacity-hint equivalents;
   `relay_url_canonical`'s missing-host arm is unreachable for https (the
   url crate refuses an empty host on special schemes); envelope's
   verify-side `check_shape` arms and clause-precedence, snapshot
   `BadPayload`-by-name tightening, and the verify-side same-URL relay
   posture are diagnostic-grade deferrals. The relay password-only-userinfo
   row (making an incidental `||` kill intentional) ships with the lib
   family as the one exception.

### The close — evidence pair and the post-hardening attribution round

Executed as planned, three family commits (lib.rs `c24d1c2`, grant.rs
`4c06918`, voucher+subscribe_bind `87f8655` — the last carrying both
splice-proof run ids), full `scripts/gate.sh` green before the evidence
round. The pair, identical suite and params (`mutants-crate-parallel`,
`{package: proxenos-mesh-cert, jobs: 4}`), no `--iterate`:

| | run id | generated | caught | missed | unviable | timeout |
|---|---|---|---|---|---|---|
| before | `20260817-203252Z-14385-000000` | 534 | 455 | 31 | 48 | 0 |
| after | `20260817-215147Z-83377-000000` | 534 | 481 | **5** | 48 | 0 |

`caught` rose by exactly 26 (`missed`'s drop); `unviable` and `timeout`
unchanged. The 5 remaining missed are byte-for-byte the 5 classifications
above (`grant.rs:237` ×3, `:239`, `:1170`) — nothing else.

Post-hardening attribution round, same final tree (jobs 8):

| binary | run id | caught | missed | Δ vs baseline round |
|---|---|---|---|---|
| lib | `20260817-220620Z-54823-000000` | 472 | 14 | +35 caught: the 26 kills + 9 formerly table-only mutants now lib-visible via the blindness pins |
| format_freeze_table | `20260817-221651Z-23599-000000` | 342 | 144 | unchanged (the new refusal row targets an ungeneratable shape) |
| format_freeze_proptest | `20260817-222727Z-65843-000000` | 124 | 362 | unchanged |
| grant_vector_reference | `20260817-223836Z-1521-000000` | 0 | 486 | unchanged — the permanent null lane |

Residual proptest-exception candidate set (package-caught ∧ lib-missed ∧
table-missed): **0**, re-verified on the close round. The 9 mutants still
killed only by the freeze table are the const-expression arithmetic on
`envelope.rs`/`grant.rs` validity constants (7) and the two
`SubscribeBindError::reason` strings — each deterministically pinned there
by design (the freeze table IS those contracts' home), so lib-blindness on
them is attribution fact, not a gap. The crate's test count went 214 → 223
run (5 skipped ignored), all inside the existing four binaries.

## Disposition

**The pass-1 list is CLOSED — all five crates.** Grants, capabilities,
credentials, kernel (213 killed / 9 classified, eight per-module commits,
the shared `pub(crate)` harness + `HarnessSeams` as standing
infrastructure), and mesh-cert (26 killed / 5 classified, three per-family
commits, every kill in-src — the crate's dense existing suite meant the
survivor rate was the lowest of the five at 5.8%, and the four-binary
attribution rounds above are the pass's novel data). The per-crate
destination lesson held to the end: the unit of work is one deterministic
test in the file's semantically-owning existing destination — a
`*_table.rs` twin where one exists (grants), the owning integration module
(credentials), new per-module integration files (kernel's dispatch
surface), or the in-`src` `#[cfg(test)]` block (nearly all of mesh-cert).
Re-run the sweep per crate
until `missed` is 0 or the remainder is classified
(platform-cfg'd, killed by another crate, doctest-only pin, equivalent through
every public-API call site and fixed with a direct private-fn test instead,
GENUINELY unkillable by any test (a mathematically-identical mutant — see
grant.rs's `125:13` above; rare, verify by hand before accepting this
classification), or the two config-excluded `Debug` impls above) — never via
`#[mutants::skip]`, which is out of scope: it needs a new dependency, and
`exclude_re` in `.cargo/mutants.toml` is the sanctioned, reviewable-in-one-place
mechanism for anything that should stop being generated at all.

**Two new triage classes this pass surfaced, beyond the M5 kickoff's original
taxonomy — do not conflate them:**

1. **Equivalent-through-current-callers, but killable via a direct test.** A
   survivor whose behavioral difference is masked by an invariant its own
   module already establishes at every real call site (grants'
   `peer_is_member`, `max_by`, `base64_value`). Not noise, not equivalent in
   the absolute sense — a direct unit test of the private function proves the
   mutation is real and observable, just not through the public API. Watch
   for it wherever a private helper's contract is stricter than what its
   callers currently require of it.
2. **Genuinely, permanently equivalent — unkillable by ANY test.**
   Capabilities' `HttpMethod::Get = 1 << 0` vs. its mutant `1 >> 0`: the two
   source expressions evaluate to the identical compile-time constant for
   every possible input, so no test, however written, could ever tell them
   apart. Before reaching for this classification, verify by hand (as done
   here) — it is much rarer than class 1, and claiming it wrongly leaves a
   real gap unfixed. `mutants-one-workspace`-style cross-crate probing does
   not help distinguish the two; only reading the mutated expression's actual
   arithmetic/logic does.

Also watch for the store.rs shape: a `ctx_msg`-style survivor reachable only
through a database state a schema constraint (a `FOREIGN KEY`, a `CHECK`, a
`UNIQUE` index) already prevents via the app's normal write path — killable,
but only by deliberately bypassing that constraint (FK enforcement OFF on a
dedicated connection, or equivalent) to model the "external tool corrupted
the row" scenario the defensive code exists for.
