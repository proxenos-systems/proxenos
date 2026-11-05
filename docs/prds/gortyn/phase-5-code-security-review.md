# gortyn/5.3 code security review — 2026-09-28

> **Status:** recorded. **15 unique findings: no critical, no major; 4 minor,
> 11 nit.** 12 confirmed, 1 plausible, 2 known residuals. Every one is
> dispositioned on `gortyn/5.3-review-fixes` (sub-PR into `gortyn/phase-5`):
> 13 fixed, U2's backend half filed as `future/0155`, and U4 and U14 recorded
> as residual clauses in P5-7. Two operator rulings (U1, U2). The fix diff's
> own light pass (6 agents) raised 31 findings, 23 of which survived its
> skeptic (5 minor, 18 nit). All were fixed before the commits but one
> amendment clause, which the Codex round caught; the one engine-level shape
> the light pass surfaced is filed as `future/0156`. The Codex round (GPT-6
> Astra, four rounds to CLEAR) found no code defect; its documentation
> corrections are recorded below.
>
> 5.3's ship gate ([PRD](phase-5-sandbox-mesh-ssh.md) §Milestones and gates):
> the heavy, once-per-phase review of the code-complete `.mesh` egress branch,
> run before any fleet work or 5.4 evidence.
>
> **Read with:** the [PRD](phase-5-sandbox-mesh-ssh.md) (the locked decisions,
> the ladder and two-door tables, the 5.1–5.3 close texts, and the amendments
> this round made) ·
> [`phase-3-code-security-review.md`](phase-3-code-security-review.md) (the
> precedent this record follows) ·
> [`phase-4-threat-model-review.md`](phase-4-threat-model-review.md).

## What the review covered

The code under review is identical at the integration head `2d00455a` and the
5.3 code head `afbda3b7`: no `crates/`, `app/` or `proto/` diff separates them.

| Range | What | Size (code only: `crates/ app/ proto/`) |
|---|---|---|
| `8a17e685..afbda3b7` | 5.3, the branch (8 commits) | 29 files, +3,644 / −224, of which ~2,000 are the two new test files `mesh_branch.rs` and `mesh_tests.rs` |
| `61cec441..2d00455a` | the whole of gortyn/phase-5 so far (5.1–5.3) | 62 files, +7,206 / −401 |

The denominators include inline test modules; `Cargo.lock` and docs are
excluded.

## How it ran

A workflow of **28 agents**, per the operator's ruling of 2026-09-28: 20–30
subagents, Opus 5.5 except at most three on Fable 5.1, for the
highest-stakes lenses. All agents were **read-only**: no edits, no cargo, no
git state changes. So every finding was **argued from the tree, not
executed**. Execution came with the fixes: each fix's pin went red under a
one-edit splice of the fix (the table below).

- **12 finders**, one lens each (the kickoff's seven, with lenses 2, 3 and 5
  split, plus two cross-cutting finders).
- **1 triage agent** merged duplicates across lenses. It was allowed to drop
  only restated known residuals, and it dropped none.
- **15 adversarial verifiers**: one per unique finding for the top 14, and
  one batch verifier for U15. Each was told to refute the finding against the
  tree, defaulting to refuted.

| Lens | Model | Raw | Result |
|---|---|---|---|
| 1 — the sole off-box byte path | **Fable 5.1** | 1 nit | clean: no route to the resolver; classification and matching cannot disagree; both egress bounds hold on the branch; U7 |
| 2a — the `SshDial` rung's value | Opus 5.5 | 1 minor | the required set is always exactly `{seat}`; U1 |
| 2b — reaching an undeclared uuid | Opus 5.5 | 0 | clean: one canonical spelling at every hop; the dialer resolves only through the installed snapshot |
| 3a — pins never written; a fault never read as unpinned | **Fable 5.1** | 0 | clean (below) |
| 3b — the guest's derived `known_hosts` | Opus 5.5 | 1 nit | Q3/Q7/Q10 hold over the whole emitted file; U8 |
| 4 — gating | Opus 5.5 | 1 nit | posture before any mint, the raw-create refusal and the shape rule's doors hold; U13 |
| 5a — the cap's accounting | Opus 5.5 | 0 | clean: no leak on any error path; atomic acquisition; one semaphore per registration |
| 5b — a slot freeing early | **Fable 5.1** | 2 nits | clean: Q1 holds, the slot moves into the detached task at the enqueue and drops after the stream; U14, U15 |
| 6 — attribution and audit | Opus 5.5 | 2 nits | `actor_sandbox` lands where required and nowhere else; the reason set is appended only; U1, U6 |
| 7 — the registry-trait churn | Opus 5.5 | 1 minor | every backend threads the id and the owner; U2 |
| X — the normative-text delta | Opus 5.5 | 1 minor, 5 nits | U3, U6, U7, U9, U10, U11 |
| X — the seam's composition | Opus 5.5 | 2 minors, 1 nit | U4, U5, U12 |

