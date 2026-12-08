# owed/release-readiness/t9/98 — evidence touched: a change to a test file asks no re-verification of a record that names the file and pins no function in it

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-11-26 — the tooling lane, on the operator's pick (rr-arb177-answered-1), from #880
> and a census of the registered records at origin/main 514da7c3; number assigned by the
> orchestrator

## What `touched` reads

`tools/evidence/evidence.mjs touched` exists for one case: a test that a closed record cites is
changed together with the code it pins, so the claim weakens and CI stays green. It reads each
registered record's close texts at the record's own rev. From them it takes every backticked
`lower_snake` name that is a test function in a `.rs` file at the merge-base. Each such function
is a pin, and a diff hunk inside its span fails the check unless a `Re-verified:` trailer covers
it. Apart from the pins, it prints, as advice, the records whose close texts backtick a path with
a slash that the diff touches.

## What it does not guard

A record can name a test file without naming a test function in it: by path, or by module name.
`touched` then holds no pin of that record in the file. A test added, rewritten, replaced or
deleted there asks no re-verification of that record.
The advisory list prints the naming record only when its close
text backticks the file's path from the repository root, or the path of a directory that holds the
file. A path written with a `:line` suffix does not match, and a module name never does.

## The case

#880 replaced two tests that record T13t had measured. T13t names the module
`nonmember_candidates` and its file, and pins no function in it. On that change `touched`
printed 0 hits. T13t writes the file's path with a `:line` suffix, so it was not in the advisory
list either.

## How wide it is

A census of the two registries at origin/main 514da7c3 read the records the way `touched` does,
with the tool's own parser:

- **Records:** 65. 52 pin at least one test function. 13 pin none: M5.4, M6.0, M7.0, M7.5,
  M8.4, M8.5, T9, T9r, T7g, T9v, T13l, T13q, T9c.
- **Pairs:** 9 records name, between them, 14 test files in which they pin no function. For each
  (record, file) pair below, a change to the file asks no re-verification of that record. Where
  another record pins a function in the same file, a hunk inside that function is still a hit for
  that other record. 11 of the 14 pairs are not in the advisory list either.
- **A floor:** the census classified a name only when it resolved to exactly one test file.
  - It left 54 (record, name) entries unclassified, among them single words, names that match more
    than one file, names that are also a source file or module, and directories.
  - It did not see module names written without backticks, or tests outside Rust.

The 14 pairs, by record and file (in the advisory list: yes or no):

- M4.3: `crates/proxenos-kernel/tests/integration/recipe_dispatch.rs` (no);
  `crates/proxenos-daemon/tests/integration/recipes_cli_e2e.rs` (no)
- M5.1: `crates/proxenos-capabilities/tests/integration/mesh_shape_table.rs` (no);
  `crates/proxenos-capabilities/tests/integration/mesh_shape_proptest.rs` (no)
- M6.4a: `crates/proxenos-grants/tests/integration/verify_table.rs` (no);
  `crates/proxenos-grants/tests/integration/self_seat_table.rs` (no);
  `crates/proxenos-grants/tests/integration/self_seat_proptest.rs` (no)
- T7g: `crates/proxenos-sandbox/tests/integration/exec_wall_clock.rs` (no)
- T13c: `crates/proxenos-sandbox/tests/integration/exec_stop.rs` (no)
- T13f: `crates/proxenos-endpoint/tests/integration/backend_down.rs` (yes)
- T13l: `crates/proxenos-agora/tests/coord/main.rs` (yes)
- T13q: `ee/crates/proxenos-entitlementd/tests/entitlementd.rs` (no)
- T13t: `crates/proxenos-agora/tests/coord/relay_pages.rs` (yes);
  `crates/proxenos-agora/tests/coord/nonmember_candidates.rs` (no)

Until the fix lands, the clerk flags any commit that changes one of these files
(rr-arb177-answered-1). The arbiter added a second tier: a commit that changes a candidate test
file of an unclassified name is reported as a note, which the arbiter answers before that PR's
merge clear. Two unclassified names draw no note: one record's bare `tests/` directory
and a directory of test vectors that holds no Rust file.

## Candidate fixes (none built)

- **A named test file is pinned whole.** A path or a backticked module name that resolves to
  exactly one test file makes that file a pin. Any hunk in it needs a `Re-verified:` trailer, as
  a hunk in a pinned function does. This over-flags a file with many tests, which is the safe
  direction.
- **The advisory list reads what the census reads.** It would take `:line` paths and module names
  too, and a test file in it would fail the check rather than advise.
- **Close texts name functions.** A lint refuses a close text that names a test file and pins no
  function in it, so the record names what it measured. The nine records above would not pass such
  a lint as written.

The fix comes as the tooling lane's next PR, on a plan the arbiter reads first.

## What closes it

The fix's plan, which the arbiter rules before anything is built, sets what closes this item.
