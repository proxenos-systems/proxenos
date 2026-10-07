# tools/gortyn-m65 — the M6.5 instrument (gortyn/6.5)

The validator for the gortyn/phase-6 close on the real fleet: the 2026-10-06
fleet-ops day (the epoch-29 ceremony, P6-25, and the flagship, P6-26). The
day's raw evidence is committed under
`docs/prds/gortyn/results/transcripts/M6.5/` and `…/M6-ops/`. This tool
COLLECTS nothing. It re-derives every flagship attempt, plus the session claims
the close cites, from those transcripts. `tools/evidence` indexes the PRD close
texts into the record's `criteria[]` (the referenced-record split, as
`tools/gortyn-m54`).

```
node tools/gortyn-m65/validate-m65-evidence.mjs --pack <staged tree> <transcripts dir>   # option C, once (close S1)
node tools/gortyn-m65/validate-m65-evidence.mjs --unpack <transcripts dir> <out dir>    # restore the staged tree, verified
node tools/gortyn-m65/validate-m65-evidence.mjs --assemble --rev <sha>                  # checks + the derivation keys, for the stub
node tools/gortyn-m65/validate-m65-evidence.mjs                                         # re-derive and compare with results/M6.5.jsonl
node tools/gortyn-m65/validate-m65-evidence.mjs --self-test                             # the baseline passes; each escape goes red
```

Zero-dependency ESM, node ≥ 18 and `git`. Every mode except `--pack` and
`--self-test` also takes `--transcripts <dir>`. Only the pin reads git history,
so a shallow clone is an instrument gap (exit 2) for `--assemble` and the
compare mode. The self-test needs no history: its pin case runs in a throwaway
repository with every `GIT_*` variable cleared.

## The transcripts (option C)

S0 staged the day's evidence as a 1,852-file tree
(`~/grant-evidence/6-ops-commit-v5`, built by `M6.5/curation/stage.py`).
Committing it loose would have added 1,851 files, +55 % on the repo. A tarball
would have been opaque to grep and diff. So the high-count directories are
**packed**, one text file each:

| Staged | Committed |
|---|---|
| `M6.5/flagship/<attempt>/**` | `M6.5/attempts/<attempt>.json` (35) |
| `M6.5/checkpoints/<label>/**` | `M6.5/checkpoints/<label>.json` (7) |
| `M6.5/drain/<trial>/**` | `M6.5/drain/<trial>.json` (4) |

A pack is `{path → {sha256, bytes, text | base64}}`, with one entry per line and
keys in byte order. Every packed file is UTF-8 text, so each pack greps and
diffs like the files it holds. Everything else stays loose at its staged path:

- the audit span `audit-span-mac-dev.jsonl`;
- the ceremony record (`M6-ops/ceremony/`);
- the rig scripts, the 14 images and `curation/`;
- the day's notes;
- `preflight/`, `inference/`, `keys/`, `recipes/`, `quiet-seat/`.

That is 163 files, about 24 MB.

**Where they live.** The transcripts sit in subdirectories, unlike every
earlier milestone's flat `M5.4-*` names. Nothing that checks the tree assumes
flat names:

- `tracker.mjs` cites only `CLAUDE.md`, `.claude/rules`, `docs/architecture`
  and `docs/decisions`;
- `evidence.mjs validate` lists only the top level of `results/`;
- the `license` job covers `crates app ios macos spikes`.

**`--unpack`** checks each of the following, and writes nothing if any fails:

- every entry's sha256 and byte count, and that its path is safe;
- the restored tree against the curation manifest (`M6.5/curation/report.json`
  `kept`): every file byte-identical, nothing missing, nothing extra;
- each attempt's own `host/inputs.sha256`.

Three facts shape the `inputs.sha256` check:

- **It is an append log.** `rig/lib.sh:22` writes it at launch, and
  `rig/run-arm.sh:48` appends a re-hash after rewriting a dry run's ssh config.
  So the LAST line for a path binds. That explains the five dry arm-9 launches'
  two `hs/ssh/config` lines.
- **Its paths are the operator's absolute paths.** Each must name its own
  attempt.
- **The `ws/keys/` copies were not committed.** `stage.py` proved them
  identical to `M6.5/keys/`, which is what they are checked against.

