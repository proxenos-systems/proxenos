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
| `proxenos-capabilities` | not yet swept |
| `proxenos-credentials` | not yet swept |
| `proxenos-kernel` | not yet swept |
| `proxenos-mesh-cert` | not yet swept |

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

## Disposition

Grants is closed. Remaining crates in scope — `proxenos-capabilities`,
`proxenos-credentials`, `proxenos-kernel`, `proxenos-mesh-cert` — are not yet
swept under M5. When picked up: the unit of work is one deterministic test per
surviving row, added to the file's semantically-owning existing test
destination — **not necessarily a `*_table.rs` twin**: that was true for
grants (`binding_table.rs`, `verify_table.rs` exist), but is not a
crate-general rule. Four of the five crates in scope (`proxenos-capabilities`,
`proxenos-credentials`, `proxenos-kernel`, `proxenos-mesh-cert`) keep unit
tests in `#[cfg(test)] mod tests` blocks inside `src/`, and two
(`proxenos-credentials`, `proxenos-kernel`) have no `*_table.rs` file at all —
for those, the deterministic case goes in the owning integration module or the
in-`src` `#[cfg(test)]` block, whichever owns the mutated behaviour. Re-run the
sweep per crate until `missed` is 0 or the remainder is classified
(platform-cfg'd, killed by another crate, doctest-only pin, equivalent through
every public-API call site and fixed with a direct private-fn test instead, or
the two config-excluded `Debug` impls above) — never via `#[mutants::skip]`,
which is out of scope: it needs a new dependency, and `exclude_re` in
`.cargo/mutants.toml` is the sanctioned, reviewable-in-one-place mechanism for
anything that should stop being generated at all.

**A new triage class grants surfaced that the M5 kickoff's taxonomy did not
name**: a survivor whose behavioral difference is masked by an invariant its
own module already establishes at every real call site (`peer_is_member`,
`max_by`, `base64_value` above). These are not noise and not equivalent in the
absolute sense — a direct unit test of the private function proves the
mutation is real and observable, just not through the public API. Watch for
the same shape on the remaining four crates: it is likely wherever a private
helper's contract is stricter than what its callers currently require of it.
