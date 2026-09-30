# gortyn/6.4b + 6.4c code security review — 2026-09-30

> **Status:** recorded; the fix diff's light pass and the Codex round are
> pending (their sections below are placeholders). **18 unique findings: no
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

The fixes are seven commits on `gortyn/6-security-fixes` plus this record:
each behaviour change its own commit with its splice and a dated close-text
amendment (S2; S3 + S14; S8); the guards and tests grouped with a per-finding
proof table (S4, S5); the documentation grouped by subsystem (the crates'
docs and strings; the PRD and invariants.md; the deep-dives and READMEs).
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
| S7 | minor | confirmed | A tag-28 revocation reaches the NEXT request; an ask already past its check can still spend one use, raise one sheet and sign within one approval timeout | **residual** (`1f575aa0`): stated in the Risks drain remedy and in the invariants delta; destroying the sandbox withdraws at once; a non-auditing validity read would be a separate ruling (O2 forbids a second engine check) | doc |
| S8 | minor | confirmed | The VM guest `/run/proxenos` tmpfs was sized for tag 17 alone (`MAX_FRAME_BYTES + 2 * 4096`); near its ceiling a second notice failed `ENOSPC` and the first stayed for the sandbox's life | **fixed** (`3d120b81`, P6-10 amended): `MAX_FRAME_BYTES + 4 * 4096`, the rationale names the notice | `the_guest_run_dir_holds_the_largest_client_files_and_a_notice_rewrite` (Linux: a real tmpfs at exactly the size, in a fresh user + mount namespace, through the entrypoint's own writer). odin, `tools/fleet/remote-gate fast`: passed at the fix; with the pre-fix size spelled back everywhere, the pin alone red, `exit 84 … agent-refusal: No space left on device (os error 28)` |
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
  naming the sandbox just cut off, and sign on a touch, within one approval
  timeout of the revocation (at most 90 s); the backoff makes it about one
  such ask per sandbox. Destroying the sandbox withdraws its asks at once (a
  use already spent stays spent). Recorded in the PRD's Risks and the
  invariants delta. A non-auditing validity read of the presence capability
  before the spend would be a separate operator ruling.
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

*Pending: the orchestrator runs the review conduct's light pass over the fix
diff and records it here.*

## The Codex round

*Pending: the operator runs the Codex round until CLEAR and records it here.*

## What this changes for 6.5

- **The sheet's text.** A shown recipe name now reads `recipe <name>
  #<12 hex>…`: that phrasing joins call D's four for the operator to
  re-voice before the flagship, and the flagship's sheet check expects it.
  The destination names nothing for a key revoked in EITHER trust store, or
  when a store is past 4 MiB.
- **The notice.** The VM tiers' `/run/proxenos` is two pages larger, so
  near the frame cap the newest notice still wins; the AVF guest's cmdline
  token reads `16793600`. Nothing else in the images changes.
- **The startup line.** It now states the posture's facts: at `on` the door
  asks for a sandbox whose axis is `prompt`. The enrollment step reads the
  factor from the same line.
- **The invariants delta** carries the six S11 gaps, call E's stale-window
  exception, the tag-28 revocation lag and the new tmpfs size; its anchors
  are by headline, and what 6.4a landed is marked LANDED.
- No wire, audit kind, reason, proto or dependency change; kinds stay 60.