`--pack` refuses a staged tree that is not the manifest's, and proves the round
trip before writing.

## What it reads, and how it joins

- **The span** is ONE contiguous mac-dev audit read (seq 1262592–1297021). It
  must cover from the first bookmark + 1 through the final fence with no gap.
  Rows after the fence are reader overshoot: they are counted and ignored.
- **Checkpoints** are listed in `checkpoint-index.txt`: P, P2, dry-D2-1, D1,
  X1, D2, F. A checkpoint is COMPLETE only if all of these hold:
  - a successful TERM send;
  - the old instance's `shutdown complete`, after its signal line, in the log
    slice (a forced exit is not the barrier);
  - a healthy replacement;
  - a complete fence discovery read after both the barrier and the
    replacement's health, at or above the reopened audit's newest row;
  - all three fence records agreeing.

  The FINAL reconciliation is the last checkpoint (§4.1: F reconciles all).
  If it is not complete, or if an attempt launched after it, the attempt is
  INCOMPLETE, never PASS.
- **An attempt's rows** are the span sliced `(bookmark, final fence]`, filtered
  to its sandbox (`actor_sandbox` or `payload.sandbox_id`). The slice is never
  capped at the destroy row or the provisional capture. The archived
  `host/fenced-<final>/interval.json` must agree: same since and fence,
  continuity, and `fence − bookmark` rows. The bookmark and sandbox in
  `meta.txt` must equal `launch-index.txt`'s.
  The index must cover every packed attempt exactly once, with a distinct
  sandbox per attempt; dropping a PASS attempt cannot shrink the population.
- **The expected rows per spec** are the day's checker (`rig/check.mjs`),
  re-implemented rather than imported:
  - the exact SIGN multiset and grant-verdict multiset (FB-Q31);
  - the notice predicate (CX-Q14);
  - the guest file checks;
  - ruling C's terminal row.

  m65 is stricter than the day's checker in these places, each green on the
  day's data:
  1. An ask's `approval_timeout_secs` must be one of {15, 30, 60, 90} and
     `approval_wait_ms` a nonnegative integer. Engaged factors must use the
     flagship's vocabulary and fingerprint format; queued exits carry none
     of the four factor fields. `approved` is absent except on arm 6's
     approved-then-lapsed denial, and unlimited asks are `counted false`.
  2. No counted inference-egress row is allowed in ANY attempt's slice.
  3. For arms 5a, 5b and 6, the refused SIGN immediately follows the denial in
     the sandbox's own rows (§7).
  4. For arm 6 and arm6-dry, the guest's sign exits ≠ 0 with "agent refused
     operation", as well as writing no `.sig` (FB-Q22).
  5. Every arm-9 row with `human_in_loop` carries the factor fields.
  6. A drain-A's close connections equal its served-identities connections.

  The Fable lens (close S1) added these:
  7. **Row scoping.** Every `agent.*` and `grant.*` row in an attempt's slice
     names the sandbox in `actor_sandbox`, and in `payload.sandbox_id` when
     the row has one. Not just its SIGN and verdict rows.
  8. **Message types.** Every `agent.request` is type 11, 13 or 27 (the
     only types on the day), so a retyped row is an extra.
  9. **Drain A's SIGN rows.** Teardown may leave none. Any that exist must be
     refused `approval_withdrawn` K_U rows, at most one per served-identities
     A connection (§4.3 item 2).
  10. **Push arms.** For arms 2, 2b, 3, 4, 7 and 8, the act names `gh-F` and
      the repo (§7, explicit URLs). The archived `ssh -G gh-F` resolves to
      github.com through `/run/proxenos/agent.sock` with K_F only.
  11. **Arm 4's guest wait.** The guest's request→return is ≥ 30 s (§7), as
      well as the row's `approval_wait_ms`.
  12. **Arm 8's sandwich** (CX-Q15). The factor file's sha256 and mtime are
      the same before and after arm 8, with a prompt sheet on 2b before it and
      on arm9-setup after it.

  The close's Codex review added **git outcomes**, independently of the served
  signatures: arms 2/2b must push successfully and read back the exact commit
  at the named ref through the fetch alias (both the log and saved stdout);
  arms 3/4/7/8 must fail. The read-only negative must show GitHub's read-only
  refusal and an empty, successful ref readback. The setup/no-setup sessions
  require every git act and all three background fetches to succeed; sharing
  requires both pushes and both master checks to succeed.

  `arm2b` is graded with arm 2's spec (§4.2's "2b — the margin"). The day ran
  it as `arm2`.
