# gortyn/phase-8 code security review (8.1–8.4) — 2026-10-16

> **Status:** recorded; dispositions approved by the operator 2026-10-16. The
> fix PR, #667 (`gortyn/8-security-fixes`, final head `466f24ef`), merged into
> `gortyn/phase-8` as `e4ca2608` on 2026-10-16, with every CI lane green at
> `466f24ef` (CI run `38875348740`). The mjolnir `.ps1` self-test passed on
> that head's script (operator-run: 117 checks, OK, sha256 `55956251…`). Both
> seats' W44 migrations were verified before the merge. §Fixes gives each
> finding's commit, pins and proof. **59
> findings: no critical, 1 major, 17 minor, 41 note** — 56 confirmed by a
> verifier, 3 plausible (W6's residual, W24, W58: each rests on a named,
> unmeasured platform fact); **2 refuted** (W27, W62). W6's claim as stated was
> also refuted; its narrower residual is the finding counted, at minor. The
> major (W1) and W44 (minor, ruled a gate) are fixed and merged. W1's
> elevated-only pins still wait for the attended visit (§Verdict item 3).
> Every other finding is dispositioned below.
>
> **The GPT-6 Astra round** (§The Astra pass) ran over the whole phase at
> `e4ca2608`. It found **7, all verified real**: 2 rated major by Astra and
> minor by the Claude verifiers (A8-01, A8-02; by the operator's ruling the
> record keeps both), 4 minor and 1 note. All seven are fixed on
> `gortyn/8-astra-fixes` (after a local pre-check and #676's review round),
> A8-07 by the wording the operator approved. That PR, #676, merged into
> `gortyn/phase-8` as `3ae3318c` on 2026-10-17.
>
> The ship gate of gortyn/phase-8 ([PRD](phase-8-windows-fleet-ssh.md)
> decision 12, P8-28): the code-complete review of 8.1–8.4's integrated diff
> before 8.5 serves a real key to a peer. **Verdict: no critical or major
> open** (as built, recorded 2026-10-22). #667 and #676 merged green, the
> `.ps1` self-test passed at the final script, and so did the attended visit.
> §Verdict gives each condition.
>
> **Read with:** the [PRD](phase-8-windows-fleet-ssh.md) (decisions 3–12, §The
> normative surface, §Codex review focus, §Risks, the P8-1…P8-27 close texts)
> · [`phase-6-code-security-review.md`](phase-6-code-security-review.md) (the
> shape this record follows) · `future/0262`, `future/0271`, `future/0272`,
> `future/0306`, `future/0307`, `future/0308`, `future/0309`.

## What the review covered

`gortyn/phase-8` at `e00a5240` (#657, 8.4's records), against the merge-base
with `main`, `90675f9b`: 8.1's pipe client, 8.2's Windows key-holding seat,
8.3's host pipe door and `enable --identity-agent`, 8.4's SSH target, dead-man
script and scanner leg, and their record PRs. CI on the anchor: run
38824777797, every lane green (the draft integration PR #619).

| Range | What | Size |
|---|---|---|
| `90675f9b..e00a5240`, `crates/ tools/` | 8.1–8.4 code and tooling | 42 files, +6,480 / −718 |

The review tested the code against what 8.0–8.4 MEASURED (the agent dialled at
`SECURITY_ANONYMOUS`; the upstream owner read through the client handle; the
2 s busy bound; 0082's `ERROR_ACCESS_DENIED`; OpenSSH-for-Windows' `\\`→`\`
fold and the `//./pipe/` form; decision 9 as re-amended 2026-10-15, so no
Windows seat is flipped and the dead-man is reviewed as shipped tooling), not
against the planning hypotheses. Already filed, so not re-raised: `future/0271`,
`future/0272`, P8-25 PARTLY MET, P8-27 DESCOPED.

## How it ran

**A deviation from decision 12 and P8-28, which name a Fable review.** The
operator re-shaped the review on 2026-10-15: an Opus 5.5 orchestrator that
plans, dispatches, verifies and writes the record but does not do the
attacker-side analysis itself; Fable 5.1 finders; Opus 5.5 adversarial
reviewers and verifiers (the kickoff's §Orchestration). The same day, at
dispatch, the operator recalibrated the finders by subject: Fable 5.1 max for
the new trust boundary's core (U1, U2), Fable 5.1 xhigh (U3, U4, U6) and high
(U5, U7, U12) for narrower surfaces, and Opus 5.5 max for the 8.4 tooling and
the read-and-classify units (U8–U11, U13), with a Fable 5.1 max fallback rule
(below). So Fable 5.1 ran 8 finder units and both fallback re-runs; every
adversarial verdict, every verifier verdict and every severity change was made
by Opus 5.5. The table names each unit's model.

The orchestrator ran in its own worktree, with no workflow: 13 **finder** units
(one lens × one surface each), 11 **adversarial** reviewers (one attacker goal
each), 2 **fallback** re-runs, and 14 **verifiers**. Every agent was read-only
and argued from the tree; the only execution was three read-only Windows
measurements on mjolnir (§Measurements): W2's run by the operator, and the
ACL/upcase reads and the state-dir read run by the release-readiness
coordinator. The fallback rule — a stepped-down unit that came back thin on a
surface where its paired adversarial reviewer then found something is re-run on
Fable 5.1 max — fired twice (U5 → U5b, U9 → U9b). No unit tripped and none was
downgraded to an older model, so no unit went to the Astra pass by default.

| Unit | Lens · surface | Model | Result |
|---|---|---|---|
| U1 | 1 · bind, SDDL, twin | Fable 5.1 max | 5 notes; every instance carries the R39 SDDL, first-instance bind refuses startup |
| U2 | 1 · impersonation, attribution | Fable 5.1 max | 1 minor→note, 2 notes; revert on every exit, no `"0"` SID, strict SID equality |
| U3 | 1 · accept loop, door deadline | Fable 5.1 xhigh | 1 minor, 3 notes |
| U4 | 2 · upstream client | Fable 5.1 xhigh | 1 minor, 1 note; QoS on every dial, check before the first byte, busy bound; an open question raised W1 independently |
| U5 / U5b | 2 · pipe-path parsing, config | Fable 5.1 high → max | 3 notes; U5b sharpened W2 |
| U6 | 3 · authority | Fable 5.1 xhigh | 1 note; tenant at every posture, one capability site, kinds 60 |
| U7 | 4 · session, identity | Fable 5.1 high | 2 minor→note, 1 note |
| U8 | 4/5 · `enable --identity-agent` | Opus 5.5 max | 2 minor |
| U9 / U9b | 5 · dead-man script | Opus 5.5 max → Fable 5.1 max | 5 + 8 (overlapping); U9b sharpened W8 |
| U10 | 5 · scanner | Opus 5.5 max | 2 minor→note, 3 notes |
| U11 | 6 · `cfg` leaks | Opus 5.5 max | 2 minor, 2 notes |
| U12 | 4/3 · Windows SSH target | Fable 5.1 high | 1 minor, 1 note |
| U13 | 7 · overclaims | Opus 5.5 max | 2 minor, 9 notes; no status contradicted by its evidence |
| A1–A11 | one attacker goal each | Opus 5.5 | A2 found W1; A1, A3–A11 reached no goal (notes; one minor each from A9 and A11; A10's open question raised W1 independently) |
| V1–V10, N1–N4 | one verifier per minor group / note cluster | Opus 5.5 | W6 refuted as stated (residual kept); 5 downgraded minor→note (W3, W4, W9, W10, W11; an earlier draft's "7" was a miscount); W62 refuted; 1 raised in substance (W42); a measurement refuted W27 |

Cross-agent agreement was high: W1 was found by A2 and raised independently
as an open question by A10 and U4; W2 four ways
(A7, A9, U4, U5b), and eleven more findings two ways. Measurements (below)
settled W2, W38, W42 and W44's platform links and refuted W27.

## Findings and dispositions

Every disposition below is against the **reviewed head `e00a5240`** (P8-28's
pin), and each table's ID column names it. Ids are the review's working ids
(`W1`…`W63`); the gaps are items merged into another (W18, W31 → W37); W27 and
W62 are refuted (below). Every fix tightens; none loosens a gate. Each
finding's fix, pins and proof are in §Fixes.

### Major

| ID (at `e00a5240`) | Verdict | Finding | Disposition |
|---|---|---|---|
| W1 | confirmed (V1) | On Windows, `proxenos-ssh dial` (the `*.mesh` ProxyCommand) and `known-hosts` (the KnownHostsCommand) open `\\.\pipe\proxenos` with plain client options and check nothing about the server (`proxenos-ipc` `connection.rs` `connect_pipe`). While proxd is down (a logon-task seat before sign-in), another local account can create that name; proxd's first-instance bind then refuses, and the owner's `ssh <uuid>.mesh` reaches the squatter, whose `known-hosts` answer ssh trusts under `StrictHostKeyChecking yes`. The proxd-pinned `.mesh` host-key control is bypassed. The code predates the range; phase-8 makes the Windows dialer a goal (PRD §Thesis, M8.5 clause 3, decision 11(c)). Unix is protected by the 0700 state-dir discovery file, which Windows has no twin of. The same client is used by `proxenos-test-client` and the HCS helper client. PRD §Risks named the down window only for the agent pipe and the twin | **fix**, its own commit: a server-owner check in `connect_pipe` reusing P8-7a's `pipe_owner_sid`, admitting ONLY LocalSystem and the caller's own SID; the `O:<the daemon user's SID>` prefix the test rig `create_owned_pipe_instance` already prepends (`listener.rs`, whose doc already states the elevated-owner fact) moves INTO `host_pipe_sddl` and leaves the rig, so production and the rig build one string and an elevated proxd's pipe is owned by that SID rather than `BUILTIN\Administrators` (the exact owner check this gives is the point; see §Administrators below for why neither W1 nor W44 is a control against an elevated administrator). The `host_pipe_sddl` doc's "elevation is not a separate case" is corrected to match the rig's doc: elevation keeps the user SID but changes the default owner. A refusal fails closed and names the owner found. `future/0262` sharpened (its option 3 is this fix) |

### Minor

| ID (at `e00a5240`) | Verdict | Finding | Disposition |
|---|---|---|---|
| W44 | confirmed (V2) | The state directory's `0700` and `state.db`'s `0600` are `cfg(unix)` only; on Windows only key files and the pin file get an owner-only ACL. The default `%LOCALAPPDATA%` placement inherits the profile ACL, but a `--state-dir` outside the profile inherits its parent's (measured on mjolnir: a child of `C:\` inherits Modify for every Authenticated User), and the whole trust chain lives in the directory (the pinned root, the grant set, the snapshot, `config.toml`). Newly exposed: Windows refused `serve_agent` before 8.2 | **fix, ruled a gate for 8.5** (operator, 2026-10-16: a service seat is on the roadmap): `Store::open` sets a protected owner+SYSTEM ACL on create and refuses any existing state dir that grants anyone else, `BUILTIN\Administrators` included, with a refusal naming the entry it found. **Settled** (operator, 2026-10-16): the threshold is exactly owner+SYSTEM. The live seats' state dirs, measured (below), carry the profile's inherited Administrators entry, so mjolnir (`C:\Users\dustin\proxenos-seat\state`) and saga (`C:\Users\proxenos\proxenos-seat\state`) are migrated by hand, with coordinator-staged scripts the operator runs, before a bundle carrying this fix reaches them. The fixer also checks that no seat setup script (`run-seat.ps1`, provisioning) creates `state\` before proxd does; one that does stops creating it or creates it with the protected ACL. See §Administrators |
| W2 | confirmed + measured | The upstream `ssh_agent_socket` locality check is a prefix test; a name holding `/` and `..` passes it, and Win32's normalizer climbs out of `pipe\` (measured: `\\.\pipe\x/../../UNC/host/pipe/name` → `\\.\UNC\host\pipe\name`; `…/../../C:/probe.txt` → `\\.\C:\probe.txt`). `pipe_name_opens_as_written` guarded the door and `enable` but not the upstream. Owner-supplied input only | **fix**: the predicate applied to the upstream (config and inherited legs), with table rows |
| W5 | confirmed (V5) | The host IPC pipe's accept loop retries a failed accept with no pause, so a persistent instance-creation failure (0262's aftermath) is a hot loop with a WARN per turn; the door loop and the Unix twin back off 100 ms. Pre-existing; 8.3 rewrote the internals beneath it | **fix**: the door's pause and streak logging, inside `accept_pipe_server` |
| W6 | refuted as stated; residual plausible (V5) | The claim that a second account reaching a joined IPC instance (0262) is served "with owner authority" is refuted on an owned store (dispatch keys by SID → `AutoCreateRefused`). Residual: on an EMPTY store a second account so placed would become the owner | **doc**: `future/0262` §Bounds sharpened; the "owner = first connection" rule is kept (operator, 2026-10-16). *Update (2026-12-23, #1051): no longer so. Only the account that proxd runs as can become the owner (rr-first-owner-1)* |
| W7 | confirmed (V6) | The SSH bridge's "always loopback, the seat's own services" is Unix-shaped: on Windows any standard user can bind `127.0.0.1:22` while sshd is down (and possibly while it runs: sshd sets `SO_REUSEADDR`, unmeasured). An admitted dial then spends a counted use and leaks the client banner before the CLIENT's host-key check aborts; proxd's own pin checks pass (they compare the served keys). `future/0147`'s resolution overstates | **doc** now (`destination_for`, `future/0147`); a listener-owner check filed as a future/ item (operator, 2026-10-16: new `unsafe` Win32 code is out of proportion for this round). *Update (2026-12-24, #1061): measured and built, `future/0284`: a second account can bind the port beside a running sshd, and proxd now connects only to the process of the `sshd` service.* |
| W8 | confirmed (V7, U9b) | The dead-man's `New-Exclusive` returns "lost" for any rename IOException, not only "target exists"; the callback and `revert` then restore with no decision recorded → (i) sshd on the LAN while the decision reads `verified`, or (ii) loopback-only with no dead-man. The Linux twin refuses in this state; P8-25 requires §5's shape and the script's "not carried over" list omits it | **fix** (operator, 2026-10-16: minor, must be fixed): "lost" only when the target exists; restore only on a recorded `reverting`; a self-test case |
| W15 | confirmed (N1) | `PIPE_REJECT_REMOTE_CLIENTS` rests on tokio's `ServerOptions` default; the PRD's review focus says "assert it stays" and nothing does | **fix** (operator, 2026-10-16: a close requirement): set explicitly, with a source pin |
| W37 | confirmed (V3) | The `-agent` twin name is held only when `ssh_agent_forward_seat` is set, yet an `IdentityAgent` line can exist with it unset (a misordered turn-off, or `enable` passing any holder of the name). Another account then receives the owner's `.mesh` identity and sign requests while proxd is up; Q-2's compensators don't fire, and the texts say the line "points at nothing" | **fix**: a Windows startup WARN when the twin is listed with the key unset; the notice, include comment, user doc and Q-2 reworded |
| W38 | confirmed (V3) | A non-default Windows `--pipe` is written with backslashes into the hook lines; KnownHostsCommand's tokenizer folds them and `known-hosts` opens `<drive>:\pipe\X`, a file path. Fails closed in the usual case; any authenticated user can create `C:\pipe\` (measured), so a planted file there learns the destination | **fix**: the hooks render `//./pipe/<name>`; `connect_pipe` refuses a non-local-pipe value |
| W39 | confirmed (V8) | The dead-man's restore writes `sshd_config.before` without checking it against the recorded sha256 or running `sshd -t`, and `before.txt` is written non-atomically, so a partial record reads as complete. On an armed generation a corrupted copy widens AUTH (password login on LAN `:22`). Runbook §4b claims "byte for byte" | **fix**: atomic `before.txt`; the restore refuses an incomplete record, checks the sha, runs `sshd -t`; §4b corrected |
| W40 | confirmed (V7) | The restore's restart predicate skips a needed restart on a retry, so sshd runs the stale config while REVERTED is logged | **fix**: restart when changed or when an `arm` record exists |
| W41 | confirmed (V7) | A callback that throws after recording `reverting` is never retried, and `verify` then says "rollback is in control". The Linux twin has the same gap | **fix in both scripts** (operator, 2026-10-16): a bounded in-script retry; `verify` tells a running rollback from a decided-but-idle one |
| W42 | confirmed (V8); a lowering refuted | The dead-man's protected-root ACL is asserted only in `deadman`, and its refuse path re-enables inheritance; in a race between two elevated runs a standard user could pre-create the `callback.ps1` that SYSTEM later runs (ProgramData's ACL measured on mjolnir: `CREATOR OWNER` full control and Users create rights, so the plant's precondition holds) | **fix**: refuse without re-enabling inheritance; create-new semantics; the root re-checked in `arm` and the callback |
| W45 | confirmed (V10) | Nothing pins that `main.rs` runs the Windows early held-twin check before `Store::open` and the reconcile; a drop is caught by the Windows lint, a move by nothing | **fix**: an every-lane `main.rs` scrape |
| W46 | confirmed (V10) | The 8.2–8.4 "spliced: red" claims carry no panoptest `discriminate` run id (0/0/0, against M8.1's 2), contrary to the PRD's evidence plan | **fix, split** (operator, 2026-10-16): splices that run off Windows are re-run through `discriminate` and recorded in `M8.x-pins.md`; Windows-only splices state the deviation in their close texts |
| W47 | confirmed (V10) | P8-18's live DACL pin doesn't assert "only these two", and nothing pins that `bind_pipe` passes `host_pipe_sddl` through unchanged | **fix**: exact-equality read-back in both `windows_seam` tests |
| W57 | confirmed (V7) | The dead-man prints READY or ARMED for states the box is not in (discarded `New-Exclusive` results) | **fix** with W8 |

### Notes

Dispositions: **fix** unless stated. Wording and record corrections are grouped
by subsystem in the fix PR.

| ID (at `e00a5240`) | Verdict | Finding |
|---|---|---|
| W3 | confirmed, minor→note (V4) | Nothing detects the unsupported network-logon seat; the probe passes and each peer sign spends then fails generically. **Fix** (operator, 2026-10-16): refuse `serve_agent` on a network logon with a reason naming the cause (no Windows-compiled test starts proxd with `serve_agent`; M8.2's live run used an Interactive task) |
| W4 | confirmed, minor→note (V4) | First-connection owner auto-create has no principal filter; the host DACL admits SYSTEM, so a SYSTEM client first on a fresh store would own it. Latent: no SYSTEM client exists. **Fix** (operator, 2026-10-16): keep the SY ACE; refuse SYSTEM-first auto-create. #667's round proposed requiring the daemon's own account as first owner, at the dispatch door; the operator kept W4 and asked for a revisit, filed as `future/0301` |
| W9 | confirmed, minor→note (V9) | The scanner accepts `expect=open` on any OS; the exemption is visible in every report row. Refuse it off Windows; an EXEMPT line; the M8.5 record lists every marked seat (operator, 2026-10-16: mjolnir and saga) |
| W10 | confirmed, minor→note (V9) | The scanner's PowerShell fail-closed half is untested. An in-band end sentinel |
| W11 | confirmed, minor→note (N1; U2 had rated it minor-or-note) | `ImpersonationGuard` ignores `RevertToSelf`'s result. Check and abort |
| W12 | confirmed (N1) | A stale "`None` keeps the default ACL" doc; the `None` path is dead. Drop the `Option` |
| W13 | confirmed (N1) | Two comments misclassify `ERROR_NO_DATA` (mio maps it to a connect) |
| W14 | confirmed (N1) | A door accept-loop panic would leave the seat serving without its door; no reachable panic found. A fail-stop guard. **As fixed:** the door's end shuts proxd down, exiting non-zero. On mjolnir the seat wrapper (`run-seat.ps1`'s loop) restarts proxd about 10 s later, and saga's runner does the same (`tools/fleet/test-mesh.md`). Only a dead wrapper needs a sign-in, because mjolnir's seat task has no restart-on-failure (§Measurements, 2026-10-16). Follow-up, optional (the operator's): restart-on-failure on the seat task as defence in depth for the wrapper; `proxenos-hcs-helper install-daemon-task` registers no restart policy (runbook §4b and the user doc say so) |
| W16 | confirmed (N1) | A second new `unsafe` block, test-only, against decision 14's and P8-7a's "one block". Reuse the production helper, or disclose. *(2026-10-16: the review's fixes add further blocks in `proxenos-ipc`; decision 14's amendment names them, and the "one block" lines point at it.)* |
| W17 | confirmed (N1) | SYSTEM can add instances to the door pipe. **Accepted** (operator, 2026-10-16: SYSTEM already owns the box; a future service seat needs the ACE) |
| W19 | confirmed (N1) | A doc states the client token's level as fixed; it is the client's SQOS choice |
| W20 | confirmed (N1) | Two pid conversions differ (wrap vs saturate). One conversion |
| W21 | confirmed (N1) | A create failure after a connect drops the client uncounted (mostly `future/0262`) |
| W22 | confirmed (N1) | The PRD's review focus says the door has a read deadline "as on Unix"; no door has one by decision. **Reword the PRD** (operator, 2026-10-16) |
| W23 | confirmed (N1) | No Windows test that the door name is unlisted after stop |
| W24 | plausible (N2) | The upstream admits the daemon's own SID with no stated reason. **Kept** (operator, 2026-10-16: a user-run agent is legitimate on Windows); the reason and residual stated |
| W25 | confirmed (N2) | The owner-check soundness comment overstates (the owner is the pipe object's first creator) |
| W26 | confirmed (N2) | An access-denied squatter of the agent pipe logs nothing after the probe. A warn-once arm |
| W28 | confirmed (N2) | `test-seams` has no `cargo tree` guard against reaching a shipped build |
| W29 | confirmed (N3) | `signing.rs` keeps a module-wide dead-code allowance whose reason is false since 8.2; stale `cfg(unix)` comments |
| W30 | confirmed (N3) | A second user's daemon is refused late and unphrased at the host pipe bind |
| W32 | confirmed (N3) | The Windows `enable` success notice doesn't say the twin's owner wasn't checked |
| W33 | confirmed (N3) | `clean=false` on a working SSH session is structural under OpenSSH (answers 8.4's pointer); reword the field doc |
| W34 | confirmed (N3) | `expect=open` seats never compare the two legs |
| W35 | confirmed (N3) | `win-pwsh` sources `fleet.env` in-process where the scanner isolates it |
| W36 | confirmed (N3) | The PRD's normative-surface scanner row is stale |
| W43 | confirmed (N3) | The dead-man trigger is local wall-clock time. UTC |
| W48 | confirmed (N4) | P8-17's "exactly that list" e2e enumerates only its own stem |
| W49 | confirmed (N4) | P8-20's planned connecting-check splice never ran; the substitution is unstated |
| W50 | confirmed (N4) | "The scanner's self-test is gate-expressed" is false; neither it nor the dead-man self-test runs in CI or a panoptest suite |
| W51 | confirmed (N4) | P8-23's headline omits two admitted gaps |
| W52 | confirmed (N4) | P8-8's plain MET sits over an unbounded Windows upstream open. **Fix the bound now** (operator, 2026-10-16), and the headline |
| W53 | confirmed (N4) | The G5 `sshd_config` hash abbreviation at PRD P8-5 is mistyped |
| W54 | confirmed (N4) | P8-18 wording: the "squatter" test's squatter is its own process; "no slot" credited to the wrong test |
| W55 | confirmed (N4) | Cited run ids or observations missing from the records (P8-6's CI run, which exists; M8.4's final head; P8-24's "both seats") |
| W56 | confirmed (N4) | P8-19's headline lacks its stated deviation |
| W58 | plausible (N3) | The dead-man's `arm`/`revert` have no console guard; an ssh-run `revert` could leave sshd stopped (unmeasured) |
| W59 | confirmed (N3) | The dead-man's REVERTED probe and the boot-time CIM call can kill the callback (sharpens `future/0272`'s R2) |
| W60 | confirmed (N3) | The dead-man's `status` misreports when unelevated |
| W61 | confirmed (N3) | The dead-man's `-Generation` is unvalidated (admin-only) |
| W63 | confirmed (N3) | The dead-man's RELEASED inference ignores the arming markers |

## Fixes

The fixes ran on 2026-10-16 as Opus 5.5 fixer units, one worktree each, every
commit integrated onto `gortyn/8-security-fixes` by cherry-pick. The shas
below are the INTEGRATED ones on that branch, not the fixer branches'. A
different Opus 5.5 splice verifier (SV1–SV7) proved each behaviour fix's pins
red by reverting the fix with the pins kept, mostly through panoptest's
`discriminate` suite on macOS, and restored the tree after every splice. Three
exceptions: F12's call-site pins and F13's self-test cases were spliced by
their own fixer (F13 re-applied SV7's splice edits verbatim), and the S26c and
W35 follow-up was spliced by the orchestrator. The fix tree also carries two
orchestrator commits: `9849e8b2` (W44's new store→ipc edge in
`spikes/iroh-mesh`'s lockfile) and `7311e002` (the "one block" pointers,
§Rulings).

**Windows proof for W1 and W44 (operator ruling, §Rulings).** One throwaway
draft PR, #663, ran the Windows lane twice and was then closed with its
branch deleted. **Run A**, CI run `38851691158`, windows job `116814138171`:
W1's owner read reported LocalSystem for every server, and the target
`connect_pipe_refuses_a_server_outside_the_set_before_a_byte` went RED. It
also exposed eleven fix-head regressions, which `1430897c` fixed: ten daemon
rigs that wrote into a temp dir before opening the store, and W15's scan on
a CRLF checkout. **Run B**, CI run `38853550679`, windows job `116820175006`:
`Store::open` ignored its custody result. 2627 tests ran, 2624 passed and 3
failed, exactly W44's three refusal pins (`proxenos-store`
`tests::an_existing_state_dir_granting_another_principal_is_refused`,
`tests::a_populated_dir_out_of_custody_is_refused`,
`tests::a_state_db_granting_another_principal_is_refused`).

Run ids of the form `20261016-…-000000` are panoptest run records. Every
listed splice went RED (the pin failed) unless the row says otherwise. Lane:
"every" = runs on every CI lane; "Windows" = compiled and run on the Windows
lane only.

| Finding | Integrated commit | Pins (lane) | Proof |
|---|---|---|---|
| W1 | `47ac6d50`; the helper's owner `92420484`; the name check `aeb9fee2` | every: `pipe_server::tests::connect_pipe_admits_only_system_and_the_callers_own_sid_table`, `…::a_refused_or_unreadable_server_is_dropped_unread_table`. Windows: `pipe_security::tests::connect_pipe_refuses_a_server_outside_the_set_before_a_byte`, `…::host_pipe_sddl_is_protected_and_never_world`, and, discriminating only elevated, `…::connect_pipe_admits_the_host_pipe_elevated_or_not`, `…::connect_pipe_refuses_an_administrators_owned_server` | `20261016-043259Z-28772-000000` (Administrators added to the admitted set: the set table RED); `20261016-043514Z-38782-000000` (every readable owner admitted: the drop table RED); run A (above). Not proven: the Administrators-owned rig passed on a lane that is not elevated (§Corrections), and the `O:` splice of `host_pipe_sddl` is Windows-only (its local run selected nothing, `20261016-043542Z-48439-000000`, an instrument error): stated deviations, the elevated pins at the attended visit |
| F1b: the helper pipe's owner (W1 follow-on) | `92420484` | every: `sddl::tests::sddl_scopes_to_system_and_allow_sid`, `sddl::tests::the_owner_is_the_helpers_own_sid_not_the_daemons_table`. Windows, discriminating only elevated: `server::tests::the_helper_pipe_is_owned_by_the_helpers_own_sid_and_admitted` | `20261016-050453Z-59315-000000` (`O:` dropped), `20261016-050507Z-63145-000000` (`O:` the daemon's SID). The Windows pin: the attended visit |
| OWNER RIGHTS ACE (ruling) | `f18d730f` | the two `sddl` pins (every) | `20261016-050433Z-53885-000000` (the `(A;;RC;;;OW)` ACE dropped: both RED) |
| W44 | `43f8566f`; rigs `1430897c`; lock `9849e8b2` | every: `dir_custody::tests::state_custody_admits_exactly_owner_and_system_table`, `…::the_comparison_is_exact`, `…::only_an_empty_untouched_directory_is_adoptable_table`, `…::the_created_posture_is_owner_and_system_inherited`. Windows: `file_acl::tests::a_created_state_dir_is_owner_and_system_and_its_children_inherit`, `…::an_extra_entry_on_a_state_dir_fails_custody_by_name`, `…::an_adopted_dir_is_owner_and_system`; `proxenos-store` `tests::a_created_state_dir_is_in_custody`, `…::an_empty_existing_dir_is_taken_into_custody` and the three refusal pins | five local splices, one RED pin each: `20261016-044251Z-5327-000000` (Administrators admitted), `20261016-044333Z-12757-000000` (owner unchecked), `20261016-044400Z-16167-000000` (case-folded compare), `20261016-044448Z-22604-000000` (adoption ignores emptiness), `20261016-044513Z-24273-000000` (created DACL unprotected); run B (above). The create/adopt Windows pins were not spliced: stated deviation. No in-tree seat script creates `state\` (`run-seat.ps1` lives on the seats) |
| W2 | `33025a97` | every: `config::tests::the_agent_socket_shape_refuses_startup_per_platform_table` (+10 rows), `config::tests::an_inherited_non_pipe_is_never_an_upstream_on_windows` (+2) | `20261016-045354Z-69653-000000` (both RED) |
| W3 | `d2196a27` | every: `config::tests::serve_agent_refuses_startup_on_a_network_logon_table`, `config::tests::main_refuses_serve_agent_on_a_network_logon_before_the_store_opens` (scrape). Windows: `token_groups::tests::the_read_answers_for_a_held_and_an_unheld_group` | `20261016-050015Z-21786-000000`, `20261016-050209Z-32152-000000`. The token read: stated deviation |
| W4 | `d2196a27`; invariant text `1f10a114` | every: `sqlite::tests::local_system_first_on_an_empty_store_never_becomes_owner`, `sqlite::tests::local_system_racing_the_operator_never_becomes_owner` | `20261016-050259Z-36157-000000` (both RED) |
| W30 | `d2196a27` | every: `host_pipe_tests::a_held_host_pipe_refuses_early_and_a_failed_listing_defers_to_the_bind`, `host_pipe_tests::main_checks_the_host_pipe_name_before_the_store_opens` (scrape) | `20261016-050334Z-43278-000000`, `20261016-050402Z-44972-000000` |
| W5 | `33025a97` | every: `an_empty_slot_create_that_fails_retries_after_a_pause_table`, `a_create_that_keeps_failing_keeps_the_accept_pending` (the helper), `the_empty_slot_arm_retries_through_the_helper` (scrape of the Windows-only call site) | `20261016-045614Z-92516-000000` (call site reverted: the scrape RED), `20261016-045653Z-95034-000000` (the pause made a yield: both helper pins RED) |
| W15 | `33025a97`; CRLF `1430897c` | every: `listener::pipe_create_retry_tests::every_pipe_instance_rejects_remote_clients_explicitly` (a source scan) | `20261016-045751Z-2894-000000`. Run A showed the scan failing on the Windows lane's CRLF checkout; `1430897c` normalizes it (proved locally on a CRLF copy) |
| W45 | `33025a97` | every: `config::tests::main_checks_a_held_door_pipe_before_the_store_opens_and_reconcile` (scrape) | `20261016-045825Z-7032-000000` |
| W47 | `33025a97` | Windows: `windows_seam` `host_pipe_dacl_names_only_the_daemon_user_and_system`, `agent_door_pipe_dacl_names_only_the_daemon_user_and_system` | not spliced: stated deviation |
| W52 | `33025a97`; P8-8's text `1f10a114` | every: `agent::upstream::tests::an_open_or_owner_read_that_never_returns_is_bounded` | `20261016-045723Z-98323-000000` (the outer timer removed; the open-stall case failed first, so the owner-read case was not observed on its own). The bound is 2.025 s (§Rulings) |
| W37 | `09815f24` | every: `config::tests::main_warns_on_a_held_door_pipe_when_the_key_is_unset` (scrape), `agent::host_door_tests::the_unset_door_pipe_warning_table` | `20261016-052516Z-40380-000000`, `20261016-052545Z-44315-000000` |
| W38 | `09815f24`; `aeb9fee2`; call-site pins `ee38dbb2` | every: `enable::tests::the_hooks_carry_the_pipe_fold_proof`, `…::pipe_from_flag_maps_the_hook_form_and_refuses_the_rest`, `…::both_doors_read_the_pipe_flag_through_pipe_from_flag` (scrape), `connection::tests::connect_pipe_dials_only_a_local_pipe_opened_as_written_table`, `…::connect_pipe_checks_the_name_before_the_dial` (scrape). Windows: `tests/cli.rs` `both_doors_read_the_hook_pipe_form_and_refuse_a_non_pipe`, `identity_agent_on_windows_checks_the_door_pipe_by_name_and_writes_the_measured_form`; `pipe_security::tests::connect_pipe_refuses_a_name_that_is_not_a_local_pipe` | hook form `20261016-051009Z-28823-000000`; the mapped name `20261016-051239Z-49390-000000` and `20261016-051307Z-53794-000000`, plus one run per discriminating mixed-slash row (`20261016-052336Z-8997-000000`, `20261016-052404Z-22923-000000`, `20261016-052422Z-29261-000000`, `20261016-052436Z-32263-000000`); `connect_pipe`'s predicate `20261016-052451Z-35462-000000`; the call sites `20261016-055522Z-59812-000000`, `20261016-055549Z-70949-000000`, `20261016-055615Z-78797-000000`. The five prefix-refused rows: deviation (§Rulings) |
| W32 | `09815f24` | every: `enable::tests::the_windows_notice_names_a_holdable_pipe_and_an_unchecked_owner`. Windows: `cli.rs`'s "owner was not checked" assertion | `20261016-052630Z-60125-000000` |
| W8, W57 | `0cf0f97f` | the `.ps1` self-test's new cases | none run: no PowerShell off Windows, so no splice (stated deviation); the self-test passed on mjolnir 2026-10-16, 100 checks OK, on the script before #667's review round, and again on the round's script, 117 checks OK (§Verdict item 2) |
| W39, W40, W42 | `0cf0f97f` (+ runbook §4b) | the `.ps1` self-test | as W8 |
| W41 | `.ps1` and Linux twin `0cf0f97f`; macOS twin `5823756e`; self-test gaps `83acf239` | the three scripts' self-tests: Linux 125 → 136 checks, macOS 150 → 166, the `.ps1`'s | Linux, through panoptest's `m24-selftests` (VIOLATED = RED): `20261016-050626Z-85627-000000` (call site), `20261016-051225Z-47104-000000` (per-attempt `set -e`), `20261016-051346Z-64488-000000` (verify's message), `20261016-051724Z-18281-000000` (the `active` arm). `20261016-051522Z-83447-000000` (unknown state) and `20261016-051835Z-33148-000000` (boot unit) stayed green: two unpinned halves, which `83acf239` pins. macOS: direct runs, no run ids (§Residuals). `.ps1`: as W8 |
| W43, W58, W59, W60, W61, W63 | `2fe3274f`; W59's `future/0272` text `1f10a114` | the `.ps1` self-test, 87 → 100 checks | as W8 |
| W46 | `99a677e9`; S26c `aced35e0` | [`results/M8.x-pins.md`](results/M8.x-pins.md) | 52 spliced runs: 49 RED as predicted, 3 green controls held. S26c's named check did not discriminate; it is split in `aced35e0` (`20261016-055409Z-28611-000000` RED, unspliced `20261016-055546Z-69289-000000` MET). Windows-only: P8-23's W-1 and P8-25, stated in their close texts |
| W9, W10, W34, W35; W50's wiring | `ece88df2`; W35's missing-file case `aced35e0`; W50's text `1f10a114` | the scanner self-test (91 → 109 checks standalone), now run by the `m24-selftests` suite | `m24-selftests`, each VIOLATED (RED): W9 `20261016-052041Z-60610-000000`, `20261016-052237Z-90165-000000`, `20261016-052449Z-35343-000000`; W10 `20261016-052716Z-74146-000000`, `20261016-052923Z-12627-000000`, `20261016-053115Z-43339-000000`, `20261016-053316Z-82255-000000`; W34 `20261016-053528Z-23714-000000`; W35 `20261016-053721Z-65291-000000`, `20261016-053917Z-2877-000000`, and the missing-file case, on the fake ssh, `20261016-055227Z-88727-000000` |
| W11 | `0e5e3ead`; pin `ee38dbb2` | every: `peer::shape_tests::the_impersonation_guard_checks_revert_to_self` (scrape) | `20261016-054439Z-82356-000000` (the pre-fix drop), `20261016-055454Z-45099-000000` (the abort alone). Runtime path: §Residuals |
| W12 | `0e5e3ead` | every: `every_pipe_instance_rejects_remote_clients_explicitly` (the scan: no `opts.create(`, the descriptor `&PipeSecurity`) | `20261016-051520Z-83243-000000`, `20261016-051549Z-87701-000000`. The scan is the pin (§Corrections) |
| W14 | `0e5e3ead`; row 4 `ee38dbb2`; seat docs `cf149a36` | every: `agent::host_door_tests::the_door_fail_stop_table`, `…::the_windows_door_loop_runs_under_the_fail_stop_in_main` (scrape) | `20261016-050934Z-22797-000000`, `20261016-051229Z-47920-000000`, `20261016-051256Z-52913-000000`, `20261016-051315Z-54269-000000`. The after-shutdown row could not fail (`20261016-051338Z-60371-000000` green) until `ee38dbb2` counted its ERROR lines (`20261016-053315Z-81821-000000` RED) |
| W20 | `0e5e3ead`; call-site pins `ee38dbb2` | every: `peer::shape_tests::a_pipe_client_pid_converts_without_wrapping`, `…::the_pipe_reader_converts_its_client_pid_through_the_helper` (scrape), `agent::host_door_tests::the_door_pid_conversion_table`, `…::the_door_own_pid_goes_through_pid_to_compare` (scrape) | `20261016-051400Z-66536-000000`, `20261016-051424Z-69584-000000`, `20261016-053336Z-87917-000000`, `20261016-054407Z-73903-000000` |
| W21 | `0e5e3ead` | every: `listener::pipe_create_retry_tests::a_failed_refill_after_a_connect_counts_the_client_it_drops` (scrape) | `20261016-051453Z-76457-000000` |
| W26 | `0e5e3ead`; the warn-once decision `ee38dbb2` | every: `agent::upstream::tests::the_open_failure_warning_table`, the upstream tests' `the_dial_warn_once_table` | `20261016-051626Z-98264-000000`, `20261016-053203Z-52520-000000`. The Windows print arm: §Residuals |
| W28 | `0e5e3ead` (a `license`-job step in `ci.yml`) | the step | a local `cargo tree` check, metadata only: exit 0 unspliced, exit 1 naming the feature with `test-seams` on the daemon's normal `proxenos-ipc` edge. No run id |
| W23 | `0e5e3ead` | Windows: the five `agent::host_door_tests::pipe::*` live rigs | not spliced: stated deviation |
| W16 | `0e5e3ead` | none (test-only: both tests reuse `create_pipe_instance`) | no behaviour change; decision 14's amendment (§Rulings) |
| W13, W19, W24, W25 | `0e5e3ead` (docs; W25's refusal text) | W25: `agent::upstream::tests::an_unreadable_owner_refuses_and_an_admitted_one_connects` (text) | docs only |
| W6, W7, W22, W29, W33, W36, W48–W51, W53–W56 | `1f10a114` | W29's narrowed allowance: the Windows lint (`scripts/gate.sh win`) | docs and close texts; `future/0262` and `future/0147` sharpened; `future/0284` (W7's listener-owner check) filed |
| W17 | none | accepted (operator, 2026-10-16) | — |

**Update (2026-12-23, #1051):** four tests that this table names are gone,
approved by the operator by name (rr-1051-tests-1). The rows and their runs are
true for the code they name.

- W4, `local_system_first_on_an_empty_store_never_becomes_owner`: its rule is
  now held by `dispatch::owner::tests::a_foreign_peer_on_an_empty_store_creates_nothing`,
  with SYSTEM as one of its cases.
- W4, `local_system_racing_the_operator_never_becomes_owner`: now
  `dispatch::owner::tests::a_foreign_peer_racing_the_daemons_account_never_becomes_owner`.
- W5, `the_empty_slot_arm_retries_through_the_helper`: now
  `listener::next_pipe_client_tests::an_empty_slot_claims_the_name_as_a_first_instance`,
  which runs the step where the old test read its source.
- W21, `a_failed_refill_after_a_connect_counts_the_client_it_drops`: its rule is
  gone, since a failed create no longer drops the client (rr-pipe-name-1). A
  client still waiting for a failing create when proxd shuts down is closed, and
  the door's closing log line counts it in `dropped_clients`; now
  `listener::pipe_refill_tests::a_listener_dropped_with_a_waiting_client_closes_it_and_frees_the_name`.

**Stated deviations** (each a pin whose discrimination is not observed, or a
rule bent):

- **Windows-only pins not spliced** (operator ruling (b), §Rulings): W1's
  `host_pipe_sddl_is_protected_and_never_world`; W3's token read; W44's
  create/adopt pins; W47's two read-backs; W23's rigs; W38's Windows twins,
  whose call sites now also carry every-lane scrapes (`ee38dbb2`).
- **The four elevated-only pins** (`connect_pipe_refuses_an_administrators_owned_server`,
  `connect_pipe_admits_the_host_pipe_elevated_or_not`,
  `the_helper_pipe_is_owned_by_the_helpers_own_sid_and_admitted`,
  `an_owned_pipe_instance_is_owned_by_this_process_elevated_or_not`): no CI
  lane is elevated (§Corrections), so they wait for the attended mjolnir
  visit.
- **The `.ps1` fixes** (W8, W39, W40, W41's `.ps1` half, W42, W43, W57–W61,
  W63): no splice off Windows. The self-test passed on mjolnir on 2026-10-16
  (operator-run): 100 checks, OK, on the script as it stood before #667's
  review round. The round changed the script (§The #667 review round), and
  the re-run passed the same day: 117 checks, OK (§Verdict item 2). The Astra
  round changes it again (§The Astra pass).
- **The `//./pipe/` condition:** five prefix-refused rows can never
  discriminate (§Rulings).
- **F12, F13 and the S26c/W35 follow-up** were spliced by their author, not by
  a separate verifier (above).

**Residuals** (stated, not fixed):

- **W26's Windows print arm is unpinned.** `ee38dbb2` moved the warn-once
  decision into the platform-neutral `dial_warning` and pinned it on every
  lane. The `cfg(windows)` glue's three `warn!` prints have no pin on any lane.
- **W11's runtime failure path cannot be injected.** That a failed
  `RevertToSelf` logs and aborts is assumed. The scrape pins only the code's
  shape.
- **The macOS W41 splices have no panoptest run ids.** The auto-mode
  classifier refused panoptest's `start_run` at `cf149a36`, so each splice ran
  directly: `bash tools/gortyn-m24/loopback-sshd-macos.sh --self-test` from
  the worktree root (`/bin/bash` 3.2.57, the usual PATH), one splice at a
  time, restored after each. Every splice reached the self-test's summary
  line. RED cases: the call site → 'the failing callback retries in-script',
  'each retry re-runs the restore', 'the failing callback stops at the bound
  and says run revert'; the per-attempt `set -e` → also 'a callback that fails
  every attempt exits nonzero' and the six verify-message cases; verify's
  rc-2 branch → the six verify-message cases; each running/idle arm → its
  own case ('verify that cannot read the boot job says so', 'verify while the
  boot callback runs says it is running', 'verify while the timer is live says
  it is running', 'verify after the timer exited says run revert', 'verify
  after the boot callback exited says run revert'). Two splices stayed green.
  `83acf239` added a case for each, and each of the four new cases (with the
  Linux twin's two) was the sole FAIL under its splice, also run directly:
  'verify whose launchctl print fails otherwise says unknown and names the
  job', 'verify with a malformed timer pid file says unknown and names it',
  'verify that cannot read the timer service says unknown and names both
  units', 'verify while the boot callback runs says it is running' (Linux).
- **The scanner's PowerShell END sentinel is unmeasured on a real seat.** Its
  splice (`20261016-053316Z-82255-000000`) is seen only by the fake ssh's
  carried-text check; the next live gate run measures the real emission.
- **A `local` macOS seat whose `netstat` prints nothing reads a definite
  `none`.** F6 found that `netstat -an -p tcp` prints nothing under panoptest
  on macOS, so the suite skips the two in-place checks. Filed as
  `future/0285`.
- **W35's first fleet.env case can carry its hijack line into the second.**
  The fixture does not reset that line between the two, so the second case's
  red under splice S9 was not independent. A fixture defect, not one in the
  fix.

### The #667 review round

The fix PR's one review round (`/review`, Opus 5.5 at effort `xhigh`, on
`7af5b454`, 2026-10-16) posted 14 findings, none major. Three Opus 5.5 fixers
took 13 of them; a separate verifier (SV8) spliced each every-lane pin at
`81287097`, and each predicted RED was observed.

| # | finding | fix | gate | proof |
|---|---|---|---|---|
| 1 | `revert` copied from the state root without the root check | `ed38bf56`: `revert` runs the root check before it reads anything under the root; runbook §4b gains the hand restore for a refused root | tighten | the `.ps1` self-test's new cases (unrun off Windows; §Verdict item 2) |
| 2 | a transient fault before the callback's restore loop spent the one-shot trigger with no rollback | `ed38bf56`: the root READ, the `current` read and both claims retry within the restore's own bound; a root that reads wrong still refuses at once | neutral to tighten | as #1 |
| 3 | `win-pwsh` ignored an exported `FLEET_WIN_HOST` when there is no fleet.env | `a137227d`: the pre-W35 order is back (`--host`, fleet.env, the export, `mjolnir`); fleet.env stays read in a child shell | neutral | `20261016-074316Z-99464-000000` (`m24-selftests`, VIOLATED = RED) |
| 4 | custody did not require a protected DACL or (OI)(CI) on the directory's two entries | `b19183de` | tighten | `20261016-073402Z-73215-000000`, `20261016-073803Z-88911-000000`, `20261016-073825Z-89760-000000`; the Windows read-back pins run on the Windows lane only |
| 5 | SQLite's sidecars and `config.toml` kept their own DACLs, unchecked | `b19183de`: `state.db-wal`, `-shm`, `-journal` and `config.toml` take `state.db`'s file rule | tighten | Windows lane only (stated deviation) |
| 6 | the previous Windows identity-agent include read as hand-edited | `d9ee3081`: recognised as a stale generated form; `dial` warns on it unedited | neutral | `20261016-074136Z-96064-000000` (the stated splice did not compile, `20261016-074118Z-95587-000000`; redone with the test row dropped too), `20261016-074209Z-97117-000000` |
| 7 | W4 hard-codes LocalSystem in the identity store; the alternative requires the daemon's own account as first owner, checked at the dispatch door | not changed: the operator kept W4 and asked for the alternative to be revisited (2026-10-16), filed as `future/0301` (Trigger: the service-seat work, or a second non-SYSTEM principal reaching an empty store). *Update (2026-12-23, #1051): the alternative is in force (rr-first-owner-1)* | — | the operator's ruling |
| 8 | the test-seams guard omitted the desktop app | `772a5079`: the guard also covers `proxenos-app` (desktop) and `proxenos-agora` | tighten | the guard step run verbatim with `test-seams` spliced onto the app's edge: exit 1 (exit 0 before) |
| 9 | an unreadable own SID made a branch dead | `1274ca26`: an empty own SID admits nothing, LocalSystem included; the own SID is read once, cached only on success | neutral | `20261016-073955Z-92805-000000`, `20261016-074017Z-93719-000000`, `20261016-074044Z-94596-000000`. Whether to admit LocalSystem on an unreadable own SID (a loosening) is the operator's question |
| 10 | two first opens racing: the loser reported custody, not "already locked" | `b19183de`: `AlreadyLocked` only when the store's lock is held; otherwise the custody refusal stands | neutral | Windows lane only (stated deviation) |
| 11 | bare phase and milestone references | `81287097` | neutral | — |
| 12 | the dialable-pipe predicate composed at six sites | `c33dfb65`: one exported `local_pipe_name_opened_as_written` | neutral | the re-anchored scrape `20261016-074243Z-98129-000000` |
| 13 | `pid_to_compare` duplicated `client_pid_i32` | `c33dfb65` | neutral | `20261016-074222Z-97570-000000` |
| 14 | account names rendered on every open | `b19183de`: rendered on refusal only, the text byte-identical | neutral | `20261016-073858Z-90967-000000` |

The round adds one `unsafe` block, the read of the directory's protection bit in
`file_acl.rs`, inside decision 14's amendment's state-dir custody read. The
seat migrations (W44's hand step) were restaged to produce exactly the
protected, inheriting DACL #4 requires, with a verify step that stops on any
other principal; they run before any phase-8 build reaches either seat.

## Administrators

One rule for W1 and W44. An elevated administrator is outside both threat
models: it already holds the backup, take-ownership and debug privileges, so
it can read the store and inject into proxd whatever either control does. W1
sets `O:<the daemon user's SID>` so its owner check is exact (an elevated
proxd's pipe would otherwise be owned by `BUILTIN\Administrators`), not to stop
administrators. W44's owner+SYSTEM threshold follows the same rule: refusing
the inherited Administrators entry keeps the custody check exact, not a
defence against an administrator, who could take ownership regardless. The
cost of exactness is a one-time migration of the two existing seats (W44's
row).

## The operator's approval

The dispositions above were proposed in one brief and approved by the operator
on 2026-10-16, after discussion with the release-readiness coordinator, with
twelve rulings recorded against their findings: W44 is fixed now as a gate for
8.5 (its owner+SYSTEM threshold confirmed later that day, with the seats'
migration); the SYSTEM ACE is kept and SYSTEM-first owner creation is refused (W4,
W17); the daemon's own SID stays admitted upstream (W24); the splice evidence
is split between `discriminate` re-runs and stated deviations (W46); the
unbounded Windows open is bounded now (W52); the first-connection owner rule
is kept and `future/0262` sharpened (W6; *Update, 2026-12-23, #1051: replaced by
rr-first-owner-1*); the remote-client rejection is a
close requirement (W15); the PRD's read-deadline line is reworded, since the
agent door has no idle deadline by decision (W22); the dead-man retry gap is
fixed in both scripts (W41); the bridge's loopback squat is a docs fix now and
a future/ item (W7); M8.5's record lists every `expect=open` seat (W9); and a
network-logon seat refuses `serve_agent` (W3). Earlier the same day the
operator ruled W8 a minor that must be fixed. The fixes run after
gortyn/phase-7's first review group, at most three building at once.

## Rulings since the record merged

All dated 2026-10-16. They are paraphrased here; the operator's words stay in
the review's private notes. Approved normative text that has landed is quoted
as it stands in the tree.

- **W44, empty-directory adoption: accepted.** An EMPTY existing state
  directory is taken into custody (re-owned to the account, given the
  protected owner+SYSTEM DACL) instead of refused. This applies only when it
  is owned by the account, SYSTEM or Administrators and grants only those
  (and `CREATOR OWNER`). A populated directory, or one granting anyone else,
  is never adopted. The fixer's reason was the Windows lane's temp dirs; that
  reason is restated in §Corrections. Settled with it: mjolnir's and saga's
  state dirs are migrated by hand (coordinator-staged scripts the operator
  runs) before a bundle carrying the fix reaches them. *(Later on 2026-10-16:
  both migrations ran and were verified before #667 merged.)*
- **The helper pipe names its owner** (W1 follow-on): `helper_pipe_sddl`
  carries `O:<the helper's own process SID>`. It does not widen what the
  client admits; it keeps a same-user elevated console helper reachable
  (`92420484`).
- **An OWNER RIGHTS ACE on the helper pipe:** `(A;;RC;;;OW)` limits the
  owner's implicit rights to `READ_CONTROL`. The fixer confirmed that nothing
  rewrites the pipe's DACL after creation (`f18d730f`).
- **`--account`: refused by design.** A helper service under any account
  other than `LocalSystem` or the daemon's own owns its pipe as that
  account, and W1's client check refuses it. The future Hyper-V-Administrators narrowing must revisit
  `connect_pipe`'s admitted set. This is stated in `install_service`'s doc
  (`proxenos-hcs-helper` `service.rs`) and in invariants.md's privilege-split
  bullet; no future/ item is filed. *(Corrected 2026-10-16: Astra's A8-07
  found that the first wording, "any account but LocalSystem", overclaimed
  for one case, a service that runs as the daemon's own account, which
  `connect_pipe` admits as it admits a same-user console helper. The
  operator approved the correction at all four sites; see §The Astra
  pass.)*
- **The W4 and F1b invariant wording: approved as drafted**, and applied by F7
  (`1f10a114`). invariants.md now reads: "LocalSystem (`S-1-5-18`) is never
  created as the owner: on an empty table its first connection is refused
  like a second identity's (`AutoCreateRefused`, WARN), though the host
  pipe's DACL admits it (gortyn/phase-8 review W4)". *(Update, 2026-12-23, #1051:
that sentence is replaced. Only the account that proxd runs as creates the owner:
rr-first-owner-1.)* The HCS privilege split
  reads: "the pipe is OWNED by the helper's own token user (`LocalSystem` for
  the service), so the daemon's `connect_pipe` owner check (W1) admits it; a
  helper service under any account other than `LocalSystem` or the daemon's
  own is refused" (A8-07's correction, approved 2026-10-16).
- **Decision 14 amended** (`cf149a36`), keeping the `unsafe` in-house (no
  wrapper crate, no subprocess): "*(Amended 2026-10-16, the phase-8 security
  review.)* Beyond decision 4's server check, the review's fixes add Win32
  calls in `proxenos-ipc` only: the state-dir custody read, create and adopt
  in `file_acl.rs` (W44), and the network-logon token check in
  `token_groups.rs` (W3). Each block carries a `// SAFETY:` comment." The
  PRD's thesis and locked decision 7, which said "one block", each gained the
  approved pointer (`7311e002`): "*(2026-10-16: plus the review's W44 and W3
  calls, decision 14's amendment.)*". §Additivity's `unsafe` row and P8-7a's
  close text carry dated pointers too.
- **The vm-backends headline** (`.claude/rules/vm-backends.md`,
  `cf149a36`): the privilege-split bullet now says the helper owns the
  lifecycle "over a scoped named pipe it owns (its own token user), which the
  daemon's `connect_pipe` owner check admits".
- **The `//./pipe/` spelling: approved on a condition**, and the condition is
  met. `enable --identity-agent` may take `--pipe //./pipe/<name>` provided
  the mapped name goes through `pipe_name_opens_as_written`, with refusal rows
  for `//./pipe/../x`, `//?/pipe/x` and mixed slashes, each proven red with
  that check spliced out. F3b (`aeb9fee2`) applies the predicate to the
  mapped name and in `connect_pipe`, and SV5 proved the discriminating rows
  red (§Fixes, W38). **Deviation:** five of the asked rows (`//?/pipe/x`,
  `//./pipe\x`, `\\./pipe/x`, `//.\pipe/x`, `\\.\pipe/x/..`) are refused by
  the prefix test before the predicate runs, so no splice of the predicate
  can turn them red. They are pinned as a refused group, and five mixed rows
  that DO discriminate (`\\.\pipe\x/..`, `\\.\pipe\x/y`, `\\.\pipe\../x`,
  `\\?\pipe\a/../x`, `//./pipe/x/y`) each have their own red run.
- **W52's bound is 2.025 s.** The fix puts the whole dial under the 2 s
  deadline plus one 25 ms busy pause. A timer at exactly the deadline would
  race the busy retry's own last attempt and its wording. P8-8's close text
  says so (`1f10a114`).
- **W46's split, as landed:** the off-Windows splices of 8.2–8.4 were re-run
  through `discriminate` into [`results/M8.x-pins.md`](results/M8.x-pins.md)
  (`99a677e9`). The Windows-only ones state the deviation in their close
  texts (P8-23's W-1, P8-25).
- **W41 is fixed in all three twins.** The operator extended the fix to the
  macOS twin (`5823756e`). The operator also confirmed F5's reading: a
  callback restores only on a recorded `reverting`, and a manual `revert`
  restores on `verified` too but refuses with no decision.
- **W14's fail-stop and the seat restart:** the door's end shuts proxd down.
  The operator asked for the seat task's restart behaviour to be checked. As
  measured (§Measurements), the seat wrapper restarts proxd in about 10 s,
  and only a dead wrapper needs a sign-in. The operator's follow-up is
  optional: restart-on-failure on the task, as defence in depth for the
  wrapper. `install-daemon-task` registers no restart policy, and the runbook
  and the user doc say so.
- **Windows splice proof:** for W1 and W44, one throwaway draft PR, closed
  and its branch deleted after the runs, with both run ids cited (runs A and
  B, §Fixes). For the other Windows-only pins, a stated deviation.
- **The elevated-only pins** run elevated on mjolnir at the attended visit,
  together with the dead-man callback run and its `StartBoundary` read. Until
  then they are a stated deviation.
- **The Astra fix build: cleared, tightenings only.** Once the findings were
  verified, the operator cleared building the fix PR that night. Every fix
  that tightens is built. Anything that loosens, changes normative wording
  or needs a ruling waits for the operator, in the PR body (§The Astra pass,
  held items). All of them were ruled on 2026-10-16 (§The Astra pass, the
  operator's rulings).
- **The Astra round's Windows splice proof** (the coordinator's ruling): one
  throwaway draft PR in #663's shape, never merged and never reviewed. Its
  predictions go in its body before the push. Afterwards the PR is closed,
  its branch deleted, and its run id and predicted-against-observed results
  recorded here.
- **The relay voucher cache is filed, not fixed** (`future/0306`). Its fix
  needs a design choice (a pinned issuer key, or the cache moved into the
  credential broker), which a tightenings-only build does not make.
  *Update (2026-12-23, #1046): fixed in another way (rr-0306-way-1). At its
  start, proxd replaces a cache that another account can open with one that
  only its own account and SYSTEM can open, and warns.*

## Corrections

- **The CI Windows lane is not elevated.** It runs on saga's self-hosted
  runner as `NT AUTHORITY\NETWORK SERVICE` (`S-1-5-20`). Run A's bootstrap
  printed "not elevated (the runner service posture)", and its custody
  refusals name the account `S-1-5-20`. The fixers had assumed an elevated
  hosted arm. Three consequences:
  - **W1:** `connect_pipe_refuses_an_administrators_owned_server` passed on
    that lane without its precondition and proved nothing. Nor did CI
    exercise the elevated half (the `O:`) of
    `connect_pipe_admits_the_host_pipe_elevated_or_not` or of the helper's
    owner pin. All three go to the attended visit.
  - **W44:** the adoption deviation was argued from "the lane runs elevated,
    so its temp dirs are Administrators-owned". The corrected reason: under
    NETWORK SERVICE the lane's temp dirs inherit a `BUILTIN\Administrators`
    grant from the profile (run A's ten custody refusals name it). So adoption
    is still what lets an empty one open, and the deviation stands on the
    inherited grant, not on elevation.
  - **The code comments:** the three that called the hosted arm elevated
    now say the saga runner is not (`proxenos-ipc` `listener.rs`
    `create_owned_pipe_instance` and `pipe_security.rs`
    `connect_pipe_admits_the_host_pipe_elevated_or_not`; `proxenos-hcs-helper`
    `server.rs`'s helper pin). The fix commits' messages keep the premise as
    history.

  Whether the GitHub-hosted `windows-latest` failover runs elevated is not
  measured here.
- **"One `unsafe` block."** Every such claim now points at decision 14's
  amendment: the thesis, decision 7, §Additivity, P8-7a, W16's row above, and
  the test comment in `pipe_security.rs` that said the crate's phase-8 range
  adds one block. The PRD's §The invariants delta, a normative draft, said
  "the one `unsafe` block lives in `proxenos-ipc`"; on 2026-10-16 the
  operator approved replacing it with the wording that now stands there.
- **W12:** the fix commit's "an `Option` no longer compiles" holds only for a
  partial revert. A full revert of the `None` arm compiles, and the source
  scan is the real pin (SV6's splices S8 and S9).
- **F11's macOS self-test "with PATH=/bin" is not literal.** A literal
  `PATH=/bin` run aborts at `mktemp` (it lives in `/usr/bin`). The runs used
  `/bin/bash` 3.2.57 with the usual PATH.

## The refuted findings

- **W27.** The door-name comparison folds ASCII case only while NPFS folds
  by the Unicode upcase table, so a non-ASCII spelling might open the door
  while passing the startup check. Refuted by measurement, exhaustively over
  the Basic Multilingual Plane: on mjolnir every codepoint `U+0080`…`U+FFFF`
  (surrogates skipped) went through `RtlUpcaseUnicodeChar`, and none upcases
  to an ASCII character (controls: `U+017F`, `U+0131` and `U+212A` map to
  themselves; `U+0073` → `U+0053`). The own-pid refusal at the door
  backstopped it regardless.
- **W62.** The dead-man's `sshd -t` timeout kills by process id, raising a
  pid-reuse concern. Refuted: the script holds the process handle open
  (`$p.Handle`), and Windows does not reuse a pid while a handle to that
  process is open, so the kill can only reach the same process.

## Measurements

- **W2, 2026-10-16, mjolnir** (operator-run, `GetFullPathNameW` only, nothing
  opened): `\\.\pipe\zz\..\..\probe` → `\\.\probe`; `\\.\pipe\x/../../UNC/host/pipe/name`
  → `\\.\UNC\host\pipe\name`; `\\.\pipe\x/../../C:/probe.txt` → `\\.\C:\probe.txt`;
  control `\\.\pipe\x/../name` → `\\.\pipe\name`. The climb is real.
- **W44, W38, W42, W27, 2026-10-16, mjolnir** (run read-only over ssh by the
  release-readiness coordinator): `C:\` grants Authenticated Users
  inherit-only Modify on children plus create-child; `C:\ProgramData` grants
  `CREATOR OWNER` full control and Users create-child and write-data on
  subdirectories; `RtlUpcaseUnicodeChar(0x017F)` = `0x017F` (the first staged
  probe declared no Unicode marshalling and read a false `0x003F`; the
  corrected probe was re-run). These confirm W44's drive-root link, W38's
  planted-file branch and W42's plant precondition. A follow-up scan of every
  BMP codepoint through the same function (Unicode marshalling) found none
  that upcases to ASCII, refuting W27.
- **W44, 2026-10-16, mjolnir** (read-only, by the coordinator): the live seat's
  state directory and its `state.db` carry SYSTEM, `BUILTIN\Administrators` and
  the owner, each full control, all inherited from the profile (the profile
  also holds an AppContainer capability SID with synchronize/execute, which
  does not reach the directory). Under the settled owner+SYSTEM threshold
  this directory must be migrated before the fix reaches the seat (W44's row).
- **The CI Windows lane, 2026-10-16** (run A's log, job `116814138171`): the
  runner's bootstrap assertion printed "not elevated (the runner service
  posture)", and the custody refusals named the account `S-1-5-20` and a temp
  dir under NETWORK SERVICE's profile whose DACL grants
  `BUILTIN\Administrators` (§Corrections).
- **W14, 2026-10-16, mjolnir** (read-only over ssh, by the coordinator): the
  seat task `\proxenos-seat` has RestartCount 0, an empty RestartInterval and
  ExecutionTimeLimit `PT0S`. Its action is `conhost --headless powershell …
  -File C:\Users\dustin\proxenos-seat\run-seat.ps1`. `run-seat.ps1` is a
  `while ($true)` loop (:10) that runs proxd (:12), then
  `Start-Sleep -Seconds 10` (:14). So a door fail-stop brings proxd back
  through the wrapper in about 10 s, and only a dead wrapper waits for a
  sign-in. saga's task was not read (its wrapper loop:
  `tools/fleet/test-mesh.md`).
- **A8-02, 2026-10-16, mjolnir and saga** (read-only over ssh, by the
  coordinator): the seats' `mesh\` trees, `ssh\` and config redirects. See
  §The Astra pass.
- Not taken: the `SO_REUSEADDR` bind test (W7 goes to a future/ item).
  *Update (2026-12-24, #1061): taken on 2026-12-23, `future/0284`.*

## The Astra pass

An additional round, by operator ruling (2026-10-16): once the fix PR merges
into `gortyn/phase-8`, the operator runs a GPT-6 Astra review over the WHOLE
phase (`main...gortyn/phase-8` at its post-fix head: code, scripts and
records), briefed with this record's findings and their fixes so it checks the
fixes and hunts for what this review missed. Its findings are merged here with
cross-model agreement per finding.

**What ran.** On 2026-10-16 the operator ran GPT-6 Astra in the Codex TUI
over `main...gortyn/phase-8` at `e4ca2608` (`90675f9b..e4ca2608`; the merge's
tree is #667's final head, `466f24ef`): lens A checked this record's fixes, and
lens B looked for what the review missed. By Astra's own statement, the
Windows and PowerShell-only tests, the elevated-only pins, the live seats
and the full gate were unrun. It ran 19 platform-neutral Rust tests, the
Linux, macOS and scanner self-tests, and a harness over A8-05's predicate.
It changed no source and pushed nothing. The verification was Claude's: an
independent Opus 5.5 verifier for each of Astra's majors (AV-A8-01,
AV-A8-02), and the orchestrator for A8-03…A8-07. Three Opus 5.5 fixers
worked from `e4ca2608` (X: A8-01, A8-02; Y: A8-04, A8-05; Z: A8-03, A8-06).
A separate Opus 5.5 splice verifier checked each one (SV-X, SV-Y, SV-Z).
The shas below are the integrated ones on `gortyn/8-astra-fixes`. The local
pre-check added three commits on top (§The local pre-check, below). The PR
also carries `future/0306`…`0309`, the changelog fragment
`mesh-trust-files-refused-unless-readable.md`, and a runbook §4b change:
step 3 of the hand path now copies the root aside every time.

**Why direct runs.** panoptest's `discriminate` could not build. SV-Y's
probe run, `20261016-103216Z-5157-000000`, ended `instrument_error`
(build_failed): the docker daemon was down, and the MCP server's
environment has no prebuilt macOS guest image. So SV-X and SV-Y spliced
through direct `cargo nextest` runs, restoring the tree after each splice.
An 8-hex id in the table is the start of a nextest run id. Lanes are as in
§Fixes.

| ID | Finding | Astra | Claude verification | Agreement | Disposition | Pins (lane) | Proof |
|---|---|---|---|---|---|---|---|
| A8-01 | `config::load` read `config.toml` by path before `Store::open` judged it, and the store's walk skipped the file on any metadata error. An account holding DELETE on the file could change a launch setting (`mesh.root_pub_path`, `[grants] set_path`), let proxd read it, then delete it before the check | **major**: custody is W44's gate, and a launch setting consumed before it lets another account redirect the trust anchor and still pass custody, an admission race rather than a refusal | confirmed (AV-A8-01), **minor**, borderline: every link holds, but the attack needs a foreign DELETE entry on the file in a directory that passes custody, plus a won read-to-check window | Astra-only | **fix** `78eedcb8`: `read_trusted_file` applies the file rule on the handle it reads through; only NotFound is absent | every: `dir_custody::tests::a_custody_refusal_is_never_absent_and_names_the_file_and_the_rule_table`, `config::tests::load_takes_only_a_file_not_found_as_absent_table`, `config::tests::load_reads_through_the_custody_checked_reader` (scrape), `proxenos-store` `tests::the_trusted_file_walk_skips_only_an_absent_file` (scrape). Windows: `file_acl::tests::read_trusted_file_reads_an_inherited_file_and_refuses_one_granting_another`, `config::tests::a_config_granting_another_principal_is_refused_before_it_is_parsed` | SV-X at `ee7095b5`, every splice RED: the refusal read as absent `75f0d0bc`, `31acd250`; any error taken as absent `ea0b0e6b`; the plain read `27f28552`; the old walk `5ca94c73`. The pre-fix read turns only the scrape red (`247dd894`), because off Windows the reader is `std::fs::read`. Windows rigs: the splice run, #677 (below) |
| A8-02 | Custody omitted the persisted mesh trust chain (`mesh\root-pub.sec1`, `snapshot.bin`, `grant-set.bin`), which was read raw and trusted. Another account whose write entry on such a file survived the migration could replace it, the root first, and nothing else pins the root | **major**: a replaced root becomes the anchor every snapshot and grant set verifies against while custody passes, and even a root-only corruption disables the mesh | confirmed (AV-A8-02), **minor**: a critical-class outcome on a narrow precondition, a foreign or explicit entry on a mesh child that survived the migration, which proxd's own create and adopt cannot produce | Astra-only | **fix** `a651b820`: `read_trusted_file_and_dir` at every authority read, with the containing directory judged. That covers the root's read in `start` (main's second read was deleted in #676's round: main takes `root_pub_sec1()`), the boot snapshot and each tick, the grant set at boot (a new read) and at each tick, and `ssh\host-pins`. A refusal at boot refuses startup; at a tick it keeps the last verified set and WARNs once per refused file, and a refused grant set appends `grant.set_rejected` (`custody_refused`; `read_failed` for any other failed read): `eec2222c`, by the operator's ruling. The host-pins writer grants the account (`create_custody_file`) | every: `dir_custody::tests::a_trusted_file_and_its_directory_each_take_the_file_rule_table`, `…::an_absent_file_is_absent_only_beside_a_directory_in_custody_table`, `…::a_polled_refusal_warns_once_per_refused_file_and_gives_no_bytes_table`; mesh `supervisor::tests::a_refused_snapshot_at_a_tick_keeps_the_installed_set_as_a_corrupt_one_does` and the scrapes `…::the_supervisor_reads_the_trust_chain_only_through_the_custody_reader`, `…::a_refused_boot_snapshot_refuses_the_start_before_the_absent_arm`, `…::the_snapshot_tick_reads_in_custody_and_warns_through_the_latch`; daemon `grants::install::tests::only_a_custody_refusal_of_the_grant_set_refuses_startup_table`, `…::a_refused_set_at_a_tick_keeps_the_installed_set_as_an_undecodable_one_does` and the scrapes `…::the_grant_set_is_read_through_the_custody_reader_at_boot_and_each_tick`, `main_rs_code_tests::main_takes_the_supervisors_root_and_reads_the_grant_set_in_custody_before_the_poller`; kernel `ssh::pin_tests::the_pin_file_is_read_in_custody_and_written_granting_the_account` (scrape). Windows: seven rigs (the reader's directory and absent arms; the start, grant-set and pin refusals; the live snapshot tick and grant poller). Elevated only: `file_acl::tests::a_custody_file_grants_the_account_and_system_and_reads_back` | SV-X at the pre-amend `5a7a3c28`, every splice RED. Directory rule `790cf7fc`, `88e50ec7`; latch `ffd7f1a9`, `11c71aee`, `2366b2d8`, `ee169735`; remedy text `2d2df77a`; root `4a0b63f7`; boot snapshot `20b967ac`, `2dfb0f1c`; tick `90420e8c`, `a421033e`; no bytes `44848930`, `f3d40308`, `6f587286`, `217884d4`, `1a0b3df0`; grant set `a179cefd`, `16ee7cf7`, `39ca30e4`, `60f44a5d`, `77683a16`; main `2fa83b3e`, `98bdf8ac`, `6f7f9c97` (superseded: main no longer reads the root; its current guard, a count of every `root_pub` mention, is proved in §The #676 review round, the delta); pins `bc0c6e90`, `0bdae475`, `a4b56be7`. The amend's absent-file table: the orchestrator's direct run, RED, no run id. On every lane, only scrapes see the tick reads and main's reads, so their behaviour pins are the Windows rigs: the splice run, #677 (below). (Since `eec2222c` the grant set's keep-last-good test drives the poller's `on_read`, the latch and the rows included, on every lane; only the task's call into it stays scrape-only.) The elevated pin passed at the attended visit, 2026-10-16 (§Verdict item 3) |
| A8-03 | Two `revert`s of one generation could both restore, and one delayed between `sshd -t` and its write could later install the older pre-flip config over a newer armed or verified generation (the `.ps1`) | minor | confirmed (orchestrator), minor: needs overlapping elevated console actions | Astra-only | **fix** `16c4befd`: each restore holds one `FileShare.None` handle on `<root>\restoring`; `current` is re-read under it before the write and the restart; `deadman` refuses while the lock is held | the `.ps1` self-test's (aa) cases, 6 checks | none run, since there is no PowerShell off Windows (stated deviation). SV-Z re-derived Z's 21-row splice table from the code and staged the copies; the operator's mjolnir run PASSED (below) |
| A8-04 | When an upstream open timed out (W52's bound), its blocking job kept running, but the mesh tenant released the job's slot, so stalled opens escaped the 128-upstream cap. The runtime's drop also waits forever for a blocking job, so a stalled one held proxd's exit, and with it W14's fail-stop restart | minor | confirmed (orchestrator), minor: conditional on an OS open or owner read that stalls; no trigger is known | partial: extends W52's stated residual (one pool thread per stalled dial) | **fix** `195bb3bc`: each blocking attempt carries a clone of the slot until the OS call returns; `main` builds the runtime by hand and ends in `shutdown_timeout(RUNTIME_SHUTDOWN_BOUND)`, 2.025 s (W52's bound), with exit codes unchanged | every: `agent::upstream::tests::a_timed_out_open_keeps_its_hold_until_the_os_call_returns`, `…::the_upstream_slot_rides_the_dial_into_the_blocking_attempt` (scrape), `runtime_shutdown_tests::a_stuck_blocking_job_does_not_hold_the_exit_past_the_bound`, `…::main_runs_the_daemon_through_the_bounded_shutdown` (scrape), `…::the_bound_is_under_launchds_default_exit_grace` | SV-Y at the pre-amend `53e60bad`, every splice RED. The hold `f2122c56`, `46125d9b`, and `a1f65d5b` for the owner-read case alone; the slot `585ca12f`, `3d14d473`, `db956faa`; the pre-fix shape, both pins, `eb5722b6`; the bounded shutdown `191fd6b2`, `a72b9d20`; main `c0519e1a`, `3fd77c95`. The amend's launchd pin: the orchestrator's direct run (bound = 6 s), RED, no run id |
| A8-05 | The directory's inheritance check ignored `NO_PROPAGATE_INHERIT_ACE`, so `(OI)(CI)(NP)` entries passed, though their copies stop at the direct children | minor | confirmed (orchestrator), minor and bounded: it takes a hand-made DACL, and grandchildren fall back to proxd's own token default | Astra-only | **fix** `195bb3bc`: each required entry must carry OI and CI with NP clear | every: `dir_custody::tests::the_directory_must_be_protected_and_inherited_a_file_need_not_be_table` (+3 rows). Windows: `file_acl::tests::a_state_dir_whose_two_entries_do_not_propagate_fails_custody` | SV-Y, each RED: `77d20dde` (the pre-fix mask), `a1265e04` (SYSTEM's row alone), `91682b07` (the over-strict direction). Windows rig: the splice run, #677 (below) |
| A8-06 | The dead-man callback's first probe, `Test-Path` on the generation directory, sat outside the retry budget. A transient fault read as "nothing to do" and spent the one-shot trigger with the flip in place | minor | confirmed (orchestrator), minor | Astra-only | **fix** `16c4befd`: the probe, through `Test-Exists`, is the first step of the shared pre-restore budget; only not-found means nothing to do | the (ab) cases, 4 checks | as A8-03 |
| A8-07 | The claim that a helper service under any account but LocalSystem is refused misses a service running as the daemon's own account: `connect_pipe` admits it, just as it admits a same-user console helper | note | confirmed (orchestrator), note: no security consequence, because the own SID is already admitted | Astra-only | **fix** (wording, operator-approved 2026-10-16): the four sites, here (the operator's rulings, below) | — | — |

**Found in verification**, beyond Astra; each is fixed in the commits above:

- **A8-01's walk skip** (AV-A8-01). The store's trusted-file walk skipped a
  file on any metadata error, not only an absent one. `78eedcb8` skips only
  NotFound (`the_trusted_file_walk_skips_only_an_absent_file`, `5ca94c73`).
  **Update (2026-12-22, #1032):** the walk has a second skip now. `state.db-wal`
  or `state.db-shm` may be gone after the first look
  (`owed/release-readiness/t9/170`), and that test does not see this skip. Its
  rule is held on every platform by the table over `unless_gone`, and the
  walk's use of it by the Windows test
  `a_trusted_file_that_goes_away_during_the_check_table`. A table that
  holds both skips on every platform is `owed/release-readiness/t9/171`.
- **The host pins and the per-tick reads** (AV-A8-02). `ssh\host-pins` (the
  `.mesh` host-key answer) and each tick's re-reads of the snapshot and the
  grant set were unchecked too. `a651b820` reads them all in custody.
- **The absent-file directory judgment** (SV-X). The first A8-02 fix took a
  NotFound as absent before it judged the directory. So an account holding
  FILE_DELETE_CHILD on `mesh\` or `ssh\` could delete a file instead of
  swapping it, and a deleted pin file silently reset `.mesh` pinning to
  whatever key the next dial was served. The amend judges an existing
  directory on NotFound
  (`an_absent_file_is_absent_only_beside_a_directory_in_custody_table`, RED
  under the orchestrator's splice; Windows:
  `an_absent_file_in_a_directory_granting_another_principal_is_refused`).
- **The missed Windows rig** (SV-X).
  `grants::install::tests::the_task_installs_on_its_immediate_first_tick_and_exits_on_shutdown`
  wrote into a bare temp dir. The Windows lane's inherited Administrators
  grant would make the new read refuse it (predicted, not observed). The
  amend takes the dir into custody, and a re-sweep found no other. At SV-X's
  ask it also adds live Windows rigs for the two polled reads, which only
  scrapes had pinned.
- **The `.ps1`'s R1** (SV-Z). `Read-Small` judged absence with `Test-Path`,
  so a faulted read of `current` read as absent. At the first A8-03 fix's
  re-check, that unregistered the dead-man's task and reported success with
  the flip in place, a loosening on the fault path. The callback's own read
  of `current` had the same pre-existing hole. `16c4befd` reads through
  `Sys-ReadText`: only not-found is absent, and any other fault throws, so it
  is retried or refused. All 24 callers were audited. Pinned by the (ac)
  cases, 6 checks.
- **N2** (SV-Z, pre-existing). `Test-StateRoot`'s root probe and
  `Get-RefusedMark`'s marker probe failed open on a fault, skipping the
  root's ACL check or trusting a root marked refused. Both, and the
  callback's directory probe, now go through one `Test-Exists`. Pinned by the
  (x) and (ad) cases, 8 checks.
- **SV-Y's low items:** two doc sentences and a pin keeping the bound under
  launchd's 5 s exit grace went into `195bb3bc`. A panic out of
  `daemon_main` still dropped the runtime unbounded; the pre-check bounded
  that path too (`4d7c78c2`). One item stands: the stuck-job pin admits any
  call-site wait in [bound, 3 × bound).

**Operator-visible consequences** (stated in the PR body, not held):

- **Copy mesh files into place; never move them.** A file moved within the
  volume keeps its old DACL (one moved from Downloads carries an
  Administrators entry), and A8-02's read refuses it.
  `tools/fleet/test-mesh.md`'s re-root step 5 now says so, with a read-only
  `icacls <state>\mesh /T` check: every line SYSTEM or the seat account,
  inherited. That a move keeps the DACL is documented NTFS behaviour, not
  measured here.
- **A refused tick keeps the last verified set.** At boot, a refused root,
  snapshot or grant set refuses startup. At a tick, proxd WARNs once per
  refused file, naming it and the remedy (copy it in, or
  `icacls "<path>" /reset`), and keeps the last verified snapshot or grant
  set, as for a corrupt file today. So a revocation delivered by a moved
  file waits until the file is fixed. No status read carries the failure.
- **A `config.toml` redirect** (`root_pub_path`, `snapshot_path`,
  `[grants] set_path`) into a directory that grants anyone else is refused.
- **A configured path whose whole tree is absent** is judged by its first
  existing ancestor, so one under a drive root refuses startup (the
  pre-check; `changelog.d/windows-serve-agent.md`).
- **An unreadable but present snapshot or grant set now refuses startup, on
  every OS** (the pre-check; `changelog.d/mesh-trust-files-refused-unless-readable.md`).
  Only an absent file still means "none yet". On Windows, a file another
  process holds open is retried for about a second first. Before, the
  snapshot booted as epoch 0 and the set was silently never installed. SV-X
  found that no normal Unix path produces such a file: proxd never writes
  either one, and deliveries are copies by the seat's own user. So the change
  fails loud; it does not loosen anything.
- **An elevated-written pin file is refused.** A pin file that an elevated
  proxd wrote before `a651b820` grants Administrators and SYSTEM, and nothing
  heals it in place. The `.mesh` dial fails closed until
  `icacls <state>\ssh\host-pins /reset`, as the changelog now says. No seat
  breaks: saga's proxd runs S4U and unelevated, and neither seat has an
  `ssh\` (below).

**Seat measurements, 2026-10-16** (read-only over ssh, by the coordinator;
the coordinator's transcript). On both mjolnir and saga, every entry in the
`mesh\` tree is SYSTEM or the seat user, inherited. Neither seat has an
`ssh\`, and neither seat's `config.toml` redirects a path. saga has no
`grant-set.bin`, and because its `mesh\` is clean, the absent-file rule keeps
it absent. saga also keeps `mesh.root-*` move-aside copies beside `mesh\`;
proxd never reads them, and the fix never judges them. So the A8-02 fix
refuses neither migrated seat. For A8-05, both migrated directories'
`(OI)(CI)(F)` entries carry no NP (the orchestrator's seat check).

**The operator's rulings, 2026-10-16** (relayed by the coordinator, and two
asked in the fixing session; paraphrased). The held items are all ruled, and
none is a loosening:

1. **The every-OS startup refusal stays.** A snapshot or grant set that is
   there but cannot be read keeps refusing startup on every OS. Every runbook
   step that copies mesh files onto a seat now says to check, after copying,
   that proxd's account can read them: `tools/fleet/test-mesh.md` (setup
   step 5, the maintenance install, re-pair step 5), the grant ceremony
   runbook §6 and the transition ceremony runbook §8.
2. **A8-07's wording: approved as proposed**, at all four sites: the
   invariants.md privilege-split bullet ("a helper service under any account
   other than `LocalSystem` or the daemon's own is refused"), the
   `install_service` doc in `service.rs`, the `helper_pipe_sddl` doc in
   `sddl.rs`, and this record's §Rulings `--account` line and its quoted
   invariant (dated there).
3. **Both severities are recorded.** The operator observed that the rating
   depends on the angle taken. So the table keeps Astra's major and the
   verifiers' minor for A8-01 and A8-02, each with its reason, with neither
   collapsed into the other. Both are fixed in this PR, so neither rating
   leaves a major open once it merges.
4. **The audit row: added** (`eec2222c`). A polled grant-set file that is
   there but was never read appends `grant.set_rejected`, as well as its
   WARN, under two new reasons:
   - `custody_refused`: the Windows custody check refused the file or its
     directory;
   - `read_failed`: any other failed read. A Windows sharing or lock
     violation counts only when the file is still held at the next poll:
     one held poll is a copy still writing, and one interval (5 s by
     default) is already five times the ~1 s the boot read retries a
     sharing violation. The boot read does not retry a lock violation (os
     error 33): a lock at boot refuses startup at once, fail closed, and on
     mjolnir `run-seat.ps1`'s loop starts proxd again 10 s later (W14's
     reading, §Measurements; saga's runner does the same per
     `tools/fleet/test-mesh.md`).

   The operator widened the row twice in the fixing session, each time on
   a side review's note:
   - to `read_failed`, because a non-custody failure at a poll was silent
     (no WARN, no row), so a revocation copied in unreadable would quietly
     take no effect until the next restart refused;
   - to a lock held across two polls, which would otherwise have stayed
     silent with no limit.

   SV-Y's review also changed the shape: a blocking read that never
   returned gets a fixed text, because a `JoinError` names a new task id
   every tick and would have rowed every tick.
   - Each row fires once per refused file, and again when the failure or
     the file's version (modification time and length) changes from the
     last reported. Any read that lands, or an absent file, re-arms both,
     and a held lock is keyed like any failure on the current version.
   - The pre-check's R-A and the hold-start key were built and then
     reverted by the operator. Each let a new, unread version go
     unreported (the delta's D1, D2), and R-A also failed on parked seats
     (D3). None of the three can occur now. The cost is `future/0313`: a
     row per recurrence on storage that keeps failing and recovering, and a
     row every poll while an unread file's version keeps changing (#676's
     narrowed review).
   - Both sequences are 0.
   - The WARN names who holds the remedy, by the error: another program
     (open or locked), proxd's account (access denied), the read itself (a
     read that did not complete, any other fault).
   - The installed set is kept as before. The gate direction is neutral
     for the row (observability only), and the revert tightens it against
     the round's earlier cuts.
   - The boot read writes no row. It runs before the audit log is opened
     and its chain verified, and it refuses startup, naming the file.
   - Kinds stay 60, and the "nineteen" `GrantError` reasons are unchanged.
     The vocabulary is extended at `proto/audit_events.proto` and at both
     reason-set citations in invariants.md.
   - Pins: `grants::install::tests::a_set_that_is_there_but_not_read_appends_one_row_per_refused_file_table`
     (every lane; its held and locked steps differ on Windows, and it pins
     every WARN text), `…::a_refused_set_at_a_tick_keeps_the_installed_set_as_an_undecodable_one_does`
     (now one row), the scrape `…::the_grant_set_is_read_through_the_custody_reader_at_boot_and_each_tick`,
     the Windows rig `…::a_refused_set_at_a_poll_keeps_the_installed_set_and_warns`
     (one row per WARN), and, from SV-Y's review,
     `…::a_read_task_that_fails_every_tick_appends_one_row` and
     `…::a_tick_that_reads_nothing_still_judges_the_aging_band_table`; and,
     from SV-Y3's G-A, `…::an_unreadable_set_replaced_while_unreadable_rows_again_through_the_task`
     (Unix: the real task, a new version put in place while unreadable,
     rows again; DEFERRED as root); and, from #676's narrowed review,
     `…::a_lost_unread_file_row_is_appended_at_the_next_poll_table` (every
     lane).
   - Proof: SV-Y spliced the first cut (`ea69758d`), all eight RED as
     predicted. SV-Y2 spliced the second (`a245418e`), all but one RED, and
     that gap (N4) is closed by G1. SV-Y3 spliced the reverted rule's first
     cut on macOS: all eleven assigned splices RED as predicted, plus its own
     two. Its one gap, G-A (the task's stamp on a failed read, pinned only
     by a scrape), is pinned in `eec2222c` by the Unix task test above.
     SV-Y4 proved it at `eec2222c`: the baseline 21/21 (the test really ran,
     not as root); SV-Y3's splice turns exactly that test RED ("the new
     version rows again", 1 against 2), and so do a dropped stamp and a fresh
     stamp per poll (the latter "not once per poll", 12 against 2); the
     DEFERRED branch, forced, prints `DEFERRED[root]` and returns. The
     Windows-only rows ran directly on mjolnir, by the operator's choice
     (the operator ran it on 2026-10-16): 14 splices from SV-Y3's spec
     (`git apply --check` passed for every one at `eec2222c`, SV-Y4), the
     baseline 23/23 before and after, and **16 of 16 runs matched their
     predictions** exactly, the first failing step and its row counts
     included. W13 and W14, the known gaps on that lane, stayed GREEN as
     predicted. Transcript `splice-676-eec2222c-mjolnir.txt`, sha256
     `b7018fbba64e62f3a3172c2ca67eee5862cfbee6389118eb0346e6627b23836d`.
5. **The invariant text: committed** under §Audit & identity: Windows
   state-dir custody, the every-OS refusal, and the exit bound as its own
   bullet. Amendments were approved the same day:
   - the custody bullet's poll sentence names the `custody_refused` row;
   - the every-OS bullet adds, as finally approved: "At a later poll such a
     grant set is not installed: it WARNs and appends `grant.set_rejected`
     (reason `read_failed`) once per refused file, and again only when the
     failure or the file's version (modification time and length) changes
     from the last reported, re-armed when the file reads or is absent
     again, except that a Windows sharing or lock violation counts only
     when the file is still held at the next poll."

   CLAUDE.md gains the checklist line, narrowed as the operator
   conditionally approved: "an unreadable mesh snapshot or grant set
   refuses start on every OS". The rulings round's pre-check found two more
   overstatements in approved text, and the operator approved both
   amendments: the custody bullet now says that only the four mesh and ssh
   files' directory takes the file rule at the read, `config.toml`'s being
   the state directory, which `Store::open` judges by the directory rule
   (R-D); and the checklist line says the state dir and store files are
   judged by name, the read files on their read handle (R-E). After
   #676's narrowed review the operator approved a split and two more
   amendments (2026-10-16): the every-OS clause left the checklist line
   for a headline in `.claude/rules/mesh.md`, and both bullets now say
   that a row whose append fails is appended at a later poll that still
   refuses the file or finds it unread (§The #676 review round). The
   trust-file check behind the narrowing:
   - `config.toml`, the root, the snapshot and the grant set each refuse
     startup when present but unreadable, on every OS;
   - `ssh\host-pins` is read per use, never at startup, so an unreadable
     one fails its `.mesh` dial closed and the seat still starts.

**The rulings round's pre-check** (`/code-review` at `medium` over
`484cc952..1e361484`, the first pass; `1e361484` and the other ids in
these two tables are local, pre-amend commits) returned 13 findings:

| # | finding | outcome |
|---|---|---|
| R-A | a read that lands the same bytes re-armed the read-failure budget, so a recurring failure on an unchanged file rowed once per recurrence (SV-Y2's F1 too) | **fixed** by ruling, then **reverted** by ruling after the delta (D1, D3): any landed read re-arms; the noise is `future/0313` |
| R-B | a held file whose writer grows it took a new version each poll and rowed every poll | **fixed** by ruling (amended once: with no version at all, R-A and R-B together hid a new file held again, a side review found), then **reverted** by ruling after the delta (D2): a held lock is keyed like any failure on the current version, so the every-poll rows came back with the revert, a stated residual (#676's narrowed review) |
| R-C | the snapshot poller is still silent on a non-custody failed read | **future/0312**, by ruling (pre-existing; outside ruling 4) |
| R-D | the approved custody bullet claimed `config.toml`'s directory is judged at the read | **amended** by ruling |
| R-E | the approved checklist line claimed the store files are judged on a read handle | **amended** by ruling |
| R-F | the held allowance counts polls, so at the 1 s minimum interval a copy holding the file over a second rows once | **residual**, by ruling (below) |
| 7 | the read-failed WARN said "proxd's account" for a held file and "it is there" for a read that never finished | **fixed**, and finished after the delta: the text names the actor by the error; the unfinished read is typed |
| 8 | a replaced file in a directory whose metadata is unreadable has no stamp | **residual** (below) |
| 9 | a stale test doc said a custody refusal appends no row | **fixed** |
| 10 | the every-OS bullet omitted the held-lock exception | **fixed** by the approved sentence |
| 11 | the exit-bound bullet has no checklist line and sits under §Audit & identity | **not changed**: as the operator approved |
| 12 | the read-failure budget re-implements the latch | **not changed**: folding it into the shared latch is future/0312's fix shape |
| 13 | this record's A8-02 proof cell said the keep-last-good tests drive the latch by hand | **fixed** |

SV-Y2's splice review at `a245418e` (pre-amend) added two table steps (G1: an absent
file directly between two identical failures; G3: two failures of the same
kind), both in the behaviour commit.

**The rulings round's delta pre-check** (`/code-review` at `medium`, the
one delta pass, over the tree from `1e361484` to `3cd9421f`) found that the
noise cuts hid revocations. Each finding was verified in the code:

| # | finding | outcome |
|---|---|---|
| D1 | with R-A, a failure whose metadata was unreadable too had no version, so after a same-bytes read a later unreadable delivery of a NEW set was the same failure: silent | **reverted** (any landed read re-arms); pinned |
| D2 | the hold-start key froze the version at the hold's first poll, so a revocation written under that hold matched an earlier hold of the old version: silent | **reverted** (the current version); pinned |
| D3 | a parked seat records no judged bytes, so R-A re-armed on every read there | **cannot occur** after the revert |
| 4 | a byte-range lock (os error 33) was a plain failure, rowed at its first poll, and blamed proxd's account | **fixed**: held, like a sharing violation |
| 5 | the default WARN blamed proxd's account for any fault, and the unfinished one promised the next poll | **fixed**: by the error |
| 6 | two of the WARN texts were unpinned | **fixed**: every branch pinned by count |
| 7 | the custody latch also re-arms on the same bytes | **not changed**: the same rule as `read_failed` now; the noise is `future/0313` |
| 8 | a stale field doc; `future/0312`'s fix-shape note; a 125-column comment | **fixed** |
| 9 | the same bytes compared twice per tick; a two-variable key choice | **not changed** (a few KB per poll) / **moot** after the revert |

Every one of these was by the operator's ruling: revert, and track the
noise as `future/0313`.

**Stated residuals** (not fixed):

- For a file that exists, only its own directory is judged, not the
  ancestors above it. An absent file is judged by its first existing
  ancestor (the pre-check). The owner rule bounds this: a directory or file
  that another account swaps in is owned by that account, and both rules
  refuse it.
- Through a symbolic link or a junction, the target file is judged on the
  handle that reads it, but the directory judged is the one the path names:
  `future/0309`. Planting a link needs write access either to a checked
  directory (refused) or to an unchecked ancestor. The pre-check's refusal
  of every reparse point was withdrawn (§The local pre-check).
  **Update (2026-12-22, #1032):** this holds for the files that proxd reads
  itself. The store's files are read by SQLite, after a check by name that
  judges a link itself, not the file behind it (measured with a junction only):
  `future/0309`.
- A write handle that another account opened while a file's DACL was loose
  keeps its access after the DACL is fixed, because Windows checks access at
  open, not at each write: `future/0309`. Replace a file found loose with
  proxd stopped. That account already controlled the bytes while the file
  was loose. The pre-check's `FILE_SHARE_READ` open was withdrawn
  (§The local pre-check).
- A foreign DELETE entry on the file itself (not on its directory), used
  while proxd is down, leaves no trace. The file is gone, its directory is
  clean, and the next read takes the file as absent.
- A foreign entry carrying WRITE_DAC can write and then remove itself before
  the next start, since the read judges only the current state (SV-X).
- Two different failures of one file alternating row at each change, since
  each budget remembers only the last failure it reported: the custody
  latch's rule ("a different refusal WARNs again").
- A failing or held file whose metadata cannot be read has no version, so
  a new version under the same continuous failure is the same failure until
  a read lands or the file is absent (accepted by the operator).
- A file whose read keeps failing and recovering rows once per recurrence,
  permanently on the chain: `future/0313`. Never silent.
- A file that is not read rows every poll while its version keeps
  changing, about 17,280 rows a day at the 5 s default: an account that can
  touch or append to a refused file, a holder that keeps writing under its
  hold (from the second held poll), or any writer of a file proxd's account
  cannot read (#676's narrowed review). Each budget keys on the version,
  which each such writer changes. No rate bound
  was added, by the operator's ruling (2026-10-16): `future/0313`.
- A byte-range lock (os error 33) on the root, the snapshot or the grant
  set at boot refuses startup at once: the shared boot retry treats only a
  sharing violation (os error 32) as held, while the grant-set poll treats
  both as held (#676's narrowed review). Owed — the phase-8 close triage.
- A failed audit append loses an install-gate row for good. A grant set
  that does not decode, fails verification or is a rollback is remembered
  by its bytes whether or not its `grant.set_rejected` row landed, so a
  lost row is never retried. The refusal itself holds, and the loss is
  logged at ERROR. The item owed is the policy for a failed audit write
  across the `append_or_log` sites, not this one site (a side review in
  #676's narrowed round, ruled 2026-10-16). Owed — the phase-8 close
  triage.
- The held-lock allowance counts polls, not time (the pre-check's R-F,
  ruled a residual). At the 1 s minimum `snapshot_poll_secs`, a copy that
  holds the grant set across two polls rows `read_failed` once. Grant-set
  files are a few KB, and a copy takes milliseconds.
- A refused file replaced by one with the same refusal, mtime and length
  gets no new WARN. This affects the log only (SV-X). Since the operator's
  audit row it also gets no new `grant.set_rejected` row; likewise a
  grant-set file replaced inside a directory whose metadata proxd cannot
  read has no stamp to tell the versions apart, so it rows again only once
  the file reads or is absent (the pre-check).
- The app's RootQR fingerprint reads `config.toml` and the root by path,
  outside custody. It is display only, in a separate process, and carries no
  authority (SV-X).
- The relay voucher cache, `mesh\voucher.b64`, stays unchecked:
  `future/0306`. It carries no authority inside the seat; the gap is a
  readable bearer token, and the fix needs a design choice (§Rulings).
  `node-name`, a behaviour file, stays unchecked too.
  *Update (2026-12-23, #1046): the relay voucher cache is checked at each
  start now (rr-0306-way-1).*
- The keyfiles keep their older check, which does not judge the owner:
  `future/0307`. The file rule is not neutral for keys that an elevated proxd
  created.
- A8-03's lock is held across the sshd restart (SV-Z's R2). The dead-man
  task's 45-minute limit bounds it, or Ctrl+C at the console. A contending
  callback fails after its retry budget (about 120 s) and keeps its startup
  trigger.
- A planted dead-man root stays unmarked if its `refused` write fails:
  `future/0308` (SV-Z, round 3). N2 made the marker's READ fault-safe, but
  its WRITE is best-effort. If that write fails, the next run accepts the
  root, planted entry included.

**Proofs run after the PR opened:**

- **The Windows splice run** (§Rulings): one throwaway draft PR in #663's
  shape, with its predictions in its body. It covers the Windows rigs of
  A8-01, A8-02 and A8-05, and predicts no DEFERRED among them: `a_custody_file_grants_the_account_and_system_and_reads_back` has no elevation guard, so it runs and passes on the hosted (NETWORK SERVICE) runner without discriminating; it discriminates only at the attended visit.
  **Observed, as predicted.** The run was draft #677, closed with its
  branch deleted. Run A (`2f55e490`: the file rule on the handle off, and
  A8-05's NP mask reverted) was CI run `38900003128`, windows job
  `116969681365`: 2683 tests run, 10 failed, exactly the 10 predicted, each
  on its predicted first case. Run B (`44bd8ca8`: the directory judgment off,
  and `absent_file_custody` always `Ok`) was CI run `38902325288`, windows job
  `116977834492`: 2683 run, 6 failed, exactly the 6 predicted. On the linux
  and macos lanes each run failed only its predicted every-lane table. The
  lane prints no success output, so `DEFERRED[not-elevated]` lines are not
  visible there.
- **The mjolnir `.ps1` self-test**, operator-run. Expected: **153 checks,
  OK**, on sha256
  `95a52a7d27eff452f47192c91e64019b5c48944600394ab36c0284812d4dba8b` (the
  script after #676's review and its delta, `27639663`). That is 117 plus 36
  new checks: (aa) 6, (ab) 4, (ac) 6, (x) 2, (ad) 6, (ae) 6, (af) 6.
  Thirty-six spliced copies are staged for the same operator run, 37 runs in
  all. Four of them (C3, C8, R1c, R1g) abort before their summary by design,
  so each of those is judged by its PASS count, its last PASS line and its
  error. **PASSED**, operator-run on 2026-10-16: unspliced, "153 checks,
  OK", exit 0, on that sha256; all 37 runs matched their predictions, the
  four aborts included. Transcript: `w-selftest-astra-95a52a7d-mjolnir.txt`,
  sha256 `2ba8f1a0398cf539d1cb409605b40aec86c5e6b7b49b5c67e26659577189d32b`.
  It stays valid while the script is unchanged; the rulings changed no
  `.ps1`.

### The local pre-check

Before the push, the fix PR had a local pre-check: `/code-review` at effort
`medium`, 2026-10-16. It ran one first pass on the integrated `16c4befd` and
then ONE delta over the fixes that pass produced, which is the cap. Each
candidate was checked against the code before anything was changed.

**First pass: 10 unverified candidates.**

| # | candidate | outcome |
|---|---|---|
| 1 | an absent file with an absent parent read as plain NotFound, so an account able to delete an ancestor of a redirected path made the file read as absent | **fixed** `882b3efc`: an absent file is judged by its first existing ancestor; kept by the delta |
| 2 | the directory is judged by its name, while the open follows reparse points | fixed in `882b3efc` (every reparse point refused), then **withdrawn** in `0e90898e` (below) |
| 3 | an `ssh\host-pins` that an elevated proxd wrote is now refused | not a code change: a stated consequence, now also in the changelog (`882b3efc`) |
| 4 | std's default open shares WRITE and DELETE, so a write handle opened while a DACL was loose survives `icacls /reset` | fixed in `882b3efc` (opened with `FILE_SHARE_READ` only), then **withdrawn** in `0e90898e` (below) |
| 5 | the boot checks ran after the first tasks spawned, so a grant-set refusal skipped the drain and `Store::close` | **fixed in part** in `882b3efc`: the grant-set check now runs right after `Store::open`, before reconcile and the first spawn. The root's reads stayed put at the time; #676's round then deleted main's second root read, so main now takes the supervisor's verified bytes (below) |
| 6 | the latch's `std::fs::metadata` ran on the async worker, and the account SID was re-read | the stamp **moved** into the `spawn_blocking` closure (`882b3efc`; after the delta it is taken only on a custody refusal). The SID half was **refuted**: it is read once and cached on success (#667's #9) |
| 7 | a panic out of `daemon_main` dropped the runtime unbounded, so A8-04's hang returned on the panic path | **fixed** `4d7c78c2`: a `BoundedShutdown` guard calls `shutdown_timeout(RUNTIME_SHUTDOWN_BOUND)` on drop, both after `block_on` and during an unwind; the exit status is unchanged |
| 8 | the `.ps1`'s `Test-Path` at :608 and :636 | **not changed**: SV-Z's rounds 2 and 3 classed both as safe (the arm-ran branch is guarded by the typed arming read, and :636 is redundant) |
| 9 | the boot snapshot read, and the grant set's boot verdict, took every non-custody error as "none yet" | **fixed** `882b3efc`: only NotFound is "none yet", and any other failure refuses the start. The pin reads already worked that way. The delta adds a bounded retry on Windows |
| 10 | the NP mask was named `READ`, which reads like an access right | **renamed** to `INHERIT_MASK` (`4d7c78c2`); neutral |

**The ONE delta: 10 candidates** (`16c4befd..882b3efc`). It found that two
of the first pass's fixes overreached. The rule for a late delta that
reviews our own fixes is to narrow, so `0e90898e` backs both out and keeps
the rest. Relative to `e4ca2608`, nothing loosens. The delta also anchored
the ordering scrape on `.reconcile_at_startup()` and the first
`tokio::spawn(`, and the latch's stamp is now taken only on a custody
refusal. Separately, SV-X's round 2 found CI's no-mesh daemon clippy (the
`linux` job) red on A8-02's `custody_dir` test helper, which `0e90898e`
gates on the `mesh` feature. The delta's other candidates are not itemized
here. With the cap reached, no further round runs before the push unless a
major turns up.

**Tried and withdrawn: do not retry blind.** `future/0309` records both
attempts and what a fix must decide.

- **Opening trusted reads with `FILE_SHARE_READ` only.** It refuses a read
  while another process holds a writer. But for the length of every read it
  also blocks every external writer, rename-over and delete. A grant set (a
  revocation included) or a snapshot delivered during a poll then fails to
  land, and a boot read collides with a copy in progress. Both readers are
  back on std's default share (read, write, delete), as at `e4ca2608`.
- **Refusing any file or directory with `FILE_ATTRIBUTE_REPARSE_POINT`.** It
  also refused reparse points that are not links: Data Deduplication stubs
  and Cloud Files (OneDrive) placeholders. It missed a junction ancestor in
  the absent-file walk, left `config.toml`'s reader uncovered, and was
  itself a name-after-open check.

**What stays:**

- the first-existing-ancestor walk for an absent file;
- only NotFound is "none yet" at boot, for the snapshot and the grant set.
  On Windows' `ERROR_SHARING_VIOLATION` the read retries 10 times, 100 ms
  apart (about 0.9 s), and then the boot caller refuses. The bound is an
  unmeasured choice. Since #676's round, the root's boot read is retried
  too, and each attempt runs on the blocking pool;
- the panic-path bound (`4d7c78c2`);
- the ordering move: the grant-set check runs right after `Store::open`.

Two of A8-02's pins in the table above are renamed at the head:
`a_refused_boot_snapshot_refuses_the_start_before_the_absent_arm` is now
`only_an_absent_boot_snapshot_is_none_yet_and_any_other_failure_refuses_the_start`,
and `only_a_custody_refusal_of_the_grant_set_refuses_startup_table` is now
`only_an_absent_or_readable_grant_set_starts_table`.

**Proof.** SV-X's round 2 ran at X's `b14d3cca`, which is `882b3efc`. Its
unspliced baselines were `fe3c04b7` (ipc, store and kernel: 293), `c7556151`
(mesh: 241) and `59433c8a` (daemon and agora: 663). Every splice listed below
went RED unless the row says otherwise. X's narrowing commit, `8abf2df9`, is
`0e90898e`.

| Change | Pins (lane) | Proof |
|---|---|---|
| the first-existing-ancestor walk (`882b3efc`, kept) | every: `dir_custody::tests::an_absent_file_is_absent_only_beside_a_directory_in_custody_table` (+2 rows), `…::the_windows_reader_judges_an_absent_file_by_its_first_existing_ancestor` (scrape; renamed at `0e90898e` from `…::the_windows_reader_shares_read_only_and_refuses_reparse_points`). Windows: `file_acl::tests::an_absent_file_and_parent_are_judged_by_the_first_existing_ancestor` | `6aae75f5` (RED on a pre-existing row); `b630c329` (a splice that ignores inherited entries turns the new ancestor row RED); the walk scrape `babc897d` (a compiling splice); the orchestrator's direct run on the absent-dir table (above). At the head (SV-X r3): the walk `5d8151a2`. The Windows rig: the splice run |
| only NotFound is "none yet" (`882b3efc`) | every (mesh): `supervisor::tests::only_an_absent_boot_snapshot_is_none_yet_and_any_other_failure_refuses_the_start` (scrape); every: `grants::install::tests::only_an_absent_or_readable_grant_set_starts_table` | `b6c33c33`, `6026c261`; `7df402c4` |
| the bounded boot retry (`0e90898e`) | every: `dir_custody::tests::a_held_boot_read_is_retried_a_bounded_number_of_times_table`, `grants::install::tests::a_held_grant_set_is_retried_then_starts_or_refuses_table`, and the boot-read scrapes. Windows: `grants::install::tests::a_grant_set_held_by_another_handle_is_retried_then_refused` | SV-X r3: the retry arm `ddceab82`, the bound `19c8d31a`, the grant set's retry `0f7eb54b`, the boot reads `4e2b1512`, `4bedcac9`. The Windows rig: the splice run |
| the ordering move (`882b3efc`; anchors `0e90898e`) | every: `main_rs_code_tests::main_takes_the_supervisors_root_and_reads_the_grant_set_in_custody_before_the_poller` (scrape) | `b3e99272` (the check moved back into the mesh block); the anchors (SV-X r3): below the reconcile `900b959c`; a detached spawn above the check `8e492351` (main has no `tokio::spawn(` after `Store::open` inside `daemon_main` to move below, so this is the realistic regression) |
| the stamp off the async thread (`882b3efc`; refusal-only at `0e90898e`) | every: the snapshot-tick and grant-poller scrapes | `b6723604`, `eb3d6ed8`, `bd1bb7d1`. A stamp taken on the async thread through a re-cloned path passes both scrapes (`9972f087`, `2c3154de`: GREEN, a gap in a neutral item). The refusal-only filter (SV-X r3): `2d683162`, `3446c10d` |
| the panic-path bound (`4d7c78c2`) | every: `runtime_shutdown_tests::a_panic_with_a_stuck_blocking_job_still_unwinds_within_the_bound` | the orchestrator's direct runs, with no run ids. With the guard's drop made a plain drop, both runtime pins went RED. On the pre-fix shape (no guard), only the panic pin went RED, so it discriminates on its own |
| `custody_dir` gated on `mesh` (`0e90898e`) | CI's no-mesh daemon clippy (the `linux` job) | SV-X's round 2 found it RED at `b14d3cca` (`custody_dir` never used); the narrowing commit's author ran it clean |

### The #676 review round

The coordinator posted the PR's one `/review`, at effort `xhigh` on Fable
5.1, against `07d94742` (CI run `38900093891`, coverage certified). It
returned 7 inline findings and 2 in its summary. The same head's `windows`
lane failed only its rustdoc step: every test passed (2683 run, 2683
passed). The cause was an intra-doc link that resolves only off Windows.

| # | finding (path:line at `07d94742`) | outcome | direction |
|---|---|---|---|
| 1 | `main.rs:1991`: main's second, custody-checked root read only WARNed on a non-custody failure, and then never spawned the grant poller, so a seat could start and deny every grant under `on` for its whole life | **fixed** `d06966cb`: one verified root. `MeshSupervisor::root_pub_sec1()` hands main the bytes `start` read in custody, and main's second read is deleted. A root that cannot be read at boot is now always `start`'s startup refusal, which names the file and the cause, instead of a running seat that denies every grant: availability traded for loudness | tighten (no authority loosened) |
| 2 | `supervisor.rs:4461`: the root's boot read had no sharing-violation retry, unlike the snapshot one line later | **fixed** `d06966cb`: it goes through `read_trusted_file_and_dir_at_boot` | tighten (availability) |
| 3 | `dir_custody.rs:388`: the boot reads ran synchronous Win32 calls on the async runtime thread, up to 10 times | **fixed** `d06966cb`: each attempt runs in `spawn_blocking`, and a failed blocking task is a failed read, never "absent" | neutral |
| 4 | `file_acl.rs:864`: the absent file-only path was handled twice | **fixed** `d06966cb`, behaviour-neutral: one path | neutral |
| 5 | `dir_custody.rs:348`: a third 100 ms retry constant | **not changed**. The three pauses are separate knobs that share a value. One constant would let a retune of the accept-loop backoff silently move the boot-read bound | — |
| 6 | `loopback-sshd-windows.ps1:594`: the restore lock reported every open failure as "another restore may be running" | **fixed** `7f62fd5e`, `4f62fd3e`, `942100eb`: only a sharing violation (HResult 0x80070020) gets that wording, every other fault throws its own message, and once revert has recorded its decision, every later failure gives its cause first and then says the decision stands (with "rerun" only where a rerun can succeed). (ae) adds the checks | neutral (fail-closed either way) |
| 7 | `main.rs:2731`: the Windows custody test helper is written six times across five crates | **not changed**: test-only duplication. Consolidating it means changing five crates' dev-dependency features and every Windows rig, outside this round | — |
| 8 | `config.rs:1511`: the source-scrape helper is copied into eight tests | **not changed**: test-only, the same cross-crate refactor | — |
| 9 | `changelog.d/mesh-trust-files-refused-unless-readable.md:9`: new normative behaviour has no `invariants.md` text, and neither has #667's W44 custody rule | **held** (design, the operator's): the invariant text and a checklist line were drafted for approval in the PR's operator block. *Ruled 2026-10-16: committed, with two amendments (§The Astra pass, the operator's rulings)* | — |

The rustdoc failure was fixed in `ab9af4f2`: the link names
`crate::read_trusted_file_and_dir`. A workspace-wide
`cargo doc --target x86_64-pc-windows-gnu` with `-D warnings` is clean. The
missing Windows rustdoc in the local gate is a tooling gap, which the
coordinator is raising with the operator.

The round's fixes had their own local pre-check (`/code-review` at
`medium`) before the push, and their own splice proofs: SV-X for X's pins,
SV-Z for the `.ps1`. The pre-check found a regression in the first `.ps1` fix (a non-sharing lock fault lost the decision note) and four guard and naming items in X's, all fixed (`4f62fd3e`, `009e5207`). SV-X round 4 at `da1dea18` (= `d06966cb`): main's guard `72be05f8`, `f2cffef3`, `290b19f9`; the supervisor's `ef4cff35`, `0fd4074e`; the refusal on a failed root read `1417fdae` (`start_seeds_a_cached_voucher_only_for_the_pinned_root`); the blocking-pool scrape `7aefe4b8`; the retry tables `7999490a`, `9d1d4d52`; baselines `98425f51`, `c5bace2f`, `011ce676`; `Cargo.lock` unchanged. The orchestrator's direct runs at `009e5207`: the new behavioural `supervisor::tests::the_supervisors_root_is_the_file_it_started_on_and_the_gates_anchor` RED with the getter returning other bytes, and `main_takes_the_supervisors_root_and_reads_the_grant_set_in_custody_before_the_poller` RED with a second root read spliced in before the poller's spawn. The `.ps1` cases: SV-Z re-staged the operator's mjolnir run at the final script (below).

**The delta** (`/review 07d94742..` at effort `xhigh` on Fable 5.1, at
`808faec5`, CI run `38907471999`) returned 7 inline findings and no MAJOR,
which is the cap, so no further round ran. Six were fixed and one was not
changed:

| # | finding (path:line at `808faec5`) | outcome |
|---|---|---|
| 1 | `loopback-sshd-windows.ps1:822`: the rerun advice keyed on the prose "by hand" | **fixed** `2b711e28`, `27639663`: a typed mark, `Data['advice']`. It is 'hand' on the four hand-restore refusals and 'wait' on the held lock, and is read by one helper (`Get-Advice`), never from the text. `revert` adds no rerun advice to a marked cause. The callback meets a 'hand' refusal once, with no retry and no "run revert", and still retries a held lock within its budget |
| 2 | `loopback-sshd-windows.ps1:599`: `throw $_` | **fixed** `2b711e28`: a bare `throw` (cosmetic here; the behavioural message checks guard the rethrow) |
| 3 | `loopback-sshd-windows.ps1:823`: two rerun directives on the sharing path | **fixed** `2b711e28`: one directive. The held lock's own "wait for it, then rerun" carries the mark |
| 4 | `phase-2-loopback-sshd-runbook.md:526`: "a rerun restores the generation" is false after a late task-removal fault | **fixed** `2b711e28`, `27639663`. The runbook says the rerun only clears the stale task. A callback retry after a landed restore logs "had already landed", not "installed nothing" |
| 5 | `main.rs:2798`: the one-root guard was bypassable through a renamed binding or a helper | **fixed** `c3cd0789`, `2c03d2bf`. In main's whitespace-free production text, `root_pub` occurs exactly once, as `supervisor.root_pub_sec1()`, and `root-pub.sec1` not at all. The comment states the residual: a helper in another daemon module is outside main's text |
| 6 | this record, the A8-02 row: "the root's two reads" | **fixed** here |
| 7 | `dir_custody.rs:400`: a third copy of the blocking-read shape | **not changed**. The three sites differ on purpose (the ticks stamp a custody refusal; the boot reader retries), and each has its own scrape |

The delta's fixes had their own local pre-check (`/code-review` at
`medium`). It found that the callback path ignored the new mark, which is
fixed in `27639663`. It also found the guard's comment overclaiming and its
match fragile under rustfmt, fixed in `2c03d2bf`. The current guard's proof:
X's splices (a renamed binding, a helper in main) both go RED, and a
chain-split reformat stays GREEN. The orchestrator's independent splice (a
renamed binding read before the poller's spawn) goes RED. The `.ps1`
script is final at `27639663`.

**The narrowed review** (`/review 484cc952..` at effort `high` on Opus
5.5, at `6956ac02`, run `38976996925`) covered the rulings round. It
returned 8 inline findings. Its coverage is not certified: 13 of the 15
files in range were not read, and the operator accepted the gap. Each
outcome is the operator's ruling (2026-10-16):

| # | finding (path:line at `6956ac02`) | outcome |
|---|---|---|
| 1 | `install.rs:547`: the unread-file budget keys on the file's version, which an account outside custody controls, so touching or appending to a refused file rows every poll; the `GrantSetSource` doc called the budget a bound | **doc**: the `GrantSetSource` and `on_read` docs say the budget bounds no such writer; a stated residual, folded into `future/0313`. No rate bound |
| 2 | `install.rs:741`: the boot read retries only a sharing violation (os error 32), so a byte-range lock (33) at boot refuses startup at once, and the one-poll grace's reason ("five times the boot read's ~1 s retry") does not hold for a lock | **doc** `34b57811`: the `on_read` doc and ruling 4 corrected. The boot case is a stated residual, owed — the phase-8 close triage |
| 3 | `install.rs:506`: after R-B's revert, a holder that keeps writing under its hold rows every poll, and no residual or `future/` item says so | **doc**: a stated residual, folded into `future/0313` |
| 4 | `install.rs:533`: the budget was spent before the row was appended, so a failed append lost the row for good while the budget counted it reported | **fixed** `34b57811`: only a row that lands spends the budget. A failed append clears the read-failure budget or resets the custody latch, so a later poll that still refuses the file, or still finds it unread, WARNs and appends it (a held first poll in between is quiet). Pin: `grants::install::tests::a_lost_unread_file_row_is_appended_at_the_next_poll_table` (every lane, both reasons) |
| 5 | `install.rs:386`: the read-failure budget copies `RefusalLatch`'s rule | **not changed**: folding it into the latch is `future/0312`'s fix shape (the pre-check's #12) |
| 6 | `CLAUDE.md:157`: a mesh and grant-plane headline sits in the root checklist, not in `.claude/rules/mesh.md` | **split**, texts approved by the operator (2026-10-16): the Windows custody part stays in the checklist, and the every-OS clause moves to `.claude/rules/mesh.md` as a headline, "(only NotFound is absent)" added so it stands alone |
| 7 | `tools/fleet/test-mesh.md:124`: the maintenance-install note names only `read_failed` | **fixed** `34b57811`: it names both reasons, as the grant-ceremony runbook does |
| 8 | `install.rs:484`: the error is classified in five separate passes | **not changed**: it goes with `future/0312`'s rework |

**Proof.** SV-R1, a fresh verifier, spliced the :533 fix at `d035937a`,
which differs from `5e487e1c` only in comments and docs:
- The new pin went RED with the custody latch's reset dropped ("custody_refused: the
  lost row is appended at the next poll", `[]` against
  `["custody_refused"]`).
- It went RED, the same way for `read_failed`, with the read-failure budget set
  whether or not the row landed.
- It went RED with `audit_rejection` reporting every append as landed, for both reasons.
- A fake that never fails an append fails the pin's INSTRUMENT check.

Each splice was restored and the tests ran GREEN again. W5 of the
Windows splice set no longer applied, because `34b57811` wrapped its
context, so it was rebased. The other 13 apply with offsets and no fuzz.
Only W5's predicted RED set changes: it adds the new pin, and the Windows
baseline is now 24.

The operator re-ran the set on mjolnir at `5e487e1c` (2026-10-16, over
the elevated ssh logon). The baseline was 24/24 before and after, and
**16 of 16 runs matched their predictions**, W5's five REDs included.
W13 and W14 stayed GREEN as predicted. Transcript
`splice-676-5e487e1c-mjolnir.txt`, sha256
`32e9f67b706941c191a465b5e544321600ae744037d0af2d13e191daccf78ddb`.
Every later commit changes only comments and docs.

SV-R1's claims check found wording slips in the round's comments and
docs, and all of them are fixed in `5e487e1c`.

## Verdict

**No critical or major open** (as built, recorded 2026-10-22). Neither round
found a critical finding. The Claude review's one major
(W1) and its gate minor (W44) are fixed, were proven red on the Windows lane
(runs A and B), and are merged (#667, `e4ca2608`). Astra rates A8-01 and
A8-02 major, and the Claude verifiers rate them minor; by the operator's
ruling the record keeps both ratings (§The Astra pass). Both are fixed and
merged (#676, `3ae3318c`). The verdict needed all four of these, and all
four hold:

1. **#667 merged green: HOLDS.** `gortyn/8-security-fixes` merged into
   `gortyn/phase-8` as `e4ca2608` on 2026-10-16, with every CI lane green on
   its final head `466f24ef` (CI run `38875348740`).
2. **The `.ps1` self-test on mjolnir: HOLDS**, for #667's script and for
   the Astra round's. The operator's 2026-10-16 run at #667's
   final head passed: 117 checks, OK, on the script with sha256
   `55956251de701f7880367b4af077a779cff44f0b7ae3e9031635e41cb6307bf4`. An
   earlier run (100 checks, OK, sha256 `ba2ce1a1…`) covered the script before
   #667's review round. The Astra round changes the script (A8-03, A8-06, R1,
   N2), so the condition is now the self-test at the Astra fix PR's final
   head: **153 checks, OK**, on sha256
   `95a52a7d27eff452f47192c91e64019b5c48944600394ab36c0284812d4dba8b`. That
   is the script at `27639663`, after #676's review round and its delta. The
   operator's run on 2026-10-16 passed: 153 checks, OK, and all 37 runs
   matched (§The Astra pass). Any later change to the script restages it.
3. **The attended-visit pins: HOLDS** (2026-10-16, operator-run at
   `eec2222c`). These had to pass on mjolnir in an elevated console:
   `connect_pipe_refuses_an_administrators_owned_server` (with no
   `DEFERRED[not-elevated]` line),
   `connect_pipe_admits_the_host_pipe_elevated_or_not`,
   `an_owned_pipe_instance_is_owned_by_this_process_elevated_or_not`,
   `the_helper_pipe_is_owned_by_the_helpers_own_sid_and_admitted` and, new
   from A8-02, `a_custody_file_grants_the_account_and_system_and_reads_back`.
   Both parts of the visit restage at the Astra fix PR's final head: the
   elevated pins, and the dead-man's deliberate T+N callback with its
   `StartBoundary` read, run on the changed script.
   - **Part A: all five passed**, with no `DEFERRED` line, at `eec2222c`.
     Transcript `attended-A-676-eec2222c-mjolnir.txt`, sha256
     `c3483d94b872c017493d270697179d48133c6d9accdccc001e066ff1d3e14b15`.
   - **Part B: the dead-man fired as designed.** The SYSTEM task ran the
     callback about 2 s after its T+5 boundary. The log reads "callback for
     <g>: rolling back", then "REVERTED <g>: listen=wildcard". No
     generation and no task remained, and `sshd_config`'s hash was
     unchanged. Transcript `attended-B-676-eec2222c-mjolnir.txt`, sha256
     `49c4e19592a4b79a637923db1abb952e9b0c4145693a96186228af78f3d4a1c0`.
   - **W43, a measured correction.** The staged expectation was that the
     time trigger's `StartBoundary` would read back ending in `Z`. It read
     back as local time with an explicit offset (`…15:24:09-07:00`), the
     same instant as the UTC boundary the script sets. A probe confirmed
     the stored form: a throwaway SYSTEM task registered with a `Z`
     boundary is stored, in its exported XML and in the COM and CIM views
     alike, as local time with the offset (transcript
     `w43-probe-676-mjolnir.txt`, sha256
     `62755424a036f944db6e86c7fbde5c854817370a14cd9a64897ea0b12de942be`).
     A boundary with an explicit offset is a fixed instant, so a time-zone
     or DST change cannot move it. W43 holds; the expectation, not the
     script, was wrong.
   - **One deviation, stated:** both parts ran over the elevated OpenSSH
     logon (High Mandatory Level; a key logon for an Administrators account
     gets the full token), not at the console. Part A's elevation check and
     its no-`DEFERRED` check confirm the token the pins need.
4. **The Astra fix PR: HOLDS.** #676 (`gortyn/8-astra-fixes` →
   `gortyn/phase-8`) merged as `3ae3318c` on 2026-10-17, with every CI lane
   green on its final head `47dd035a` (CI run `38982931899`). The Windows
   splice runs HOLD: #677's two runs showed exactly the predicted REDs, and
   so did the rulings round's mjolnir run, 16 of 16 (§The Astra pass), and
   the narrowed review's re-run at `5e487e1c`, 16 of 16 (§The #676 review
   round). Between the attended visit's `eec2222c` and the final head, the
   `.ps1` is byte-identical to `27639663`'s. The `proxenos-hcs-helper` and
   `proxenos-audit` diffs are comment-only, and the one code fix
   (`34b57811`, a lost refusal row retried in `grants/install.rs`) is
   covered by the `5e487e1c` re-run. No code under the elevated pins changed.

## What this changes for 8.5

8.5 waited on the verdict, which now holds (§Verdict): #667 and #676 have
merged. W1's client-side owner check and W44's state-dir custody are behaviour
changes on every Windows seat and dialer. The Astra fixes add more:
custody judged on `config.toml`'s read handle; custody of the mesh trust
chain and `ssh\host-pins`, with their directories; on every OS, a bounded
runtime shutdown (proxd's exit waits at most 2.025 s for a stalled blocking
job, a panic included); and, also on every OS, a startup refusal for a
snapshot or grant set that is present but unreadable. mjolnir and saga were migrated by hand for W44 before #667
merged. **On the Windows seats, mesh files are copied into place, never
moved** (`tools/fleet/test-mesh.md`, re-root step 5): a moved file keeps
its old DACL, and A8-02's read refuses it. Both seats were measured clean
for A8-02 on 2026-10-16 (§The Astra pass), so the fix refuses neither.
M8.5's record lists every `expect=open` seat (mjolnir, saga). No wire, IPC
tag, error code or config key changes, and phase-8 adds no audit kind. The
total was 60 when this was written; it is 61 since release-readiness's
`recipe.updated` (`2a9ce2b8`, reached `gortyn/phase-8` through #713). Two reasons are
appended to `grant.set_rejected`: `custody_refused` and `read_failed`, for a
polled grant-set file that is there but was never read. After copying mesh
files onto a seat, check that proxd's account can read them.
