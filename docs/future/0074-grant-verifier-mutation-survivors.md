# future/0074 — 18 surviving mutants on the gortyn/1.1 grant surface

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Nothing shipped. These are **test gaps, not defects** — the
> code is correct as written; what is missing is a test that would notice if it
> stopped being. Every line below is a mutation that survived the crate's own
> suite, i.e. a change to shipped behaviour that turns nothing red.
> **First flagged:** M4 (2026-08-16), the first real use of the mutation
> instrument adopted in `future/0072`.
> **Owner:** founder

## How these were found

Three `panoptest run mutants-file` sweeps over `crates/proxenos-grants/src/`,
package-scoped (cargo-mutants tests the mutated package only by default), on
macOS. Reproduce any of them with:

```
panoptest run mutants-file --param file=crates/proxenos-grants/src/<file>.rs --json
panoptest output <run-id> --stream artifact --path mutants.out/missed.txt
```

Totals: `verify.rs` 88 generated / 6 missed · `lib.rs` 51 / 11 ·
`ledger.rs` 8 / 1.

## The survivors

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

### `ledger.rs` (1)

`96:9` — `Debug for MemoryLedger` returning `Ok(Default::default())`. Genuine
noise: `MemoryLedger` is test-support behind `test-memory-ledger`, and pinning a
`Debug` string is not a test worth keeping. Kept in the count for honesty; the
right disposition is a `#[mutants::skip]`, not a test.

## Disposition

Not scheduled. When this is picked up, the unit of work is one table-test case
per surviving row (the `*_table.rs` twins are the reliable killers — proptest
seeds are random and make flaky killers), re-running the sweep per file until
`missed` is 0 or the remainder is classified noise like the `ledger.rs` row.
The two normative-adjacent gaps (`as_str` discriminants,
`class_max_validity_secs` ceilings) are the ones worth doing first, since both
pin values that other documents cite as fixed.