- **`arm9-claude-1` is graded for real** (operator ruling, close S1). The day
  ran it in `dump` mode, which checks only the terminal row. m65 derives its
  expected rows from the run's own `ssh-logins.log`:
  - one K_U ask under the unlimited allowance per push login;
  - one standing github-2 sign per fetch-class login;
  - sheets equal to push logins, and no other logins.

  That log is written by the guest's own wrapper, so it is bounded twice.
  First, by §4.2's fixed task: a clone made with the setup, then edit, commit,
  push; pull; edit, commit, push. That is 2 pushes and 2 fetch-class logins.
  Second, by a different writer: Claude Code's own session transcript, whose
  git commands must show the same 2 pushes and 1 pull. The inference checks
  below also apply to it. The table reports it as `(day:
  dump-only)`.
- **Guest clocks** map to host wall time only through that launch's own
  handshake offset interval `[a, b]` (offset = guest − host). A guest stamp `g`
  is the host interval `[g − b, g − a]`. Host wall/monotonic pairs are compared
  only with each other.

## The derivation keys

- `transcripts`: file counts and the span's sha256.
- `harvest`: the span's coverage.
- `checkpoints`: each checkpoint's completeness and WARN.
- `attempts`: the verdict table — m65's verdict against the day's, and whether
  the day's reading was on the final fence.
- `finite_ledger`.
- `arm6`.
- `drain`.
- `inference`.
- `code_diff_since_flagship`.

The session claims, as derived:

- **The finite ledger:** every finite-id grant row in the span through F, in
  order. Exactly 4 `counted true` rows from 4 distinct arm-2/2b/4/7 sandboxes,
  then arm 3's `budget_exhausted`, `counted false`, and nothing after it. It
  must agree with D1's archived reading.
- **Arm 6:**
  - `T_6`, the go release relative to it, the handshake (10 rounds, RTTs
    recomputed from the raw monotonic columns, finished by `T_6 − 12 s`);
  - the exact row and its offset from `T_6`;
  - `off_plan` for a touch outside `[T_6 + 2, T_6 + 10]`, archived but not
    gating (FB-Q40).
- **The drain**, per trial. Every number is re-derived from raw samples:
  - **the send bracket:** `m_lo`, `m_hi`, `s_lo`, `s_hi`;
  - **`U_complete`** = `c_seen − m_lo`;
  - **the exit-poll interval** `[last_live − m_hi, first_gone − m_lo]`, from
    `polls.tsv`;
  - **the WARN**, from the log slice between the signal and completion lines;
  - **UTC intervals** `[C − s_hi, C − s_lo]`, for the completion line, the last
    A ask row and the last teardown row;
  - **the A denial-stamp spread**, from the raw row extrema;
  - **enqueue bounds**, each `supporting` or `inconclusive`.

  UTC ordering is `unavailable` when any wall/monotonic pair moves more than
  80 ppm × elapsed (the design's ordinary slew) plus the trial's own measured
  bracket width. The monotonic bound survives a jump. These numbers must agree
  with the rig's `sigterm.json` to 2 µs.
- **The drain's other outputs:**
  - **R-J:** every client's exit-observation interval, with the offset interval
    and its assumption.
  - **B** (`standing`): `H`, `R`, `I` and `unknown`.
    - Unfinished requests are counted per connection: identities served, no completed SIGN, closed
      `sandbox_closed` with exactly one request more than completed (the SIGN
      in flight at teardown).
    - That count is also bounded by the verdicts the pre-send read saw and by the
      loops that ended on agent failure after the signal.
    - At `106b22ac`, `requests` increments at parse (`agent.rs:422`). A
      detached task writes the verdict before the connection receives its
      result (`grants/signing.rs:506–570`); cancellation can win before that
      connection resumes (`agent.rs:289–292`), without forwarding a SIGN.
      Thus these rows prove unfinished work, not eight upstream holds.
    - No verdict is joined to a connection; the verdicts bound unfinished
      requests only by count. The separately identified B1 connection and
      the operator's pre-signal confirmation witness one prompt. The rig's
      earlier scripted "held >= 2 s" line alone is not a prompt witness.
    - By the operator's close-review ruling (2026-10-07, CL-Q01), `H = 1`,
      `unknown = 7`, and `H + unknown = 8` in each trial. R-I's accepted
      `H >= 1` and the eight unfinished requests are checked separately;
      full upstream-hold coverage is not claimed.
    - Coverage is `full`, `partial`, `none` or `inconclusive` (CX-Q27).
  - **Constants:** `live_saturated_occupancy`, `door_occupancy` and
    `exit_lower_bound` are ALWAYS `unproved`/`unavailable` (R-H, CX-Q26/28).
  - **E3** uses trial 1's `U_complete` (> 15 s ⇒ `ceil5(1.5 × U)`). Trial 2's
    interval is set against launchd's measured default, read from
    `day/rulings.md`'s correction. `exit_timeout_from_trial2_s` is the close's
    `ExitTimeOut`.
- **Inference**, per `inference/<dir>`:
  - the attempt is attributed by the decoded `sandbox:` field;
  - **the before-call gate:** the snapshot is unchanged since the preflight;
    exactly one alias is the `model_override`; every RESOLVABLE alias (the
    override, or one named like a model id) has `allow_hosted false`;
  - **the registry** is unchanged across the launch;
  - **the route rows:** decoded with m65's own pinned protobuf decoder (ruling
    D), they are exactly the sandbox's `route.decided` rows in the span by seq
    and payload length, with no repeated seq, and each target is in the pre-call target set
    (CX-Q29);
  - **the decoder** agrees with the day's `pbstr.py` decode.

