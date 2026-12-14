# owed/release-readiness/t13/160 — identity, capabilities and routing mutants survive the whole workspace

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-14 — orchestrator, from the 2026-12-14 seven-crate mutation sweep at the operator's request

## The gap

At origin/main `17a31cd3`, on mac-dev (panoptest at a0fe395, cargo-mutants 27.1.0), these 14 mutants were MISSED even with the whole workspace's tests (`--test-workspace=true --timeout 900`), and a reading of each found a real gap. Six groups, by fix site:

1. **identity `UserRow::into_user`** (`sqlite.rs:412:17`, `:413:17`): the `"suspended"` and `"deleted"` arms deleted. No test stores either status; low stakes, since v1 writes only `active`.
2. **capabilities `EgressGroup::why`** (`egress_group.rs:118:9`, `"xyzzy"`): checked only as non-empty, and by the app comparing it with itself.
3. **routing engine** (`engine.rs`): `:336:9` deletes `class_rank`'s `Mid` arm, so a Small pool passes a Mid floor; `:315:59` makes the blended cost input times output.
4. **routing scorer** (`scorer.rs`): `network_distance_score` `:344:74` (`/`→`*`) and `:346:47` (`+`→`*`, `+`→`-`) leave the doc's anchors untested: with no body, an RTT of `NEUTRAL_RTT_MS` scores 0.5; a body of `SHAPE_REF_BYTES` makes the shape 2, which halves the effective RTT, so the same RTT scores 2/3. `throughput_score` `:381:20` (guard → `true`) and `:381:29` (`>`→`>=`): a pool calibrated at 0.0 tok/s divides 0 by 0, and the NaN ranks it **first**. The weightiest gap of the sweep; `scorer.rs:374-379` already guards non-finite samples.
5. **routing near-miss wire encoding** (`codec.rs:172:5`, `:240:5`, `Default::default()`): no test asserts a near-miss's `pool_id` or `eliminated_by` on the wire.
6. **routing alias timestamps** (`store.rs:153:5`, `now_ts` → `""` or `"xyzzy"`): `0006_route_aliases.sql` documents RFC 3339 'Z'; no test reads either column back.

## Bounds

- Only 14 of the sweep's 43 untriaged misses are owed. Of the rest: 13 are caught by another crate's tests (3 only by `proxenos-app`'s `desktop` tests, which no `--workspace` pass builds: `types.rs:66:9`, `:67:9` and `egress_group.rs:104:9`, each a panoptest splice run reading MET beside a VIOLATED control); 12 are equivalent, each named with why in `classification.md`; 3 are caught only by the `#[ignore]` real-keychain smoke tests; 1 only by nextest's timeout (`egress_group.rs:213`).
- The scorer's RTT and shape constants are non-normative tuning: pin the documented relation in terms of them (`SHAPE_REF_BYTES`, the reference RTT), never literal numbers.
- Instrument limit: passes 3 and 4 ran `--workspace` with default features, so `proxenos-app`'s desktop tests never ran there; a "no catcher elsewhere" reading from them excludes that half.
- Closes these weaken (the close documents stand as recorded; this item is the correction): v1.0/phase-6, whose scenario table covers "every preset × every filter dimension" and whose acceptance item 3 pins the near-miss explanation (`phase-6-routing.md:132`, `:138`), by groups 3 and 5; byzantion/4.1, whose distance factor's tables pin monotone RTT and a `(0, 1]` bound (`scorer.rs:316-318`), by `:346:47`'s `+`→`-`, which scores 0 for any RTT above `NEUTRAL_RTT_MS`.
- Evidence, at `docs/prds/release-readiness/results/transcripts/sweep-20261214/`: `classification.md` (all 43 rows, each with its class and why, and the splice run ids), `pass4-input-<crate>.txt` (the 42 rows pass 4 re-ran), `pass4-ws-<crate>-missed.txt` (what it still missed) and `pass3-cap-timeout-180-timeout.txt` (the 43rd).

## Candidate fix

A test per group, each proved to discriminate (a panoptest run cited by run id and counts):
1. one `users` row per status string, plus an unknown one, read back through `load_user`;
2. each group's `why()` pinned, or the seven pairwise distinct, in `egress_group_table.rs`;
3. a Small pool near-missing a `Class(Mid)` alias at `TargetMatch`, and a cost case that tells sum from product;
4. the `network_distance` anchors in terms of the constants, and a sole candidate at `throughput: Some(0.0)` keeping a finite total with half its throughput weight;
5. a dry run with a near-miss, asserting its `pool_id` and stage on the wire;
6. `created_at` and `updated_at` parse as RFC 3339 'Z' after `set_alias` and `insert_alias_if_absent`, and an upsert advances `updated_at`.

A mutant shown equivalent instead is named here, with why.
