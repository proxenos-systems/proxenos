# gortyn/phase-8 code security review (8.1–8.4) — 2026-10-16

> **Status:** recorded; dispositions approved by the operator 2026-10-16; fixes
> pending on `gortyn/8-security-fixes` (sub-PR into `gortyn/phase-8`). **59
> findings: no critical, 1 major, 17 minor, 41 note** — 56 confirmed by a
> verifier, 3 plausible (W6's residual, W24, W58: each rests on a named,
> unmeasured platform fact); **2 refuted** (W27, W62). W6's claim as stated was
> also refuted; its narrower residual is the finding counted, at minor. The
> major (W1) and W44 (minor, ruled a gate) are OPEN until the fix PR merges;
> every other finding is dispositioned below. The operator's additional GPT-6
> Astra round runs over the whole phase after the fixes merge (§The Astra
> pass).
>
> The ship gate of gortyn/phase-8 ([PRD](phase-8-windows-fleet-ssh.md)
> decision 12, P8-28): the code-complete review of 8.1–8.4's integrated diff
> before 8.5 serves a real key to a peer. **Verdict: not yet "no critical or
> major open"** — 8.5 is gated on the fix PR closing W1 and W44.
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
W62 are refuted (below). Every fix tightens; none loosens a gate. Pins and
splices are added by the fix PR and recorded there.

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
| W4 | confirmed, minor→note (V4) | First-connection owner auto-create has no principal filter; the host DACL admits SYSTEM, so a SYSTEM client first on a fresh store would own it. Latent: no SYSTEM client exists. **Fix** (operator, 2026-10-16): keep the SY ACE; refuse SYSTEM-first auto-create |
| W9 | confirmed, minor→note (V9) | The scanner accepts `expect=open` on any OS; the exemption is visible in every report row. Refuse it off Windows; an EXEMPT line; the M8.5 record lists every marked seat (operator, 2026-10-16: mjolnir and saga) |
| W10 | confirmed, minor→note (V9) | The scanner's PowerShell fail-closed half is untested. An in-band end sentinel |
| W11 | confirmed, minor→note (N1; U2 had rated it minor-or-note) | `ImpersonationGuard` ignores `RevertToSelf`'s result. Check and abort |
| W12 | confirmed (N1) | A stale "`None` keeps the default ACL" doc; the `None` path is dead. Drop the `Option` |
| W13 | confirmed (N1) | Two comments misclassify `ERROR_NO_DATA` (mio maps it to a connect) |
| W14 | confirmed (N1) | A door accept-loop panic would leave the seat serving without its door; no reachable panic found. A fail-stop guard |
| W16 | confirmed (N1) | A second new `unsafe` block, test-only, against decision 14's and P8-7a's "one block". Reuse the production helper, or disclose |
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
- Not taken: the `SO_REUSEADDR` bind test (W7 goes to a future/ item).

## The Astra pass

An additional round, by operator ruling (2026-10-16): once the fix PR merges
into `gortyn/phase-8`, the operator runs a GPT-6 Astra review over the WHOLE
phase (`main...gortyn/phase-8` at its post-fix head: code, scripts and
records), briefed with this record's findings and their fixes so it checks the
fixes and hunts for what this review missed. Its findings are merged here with
cross-model agreement per finding.

## What this changes for 8.5

8.5 waits on the fix PR: W1's client-side owner check and W44's state-dir
custody are behaviour changes on every Windows seat and dialer. W44's
owner+SYSTEM refusal would refuse the existing seats' inherited state dirs, so
mjolnir and saga are migrated by hand before a bundle carrying it reaches them.
M8.5's record lists every
`expect=open` seat (mjolnir, saga). No wire, audit kind, reason, IPC tag,
error code or config key changes; kinds stay 60.
