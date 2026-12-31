# owed/release-readiness/t13/228 — `proxd join` leaves five small things unsaid or unclear

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** second-opinion
> **Blocking:** None. The join saves nothing wrong and refuses what it must; these are words that a person misses.
> **Filed:** 2026-12-29 — the review of #1186 (its run 52665041038), points 1, 2, 3, 6 and 8
> **Fixed:** 550b44bb8d59abf3ff5499ff331d0a12bd108368 (2026-12-30) — shipped crates/proxenos-daemon/src/join/config_lines.rs::only_if; deviation point 3's condition also stands before a pair that the person gave, but before neither pair where the join names no coordinator, since the printed lines are the way there, and beside an earlier join.toml a join that names this machine as the coordinator still says to run `proxd leave` and join again, and only that next join names the mix; pin crates/proxenos-daemon/src/join/join_tests.rs::a_rings_pair_is_conditional_where_the_next_join_would_save_it; run 20261231-065452Z-52663-000000 MET 0/1; applies when always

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
- Point 3 needs a block made or changed by hand: today the phone writes no coordinator line. It also needs a pair in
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

The other tests, each red with its part of the fix taken out (MET 0/1); all four passed with nothing taken out, run 20261231-065429Z-32339-000000:

- 1: `the_coordinators_own_machine_is_told_that_it_uses_relays_of_both_rings`, run 20261231-065433Z-34450-000000.
- 2: `a_pair_given_where_no_relay_is_selected_names_relay_selection`, run 20261231-065443Z-40078-000000.
- 3, a pair given: `a_given_pair_to_set_is_conditional_where_the_next_join_would_save_it`, run 20261231-065458Z-57391-000000.

4 is in `docs/user/adding-a-machine.md`, in a paragraph of its own and not in the first case, and under "What `proxd join` refuses", changed in the commit that closes this item. 5 is in `config.rs`.