## Verdicts

Each check has a kind:

- **evidence:** red makes an attempt INCOMPLETE, or the whole run UNDETERMINED
  when it is a session check.
- **verdict:** red makes its attempts FAIL.
- **claim:** what the record may claim. Red makes the run FAIL.

The claims include that every attempt re-derives the day's F verdict, and that
the non-PASS set is exactly the day's five classified failures (`day/rulings.md`
16:01):

- `pf-flagship-1`;
- `dry-arm9-shared-1` and `-2`;
- `drain2-A-1` and `-B-1`.

## The pin

The flagship ran on `106b22ac`. `git diff --name-only 106b22ac <rev>` must name
only these paths:

| Allowed | Why |
|---|---|
| `docs/**` | records, close texts, futures, the transcripts |
| `tools/gortyn-m65/**` | this tool |
| `.gitattributes` | S1's `linguist-generated` line for the transcripts |
| `app/src-tauri/src/launchd.rs` | S2's item 1: `ExitTimeOut` 50, the commands off the main thread, the live bootout tripwire |
| `app/src-tauri/src/systemd.rs` | S2's item 1(b), the Linux twins: the same commands off the main thread |
| `tools/selfhost/selfhost` | S2's item 1, the selfhost side |
| `tools/selfhost/test-selfhost-plist.sh` | S2's item 1(c): the plist parsed for the integer `ExitTimeOut` |
| `panoptest.toml` | that table's registration |
| `.githooks/pre-push`, `.githooks/pre-push-table.sh` | S2's item 1: the live launchd tripwire at the first push after each macOS build change, and its table rows |
| `changelog.d/<fragment>` | S2's item 1 disclosure |
| `.claude/rules/mesh.md` | P6-27's one-line invariant headline |
| `proto/audit_events.proto`, COMMENT-ONLY | P6-27's two comment amendments (`grant_id`'s meaning, call D's exception); allowed only when every changed line is a comment or blank (`PIN_COMMENT_ONLY`, judged on the diff's lines) |

`.gitattributes` is not in the kickoff's list: it is S1's own commit, and it
is not code. S2 added the rows below `launchd.rs`, each with its reason, in
the change that needed it. None of them changes what the flagship measured:
mac-dev's proxd ran under selfhost's plist WITHOUT `ExitTimeOut` (launchd's
5 s default, which `M6.5-real-fleet.md` records), the app does not manage that
daemon, `systemd.rs` is Linux-only, and the rest are tests, registrations and
prose.

## The escape table

