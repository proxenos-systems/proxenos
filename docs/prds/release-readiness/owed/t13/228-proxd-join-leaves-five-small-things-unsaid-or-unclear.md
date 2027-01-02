# owed/release-readiness/t13/228 — `proxd join` leaves five small things unsaid or unclear

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** second-opinion
> **Blocking:** None. The join saves nothing wrong and refuses what it must; these are words that a person misses.
> **Filed:** 2026-12-29 — the review of #1186 (its run 52665041038), points 1, 2, 3, 6 and 8
> **Fixed:** PR #1229 (2026-12-31) — shipped crates/proxenos-daemon/src/join/config_lines.rs::only_if; deviation point 3's condition also stands before a pair that the person gave, but before neither pair where the join names no coordinator, since the printed lines are a way there, nor where config.toml sets an entitlement address or suffixes of its own, since those win over the pair of the next join (there the join says which settings win, which relays the new lines are for and what setting them changes, and leaves the choice to the person), and beside an earlier join.toml a join that names this machine as the coordinator still says to run `proxd leave` and join again, and only that next join names the mix; pin crates/proxenos-daemon/src/join/join_tests.rs::a_rings_pair_is_conditional_where_the_next_join_would_save_it; run 20261231-104940Z-47987-000000 MET 0/1; applies when always

## The gap

1. **The machine that serves the coordinator is not told why beta and production relays may not be mixed.** With both in
   use, `resolve` in `join/settings.rs` ends at `THIS_MACHINE` before `BOTH_RINGS`. No settings are written, but that reason
   is not said, as rr-operator-3511 asks. With no other pair set, the daemon uses production's, and the beta relay
   gets no voucher.
2. **A person with two mistakes is not pointed at `relay_selection`:** it names no signed relay, and the suffix given
   covers none. A join that names no coordinator then says that no relay is in use, and shows a form for a coordinator.
3. **A person whose join block has a wrong coordinator line is told to join again AND to add the ring's pair to
   `config.toml`** (`ring_pair` in `join/config_lines.rs`). Who does both keeps a table that wins over later joins, and
   that stops the daemon's start after `proxd leave`, which says so.
4. **The guide does not say that beta and production relays may not be mixed on one machine.** The join does.
5. **The header of `config.rs`:** the old reference to design-notes decision 6 now reads as if it spoke of `join.toml`.

## Bounds

- Point 1 needs a member list with relays of both rings and a machine that joins as its own coordinator. The coordinator
  of the managed beta relay is the relay's own, which never runs `proxd join`.
- Point 2 needs both mistakes: with a suffix that covers a signed relay, the join names `relay_selection`.
- Point 3 needs a block made or changed by hand: the phone writes the right line itself. It also needs a pair in
  force that serves no relay in use, for example the default one, production's, where only beta relays are in use.
- All of it was read in the code at `e8d4c964`, not run.

## Candidate fix

1. Say `BOTH_RINGS` and the step on `relay_selection` there too, after the line that serves the coordinator.
2. Where the list signs relays, give that reason its own words, with `relay_selection`, and show no form for a
   coordinator.
3. Where a corrected join would save the pair by itself, print it with a condition: only if you do not join again.
4. One sentence in `docs/user/adding-a-machine.md`, in the first case and under "What `proxd join` refuses".
5. Move the sentence on `join.toml` behind the old parenthesis.

Done is: a test for each of 1 to 3, red before the change; 4 and 5 are text. No refusal and no saved setting changes.

The other tests, each red with its part of the fix taken out (MET 0/1); all eight, the closing one and the two of the last paragraph with them, passed with nothing taken out, run 20261231-104917Z-40908-000000:

- 1: `the_coordinators_own_machine_is_told_that_it_uses_relays_of_both_rings`, run 20261231-104926Z-42639-000000.
- 2: `a_pair_given_where_no_relay_is_selected_names_relay_selection`, run 20261231-104934Z-45562-000000. Red too where, beside an earlier `join.toml`, the join does not say that the earlier settings go, run 20261231-105021Z-62500-000000.
- 3, a pair given: `a_given_pair_to_set_is_conditional_where_the_next_join_would_save_it`, run 20261231-104945Z-49573-000000. This test and the closing one are red too where a pair of `config.toml`'s own that wins counts as none: runs 20261231-104952Z-51453-000000 and 20261231-104946Z-49830-000000. Beside such a pair, `beside_a_typed_pair_that_wins_the_join_says_what_the_lines_change` is red with a condition put back (run 20261231-105015Z-55785-000000), and where the join does not say which relays lose their vouchers (before a ring's pair, run 20261231-104953Z-51894-000000, and before a given one, run 20261231-111728Z-55385-000000), that `managed_suffixes = []` turns vouchers off (run 20261231-105004Z-53472-000000) or, for a given pair, what the address receives once vouchers are on again (run 20261231-105009Z-54346-000000). The words before a given pair were corrected after the other runs: with them the test passes (run 20261231-111726Z-54231-000000), and it is red with the earlier ones, which spoke of the old address only (run 20261231-111737Z-59577-000000). No row of it has a table with the same address and two suffixes. `a_typed_pair_wins_for_the_start_and_for_the_words_of_a_join_alike` is red where suffixes alone do not win (run 20261231-105027Z-69519-000000).

4 is in `docs/user/adding-a-machine.md`, in a paragraph of its own and not in the first case, and under "What `proxd join` refuses", changed in the same PR. 5 is in `config.rs`. Three more texts changed with the fix. The help of `--entitlement-url` says that the address receives this machine's network address too. The prompt for the address's host name says which settings in `config.toml` win over the address given: `the_host_prompt_says_which_typed_settings_keep_the_key_from_that_host` is red with the older words (run 20261231-105033Z-74441-000000) and where suffixes alone do not win (run 20261231-105032Z-73672-000000). Beside an earlier `join.toml`, where the join gives the step for a pair that the person gave and `config.toml` has none that wins, it says that this pair takes the place of any that the earlier join saved: `each_added_sentence_stands_only_where_its_condition_holds`, in `config_lines.rs`, is red without it (run 20261231-105038Z-78094-000000).
