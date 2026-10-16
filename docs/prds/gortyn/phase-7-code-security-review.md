# gortyn/7.1–7.3 code security review — 2026-10-15

> **Status:** recorded; dispositions approved by the operator on
> 2026-10-15. (Dates: the operator's rulings and the amendments they
> authorize carry the operator's local date, 2026-10-15 for every ruling in
> the review itself and 2026-10-16 for the addendum's; measurements carry
> their UTC time with a `Z`, which on 2026-10-15's evening already reads
> 2026-10-16.) The fixes LANDED on `gortyn/7-security-fixes` (#665, a sub-PR
> into `gortyn/phase-7`, after this record; §Fixes as landed), merged as
> `12ea55ac`. The operator's GPT-6 Astra pass over the whole phase then
> found 4 minors and 1 nit this review missed; their fixes land on
> `gortyn/7-astra-fixes` (§Addendum: the GPT-6 Astra cross-model pass).
> **23 dispositioned items, no
> critical, no major:** 18 minor (S1–S18: 7 reached independently by
> units on two models — S1, S2 (three units), S5, S8, S9, S13, S15 (three
> units), four of them also verifier-confirmed; 7 raised by one unit and
> confirmed by a verifier; 1 raised by a verifier itself (S18, V10); 2
> plausible at review, both confirmed by measurement (S6 2026-10-16
> 03:58Z, S7 03:48Z); 1 confirmed flow with a plausible
> leak), 2 downgraded minor → nit (S19, S20) and 3 nit rows
> (S21–S23; S23 gathers about twenty code nits and four test nits). 5 raw
> findings were refuted. Dispositions: 10 behaviour fixes in 13 commits
> (S1–S6, S8–S10, S20; S1 in two — the core limit, then `NotDumpable`,
> shipped once odin's live sign admitted it — and S8 in three, the second
> closing its two remaining windows by the operator's ruling of
> 2026-10-15, the third rolling a failed install back whole, found by the
> local pre-check before the first push), 1 G-item for 7.5 (S7, confirmed: the PIN dialog survives
> the helper's kill), one grouped test commit (S11–S13, S21 and S23's
> test nits), one grouped doc commit (S14, S15's code comment, S17, S19's
> close-text deviation, S23's doc nits, and the S2 and S3 amendments), 6
> items owed by 7.4 (S14's runbook line, S15's and S19's normative
> wording, S16, S18, the Linux app's stopped-install recovery line), 1
> carried to 7.5's kickoff (S22), and 4 recorded residuals (S19's optional
> tightening, not taken; the trust note as S2 narrows it; swap and
> hibernation; a stopped, broken Linux app install, #665 round 1). What the fixes leave unpinned or
> unmeasured is listed under §Residuals, not counted among the three.
>
> The ship gate over 7.1–7.3 (the review kickoff's "the DARK switch flips
> only after every disposition lands"; the [PRD](phase-7-yubikey-approval.md)'s
> §Review record, "Code-complete security review — 2026-10-15"):
> `const SELECTION: Selection = Selection::Dark`
> (`crates/proxenos-daemon/src/grants/signing/ask.rs:258` at `2e62b1ca`,
> `:285` after the fixes) stays Dark until
> every disposition that precedes the flip has landed: the fix sub-PR
> merged, the Astra round's sub-PR merged, and 7.4's items above landed. S6 and S7, the fourth condition,
> were measured (2026-10-16 03:58Z and 03:48Z) and dispositioned (S6
> fixed, S7 a G-item).
> S22 and S7's G-item are 7.5's own instructions and the residuals are
> recorded, not landed; 7.5 flips it.
>
> **Read with:** the [PRD](phase-7-yubikey-approval.md) (decisions 3–6, 8,
> 16–18, §Approval surface, §Custody table, §Data inventory, the trust
> note) · [`phase-6-code-security-review.md`](phase-6-code-security-review.md)
> (gortyn/phase-6's record, the precedent this record follows).

## What the review covered

A snapshot of `gortyn/phase-7` at `2e62b1ca` (the merge of 7.3's sub-PR
#654), against `c5e01fae` (#621's merge, the 7.0 spike), the first-parent
base of 7.1's merge `7571284a`. The code range ends at 7.3's code head
`8975dd8c`; the commits past it to `2e62b1ca` add only 7.3's records. In
range: 7.1 (#631), 7.2a (#643, #647), 7.2b (#644, #651) and 7.3 (#654).
7.4 (docs) and 7.5 (the legs) follow this review.

| Range | What | Size |
|---|---|---|
| `c5e01fae..2e62b1ca` | gortyn/phase-7 7.1–7.3, 94 commits | 132 files, +15,174 / −426 |
| the same, code only (`crates/ app/ proto/ macos/ scripts/ tools/`) | | 93 files, +13,787 / −335 |

The code denominators include inline test modules; `Cargo.lock` files and
docs are excluded. The review judged the selection loop's **Live** arm as
if flipped: the rigs already run it (`RIG_SELECTION = Live`).

The crate map as built (Q17): `proxenos-factor` (the Linux helper,
`#![forbid(unsafe_code)]`), `proxenos-piv-card` (the APDU module, shared by
the Linux helper and the Mac FFI), `proxenos-piv-attestation` (the
attestation decode), `macos/proxenos-factor-ffi` (its own workspace and
`Cargo.lock`; 7 `extern "C"` functions), the Swift `yubikey_piv` mode in
`macos/proxenos-approval/`, and in the daemon the enrollment read
(`approval/enrollment.rs`), the helper resolution (`approval/runner.rs`),
`prefer_factor` (`approval.rs`, `config.rs`) and the candidate loop
(`grants/signing/ask.rs`).

## How it ran

The kickoff's orchestration, as amended by the operator on 2026-10-15: an
**Opus 5.5 orchestrator** that planned, dispatched, merged the findings and
wrote this record, and did none of the attacker-side analysis itself. Every
agent was read-only, so every finding was argued from the tree; execution
comes with the fixes, where each behaviour fix's pin goes red under a splice
of its fix.

- **16 finder runs, one lens × one surface each:** 14 on **Fable 5.1**, 2 on
  Opus 5.5 at max effort (F5, the config key; F8, the platform gates). At
  dispatch the operator stepped the narrower units down from max (xhigh or
  high) and ruled a fallback: a stepped-down unit that came back thin on a
  surface where its paired attacker then found something is re-run on
  Fable 5.1 at max effort. That rule fired three times (F4 → F4-max, F6 →
  F6-max, F7 → F7-max); the operator also ordered F8 re-run on Fable (F8-max).
- **10 adversarial reviewers on Opus 5.5** (A1–A10), each with one attacker
  goal against one surface: two spends in one ask; an approval with no
  person present; a PIN byte reaching a log, row or stderr; a forged
  attestation accepted at read time; a helper resolved from anywhere but
  beside proxd; another reader's card selected; a malformed input panicking
  or allocating without bound; the Mac mode signing without its dialog; UB
  across the FFI; a guest byte reaching a host process. Their yield, as
  finally dispositioned: A1 → S11 (raised as a nit, upgraded by V8); A2 →
  S2 and S3; A3 → S1; A4 → S2; A5 → S8 and S9; A6 → S19 (downgraded) and
  A6-2 (refuted); A7 → A7-x into S20 and a nit (C2, in S23); A8 → S19; A9 → nothing; A10 → S15
  (raised as a nit, minor at V10) and nits.
- **8 verifiers on Opus 5.5** (V1, V3, V4, V5, V7–V10), one narrow lens per
  confirmed cluster. Three clusters took no dedicated verifier (the two
  planned slots V2 and V6), by plan,
  because independent cross-model reproduction already stood as the
  verification: C3 (S2: A4 and A2 on Opus, F6-max on Fable) and C10/C11
  (S8, S9: A5 on Opus, F4-max on Fable).
- **No subagent backed off and none was downgraded**, so no unit went to
  the Codex pass as tripped. The operator's GPT-6 Astra pass runs AFTER the
  fixes merge, over the whole phase (`main...gortyn/phase-7` at the
  post-fix head: code, scripts and records), checking the fixes and hunting
  what this review missed (operator ruling 2026-10-15); its findings are
  recorded as an addendum to this record.

| Unit | Lens | Model | Result |
|---|---|---|---|
| F1 | the spend rule: pre-`ready` exits | Fable max | holds; 2 nits, 4 unpinned orderings (→ S23) |
| F1b | one spend, one deadline, one permit, `counted`, `audit`, the H2 streak | Fable xhigh | no code defect; S12 + a nit |
| F2 | the PIN's custody, Linux | Fable max | custody holds; S1 (= A3), S14 |
| F3 | the attestation decode | Fable max | the decode is sound; 4 nits, two of them the trust-note wording (→ S2) |
| F3b | the read-time check | Fable high | S10; 2 nits |
| F4 / F4-max | helper resolution, the enrollment set, packaging | Fable xhigh / max | F4 thin (3 nits, one of them F4-1 = S15); F4-max reproduced S8 and S9 |
| F5 | the config key | Opus max | 2 nits; the rest sound |
| F6 / F6-max | the APDU module | Fable xhigh / max | F6 thin (1 nit); F6-max reproduced S2 |
| F7 / F7-max | the Mac mode (Swift) | Fable high / max | S6, S7, S19, S20 |
| F7b | the FFI boundary | Fable max | sound; 3 nits; S16 |
| F8 / F8-max | the platform gates | Opus max / Fable max | no `cfg` leak; S5, S13, S22 |
| F9 | the helper as a host process | Fable xhigh | S4, S17, S15 (F9-3); nits |
| A1–A10 | one attacker goal each (above) | Opus | S1, S2, S3, S8, S9, S11, S15, S19, S20 and nits (per-attacker yield above) |

**What held** (from the units' coverage notes, abridged; about 400 "checked,
holds because …" entries in all):
- *The spend rule under selection (F1, F1b, A1):* every pre-`ready` exit of
  every candidate spends nothing and writes no factor field; exactly one
  spend per ask; no fallback after `ready`; `Run.deadline` is the only
  deadline instant across candidates; one sheet permit for the whole loop;
  `counted` only on a finite allowance; the `audit` would-be ask unchanged;
  the H2 streak advances once per ask; the row names the `ready` candidate.
- *The PIN (F2, A3):* `Zeroizing` from the prompt read to the VERIFY APDU;
  never in a log line, row, WARN, error text or stderr; one entry per ask,
  never re-prompted; the prompt's environment cleared to the four resolved
  names plus `PATH`, `LC_ALL` and `HOME`; the Mac helper never sees it.
- *The decode and the read-time check (F3, F3b, A4, A7):* the five values
  re-derived on every read; each forged extension rejects; a genuine
  attestation beside a different public key rejects; the DER cap holds and
  no malformed input panics (proptest); the trust note's residual is stated,
  not widened, apart from S2's sharpening.
- *Helper resolution (F4, A5):* helpers by kind beside proxd, never `PATH`,
  env or a flag; `enrolled()` drops helper-less kinds; a stray format-1 file
  on Linux asks nothing; `failed <kind>` limited to `helper_may_report`.
- *The config key (F5):* file-only (the guard test), unknown refuses startup
  on every platform, a known kind with no helper never leads, not on the
  app's write surface.
- *The APDU module (F6, F6-max, A6):* every length and status word bounded;
  the serial pin (another serial is never selected, VERIFYed or reset);
  `token_busy` on an exclusive holder; PIN retries read before `ready`; no
  raw PIN in a recorded vector.
- *The Mac mode and the FFI (F7, F7-max, F7b, A8, A9):* the lock check
  first; one `SecKeyCreateSignature` per ask; low-S normalization with a
  high-S arm; enroll through CryptoTokenKit with the equality check; every
  `extern "C"` has a `// SAFETY:`; no UB found across the boundary.
- *The platform gates (F8, F8-max):* no `cfg(unix)` item named from a shared
  file; the Windows lane builds (CI run 38708960545 on `8975dd8c`, jobs
  `windows`, `linux` and `macos` all green).

### The signing-files enforcer, hand-run (7.2b's P7-15)

Run by ruling (2026-10-13), not by CI; this review is one of its two
scheduled runs. At `2e62b1ca`:

| Base | Check 1 (pinned paths present) | Check 2 (pinned bytes unchanged) | Check 3 (no untracked file) |
|---|---|---|---|
| `90675f9b` (the phase cut point) | PASS (5 paths) | FAIL, as expected: the phase ADDS every pinned path (piv-attestation, piv-card, factor-ffi, `FactorFFI.swift`, `build-approval-helper-macos.sh`), each inside F3/F6/F7b/F7's surfaces | PASS |
| `origin/gortyn/phase-7` | PASS | PASS | PASS |

Only checks 1 and 3 inform. Check 2 cannot discriminate in either run: against
the cut point every pinned path is new, and against phase-7's tip the snapshot
is compared with itself. The discriminating run is owed by the fix branch:
`assert-signing-files.sh 2e62b1ca` on each fix commit that touches a pinned
path (S2's `piv-card` change at least), its FAIL line in that commit's body.
Run on the fix branch, it fired exactly on the intended changes (§Fixes as
landed, the enforcer's lines).

## Findings and dispositions

Cluster ids (C1–C11) are the dedup's; raw ids name the unit that raised a
finding. "Reproduced ×N" means N independent units reached the same
defect; the parenthesis names their models, and an item counts as
reached on two models when they span Opus 5.5 and Fable 5.1.

### Minor

| ID | Verdict | Finding | Disposition |
|---|---|---|---|
| S1 (C8: A3-1, F2-2) | confirmed (V4); reproduced ×2 (A3 Opus, F2 Fable) | The Linux helper sets no core limit and does not mark itself non-dumpable. A core-dumping signal while the PIN is live (a same-uid `SIGQUIT`/`SIGABRT`, an abort-class crash in libpcsclite, Ctrl-\ during enroll) writes the PIN to systemd-coredump storage. That falsifies the data inventory's "PIN: NEVER disk" | **fix**: a hardening step first in the helper's `main`, in every mode: `setrlimit(Core, 0/0)`, then `NotDumpable` (safe `rustix`, no new dependency), each its own commit. Operator ruling 2026-10-15: if hardening fails, refuse with `helper_unavailable` before `ready`, nothing spent. The `NotDumpable` half ships only if one live sign on odin shows pcscd/polkit still admitting a non-dumpable helper; otherwise only the core limit ships |
| S2 (C3: A4-1, A2-2, F6max-1) | reproduced ×3 (two Opus, one Fable) | The sign-time readiness check compares the slot's public key and PIN retries, but never the policy and origin its own GET METADATA returned. A format-2 file written directly (not by `enroll`) for an IMPORTED key with touch NEVER signs with no touch while the row says `pin_touch`. Same uid only; both platforms share the code | **fix**: readiness refuses `key_invalidated` unless the token reports PIN ALWAYS, touch ALWAYS and origin GENERATED. Breaks the S3 + S2 chain (below). The trust note's sentence (locked decision 18) changes with the fix, wording approved by the operator 2026-10-15: Linux closes the gap for files `enroll` wrote, and every sign reads the token's policy and origin |
| S3 (C7a: A2-1) | confirmed (V3), matches the PRD as written | Decision 6's step (1) takes the user manager's `WAYLAND_DISPLAY` with only a "the socket connects" check, not step (2)'s one-live-socket rule. A same-uid second compositor (a headless sway for wayvnc that imports its environment) receives the PIN prompt: decision 15's rejected split. The touch stays at the seat | **G10's** (operator ruling 2026-10-15: on its own it shows no approval without a person, and S2's fix breaks the chain), **and the step (1) change taken**: step (1) accepts only a bare `wayland-N` under the probe's runtime dir, and only when it is the one live `wayland-*` socket; anything else falls to step (2) or `pin_required`. A tightening; decision 6's text is amended, dated, with the fix |
| S4 (C7b: F9-1) | confirmed, narrowed (V3) | Under a Wayland session the manager's `DISPLAY` passes to the prompt unchecked, and nothing checks who listens behind a resolved X socket. Another local uid that binds a stale display number (the abstract name, which libxcb tries first, or the path under the world-writable `/tmp/.X11-unix`) receives the prompt of an Xlib-only askpass: it can cancel or type a wrong PIN (a use spent, a retry burned). Never an approval, never a disclosure | **fix**: the X server's peer uid must be ours, checked in libxcb's connect order (abstract first, then the path); a TCP form under Wayland is not passed; on failure `DISPLAY` is dropped |
| S5 (C9a: F8-1) | confirmed (V5); reproduced ×2 (F8 Opus, F8-max Fable) | 7.2a's `process_group(0)` also applies on macOS, where it removes launchd's process-group kill. A proxd crash or SIGKILL mid-ask leaves the Touch ID sheet or the YubiKey PIN dialog up (the latter holding the token, so the next ask fails before `ready`). This makes gortyn/phase-6's recorded residual live. No approval, spend or count effect | **fix**: the Swift helper exits on stdin EOF (or a parent-pid watch); a Swift test row, then one live arm on mac-dev (SIGKILL proxd with the sheet up). Mac only; Linux has its parent watch |
| S6 (C9c: F7max-2) | plausible (V5); confirmed by measurement 2026-10-16 03:58Z | The YubiKey mode's only session gate is the screen-lock flag. A fast-user-switched-away session passes it: `ready`, a use spent, the PIN dialog drawn where nobody sees it, `approval_timeout` | **measure** on mac-dev (the session dictionary across A → B → A), then **fix** if confirmed: also refuse unless `kCGSessionOnConsoleKey`. Measured and **fixed** (§Fixes as landed) |
| S7 (C9b: F7-1, F7max-4) | plausible (V5); confirmed by measurement 2026-10-16 03:48Z | Whether the CTK PIN dialog outlives a deadline kill of the helper is unmeasured; this is a normal path (the dialog is open 5–11 s against a configurable deadline) | **measure** on mac-dev (a 5 s deadline, nobody types); a G-item if the dialog survives. Measured: it survives; **G-item S7 for 7.5** (§Fixes as landed) |
| S8 (C10: A5-1, F4max-1) | reproduced ×2 (Opus, Fable) | The app's update path renames proxd into place first and the helpers last; a failed helper copy returns early and the next start pairs the new proxd with the old build's helper, silently (the version line matches, no build stamp). No wrong approval (the verify is against the enrolled key) | **fix**: stage every file, rename proxd last; then, by the operator's ruling of 2026-10-15, its two remaining windows closed too (a running unit stopped before its files move, started after); and a failed install rolled back whole (`a354ecc3`) |
| S9 (C11: A5-2, F4max-2) | reproduced ×2 | Selfhost reuses a dirty tree's build dir (`<sha>-dirty`) and never removes a stale `proxenos-factor`, `proxenos-approval` or `firecracker` from a no-helper arm, contradicting P7-15's "never a stale copy" | **fix**: remove the stale file in each no-helper arm; a same-stamp layout row |
| S10 (F3b-1) | confirmed (V7) | A factor file enrolled or replaced after startup and then refused at read time fails every ask as `prompt_unavailable`, with no log naming the file or the reason (startup logs it; the per-ask read drops it) | **fix**: a change-gated WARN in `enrolled()` (a per-ask WARN would spam) |
| S11 (A1-1) | confirmed, upgraded nit → minor (V8) | No test signs the right request with ANOTHER enrolled factor's key: a mutant that verifies against any enrolled key survives (a Touch ID signature approving a `yubikey_piv` row). The code is correct | **test** |
| S12 (F1b-1) | confirmed (V8) | The one-deadline-across-candidates rule is undiscriminated: every wait assertion is `.is_some()`. A per-candidate fresh deadline stays green; the pin needs candidate 1 to fail LATE | **test** |
| S13 (F8-2) | confirmed (V8); reproduced ×2 (F8 Opus, F8-max Fable) | No lane runs the real Linux helper binary: dropping the parent watch or the usage arm's exit 64 stays green everywhere (the Mac helper is smoked in CI) | **test** (a CI smoke step mirroring the Mac's) |
| S14 (F2-1, F6max-4) | confirmed flow; plausible leak (V10) | The PRD's PIN rows omit the PC/SC layer: VERIFY crosses pcscd's socket into pcscd (root). APDU tracing (`pcscd --apdu`, libccid logging) would journal the PIN | **doc** (the PRD rows) + **7.4** (the runbook: never enable APDU tracing). The odin measurement was skipped by the operator's ruling of 2026-10-15 |
| S15 (C5: A10-2, F4-1, F9-3) | confirmed, upgraded nit → minor (V10); reproduced ×3 (A10 Opus; F4, F9 Fable) | N12's prose (`docs/architecture/invariants.md:372-376`, through its closing "(the phase-6 security review's S1)"; `crates/proxenos-kernel/src/sandbox_create.rs:259-263`) names only the macOS helper as the host executable a sandbox can have proxd run on demand; Linux now runs `proxenos-factor` from the same directory. The WARN itself is platform-neutral | **doc** (the code comment) + **7.4** (the invariants wording, an operator question; not yet in 7.4's delta) |
| S16 (F7b-N) | confirmed, count corrected (V10) | The `unsafe` allow-list ("four crates") omits `macos/proxenos-factor-ffi` (10 `unsafe` blocks, 8 `unsafe fn` items) and the pre-existing `ios/mesh-cert-ffi` | **7.4** (already scheduled by the 2026-10-13 ruling) |
| S17 (F9-2) | confirmed (V10) | The sheet line rides askpass/notify-send argv (readable in `/proc/<pid>/cmdline` by every local uid for the prompt's life), and the factor file's name (the serial) rides the helper's argv. Inherent to askpass; the data inventory names no such flow | **doc** (a data-inventory row) |
| S18 (V10, new) | confirmed | The Touch ID runbook's "stop the sheets" (remove `macos_secure_enclave.json`) no longer stops them once a `yubikey_piv-*.json` is enrolled | **7.4** |

### Downgraded and nits

| ID | Verdict | Finding | Disposition |
|---|---|---|---|
| S19 (C1: A6-1, A8-1, F7max-3) | downgraded minor → nit (V1) | The Mac helper picks its CTK key by public-key equality across every token, not by a `kSecAttrTokenID` lookup as §The normative surface (l.810-811 at `2e62b1ca`; l.822-823 after the doc commit's amendments above it) says. Not weaker than the plan (CTK's token id is the CHUID GUID, not the serial); a second token presenting the enrolled public key could receive the PIN, never produce an accepted signature. The deviation is unrecorded | **doc**: a P7-14 deviation (5) and the custody row. **7.4**: the normative-surface wording (an operator question). **residual**: the optional tightening (exactly one match on a `com.apple.pivtoken:` token) not taken, operator ruling 2026-10-15; it would break seats on a third-party PIV driver |
| S20 (C6: A7-x, F4-3, F7max-1, F7max-5) | downgraded minor → nit (V9) | The Mac reader skips the Linux reader's regular-file, owner and mode checks, and Mac enroll has no `check_dir`. proxd's own path is unaffected | **fix** (cheap): `fstat` checks at `sign()`; the directory check before the token step |
| S21 (F4max-3) | nit | Three hand-copied failure-string tables (Linux helper, Swift, grants) with no cross-check; a drift fails closed but misattributes the row | **test** (membership) |
| S22 (F8-4) | nit | The flip to Live needs three edits, not one (the `expect(dead_code)` moves) | carried to 7.5's kickoff |
| S23 | nit | About twenty code nits (V9's table: F1-1, F1-2, F2-3, F2-4, F3-3, F3b-2, A1-2, A5-4, A10-1, F4-2, F5-1, F5-2, F6max-3, F7-2, F7-3, F7b-1/2/3, F9-4, C2) and V8's four test nits (U1, U4, A5-3, F4max-4) | **test** for V8's four; the rest **doc** or taken where the fix touches the file, listed in the fix PR |

### The chain

A2-1 (S3) with C3 (S2) holds end to end: an imported touch-NEVER key plus a
second compositor receiving the prompt yields an approval row claiming PIN
and touch with nobody at the seat. Every link needs the daemon's uid, the
conceded actor (ADR 0034; the PRD's trust note), so it adds no authority and
is the trust note's class (a posture misstatement), not a critical. V3
confirmed it as minor. S2's fix breaks it.

### Refuted

- **A6-2** (no serial re-read after a reset): the handle is bound to one
  reader, a YubiKey is its own reader, and an unplug never yields a Reset
  (F6-max; V9 agreed).
- **F1b-2, U2, U3** (unpinned permit and post-`ready` orderings): the
  structure makes the mutants unreachable, or an existing table already
  discriminates (V8).
- **F8-3** (the Windows stub's `prefer_factor` field unpinned): deleting it
  fails the Windows clippy lane's `-D warnings` (V8).

## The operator's approval

The dispositions above were proposed in one brief with six questions and
approved by the operator in session on 2026-10-15 (paraphrased): the
dispositions as proposed; on a hardening failure, S1 refuses; S3 is G10's,
with the step (1) change taken; S2's trust-note sentence approved as
drafted, with S15's and S19's normative wording left for 7.4; S19's
optional tightening not taken, recorded as a residual; the Mac measurements
for S6 and S7 now, S1's odin sign after the fix is built, and S14's
measurement skipped.

Two more rulings followed later the same evening, 2026-10-15
(paraphrased): S2's
PRD amendments approved as shown — decision 18 (2) and the readiness
order's step 5 now say that every sign re-reads the token's key, origin
and policy pair; and S8's two remaining windows (the copy → restart window,
and `enable()` on an active unit) closed now, in the simpler of the two
shapes offered: stop the unit before the files move and start it after,
restarting explicitly when files changed rather than relying on
`enable --now`.

## Fixes as landed

On `gortyn/7-security-fixes` (integration head `a354ecc3` plus the doc
commit), each behaviour fix its own commit with its pin, the operator's
rulings cited in its body. Every behaviour pin was proved twice: by its
fixer before the commit (a splice of the fix, fresh mtime, the pin red,
restored green), and again by a DIFFERENT Opus 5.5 verifier, each splice
below red on its own row and the tree restored green. A Linux-only pin
was spliced on odin through `tools/fleet/remote-gate`; a Swift pin on
mac-dev through `scripts/test-approval-helper-macos.sh`.

| S | Commit | Pin | The verifier's splices (each red) | Platform, measurement |
|---|---|---|---|---|
| S1, the core limit | `17412477` | `harden_sets_the_core_limit_to_zero_soft_and_hard` (renamed by the Astra round's A1, §Addendum); the order by `harden_is_the_first_thing_the_linux_entry_point_does` (`bd278362`) | the call deleted; the hard limit left unset; the soft limit only | Linux at run time (`harden()` is `cfg(unix)`, so the pin runs on macOS too). A hardening failure refuses `helper_unavailable` before `ready` (the 2026-10-15 ruling) |
| S1, `NotDumpable` | `8c7e89f8` | `harden_makes_the_process_not_dumpable` (Linux) | the call deleted → `Dumpable` (odin) | Shipped on odin's live sign, 2026-10-16 03:35Z (YubiKey 39070350, firmware 5.8.0, the operator at the seat, a `wheel` user): with and without `NotDumpable` the ask reached `ready`, signed and verified, the nonce-flipped control failed, core limit 0/0, and pcscd and polkit refused nothing. The run's own `/proc/<pid>` owner probe could not tell the arms apart (the directory keeps the euid's owner); a follow-up check with no PIN read `environ`'s owner at `ready` — root with the fix, the user without — so the helper that signed was non-dumpable. odin's `core_pattern` pipes to systemd-coredump |
| S2 | `e9fc9831` | `the_enrolled_key_off_enrolls_rules_is_key_invalidated` + its proptest twin `ready_iff_generated_and_always_always` | the origin check; the PIN-policy check; the touch-policy check; the whole predicate | Linux and macOS: the Mac helper's raw read calls the same `open_ready` through the FFI. No recorded generated-key answer is refused |
| S3 | `2094be86` | `two_live_wayland_sockets_at_either_step_is_pin_required` (inverted, was `…_at_step_two_…`); `step_one_takes_only_a_bare_wayland_name_under_the_runtime_dir`; the x11 row (`bd278362`) | the one-live-socket check; the absolute-path refusal; the manager's `XDG_RUNTIME_DIR` honoured | Linux helper; the tests run on macOS too. Decision 6 amended (the doc commit) |
| S4 | `72b7f335` | `under_wayland_display_passes_only_to_this_uids_x_server` | any peer accepted; path-only connect; the TCP form passed (odin) | Linux; off Linux no `DISPLAY` passes under Wayland |
| S5 | `0b5db971` | `tests/ParentWatchTests.swift` (4 rows); the macos smoke's two parent lines | the poll never firing (both watch rows); ending the helper but not its group (the killed-proxd row); firing while proxd lives (the "and not before" row); the expected pid taken from `getppid()` — Swift runner green, red only on the CI smoke's `PARENT_PID=1 sign` line, that property's only pin | macOS (mac-dev). Live arm 2026-10-16 04:25Z (macOS 27.0.1, the helper built from the integration tree): a Touch ID sheet up, the stand-in proxd SIGKILLed at +4,056 ms, the helper gone 62 ms later, the sheet seen to vanish. An earlier attempt that night raised no sheet (lid closed, `biometry_unavailable`) and does not count. Not covered: the YubiKey PIN dialog (S7) |
| S6 | `9930d8bc` | `tests/SessionTests.swift` (11 rows); the macos smoke's whole-line call-site pins (the call twice, the guard once) | the on-console clause dropped (5 rows); a missing key read as on the console (3 rows); the clause inverted; the lock clause dropped | macOS. Measured 2026-10-16 03:58Z on mac-dev (a LaunchAgent sampling every 2 s): with the session switched away for 21 samples, `on_console` false and no lock flag, the old helper passed the lock check every time; the lock control refused `session_locked` |
| S7 | — (G-item S7 for 7.5) | — | — | Measured 2026-10-16 03:48Z on mac-dev (keyring YubiKey 31781758): the helper `ready` at +501 ms, the PIN dialog up 918 ms after the request; the group SIGKILLed at +5.7 s left no process in it, but the dialog (coreautha's) was still open when the probe ended at +60 s, seen on screen; PIN tries 3/3, nothing typed. Cancel closed the orphaned dialog (the operator at the seat, ~03:50Z). Not measured: the next ask's readiness after it — left open for the G-item; 7.5's legs can read it |
| S8 | `c9e384cd` | `a_failed_sibling_leaves_the_old_proxd_in_place` (3 rows) | the pre-fix order (row 1); one-edit splices turning rows 1, 2 and 3 red each (odin) | Linux app (`systemd.rs`); macOS runs the helper in place from the signed bundle |
| S8, the windows | `f4700be7` | `a_running_unit_is_stopped_before_its_files_move_and_started_after`; `a_failed_install_starts_the_stopped_unit_on_the_old_set` | no stop; a stop for a refresh only; no start after a failed install; restart before the copy; the no-change gate removed — S8's first pin still green (odin) | Linux app; the operator's 2026-10-15 ruling |
| S8, the rollback | `a354ecc3` | `a_failed_install_puts_the_whole_old_set_back` (4 rows); `a_failed_install_starts_the_stopped_unit_on_the_old_set` gains a `proxd.prev` row | independent verifier on odin, each splice its own run, every one red on its assertion: the rollback loop deleted; `.prev` restored but files new to the set kept; a stale sibling removed outright, not moved aside; each `.prev` deleted right after its rename; the directory refusal dropped (also caught by `a_failed_sibling_leaves_the_old_proxd_in_place`); restored green. Not stated in the fix: a regular FILE at `<dest>.prev` is overwritten by the move-aside | Linux app. Found by the local pre-check before the first push (minor): siblings renamed in before proxd were never rolled back, so a late proxd rename failure left the old proxd beside the new helper, and `f4700be7`'s failure path restarted the unit on that mixed set. Now each destination moves aside to `<dest>.prev` before its `.tmp` is renamed in; any failure renames every `.prev` back, newest first, and removes files new to the set; a directory at a destination is refused |
| S9 | `4fd4d698` | `test-selfhost-layout.sh` rows `same-stamp-drops-stale`, `same-stamp-drops-stale-approval` | the `rm -f` of `proxenos-approval`, of `proxenos-factor`, of `firecracker` — each its own row only | Platform-neutral shell |
| S10 | `90340a8c` | `a_refusal_after_startup_warns_once_and_again_only_when_it_changes` | no WARN; an ungated per-read WARN; the path-only gate; the count-only gate | `unix` (Linux and macOS share the read) |
| S20 | `ac24c86d` | `tests/FactorFileTests.swift` (23 rows); whole-line smoke pins; a real-binary enroll into a 0777 directory | each clause on its own rows: the regular-file test (only "a FIFO holding bytes"), the owner, the mode, the `factorFileAdmits` call, the directory's not-a-directory, owner and `0o022` tests, `lstat` → `stat`, any `lstat` error read as missing | macOS. `ac24c86d`'s body misstates four of its self-splice row tallies by one, and says "the same 4" where five rows go red; body text only, every verdict holds, and the verifier's counts are the authoritative ones |

**The test commit** (`bd278362`, tests only): S11 (a signature by another
enrolled factor's key), S12 (the one deadline through a later readiness
and through a later sheet), S23's U1 (a helper dying before `ready` falls
back) and U4 (three candidates), A5-3 (helpers resolved beside the
canonical executable), S21 (the Linux and the Swift failure tables, a
membership tripwire in `proxenos-grants`), S1's order, S3's x11 row, S13
(a CI step running the real Linux helper: usage exit 64, silent with its
parent gone, a control; three splices red on odin) and F4max-4 (the
bundle script's helper refusal, a negative table). Its proof table names,
for each row, the production splice that turns the new pin red and that
splice under the old suite (green).

**The doc commit:** the S2 and S3 normative amendments as approved
(decision 6's step (1); decision 18 (2) and its trust note; the readiness
order's step 5; the same sentence in §Risks and `future/0242`); the close
texts amended, dated, for P7-7, P7-8, P7-13 (S3 and S4 change its
as-built), P7-14 (S5, S6, S20, S19's deviation (5), S7's G-item), P7-15,
P7-17 and P7-18; the data inventory's PIN row and a process-arguments row
(S14, S17); the custody rows (F3-1, S14, S19); N12's code comment naming
both helpers (S15); and of S23's nits F1-2 (the skipped-factor WARN's
text), F2-4, F3-1, F3-3, F7b-1, F8-5 (a/b/c) and C2. Also: the readiness
docs S2 made stale (the FFI header, its Rust docs, `FactorFFI.swift`,
`main.swift`, the helper README) and the app's `deploy_unit` doc S8's
windows made stale. S23's other code nits (F1-1, F2-3, F3b-2, A1-2, A5-4,
A10-1, F4-2, F5-1, F5-2, F6max-3, F7-2, F7-3, F7b-2, F7b-3, F9-4) are
recorded and not taken here: each is a behaviour or test change, or
pre-existing.

**The enforcer's lines** (`macos/tools/assert-signing-files.sh 2e62b1ca`,
check 2, each commit touching a pinned path; checks 1 and 3 passed every
time): S2 (`e9fc9831`) — `M crates/proxenos-piv-card/src/readiness.rs`,
`A crates/proxenos-piv-card/src/readiness_tests.rs`; S5, S6 and S20
(`0b5db971`, `9930d8bc`, `ac24c86d`) — each against its predecessor
`M scripts/build-approval-helper-macos.sh` alone (one `swiftc` input line,
the link line unchanged); the doc commit, against `a354ecc3` (which
touches no pinned path) —
`M crates/proxenos-piv-attestation/src/lib.rs`,
`M macos/proxenos-approval/FactorFFI.swift`,
`M macos/proxenos-factor-ffi/include/proxenos_factor_ffi.h`,
`M macos/proxenos-factor-ffi/src/lib.rs` (comments only).

### The fix PR's review round (#665, 2026-10-15)

One `/review` (Opus 5.5, medium) on `23f38c50`: 9 inline findings, no
critical; the coordinator classed the `enable()` downgrade as major-class
(the S8 follow-up `f4700be7` had let the launch-at-login toggle stop a
running daemon and install an OLDER bundle). The operator ruled (2026-10-15,
in session): `enable()` never replaces an installed binary, running or
stopped; it installs only on a first install and otherwise points to
Refresh; both states pinned; and the trust note's lead-in becomes "Today:".
A narrowed read-only pre-check of the round's fixes found four more minors,
fixed in `0f6893dc`. Every behaviour pin was proved red under a splice by a
separate Opus 5.5 verifier on odin.

| Thread / finding | Fix | Pin (verified) |
|---|---|---|
| `enable()` downgrade/bounce (systemd.rs:477) | `11c3e7d0`: copies only on a first install; a running unit untouched on disk; a stopped unit's files never replaced | `enable_never_replaces_an_installed_binary` (installed+running, installed+stopped, first install): four splices red |
| unit-file change, no restart (:519) | `11c3e7d0` (enable never rewrites a running unit) + `f100ff0e` (refresh stops on a unit-file-only change) | the unit-file-only row: red |
| `is-active` misses activating/reloading (:479) | `f100ff0e`: `ActiveState`; all but inactive/failed is running; unreadable counts as running (`0f6893dc`) | state rows + `an_unreadable_active_state_counts_as_running`: red |
| a failed rollback then starts the unit (:257) | `f100ff0e`: no start; the error names what was not restored | `a_failed_rollback_leaves_the_stopped_unit_stopped`: red |
| positional tuple (:257) | `f100ff0e`: a `Moved` struct | — |
| double full reads (:217) | `f100ff0e`: the change check removed (no longer needed) | — |
| hardening refusal before the parent check (factor main.rs:121) | `326cc2dd`: the parent check first | the source guard: three splices red; the CI smoke also catches removal |
| closure shadowing (session.rs:222) | `326cc2dd`: renamed `display_is_ours` | — |
| trust-note contradiction (future/0242:19) | `b9a279cf`: "Today:" (operator-ruled) | — |
| pre-check: an incomplete rollback leaves the unit enabled | `0f6893dc` added a disable + an `install-incomplete` marker + an enable()/Restart refusal; that layer was DELETED in the delta round (`b7e17ee0`, operator ruling) — see below | (its pins removed with it) |
| pre-check: refresh's version gate only in the offer | `0f6893dc`: the command re-checks it | `refresh_deploys_only_a_bundle_newer_than_the_connected_daemon`: red (incl. `>=`) |
| pre-check: `enable()` declines silently | `0f6893dc`: the status carries a notice | the notice row: red |
| pre-check: `linux-packaging.md` overstated the restart | `0f6893dc` / `7020d6bf` | doc |

Left by the ruling: a stopped, broken installed set has no in-app recovery
(§Residuals); and a same-version AppImage does not replace an existing
install (§What this changes for 7.4 and 7.5).

**The narrowed delta round** (one `/review`, Opus 5.5, medium, on
`23f38c50..205f4183`, allowed by the major-class `enable()` finding): 9
minors, all in the install machinery, and two macOS CI failures. The
coordinator named it a fix chain on the rollback state machine round 1 had
added; the coordinator and the orchestrator proposed cutting it back, and the
operator ruled (2026-10-15, in session) to DELETE the install-incomplete
marker, the disable on an incomplete restore and the enable()/Restart refusal
built on them — keeping stage-all with proxd last, stop-before-replace, the
whole-set rollback, never starting on an incomplete restore, `enable()`
first-install only and the refresh's own strictly-newer check. Measured
against `gortyn/phase-7`, every path is strictly tighter; the gap it leaves
(an install the rollback cannot undo — a rename-back failing after a failed
rename, or a SINGLE fault that kills the install between renames, the app
killed or a power loss — leaves the unit stopped but enabled, so a later
login, the toggle or Restart can start the mixed set) is the
stopped-broken-install residual below. With it the operator
approved an independent adversarial check of the install paths in place of
a further review round (its result below) and the structural fix as a
future item, `future/0300` (a per-build directory with one atomic switch).

| Thread / finding | Fix | Pin (verified) |
|---|---|---|
| disable never re-enabled (systemd.rs:711); refresh never checks the marker (:649); the first-install path skips it (:624); it refuses for an external proxd (:614) | closed by deletion, `b7e17ee0` (operator ruling) | — (the layer and its pins removed) |
| a refresh renames over an earlier `.prev` (:292) | `b7e17ee0`: unique move-aside names (`.prev`, then `.prev-N`); rollback and cleanup use exactly the names created | `an_earlier_leftover_prev_is_never_renamed_over` |
| a failed rollback then starts the unit (the round-1 pin restored; the arm is now `!set_whole` alone, its message "the daemon was left stopped" — the same outcome as `f100ff0e`'s, not its literal text) | `b7e17ee0` | `a_failed_rollback_leaves_the_stopped_unit_stopped` (active and inactive rows) |
| the kept-install notice untrue when the set is identical or newer (:632) | `57ee38a8`: "Using the installed daemon at <path>; Refresh updates it when the app offers a newer one." | `enable_never_replaces_an_installed_binary` (the text) |
| the notice shifted the layout (SettingsPane.svelte:330, no-CLS) | `57ee38a8`: an always-present reserved line | svelte-check + the build (no automated layout test) |
| the record named a removed pin (record :357) | the pin exists again (`b7e17ee0`) | — |
| one flag switches two algorithms (:605) | not changed: with the marker code gone, `enable()` is a self-contained early return; a split would be churn with no review round left | — |
| macOS CI: the banner's "posted" test killed at its 1 s wait on the runner | `0962d7a2`: that test runs on Linux only (the banner is Linux-only); the other banner tests still run everywhere | — |
| macOS CI (flaky): the row table hit its 3 s deadline on a loaded runner | `0962d7a2`: the rig second widened to 800 ms (a 12 s deadline); the cause inferred from the timeout reason, not reproduced | — |

**The independent adversarial check** (operator-approved in place of a
further review round): one fresh Opus 5.5 reviewer — not a fixer, not a
prior verifier — read `systemd.rs`'s install, enable, refresh, rollback and
restart paths at `0962d7a2` with four attacker goals. No binary is replaced
against the ruling (`enable()` copies only on a first install; the refresh
re-checks strictly-newer inside the command), no recovery file is
destroyed (unique aside names; cleanup and rollback touch only the names
they created), and no path leaves a temp or swallows an error. Four minors,
all "a mixed set gets started": (1) refresh, `enable()` and Restart were not
serialized, so the toggle or Restart during a refresh could start the old
proxd while new siblings moved in — FIXED with one lock across the three
(`6c55965f`); (2) a refresh stops only the unit, so a daemon run by hand from
the stable path keeps running beside the new siblings; (3) a single fault
that kills the install mid-rename (the app killed, a power loss) leaves the
same stopped-but-enabled mixed set as the double fault; (4) the app's own
toggle and Restart, not only a later login, can start that set. (2)–(4) are
recorded with the stopped-broken-install residual and documented in
`linux-packaging.md`; `future/0300` removes them by construction.

## Residuals

- **A stopped, broken installed set (Linux app; #665 round 1).** Under the
  operator's ruling that `enable()` never replaces an installed binary,
  running or stopped, an installed set that is stopped and cannot start or
  connect (e.g. an older stable `proxd` facing a state DB a newer external
  `proxd` migrated, or a damaged file) has no in-app recovery: the toggle
  will not copy over it and Refresh is offered only to a connected, older
  daemon. Recorded as a residual (operator ruling 2026-10-15); the manual
  recovery — remove the installed `<state_dir>/bin/proxd` so the next toggle
  is a first install — is in `docs/architecture/linux-packaging.md`; the
  user-runbook line is owed by 7.4. The same recovery covers the mixed set
  the delta round's cut leaves: an install the rollback cannot undo — a
  rename-back failing after a failed rename (the refresh's error then names
  the files not restored), or a SINGLE fault that kills the install between
  renames (the app killed, a power loss; no error is shown) — leaves the unit
  stopped but enabled, so a later login, the toggle or Restart can start it;
  a daemon run by hand from the stable path keeps running beside a refresh's
  new siblings (a refresh stops only the unit); and the install lock is
  in-process — the app enforces no single instance, so a SECOND app instance
  can run a refresh beside the first's. `future/0300` removes all of these by
  construction (found by the independent adversarial check, except the
  second-instance case, the coordinator's).
- **S19's optional tightening.** The Mac helper accepts any CTK token
  presenting the enrolled public key. A second token can receive the PIN in
  VERIFY but cannot produce a signature that verifies against the enrolled
  key from a different private key, and the touch stays card-enforced. Not
  taken (operator ruling 2026-10-15) because it would break seats that use a
  third-party PIV driver.
- **The trust note** (decision 18) stays a recorded residual. S2's fix
  narrows it: a file the daemon's uid writes directly still carries an
  unverified attestation chain until `future/0242`, but every sign now reads
  the token's own policy and origin.
- **Swap and hibernation** (S1's notes): the PIN is not `mlock`ed. That is
  the general `Secret` residual; `mlockall` would need a workspace feature
  change, and nothing here changes it.
- **A1's D-Bus prompter (§Addendum).** A1's fix covers every prompt program
  the helper execs. pinentry-gnome3 does not collect the PIN itself:
  gcr-prompter, which the D-Bus session bus starts, shows the dialog and
  holds the PIN too, and inherits neither the one-byte core limit nor the
  zero core-dump filter. If gcr-prompter crashes with the PIN in flight, a
  crash handler can store its core, because its limit is the session's:
  systemd-coredump when that limit allows a core, and one that ignores the
  limit (Apport, per its source) whatever it is. The helper reaches pinentry-gnome3 only
  when none of the five askpass paths ahead of it exists. By the
  operator's ruling of 2026-10-16 this is a future item: `future/0305`.
- **A host whose hard core limit is 0 (§Addendum, option C).** There the
  helper keeps the core limit at 0, by the operator's ruling of
  2026-10-16, so a prompt it execs has the zero core-dump filter alone.
  The kernel still pipes the core, its notes but no memory mappings, and a
  handler that ignores the limit (Apport, per its source) can store the
  registers, vector registers included. Whether a PIN can sit there whole
  is UNCONFIRMED. proxd warns at startup or at its first ask, where the
  prompt can run, and enroll warns for its own limit;
  the PRD's data inventory names it Exception 1. `future/0305` records it
  beside gcr-prompter's case.
- **A2's two costs (§Addendum, #675's round 1).** After a failed health
  check, `selfhost install` cannot resume at the same build, and every
  dirty tree at one commit shares one stamp, so a second dirty update is
  refused. By the operator's ruling of 2026-10-16 both go to one follow-up
  PR off `main` after gortyn/phase-7 merges: `future/0311`.

S8's two remaining windows are closed (`f4700be7`), so they are not
residual. What the fixes as landed leave unpinned or unmeasured, recorded
here and not counted among the three:
- **S1's refusal arms** were unpinned at #665: lowering a limit cannot
  fail short of a seccomp or LSM denial, and a failure seam would be
  test-only code in production. The addendum's follow-up (`25bd29c0`) pins
  both arms in CI with the real binary, the `NotDumpable` and core-limit
  steps each failed under a seccomp filter (the filter write by its unit
  test); since option C a hard limit of 0 proceeds at limit 0 (§Addendum). **S1 on a non-`wheel` seat** is unmeasured: odin's live sign
  ran a `wheel` user, so polkit's stock-rule path for a non-dumpable
  helper of another user is unread.
- **S3's bare-name check** is redundant with its equality to the one live
  socket's name, so no splice can show it alone.
- **S4's connect order with split owners** (the abstract name another
  uid's, the path ours) is checked by reading: binding as another uid
  needs privilege the test runner lacks. The manager's
  `DBUS_SESSION_BUS_ADDRESS` still passes step 1 unchecked (outside S4's
  disposition).
- **S5's guard position:** `dieWithProxd()`'s placement is pinned only by
  the macos smoke through `sign`; moving it into the sign arm alone would
  stay green.
- **S8's unit-write failure:** a unit write or daemon-reload failure
  after a good install starts the stopped unit; the commit describes it,
  no pin.

## What this changes for 7.4 and 7.5

- **7.4 (docs):** the runbook's "never enable APDU tracing" (S14); "stop the
  sheets" removes every factor file (S18); the Linux app's "the daemon won't
  start after switching builds" line (remove `<state_dir>/bin/proxd`, then
  toggle launch-at-login; the #665 residual above); the `unsafe` allow-list
  (S16, as scheduled); and as OPERATOR QUESTIONS the invariants N12
  paragraph naming both helpers (S15, not yet in the delta) and §The
  normative surface's Mac key lookup (S19). Proposed by the addendum, not
  yet scheduled: on a GNOME desktop whose crash handler is Apport, install
  an askpass so the helper's prompt discovery stops before pinentry-gnome3
  (`future/0305`, candidate 4). Scheduled by the operator's C ruling: the
  runbook explains proxd's hard-core-limit-0 warning (at startup or its
  first ask) and enroll's own line, and says how to apply the limit for
  proxd's user, the user manager's restart included, lingering too (from the
  pam_limits and systemd documentation; measured on a box before it is
  written).
- **7.5 (the legs):** the DARK switch flips only after every disposition
  that precedes it lands (the fix sub-PR merged, the Astra round's sub-PR
  merged, 7.4's items landed; S6
  and S7 were measured, 2026-10-16 03:58Z and 03:48Z, and dispositioned);
  the flip is three
  edits (S22); G-item S7 (the PIN dialog that outlives the helper) is
  7.5's to dispose; the legs observe S1's
  refuse-on-hardening-failure (with A1's one-byte core limit, 0 under a
  hard limit of 0, and zero core-dump filter) and S3's tightened step (1) on the Linux seat, and S5's
  helper exit, A4's banner in the helper's process group and S6's
  on-console refusal on the Mac. A leg that
  installs the fixed build through the Linux APP must first remove an
  existing `<state_dir>/bin/proxd`: under the #665 round-1 ruling the
  toggle copies only on a first install, and Refresh is offered only for a
  strictly newer version, so a same-version (0.29.0) AppImage carrying
  these fixes keeps the old installed daemon and helper (its status says
  "kept the installed daemon"). A selfhost install is unaffected.
- No wire, audit kind, reason, proto or dependency change is proposed;
  kinds stay 60.

## Addendum: the GPT-6 Astra cross-model pass (2026-10-16)

After #665 merged, the operator's GPT-6 Astra pass (the Codex harness) read
the whole phase, `90675f9b..12ea55ac`, with two lenses: check the fixes, and
hunt what this review missed. It found **4 minors and 1 nit, each new
against S1–S23 and both #665 rounds**. This review's units and both of
#665's rounds missed all five. Astra wrote fixes for A2–A5, and its own
findings record stayed in its worktree, unlanded. The four fix commits
carry `Co-Authored-By: GPT-6 Astra` and were cherry-picked unchanged.

The orchestrator first checked each finding against the source. Then one
Opus 5.5 verifier per fix, neither Astra nor a fixer, splice-proved it.
That turned up two follow-ups and one test gap: A2's stale message, A3's
unbounded read under the lock, and A4's untimed drop row. The follow-ups'
own verifiers then found three gaps in the refresh bound. A1's verifier
found an availability case (§An inherited hard core limit of 0, below) and a way to
pin S1's refusal arms. A1 had no fix and went to the operator with
options.

| A | Severity | Against | Finding | Disposition |
|---|---|---|---|---|
| A1 | minor | S1 | The helper is non-dumpable, but exec resets the dumpable flag for the askpass or pinentry it starts. That prompt holds the PIN while it runs dumpable. When `core_pattern` pipes to a handler, the kernel streams the prompt's whole core to it whatever the limit, and passes the limit on only as `%c`. A handler that ignores `%c` (Apport, per its source) stores it. This contradicts the data inventory's "PIN … NEVER disk" | **fix**, option A (operator ruling 2026-10-16), commit `d18f8232`: `harden()` sets the core limit to 1, soft and hard, then writes a zero `coredump_filter`, then turns non-dumpable; a failure of any step refuses; under an inherited hard core limit of 0 the limit step proceeds at {0,0} instead, by the operator's option C (below; `25bd29c0`, then `09336ec4`). **Closed for the prompts the helper execs.** A prompter the helper does not start is a residual: pinentry-gnome3's D-Bus-activated gcr-prompter, `future/0305` (operator ruling 2026-10-16). The PRD's wording was approved by the operator (below) |
| A2 | minor | S9 | `selfhost` rebuilding or reinstalling a build whose stamp `current` or `lkg` already names wrote into that build's directory before smoke. The running build's helpers, firecracker, `.origin` and test client could change, and a rejected candidate could still destroy the rollback target | **fix**: Astra's `3a27db37` refuses that stamp before touching any byte. The operator accepted the new refusals (2026-10-16): a second dirty-tree update at one commit; a clean rebuild at current's or lkg's commit; a repair reinstall of the running bundle; a re-run install at one stamp; a local build over a bundle of the same commit (arguably right: it rewrote `.origin`). Rollback and promote are unaffected. Follow-up `17583d44`: `refuse_downgrade`'s identical-commit line said "reinstalling it", which was no longer always true |
| A3 | minor | S8, #665 | The app's refresh read the connected daemon's version outside `DAEMON_OPS`, and could use a dead session's cached version | **fix**: Astra's `6ae06752` reads and checks the version under the lock. Follow-up `f95f5a0b`: that fix introduced a minor of its own. The read under the lock had no deadline, so a hung but open daemon held the lock, and Restart (the hung-daemon escape) refused until the app restarted. It is now bounded. A bare timeout would hand a cancelled ping's reply to the next command (`round_trip` matches no request id), so a ping timeout closes the session instead. Its verifier found three gaps in that bound, fixed in `8fd9156d`: a slot freed just before the deadline let a healthy session's ping be cut off and the session closed; nothing pinned the lock staying held through the read; and the refusal said "try again" when the session had been closed. The slot wait is now bounded at 1 s and refuses a late hand-over; the ping keeps 2 s from the call; the total stays 2 s; each refusal says what to do. That follow-up's verifier found the slot bound's and the total's values unpinned and a Restart named where the app shows none after the drop: `6d52781f` |
| A4 | minor | S5 | The Mac helper's banner (osascript, launched through Foundation `Process`) ran in its own process group, so it could outlive proxd's death or the ask | **fix**: Astra's `48af6a3e` launches it with `posix_spawn` in the helper's group and kills it after 1 s or on drop. That matches the Linux banner (`banner.rs`'s 1 s `POST_WAIT`). The cost is that a banner slower than 1 s never posts. The operator was told and did not object (2026-10-16). Test gap `17583d44`: the drop row had no time bound |
| A5 | nit | — | The 7.0 spike's README misnamed the production attestation parser and the Mac PC/SC path | **doc**: Astra's `ce25eb61` |

**The verifiers' splices** (each red on its row, the tree restored green):

| Commit | Pin | Splices (each red) | Platform |
|---|---|---|---|
| `3a27db37` (A2) | `test-selfhost-layout.sh` `same-stamp-refuses-current`, `same-stamp-refuses-lkg` | the guard deleted (both rows); the current half only (the lkg row only); the lkg half only (the current row only); S9's `proxenos-factor` `rm -f` removed (`same-stamp-drops-stale`, so S9's rows still discriminate). At the head: layout 12/12, latest 68/68 | platform-neutral shell; an `ARTIFACT_STAMP` of `(none)` fails closed |
| `48af6a3e` (A4) | `tests/BannerTests.swift`; `ParentWatchTests` | `POSIX_SPAWN_SETPGROUP` (72/74: the group row and the killed-proxd row); the kill removed from `stop()` (the timeout row; the drop row PASSED after a ~60 s stall, the test gap); `deinit {}` (the drop row); the old `Process` launcher in the parent-death stand-in (the parent-watch row, proving the old test gap) | macOS (mac-dev). Premise measured: a Foundation `Process` child gets a new process group, a `BannerProcess` child keeps the parent's |
| `6ae06752` (A3) | `a_second_refresh_refuses_before_reading_either_version`; `a_refresh_cannot_use_a_dead_sessions_cached_version` | the status read before `one_at_a_time`; the old cached read. Unpinned: the guard dropped before `spawn_blocking` with the deploy re-taking it (no test catches; a compile check only proves a guard on SOME `Mutex<()>`) | Linux app (odin, remote gate: 254 tests) |
| `17583d44` | the banner drop row (timed, 3 s); `test-selfhost-latest.sh` `guard-identical` | the drop path's kill removed (the drop row, "the drop exceeded three seconds", 62 s, not after the 60 s wait); the kill removed from `stop()` (the timeout and drop rows, 72/74); `deinit {}` (the drop row, "the child survived its owner"); the old row under the same splice still PASSES (the gap reproduced); the old identical-commit line (`guard-identical`, 67/68). The bound: `wait()` measured at 1.0015–1.0115 s; a drop at 0.38–0.54 ms worst over 3×20 cycles | macOS; shell |
| `f95f5a0b` | `a_hung_daemon_cannot_hold_the_operation_lock`; `a_busy_session_slot_cannot_hold_the_operation_lock` | the ping's deadline removed (the hung row, failing on its outer 10 s timeout rather than hanging); the slot wait's deadline removed (the busy row); the transport-failed mark removed (the hung row's session-drop assertion); a stale cached version returned on a ping timeout (the hung row); one outer timeout around the lock and an unbounded read, the bare-timeout shape the fix deviates from (the hung row: the cancelled read never marks the session). Not caught: the guard released before the read and re-taken after it (all four refresh rows green), pinned by the follow-up `8fd9156d`. Merits: a dropped session is not silent (a WARN, the session-dropped event, the sidebar); concurrent commands queue on the one slot; the reply desync a bare timeout would cause is real (`round_trip` matches no request id) | Linux app (odin) |
| `d18f8232` | `harden_sets_the_core_limit_to_zero_soft_and_hard`, renamed `harden_sets_a_one_byte_core_limit_and_clears_the_dump_filter` by the wording commit (asserts 1/1 and, on Linux, filter `00000000`); `harden_refuses_when_the_coredump_filter_write_fails`; the order by every `harden().expect` test on non-root Linux | the limit back to {0,0} (the S1 test, both hosts); soft 1 with the hard limit unset (the S1 test's hard half); the filter write removed, the filter written as `33` (read as `0x21`), each the S1 test's filter half; the filter write after `NotDumpable` (all three `harden()` tests, `EACCES`: the order pin); the write's result ignored (the refuse pin, which RAN: the remote gate runs uid 1000). The Linux splices are red on odin and false-pass on macOS, as expected. Not caught: `main`'s refusal arm bypassed; pinned by the follow-up `25bd29c0` | Linux (odin) and macOS |
| `25bd29c0` (A1's follow-up) | CI's factor-helper job: the real helper under a hard core limit of 0, and under a seccomp filter that fails `PR_SET_DUMPABLE`; `harden_under_a_hard_core_limit_of_0_refuses_and_names_the_fix` | the CI block run verbatim on odin (`bash -eo pipefail`, after S13's step) green; then main's sign refusal arm bypassed (the hard-0 sign's `rc -eq 1`); setrlimit's result ignored (the same line, and the unit test on both hosts); `NotDumpable`'s result ignored (the seccomp arm's sign `rc` line); the hint removed (the hard-0 enroll grep and the unit test); enroll's refusal arm bypassed (the enroll grep: the redirected PC/SC socket keeps it off pcscd); the filter step's result ignored (caught by the existing refuse unit test, not the step). Every `rc` check is `-eq 1`, so a panic, a signal or a shim failure also fails. The shim fails only `PR_SET_DUMPABLE`, with `EPERM`; actionlint and shellcheck clean | Linux (odin, the CI step's shell run verbatim); the unit test also on macOS |
| `8fd9156d` (the refresh bound's follow-up) | `a_slot_freed_near_its_deadline_keeps_a_healthy_session` (new, two phases); the busy row now asserts `one_at_a_time` refuses while the refresh waits; the hung and busy rows assert each refusal's text | the late hand-over check removed (the new row's phase 1); f95f5a0b's single shared deadline (the same); the guard dropped before the read and re-taken after (the busy row: the e2 gap closed); the ping's deadline set to the slot's (the new row's phase 2); the two texts swapped (three rows, each on its text). No loosening against `f95f5a0b` in any interleaving: every admit and every drop now also happened under it; only a slot taken between 1 s and 2 s is now refused, with the session kept. Not caught: the slot bound's value (1 s → 2 s green) and the total's (2 s → 3 s green), and the NoAnswer text named a Restart with no button after the drop; all three fixed in `6d52781f` | Linux app (odin) |
| `6d52781f` (its follow-up) | `the_slot_wait_leaves_the_ping_at_least_a_second` (the slot bound leaves the ping at least 1 s of the total); the hung row's outer timeout a literal 2.75 s (the 2 s total plus the 0.75 s stall budget the other rows use; measured 2.022–2.030 s on odin); the hung row asserts the NoAnswer text names Connect, not Restart | the slot bound 1 → 2 s and 1 → 1.5 s, total unchanged (the relation row, each); the total 2 → 3 s (the hung row at 2.774 s); the old Restart text (the hung row). A smaller pair (0.9 s of 1.9 s) stays green, a tightening of what is admitted. The 2.75 s bound is near-deterministic on one runtime clock: the ping's deadline always expires about 0.75 s before the outer one | Linux app (odin) |

**A1, measured** on odin at 2026-10-16T09:49:28Z. The coordinator ran it
on the operator's authorization. Kernel 7.2.9-201.fc44, systemd 259.9,
`core_pattern` piping to systemd-coredump with `%c`, run as uid 1000.
A stand-in helper applied each arm's steps in order, then exec'd a child
that crashed with SIGSEGV:
- **arm 0** (S1's {0,0}, then non-dumpable): the child was dumpable
  again, and its whole core reached the pipe. systemd-coredump logged it
  ("Resource limits disable core dumping") and kept nothing.
- **arm 1** ({1,1}, filter 0, then non-dumpable): no journal entry, and the
  kernel logged "RLIMIT_CORE is set to 1, aborting core".
- **arm 1x** (non-dumpable first): the filter write failed with `EACCES`,
  because a non-dumpable task's `/proc` files belong to root.
- **arm 2** ({1,1} alone): no entry.

The evidence file, `a1-coredump-odin-20261016T094928Z.txt`
(sha256 `8bd8bb72…a6c531`), is held with the operator's evidence.
**Apport itself was not measured**, because the fleet has no Ubuntu
desktop with Apport; a VM on another seat would be a larger check
(operator, 2026-10-16, paraphrased). Apport's behaviour is taken from its
source (apport `81be06ba`, `data/apport:1054-1059`). Also from source:
pinentry-gnome3 hands the PIN to gcr-prompter (pinentry `15b7e8aa`,
`pinentry-gnome3.c:325`). Ruled out from source: seahorse's askpass draws
its own in-process dialog (GNOME/seahorse `05bba755`,
`ssh/seahorse-ssh-askpass.vala:82` → `common/passphrase-prompt.vala:28`),
and ksshaskpass stores nothing for the helper's prompt line.

**The operator's rulings** (2026-10-16, paraphrased):
- land the round;
- A1 as option A, refusing on any hardening failure;
- the gcr-prompter case is a future item;
- A4's 1 s kill stands.

After the review cap, the operator ruled (2026-10-16, paraphrased):
- option C for an inherited hard core limit of 0, with a startup warning
  whose advice is scoped to proxd's user (below);
- the wording approved, with the data inventory's PIN row rewritten: its
  mechanism and its two exceptions move to a note under the table;
- a changelog fragment for the user-visible changes;
- one narrowed review round over the C commits.

**An inherited hard core limit of 0 (ruled: option C).** A1's verifier
found that the one-byte limit RAISES the hard limit when the helper
inherits a hard limit of 0. An unprivileged process cannot do that, so
`harden()` failed with `EPERM` (measured on macOS under `ulimit -Hc 0` and
on odin as uid 1000), and under the refuse ruling such a seat could not
approve: sign answered `helper_unavailable`, and enroll refused. Who hits
it: a CIS-style `* hard core 0` (pam_limits applies it to the systemd user
manager, so proxd's unit inherits it), a unit's `LimitCORE=0`, a
launcher's `ulimit -Hc 0`. Stock Fedora and Ubuntu leave the hard limit
unlimited. S1's {0,0} could not fail this way. The sub-PR first shipped
refusing (R, `25bd29c0`, with the fix named on enroll's line), because
the alternative loosens what the operator ruled.

The operator then ruled option C: on that `EPERM`, where the inherited
hard limit reads 0 (`bdf84f1b`), the helper sets {0,0} instead, keeps the
zero filter and `NotDumpable`, and refuses on any other failure, a failed
{0,0} included (`09336ec4`). It loosens R for a hard-0 host alone. There a
prompt's crash still reaches a piped handler at limit 0, with no memory
mappings in the core, only its notes: a handler that honours the limit
(systemd-coredump) stores nothing, and one that ignores it (Apport, per
its source) can keep the registers. Whether they can hold PIN bytes is
UNCONFIRMED (§Residuals). proxd warns once at startup when its own hard
limit is 0, which the helper inherits, on a seat where the prompt can run
(enforcement `on` with a YubiKey enrolled), or, for a YubiKey enrolled
after startup, at the first ask that finds it, once per process; enroll
warns for its own limit, in its own line by the operator's ruling on the
narrowed review (`cd95d0cd`, `09336ec4`, `760398a3`, `05206074`,
`cf779754`). The operator approved the line, scoped its advice to proxd's
user, since a host-wide raise fails a CIS check for `* hard core 0`,
narrowed its trigger to that seat, since every Linux bundle carries the
helper, and added the first-ask site, since enrolling after startup is the
primary flow; the 7.4 runbook gives the per-user route. R's fix hint and
its `/proc/self/limits` read are gone with the refusal they served.

**The wording** (approved by the operator, 2026-10-16): S1's amendment in
P7-7, the custody table's PIN row, the custody consequence, the track
summary, and the S1 test's name, as the wording commit `d6dd43d7` drafted
them, with each count of exceptions made two by the C round's docs commit.
That commit also rewrites the data inventory's PIN row as the operator
approved it, moving its mechanism and both exceptions to a note under the
table, and updates P7-7's sentence on the hard-0 case for C.

**Unpinned or unmeasured** (not counted as residuals):
- A3's Tauri command wiring (its `tauri::State` leaves no one-line pin).
- The banner's cold-start latency (only G9's warm 102 ms is measured).
- A1 on an Apport host.
- A1's refuse pin cannot drive a failure under euid 0, and A1's tests need
  nextest's one process per test (under `cargo test` a second `harden()`
  in one process fails).
- A1 rests on the kernel's limit-of-1 abort, which is a recursion guard,
  not an API, and logs a kernel line per crash.
- The refresh bound's 2 s total (1 s of it for the slot) is borrowed from
  the app's and the daemon's probe deadlines, not measured.
- Outside this round, found by the last verifier: against a truly hung
  daemon, Connect itself hangs. `daemon_connect` holds the session slot
  through its handshake with no deadline, so a refresh then refuses with
  the busy-slot text until the app restarts. It predates this sub-PR:
  `future/0310`.
- A prompt's own crash handler is a second capture path, not a core dump:
  ksshaskpass (fourth in the discovery order) is a KDE program whose
  KCrash handler can start DrKonqi. On a host without systemd-coredump,
  DrKonqi may attach a debugger and keep a backtrace. UNCONFIRMED, and
  outside A1's core-dump fix (`future/0305` records it).
- The CI step that fails `PR_SET_DUMPABLE` builds a small seccomp shim
  with the runner's `cc` and kernel headers. It is the only unprivileged
  way to make that call fail.

**#675's review round 1** (one `/review`, Fable 5.1 at xhigh, on
`d6dd43d7`, the whole sub-PR; 10 inline findings and 1 in the summary;
none touched normative text or the pending wording). Each code fix was
splice-proved by its fixer and again by a separate Opus 5.5 verifier.

| Finding | Disposition | Pin (verified) |
|---|---|---|
| `main.rs:134`: the hard-limit hint shown on any `EPERM` | `a5951dd2`: the hard limit is read from `/proc/self/limits` (rustix's `getrlimit` panics or reads garbage when refused), and the hint is shown only when it is 0; every failure still refuses | CI row (f) under a seccomp `EPERM` on `setrlimit`/`prlimit64`, and under a soft limit of 0: the hint shown on any `EPERM` (red), the soft field read (red), the parse inverted (red). Not pinned: the hint when the read fails (nothing unprivileged makes `/proc/self/limits` unreadable) |
| `main.rs:147`: bare OS errors | `a5951dd2`: each step named (`write /proc/self/coredump_filter: …`, `PR_SET_DUMPABLE: …`, `setrlimit RLIMIT_CORE: …`) | the filter step's name dropped (the refuse unit test); the `NotDumpable` step's name dropped (CI row (e)) |
| `systemd.rs:893`: a sessionless refresh does work under the lock | `835f1ba7`: `start_refresh` refuses with no session and returns the version itself, so the deploy cannot be reached without one; a tightening | `a_refresh_with_no_session_refuses_before_any_work` and the dead-session row: the refusal removed (three rows red) |
| `daemon.rs:460`: an empty slot handed over late reports busy | `835f1ba7`: it refuses "none connected". The round-1 pre-check found both refusal texts named a Connect button that the Settings pane, the only place they show, does not have; they now say "connect to the daemon first" and "reconnect to open a new one" | `an_empty_slot_handed_over_late_refuses_none_connected`: the empty-slot check after the late check, or removed (red) |
| `systemd.rs:2309`: wall-clock rows on a 0.75 s margin | `835f1ba7`: the hung, busy and healthy-session rows run on paused tokio time (`test-util`, dev-dependencies only, as three other crates already do; `Cargo.lock` unchanged); the hung row's outer bound tightens to 2.1 s | every earlier splice still red on paused time: the late check removed, the single shared deadline, the guard released around the read, the slot bound 1 → 2 s; the total 2 → 2.5 s (red under the 2.1 s bound; a total up to 2.1 s would pass); the busy row red with the lock taken after the read (A3's original shape). The 1 ms tick helper makes the stub's 0.75 s delay decide the healthy row: without it the reply lands 8–16 ms before the cut on odin |
| `test-selfhost-layout.sh:207`: the row accepted any failure | `73ba6540`: both same-stamp rows pin the refusal text | a failure before the guard (red); the guard's `die` as a bare `exit 1` (red) |
| `selfhost:842`: the identical-commit line hedged | `73ba6540`: it names the one outcome that applies | the old line (three rows red); the `lkg` half dropped (its row red) |
| `selfhost:1559` (summary only): install's health failure said "re-run install", which A2's guard now refuses | `73ba6540`: the message names the true next step (stop, start, status), the steps that did not run (the updater only when the bundle carries one), the two routes that do run them with their costs, and the hand steps. A2's guard is byte-unchanged. A resume path is `future/0311`, by the operator's ruling of 2026-10-16 | the old message (both install rows red); the updater named unconditionally (red); the over-strong "no command" sentence (red) |
| `BannerTests.swift:46`: a spawn failure read as a leak | `73ba6540`: "spawn failed" is its own message | a failed spawn now reads "spawn failed"; the drop path's kill removed is still red on the time bound |
| `daemon.rs:473`: match replies by request id in `round_trip` | not changed: design. It is the root fix for the refresh bound's session close and for `future/0310`, and is recorded there as the candidate fix; the current bound is verified and its cost documented | — |
| `selfhost:1101`: a per-build dirty stamp | not changed: by the operator's ruling of 2026-10-16, it and the resume path go to one follow-up PR off `main` after gortyn/phase-7 merges, where A2's guard first exists (`future/0311`) | — |

**#675's delta round** (one `/review`, Fable 5.1 at xhigh, on
`d6dd43d7..0ab93628`: 9 inline findings and 1 in the summary; the reviewer
reported no high-severity defect). It was the last round under the cap,
so the minors were fixed with no further round. Each code fix was splice-proved
by its fixer and again by a separate Opus 5.5 verifier.

| Finding | Disposition | Pin (verified) |
|---|---|---|
| `selfhost:1581`: the hand step named a client alias that may not exist | `139a6a4a`: it names the client that exists (the alias, the checkout's client, or "none was installed") | the alias named unconditionally (two rows red) |
| `selfhost:1581`: "a re-run refuses" stated as always true | `139a6a4a`: refused only while the re-run resolves to the same build; what else it may resolve to is named | the old sentence (three rows red) |
| `selfhost:1575`: the updater predicate written twice | `139a6a4a`: one `bundle_has_updater`, used by the message and `install_updater` | `install_updater`'s guard changed with a private copy left in the message (red) |
| `selfhost:1581`: one ~900-character line | `139a6a4a`: one warning per fact, and the error line is the next step alone | the single line back (three rows red) |
| `main.rs:147`: an unreadable `/proc/self/limits` read as nonzero | `7290eba5`: three states; when unreadable, the fix is hedged ("if it is 0, raise it …") | `the_hard_core_limit_is_read_from_its_own_column`: unreadable read as nonzero (red); `the_core_limit_refusal_names_the_fix_by_what_the_hard_limit_reads`: unknown folded into the nonzero text (red). End to end on odin (a hard limit of 0, `/proc` hidden in a user namespace) the hedged line prints; no CI row drives it |
| `main.rs:147`: `/proc` read before the `EPERM` test | `7290eba5`: read only for `EPERM` | the same refusal test, whose non-`EPERM` case passes a reader that fails if called: `/proc` read first (red) |
| `ci.yml:2649`: the shim names `SYS_setrlimit`, absent on some architectures | `7290eba5`: guarded with `#ifdef`; no jump crosses the guarded instruction. arm64 does have the syscall, but loongarch64 does not | the shim built with `#undef SYS_setrlimit` compiles, and a probe shows `prlimit64` still refused (the offsets hold); a deliberately wrong offset lets everything through and turns row (f) red. riscv32 also lacks the syscall |
| `ci.yml:2701`: the row-(f) precondition failed silently | `7290eba5`: it says the runner changed, not the helper | forced to fail under a hard limit of 0: the message prints, exit 1 |
| `future/0310:19`: a bare phase reference | the docs commit: `gortyn/phase-7` (and the same in `future/0305`) | — |
| `systemd.rs:983` (summary only): `refresh_at`'s "none connected" arm was dead | `33e7c52f`: it takes the connected version; the dead table row is dropped; behaviour unchanged | the no-session refusal replaced by a default (three rows red); the late check removed (the healthy row red). The verifier found that the dropped row was also the only pin of `refresh_offered` declining to offer with no version; it is restored as its own row, in the same commit (the offer's no-version row: `refresh_offered` offering with no version is red) |

**After the cap: the operator's option C** (2026-10-16). The operator
allowed one narrowed review over these commits after their push. Each was
splice-proved by its author and again by a separate Opus 5.5 verifier, the
Linux pins on odin.

| Commit | What | Pin (verified) |
|---|---|---|
| `09336ec4` | on `EPERM` the helper sets {0,0}, then the filter and `NotDumpable`, refusing on any other failure; R's hint and its `/proc/self/limits` read removed; enroll prints the approved line at a hard limit of 0; proxd's startup warning; CI row (d) proceeds at a hard limit of 0, rows (e) and (f) still refuse | the fallback removed (`harden_under_a_hard_core_limit_of_0_sets_0_and_still_clears_the_dump_filter` and row (d) red); the fallback's result ignored (row (f) red); the filter or `NotDumpable` skipped after the fallback (the unit test red); enroll's line dropped (row (d) red); the warning's decision inverted (its table red) |
| `760398a3` | the warning renders the approved text once (the log target already prints "approval: ") | the full constant logged (the call-site test red on Linux) |
| `05206074` | the startup warning only where the PIN prompt can run: enforcement `on` with a YubiKey enrolled | each check dropped (the posture, the enrollment, the helper, the hard limit of 0) turns the decision table and the startup call-site test red at its row; counting any enrolled kind turns the call-site test red |
| `cf779754` | the first ask that finds a YubiKey at a hard limit of 0 warns too, once per process across both sites | the ask-site call removed, the latch not shared, no latch at the ask site, the hard-limit check dropped there, the latch set before the decision: each red in `after_the_startup_warning_no_ask_warns_at_a_hard_core_limit_of_0`, `after_a_silent_startup_the_first_ask_to_find_a_yubikey_warns_once` or `an_ask_at_a_nonzero_hard_core_limit_is_silent_and_leaves_the_warning_due` |

Unpinned at this push: the fallback taken on an errno other than `EPERM`
(nothing unprivileged fails {1,1} otherwise while {0,0} succeeds); the real
helper's limits and filter at a hard limit of 0, seen in-process by the
unit test, not through `main`; the ask site moved into the per-ask
enrollment read, which also runs at `audit` and for identity reads; and the
nonzero-limit ask row skips on a runner already at a hard limit of 0. The
narrowed review's round (below) pins the third. A residual by the
operator's ruling of 2026-10-16: the warning's "YubiKey helper" condition
means the helper is mapped, which it always is on Linux (the map never
checks that the file exists), so a build without the helper file can warn
where no prompt runs; harmless, no code change.

**#675's narrowed review** (one `/review`, Opus 5.5 at high, on
`0568409e..d20d0bbe`, the C commits, which the operator allowed after the
cap; 9 inline findings). CI's windows job at `d20d0bbe` failed its rustdoc
step on two intra-doc links to the `cfg(unix)` `harden`, which the local
`gate.sh win` (clippy only) cannot see: `ac19e700` names it in plain
backticks. Each code fix was splice-proved by its author and again by a
separate Opus 5.5 verifier, the Linux pins on odin.

| Finding | Disposition | Pin (verified) |
|---|---|---|
| `main.rs:150`: the {0,0} fallback on any `EPERM`, beyond the ruling's min(1, inherited hard) | `bdf84f1b`: the fallback only where `/proc/self/limits` reads a hard limit of 0, read only after `EPERM`; nonzero or unreadable refuses. A tightening back to the ruling | `the_core_limit_falls_back_to_0_only_where_the_hard_limit_reads_0` and `the_hard_core_limit_is_read_from_its_own_column`: the fallback on any `EPERM`, unreadable read as 0, `/proc` read before the errno test (each red); the real hard-0 test still green. No CI seccomp row can tell {1,1} from {0,0} (verified: each splice red on Mac and odin; unpinned: harden()'s own reader wiring, since no test combines `EPERM` with an unreadable `/proc`) |
| `main.rs:243`: enroll printed proxd's line for its own limit | `cd95d0cd`: enroll's own line, approved by the operator ("…for this enroll … proxd warns separately if its own limit is 0") | `the_enroll_hard_core_limit_0_line_is_the_approved_text` and CI row (d): the old text back (red) (verified: the text test and row (d), run by hand on odin) |
| `ask.rs:634`: `audit` and identity reads at a hard limit of 0 unpinned | `81955c62`: pinned silent, the latch unspent | `an_audit_ask_and_an_identities_read_at_a_hard_core_limit_of_0_are_silent`: the warning moved above the advisory arm, or into the enrollment read (each red) (verified on odin, with a later ask still warning once) |
| `approval.rs:117`: the text in five places, unchecked across crates | dropped by the operator's ruling on `main.rs:243`: the two lines now differ by design; each crate pins its own | — |
| `approval.rs:181`: the prefix stripped at run time | `81955c62`: the body written once and joined with `concat!`; proxd logs the body | the doubled prefix (the call-site tests red); the prefix changed (the text test red). Unpinned: proxd's own subscriber format (a `with_target(false)` would drop the lead), shared by every `approval` line |
| `approval.rs:142`: the decision's four-input shape | not changed: the four inputs are what pin each condition in the table | — |
| `ask.rs:643`: the syscall and scan on every ask | `81955c62`: the latch checked first | the check inverted (three first-ask rows red) |
| `ask_factor_tests.rs:1014`: correct only under nextest | `81955c62`, then `f847f862`: the five tests decline outside nextest, as `.config/nextest.toml`'s convention says | under `cargo test` they decline; with the guard emptied, three to four fail for the wrong reason |
| `changelog.d/…-hard-core-limit-0.md`: "Changed" for an unreleased helper | the docs commit: section Added, worded as the warning (the operator's wording) | — |

proxd's warning's last clause, by the operator's ruling: "…(still no core
files); the YubiKey approval runbook says how to apply it." (`81955c62`;
restarting proxd alone keeps the user manager's limit, docs-based).


The enforcer (`macos/tools/assert-signing-files.sh 12ea55ac`): `48af6a3e`
(A4) is the only commit that touches a pinned path. It changes
`scripts/build-approval-helper-macos.sh`, adding one `swiftc` input for
`Banner.swift`, and its body carries the FAIL line. Checks 1 and 3 pass.
`FactorFFI.swift` is still the only Swift file that calls the shim.