Each design §6 escape is a `--self-test` mutation on a copy. "Red" means the
named check fails. For a claim limit, it means the derivation refuses the
inflated claim. Deletions replace a row with a neutral one, so contiguity
holds and the intended check is the one that fires.

| §6 escape | Check | Self-test |
|---|---|---|
| truncated harvest: fence not reached / a gap | `harvest.span_reaches_the_final_fence` / `harvest.span_has_no_gap` | H1, H2 |
| a hidden extra SIGN, or a 5th finite `counted true`, in the dropped suffix | the attempt's `sign_rows_exact` / `finite_ledger.four_counted_then_exhausted`, and the fence check when the suffix is dropped | H3 ×2, F1 ×2 |
| a missing SIGN row for arms 5/6 | `attempt.arm5a-1/arm6-1.sign_rows_exact` | S1 ×2 |
| a stale notice for a second refusal | `attempt.arm5a-1.notice` | S2 |
| a row from another sandbox, `advisory true`, a peer | `sign_rows_exact` (and a foreign row stays foreign), `rows_scoped` | S3 ×2, S4, S5 |
| A close `eof`; 31/33 closes; duplicate id; `requests != 2` | `attempt.drain1-A-1.connection_accounting` | D1, D5 ×4 |
| 31 queued rows with wait ≈ 0 (CX-Q16) | `drain.trial1-1.A_queued_waits_at_least_1s` | D2 |
| an `approval_timeout` row; a broken 1/31 split | `no_approval_timeout`; `withdrawals_1_and_31` | D3, D4 |
| a definitely pre-signal guest exit | `drain.trial1-1.A_no_definitely_pre_signal_exit` | D6 |
| an unfinished B request without a pre-send durable observation | `drain.trial1-1.B_full_row_coverage` (7 supported unfinished requests; H 1, unknown 7) | D7 |
| enqueue 1 / withdrawal 15 / signal 20 / rows 20.01 never proves saturation | `live_saturated_occupancy` stays `unproved`: **declared, not derived**; m65 never computes occupancy, so nothing can make it pass | C1 |
| enqueue 18 / withdrawal 20 / stamp 23 is inconclusive, not a failure | `enqueue_bounds.inconclusive`, attempt still PASS | C2 |
| 80 ppm over 75 s (6 ms) is a diagnostic | UTC stays `usable` | C3 |
| a clock jump invalidates UTC ordering | `drain.trial1-1.utc_ordering_usable` (U_complete kept) | C4 |
| the A spread equals the raw extrema | the spread with stamps out of seq order | C5 |
| fence overshoot PASSes; a missing in-fence row FAILs | overshoot ignored / `harvest.span_has_no_gap` | H4, H2 |
| a late extra signing verdict before the checkpoint | `attempt.arm2-1.grant_verdicts_exact` | P1 |
| missing evidence, forced exit, pre-barrier fence, arm 6 on D2's fence | arm 6 INCOMPLETE | P2–P5 |
| a hosted resolvable alias; a changed snapshot; an unresolvable hosted alias PASSes | `inference.*.gate_before_call`, `…registry_unchanged_across_the_launch` | I1–I4 |
| counted hosted failover is never unspent | `attempt.arm9-claude-1.no_counted_inference_egress` | I5 |
| a changed route target, same resolution and pool (CX-Q29) | `inference.inf-check-1.route_targets_are_pre_call_targets` | I6 |
| a PASS attempt omitted or duplicated in the index; a route duplicated in place of another with both decodes agreeing | `attempts.index_covers_transcripts_once`; `inference.arm9-claude-1.route_rows_are_the_span_rows` | J1–J3 |
| a 10 s sampling delay + completion at 16 s keeps `[6,16]` and E3 ≥ 16 | `complete_log_utc_s`, `e3` | T1 |
| a post-signal row inside the bracket is not early; one before it is | `drain.trial1-1.A_no_definitely_early_withdrawal` | T2 ×2 |
| missing send/completion evidence makes E3 incomplete | `drain.e3_complete` | T3 |
| nine fast rounds and one 8 s round must prevent `go` | `arm6.arm6-1.timing_precondition` | A1 |
| any `go` before `T_6 − 10 s` | `arm6.arm6-1.go_not_before_the_lead` | A2 |
| an off-plan touch with the exact row PASSes; early (served) or late (timeout) FAILs | `off_plan`; `grant_verdicts_exact` | A3, A4, A5 |
| arm 6 served: `.sig`, `grant.allowed`, approved absent, counted false, another reason | `guest_no_signature`; `grant_verdicts_exact` | A6 ×5 |
| missing/negative/fractional wait; a partially populated queued factor; a decline marked approved; a counted unlimited ask; invalid factor values | `grant_verdicts_exact`; `withdrawals_1_and_31` | E1–E5 |
| 31 A identities, or a lone sheet, before B | `drain.trial1-1.A_identities_before_B` | B1, B2 |
| 1 held + 7 refused is PARTIAL; H = 0; 7 identities-blocked | the B classification | B3, B4, B5 |
| eight unfinished requests never certify eight upstream holds; missing operator confirmation proves no prompt | `H = 1`, `unknown = 7`; `drain.trial1-1.B_witnessed_hold` | B8, B9 |
| B at 180000 ms, in either trial | `drain.trial{1-1,2-2}.B_schedule` | B6 ×2 |
| a 45 s park deadline against a 60 s preamble is a rig miss | `drain.trial1-1.B_schedule` ("rig miss, not a daemon failure") | B7 |
| an ask row without factor fields; the sharing master absent | `asks_carry_factor_fields`; `guest.check.stderr` | N1, N2 |
| (arm9-claude, ruling S1) a sheet beyond its push logins | `attempt.arm9-claude-1.sheets_equal_push_logins` | N3 |
| R-J: offset `[-1,+1]`, sample 19.1 vs signal 20 certifies no exit lower bound | `A_no_definitely_pre_signal_exit` stays green (derived); `exit_lower_bound` stays `unavailable` (declared) | R1 |
| a delayed exit sample is not lifetime; liveness is not occupancy | `door_occupancy` stays `unproved` (declared, not derived) | R2 |
| (lens) drain A SIGN rows unbounded: a served K_U SIGN, or one on a foreign connection; a withdrawn one on its own connection stays green | `attempt.drain1-A-1.signs_reconcile_to_withdrawals` | L1 ×3 |
| (lens) arm9-claude inflated with its own login log co-edited | `attempt.arm9-claude-1.logins_match_the_task` (the older checks stay green; asserted) | L2 |
| (lens) a retyped agent request; a row whose payload names the sandbox but whose actor is another | `agent_requests_known_types`; `rows_scoped` | L3 ×2 |
| (§7) a push to another repo; a different ssh path | `push_names_alias_and_repo`; `ssh_path_resolves` | L4, L5 |
| (§7) arm 4's bound wrong, reason right | `attempt.arm4-1.guest_wait_at_least_30s` | L6 |
| (§7) arm 8 refused for a lost factor | `attempt.arm8-1.factor_sandwich` | L7 |
| a failed push after successful signing; a wrong readback commit; the read-only push succeeding or its ref existing; a refused push reporting success; a failed second session push | `attempt.*.guest_git_outcome` | G1–G6 |
| the pack round trip: a flipped byte, a dropped/added file, a wrong `inputs.sha256` | `transcripts.*` | K1–K3, K4 |
| a code change after the flagship | `pin.only_allowlisted_paths_since_the_flagship` | Z0, Z1 ×4 |

The sampler has no gating mutation: it is advisory (§4.1).

## Not checked here

- **Authenticity.** A `query-audit` harvest carries no hash-chain fields, so
  an in-place edit that keeps every row consistent is invisible by
  construction. m65 checks the evidence's internal consistency, not its
  authenticity. Authenticity rests on the committed curation manifest and the
  operator-held raw archive, whose sha256 `M6.5-real-fleet.md` cites.
- **The operator's sightings and screenshots**, `operator-notes.txt` and the
  phone screens. They are witnesses, not machine-checkable rows.
- **The demo takes.** They are non-evidence and were not committed. F's
  reconciliation covered them on the day.
- **Per-loop attribution of B's unfinished SIGNs to grant verdicts.** Verdicts
  carry no connection id. The unfinished-request count is bounded by aggregate
  evidence, never a per-loop join or proof of an upstream hold.
- **Loops 2–8's Bitwarden prompts.** They are not individually witnessed. B1's
  isolated observation anchors at least one hold.
