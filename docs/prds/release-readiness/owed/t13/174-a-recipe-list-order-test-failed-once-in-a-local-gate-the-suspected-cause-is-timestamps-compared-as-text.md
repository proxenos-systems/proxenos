# owed/release-readiness/t13/174 — a recipe list-order test failed once in a local gate; the suspected cause is timestamps compared as text

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-18)
> **Filed:** 2026-12-18 — readme-refresh, from a local gate run on PR #968's docs-only fix (macOS); number assigned by the orchestrator

## The gap

One run of the full local gate (macOS, 2026-12-18) failed
`a_pre_rule_mesh_row_still_gets_and_lists` (`crates/proxenos-recipes/tests/registry.rs`): the
listing returned its two recipes in the reverse of the order they were written. The tree under
test differed from the PR's pushed head only in docs, and that head's code had passed the same
gate half an hour earlier and passed CI.

Suspected cause, read from the code, and since measured (Bounds): `list_recipes` sorts
with `ORDER BY created_at` (`crates/proxenos-recipes/src/store.rs`); `created_at` is the
RFC 3339 text that `proxenos_store::format_rfc3339` writes (the test's own row uses the same
form); and the `time` crate's RFC 3339 form drops trailing zeros from the fractional second.
Strings of different lengths do not sort in time order: within one second, `05.1234Z` sorts
after `05.123456Z` although it is the earlier instant. Two rows written close together can
then list in the wrong order.

## Bounds

The text is fixed-width down to the second, so a misorder needs two instants inside the same
second. The same text ordering is used by other listings (`ORDER BY created_at` in the pools,
sandbox and identity stores).

**Seen again on 2026-12-24.** PR #1060's full gate, on a Mac, failed the same test in the same way: the two recipes came back in the reverse order.

**Measured on 2026-12-24,** the prediction written before the run. A new test, `recipes_list_in_the_order_of_their_time_not_of_its_text`, writes two recipes with fixed times and lists them. On main's code the three pairs in one second with fractions of different lengths came back reversed (`05Z` and `05.9Z`, `05.12Z` and `05.123456Z`, `05.12345Z` and `05.123456Z`). The two control pairs, two fractions of one length and two whole seconds, were right. That this is what happened in the two gates is likely, not proven: neither log shows the times.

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

**Chosen on 2026-12-24: the second.** `proxenos_store::time_sort_key` leaves the final `Z` out of the text that is sorted or compared, so a text that is the beginning of a longer one sorts first, as the earlier time should. The listings of recipes, pools, backends, sandboxes, wasm modules and network events use it, and so does the page mark of the network events. No stored byte changes and there is no migration, so older rows sort right too; the formatter and the audit bytes are untouched. The identity store keeps its text order, which decides only the order of the names in one log line. This item stays open until the runs that prove the fix are cited here.
