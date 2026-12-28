# gortyn/6.4b + 6.4c code security review — 2026-09-30

> **Status:** recorded; the fix diff's light pass is recorded (5 nits, all
> fixed on `gortyn/6-security-lightpass`); the Codex round is CLEAR after
> one round (ten commits on `gortyn/6-security-codex`, #456; five questions,
> each ruled by the operator). **18 unique findings: no
> critical, no major; 8 minor, 10 nit.** 13 confirmed, 3 downgraded (minor →
> nit), 1 plausible, 1 refuted. Every one is dispositioned on
> `gortyn/6-security-fixes` (sub-PR into `gortyn/phase-6`): 3 behaviour fixes
> (S2; S3 with S14; S8), 2 guards and tests (S4, S5), 9 documentation and
> wording fixes (S1, S6, S10, S11, S12, S13, S15, S16, S17), 2 recorded
> residuals (S7, S9), and 1 refuted (S18). The operator approved the
> dispositions as proposed, with S7 as a documented residual rather than a
> behaviour change.
>
> The ship gate of 6.4b and 6.4c ([PRD](phase-6-touch-approval.md) §Size and
> sessions): the heavy, once-per-phase review of the code-complete
> integration branch, run before any fleet work or 6.5 evidence.
>
> **Read with:** the [PRD](phase-6-touch-approval.md) (the locked decisions,
> the 6.4a–6.4c close texts and the dated amendments this review made) ·
> [`phase-5-code-security-review.md`](phase-5-code-security-review.md) (the
> precedent this record follows).

## What the review covered

