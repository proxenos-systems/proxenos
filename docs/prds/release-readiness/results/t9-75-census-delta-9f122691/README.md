# t9/75 census: the delta at 9f122691

The census of `owed/release-readiness/t9/75` was taken at `3ee931d6092be07a671947201777ae47d85cfddb` (H), in
`../t9-75-census/`. Work merged after H was not in it (its escape (f)), and `owed/release-readiness/t9/74`, which
would cover it, is open. This is the same census, re-run at `9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e` (H2), and
compared with H's row by row. It re-checks no test.

**Result: no new row.** No (doc, name) is changed-uncovered at H2 that was not at H, none left the list, and none
of the 426 is in a different group. The 8 pins their items name only in a Fixed line's `pin` field, hand-checked
below, add none: none changed in its span after its item's `Fixed` field last cited it.

## What was run

- **Instrument:** `tools/evidence/evidence.mjs` at H2, sha256
  `f3be1a4844815facb7b6be2d8857e867fb891c88d2384049db680a44f0746555`, the same bytes as at `881d492c`, where the
  census record says both its commands reproduced it byte for byte. At H2 it did again: run at H (uncited, from
  the same checkout), its output is H's committed `census.jsonl` byte for byte (`cmp`, exit 0).
- **The cited run**, from a clean checkout of H2 (`git status --porcelain` empty; the one ignored file the
  session's own notes), 2026-12-12 11:49:42 to 11:54:50 PST:

  ```
  node tools/evidence/evidence.mjs census 9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e > census.jsonl
  ```

  It exited 0 after 307.83 s (`/usr/bin/time -p`, real). Its stderr line:
  `census: 9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e, 232 closed doc(s), 5002 (doc, name) pair(s): unchanged 1047, changed_covered 303, changed_uncovered 426, test_after_citation 15, not_a_test 3211, no_citing_commit 0`.
  An earlier uncited run at H2 from the same checkout wrote the same bytes.
- **The groups:** `../t9-75-census/group.mjs` reads `census.jsonl` and `closes.jsonl` from its own folder, so
  `group.mjs` (sha256 `b535826e3d04e13114ba5436db302ea854a38f1ee4f1c84d39a7a30faca878a7`, as committed) and H's
  `closes.jsonl` were copied into this folder for one run and moved out after it:
  `node <this folder>/group.mjs 9f12269152ee809a17cb9c8d7a8fcf4ba1b1923e`, exit 0. No closed doc new at H2 has a
  changed-uncovered row, so H's `closes.jsonl` covers every row grouped. Its stderr line:
  `group: moved-renamed-or-deleted 117, unknown-close 8, changed-after-close 169, unchanged-since-a-later-citation 29, same-phase-before-close 103`.
  Its output is H's committed `../t9-75-census/groups.jsonl` byte for byte (`cmp`; sha256
  `496984b9f6bcf7878fb50f3c11eb5168316661897e395f26569a685241da4f66`), so it is not committed again.
- **`census.jsonl`**, sha256 `512a2211ee7195c9333bc37fed4668454c422c162db60fb98dca53fca4813af4`, 1496954 bytes:
  committed whole, over 256 KB, because this record cites it by hash.
- **`cited-runs-881d492c.tsv`**: the 14 runs of #910's cited batch at `881d492c`, which t9/75's close cites (first
  recorded in #910's pull-request description), one line each: run id, suite, head, dirty flag and verdict, in the
  order the PRD's SRC-1 close text lists them. Written from each run's `meta.json` in #910's run store, with the 14
  ids as `<id>/meta.json` arguments in that order:

  ```
  { printf 'run_id\tsuite\thead\tdirty\tverdict\n'; jq -r '[.run_id, .target.name, .context.git.head, .context.git.dirty, .verdict.kind] | @tsv' <ids>; }
  ```

  It reads 2 `met` with `dirty` false (the controls) and 12 `violated` with `dirty` true (the splices), each at
  `881d492c64977e0d58b9fa79a57baea0ba7b980e`.

## Compared with H

Keyed by (doc, name), H's committed `census.jsonl` and `groups.jsonl` against this run's:

| | Count |
|---|---|
| Closed docs (H, H2) | 213, 232 |
| Pairs (H, H2) | 4942, 5002 |
| Pairs new at H2 | 60: 47 `not_a_test`, 13 `unchanged` |
| Pairs whose class changed | 0 |
| Changed-uncovered at H2, not at H | 0 |
| Changed-uncovered at H, not at H2 | 0 |
| Changed-uncovered rows in a different group | 0 of 426 (the groups file is the same bytes) |
| Changed-uncovered rows whose pins read differently | 31, all `moved-renamed-or-deleted`: the head in `its test fn is gone at <head>` (`why`, and `since_last` in 25) |
| Changed-covered rows whose pins read differently | 20: 15 only by the head in `why` (and `since_last` in 10); 5 by `cover`, a later accepted `Re-verified:` trailer covering an edit after H |

