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
| `proxenos-grants` | swept (M4 pilot); 17 survivors classified below |
| `proxenos-capabilities` | not yet swept |
| `proxenos-credentials` | not yet swept |
| `proxenos-kernel` | not yet swept |
| `proxenos-mesh-cert` | not yet swept |

## `proxenos-grants` — how these were found

Three `panoptest run mutants-file` sweeps over `crates/proxenos-grants/src/`,
package-scoped (cargo-mutants tests the mutated package only by default), on
macOS. Reproduce any of them with:

```
panoptest run mutants-file --param file=crates/proxenos-grants/src/<file>.rs --json
panoptest output <run-id> --stream artifact --path mutants.out/missed.txt
```

Totals: `verify.rs` 88 generated / 6 missed · `lib.rs` 51 / 11 — **17** total.
(`ledger.rs`'s single survivor is no longer generated at all — see "Excluded
by config" below.)

### `verify.rs` — the shared verify path (6)

| Site | Mutation that survives |
|---|---|
| `327:50`, `328:69` | `==` → `!=` in `binding_covers` |
| `328:29` | `&&` → `\|\|` in `binding_covers` |
| `421:14` | match guard `*uuid != local_device_uuid` → `true` in `peer_is_member` |
| `620:19` | `>` → `>=` in `verify` |
| `660:31` | `>` → `>=` in `DenyReason::max_by` |

The `peer_is_member` guard is the most interesting: it is the check that the
snapshot binds *this* process's `device_uuid` to its actual `EndpointId`, and
replacing the guard with `true` — i.e. accepting any UUID — leaves the suite
green. `binding_covers` is the per-class coverage predicate, so an equality
flip there is a widening. Note `620:19` and the `set_freshness` boundary the
table test pins deliberately are **different comparisons**: the direct
`set_freshness` boundary IS pinned (`set_freshness_pins_the_boundary_the_skew_and_their_interaction`),
while `verify`'s own use of the ceiling is not.

### `lib.rs` — the class registry and mint ordering (11)

| Site | Mutation that survives |
|---|---|
| `120:9` ×2 | `GrantClass::as_str` → `""` / `"xyzzy"` |
| `134:13` | delete the `GRANT_CLASS_PRIVILEGED_COMMAND` arm in `from_discriminant` |
| `161:25`, `163:41`, `164:38`, `165:43` | `*` → `+` in `class_max_validity_secs` |
| `242:9`, `243:9` | `\|\|` → `&&` in `mint_compare` |
| `264:31` | match guard `c > p` → `true` in `mint_compare` |
| `264:33` | `>` → `>=` in `mint_compare` |

Two of these touch rules CLAUDE.md calls normative. `as_str` feeds the
append-only `grant_kind_str` discriminants, and no test asserts the strings by
value. `class_max_validity_secs` holds the per-class policy ceilings as
`N * 86400` products — `*` → `+` changes every ceiling and nothing notices,
which is the same shape as the `GATE_REASON_MAX` case 0072 cites. `mint_compare`
is the attenuation partial order, where a `>` → `>=` flip decides whether a
child equal to its parent is admissible.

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

## Disposition

Grants (17 survivors, classified above) is the warm start for the M5 pass-1
mutation-hardening effort. The unit of work is one deterministic test per
surviving row, added to the file's semantically-owning existing test
destination — **not necessarily a `*_table.rs` twin**: that was true for
grants (`binding_table.rs`, `verify_table.rs` exist), but is not a
crate-general rule. Four of the five crates in scope
(`proxenos-capabilities`, `proxenos-credentials`, `proxenos-kernel`,
`proxenos-mesh-cert`) keep unit tests in `#[cfg(test)] mod tests` blocks
inside `src/`, and two (`proxenos-credentials`, `proxenos-kernel`) have no
`*_table.rs` file at all — for those, the deterministic case goes in the
owning integration module or the in-`src` `#[cfg(test)]` block, whichever
owns the mutated behaviour. Re-run the sweep per crate until `missed` is 0 or
the remainder is classified (platform-cfg'd, killed by another crate,
doctest-only pin, or the two config-excluded `Debug` impls above) — never via
`#[mutants::skip]`, which is out of scope: it needs a new dependency, and
`exclude_re` in `.cargo/mutants.toml` is the sanctioned, reviewable-in-one-place
mechanism for anything that should stop being generated at all.

Within grants, the two normative-adjacent gaps (`as_str` discriminants,
`class_max_validity_secs` ceilings) are worth doing first, since both pin
values that other documents cite as fixed.
