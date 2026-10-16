# gortyn/7.1–7.3 code security review — 2026-10-15

> **Status:** recorded; dispositions approved by the operator on
> 2026-10-15; the fixes are OWED on `gortyn/7-security-fixes` (a sub-PR
> into `gortyn/phase-7`, after this record). **23 dispositioned items, no
> critical, no major:** 18 minor (S1–S18: 7 reached independently by
> units on two models — S1, S2 (three units), S5, S8, S9, S13, S15 (three
> units), four of them also verifier-confirmed; 7 raised by one unit and
> confirmed by a verifier; 1 raised by a verifier itself (S18, V10); 2
> plausible pending a measurement; 1 confirmed flow with a plausible
> leak), 2 downgraded minor → nit (S19, S20) and 3 nit rows
> (S21–S23; S23 gathers about twenty code nits and four test nits). 5 raw
> findings were refuted. Dispositions: 9 behaviour fixes (S1–S5, S8–S10,
> S20; S1 in one commit for the core limit plus a second, `NotDumpable`,
> that ships only if odin's live sign admits it), 1 more if its
> measurement confirms it (S6; a confirmed S7 becomes a G-item, not a
> fix), one grouped test commit (S11–S13, S21 and S23's test nits), one
> grouped doc commit (S14, S15's code comment, S17, S19's close-text
> deviation, S23's doc nits), 5 items owed by 7.4 (S14's runbook line,
> S15's and S19's normative wording, S16, S18), 1 carried to 7.5's kickoff
> (S22), and 3 recorded residuals (S19's optional tightening, not taken;
> the trust note as S2 narrows it; swap and hibernation).
>
> The ship gate over 7.1–7.3 (the review kickoff's "the DARK switch flips
> only after every disposition lands"; the [PRD](phase-7-yubikey-approval.md)'s
> §Review record, "Code-complete security review — 2026-10-15"):
> `const SELECTION: Selection = Selection::Dark`
> (`crates/proxenos-daemon/src/grants/signing/ask.rs:258`) stays Dark until
> every disposition that precedes the flip has landed: the fix sub-PR
> merged, 7.4's items above landed, and S6 and S7 measured and
> dispositioned (a confirmed S7 is dispositioned as a G-item). S22 is the
> flip's own instruction and the residuals are recorded, not landed; 7.5
> flips it.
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
  what this review missed (operator ruling 2026-10-16); its findings are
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
| S6 (C9c: F7max-2) | plausible (V5) | The YubiKey mode's only session gate is the screen-lock flag. A fast-user-switched-away session passes it: `ready`, a use spent, the PIN dialog drawn where nobody sees it, `approval_timeout` | **measure** on mac-dev (the session dictionary across A → B → A), then **fix** if confirmed: also refuse unless `kCGSessionOnConsoleKey` |
| S7 (C9b: F7-1, F7max-4) | plausible (V5) | Whether the CTK PIN dialog outlives a deadline kill of the helper is unmeasured; this is a normal path (the dialog is open 5–11 s against a configurable deadline) | **measure** on mac-dev (a 5 s deadline, nobody types); a G-item if the dialog survives |
| S8 (C10: A5-1, F4max-1) | reproduced ×2 (Opus, Fable) | The app's update path renames proxd into place first and the helpers last; a failed helper copy returns early and the next start pairs the new proxd with the old build's helper, silently (the version line matches, no build stamp). No wrong approval (the verify is against the enrolled key) | **fix**: stage every file, rename proxd last |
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
| S19 (C1: A6-1, A8-1, F7max-3) | downgraded minor → nit (V1) | The Mac helper picks its CTK key by public-key equality across every token, not by a `kSecAttrTokenID` lookup as §The normative surface (l.810-811) says. Not weaker than the plan (CTK's token id is the CHUID GUID, not the serial); a second token presenting the enrolled public key could receive the PIN, never produce an accepted signature. The deviation is unrecorded | **doc**: a P7-14 deviation (5) and the custody row. **7.4**: the normative-surface wording (an operator question). **residual**: the optional tightening (exactly one match on a `com.apple.pivtoken:` token) not taken, operator ruling 2026-10-15; it would break seats on a third-party PIV driver |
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

## Residuals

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

## What this changes for 7.4 and 7.5

- **7.4 (docs):** the runbook's "never enable APDU tracing" (S14); "stop the
  sheets" removes every factor file (S18); the `unsafe` allow-list (S16, as
  scheduled); and as OPERATOR QUESTIONS the invariants N12 paragraph naming
  both helpers (S15, not yet in the delta) and §The normative surface's Mac
  key lookup (S19).
- **7.5 (the legs):** the DARK switch flips only after every disposition
  that precedes it lands (the fix sub-PR merged, 7.4's items landed, S6
  and S7 measured and dispositioned); the flip is three edits (S22); the legs observe S1's
  refuse-on-hardening-failure and S3's tightened step (1) on the Linux seat,
  and S5's helper exit on the Mac.
- No wire, audit kind, reason, proto or dependency change is proposed;
  kinds stay 60.