Of the 19 closed docs new at H2, 11 cite a backticked name, each an owed item made Fixed after H, and none of
their rows is changed-uncovered. The groups' rule would have caught a recorded row (same-phase-before-close or
unchanged-since-a-later-citation) whose test was edited after H: such a row reads changed-after-close.

## The pins named only in a Fixed line's `pin` field

The census reads backticked `lower_snake` names. An owed item filed from 2026-12-06 names its pin in its Fixed
line's `pin <path>::<test>` field without backticks (`tools/tracker/README.md`, "The close line"), so a pin its
item backticks nowhere else is outside the census as that item's citation: owed `release-readiness/t9/135`. At H2,
every `> **Fixed:**` header under `docs/`, continuation lines joined: 8 carry a `pin` field, none of the 8 pins is
backticked in its item, and the other 47 carry no `pin` field. Two of the 8 names are census rows through other
docs, not through their items: `live_boot_handshake_exec_and_mac_stack` (owed t11/01) and
`owner_reads_the_guest_while_a_send_to_it_waits` (the PRD), each `unchanged` at H2. Each was checked by hand from
the last commit that writes its item's `Fixed` field (`git log -1 -G'^> \*\*Fixed:\*\*' H2 -- <item>`: the close the
field now records) to H2, reading the pin's file history (`git rev-list <that commit>..H2 -- <file>`), its span at
both ends, and the `Re-verified:` trailers in that range:

| Item | Pin | Last `Fixed` write | Since then |
|---|---|---|---|
| t13/122 | `crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_timed_out_attach_kills_and_reaps_the_child` | `342b8712` | file unchanged |
| t13/139 | `crates/proxenos-sandbox/tests/integration/firecracker.rs::live_boot_handshake_exec_and_mac_stack` | `931b6556` | file unchanged |
| t13/140 | `scripts/test-ci-cache-report.sh::target-first` | `f0b7a43b` | file unchanged |
| t13/142 | `tools/fleet/test-enqueue.sh::watch-stall-fires` | `df33ec8c` | file unchanged; its three edits after the item's first close come before this write (below) |
| t13/144 | `crates/proxenos-daemon/tests/integration/shared_base_image.rs::a_test_daemon_links_the_shared_base_image_and_keeps_it_across_a_restart` | `205124d6` | file unchanged |
| t13/147 | `crates/proxenos-test-client/src/attach_relay.rs::p1_a_1_mib_echo_completes` | `5ead2efc` | span unchanged; the file's 2 commits change doc comments only: 1 line of `echo_round_trip`'s, the helper it calls (`b6adaa7d`), and 1 line made 2 of `one_loop_echo_daemon`'s, the daemon that helper spawns (`48987557`) |
| t13/150 | `tools/fleet/test-enqueue.sh::watch-stall-windows-job` | `df33ec8c` | file unchanged |
| t13/151 | `crates/proxenos-sandbox/tests/integration/attach_channel.rs::owner_reads_the_guest_while_a_send_to_it_waits` | `f06d3b48` | file unchanged |

t13/142's pin file was edited three times after the item's first close (`f0b7a43b`), with no `Re-verified:` trailer:
`68663598`, `c5abeb29`, `eb0badb7`. The case keeps its `row` lines (the expected stall line and the merge line) byte
for byte, and the `stall_pr()` setup is unchanged. Every change in this file to what the case runs through:
`68663598` changed the fake `gh`'s jobs arm, which now matches the new filter's prefix (`.jobs[] | [(.name |
@base64), …`) where it matched the old `linux`-only filter, and answers one line per job with the name, in base64,
first; it shortened `STALL`, the string the row's `once:$STALL` check matches, from `'its linux job has waited'` to
`'job has waited'`; it rewrote the `jobs()` helper, and each of the case's `jobs` lines gained the job name `linux`;
and `want_jobs` went from `'901'` to `'901\n901'`. `c5abeb29` made that arm compare the whole filter the script
sends with the table's own copy (`jobs_filter`, which it adds) and exit 99 on a mismatch, a check every row that
reads jobs passes through. The other lines of `68663598` and `c5abeb29`, and all of `eb0badb7`'s, are comments and
rows this case does not run. The item's `Fixed` field was rewritten at `df33ec8c` and now cites run
`20261211-083423Z-40552-000000`, VIOLATED: its `meta.json` reads suite `enqueue-table` at
`9dd98d3f517adabbf089ebe4ef5d0b7dd2c0fed1` (dirty, as a splice run is), which holds all three edits, and the file is
the same bytes at H2 (`git diff 9dd98d3f..H2 -- tools/fleet/test-enqueue.sh` is empty). So the pin was re-proved
after the edits, and nothing is owed for it.

## Dispositions

No census row is added, so the record's dispositions stand as written: 177 rows owed t9/131, 117 owed t9/132, 132
recorded as known, not re-checked (rulings rr-pins-census-dispo-1, rr-910-review1-triage-2). Like the census, this
is a floor; its escape table applies here unchanged, (f) now from H2.