**Reading the yield.** 18 raw findings over 12 lenses is 1.5 per lens. The
house calibration puts a frozen, vector-pinned crate at ~0.5 and a substrate
with real defect supply at ~3.67. None of the 18 is in a security boundary:
the three Fable lenses, pointed at the boundaries (the off-box path, pin
writes, an early slot free), returned three nits between them.

**What the clean lenses checked** (from their coverage notes, abridged):
- *Lens 1:* every exit of `serve` from the head parse to the dial. The only
  socket-opening sites in the sandbox crate are the seam's `dial` and the TCP
  arm's `TcpStream::connect`, and `mesh_leg` is `None` iff the host is not
  claimed. The suffix claim was worked through uppercase, trailing dots, the
  bare `mesh`, `:port` variants, bracketed and IDNA lookalikes, userinfo and
  absolute-form targets; each is claimed and refused, or unclaimed and
  unadmitted. No guest byte crosses before the 200, and no server byte before
  verify.
- *Lens 3a:* no mutating `SshPinStore` method is reachable from the branch
  or the adapter; `verify_only` has no write path. The precheck runs before
  any dialer call. `pinned_keys` and `verify_only` parse identically. An
  empty served set cannot verify vacuously. A pin removed or replaced between
  precheck and verify is a step-8 502. One recorded exposure was noted and is
  not worse than recorded: under a writable state-dir bind (N12 warns at
  create and names the pin store), a sandbox could pin a declared seat itself.
  Superseded in part by release-readiness refusal legibility (`future/0214`,
  #812), 2026-11-04: a pin removed or replaced between precheck and verify is
  now a step-8 `403 Forbidden (proxenos: mesh_host_key_unverified)`, and a
  verify that could not run a step-8 `502 … mesh_dial_failed` (the operator's
  Q3c ruling); the branch still never writes a pin.
- *Lens 5a:* the owned permit drops on every error path (dial error,
  mismatch, verify fault, a guest disconnect mid-dial, a failed 200, destroy
  mid-stream). `try_acquire_owned` is atomic on the one `Arc<Semaphore>` that
  every registry clone shares.
- *Lens 5b:* exactly two production `open_ssh` callers (the adapter passes
  the slot, the host door `None`); no timeout, abort or `select!` wraps the
  dial; `DialedStreamGuard` drops `inner` before `_slot`.

## Findings and dispositions

The fixes are one commit (the operator's call: one commit unless a split has
a reason), except U2's `recipe_launch` change, which has its own commit: it
changes launch-failure behaviour for every recipe, not only `.mesh` ones.
Every splice run below ran on the final tree: it selected exactly one test,
which failed, on a fresh build of the spliced crate, and the file was
restored byte for byte afterwards (the runner is
`.claude/gortyn-5.3-s3/splices.py`, gitignored).

| ID | Severity | Verdict | Finding | Disposition | Pin and splice (panoptest `discriminate` run) |
|---|---|---|---|---|---|
| U1 | minor | confirmed | The P5-14 WARN stated "its launching session closed" as fact even when an owner revoked only the `SshDial`, and one per-sandbox flag let that revoke spend the WARN a later session close owed | **ruled:** once per capability; the text states facts (the grant, what it refuses, the recorded reason, or that the reason could not be read) | `a_revoked_warn_is_once_per_capability_and_states_facts`; a flag shared across the rungs (run `20260928-092613Z-21174-000000`); the old assumed cause (run `20260928-092625Z-21832-000000`) |
| U2 | minor | plausible | Every backend registers the egress entry before the fallible `sandbox.created` append, and on its error returns with no teardown; `recipe_launch` left its pre-issues live | **ruled:** `recipe_launch` revokes every pre-issue on a failed create; the backend half is `future/0155` | `a_failed_create_revokes_the_launchs_pre_issues` (the revoke removed, run `20260928-092732Z-23851-000000`); `a_failed_create_revokes_every_kind_of_pre_issue` (the presence, forward and credential-use pre-issues each left out: run `20260928-092739Z-24149-000000`, run `20260928-092745Z-24378-000000`, run `20260928-092751Z-24665-000000`) |
| U3 | minor | confirmed | invariants §Capabilities' tag-27 clause names only the host door's mint, and P5-10 omitted it | P5-10 and the invariants delta gain it; `seed.rs`'s test doc fixed | doc |
| U4 | minor → nit | known | The branch's pin reads share the host door's fsync'd write lock | a residual clause in P5-7 | doc |
| U5 | minor | confirmed | Late binding in production order and `main.rs`'s `with_mesh_dial` sites were unpinned | a late-binding pin; P5-11 names the live legs as the call sites' evidence | `a_seam_filled_after_the_proxy_is_built_is_used`; the slot snapshotted at construction (run `20260928-092638Z-22216-000000`) |
| U6 | nit | confirmed | The reason enumerations in invariants.md and network-policy.md omit the four `mesh_*` reasons; network-policy.md's step 8 still always resolves | P5-10 and the invariants delta | doc |
| U7 | nit | confirmed | The egress module and `proxy.rs` docs described every CONNECT as resolved; a test doc claimed an assertion its test does not make | fixed | doc |
| U8 | nit | confirmed | The create-time headline counted guarded lines that vouch for nothing, the empty-store WARN sent a seat to the operator's `known_hosts`, and the guest header named only the operator source | the derivation counts vouching lines (`ordinary`, `pins`); the empty-store WARN names only ordinary destinations declared `Ssh` or `Tcp` (aggregate-count limitation below); header and module doc name the pin store | `the_headline_counts_only_lines_that_can_vouch` (a seat-only line counted, run `20260928-092711Z-23238-000000`; the hashed arm, run `20260928-092816Z-25690-000000`; the glob arm, run `20260928-092824Z-25933-000000`); `the_empty_store_warning_names_only_ordinary_destinations` (the old condition, run `20260928-092652Z-22576-000000`; the seat named, run `20260928-092702Z-22905-000000`; an HTTPS-only host warned, run `20260928-092757Z-24989-000000`); `plan_plumbing_injection_table` (the line count as the headline, run `20260928-092807Z-25400-000000`) |
| U9 | nit | confirmed | sandboxing.md and the daemon README gave an `ssh-keyscan` remedy that cannot work for a seat | README fixed; sandboxing.md into P5-10 | doc |
| U10 | nit | confirmed | The CHANGELOG said nothing reaches a seat yet, and called every refusal a 403 | fixed; the 502 case and its remedy added | doc |
| U11 | nit | confirmed | future/0150's H1 and Blocking described the signing half P5-4 fixed | retitled to the open egress-grant half; index regenerated | doc |
| U12 | nit | confirmed | The branch's mismatch text reused the host door's "dial again to re-pin", which cannot work from a sandbox | the branch's own texts: re-pin from the host, then relaunch | `the_branchs_host_key_refusals_name_the_host_redial_and_the_relaunch`; the host door's remedy restored (run `20260928-092721Z-23515-000000`) |
| U13 | nit | confirmed | `launch.rs` said the create core judges no shape, but the recipe path re-runs it | reworded | doc |
| U14 | nit | known | The slot frees at the local drop, one RTT before the target returns the stream credit | a residual clause in P5-7 | doc |
| U15 | nit | confirmed | P5-7 cited stale line numbers for the enqueue/guard split | cited by function | doc |

### U1 — the revoked-authority WARN (ruled)

`warn_if_revoked` fired on `capability_revoked` at row 6 (the
`NetworkPolicy`) and row 6a (the `SshDial`) with one fixed text: the
capability "was revoked because its launching session closed". The refusal
carries no cause: `CapabilityError::Revoked` has no reason. A session close
revokes both capabilities, and row 6 runs first, so row 6a sees
`capability_revoked` mainly after an owner's `RevokeCapability` of the
`SshDial` alone. Then the WARN named a false cause, and its remedy
("relaunch") would undo the operator's cut.

Both rungs also shared one per-sandbox flag, so that revoke spent the
sandbox's one WARN, and a later session close, with every CONNECT refused,
logged nothing. Both halves were decision 6's own text, so this was a spec
defect rather than a build that broke a ruling. The operator ruled once per
capability (decision 6, P5-14 and the Q8 answer amended). The WARN now names
the grant and what this CONNECT observed its loss to refuse, and prints the
reason the revocation recorded (a session close records its close reason);
the remedy is conditional.

### U2 — a create that fails after registration (ruled)

All four backends insert the row, register the egress policy (with the
recipe's `SshDial` id and a fresh cap) and start the supervisor, in either
order, before the fallible `sandbox.created` append. On that append's error
they return `Err` with no unregister and no teardown, and `recipe_launch`
returned without revoking its pre-issues. Only a transient audit fault opens
it: a persistent one fails every later capability check closed, since
`check` appends first.

The supervisor-before-append order dates from foundation/4.4a, and the
egress entry from v1.0/phase-3; gortyn/phase-5 added only the `SshDial` to
the entry that leaks. The operator ruled the one-site half now:
`recipe_launch` revokes every pre-issue on a failed create (P5-1b amended),
which cuts the orphan's egress and fleet reach on every backend. The backend
teardown, which needs the `ExitGate` path and a Linux devbox for its red
run, is `future/0155`. The ruling reverses a normative sentence (invariants'
`recipe_launch` bullet: "a failed create leaves the (harmless,
session-bound) pre-issues uncompensated") and `harness-recipes.md` §Failure
semantics; both are on P5-10's list, with drafted text in the invariants
delta.

## Rulings

Both are dated amendments in the PRD, discussed in prose before the question
was put, 2026-09-28:
- **U1:** the WARN is once per capability, not once per sandbox (decision 6
  and P5-14).
- **U2:** `recipe_launch` revokes its pre-issues on a failed create; the
  backend teardown is filed (P5-1b; `future/0155`).

## The fix diff's light pass

The review conduct's mandatory light pass over the remediation diff ran
before either commit: five read-only Opus 5.5 lenses (U1's WARN, U2's
revocation, U8's derivation, the new tests, the docs) and one adversarial
Opus skeptic over everything they raised. 31 findings; the skeptic refuted
8 and upheld 23 (5 minor, 18 nit). All 23 were fixed in the same commits,
except that U1's correction missed P5-14's amendment (the Codex round's Q1,
below):

- **U1:** the 6a text claimed "its NetworkPolicy still admits its other
  egress", which a non-atomic session close (roots revoke one transaction at
  a time) or a seat-only policy can falsify; it now states only that the
  policy passed this CONNECT. A failed read of the stored reason printed
  "unrecorded"; it is now named as unreadable, in its own field. The test
  recorder kept levels and fields under two locks; one lock now.
- **U2:** the pin covered three of the six pre-issue kinds; a second test
  covers all six. The best-effort WARN said a failed revocation "stays live",
  but the engine commits a revocation before it appends its row; the WARN now
  says either may be true. The `Create` and `Capability` error docs, the
  CHANGELOG's example (a persistent fault U2 cannot help; now a transient
  one), and the normative text U2 reverses (above) were corrected.
- **U8:** the empty-store WARN, restricted to non-seat destinations, newly
  fired for an HTTPS-only host beside a pinned seat. It is now restricted to
  destinations declared `Ssh` or `Tcp`, which also drops the pre-existing false
  WARN for an HTTPS-only policy (a CHANGELOG line says so). The guest header
  is worded per host. `plan_plumbing`'s carriage of the counts and the hashed
  and glob arms of the counting each gained a pin.
- **Docs:** the invariants delta's tag-27 text claimed `capability.issued`
  names the targets (it does not); `future/0155` misstated two backends'
  order and dated the egress entry too early; the Q8 answer still named one
  flag; CLAUDE.md phase qualification in the new comments and this record;
  the CHANGELOG's 403 list, heading and section; the daemon README's guard
  wording; `future/0150`'s title; this record's name (the
  `phase-N-code-security-review.md` pattern) and its links.

Filed rather than fixed: **`future/0156`**. `CapabilityEngineImpl::revoke`
writes `capability.revoked` rows with no actor, and commits the revocation
before appending them. Both shapes predate the phase and touch every
revocation; U2 routes a failed create's pre-issues through that path, where
session close would have attributed them.

## The Codex round — 2026-09-28

An independent Codex review read the fix diff (`2d00455a..467e6344`), then
the branch (`8a17e685..afbda3b7`) through four trust boundaries: the one
off-box path, pins never written, a slot never freeing early, and row 6a's
required value. It found no code defect, and all four boundaries held. Its
first verdict was BLOCK, on documentation:

- **Q1, the P5-14 amendment.** The light pass corrected the row-6a WARN to
  say only that the NetworkPolicy passed this CONNECT, but P5-14's dated
  amendment still said "its other egress still admitted". A session close
  can revoke the NetworkPolicy after row 6 passes, and a seat-only recipe
  has no other egress. The amendment now states what the WARN states.
- **Q2, U8's warning coverage.** The empty-store WARN names only ordinary
  destinations declared `Ssh` or `Tcp`, but it fires only when `ordinary` is
  zero, and `ordinary` counts vouching lines for every non-seat destination.
  So declaring `a.example` (`Ssh`) and `b.example` (`Https`), with a line
  only for `b.example`, gives `ordinary = 1` and no WARN for `a.example`.
  Codex reproduced this with a temporary test. The pre-fix `matched` count
  suppressed the WARN in the same case, so it predates U8, but `467e6344`'s
  description ("fires when an ordinary Ssh/Tcp destination has nothing
  vouching for it") overstated the fix. The operator ruled: document it,
  and change no behaviour. It stays unfixed because the WARN is a diagnostic,
  not a control: it changes no trust decision. A client that keeps the
  injected `StrictHostKeyChecking yes` refuses a host with no trust line;
  one that overrides it (`future/0147`) is not stopped by the WARN either.
  The function doc and the CHANGELOG say so.
  Also, "HTTPS never runs ssh" was the wrong reason: a protocol label is a
  declaration, and CONNECT passthrough enforces host and port (ADR 0037).
  The comment and a test's failure message were reworded.
- **The guard wording (U9's README fix).** The daemon README and the
  derivation's module header said an operator line matching a seat is
  guarded, and a hashed one dropped. That holds for positive lines only
  (`@cert-authority` included); an operator's `@revoked` line for a seat,
  plain or hashed, still applies to it. Both now say so.

A read-only second round confirmed Q1 and found two overstatements in the
first round's corrections, both since fixed. "`@revoked` lines for a seat are
copied unchanged" was false: a plain `@revoked` line is cut down to the
declared names like any other line, so its revocation of the seat survives
but the line changes. And Q2's reason first said the stanza refuses a host
with no trust line "either way", which a client's own
`-o StrictHostKeyChecking=accept-new` defeats (`future/0147`).

The third round found one false claim in a commit body: a WARN it said
predates the phase (the unpinned-seat WARN) came from gortyn/5.2. That
commit was unpushed and was reworded in place, with its tree unchanged.
The fourth round was CLEAR.

Codex also checked the brief's claims against the tree: the emitted lines
are unchanged, `preissued` is complete, the flag swap precedes the await,
the orphan premise holds on all four backends, and each of the 15 splice
runs selected one test and failed one. That evidence is in each run's
`stderr.log` and JUnit file; its `stdout.log` is empty.

## What this changes for 5.4

- The rungs, the cap and the audit reasons are unchanged. No evidence leg's
  expected refusal or row changes.
- The revoked-authority WARN is once per capability, and its text changed.
  The branch's step-8 host-key log lines changed their remedy text; the
  stable "host key pin mismatch for" prefix is kept.
- P5-11's allowed logins are also the evidence for `main.rs`'s AVF (leg A)
  and Linux (leg B) `with_mesh_dial` wiring (U5).
- A `recipe launch` whose create fails now leaves `capability.revoked` rows
  (unattributed, `future/0156`) for its pre-issues.
