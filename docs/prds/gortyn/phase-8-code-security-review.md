# gortyn/phase-8 code security review (8.1–8.4) — 2026-10-16

> **Status:** recorded; dispositions approved by the operator 2026-10-16; every
> fix INTEGRATED on `gortyn/8-security-fixes` (head `aced35e0`, with
> `gortyn/phase-8` merged in at `7a8ef5ad`), whose sub-PR into
> `gortyn/phase-8` has not merged yet. §Fixes gives each finding's commit, pins
> and proof. **59
> findings: no critical, 1 major, 17 minor, 41 note** — 56 confirmed by a
> verifier, 3 plausible (W6's residual, W24, W58: each rests on a named,
> unmeasured platform fact); **2 refuted** (W27, W62). W6's claim as stated was
> also refuted; its narrower residual is the finding counted, at minor. The
> major (W1) and W44 (minor, ruled a gate) stay OPEN until the fix PR merges
> green; every other finding is dispositioned below. The operator's additional
> GPT-6 Astra round runs over the whole phase after the fixes merge (§The
> Astra pass).
>
> The ship gate of gortyn/phase-8 ([PRD](phase-8-windows-fleet-ssh.md)
> decision 12, P8-28): the code-complete review of 8.1–8.4's integrated diff
> before 8.5 serves a real key to a peer. **Verdict: PENDING**, not yet "no
> critical or major open": 8.5 is gated on the fix PR closing W1 and W44.
> §Verdict lists what closes it.
>
> **Read with:** the [PRD](phase-8-windows-fleet-ssh.md) (decisions 3–12, §The
> normative surface, §Codex review focus, §Risks, the P8-1…P8-27 close texts)
> · [`phase-6-code-security-review.md`](phase-6-code-security-review.md) (the
> shape this record follows) · `future/0262`, `future/0271`, `future/0272`.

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
| W6 | refuted as stated; residual plausible (V5) | The claim that a second account reaching a joined IPC instance (0262) is served "with owner authority" is refuted on an owned store (dispatch keys by SID → `AutoCreateRefused`). Residual: on an EMPTY store a second account so placed would become the owner | **doc**: `future/0262` §Bounds sharpened; the "owner = first connection" rule is kept (operator, 2026-10-16) |
| W7 | confirmed (V6) | The SSH bridge's "always loopback, the seat's own services" is Unix-shaped: on Windows any standard user can bind `127.0.0.1:22` while sshd is down (and possibly while it runs: sshd sets `SO_REUSEADDR`, unmeasured). An admitted dial then spends a counted use and leaks the client banner before the CLIENT's host-key check aborts; proxd's own pin checks pass (they compare the served keys). `future/0147`'s resolution overstates | **doc** now (`destination_for`, `future/0147`); a listener-owner check filed as a future/ item (operator, 2026-10-16: new `unsafe` Win32 code is out of proportion for this round) |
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
| W8, W57 | `0cf0f97f` | the `.ps1` self-test's new cases | none run: no PowerShell off Windows, so no splice (stated deviation); the self-test passed on mjolnir 2026-10-16, 100 checks OK, on the script before #667's review round; the round's script is owed its run (§Verdict) |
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
  review round. The round changed the script (§The #667 review round), so its
  run is owed again: 117 checks expected.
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
| 7 | W4 hard-codes LocalSystem in the identity store; the alternative requires the daemon's own account as first owner, checked at the dispatch door | not changed: the operator kept W4 and asked for the alternative to be revisited (2026-10-16), filed as `future/0301` (Trigger: the service-seat work, or a second non-SYSTEM principal reaching an empty store) | — | the operator's ruling |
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
is kept and `future/0262` sharpened (W6); the remote-client rejection is a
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
  runs) before a bundle carrying the fix reaches them. Whether that migration
  has run is not recorded here.
- **The helper pipe names its owner** (W1 follow-on): `helper_pipe_sddl`
  carries `O:<the helper's own process SID>`. It does not widen what the
  client admits; it keeps a same-user elevated console helper reachable
  (`92420484`).
- **An OWNER RIGHTS ACE on the helper pipe:** `(A;;RC;;;OW)` limits the
  owner's implicit rights to `READ_CONTROL`. The fixer confirmed that nothing
  rewrites the pipe's DACL after creation (`f18d730f`).
- **`--account`: refused by design.** A helper service under any account but
  LocalSystem owns its pipe as that account, and W1's client check refuses
  it. The future Hyper-V-Administrators narrowing must revisit
  `connect_pipe`'s admitted set. This is stated in `install_service`'s doc
  (`proxenos-hcs-helper` `service.rs`) and in invariants.md's privilege-split
  bullet; no future/ item is filed.
- **The W4 and F1b invariant wording: approved as drafted**, and applied by F7
  (`1f10a114`). invariants.md now reads: "LocalSystem (`S-1-5-18`) is never
  created as the owner: on an empty table its first connection is refused
  like a second identity's (`AutoCreateRefused`, WARN), though the host
  pipe's DACL admits it (gortyn/phase-8 review W4)". The HCS privilege split
  reads: "the pipe is OWNED by the helper's own token user (`LocalSystem` for
  the service), so the daemon's `connect_pipe` owner check (W1) admits it; a
  helper service under any other account is refused".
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
- Not taken: the `SO_REUSEADDR` bind test (W7 goes to a future/ item).

## The Astra pass

An additional round, by operator ruling (2026-10-16): once the fix PR merges
into `gortyn/phase-8`, the operator runs a GPT-6 Astra review over the WHOLE
phase (`main...gortyn/phase-8` at its post-fix head: code, scripts and
records), briefed with this record's findings and their fixes so it checks the
fixes and hunts for what this review missed. Its findings are merged here with
cross-model agreement per finding.

## Verdict

**PENDING.** No critical finding; the one major (W1) and the gate minor
(W44) are fixed on `gortyn/8-security-fixes` and proven red on the Windows
lane (runs A and B), but are not closed. The verdict becomes "no critical or
major open" only when all three of these hold; none does yet:

1. **The fix PR** (`gortyn/8-security-fixes` → `gortyn/phase-8`) merges with
   every CI lane green on its head.
2. **The `.ps1` self-test on mjolnir** passes at the fix PR's final head:
   117 checks, OK, on the script with sha256
   `55956251de701f7880367b4af077a779cff44f0b7ae3e9031635e41cb6307bf4`. The
   operator's 2026-10-16 run (100 checks, OK, sha256 `ba2ce1a1…`) covered the
   script before #667's review round changed it.
3. **The attended-visit pins** pass on mjolnir in an elevated console:
   `connect_pipe_refuses_an_administrators_owned_server` (with no
   `DEFERRED[not-elevated]` line),
   `connect_pipe_admits_the_host_pipe_elevated_or_not`,
   `an_owned_pipe_instance_is_owned_by_this_process_elevated_or_not` and
   `the_helper_pipe_is_owned_by_the_helpers_own_sid_and_admitted`.

## What this changes for 8.5

8.5 waits on the fix PR: W1's client-side owner check and W44's state-dir
custody are behaviour changes on every Windows seat and dialer. W44's
owner+SYSTEM refusal would refuse the existing seats' inherited state dirs, so
mjolnir and saga are migrated by hand before a bundle carrying it reaches them.
M8.5's record lists every
`expect=open` seat (mjolnir, saga). No wire, audit kind, reason, IPC tag,
error code or config key changes; kinds stay 60.