A detached snapshot of `gortyn/phase-6` at `11850a09` (the merge of 6.4c's
sub-PR #448), against the merge-base with `main`, `993236b4` (#430, the
planning merge): 6.0's spike (#439), 6.1's factor (#440, #441), 6.2's
legibility half S-a (#442), 6.4a's verdict (#443), 6.4b's lifecycle (#445),
6.4c's door (#448) and their record PRs. 6.3 (the surfaces) and 6.2's S-b
(the VM-tier images) were not in the range. The fixes branch from `b7a24359`,
which adds only the M6.4c record (docs) to the reviewed snapshot.

| Range | What | Size |
|---|---|---|
| `993236b4..11850a09` | gortyn/phase-6 so far (6.0–6.4c), 63 commits | 157 files, +23,975 / −471 |
| the same, code only (`crates/ app/ proto/ macos/`) | | 108 files, +18,046 / −320 |

The code denominators include inline test modules; `Cargo.lock` and docs are
excluded.

## How it ran

Workflow `wf_2fe90f80-b75`, **16 agents**, per the review kickoff's proposal
(`.claude/kickoff-gortyn-6-security-review.md`): **8 lens finders**, one per
lens, three of them on **Fable 5.1** (lenses 1, 3 and 4, the highest-stakes)
and the rest on Opus 5.5; a dedup pass; then **8 adversarial Opus 5.5
verifiers**, each told to refute its findings against the tree. All agents
were read-only, so every finding was argued from the tree, not executed.
Execution came with the fixes: each behaviour fix's pin went red under a
one-edit splice of the fix (the table below). The 18 raw findings were 18
unique ones: no two lenses reported the same defect.

| Lens | Model | Raw | Result |
|---|---|---|---|
| 1 — ordering and cancellation | **Fable 5.1** | 1 minor | the lifecycle's order holds end to end; S6 |
| 2 — the tenant and the relay gate | Opus 5.5 | 1 nit | the tenant never reaches the approval entry; both registry-gated relays refuse the four; S12 |
| 3 — the notice writers | **Fable 5.1** | 2 minor | no guest byte reaches the file and no link is followed; S8, S9 |
| 4 — the helper boundary | **Fable 5.1** | 1 minor, 1 nit | the protocol, nonce and domain hold; S1, S18 |
| 5 — the axis and the recipe field | Opus 5.5 | 1 minor, 1 nit | absent is `deny` on every decode path, attenuation never widens; S7, S16 |
| 6 — posture and coverage | Opus 5.5 | 1 nit | `audit` never shows a sheet; the three tiers and the hint are exact; S13 |
| 7 — the sheet's text | Opus 5.5 | 2 minor, 1 nit | no raw guest byte on the sheet; S2, S3, S14 |
| 8 — the normative text | Opus 5.5 | 4 minor, 2 nit | every count and set moved together, kinds 60; S4, S5, S10, S11, S15, S17 |

**What the lenses checked and found sound** (from their coverage notes,
abridged; 182 items in all):
- *Lens 1 (33):* the order classify → line → backoff → permit → fresh
  standing-first pass → sheet facts → readiness → spend-last → sheet →
  answer → verify → recheck → row; standing signs never queue; H1's one
  place per sandbox and its yield order; H2 waits and never refuses or delays
  another sandbox; the Q10 streak; nothing spends the allowance before
  `ready`; a queued exit spends nothing and still writes a row; no `select!`
  wraps a spend; the spend's own result before a retained withdrawal
  (R2-Q03); nothing awaits between the answer and the verify or the recheck
  (Q03, R2-Q02); `approved` only after a verified signature and a failed
  recheck (R2-Q05); `counted` absent on a ledger error (Q01); EOF and
  shutdown observed at every cancellable wait; panic safety under the permit.
- *Lens 2 (25):* routing on the requester TYPE, so only the self seat reaches
  the entry; the tenant's one verdict call holds no approval state and its
  coverage passes no hook; `verify` never makes a record askable; the relay
  gate's exact match and both exclusion lists; the tag-102 relay's; the
  counts (45 − 5 − 4 = 36; 16 − 4 = 12) and the refusal-budget arithmetic.
- *Lens 3 (18):* both writers stage under fresh random names with `O_CREAT |
  O_EXCL | O_NOFOLLOW`, fchmod, rename by entry; container writes serialized
  and uncancellable; the container guest's bind is read-only; the in-guest
  writer's syscalls are on the seccomp allow-list; no guest byte but the
  fingerprint reaches the line; row → notice → answer at both refusal sites;
  the VM slot coalesces and leaks nothing.
- *Lens 4 (22):* the version line, line caps, silence bounded at every read
  and write, the closed `failed <kind>` set, the strict `ok` signature, the
  nonce drawn per ask and never persisted, the length-prefixed domain, the
  approved frame IS the forwarded frame, the helper verifies the key it
  loaded, the Swift error classification G3 measured, the enrollment read's
  file checks, `kill_on_drop` dismissing the sheet.
- *Lens 5 (24):* tag 28 decodes absent as `deny` and an unknown rung fails
  closed; the in-place encoding; every decode through `decode_grant`; the
  rank order and attenuation's refusal to widen; O2's one judgment; the pass
  stays unconstructible; `deny` is structurally no factor; `recipe_launch`
  pre-issues exactly the recipe's rung; field 27's refusals.
- *Lens 6 (18):* `audit` takes no line, permit or helper and writes no
  notice; `off` reads nothing; Q13's three tiers from two reads in one
  context; an exhausted standing record keeps its tier; the hint texts match
  R2-Q11 byte for byte and ride only an enforcing posture; the tenant and the
  forwarding doors never carry the hook.
- *Lens 7 (20):* the only guest strings on the sheet are the user and
  namespace the verdict judged; the rule's charset keeps every token from
  breaking the quoting; one operation for the facts, the spend and the
  recheck; the any-user mark; the recipe by stored hash; the 48-bit prefix;
  the caps (worst case 470 of 511 before S3's prefix); every lookup failure
  falls back.
- *Lens 8 (22):* kinds 60 and no new `// AUDITED:` marker; the 16 denial
  reasons, the 45 agent reasons and the gloss bijection; the field numbers;
  the factor vocabularies; the timeout set; the rung's one mapping; tag 18
  appended; no new IPC tag, migration, template or grant format.

## Findings and dispositions

The fixes are eight commits on `gortyn/6-security-fixes` plus this record:
each behaviour change its own commit with its splice and a dated close-text
amendment (S2; S3 + S14; S8); the guards and tests grouped with a per-finding
proof table (S4, S5); the documentation grouped by subsystem (the crates'
docs and strings; the PRD and invariants.md; the deep-dives and READMEs);
and `1cda3962`, after this record, a doc follow-up to S8 that CI's Linux
`doc` step asked for.
Each macOS splice ran on the fix's working tree before its commit (the
committed code is that tree), selected exactly the tests named, rebuilt the
spliced crate, failed on the named assertion, and was restored byte for byte
(runner: `.claude/logs/secfix_splices.py`, gitignored). S8's pin is
Linux-only and was spliced on odin's real Linux gate.

| ID | Severity | Verdict | Finding | Disposition | Pin and splice (panoptest `discriminate` run) |
|---|---|---|---|---|---|
| S2 | minor | confirmed | The sheet's destination lookup returned on the FIRST `known_hosts` file naming the proved host key, so an `@revoked` line in `/etc/ssh/ssh_known_hosts` never beat a stale name in `~/.ssh/known_hosts`; a file past the 4 MiB cap was cut silently | **fixed** (`6957b977`, P6-24 amended): every listed file is read before deciding; a revocation in ANY file names nothing; else the first file's name; a file past the cap names nothing | `the_destination_comes_from_the_operators_stores_by_host_key`, now over two real stores: returning on the first file's name (`20260930-203428Z-14851-000000`); a revocation ignored across files (`20260930-203514Z-16574-000000`); a revocation clearing only earlier names, the reverse order alone (`20260930-203606Z-17199-000000`); a silent cut (`20260930-203520Z-16810-000000`) |
| S3 | minor | plausible | O3's rule admits ASCII look-alikes (`cIaude-code`), case variants and reused names, which rendered verbatim with no unforgeable part; the module doc claimed no look-alike could pass | **fixed** (`af6d3211`, P6-24 and the drafted sheet amended): a shown recipe name always carries its stored content-hash prefix (`recipe claude-code #3f9a1c2d4e5f…`, +15 characters, still within 511); the doc corrected. Still PLAUSIBLE: the glyphs on the real sheet are 6.5's flagship to see | `the_recipe_hash_is_the_unforgeable_part` (a look-alike, a case variant and a reused name, each rule-passing, each differing in the prefix); a shown name alone (`20260930-204130Z-19650-000000`, both S3's and S14's pins red) |
| S4 | minor | confirmed | The cancelling-combinator tripwire's needles missed phase 6's two spending entries (`self_seat_verify`, `self_seat_spend`) at all five call sites, and its three-line lookback missed a `select!` whose arm sits further below | **fixed** (`83dba4c2`): five needles; every async `GrantPlane` entry must match one (scraped); comments and literals blanked; a call anywhere inside a `select!`/`timeout(` is an offender | `no_daemon_call_site_wraps_a_verdict_in_a_cancelling_combinator`: the ask's classification wrapped in a withdrawal `select!`, nine lines below it (`20260930-205800Z-27659-000000`); `.self_seat_spend(` dropped from the needles (`20260930-205819Z-27956-000000`); the lexer's own table `the_combinator_scan_reads_code_not_comments_or_literals` |
| S5 | minor | confirmed | 6.4b's call E (the stale window never withholds a row recording a spend or an approval) had no pin, contradicted invariants.md's stale-window rule, and cited the mesh refusal-budget rule | **fixed** (`83dba4c2`; `1f575aa0` for the delta line and call E's corrected citation in P6-20) | `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`: `records_spend` dropped (`20260930-205825Z-28117-000000`) |
| S7 | minor | confirmed | A tag-28 revocation reaches the NEXT request; an ask already past its check can still spend one use, raise one sheet and sign; the timeout starts at enqueue, after initial enrollment and classification (SC-Q03) | **residual** (`1f575aa0`): stated in the Risks drain remedy and in the invariants delta; destroying the sandbox withdraws at once; a non-auditing validity read would be a separate ruling (O2 forbids a second engine check) | doc |
| S8 | minor | confirmed | The VM guest `/run/proxenos` tmpfs was sized for tag 17 alone (`MAX_FRAME_BYTES + 2 * 4096`); near its ceiling a second notice failed `ENOSPC` and the first stayed for the sandbox's life | **fixed** (`3d120b81`, P6-10 amended; `1cda3962`, its doc follow-up: the run-dir writer S8 made public linked a private item, which CI's Linux `doc` step refused): `MAX_FRAME_BYTES + 4 * 4096`, the rationale names the notice | `the_guest_run_dir_holds_the_largest_client_files_and_a_notice_rewrite` (Linux: a real tmpfs at exactly the size, in a fresh user + mount namespace, through the entrypoint's own writer). odin, `tools/fleet/remote-gate fast`: passed at the fix; with the pre-fix size spelled back everywhere, the pin alone red, `exit 84 … agent-refusal: No space left on device (os error 28)` |
| S10 | minor | confirmed | `harness-recipes.md`, `sandboxing.md` and three READMEs still called tag 28 presence-only and every listed comment the bare fingerprint | **fixed** (`1c1d7891`) | doc |
| S11 | minor | confirmed | The drafted invariants delta missed six as-built changes and re-listed items 6.4a had landed; its anchors had drifted | **fixed** (`1f575aa0`): the six gaps, LANDED marks, headline anchors, the section named | doc |
| S1 | minor → nit | downgraded | The approval helper is exec'd per ask from proxd's directory; N12's warning covers that directory as the client binary's but never names the helper, the one host executable a sandbox can trigger on demand | **fixed** (`1b3d970c` the warning's text and doc; `1f575aa0` invariants.md) | doc |
| S6 | minor → nit | downgraded | At `audit` a would-be ask behind a gone caller spends; P6-21's addendum said every later sign is withdrawn | **fixed** (`1f575aa0`): the addendum names its posture (`on`); `audit` spending is O5's parity | doc |
| S9 | minor → nit | downgraded | A container notice write racing teardown can leave one file and its directory under the state dir until the next `reconcile_at_startup` (6.2's F7) | **residual** (`1f575aa0`, a clause on P6-9) | doc |
| S12 | nit | confirmed | `LOCAL_ONLY_REASONS`' rustdoc (and P6-16's close text) said EVERY peer-reason relay refuses the four; two ungated peer-refusal paths print a peer's words | **fixed** (`1b3d970c`; `1f575aa0` P6-16 and the delta): both REGISTRY-GATED relays; the two ungated paths named | doc |
| S13 | nit | confirmed | The startup approval line said the door asks at every posture; `main.rs`'s comment still said nothing asks | **fixed** (`1b3d970c`): the line states each posture's facts and carries the posture | doc (log text) |
| S14 | nit | confirmed | A recipe named `unknown` rendered the `recipe unknown` read-failure fallback's exact words | **fixed** with S3 (`af6d3211`) | `a_recipe_named_unknown_never_reads_as_the_read_failure`; S3's splice (`20260930-204130Z-19650-000000`) |
| S15 | nit | confirmed | Two doc comments had the spend FOLLOW the approval | **fixed** (`1b3d970c`) | doc |
| S16 | nit | confirmed | `recipe register --agent-approval`'s help still said `prompt` is inert | **fixed** (`1b3d970c`) | doc |
| S17 | nit | confirmed | The PRD's data inventory omitted `factor_failure` | **fixed** (`1f575aa0`) | doc |
| S18 | nit | refuted | The helper's control-character set (Cc + Cf) differs from proxd's (Cc) | **refuted**, nothing to do (below) | — |

## The operator's approval

The dispositions above were proposed in one brief and approved by the
operator on 2026-09-30, about 13:05, verbatim: **"Looks good, continue."**
(the dispositions as proposed; S7 as a documented residual, not a behaviour
change). No arbiter ruling was needed while the fixes were built: the brief
settled every question the build met.

## Residuals

- **S7 — the tag-28 revocation lag.** The capability is judged once per
  request at the door (the ONE site; O2 forbids a second engine check), so a
  revocation or an expiry reaches the sandbox's NEXT request. An ask already
  past its check can still take the permit, spend one use, raise one sheet
  naming the sandbox just cut off, and sign on a touch. The approval deadline
  is one configured timeout (at most 90 s) from enqueue, after initial
  enrollment and classification; those earlier awaits establish no finite
  revocation-to-sheet bound. Backoff delays unanswered asks; it does not
  guarantee only one post-revocation ask per sandbox. Destroying the sandbox
  signals withdrawal for its asks (a use already spent stays spent). Recorded
  in the PRD's Risks and the invariants delta. A non-auditing validity read of
  the presence capability before the spend would be a separate operator
  ruling. *Corrected 2026-09-30 (the gortyn/6 security Codex review,
  SC-Q03):* the operator approved correcting these timing claims only;
  the one-check behaviour is unchanged.
- **S9 — a container notice write racing teardown** (6.2's F7). A write
  already on the blocking pool when teardown removes the control dir can land
  its staging file between `remove_dir_all`'s listing and its `rmdir`,
  leaving one notice file and its directory under the daemon-private
  `<state_dir>/sandbox-sockets/` until the next `reconcile_at_startup`. A
  microseconds-wide window; no authority, functional or cross-sandbox effect.
  Recorded as a clause on P6-9.

## The refuted finding

- **S18.** The helper refuses a sheet line with a control character by
  `CharacterSet.controlCharacters` (general categories Cc and Cf), proxd's
  `SheetText::new` by `char::is_control` (Cc). The sets differ, but the
  helper's is a strict superset, so any divergence fails closed, and the byte
  caps agree (2048 each). No text can reach the divergence: every dynamic
  string passes O3's ASCII rule or is replaced by fixed text whose only
  non-ASCII characters are `—` and `…`, and the property twin
  `any_records_render_a_bounded_printable_sheet` pins every character of the
  line to that set. Nothing to fix.

## The fix diff's light pass

The review conduct's light pass (the review kickoff's step 4). An independent
Opus 5.5 reviewer, launched by the orchestrator on 2026-09-30 at about 15:15
PDT, read `b7a24359..1cda3962` at tree `fc33d37a` (the merge of #451, the
same tree as `1cda3962`): the eight fix commits and this record. It was
read-only (git, grep, sed and Read; nothing executed), so every claim was
argued from the tree.

**Result: 5 defects, all nit; no critical, major or minor.** Every fix does
what its disposition says. No guard was weakened, and no audit row, wire
shape, proto or dependency changed. The record's counts and run ids check
out. The orchestrator dispositioned the five under the operator's standing
approval of the review's dispositions ("Looks good, continue."). All five are
fixed on `gortyn/6-security-lightpass`, a sub-PR into `gortyn/phase-6`, in
three commits. D5 is its own commit, a behaviour change (display only) with
its splices and a dated P6-24 amendment. D1 and D2 are grouped, with a
per-finding proof table. D3 and D4 ride the commit that fills this section.
Each proving splice ran on the fix's working tree before its commit, selected
the one test, rebuilt the spliced crate and failed on its named assertion, and
the file was restored byte for byte (checked by hash). D1's contrast run
spliced the pre-fix file the same way, and its test passed. No arbiter ruling
was needed: the dispositions settled every question the build met.

| ID | Finding | Disposition | Pin and splice (panoptest `discriminate` run) |
|---|---|---|---|
| D1 | S4's safety floor (`calls >= 9`) could not catch the regression it exists for. With comments and literals blanked, the needles match 14 lines in the daemon's `src/`: the nine production grant-plane calls, the factor's `public_key.verify(` in `ask.rs`, and four in tests. So a lexer slip that blanked all of `ask.rs` (five matches) left exactly nine and passed | **fixed** (`8cf36d02`): the exact count per file (14 lines in 7 files), with the breakdown in the comment; a new call site changes the table on purpose | `no_daemon_call_site_wraps_a_verdict_in_a_cancelling_combinator`: `ask.rs`'s code blanked in the scan (`20260930-223252Z-85117-000000`). The same splice against the old floor passed (`20260930-223329Z-85468-000000`, `violated` as expected), which is the defect |
| D2 | S13's startup line still overstated. At `on` it said the door asks, with `factors=[]` beside it; at `audit` it said a would-be ask spends a use. P6-23 asks only with axis `prompt` and a factor enrolled (`audit` judges both, Q06) | **fixed** (`8cf36d02`): both texts state the axis, factor and helper conditions. They don't branch on them, because the enrollment is read per ask and the fields beside the text show the boot state | doc (log text) |
| D3 | S6's amendment said a would-be ask spends "like a counted standing record at every posture"; at `off` the seat's own sign is not evaluated and nothing is spent | **fixed** (with this section): "at every evaluating posture (`audit`, `on`)" | doc |
| D4 | This record was one commit stale: it said "seven commits", and S8's row lacked `1cda3962` (S8 made `publish_run_file` public, and its doc linked a private item, which failed CI's Linux `doc` step; neither the macOS gate nor odin's fast gate runs a Linux doc tier) | **fixed** (with this section): "eight commits", `1cda3962` named on S8's row, and this section filled | doc |
| D5 | A revoked FLEET-SEAT key still got its seat name on the sheet. The pin-store lookup returned before any `known_hosts` file was read, so an operator `@revoked` line for a pinned seat key still named the seat. Yet the guest's derived `known_hosts` keeps operator revocations for a seat, and `destination`'s doc said every file is read before anything is decided. Pre-existing, and outside S2's disposition as written | **fixed** (`785ce23f`, P6-24 amended), as the completion of S2's approved disposition: the seat is named only once every store is read, and a revocation in either store, or a store past the cap, names nothing, a seat included (the derivation withholds a seat's pins too when a revocation could go unprocessed) | `the_destination_comes_from_the_operators_stores_by_host_key`, now with a pinned seat: the seat looked up before the stores, S2's as-built order (`20260930-222741Z-80786-000000`, red on the revocation in the operator's store); a store past the cap still naming a seat (`20260930-222808Z-81116-000000`) |

**Not taken:** aligning the PRD's drafted sheet (§The normative surface,
"Drafted texts") with S3's prefix in place. It is optional: the drafted quote
still shows the pre-S3 text, with the dated amendment directly below it, which
fits the amend-in-place convention.

**What the light pass checked and found sound** (from its report, abridged):
- *S2:* every file is read before deciding; `Revoked` in any file wins; the
  cap is detected by reading cap + 1, and a cut file names nothing; a missing
  or unreadable file is skipped as the guest derivation skips it; the tests
  cover both orders, first-file-wins, a later-only name, the exact cap, cap +
  1 and a later file over the cap; the four run ids match the commit, the PRD
  and this record.
- *S3 + S14:* the prefix is added only beside a name that passes the rule;
  the rule forbids `#`, space and `…`, so the prefix cannot be forged; the
  worst case is 485 of 511 (470 + 15, as recorded).
- *S8 and the `publish_run_file` export:* 16777216 + 4 × 4096 = 16793600, or
  4100 pages against the 4099 needed; the AVF pin still measures 1,120 bytes;
  the Firecracker literal and its integration test's formula moved together;
  Debian's `linux-image-cloud-arm64` uses 4 KiB pages; every `unsafe` has a
  `// SAFETY:`. The
  writer is re-exported only on Linux and doc-hidden, its only outside use is
  the Linux-only sizing test, and nothing normative widened.
  Superseded by release-readiness refusal legibility (`future/0214`, #812),
  2026-11-04: the tmpfs also holds the egress refusal notice and a rewrite of
  it, so `GUEST_RUN_DIR_TMPFS_BYTES` is `MAX_FRAME_BYTES + 4 * 4096 + 2 *
  EGRESS_NOTICE_PAGE_BYTES` = 16867328 at that head. The AVF pin's recorded
  boot line had its token remapped to the new value, not re-captured; the
  live re-capture is owed (`owed/release-readiness/t13/55`).
  Superseded again 2026-12-27 (`future/0214`): the SSH notice holds one line
  per key and reason, with room for its largest file twice: 17408000.
- *S4's lexer:* it blanks nested comments, strings, raw and byte-raw strings,
  escapes and char literals, and keeps lifetimes and labels as code; every
  `pub async fn` in `grant_plane.rs` matches a needle; the ask's four
  `select!` blocks wrap reads only. A text scan has inherent blind spots (a
  future created before the combinator, a wrap through a helper, a
  combinator it does not look for); no spending call uses any of these
  today, and its false positives fail loudly, the safe direction.
- *S5:* the pin exercises `records_spend` with the window's stale row already
  consumed; the corrected citation is right.
- *S13, apart from D2:* `log_startup` has one caller; the posture is fixed at
  construction; both platform branches log it; nothing parses the old line.
- *S1, S7, S9, S10, S11, S12, S15, S16, S17:* with S7's timing correction
  above (SC-Q03), the texts match the code and the
  dispositions; S11's headline anchors, cited symbols, tests and LANDED
  commits resolve; S12's two ungated paths exist as described.
- *The record's numbers:* 8 minor and 10 nit; 13 confirmed, 3 downgraded, 1
  plausible, 1 refuted; the lens tallies and the 182 sound items add up;
  every run id matches; the range figures reproduce (63 commits, 157 files,
  108 code files); `b7a24359` adds docs only.

## The Codex round — 2026-09-30

An independent Codex review (GPT-6 Astra, run by the operator in the Codex
TUI) read the branch at `b23137c2`, after the fixes and the light pass. It
followed the brief's nine trust boundaries and checked its list of
statements and numbers. Its verdict was CLEAR after one round, with ten
commits (`b23137c2..6f4bddc6`, #456). It raised five questions, and the
operator answered all of them during the round. It also fixed five defects
without asking (SC-F01 to SC-F05).

Codex's own sandbox refused the gate twice: first the tests' local socket
binds, then the `AF_ROUTE` socket the mesh tests open. The operator then let
it run the test commands, and `git add`/`git commit`, outside the sandbox.
Its file edits stayed inside.

The questions:

- **SC-Q01, the teardown order.** P6-20's close text and the ask's module
  doc said every exit settles the streak first, then drops the helper. In
  the code the helper goes first: `PendingAsk::ask` consumes the pending
  ask, so its child is dropped as the run ends, before `line.settle` runs.
  The operator ruled that the relative order is not a requirement. Three
  things are required, and the code does all three:
  - the streak settles before the line is released;
  - the helper is dropped before the sheet permit is released;
  - the row is written only after both permits.

  The module doc and a dated P6-20 correction now say so (`d735facf`).
- **SC-Q02, the drop-before-permit pin.** Nothing pinned that order.
  Delaying the helper's drop 250 ms past its answer left all 517 daemon
  tests green. The operator approved a third test-only hook, beside 6.4b's
  `on_sheet` and `on_answer`: an observer that fires after the child is
  dropped. The new pin
  `the_helper_drops_while_the_sheet_and_line_permits_are_held` asserts that
  both permits are still held at that point, across approval, decline,
  failure, timeout and withdrawal (`ab4d75e3`).
- **SC-Q03, S7's time bound.** The residual said an ask already past its
  tag-28 check could raise a sheet within one approval timeout of the
  revocation, at most 90 s. In fact the timeout starts at enqueue, after the
  initial enrollment read and classification, and a stalled blocking pool
  can delay those indefinitely. The operator ruled documentation only. S7
  above, the PRD's Risks and the drafted delta now state the enqueue-based
  deadline (`eab6ef4a`).
- **SC-Q04, a detached spend's lost row.** Egress and SSH admission ran the
  spending verdict in a detached task but wrote its audit row from the
  caller. A caller cancelled during a held spend therefore left one use
  consumed and no row, against invariants.md's rule that a disconnected
  client never leaves a consumed use unobserved. This predates phase 6, and
  the operator ruled to fix both paths here. Each detached task now owns its
  verdict through the append (`ec1c1c69`). The pins are
  `a_cancelled_egress_caller_keeps_the_completed_spends_row` and
  `a_cancelled_admission_caller_keeps_the_completed_spends_row`.
- **SC-Q05, the sheet's any-user mark.** The mark came from rereading the
  live set after the spend. A same-id narrowing during the ledger await
  could therefore hide `(any user permitted)`, although the use came from
  the broader binding. After talking through the trade-offs, the operator
  ruled that the sheet describes the spent allowance, as P6-24 says.
  `ApprovalSpend::Pending` now carries the spent binding's `any_user`; the
  post-answer recheck still enforces the current binding (`6f4bddc6`).

Fixed without a question:

- **SC-F01.** The enrollment reread under the sheet permit awaited the
  blocking pool directly. A saturated pool could therefore hold the
  daemon-wide permit past a withdrawal or the deadline. The reread now sits
  in the same biased withdrawal-then-deadline `select!` as the other reads
  (`16a21352`).
- **SC-F02.** A denial's `human_in_loop` was reread from the live set after
  the ledger await, so replacing or removing the deciding record could
  change or erase the mark. The walk now returns the deciding record's mark
  with the denial, and `SelfSeatDenial` gains `human_in_loop` (`aff9cf6c`).
- **SC-F03, SC-F04, SC-F05.** Three pins that a mutation survived now
  discriminate:
  - the pre-phase-6 recipe hash is checked against an independent fixture
    encoded at the merge-base (`27454ffa`);
  - the standing-fallback pins start from a nonzero streak (`7f10a956`);
  - the stale-set pin covers an unlimited approval (`44db2a81`).

Each behaviour change carries a dated PRD amendment. Each new or repaired
pin was spliced red through the `discriminate` suite: eight runs, all MET:

- `20261001-040537Z-52940-000000`
- `20261001-041821Z-67135-000000`
- `20261001-043002Z-77664-000000`
- `20261001-043744Z-85324-000000`
- `20261001-044857Z-92734-000000`
- `20261001-045339Z-145-000000`
- `20261001-050550Z-15030-000000`
- `20261001-051439Z-33599-000000`

No wire, proto, audit kind, reason or dependency changed; kinds stay 60.

Codex also checked the brief's claims against the tree, and they held:

- the review's counts: 8 minor and 10 nit; 13 confirmed, 3 downgraded, 1
  plausible and 1 refuted; 182 sound items;
- both range figures;
- the sheet's 485-character worst case;
- S8's 4100 pages;
- D1's 14 lines across seven files;
- 60 kinds across #451 and #452;
- the reason arithmetic: the agent relay passes 45 − 5 − 4 = 36 and the SSH
  dial relay 16 − 4 = 12.

It did not run Linux, live AVF, a real Touch ID sheet or the live drain;
those stay owed to 6.5.

The driving session confirmed each commit: signed, carrying the `GPT-6
Astra` trailer, and nothing pushed during the round. It read every
production diff and re-ran the full gate, the no-mesh clippy, the tracker
lint and the evidence validation on `6f4bddc6`. All passed, and workspace
nextest ran 2,858 tests, all passing, with 16 skipped.

On the record's branch, the driving session added one hardening commit
of its own (`02b67fd4`). The any-user value an allowance carries is now
an exhaustive match over the binding kinds, so a future binding that can
cover a sign must decide it. The two kinds that never cover a sign keep
the conservative `true` that the replaced reread gave them.

## What this changes for 6.5

- **The sheet's text.** A shown recipe name now reads `recipe <name>
  #<12 hex>…`: that phrasing joins call D's four for the operator to
  re-voice before the flagship, and the flagship's sheet check expects it.
  The destination names nothing for a key revoked in EITHER trust store, or
  when a store is past 4 MiB, a pinned fleet seat's key included (the light
  pass's D5).
- **The notice.** The VM tiers' `/run/proxenos` is two pages larger, so
  near the frame cap the newest notice still wins; the AVF guest's cmdline
  token reads `16793600`. Nothing else in the images changes.
  Superseded by release-readiness refusal legibility (`future/0214`, #812),
  2026-11-04: the token now reads `16867328` (the S8 line above); since
  2026-12-27 `17408000`.
- **The startup line.** It now states the posture's facts and their
  conditions: at `on` the door asks for a sandbox whose axis is `prompt` when
  a factor is enrolled and the helper is present (the light pass's D2). The
  enrollment step reads the factor from the same line.
- **The invariants delta** carries the six S11 gaps, call E's stale-window
  exception, the tag-28 revocation lag and the new tmpfs size; its anchors
  are by headline, and what 6.4a landed is marked LANDED.
- **The Codex round** changes no sheet phrasing, notice text, startup line
  or image. Its fixes are inside the daemon and the verifier: the
  enrollment reread honours withdrawal and the deadline (SC-F01), a
  denial row keeps the deciding record's mark (SC-F02), egress and
  SSH-admission rows survive a cancelled caller (SC-Q04), and the
  any-user mark describes the spent binding (SC-Q05).
- No wire, audit kind, reason, proto or dependency change; kinds stay 60.
