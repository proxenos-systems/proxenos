# owed/release-readiness/t13/174 — a recipe list-order test failed once in a local gate; the suspected cause is timestamps compared as text

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-18)
> **Filed:** 2026-12-18 — readme-refresh, from a local gate run on PR #968's docs-only fix (macOS); number assigned by the orchestrator
> **Fixed:** PR #1065 (2026-12-24) — shipped crates/proxenos-store/src/lib.rs::time_sort_key; deviation the identity store and one test helper keep the order of the text, rows with exactly the same time keep no fixed order except network events, and that the two gates failed for this reason is likely but not proven; pin proxenos-recipes::recipes_list_in_the_order_of_their_time_not_of_its_text; run 20261224-105937Z-21339-000000 MET 0/1; applies when always

## The gap

One run of the full local gate (macOS, 2026-12-18) failed
`a_pre_rule_mesh_row_still_gets_and_lists` (`crates/proxenos-recipes/tests/registry.rs`): the
listing returned its two recipes in the reverse of the order they were written. The tree under
test differed from the PR's pushed head only in docs, and that head's code had passed the same
gate half an hour earlier and passed CI.

Suspected cause, read from the code, and since measured (Bounds): `list_recipes` sorted
with `ORDER BY created_at` (`crates/proxenos-recipes/src/store.rs`); `created_at` is the
RFC 3339 text that `proxenos_store::format_rfc3339` writes (the test's own row uses the same
form); and the `time` crate's RFC 3339 form drops trailing zeros from the fractional second.
Strings of different lengths do not sort in time order: within one second, `05.1234Z` sorts
after `05.123456Z` although it is the earlier instant. Two rows written close together could
then list in the wrong order.

## Bounds

The text is fixed-width down to the second, so a misorder needs two instants inside the same
second. The same text ordering was used by other listings (`ORDER BY created_at` in the pools,
sandbox and identity stores).

**Seen again on 2026-12-24.** PR #1060's full gate, on a Mac, failed the same test in the same way: the two recipes came back in the reverse order.

**Measured on 2026-12-24,** the prediction written before the run. A new test, `recipes_list_in_the_order_of_their_time_not_of_its_text`, writes two recipes with fixed times and lists them. On main's code before the fix the three pairs in one second with fractions of different lengths came back reversed (`05Z` and `05.9Z`, `05.12Z` and `05.123456Z`, `05.12345Z` and `05.123456Z`). The two control pairs, two fractions of one length and two whole seconds, were right. That this is what happened in the two gates is likely, not proven: neither log shows the times.

## Candidate fix

1. The proof: a deterministic test that writes two rows whose `created_at` values fall in one
   second with fractions of different lengths, then reads the listing. The prediction (the
   wrong order before a fix, the right order after) is written before the run.
2. The same check on every other place a stored timestamp is ordered or compared as text.
3. The fix, chosen after the proof. Two candidates: a fixed-width fraction in
   `format_rfc3339`, or orderings and comparisons that do not depend on the text's width.
   `format_rfc3339`'s doc says the audit hash commits to the same encoding, and the audit hash
   format is permanent: a fix names every caller of the formatter and leaves the audit bytes
   unchanged.

**Chosen on 2026-12-24: the second.** `proxenos_store::time_sort_key` leaves the final `Z` out of the text that is sorted or compared, so a text that is the beginning of a longer one sorts first, as the earlier time should. The listings of recipes, pools, backends, sandboxes, wasm modules and network events use it, and so does the page mark of the network events. No stored byte changes and there is no migration, so older rows sort right too; the formatter and the audit bytes are untouched. The identity store keeps its text order, which decides only the order of the names in one log line, and so does a test helper that only prints its rows, `network_connection_targets` (`crates/proxenos-daemon/tests/integration/common/mod.rs`).

**The proof** is PR #1065's cited batch of 2026-12-24, on a Mac, suite `discriminate-package`, with the code of `e67efc7639b5a7a6da091154ef374226cc79f128` and predictions frozen before the run. The control of each test passed. Each splice puts the bare text back in one place and is MET, 1 run, 1 failed, with the predicted words. The function: the table `20261224-105934Z-19755-000000`, the property test `20261224-105936Z-20533-000000`. Recipes: with the disabled ones `20261224-105937Z-21339-000000`, without `20261224-105941Z-22755-000000`. Pools: backends `20261224-105943Z-23623-000000`, all pools `20261224-105945Z-24446-000000`, enabled `20261224-105947Z-25121-000000`, routable `20261224-105949Z-25746-000000`. Sandboxes: with the ended ones `20261224-105951Z-26262-000000`, without `20261224-105959Z-28502-000000`, the active ones of the four kinds `20261224-110006Z-30194-000000`, `20261224-110014Z-31067-000000`, `20261224-110020Z-34424-000000`, `20261224-110026Z-35048-000000`. Modules: with the unloaded ones `20261224-110032Z-35553-000000`, without `20261224-110039Z-35870-000000`. Network events: the order of the first page `20261224-110045Z-36143-000000`, the order of a later page `20261224-110052Z-36645-000000`, the page mark `20261224-110058Z-36976-000000`. Not spliced: the page mark's test for the same time, where equal times have equal texts and no test could tell the two apart.
