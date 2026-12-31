# PRD: gortyn/phase-7 — YubiKey PIV as a screenless factor (Linux and macOS)

> **Status: CLOSED (2026-10-22, `0.30.0`)**, [`results/M7.5.jsonl`](results/M7.5.jsonl). Below stand the plan, with
> its later amendments, and the close texts of the milestones. The status line that follows is from before the close.
>
> **Status:** PLANNED — gortyn/7.0 (the spike) closed **GO** 2026-10-13 (G1
> passes on fw 5.8.0, G5 on 5.8.0 and 5.7.1; §7.0's close texts, `results/M7.0.jsonl`;
> the measured numbers below are dated 7.0 amendments) — reviewed to CLEAR
> 2026-10-12 (drafted 2026-10-12 by the release-readiness phase-7 PRD
> session, Fable 5.1; the operator's
> rulings are recorded in §Rulings; the Fable design review's three rounds,
> the rulings Q15–Q17 and the arbiter-ruled round-3 corrections for the
> operator's veto are in §Review record). Anchors at `main`
> `d3fedc749658b2523c93696bdce34d299fd955f5` (workspace `0.29.0`; ADR 0034
> Accepted 2026-10-07). Every mechanism below is a HYPOTHESIS until
> gortyn/7.0 measures it; every measured number replaces its hypothesis
> here as a dated amendment.
>
> The operator ruled on Q1-b, Q2 and Q4–Q14 on 2026-10-12 (§Rulings; the
> defaults stand except Q10, rejected, and Q13, which replaced the draft's
> token-first order); Q1 and Q3 were settled by the release-readiness PRD
> on 2026-10-05. Order of events: rulings (done) → this PR's review rounds
> (done) → merge → the Fable design review to CLEAR (done 2026-10-12,
> §Review record; its follow-up docs PR carries the record) → 7.0.
>
> **Read with:** the gortyn/phase-6 PRD
> ([phase-6-touch-approval.md](phase-6-touch-approval.md)) whose seams this
> phase extends; ADR 0034
> ([`docs/decisions/0034-runtime-human-approval.md`](../../decisions/0034-runtime-human-approval.md));
> the release-readiness PRD §T5
> ([`docs/prds/release-readiness/README.md`](../release-readiness/README.md);
> its headless `unlock` session and the "running `unlock` session"
> readiness check are SUPERSEDED 2026-10-12 by decision 15 here — no
> headless mode; §T5 carries the dated notes);
> `future/0063` (role 3), `0097`, `0168`, `0171`;
> [`docs/plan-template.md`](../../plan-template.md).

## Thesis

A seat without a Touch ID sensor — every Linux seat, and a Mac whose
operator prefers a token — gets the screenless human factor gortyn/phase-6
shipped: a YubiKey PIV key in slot 9c (P-256, PIN ALWAYS + touch ALWAYS)
signs proxd's existing approval request, spends the same phone-signed
allowance, and writes the same rows. No new wire format, audit kind, IPC
tag, grant format or denial reason: the appended values are a factor kind,
a factor policy, six factor-failure strings and three enrollment-rejection
strings, plus a second enrollment file format for non-Mac kinds and ONE
launch-default config key, `[approval].prefer_factor` (permanent; it
blocks a rollback below `0.30.0`, §Risks).

What ships: a Linux helper binary `proxenos-factor` (PC/SC), a `yubikey_piv`
mode in the Mac's Swift helper `proxenos-approval` (CryptoTokenKit, the
system's own smart-card PIN dialog; the attestation decode linked in as a
Rust staticlib, decision 18), enrollment format 2, factor SELECTION
in the verdict path (today `enrolled.first()`), PIN entry through the OS
prompt per platform, and the live legs on odin-dev and mac-dev.

What it is not: not a headless mode. Human-in-the-loop means a person AT
the seat; a seat with no prompt in reach reports `pin_required` before
`ready` and spends nothing (Q10, ruled 2026-10-12).

What it is not: not fleet scope (a peer's request still refuses
`prompt_unavailable`); not Windows (the successor phase after
gortyn/phase-8); not FIDO2; not the live phone channel; not a change to what
an allowance authorizes.

The one verdict-path change (selection with ordered fallback) is why a
code-complete security review is the ship gate before any seat runs it.

## Why this phase now (decided 2026-10-05/06)

- The release-readiness PRD puts gortyn/phase-7 on the RELEASE gate: the
  first public release carries gortyn/phase-7 and gortyn/phase-8 through
  8.4 (ruled 2026-10-05).
- At `on`, a Linux seat's local door refuses every human-in-loop record
  with `prompt_unavailable` (phase-6's honest close line): the allowance
  mechanism exists and no Linux user can spend one. Touch ID alone cannot
  serve Linux because there is no Touch ID; the cheapest alternative for
  Linux is "refuse forever".
- The appended values are permanent. The plan review's BLOCKER 3 ordered:
  PRD → the 7.0 spike's GO → the first append (gortyn/7.1). Nothing is
  appended before GO, because `yubikey_piv`, `pin_touch`, the six failure
  values and format 2's required attestation are exactly what G1 and G5
  measure (G9 then gates the Mac leg; G8 calibrates).

## Locked decisions (defaults recorded 2026-10-12; LOCKED at the operator's rulings)

Each was discussed in prose first — pros and cons, reversibility, regret
risk — and is ruled one at a time. The kickoff's question number is in
brackets; the new questions this session raised are in §Rulings.

1. **PIV, not FIDO2 [settled by the plan review].**
   - **The ruling.** The factor key is a P-256 ECDSA key in PIV slot 9c.
     The helper hashes the request (SHA-256), hands the digest to GENERAL
     AUTHENTICATE, converts the DER signature to raw r‖s and normalizes to
     low-S. `FactorPublicKey::verify` (`crates/proxenos-grants/src/approval.rs:380`),
     which hashes inside, is UNCHANGED.
   - **Why.** FIDO2 signs `authenticatorData ‖ SHA-256(clientDataJSON)`: a
     new operation kind and a new verify path, and Windows blocks raw CTAP
     for non-administrators. PIV fits the existing bytes with no wire
     change (G1 proves it). High-S: G8 measures whether today's verify
     accepts a high-S signature; the helper normalizes regardless, and a
     test pins both (no decision rides on it). (Measured 2026-10-13, 7.0
     G1 + G8: the request bytes verify as raw r‖s after low-S
     normalization; the token emits HIGH-S in about half its signatures —
     21 of 37 on mac-dev, 24 of 50 on odin — and today's verify ACCEPTS
     the n − s twin, so the helper's normalization is what keeps the
     answer canonical; the pinned test's two arms stand.)
   - **Reversibility.** A one-way door only through the vocabulary (a
     `yubikey_fido2` kind later would be an append, not a change).

2. **The vocabulary appends — exactly these, after GO.**
   - `FactorKind::yubikey_piv` (`FACTOR_KINDS` 1 → 2).
   - `FactorPolicy::pin_touch` (`FACTOR_POLICIES` 1 → 2): PIN policy ALWAYS
     and touch policy ALWAYS on the TOKEN, read back at enroll — through
     GET METADATA on Linux and, on both platforms, the attestation
     certificate's policy extension (decision 18); CACHED or NEVER touch,
     ONCE or NEVER PIN, refused at enroll.
     `FactorKind::policy()` stays one policy per kind
     (`approval.rs:105`): `yubikey_piv` → `pin_touch`.
   - `FactorRegistration` unchanged: `seat_enrolled`. `phone_signed` arrives
     with fleet scope.
   - `FactorFailure` += `token_absent`, `token_busy`,
     `smartcard_unavailable`, `pin_required`, `pin_wrong`, `pin_blocked`
     (`FACTOR_FAILURES` 8 → 14), every one under the existing
     `approval_failed` reason; no touch within the deadline is proxd's
     `approval_timeout`, as today.
   - No new denial reason (`AGENT_REQUEST_REASONS` stays 45; `DenyReason`
     16), no audit kind (60 stays), no IPC
     oneof tag, no `SandboxControlFrame` tag, no grant format; ONE config
     key, `[approval].prefer_factor` (decision 16), which changes no
     vocabulary. The proto comments naming the value sets move with the append
     (`proto/audit_events.proto:825-828` and `:899-901`, the comment above
     `factor_failure = 19` at `:902`; the fields at `:872-875` carry none).
   - **The two inverted pins FLIP in 7.1:**
     `crates/proxenos-grants/tests/integration/approval_table.rs:382-389`
     (`"yubikey_piv"` must now parse) and
     `crates/proxenos-daemon/src/approval/enrollment_tests.rs:218-227`
     (format 2 is a known shape; `yubikey_piv` a known kind). The append
     pin `approval_table.rs:349-371` grows the new rows.

3. **Helpers by kind, beside proxd, never from `PATH`, an environment
   variable or a flag [Q1, settled by the release-readiness PRD §T5].**
   - **The ruling.** On macOS BOTH kinds resolve to the Swift
     `proxenos-approval` (`yubikey_piv` is a CryptoTokenKit mode of the
     same binary; macOS shows its own smart-card PIN dialog; one helper,
     one sheet family, no second Mac binary). On Linux the new crate and
     binary `proxenos-factor` serves `yubikey_piv` (PC/SC through
     `pcsc`/`pcsc-sys`; no `unsafe` — the FFI lives in `pcsc-sys`). On
     Windows: none this phase. `helper_file_name(kind)` and
     `resolve_helpers()` run once at startup beside the resolved proxd
     (`crates/proxenos-daemon/src/main.rs:224-236`), replacing
     `resolve_helper_path` (`approval/runner.rs:77-87`, macOS-only today);
     `Approvals::enrolled()` (`grants/signing/ask.rs:164`) drops kinds with
     no resolved helper, so a Linux seat with a stray format-1 file asks
     nothing.
   - **Why.** The 2026-10-05 ruling: PIN entry is an OS prompt that is
     consistent and can raise a notification. On macOS that prompt belongs
     to CryptoTokenKit, reachable only from the Mac helper's stack. A
     second Mac binary would duplicate the framing (the Swift helper is 333
     lines, ~40 % generic) for no gain. One config key, `[approval]
     .prefer_factor` (decision 16, Q13); the plan's "no `[approval]` key"
     default was overruled for it and for nothing else.
   - **Mac enroll's attestation read** (Q1-b, ruled 2026-10-12; its
     sources Q16 and Q17, ruled 2026-10-12): the helper takes three
     inputs — `--attestation <leaf.der>` from `ykman piv keys attest 9c`,
     `--attestation-issuer <f9.der>` from `ykman piv certificates export
     f9`, and `--serial <n>` (every token touch is serial-pinned, §7.0) —
     decodes the LEAF through the linked `proxenos-factor-ffi` (decision
     18's one function: public key, slot, serial, firmware, policy; the
     issuer is stored as given, not decoded, until chain verification
     lands — `future/0242`), REFUSES before writing (a non-ALWAYS pair, firmware < 5.3, a
     serial ≠ `--serial`, a slot ≠ 9c), reads the slot's public key
     through CryptoTokenKit and requires it to equal the decoded one (the
     FFI is the ONLY attestation parser in the helper; Swift parses no
     X.509), proves one PIN + touch signature, then writes format 2 with
     every field; it issues no raw APDU. Raw APDUs (`TKSmartCard`) inside
     the Mac helper only if G4 shows CryptoTokenKit releases the card to
     them — then the Mac `enroll` runs the Linux helper's GET METADATA /
     GET SERIAL cross-check: 7.2b's kickoff-level choice beside Q1-b's,
     with "run it" the default (decision 18's trust note is the reason;
     dropping it is a stated deviation in that kickoff);
     if the two cannot share the card, the Mac mode keeps the
     attestation-derived values, the cross-check is Linux-only, and the
     mode proceeds. (Measured 2026-10-13, 7.0 G4: they share it, with one
     rule — PCSC.framework's shared connect + SELECT + GET SERIAL + GET
     METADATA work beside a held CTK key and right after a CTK signature,
     with no entitlement; DURING a CTK signature the connect blocks for
     the PIN dialog and its first APDU then forces a SECOND dialog, so the
     cross-check and any raw read run before or after the signature, never
     during it. `TKSmartCardSlotManager` needs
     `com.apple.security.smartcard`; raw PCSC does not.)

4. **Enrollment format 2 for non-Mac kinds; format 1 stays Mac-only.**
   - **The ruling.** `<state_dir>/approval/factors/yubikey_piv-<serial>-9c.json`,
     mode 0600, `deny_unknown_fields`, exactly one kind-named object:
     ```json
     {"format": 2, "factor_kind": "yubikey_piv", "policy": "pin_touch",
      "public_key_sec1_hex": "…", "created_at": "2026-…Z",
      "yubikey_piv": {"serial": 12345678, "slot": "9c", "firmware": "5.7.1",
                      "attestation_der_hex": "…", "attestation_issuer_der_hex": "…"}}
     ```
     `attestation_der_hex` is REQUIRED (the F9 attestation exists only for a
     key generated on the token, so its presence is the on-token proof);
     a kind-named object for a different kind, or none, rejects
     `KindDataMismatch`; a slot or serial that does not match the file name
     rejects `BadToken`. A `0.29.0` daemon rejects a real format-2 file
     `Malformed` (`enrollment.rs:244` deserializes the strict V1 shape,
     `deny_unknown_fields` + required `blob_hex`, BEFORE the format check
     at `:245`; only a V1-shaped body with `format: 2` reaches
     `UnknownFormat`, the pinned test's shape) and keeps Touch ID working:
     fail-closed either way, by the pin that flips.
   - **Key generation stays outside Proxenos:** `ykman piv keys generate -a
     ECCP256 --pin-policy ALWAYS --touch-policy ALWAYS 9c`, then `ykman piv
     certificates generate` (a self-signed holder so the slot's public key
     is readable through PKCS#11/CryptoTokenKit), then
     `proxenos-factor enroll` / `proxenos-approval enroll --kind yubikey_piv
     --serial <n> --attestation <leaf.der> --attestation-issuer <f9.der>`
     (the Mac's two DER inputs from `ykman piv keys attest 9c` and `ykman
     piv certificates export f9`; the Linux helper reads both from the
     token). `enroll` refuses firmware < 5.3 (no GET METADATA), an imported
     key (no attestation), a non-ALWAYS policy, a wrong serial or slot, a
     duplicate slot unless `--replace`, and proves one PIN + touch
     signature before writing — on BOTH platforms before writing, through
     decision 18's one decode (which refuses a non-ALWAYS pair for both
     callers) and its ONE two-arm refusal predicate (firmware ≥ 5.3 and
     slot == 9c, which the daemon re-applies on every read — D1 as ruled
     2026-10-13); the serial is `enroll`'s `--serial` check and, at read,
     the file-name check; the imported-key and duplicate-slot arms are
     `enroll`'s alone
     (Q17).
   - **The attestation chain is NOT verified daemon-side** (deferred, named:
     `future/0242`):
     the file stores the leaf and the issuer; verification against Yubico's
     root is a later, named item. The proof this phase relies on is the
     one signature `enroll` makes, not the chain.
   - **Why a second format, not a widened first.** Format 1
     (`enrollment.rs:68-84`) requires the Mac-only `blob_hex` and
     `domain_state_hash_hex`; widening it would make those optional for
     every reader, and an older daemon would then accept a file it cannot
     use. Refuse-by-format is the fail-closed shape.

5. **Selection — the verdict-path change.**
   - **The ruling (Q13, 2026-10-12).** The default order in `ask.rs` is
     NATIVE-FIRST: `macos_secure_enclave` → `yubikey_piv` → file-name
     order within a kind; `[approval].prefer_factor = "<kind>"` moves one
     kind to the front (decision 16). Fallback to the
     next factor happens ONLY on a failure BEFORE `ready` (nothing shown,
     nothing spent — ADR 0034 d4's spend-after-readiness); ONE deadline
     (from enqueue) and ONE sheet permit across every try; the row's
     factor fields (kind, policy, fingerprint) name the factor that
     answered `ready` and are ABSENT before it, as today (ADR 0034 d9:
     engagement from readiness; `ask.rs:903-904` returns factor `None` on
     a readiness failure); a pre-`ready` exit carries only the last-tried
     factor's `factor_failure`. A pre-`ready` failure of an earlier-tried factor is a
     tracing WARN naming the kind and failure, never a row field (Q8,
     ruled 2026-10-12).
   - **Why native first.** A native factor cannot be present by accident;
     a plugged-in token can, and a token-first constant would turn a Mac
     operator's everyday Touch ID approvals into PIN + touch whenever the
     key happens to be in the laptop (the side agent's 2026-10-12 note).
     Native-first also gives a clamshell Mac on a dock the right answer
     for free: the Touch ID sensor is unreachable, readiness fails
     `biometry_unavailable` before `ready`, and the key answers with
     nothing spent. A seat whose operator wants the token to win sets
     `prefer_factor` (mac-dev for the demo); when the preferred kind is
     absent (`token_absent` before `ready`) the native factor answers.
   - **Why only before `ready`.** After `ready` the use is spent and the
     human may be mid-answer; a second factor's sheet after a first's
     failure would be a second ask the row cannot describe.
   - **At `audit`.** The would-be ask is unchanged: `would_ask`
     (`ask.rs:499-507`) takes the enrolled SET, runs no helper and spends
     one use (O5); under selection the gate is the set's non-emptiness
     after `enrolled()` drops helper-less kinds — no factor is selected or
     engaged, and the row is today's.

6. **PIN entry is the OS prompt, after `ready` [Q2, Q3; ruled
   2026-10-12; §Considered alternatives has the rejected shapes].**
   - **The ruling.** The helper protocol stays `proxenos-approval/1`
     (`runner.rs:7-17`): version line → readiness checks → `ready` → proxd
     spends → request + sheet text → the PIN prompt → the touch → the
     answer. A fault before `ready` spends nothing. A wrong PIN AFTER
     `ready` is an answered ask that spends (`pin_wrong` →
     `approval_failed`, `counted = true` on a finite allowance), the same
     rule as a failed Touch ID match today; a prompt CANCELLED after
     `ready` is `declined` → `approval_declined`, spent (decision 12's L1
     arm; on macOS G9 says which error the cancelled dialog raises). ONE
     VERIFY per ask on Linux (Q15, ruled 2026-10-12) — one PIN ENTRY:
     if G2 finds a re-issued GENERAL AUTHENTICATE under PIN ALWAYS needs
     a fresh VERIFY, the sign loop re-VERIFIES with the PIN the helper
     retains for the ask (§Data inventory), never a second prompt
     (measured 2026-10-13, 7.0 G2: it does NOT — a touch that never comes
     ends GENERAL AUTHENTICATE with SW `6982` after 14.5 s, and a re-issue
     on the same VERIFY blinks again and signs; a re-VERIFY with the
     retained PIN before it also succeeds). A
     wrong PIN ends the ask `pin_wrong`, spent, and the prompt is not
     shown again, so one ask burns at most one of the token's PIN retries
     (three on both keys — §7.0's `ykman piv info` reading, "PIN 3/3",
     the PIV factory default; readiness reads the live counter) and
     `pin_blocked` after `ready` is reached only across asks,
     never inside one. The same state on macOS: the Mac helper calls
     `SecKeyCreateSignature` ONCE per ask, as today's Touch ID mode calls
     `signature(for:)` once (`main.swift:244`); a touch-window expiry
     inside that call is the call's error — `approval_failed` with the
     helper's post-`ready` failure, or `approval_timeout` by the deadline,
     spent either way — and the helper re-issues the call only if G9
     shows the cached-PIN path re-signs WITHOUT a new dialog, so one ask
     never raises a second PIN dialog; whether one ask can block the PIN
     by itself is G9's to measure — if the one dialog re-asks in place to
     the retry limit, three wrong entries inside one call block the PIN,
     the outcome Q15 rejected on Linux — so that reading, like a
     per-operation PIN with no silent re-sign, returns the (a)-vs-(b)
     choice to the operator with the measurement (§Rulings); how many
     entries the one dialog allows, and the wrong-PIN error it raises, are
     G9's reading (`pin_wrong` / `pin_blocked`, spent). The phone's copy
     says nothing either way. (Measured 2026-10-13, 7.0 G9 — BOTH triggers
     fired: the PIN is per operation and a second call after a touch
     expiry (CryptoTokenKit −3, "SmartCard returned error 6982") raises a
     NEW dialog; and the one dialog re-asks in place ("2 tries left", "1
     try left") — three wrong entries inside ONE call blocked the PIN
     (CryptoTokenKit −5, "PIN verification failed, PIN blocked"), the
     dialog closing with no message. A cancel is LocalAuthentication −2.
     7.2b's kickoff returns (a) vs (b) to the operator with these readings.)
   - **Context at the PIN.** Where the helper authors the prompt (Linux
     desktop: the OpenSSH askpass convention, then GnuPG pinentry) the
     prompt text IS the sheet line (`…— YubiKey PIN:`), posted together
     with the `notify-send` banner carrying the same line, then the touch.
     Where the OS authors the prompt (macOS: the CryptoTokenKit dialog
     opens inside `SecKeyCreateSignature` and shows Apple's text) the
     banner is posted BEFORE the signing call and carries the sheet line;
     the dialog follows; then the touch. The approval ACT — the touch — is
     always in context; the PIN, an authentication dimension (ADR 0034
     d2), sometimes is not. (Measured 2026-10-13, 7.0 G10: with a
     2,048-byte line — the sheet's `maxSheetBytes` cap — ksshaskpass and
     gnome-ssh-askpass showed it in full, but pinentry-qt refused it before
     any window opened ("Assuan processing failed: Line passed to IPC too
     long") and exited 0 in 0.07 s, with no PIN: a helper that took exit
     0 as an entered PIN would VERIFY with no PIN typed and no prompt
     shown. So at pinentry the prompt text cannot always be the whole
     sheet line; how 7.2a fits a long line there, and how it tells a
     refusal from an entry before any VERIFY, are open, and 7.2a's kickoff
     puts them to the operator.)
   - **No prompt in reach (a headless Linux seat, or a desktop seat whose
     session is logged out or locked):** "in reach" means a prompt the
     human can SEE, not a binary on disk — a prompt program resolves AND
     a live graphical session the prompt can draw on — logind reports an
     ACTIVE, SEAT-BOUND graphical session for the uid (`Type=x11|wayland`,
     `Remote=no`, `State=active`, read through the `loginctl` CLI; an SSH
     login is a seatless session and never satisfies this), that session's
     `LockedHint` is `no`, AND the display socket connects — the socket
     name taken from THAT session, never from the helper's own
     environment: proxd spawns the helper with its own environment frozen
     at service start (`runner.rs:187`, no refresh), which under lingering
     predates any login and after a re-login names a stale socket. NOT
     the logind session's `Leader` either (ruled out 2026-10-12, the
     delta review: under SDDM and GDM the leader is the display manager's
     root-owned PAM helper, started before the compositor, unreadable and
     without `WAYLAND_DISPLAY`). Nor a scan of the session scope's
     cgroup (ruled out 2026-10-12, the ranged review: on current GNOME
     and Plasma 6 the compositor runs under `user@<uid>.service`, not in
     `session-<id>.scope`). The rule that makes any per-USER source safe
     is the ONE-SESSION RULE: counting every seat-bound graphical session
     of the uid whose `State` is not `closing` (`active` OR `online` — a
     switched-away session is `online` and its compositor is alive), the
     uid must have EXACTLY ONE, and it must be the `State=active` one;
     anything else → `pin_required` before `ready`, nothing spent —
     ambiguity refuses, never guesses, because only then do "per user"
     and "per session" coincide (the switch-user case: session B's login
     imports `wayland-1` into the user manager, the user switches back to
     A, A alone is `active` but B is `online` and its socket connects —
     counting `active` only would pass the check and draw the prompt on
     B). Then the helper resolves `DISPLAY`, `WAYLAND_DISPLAY`,
     `XDG_RUNTIME_DIR` and `DBUS_SESSION_BUS_ADDRESS` per ask, never
     cached, ignoring its inherited values, and whichever source wins must
     still pass "the socket connects": (1) `systemctl --user
     show-environment` — the names the desktop imported into the user
     manager at login (amended 2026-10-15, the code security review's S3,
     classified G10's with the tightening taken by the operator's ruling:
     for a Wayland session step (1) accepts the manager's
     `WAYLAND_DISPLAY` only as a bare `wayland-N` under the probe's
     runtime dir `/run/user/<uid>`, and only when it is the ONE live
     `wayland-*` socket there; the manager's `XDG_RUNTIME_DIR` is never
     used, for any session type; anything else falls to step (2) or
     `pin_required`); (2) if absent or dead, the X11 session's `Display`
     property, or for Wayland the `wayland-*` sockets under
     `/run/user/<uid>` — exactly one of which may connect; two live
     sockets at this step → `pin_required`. Askpass and the banner
     (decision 9) run with the winning four; no D-Bus address → the banner
     is skipped with a WARN.
     **Status of this passage (operator ruling 2026-10-12, with the
     coordinator):** it is a CANDIDATE chain, not a settled design. G10's
     readings choose among the candidates and may replace a step; the
     fail-closed fallback is fixed: no session found, or any ambiguity →
     `pin_required` before `ready`, nothing spent. Both error directions,
     stated: a false "absent" refuses before `ready` and spends nothing;
     a false "present" opens the prompt where nobody sees it, the ask
     times out (`approval_timeout`) and that use IS spent on a finite
     allowance — but nothing is ever approved without a PIN and a touch,
     which is the security. A later finding on this passage is answered
     "G10 decides" unless it shows an approval without a person present,
     or a wrong spend or count; those are fixed. "A wrong spend or count"
     means (i) a spend without `ready`, (ii) more than one spend inside
     one ask, or (iii) a wrong `counted` value (coordinator ruling
     2026-10-12, the operator's deferral): a false "present" that costs
     exactly one use after a legitimate `ready` is NOT it — the reading
     was wrong, the spend rule held, G10 decides — the same way today's
     Touch ID timeout is counted. ASSUMED until G10
     measures it: KDE Plasma and GNOME import those names into the user
     manager at session start (`dbus-update-activation-environment
     --systemd`), and one seat-bound session is the normal desktop shape.
     (Measured 2026-10-13, 7.0 G10, odin — KDE Plasma 6 on Wayland under
     Plasma Login Manager; GNOME unmeasured: the user manager imports
     `DISPLAY` and `WAYLAND_DISPLAY` at login and DROPS them at logout;
     proxd, started before any login, never carries them; logind tells the
     five states apart (logged in → step 1 `READY`; locked →
     `session_locked`; logged out and the lingering service before any
     login → `pin_required`; re-login → step 1 `READY` on the new session),
     the same with and without an SSH session of the uid; step 2 found the
     one live `wayland-0` when the manager's names had been cleared under a
     live session. A second graphical session of the same uid could not be
     created there (Switch User re-attaches; a second Plasma hangs on the
     shared user manager); the nearest state — the desktop `online`, a tty
     `active` — refused `pin_required`. The operator accepted G10 on these
     readings, 2026-10-13. The session leader was the display manager's
     root-owned helper, as ruled out above.)
     Same state elsewhere: macOS draws CryptoTokenKit's dialog with no
     display variable (unaffected); Windows is not in this phase. Checked
     BEFORE `ready`:
     `LockedHint=yes` → `session_locked` (the existing value, as the Mac
     helper's first check today); no such session, or no program →
     `pin_required`. (The Mac helper's reused first check
     (`main.swift:191-196`) reports BOTH a locked and an absent GUI session
     as `session_locked`, so a logged-out Mac rows `session_locked` where a
     logged-out Linux seat rows `pin_required`. On macOS `pin_required` may
     be emitted ONLY from a pre-`ready` check G9 finds — the CryptoTokenKit
     dialog opens inside `SecKeyCreateSignature`, after `ready` and the
     spend, so a dialog that cannot appear there is a POST-`ready` fault:
     spent, written `approval_failed` with the helper's post-`ready`
     failure, `counted = true` on a finite allowance, never
     `pin_required`.) Before `ready`,
     nothing is spent: the row is
     `approval_failed` / `session_locked` or `pin_required` (NOT
     `prompt_unavailable`, which is proxd's own `DenyReason` for "no helper
     or no enrollment" at `ask.rs:848`, never a helper-emitted
     `factor_failure`); the
     human-in-loop key is unusable at that seat exactly as under phase-6.
     There is no session PIN and no socket (decision 15).
   - **Rejected** (recorded in §Alternatives): the PIN in the enrollment
     file; touch-only; a PIN cached inside proxd; a text-first protocol
     version 2; a pre-`ready` generic PIN on Linux desktops; a headless
     `unlock` session.

7. **What `pin_touch` promises [NEW, Q9; ruled 2026-10-12].**
   - **The ruling (default).** `pin_touch` names the TOKEN's policy: PIN
     ALWAYS and touch ALWAYS, enforced at enroll. The PIN CADENCE the human
     experiences is per platform and is stated here as measured: Linux
     desktop — the helper VERIFYs per ask (a PIN per ask); macOS — G9
     measures whether
     CryptoTokenKit re-asks per operation or caches the PIN for the
     insertion (measured 2026-10-13, 7.0 G9: per OPERATION — two
     `SecKeyCreateSignature` calls in one process raised two dialogs; the
     side agent's 2026-10-12 note; the operator's "it never
     remembers" experience is the FIDO2/WebAuthn path, where CTAP asks per
     operation by protocol, a different stack). The phone's signed copy
     promises a PIN and a touch at this seat and never claims "per ask"
     for the PIN. The touch per ask is what the allowance spends; the PIN
     proves the holder — ADR 0034 d6's "gates blast radius" — whether the
     OS re-asks per ask or per insertion.
   - **Why not force per-ask on macOS.** It needs raw PC/SC beside
     CryptoTokenKit and a helper-drawn prompt, against the OS-prompt
     ruling; and unplugging between asks is a floor nobody keeps.

8. **LOCAL scope only; installed allowances are NOT re-presented
   [recorded defaults].**
   - **The ruling.** The YubiKey factor approves only the seat's own
     sandboxes' requests, like Touch ID. A peer's request through the
     `proxenos/agent/1` tenant keeps `prompt_unavailable`. The phone copy's
     two claims — "a user-verified human approval at this seat" and "Other
     seats' requests → refused" — stay TRUE, so no installed allowance
     changes meaning and none is re-presented. The phase that adds FLEET
     scope (`phone_signed` registration, PIN + touch at fleet scope per ADR
     0034 d6, re-presenting peer-bound records per phase-6 §Additivity's
     second consequence) is a later decision (Q12, ruled 2026-10-12).
   - **Why `seat_enrolled` adds no authority.** Writing
     `<state_dir>/approval/factors/` needs the daemon's uid, and that uid
     already holds the agent socket (ADR 0034: a compromised proxd needs no
     touch at all); an enrolled factor can only CONSUME allowances the
     phone signed for this seat. A YubiKey enrollment is more portable than
     a Touch ID blob (the attacker's own key works where the attacker's
     finger does not), and it buys that attacker nothing the uid lacked.

9. **The banner: `notify-send` on Linux; macOS ON [Q7, ruled 2026-10-12].**
   Both platforms post a banner carrying the sheet line at every ask, per
   phase-6's "as noisy as possible" ruling. Hypothesis for G9: a bare
   binary cannot post `UNUserNotificationCenter` notifications (a bundle
   identifier is required); the fallback `osascript -e 'display
   notification …'` posts under Script Editor's name. If neither is
   acceptable the Mac relies on the PIN dialog as its notification and the
   banner is Linux-only; the data inventory then loses one row. (Measured
   2026-10-13, 7.0 G9 + G10: `UNUserNotificationCenter` ABORTS a bare
   binary — "bundleProxyForCurrentProcess is nil" — so it may only run in a
   child; `osascript` posts from the LaunchAgent context with OUR title
   ("Proxenos") under Script Editor's icon, a ~170-byte line in full (a
   2,048-byte line on macOS is unmeasured); on odin
   `notify-send` from the user manager posts under the app name given.)

10. **The ship gate.** A code-complete Fable security review of gortyn/7.1
    through 7.3, findings dispositioned, before any seat runs the live
    verdict change. 7.3 lands DARK (the selection routed only in tests)
    until the review clears; the fleet work and the 7.5 legs follow it.

11. **ADR 0034 takes ONE amendment, at the close** (§The ADR 0034
    amendment, drafted below).

12. **The 7.5 legs [Q6, ruled 2026-10-12].** L1 runs on odin-dev at its
    desktop session (the KVM; askpass + `notify-send`; the dock attached
    on demand) with the pass arm and six negative arms: the desktop
    session logged out, proxd reached only over SSH / `pin_required`,
    nothing spent; the screen locked / `session_locked`, nothing spent;
    unplugged / `token_absent`, nothing spent; no touch /
    `approval_timeout`, spent; cancel at the prompt / `approval_declined`,
    spent; wrong PIN at the OS prompt / `pin_wrong`, spent, the prompt not
    re-shown and the token's retry counter down by exactly one (Q15). L2 on mac-dev
    with Touch ID also enrolled and `[approval].prefer_factor =
    "yubikey_piv"` set (decision 16; the demo seat): plugged in → the
    YubiKey row; unplugged → the Touch ID row with a `token_absent` WARN;
    plus one arm with the key absent from the config: plugged in → the
    Touch ID row, nothing tried on the token; plus a wrong PIN at the
    CryptoTokenKit dialog → `pin_wrong` (G9's measured mapping), spent;
    the spend count against the chain in all four. Enforcement `on` at
    odin-dev is an operator step (today `on` at mac-dev only).

    *Amended 2026-10-22 (gortyn/7.5, operator ruling):* on macOS a wrong PIN at the
    CryptoTokenKit dialog re-asks in place (7.0 G9), so one wrong entry never ends the call as
    `pin_wrong`. The call fails only at the third, which blocks the PIN (`pin_blocked`). L2's
    wrong-PIN arm ran as one wrong entry and then Cancel → `approval_declined`, spent, with the
    retry counter down by one. The "`pin_wrong` (G9's measured mapping)" above holds for Linux
    only.

13. **G11 (Windows KSP) [Q4, ruled 2026-10-12]:** listed in 7.0's table,
    measured in the successor phase after gortyn/phase-8 on mjolnir unless
    the hardware day has mjolnir time. (Measured 2026-10-13, 7.0 G11, as far
    as the operator ruled to go: the inbox PIV minidriver exposes NO keyset
    for the YubiKey's ECCP256 9c key, so `NCryptSignHash` is never reached;
    Yubico's minidriver, a box change, stays the successor phase's.)

14. **`proxenos-factor`'s version line [Q5, ruled 2026-10-12]:**
    `proxenos-approval/1` — it names the PROTOCOL, which the runner pins
    exactly (`PROTOCOL_VERSION_LINE`, `runner.rs:54`); one runner for both
    binaries.

15. **No headless mode [Q10, ruled 2026-10-12: REJECTED].** The prep
    draft built a `proxenos-factor unlock` session (a PIN typed once over
    SSH, held in a process's RAM behind an owner-only socket, each ask
    then a touch at the box) and justified it by odin-dev being headless.
    odin-dev is not headless (a desktop session at its KVM, the dock
    attached on demand), and the operator's ruling is one of principle:
    human-in-the-loop means ONE person at the seat, and a PIN typed over
    SSH by one party while another touches the key is not that. So a seat
    with no prompt program in proxd's reach reports `pin_required` before
    `ready` (the row `approval_failed` / `pin_required`, not
    `prompt_unavailable`), spends nothing, and the key stays unusable
    there as under phase-6; the row names it. No `future/` item: a headless
    seat gets no human-in-loop allowance by design, not by deferral.

16. **`[approval].prefer_factor` [NEW, Q13; ruled 2026-10-12].** ONE
    launch-default key in `<state_dir>/config.toml`, the sanctioned
    daemon-behaviour addition (CLAUDE.md §Audit & identity), beside
    `timeout_secs`: a single kind name (`yubikey_piv` |
    `macos_secure_enclave`), FILE-ONLY like its sibling (`[approval]` is
    one of the three file-only tables; no flag, no env), read at startup
    (`log_startup` names it); absent → the
    native-first order; an unknown kind — judged against the FULL
    `FactorKind` vocabulary on every platform, never against the helpers
    resolved on this one (review F12: a config shared across seats must
    not brick a Linux seat; `"macos_secure_enclave"` parses on odin and
    simply never leads) — refuses STARTUP like a
    `timeout_secs` outside the set (a typo cannot silently reorder
    factors). It is NOT on the app's key-scoped config write surface
    (that stays `http_listen` + `[mesh].relay_selection`). Effect: the
    named kind is tried first; everything else in the default order; the
    fallback rules of decision 5 unchanged. Reversibility: a config key
    is permanent once released; its default is the behaviour without it,
    so removing a value is always safe.
    *(2026-12-24, rr-operator-http-key-1: the app also writes
    `http_listen_require_key`.)*

17. **One token, many seats [NEW, Q14; ruled 2026-10-12].** A YubiKey is
    the one factor kind that travels: the same slot-9c key MAY be
    enrolled at any number of seats. Enrollment is per seat (one file per
    state dir, each holding the same public key, attestation and
    fingerprint); nothing links the seats, each seat still approves only
    its own sandboxes, so this is still ENDPOINT scope, not fleet scope
    (ADR 0034 d6 untouched). The rule that makes it safe: GENERATE ONCE,
    then `enroll` at each seat, which only READS the slot (metadata,
    attestation, one proving signature). Re-running `ykman piv keys
    generate` at a second seat regenerates the slot and invalidates every
    other seat's enrollment as `key_invalidated` — the runbook says so in
    its first paragraph, and `enroll` never generates. The keyring key
    enrolled at odin-dev beside the resident key is G6's two-keys arm, so
    the spike measures the multi-seat case without a new gate.

18. **The attestation decode is ONE Rust function, and the daemon checks
    it on every read [NEW, Q16; ruled 2026-10-12, with the code
    isolation].**
    - **The ruling.** One function in a NEW small crate
      `crates/proxenos-piv-attestation` (the name indicative; Q17, ruled
      2026-10-12: its only dependency the X.509 parser, no Proxenos crate —
      so the thin Linux helper and the FFI link it without the grant
      plane), over RustCrypto's `x509-cert` 0.3 (strict DER, over the
      `der` 0.8 / `spki` 0.8 / `const-oid` 0.10 crates proxd's default
      `mesh` build already links; FLAGGED below). (Ruled 2026-10-13 at
      7.1, the operator: "Yeah let's switch to x509-cert" — the design
      named `x509-parser` 0.18 over `asn1-rs` / `der-parser` to avoid "a
      second ASN.1 stack the lock also holds", but measured on proxd that
      stack is the second one: the default proxd links `der` 0.7 and 0.8
      already, and `x509-parser` would have added 13 crates to it where
      `x509-cert` adds three — itself, `flagset` and the build-time
      `der_derive`; the mesh-less `--no-default-features` proxd gains six,
      the `der` 0.8 / `spki` 0.8 / `const-oid` 0.10 stack included.) The
      function takes the attestation DER
      and returns the slot's public key, the slot (the subject CN is
      "YubiKey PIV Attestation " + the attested slot — cited, the same
      Yubico page), the serial (Yubico extension
      `1.3.6.1.4.1.41482.3.7`, an integer), the firmware (`.3.3`, three
      bytes, `050701` = 5.7.1) and the PIN + touch policy (`.3.8`, two
      bytes: PIN `03` = always, touch `02` = always), refusing any other
      policy pair (cited: developers.yubico.com, "PIV attestation", read
      2026-10-12). Three callers. (1) The daemon's `read_enrolled`, on
      EVERY read: it re-derives the five values from the file's DER and
      rejects a file whose JSON fields (`public_key_sec1_hex` included),
      file name or policy disagree (`KindDataMismatch` for the fields and
      the policy, `BadToken` for a serial or slot against the name) — the JSON fields are a
      human-readable claim the daemon checks, never a source of truth —
      and then applies the crate's ONE refusal predicate (D1, ruled
      2026-10-13, narrowed by the delta's ruling the same day):
      `check(&Attestation)` with exactly TWO arms — firmware ≥ 5.3 and
      slot == 9c — the only arms a read can catch that nothing earlier
      refuses; no `expected` parameter (serial == the name is already the
      disagreement check's `BadToken`, and the policy pair ALWAYS / ALWAYS
      is refused inside the decode itself, for both callers). The SAME
      predicate `enroll` applies before writing on both platforms, so a
      hand-written format-2 file carrying a genuine old-firmware or 9a
      attestation beside matching JSON is refused at read with the
      appended `Rejected::AttestationRefused` / `attestation_refused`
      (#7, ruled: "the attestation itself is refused", distinct from
      `KindDataMismatch`'s "the JSON disagrees"; the decode's policy
      refusal at read maps to it too; serial or slot against the name
      stays `BadToken`). The imported-key and duplicate-slot refusals stay
      `enroll`-only: a read cannot see them.
      (2) The Linux helper at `enroll`, cross-checking the decoded values
      against GET METADATA / GET SERIAL (`BadToken` on a disagreement);
      at readiness, check 5 re-reads the token's key, origin and policy
      pair at every sign (amended 2026-10-15, the code security review's
      S2), so a regenerated slot, or a file naming a key outside enroll's
      rules (generated on the token, PIN ALWAYS, touch ALWAYS), is
      `key_invalidated`. (3)
      The Mac helper, through `proxenos-factor-ffi` (Q17, ruled 2026-10-12:
      BUILT this phase) — a `staticlib` in its own workspace under
      `macos/proxenos-factor-ffi/` (the `ios/mesh-cert-ffi` pattern: an
      empty `[workspace]` table so its `unsafe` stays outside the main
      workspace's four-crate allow-list and is named instead in the
      amended list's SECOND entry — the out-of-workspace C-interface shims,
      with `ios/mesh-cert-ffi`; the invariants delta, operator ruling
      2026-10-13 — its own `Cargo.lock` under
      `scripts/check-lockfiles.sh` with its `/macos/proxenos-factor-ffi`
      entry in `.github/dependabot.yml`'s security-PRs-ON cargo entry
      (beside `/ee`, NOT the no-PR entry `/ios/mesh-cert-ffi` sits in: the
      file's rule is "CI builds and tests it on a PR", and the `macos` job
      builds the helper, so the FFI, on every PR — `ci.yml:684`; the crate
      holds this phase's only `unsafe` and its X.509 parsing, so security
      PRs stay ON) — the script requires every lock's directory in exactly
      one cargo entry, a
      C header; the Swift wrapper is read by the security review's lens on
      the Mac mode AND byte-pinned: no enforcer existed for `macos/`, and
      7.2b adds one (operator ruling 2026-10-13: "7.2b deliverable makes
      sense for the enforcer") — a macOS signing-files check modelled on
      `ios/tools/assert-bounded-egress.sh` (`SIGNING_FILES`, byte-unchanged
      vs the base ref passed as arg 1, `:45-58`, `:206-210`) over
      `crates/proxenos-piv-attestation/`, `macos/proxenos-factor-ffi/`,
      `scripts/build-approval-helper-macos.sh` (the link line — ruled
      2026-10-13, the delta's #5) and the Swift wrapper in its OWN file,
      `macos/proxenos-approval/FactorFFI.swift` (the name indicative; `main.swift` is NOT pinned, so
      a Touch ID or banner edit never fires the pin; the pin holds ONE way
      only — a firing means the wrapper file changed, but `main.swift`
      could bind the FFI directly and the build script decides what is
      linked, so the pre-push review round also checks that `main.swift`
      declares no FFI binding, a process line with no new check — review
      P1 and the delta's #5, 2026-10-13), HAND-RUN with the base ref as arg
      1 like the iOS enforcer (the integration branch during the phase,
      `main` after the close) in the pre-push review round and by the
      security review — an intended change lands with its FAIL line in the
      commit body; only its mutation twin runs on the PR lane (ruled
      2026-10-13: it may be added to CI later, not yet) (P7-15)) linked by
      `scripts/build-approval-helper-macos.sh` (a `cargo build --release
      --locked` step before `swiftc` — the lock is resolved `--locked`
      before any step that could rewrite it, the lockfile rule — then the
      wrapper file beside `main.swift` and the library on the link line; the
      `branch-bundles.yml` helper step and the DMG script run the same
      script): the Mac `enroll` decodes the LEAF through it — never the
      issuer, which has no slot CN and no `.3.8` policy and is stored as
      given, unverified, until chain verification lands, `future/0242` —
      REFUSES before
      writing (decision 4's rule holds on both platforms), and writes the
      file with every field; the issuer is the operator's second input,
      `--attestation-issuer` from `ykman piv certificates export f9` (the
      Linux helper reads f9 with GET DATA). Swift never parses an extension;
      the daemon's read re-checks the agreement, the two-arm refusal
      predicate and the decode's policy refusal anyway (decision 18, D1).
      The chain
      verification against Yubico's pinned root (§Deferred, `future/0242`:
      hardening, minor, NOT a release gate — the prerequisite of fleet-scope
      PIN + touch) lands in this
      one function when it lands, and the daemon then gets it on every
      read. Lands in 7.1 with format 2 (P7-2), inert without a helper;
      G5 gains the agreement arm.
    - **Trust note (recorded).** Until the chain is verified, a Mac
      enrollment's policy claim is attestation-read, not token-read: a
      forged attestation DER passed to `--attestation` could claim
      `pin_touch` for a slot whose touch policy is CACHED, and the one
      proving signature cannot tell the two apart (a first use touches
      either way). Forging it needs the daemon's uid, which ADR 0034 says
      needs no touch at all — no new authority — but a row's
      `factor_policy` could then misstate the seat's own posture. Today:
      the Linux helper's APDU cross-check (P7-8) closes
      it on Linux for files `enroll` wrote, and every sign reads the
      token's policy and origin (amended 2026-10-15, the code security
      review's S2); on a G4 pass the Mac `enroll` runs the same
      cross-check by default (7.2b's kickoff-level choice, a stated
      deviation if dropped); the chain verification (`future/0242`) closes
      it everywhere.
    - **Why one function, daemon-side.** Two parsers (Swift and Rust) of
      one private extension format would be the divergence
      `proxenos-mesh-cert` + `mesh-cert-ffi` exist to avoid; the daemon
      is the one reader every ask passes through, so a check there cannot
      be bypassed by a helper; and keeping GET METADATA as the Mac's only
      source would have made the whole Mac enroll, not just its
      attestation input, conditional on G4. Reversibility: format 2's
      fields do not change, only their source and their checking; not a
      vocabulary door.

## The normative surface

**Rust, `proxenos-grants`** (`src/approval.rs`): the three appended enum
values with their `as_str`/`from_str_exact` rows; `FactorKind::policy`;
`FACTOR_KINDS` / `FACTOR_POLICIES` / `FACTOR_FAILURES` grown; the append pin
and the two flipped pins. The request bytes (`:43-74`), the verify
(`:380`) and `EnrolledFactor` (`:405`) are untouched.

**New crate `crates/proxenos-piv-attestation`** (decision 18, Q17): ONE
function, DER → public key, slot, serial, firmware, policy (refusing a
non-ALWAYS pair inside the decode), plus the ONE two-arm refusal
predicate over those values (firmware ≥ 5.3, slot 9c — D1), over
`x509-cert` only (ruled 2026-10-13, decision 18); no `unsafe`; recorded G5 vectors + a forged-extension
arm per value + the "public key ≠ the attestation's key" arm; a DER size
cap and no panic on malformed input (proptest). Consumed by
`proxenos-daemon` (`read_enrolled`), `proxenos-factor` and
`proxenos-factor-ffi`.

**Rust, `proxenos-daemon`:**
- `config.rs`: `ApprovalFileConfig` (`deny_unknown_fields`, `:105-106`) gains
  `prefer_factor: Option<String>`; `approval.rs` `Settings::resolve`
  (`:65`) validates it against the full `FactorKind` vocabulary on every
  platform at STARTUP, refusing an unknown value exactly where an
  out-of-set `timeout_secs` is refused; `log_startup` names it; the
  file-only guard test extends to it (P7-16).
- `approval/enrollment.rs`: format 2 (`ENROLLMENT_FORMAT_V2`), the
  kind-named object, `Rejected += BadToken, KindDataMismatch,
  AttestationRefused` (`"attestation_refused"`; append-only,
  string-mapped like the eighteen today, `enrollment.rs:97`); format 1 keeps its
  Mac-only fields required; `read_enrolled` unchanged in shape (sorted by
  file name, one file per factor) and, for a format-2 file, re-deriving
  the public key, slot, serial, firmware and policy from the DER on every
  read, refusing a disagreement, then applying the crate's two-arm
  refusal predicate and the decode's policy refusal
  (`attestation_refused`; decision 18, D1).
- `approval/runner.rs`: `Helpers { by_kind }` + `resolve_helpers()`
  (macOS: both kinds → `proxenos-approval`; Linux: `yubikey_piv` →
  `proxenos-factor`; else none), the same per-process protocol, the same
  `Readiness`/`Answer` mapping; `sign <file>` is spawned the same way on
  both platforms (`runner.rs:187-189`, no `--kind`): both formats name the
  kind inside the file, so the helper branches on the file's `format` /
  `factor_kind`; `--kind` exists only on `enroll`, where no file exists yet
  (review F5, 2026-10-12).
- `approval.rs` (the module gates, `:22-40`): `enrollment` and `runner`
  reachable on every `unix`; `log_startup` (`:162`) stays unconditional
  (`main.rs:234` calls it on every platform, Windows included) and its
  enrollment-reading block (`:168` / the `:215` stub) widens from
  `target_os = "macos"` to `unix`, naming each resolved helper by kind.
- `grants/signing/ask.rs`: the selection order; the fallback loop inside
  the one deadline and the one permit; the row's factor = the one that
  answered `ready`, else ABSENT (only the last-tried factor's
  `factor_failure`, as today); the WARN for a skipped factor.
- `main.rs:224-236`: the resolution call becomes `resolve_helpers()`.
  (gortyn/phase-8's 8.1/8.2 edit `main.rs:20-45` and `:1854-1871`: a small
  textual merge.)

**New crate `crates/proxenos-factor`** (binary `proxenos-factor`, Linux;
Windows later): `sign <factor_file>`; `enroll <dir> --serial <n>
[--replace]` (the leaf via ATTEST, decoded through
`proxenos-piv-attestation`; the issuer via GET DATA on f9, stored as
given). An APDU module of SELECT (PIV
AID), VERIFY,
GENERAL AUTHENTICATE, GET DATA (the slot certificate), GET METADATA (F7),
ATTEST (F9) and the serial (GET SERIAL, `f8`), tested by replaying recorded
exchanges; the `yubikey` crate is not used (§Alternatives). `enroll` decodes
the attestation with decision 18's function and cross-checks it against GET
METADATA / GET SERIAL (`BadToken` on a disagreement). Readiness order
before `ready`: pcscd reachable (`smartcard_unavailable`) → the enrolled
serial present (`token_absent`) → not exclusively held by another process
(`token_busy`: scdaemon, yubikey-agent) → the PIV applet selects
(`helper_unavailable`) → GET METADATA's public key equals the enrolled one,
and the token reports it generated on the token with PIN ALWAYS and touch
ALWAYS (`key_invalidated`; amended 2026-10-15, S2) → PIN retries > 0 (`pin_blocked`) → a live graphical
session the prompt can draw on (an active seat-bound `x11|wayland` logind
session for the uid, `Remote=no`, and the display socket connects:
`LockedHint=yes` → `session_locked`; no such session or no socket →
`pin_required`) → a prompt program
resolves (`pin_required`); then `ready`; then the request;
then one PIN entry and one VERIFY from it (a wrong PIN ends the ask
`pin_wrong`, no re-prompt — Q15), re-VERIFIED from the retained PIN inside
the sign loop if G2 requires it, and the sign loop until a signature, the
deadline or the kill. No
`unsafe` (the workspace allow-list stays the four crates; the
out-of-workspace shim list is the 7.4 amendment, below).

**Swift, `macos/proxenos-approval/main.swift`:** `sign <file>` (the kind
from the file's `format`) and `enroll --kind yubikey_piv <dir> [--replace]
--attestation <leaf.der> --attestation-issuer <f9.der> --serial <n>` (the
LEAF decoded through the linked `proxenos-factor-ffi` staticlib, the
issuer stored as given, decision 18; the keychain-read public key must
equal the decoded one; the FFI is the only attestation parser — no X.509
in Swift; raw APDUs only on a G4 pass, for the GET METADATA /
GET SERIAL cross-check and nothing else — decision 3): `SecItemCopyMatching` over
every token's keys, matched by the enrolled public key (CryptoTokenKit names a
PIV token by its CHUID GUID, not the serial; the code security review's S19),
for the slot's key,
`SecKeyCreateSignature` (the system PIN dialog); the Swift enrollment
reader gains format 2 (today's `readEnrollment`, `main.swift:198-202`,
requires `blob_hex` and `domain_state_hash_hex` and finishes
`helper_unavailable` without them — a `yubikey_piv` file has neither); the DER → LOW-S r‖s
conversion (the same normalization as the Linux helper, decision 1: "the
helper normalizes regardless"; P7-14 gains a high-S vector arm);
the same readiness contract, with today's session-lock / no-GUI-session
check FIRST (`main.swift:191-196`, `session_locked`, reused unchanged:
the CryptoTokenKit dialog cannot draw on a locked or absent session, and
the use would otherwise be spent with no prompt), then token present via
the keychain query; the key equals the enrolled one; retries if readable —
G9; the banner (decision 9).
Signed as today (`scripts/codesign-proxd-macos.sh:98-106`, no entitlements
— G9 says whether CryptoTokenKit access needs one).

**The phone:** `ios/ProxenosRoot/ProxenosRoot/GrantDiff.swift:541-563` (the allowance row as of
7.1; the markers `:552-553`) —
the copy is reviewed for the YubiKey and gains the marker
`// FACTOR-COPY-REVIEWED: yubikey_piv`, in the SAME commit as the kind
append. (Ruled 2026-10-13 at 7.1, the operator, verbatim "Yes, let's go
generic", after the `/review`s found that a named factor list turns false:
the verifier accepts any enrolled kind, so a card naming Touch ID would be
spent by a YubiKey once 7.2a / 7.2b ship. The copy names NO factor — "An
allowance: each use needs a user-verified human approval at this seat, by
any factor enrolled there, asked only for sandboxes the owner allowed to
ask…" (the wording ruled the same day: "Good with your copy for 631") — so it stays true as
kinds are added, and a new kind's review is whether it IS a user-verified
human approval at the seat. This supersedes the planned framing above and
two interim wordings: "today by Touch ID or a YubiKey PIN and a touch" and
"Approval works with <list>.") (The tripwire
`crates/proxenos-grants/tests/integration/factor_copy_tripwire.rs:15`). `GrantDiff.swift` is a
SIGNING_FILE (`ios/tools/assert-bounded-egress.sh:45-58`): check 3
(`:206-210`) reads FAIL on the edit and the commit body carries that line.
`GrantRenderingTests` pins the new string. T3 (ux-phone pass 1, PR #594)
merged to `main` on 2026-10-12 (`409e9003`), so `gortyn/phase-7` takes
`main` by MERGE before this commit. T3's own answer (2026-10-12): its diff leaves
`GrantDiff.swift:523-566` byte-identical to `main` (the marker at `:549`,
the copy at `:555` and `:557` unchanged; anchors below about `:816` move
by ~13 — lines as of T3; after 7.1 the row is `:541-563`), touches
nothing about factor kinds, fleet scope, `phone_signed` or ADR 0034, so
the order is a merge-conflict courtesy, not a dependency.

**Packaging:** the Linux bundle (`scripts/package-proxd-bundle.sh`) and
selfhost's per-build dir ship `proxenos-factor` beside proxd; the DMG and
`build-app-dmg-macos.sh:142-154` ship nothing new (the
`proxenos-factor-ffi` staticlib is linked INTO `proxenos-approval` by
`scripts/build-approval-helper-macos.sh`, which gains a `cargo build
--release --locked` step in `macos/proxenos-factor-ffi/` before `swiftc`
and compiles the wrapper file `FactorFFI.swift` beside `main.swift`; the
DMG's file list is unchanged); the planning design's Mac packaging of
`proxenos-factor` is withdrawn. CI images gain
`libpcsclite-dev` (`.github/workflows/ci.yml:306-322`, `:1137`, `:1323`).
The Linux fleet box contract gains `pcscd` + `libpcsclite1` at runtime and
the polkit rule the runbook states; the docs state the box contract and
its in-repo assertion, never the provisioning detail.

**Dependencies to FLAG:** the live-session check reads logind through
the `loginctl` CLI (a subprocess, no `libsystemd` link, no crate); a seat
without systemd-logind (a container, a non-systemd distribution) reads as
"no graphical session" and refuses `pin_required` before `ready`, nothing
spent — the box contract for a Linux YubiKey seat is "systemd-logind
present", stated in the runbook. `pcsc` and `pcsc-sys` (MIT), absent from
`Cargo.lock` today. `x509-cert` 0.3 (RustCrypto, Apache-2.0 OR MIT; ruled
2026-10-13 over the planned `x509-parser`, decision 18) is the new
`proxenos-piv-attestation` crate's one direct edge, in
`[workspace.dependencies]` — FLAGGED: three crates new to the lock
(`x509-cert`, `flagset`, the build-time `der_derive`), over the `der` /
`spki` / `const-oid` crates the default `mesh` proxd already links (the
mesh-less proxd gains those too); the Linux helper and the daemon
depend on that small crate, and the HELPER does not depend on
`proxenos-grants` (Q17: beside it the helper links `pcsc` — new, flagged
above — plus `zeroize`, `sha2`, `p256`, `serde` / `serde_json`, workspace
deps already; `Cargo.toml:72-73,105,120,213`). `macos/proxenos-factor-ffi/`
is its own workspace with its own `Cargo.lock` (resolved `--locked` by
`scripts/check-lockfiles.sh` like `ios/mesh-cert-ffi`) and carries the
only `unsafe` of this phase, outside the main workspace's allow-list —
FLAGGED; the Mac helper's build gains a cargo step. `zeroize` is a workspace dep
already (`Cargo.toml:213`); `rpassword` is NOT needed (it served the
rejected `unlock` session).

**Config:** ONE new key, `[approval].prefer_factor = "<kind>"` (decision
16): optional string, exact kind name, startup-refused when unknown,
file-only like `timeout_secs` (no flag, no env), default absent.
`[approval].timeout_secs` applies unchanged.

**Operator surface:** `docs/user/yubikey-approval.md` (the runbook: ykman
generation ONCE per key, pcscd + the polkit rule, `enroll` at each seat,
`prefer_factor`, two keys at a seat, one key at many seats, recovery, and
the hard-core-limit-0 warning's remedy: a `<user> hard core 1` line for
proxd's user and the user manager's restart, measured at 7.4,
`results/transcripts/M7.4-core-limit-odin.txt`), beside
`docs/user/touch-id-approval.md`.

## Additivity: the paper walk (re-walked from phase-6's table)

| Seam | Touch ID (shipped) | YubiKey PIV (this phase) | The phone (the live channel, later) |
|---|---|---|---|
| Factor kind | `macos_secure_enclave` | `yubikey_piv`, appended; the tripwire forces the phone copy | `phone_secure_enclave`, appended |
| Policy | `biometry_current_set` | `pin_touch` | the phone's own |
| Registration | `seat_enrolled` | `seat_enrolled` — **a deviation from phase-6's column** (`phone_signed` there); `phone_signed` arrives with fleet scope, additively | the root itself |
| Request | domain-labelled bytes, fresh nonce, P-256 | the same bytes, pre-hashed, to slot 9c; the same verify | the channel's wire; the same semantics |
| Reasons | the four | the same four; six new `factor_failure` STRINGS | the same four plus the transport's |
| Scope (ADR 0034 d6) | endpoint | **endpoint — a deviation from phase-6's column** (fleet there); PIN + touch MAY license fleet scope in the phase that re-presents peer-bound records | any; may CREATE |
| `human_in_loop` semantics | user-verified at the enforcing seat | unchanged | unchanged |
| Audit | the appended fields | the same fields, new values | the same |
| Enrollment | format 1, one file per factor in a directory | format 2 beside it; selection over the set | — |

Nothing needs a changed reason, field, record, format or verdict OUTCOME;
the verdict PATH changes once (selection), which the security review
covers. Phase-6's "an installed record can change meaning" consequence does
NOT fire here (the copy's claims stay true); it fires at fleet scope.

## Milestones and gates

**Branch model** (phase-6's): the coordinator cuts the integration branch
`gortyn/phase-7` from `main` and opens its PR to `main` as a DRAFT at the
first diff; sub-PRs land as MERGE commits (never squash or rebase: records
pin heads); `main` moves ONCE at the close (`0.30.0`); the branch takes
`main` by MERGE (T3, PR #594, merged `409e9003`: it edited `GrantDiff.swift` elsewhere). The bar on a
sub-PR is `scripts/gate.sh fast`, plus `gate.sh win` when a shared file
moves (the Windows lane is the only instrument for a `cfg(unix)` leak from
`approval.rs`'s widened gates). Labels `gortyn/7.x`; evidence
`results/M7.x.jsonl`.

| Milestone | Scope | Size | Gates |
|---|---|---|---|
| **7.0 the spike** | `spikes/piv-approval/` (Rust + shell, throwaway): G1–G11 on mac-dev + odin-dev, the operator present with the two keys; GO / NO-GO | S–M (OP) | `M7.0.jsonl` (clauses 1 + 2); dated amendments here |
| **7.1 vocabulary, INERT** | The appends + the flipped pins; format-2 parse and rejections + the attestation decode (the new `proxenos-piv-attestation` crate) and the read-time re-derivation (decision 18); `Helpers` by kind with `yubikey_piv` resolving to nothing yet; the phone copy + marker + proto comments in ONE PR (after T3) | S–M | P7-1…P7-5; `M7.1.jsonl` (clause 3) |
| **7.2a helper core + prompts** | The crate, the APDU module, `sign`, `enroll`, the deps flagged + `cargo deny`, the CI image; askpass/pinentry discovery, the live-session check and the no-prompt refusal (the real enroll + sign need a PIN through the shipped path, so the prompt is 7.2a's); starts only with G3 passed (else the Linux shape returns to the operator); closes only with G10 passed (else P7-13 + P7-10 wait) | L | P7-6…P7-11, P7-13; `M7.2a.jsonl` (clause 1: the real enroll + sign on odin-dev through askpass) |
| **7.2b banner, Mac mode, packaging** | the `notify-send` banner; the Mac CryptoTokenKit mode + banner (only with G9 passed, else the Mac mode returns to the operator and the Linux side proceeds); the `proxenos-factor-ffi` staticlib in the Mac helper (Q17); the macOS signing-files enforcer over the attestation crate, the FFI crate, the helper build script and the Swift wrapper's own file `FactorFFI.swift` (the iOS `SIGNING_FILES` pattern, hand-run with the base ref as arg 1; CI runs only its mutation twin; ruled 2026-10-13); the Linux bundle + selfhost shipping; the Linux banner's clause-1 evidence waits on G10 | M | P7-12, P7-14, P7-15; `M7.2b.jsonl` |
| **7.3 live (DARK until the review)** | kind → helper in the ask; `log_startup` on `unix`; `[approval].prefer_factor`; the ordered fallback inside one deadline / one permit; fake-helper tests for two kinds and both orderings | M | P7-16…P7-19; `M7.3.jsonl` (clause 3) |
| **Security review** | Code-complete, Fable, over 7.1–7.3; findings dispositioned; fix commits | — | the ship gate |
| **7.4 docs** | The ADR 0034 amendment; the invariants delta (the `unsafe` allow-list amendment included — on `gortyn/phase-7` BEFORE the phase-close PR to `main` merges, ruled 2026-10-13); the runbook; `changelog.d` fragments | S | P7-20…P7-22 |
| **7.5 legs + close** | L1 odin-dev (desktop, seven arms), L2 mac-dev; `M7.5.jsonl`; `0.30.0`; `tools/release/verify-close.sh 0.30.0` | M (OP) | P7-23…P7-25 |

Integration touch points: 7.1 and 7.3 meet in `ask.rs` (7.1 adds nothing
there; 7.3 owns it); 7.2a and 7.2b meet in the crate (7.2b extends 7.2a's
binary: 7.2b opens with P7-14, the Mac mode, and lands P7-12 and P7-15
only after 7.2a's crate is on the integration branch); 7.1's phone commit and T3 meet in `GrantDiff.swift` (T3 is on
`main` already); 7.2a's CI-image change and T9 CI-hygiene meet in
`.github/workflows/` (T9 first, then merge from `main`).

### 7.0 — the spike gates

Harness in `spikes/piv-approval/` (throwaway; the APDU module is promoted
on GO). Measured on **mac-dev** (Mac17,7, macOS 27.0) and **odin-dev** (the
Linux dogfood seat: a desktop session at its KVM, otherwise reached over
SSH) with the operator present. Keys: a DEDICATED
full-size USB-A 5-series key for every destructive arm, afterwards
odin-dev's resident key (YubiKey 5 NFC, firmware 5.8.0, serial 39070350),
and the operator's keyring key for mac-dev (YubiKey 5C NFC, firmware
5.7.1, serial 31781758; it travels with the laptop, so "with me / not with
me" IS L2's plugged/unplugged pair, and a demo away from the desk works)
(`ykman piv info`, 2026-10-12, both keys: no slot populated, so 9c is
free; PIN 3/3 and PUK 3/3; PIN, PUK and management key all factory
defaults; management key AES192, the 5.7+ default; no CHUID). The PIV
applet on the keyring key is untouched, so its other identities are not in
PIV and the spike cannot reach them. The dock nano and the backup key stay
out of the phase (never enrolled, never VERIFYed; the dock nano's mere
presence is G6's foreign-token arm, nothing more). `ykman` is installed on mac-dev (brew, 2026-10-12) and
on odin-dev (Aurora DX ships `yubikey-manager` 5.9.2 with pcsc-lite, the
CCID driver and `pcscd.socket` enabled; verified 2026-10-12).

**Every automated touch of a token is pinned to a serial.** The spike
harness, the 7.2a real enroll, and the live suite take the serial as a
required argument (`--serial <n>` / `PROXENOS_PIV_SERIAL`) and refuse to
start without one; a reader holding a different serial is never selected,
never VERIFYed, never reset. The destructive arms name 39070350 and no
other serial, as a literal in the harness. The reason is concrete: the
operator's dock carries a personal nano key, and the dock may be plugged
into odin, so "the first PIV token found" would pick the wrong key.

**odin-dev's key is a test fixture, not a seat's factor.** odin is not a
CI runner and the operator is not always there to touch: the key serves
the 7.0 Linux arms, 7.2a's real enroll + sign, 7.5 L1, and afterwards a
panoptest suite `piv-live` (its own gate `piv-live`, never a member of
`verify`/`integrity-*`), invoked BY HAND when someone is at the box to
touch. The suite reports `instrument_error` when serial 39070350 is not
present, never a pass; no scheduled or CI invocation exists. The factor
STAYS enrolled after L1 (operator ruling 2026-10-12): at `off`, odin's
posture today, an enrollment file is inert, and `piv-live` and a demo at
the console or over the KVM need no re-enroll. odin's posture after L1 is
the operator's call; at `on` with nobody at the box but a desktop session
logged in, a human-in-loop key times out (`approval_timeout`, after the
deadline; the use is SPENT, since the prompt opened after `ready`, so an
unattended seat drains a finite allowance one ask at a time) instead of
being refused as unaskable; with the key unplugged, or the session logged
out, it refuses at readiness (`token_absent` / `pin_required`) with
nothing spent. So after L1 the operator does one of three things before
leaving odin at `on`: back to `off`, log the desktop session out, or
unplug the key — each makes an unattended ask refuse before `ready`
rather than spend; the L1 kickoff's close step says which was done. Standing-covered keys are unaffected
either way.

- **G1 — no wire change.** A slot-9c P-256 key signs the pre-hashed
  request; DER → r‖s; `FactorPublicKey::verify` accepts. Decides decision 1
  (NO-GO on failure: the vocabulary is wrong).
- **G2 — the touch window.** The YubiKey's touch window (~15 s, H; measured
  14.5 s, 2026-10-13) against
  the {15, 30, 60, 90} deadline: what GENERAL AUTHENTICATE returns when
  the touch times out; re-issuing it (under PIN ALWAYS, does a re-issue
  need a new VERIFY, and on macOS a new dialog?); the card's state after an
  abandoned ask (busy? a card-level reconnect needed? — never a PIV applet
  reset: `ykman piv reset` is not a spike arm). Decides the sign loop and
  the 15 s option's headroom.
- **G3 — pcscd from a `systemctl --user` proxd** on odin-dev with only SSH:
  pcscd present/absent, the polkit rule text, `token_busy` with scdaemon
  holding the card. PASS = from that user service's environment, odin
  reached over SSH only, the spike connects to pcscd, finds the reader
  holding 39070350 and SELECTs the PIV applet with the polkit rule text
  recorded, AND `token_busy` reproduces with scdaemon holding the card;
  anything less is a G3 failure. Decides the runbook and
  `smartcard_unavailable`.
- **G4 — macOS coexistence.** CryptoTokenKit's built-in PIV token vs raw
  PC/SC in the same process (does `pivtoken` hold the card; does it release
  it; is `com.apple.security.smartcard` needed). PASS = in one process,
  while a CryptoTokenKit key for slot 9c is held, a shared-mode PC/SC
  connect + SELECT PIV + GET SERIAL succeeds (the card is released) → raw
  APDUs beside CryptoTokenKit are allowed (Q1-b's condition; the Mac
  `enroll` then runs Linux's GET METADATA / GET SERIAL cross-check by
  default — 7.2b's kickoff-level choice, decision 18);
  else the `ykman` attestation input stays, the Mac helper never opens the
  card raw, and the cross-check is Linux-only. Decides Mac enroll's shape
  (decision 3's attestation input).
- **G5 — attestation + metadata on the operator's firmware.** GET METADATA
  reads the policies and public key; F9 attests a generated key and is
  absent for an imported one (the import arm writes a slot, so it runs on
  39070350 only); the serial reads; the three attestation extensions
  (serial, firmware, PIN + touch policy) decode on fw 5.7.1 and 5.8.0 and
  agree with GET METADATA / GET SERIAL (decision 18; a disagreement on a
  genuine key is a G5 failure). Decides format 2's required fields and the
  firmware floor (NO-GO on failure).
- **G6 — two keys at one seat, one key at two seats.** File-name order
  within the kind; the row names the one that answered `ready`; the first
  key absent → the second answers, nothing spent. The second key at odin
  is the operator's keyring key, its slot generated ONCE by the operator
  with `ykman` before G5/G6; the spike's enrollment READ runs at mac-dev
  and at odin against that one slot: the same public key in two seats'
  files (decision 17), each seat approving only its own asks. (The real
  Mac enroll is 7.2b's; the spike only reads.) Plus the foreign-token arm, on odin with the operator's
  dock plugged in: a PIV token whose serial matches NO enrollment file is
  skipped at readiness (it is `token_absent` for the enrolled serial, not
  a candidate), never selected, never VERIFYed, so a wrong-key PIN prompt
  cannot happen and a foreign key's retries are never spent.
- **G7 — readiness latency.** pcscd connect → metadata → `ready`, and
  spawn → PIN → touch → signature → verify; N, p50, p95.
- **G8 — high-S.** Whether today's verify accepts a high-S signature;
  whether the YubiKey ever emits one. Decides the pinned test's arms.
- **G9 — macOS.** The CryptoTokenKit PIN dialog from a LaunchAgent-spawned
  helper with the built-in display off (which display; focus); PIN per
  OPERATION or per INSERTION under PIN ALWAYS (decision 7); retries
  readable before `ready`; a cancelled dialog's error (→ `approval_declined`
  or `_failed`); a WRONG PIN at the dialog (does the dialog re-ask inside
  itself to the retry limit, or raise an error at once — and which, so the
  post-`ready` `pin_wrong` / `pin_blocked` mapping is measured, not
  assumed); a touch-window expiry inside `SecKeyCreateSignature` (the
  error raised, and whether a second call re-signs from a cached PIN
  without a new dialog — decision 6's one-dialog rule); the banner from a
  bare binary (decision 9). NO-GO on the
  dialog never appearing → the Mac mode returns to the operator with raw
  PC/SC beside it.
- **G10 — Linux desktop, and the live-session check.** askpass discovery
  order (`ssh-askpass`, `ksshaskpass`, the GNOME prompter; then
  `pinentry-gnome3` / `-qt`) and `notify-send` from a `systemctl --user`
  proxd on odin's GUI session; which prompter shows a 2,048-byte line in
  full (`maxSheetBytes`). AND what logind reports to that user service
  (`loginctl list-sessions` / `show-session` for the uid: `Type`,
  `Remote`, `State`, `LockedHint`, `Leader` and its owner), what
  `systemctl --user show-environment` carries (`DISPLAY`,
  `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`, `DBUS_SESSION_BUS_ADDRESS`) versus
  what the user service inherited, what `/run/user/<uid>` holds (how many
  `wayland-*` sockets, which connect), and whether the socket each
  resolution step names connects, measured in FIVE states — (1) logged in
  and unlocked; (2) locked; (3) logged out; (4) the lingering user service
  before any login; (5) logout → re-login with the service left running
  (the stale-socket case) — each read twice, with and without an SSH
  session of the same uid open (ten readings), PLUS a two-session reading
  — a SECOND logind graphical login for the same uid (switch-user or a
  second seat; a nested compositor creates no logind session and does
  not count), with `loginctl` showing one `active` and one `online` — to
  prove the one-session rule refuses; that reading NOT refusing is a G10
  failure. The check in decision 6 is pinned
  to these readings, not assumed; a state logind cannot distinguish, or
  neither resolution step yielding a live socket in state (1), or the
  two-session reading not refusing,
  returns the check's shape to the operator: a G10 failure HOLDS P7-13
  and P7-10 (the real enroll + sign needs the check), so 7.2a's close and
  `M7.2a` wait, and HOLDS `M7.2b`'s banner arm (P7-12 posts on the address
  the same resolution finds; the code may proceed, its clause-1 evidence
  waits); P7-6…P7-9, P7-11, P7-14 and P7-15 proceed; the vocabulary is
  untouched.
- **G11 — Windows KSP** (Q4): `NCryptSignHash` ECDSA_P256 over
  a caller digest through the Microsoft Smart Card KSP; the successor
  phase, on mjolnir.

**GO** (the appends) = G1 and G5 pass → 7.1 appends. **NO-GO** on G1 or
G5 → STOP, the vocabulary returns to the operator. G3 and G9 gate their
PLATFORM legs, not the vocabulary, so a one-platform finding never blocks
the other platform's work (operator ruling 2026-10-12, for parallelism):
G3 failing returns the Linux shape (pcscd from a user service, the polkit
rule) to the operator before 7.2a; G9 failing returns the Mac mode to the
operator before 7.2b; G10 failing (logind cannot distinguish the five
states, or no resolution step finds the display) holds 7.2a's P7-13 AND
P7-10, so 7.2a cannot close until the operator re-rules the check, and
holds `M7.2b`'s banner evidence (P7-12 uses the same resolution); the
other items of both proceed.
G2/G6/G7/G8 calibrate, they do not gate.

*Close texts (2026-10-13, gortyn/7.0 — the spike, measured on mac-dev, odin-dev and mjolnir
with the operator present; the harness `spikes/piv-approval/` at `a1c449a3` (#621, CI run
38468255628), G11's first run at `51c2d375` and its re-run on the review-fixed script; the
fixture 39070350 (YubiKey 5 NFC, fw 5.8.0) for every signature and every write, the operator's keyring key 31781758 (5C NFC, fw 5.7.1) read-only
after the operator's own `generate`; the record `results/M7.0.jsonl`, the raw runs
`results/transcripts/M7.0-*`):*

- **G1 — a slot-9c P-256 signature over SHA-256 of the exact request verifies with today's
  `FactorPublicKey::verify`** The harness built the request with `ApprovalRequest::ssh_sign`
  from `proxenos-grants` (the nonce `00..1f`, an ssh-ed25519 key blob, data, flags 0, a grant
  and a sandbox id), VERIFYed the PIN and sent GENERAL AUTHENTICATE (`00 87 11 9C`, `7C 24 82
  00 81 20 <digest>`) over the request's SHA-256; the DER signature, as raw r‖s normalized to
  low-S, verified `true`. The vector — request, public key, DER, r‖s — is 7.1's. No wire
  change: decision 1 stands. Transcript `M7.0-g1-vector.txt`.
- **G2 — the touch window is 14.5 s, a re-issue needs no new VERIFY, and an abandoned ask holds
  the card for the rest of its window** A withheld touch ends GENERAL AUTHENTICATE with SW
  `6982` after 14.46–14.49 s (N 20: p50 14,464 ms, p95 14,489 ms), not ~15 s. The PIN
  verification survives a `6982`: GA re-issued with no VERIFY blinked again and signed on a
  touch (Q1). The harness's re-VERIFY + re-issue loop checked its deadline only before each
  GA, so every run overran it by most of a window: the 15 / 30 / 60 / 90 s runs ended at
  29.0 / 43.4 / 72.4 / 101.4 s after 2 / 3 / 5 / 7 GAs, of which 1 / 2 / 4 / 6 finished
  inside the deadline (every re-VERIFY `9000`, retries 3/3 after); nothing outside the
  harness's loop enforced its deadline. So the 15 s option holds ONE touch window and no
  re-issue. In the product the runner kills the helper at the deadline (the sign loop runs
  "until a signature, the deadline or the kill"; gortyn/6's runner), so the ask ends on time,
  but a GA killed mid-window leaves the card busy for the rest of it: the next ask's connect
  waits up to ~14.5 s (11.5 s measured, below). A re-issue the deadline cannot cover costs
  the NEXT ask that wait; whether 7.2a's loop starts one is 7.2a's. The deadline also covers
  the PIN: on macOS the PIN dialog stayed open 4.9–10.8 s for a correct entry (N 7) and a
  whole ask took 7.0–13.1 s (N 5; G4's and G9's macOS asks), leaving a typed PIN a few
  seconds at 15 s (a typed PIN at a Linux askpass is unmeasured; G7's Linux runs read the
  fixture's PIN from a file). An expiry leaves the card free (the same connection and a fresh
  one answer at once); a helper SIGKILLed mid-GA leaves the card waiting out its window — the
  key keeps blinking — and the next `SCardConnect` blocked 11.5 s, then worked, with no reset
  and no reconnect, on macOS and on odin's pcscd alike. Transcripts
  `M7.0-g2-touch-window.txt`; the PIN figures `M7.0-g4-coexist.txt`, `M7.0-g9-ctk.txt`.
- **G3 — a `systemctl --user` proxd reaches pcscd and the card over SSH only, and scdaemon
  makes it `token_busy`** On odin (Aurora 44), from a `systemd-run --user` unit and from the
  SSH session, `piv-spike` connected, found the reader holding 39070350 and SELECTed PIV in
  every state: logged in, locked, logged out, and after a reboot before any login with no SSH
  session at all. pcsc-lite's own policy allows only active local sessions; Aurora's image
  adds `/usr/share/polkit-1/rules.d/99-pcscd.rules`, which grants both actions to `wheel`, and
  the operator's uid is in `wheel` — the rule text is that file's (recorded in the
  transcript). A seat whose image ships no such grant — pcsc-lite's own policy alone — is
  UNMEASURED: whether a user service is refused there, and the runbook's one-user rule that
  would admit it, have no seat in 7.2a (odin runs Aurora), so who measures them goes back to
  the operator before 7.2a. With scdaemon
  holding the card (`gpg --card-status`), the connect failed `SharingViolation`
  (`0x8010000b`) → `token_busy` before `ready`, and worked again once scdaemon was killed.
  No box change: the harness built against `libpcsclite.so.1` with no `-devel` package.
  Transcript `M7.0-g3-pcscd-odin.txt`.
- **G4 — raw PC/SC works beside CryptoTokenKit, but never during a CTK signature** In one
  process holding the CTK key reference for 9c, a shared-mode connect + SELECT PIV + GET
  SERIAL + GET METADATA 80 succeed (connect 2 ms idle and 2 ms right after a CTK signature,
  probe 19 / 18 ms; the next CTK signature is normal). During a CTK signature the card is
  CTK's: the connect blocked for the whole PIN dialog (15.8 s), then the card reported
  `SCARD_W_RESET_CARD` and CTK raised a SECOND PIN dialog. `PCSC.framework` needs no
  entitlement;
  `TKSmartCardSlotManager.default` is nil without `com.apple.security.smartcard` and works
  with it (ad-hoc). Q1-b's condition holds with that rule: the Mac `enroll`'s GET METADATA /
  GET SERIAL cross-check and a pre-`ready` retry read run before or after the signature,
  never during it. CTK names the token by the CHUID's GUID (`ykman` writes one), not the
  serial. Transcript `M7.0-g4-coexist.txt`.
- **G5 — the attestation and the APDUs agree on both firmwares, and an imported key has no
  attestation** On fw 5.8.0 (39070350) and 5.7.1 (31781758), GET METADATA reads the
  algorithm (`11`), the policies (PIN `03`, touch `02`), the origin and the public key; ATTEST
  9c returns a leaf (162 ms on 5.8.0, 333 ms on 5.7.1) whose subject CN is "YubiKey PIV
  Attestation 9c" and whose `.3.7` (a DER INTEGER), `.3.3` (`050800` / `050701`) and `.3.8`
  (`0302`) equal GET SERIAL, GET VERSION and GET METADATA, and whose public key is the
  slot's (every check true, both keys). The import arm (39070350 only): an imported key
  reads origin `2` and ATTEST answers `6a80` with no certificate; regenerated, the slot
  attests again. Q4: f9's certificate (GET
  DATA `5FFF01`, byte-identical to `ykman piv certificates export f9`) IS the leaf's issuer on
  both, and the leaf verifies under it (RSA-2048); f9 carries no `.3.8`; f9's own issuer
  differs by firmware — "Yubico PIV Attestation B2 1" (5.8.0), "Yubico PIV Root CA Serial
  263751" (5.7.1) — which `future/0242`'s chain verification will meet. Each ATTEST mints a
  fresh leaf. The DERs are 7.1's decode vectors. Transcript `M7.0-g5-attestation.txt`.
- **G6 — file-name order picks the key, an absent first key falls through before `ready`, one
  key enrolls at two seats, and a foreign key is never chosen** On odin, with both keys
  plugged, `yubikey_piv-31781758-9c.json` sorted first and its key answered `ready`; with it
  unplugged, its try failed `token_absent` before `ready` (nothing spent) and 39070350
  answered and signed. 31781758's slot, read at mac-dev and at odin, gave the same public key
  and fingerprint in both files (decision 17). The operator's dock nano (27418629), plugged in
  beside the fixture, got SELECT PIV + GET SERIAL from each helper that scanned the readers
  and nothing else: never chosen, never VERIFYed, its retries 3/3 before and after.
  Regenerating 39070350's 9c made the earlier file's readiness answer `key_invalidated` before
  `ready`. Transcripts `M7.0-g6-selection-odin.txt`, `M7.0-g5-attestation.txt`.
- **G7 — readiness costs single-digit milliseconds warm and about 178 ms from a cold
  pcscd** From a user unit on odin, spawn → `ready` (connect, SELECT, GET SERIAL, GET METADATA
  9c + 80): warm p50 7 / p95 8 ms (N 20, and N 50 in the touched run); after a 70 s idle, when
  pcscd's `--auto-exit` has stopped it, p50 178 / p95 214 ms (N 10). Spawn →
  PIN → touch → signature → verify, the operator touching: request → answer p50 1.33 s / p95
  2.17 s (N 50), VERIFY 9.1 ms. On mac-dev (macOS PC/SC, a supplementary run at `ecff42de`):
  spawn → `ready` p50 21 / p95 29 ms (N 39). Transcripts `M7.0-g7g8-odin.txt`,
  `M7.0-g8-highs-mac.txt`.
- **G8 — the YubiKey emits high-S signatures and today's verify accepts them** The token's raw
  signature was high-S in 24 of 50 on odin and 21 of 37 on mac-dev (the helper normalized;
  all verified), and `FactorPublicKey::verify` returned `true` for the n − s twin of both G1
  signatures: the helper's normalization is what keeps a row's signature canonical, and the
  pinned test takes both arms (decision 1). Transcripts `M7.0-g7g8-odin.txt`,
  `M7.0-g8-highs-mac.txt`.
- **G9 — macOS shows its PIN dialog to a LaunchAgent-spawned helper, asks per operation,
  re-asks in place, and can block the PIN inside one call** From the spike's own
  `ProcessType=Background` LaunchAgent, the helper's `SecKeyCreateSignature` raised
  CryptoTokenKit's PIN dialog (`coreautha`, 260 × 301) on the MAIN display with focus
  (`coreautha` frontmost ~30–60 ms before each dialog appeared, the terminal again as it
  closed), the built-in panel off, two externals. Two calls in one process raised
  two dialogs: the PIN is per OPERATION, never cached for the insertion (Q2, decision 7). A
  withheld touch fails the call with CryptoTokenKit −3 ("SmartCard returned error 6982") and
  a second call raises a NEW dialog: no silent re-sign. Cancel: LocalAuthentication −2. A
  wrong PIN: the dialog shakes and re-asks in place ("2 tries left", "1 try left"); three
  wrong entries inside ONE call blocked the PIN (CryptoTokenKit −5, "PIN verification failed,
  PIN blocked"; the dialog closed with no message). Both of ruling 5's triggers fired, so
  7.2b's kickoff puts (a) vs (b) to the operator with these readings. The banner:
  `UNUserNotificationCenter` aborts a bare binary ("bundleProxyForCurrentProcess is nil");
  `osascript` posts it, titled "Proxenos" under Script Editor's icon, a ~170-byte line in
  full (a 2,048-byte line on macOS is unmeasured; decision 9). macOS's SmartCard Pairing
  agent asked for notification permission once a 9c certificate appeared (answered Don't
  Allow); no pairing offer was observed. Transcript `M7.0-g9-ctk.txt`.
- **G10 — logind tells the five states apart, the user manager's names reach the live
  display, and the one-session rule refuses where the user is not at the desktop** On odin
  (KDE Plasma 6, Wayland, Plasma Login Manager), read with and without an SSH session of the
  uid across a reboot: logged in → step 1 `READY` (`DISPLAY=:0`, `wayland-0`, the socket
  connects); locked → `session_locked`; logged out and the lingering service before any login
  → `pin_required`; logout → re-login with proxd left running → step 1 `READY` on the new
  session. The user manager imports the names at login and drops them at logout; proxd,
  started before any login, never carries them. When the manager's names were cleared under a
  live session, step 2 found the one live `wayland-0`. A second graphical session of the same
  uid could not be created (Switch User re-attaches; a second Plasma hangs on the shared user
  manager); the nearest state — the desktop `online`, a tty `active` — refused `pin_required`;
  the operator accepted G10 on these readings (2026-10-13), so P7-13 and P7-10 proceed. The
  prompts, from a user unit with step 1's names and a 2,048-byte line: ksshaskpass and
  gnome-ssh-askpass (`ssh-askpass`) show it in full; pinentry-qt refuses it before any
  window ("Line passed to IPC too long") and exits 0 (decision 6's amendment, P7-11);
  `notify-send` posts it. Transcript
  `M7.0-g10-session-odin.txt`.
- **G11 — under the inbox Windows PIV minidriver the Smart Card KSP lists no key for the
  YubiKey, so `NCryptSignHash` is never reached** On mjolnir (Windows 11 Pro 10.0.26300), the
  card binds the inbox "Identity Device (NIST SP 800-73 [PIV])" minidriver. The first run's
  script was defective (the #621 review): its no-scope arm passed "" — PowerShell passes
  `$null` to a `string` parameter as "", `NTE_INVALID_PARAMETER` — and its reader scope was a
  hard-coded name. The fixed `g11.ps1` (NULL through an `IntPtr` overload, the readers from
  `SCardListReaders`) re-ran the same evening with the operator present: from the console
  session (a scheduled task with an interactive logon) and over SSH, the KSP lists no key with
  no scope and under the card's reader (`NTE_NO_MORE_ITEMS`), and from the console `certutil
  -scinfo` reports "Missing stored keyset" for the Base CSP and the KSP (`NTE_BAD_KEYSET`), as
  in the first run. Over SSH certutil cannot reach the Smart Card Resource Manager
  (`ERROR_ACCESS_DENIED`). No key, so the sign arm never ran. Yubico's minidriver (a box
  change) is the successor phase's, by the operator's ruling the same day (decision 13).
  Transcript `M7.0-g11-windows.txt`.

*The verdict: GO — G1 passes on fw 5.8.0 (39070350; the operator's 5.7.1 key is never signed
with) and G5 on both firmwares; 7.1 appends. G3 passes on odin's Aurora image (its `wheel`
grant; a stock image is unmeasured and its owner goes back to the operator), so 7.2a may
start; G9's dialog appears (the Mac mode proceeds, with ruling 5's (a)-vs-(b) back to the
operator at 7.2b), G10 passes by the operator's ruling (P7-13 and P7-10 proceed). What the
measurements change in the decisions is their dated 7.0 amendments above.*

### Numbered normative items

Each closes with a per-item close-text line (what shipped, the deviation,
the pinning test proved to discriminate). Numbering follows the milestones,
with one exception: P7-13 moved to 7.2a on 2026-10-12 and keeps its number.

**7.1 — vocabulary, INERT**
- **P7-1 The appends.** `yubikey_piv`, `pin_touch`, the six failures;
  `FactorKind::policy`; the append pin extended; the two inverted pins
  flipped. Discriminates: a build with any value missing or renamed fails
  the append pin; `from_str_exact("yubikey_piv")` is `Some`;
  `FactorFailure::from_helper` parses each of the six (`helper_may_report`,
  `approval.rs:213-215`, admits every value but `signature_invalid`, so no
  code change — the pin proves the runner maps a real `failed pin_wrong` to
  its own string, never to `helper_unavailable`).
- **P7-2 Format 2.** The parse reads `format` FIRST, then the per-format
  struct (`deny_unknown_fields` on each), the kind-named object,
  `BadToken` and `KindDataMismatch`, format 1's Mac-only fields still
  required; the attestation decode (decision 18) re-derives the public
  key, slot, serial, firmware and policy from the DER on every read and
  refuses a file whose fields, name or policy disagree (a forged-extension
  arm per value over recorded G5 vectors, plus a "`public_key_sec1_hex` ≠
  the attestation's key" arm — a genuine attestation for key A beside an
  imported key B must reject — and ONE discriminating READ-TIME test per
  predicate arm (a genuine old-firmware attestation; a genuine 9a
  attestation in a `…-9a.json` file with 9a JSON — the name check passes,
  only the slot arm refuses) plus one for the decode's policy refusal at
  read, each refused `attestation_refused`, D1 / #7); a format-2 file with a format-1 blob rejects `Malformed` (the
  V2 struct is `deny_unknown_fields` and `blob_hex` is unknown to it — so
  the flipped pin's "V1 body with `format: 2`" row,
  `enrollment_tests.rs:218-222`, `UnknownFormat` today, expects
  `Malformed`); a format-3 file rejects `UnknownFormat`, not `Malformed`. Table +
  proptest twins over the field matrix.
- **P7-3 `Helpers` by kind.** `resolve_helpers()` beside proxd; `enrolled()`
  drops a kind with no helper; `log_startup` names each on macOS (its
  `unix` widening is P7-18's). On Linux, with no
  `proxenos-factor` beside proxd, a format-2 file asks nothing
  (`prompt_unavailable`, as today).
- **P7-4 The phone copy.** The ruled string + the marker in one commit with
  P7-1 (the tripwire discriminates: the kind without the marker fails);
  check 3's FAIL line in the body; `GrantRenderingTests`; the proto
  comments.
- **P7-5 Inertness.** With no helper resolved for `yubikey_piv`, every
  existing phase-6 pin passes unchanged (the fake-helper suite runs green
  with a format-2 file present in the directory).

*Close texts (2026-10-13, gortyn/7.1 — the vocabulary, inert; built on mac-dev with the
operator present, sub-PR #631 into `gortyn/phase-7`; the code head `ab2e3caf` (CI run
38513486141), the `integrity-file` gate and the seven hand-splices on it; the record
`results/M7.1.jsonl`):*

- **P7-1 — The appends** `yubikey_piv` (`FACTOR_KINDS` 1 → 2) and `pin_touch` (1 → 2),
  `yubikey_piv → pin_touch`; `token_absent`, `token_busy`, `smartcard_unavailable`,
  `pin_required`, `pin_wrong`, `pin_blocked` appended after `signature_invalid` (8 → 14),
  confirmed in session ("Good with Q-A"); the proto comments list them (no field, no tag).
  The append pin grows; the inverted pin flips (`yubikey_piv` and `pin_touch` parse; a
  near-miss does not); `from_helper` maps each of the six by the exact string a helper
  writes. A format-1 file naming any kind but Touch ID's is `kind_data_mismatch` (the first
  appended rejection; the plan's Q-C). Deviation: none. Discriminates: s1, `PinBlocked`
  dropped from the order, turns `the_factor_vocabularies_are_append_only` red
  (`20261014-045415Z-32207-000000`); s2, `helper_may_report` refusing `pin_wrong`, turns
  `the_helper_may_report_every_failure_but_signature_invalid` red
  (`20261014-045437Z-33888-000000`). The G1 vector pins decision 1's "no wire change":
  `a_yubikey_piv_signature_over_the_request_verifies_in_both_s_forms`.
- **P7-2 — Format 2 and the attestation decode** The crate `proxenos-piv-attestation`: ONE
  `decode` over RustCrypto `x509-cert` 0.3 (ruled 2026-10-13 over the planned
  `x509-parser`: three crates into the default proxd instead of 13), refusing a policy
  other than PIN and touch both ALWAYS, and the two-arm `check` (firmware ≥ 5.3, slot 9c;
  D1). Format 2 is read by its format first, then its own strict struct; every read
  re-derives the key, serial, slot and firmware from the leaf — `kind_data_mismatch` for the
  key or firmware, `bad_token` for the serial or slot in the JSON or the file name, then
  `attestation_refused` (#7). Pinned by the G5 leaves of both firmwares, same-length forged
  splices, all 65,536 policy pairs, a 39-row table, D1's three read-time arms (a 5.2.0 leaf;
  a 9a leaf in a `…-9a.json` file with 9a JSON; touch CACHED) with 5.3.0 admitted, and a
  precedence proptest. Deviations: the probe reads one field; no `kind_data_mismatch`
  policy arm (Q-D); the decode's policy refusal precedes the agreement checks, by D1's
  design (documented); the precedence proptest lives in `src/`, proxd being a binary crate
  (F4, ruled "Not changed"). Q2: about 1.4 µs per decode, no cache. Discriminates: s3, the
  decode and agreement skipped on read, turns the format-2 table
  (`format_2_refuses_every_malformed_or_disagreeing_field`) and the D1 test
  (`the_read_refuses_an_agreeing_file_whose_attestation_is_refused`) red
  (`20261014-045500Z-35048-000000`); s4, `check`'s firmware arm off, turns the crate's
  `a_spliced_firmware_decodes_and_the_predicate_refuses_below_5_3` and the D1 test red
  (`20261014-045515Z-36023-000000`); the
  `integrity-file` sweep of the decode: 52 mutants, 40 caught, 12 unviable, 0 missed
  (`20261014-045103Z-9282-000000`; the sweep on `bba18c79` found two survivors, killed in
  `ab2e3caf`).
- **P7-3 — Helpers by kind** `Helpers { by_kind }`, resolved ONCE beside proxd
  (`resolve_helpers`); `helper_file_name_on(kind, platform)` holds the map for every
  platform; `enrolled()` pairs each factor with its kind's helper and drops one without;
  the macOS startup line names each helper by kind. Deviation, ruled in session (the plan's
  Q-B): the map is STAGED — `yubikey_piv` resolves on no platform; 7.2a adds Linux's helper
  with its binary and 7.2b macOS's when the Swift helper reads format 2. No existence check,
  so a mapped helper missing from disk stays `helper_unavailable` (phase-6's Q10).
  Discriminates: s6, `yubikey_piv` mapped on macOS, turns
  `the_helper_map_is_staged_by_kind` red (`20261014-045546Z-38063-000000`); s7, the kind
  filter removed, turns `only_a_token_file_asks_nothing_like_a_seat_with_no_helper` red
  (`20261014-045600Z-38757-000000`).
- **P7-4 — The phone copy** The allowance card names NO factor (ruled 2026-10-13, "Yes,
  let's go generic"; the wording "Good with your copy for 631"): "An allowance: each use
  needs a user-verified human approval at this seat, by any factor enrolled there, asked
  only for sandboxes the owner allowed to ask…". `// FACTOR-COPY-REVIEWED: yubikey_piv`
  landed with the kind; it now means REVIEWED — is the kind a user-verified human approval
  at the seat? `GrantRenderingTests` and the render fixture pin the string; check 3 reads
  FAIL on each `GrantDiff.swift` commit, with the line in its body; the simulator suite ran
  183 passed, 0 skipped. Deviation: the PRD's framing named the YubiKey; two interim
  wordings were superseded, because the verifier accepts any enrolled kind and a named one
  would turn false for records already signed. Discriminates: s5, the marker removed, turns
  `every_factor_kind_has_a_reviewed_phone_copy_marker` red
  (`20261014-045530Z-36802-000000`).
- **P7-5 — Inertness** No helper resolves for `yubikey_piv` on any platform; the
  phase-6 suites pass unchanged in their assertions (four test constructions spell `None`
  as `Helpers::default()`), the workspace at 3,009 passed (`20261014-045104Z-9282-000002`);
  on the fake-helper rig a valid format-2 file beside Touch ID changes nothing, and a seat
  whose only enrollment is a format-2 file asks nothing, its decision and rows equal to a
  no-helper seat's. Deviation: none. Discriminates: s7 above (the filter is what keeps the
  token file from asking); s6 (the staged table).

**7.2a — helper core**
- **P7-6 The crate.** `proxenos-factor`, no `unsafe`, `pcsc` + `pcsc-sys`
  flagged and under `cargo deny`; `libpcsclite-dev` on the CI images; the
  Windows lane compiles the workspace with the crate `cfg`-ed to Linux.
- **P7-7 `sign`.** The readiness order (§The normative surface's checks
  1–6, each to its failure string; the prompt-program check is P7-11's
  and the live-session check 7 is P7-13's, both 7.2a items since
  2026-10-12 — a G10 re-ruling lands on P7-13, and on P7-12's banner
  evidence, nowhere else), `ready`, the
  request + sheet on stdin, one PIN entry and one VERIFY from it (a wrong
  PIN ends the ask `pin_wrong`, no re-prompt — Q15; re-VERIFIED from the
  retained PIN inside the sign loop if G2 requires it, never a second
  prompt), the sign loop, DER → low-S r‖s, `ok <128 hex>`; every exit one
  line. Tests
  replay recorded APDU exchanges for each failure.
- **P7-8 `enroll`.** The refusals — decision 18's ONE refusal predicate
  and the decode's own policy refusal (the arm set as ruled there; never
  listed independently here), plus the `enroll`-only arms (an imported
  key, a duplicate slot unless `--replace`, a serial ≠ `--serial`) — the
  attestation read and its cross-check against GET METADATA / GET SERIAL
  (decision 18), the one proving signature, the 0600 write with the name
  derived from serial + slot.
- **P7-9 The APDU module.** SELECT, VERIFY, GENERAL AUTHENTICATE, GET DATA,
  GET METADATA, ATTEST, serial; pure functions over bytes; recorded
  vectors from the spike.
- **P7-10 The real enroll + sign** on odin-dev through askpass at the
  desktop (clause 1, `M7.2a`; needs P7-11 and P7-13).

**7.2a, continued — the prompts** (moved from 7.2b on 2026-10-12: the
real enroll + sign need a PIN through the shipped path)
- **P7-11 askpass / pinentry discovery** in the stated order; the prompt
  text is the sheet line; no program → `pin_required` before `ready`.
  (Measured 2026-10-13, 7.0 G10: pinentry-qt refuses a 2,048-byte line
  before any window and exits 0; the fit is open — decision 6.)
- **P7-13 No prompt in reach.** The live-session check before `ready`:
  a prompt binary PRESENT but no active seat-bound graphical session
  (`Type=x11|wayland`, `Remote=no`) or no display socket →
  `pin_required`; such a session with `LockedHint=yes` →
  `session_locked`; any seat-bound graphical session of the uid other
  than the one `active` one whose `State` is not `closing` (`online`
  counts) → `pin_required` (the one-session rule); nothing spent, the row
  carries it. The display and D-Bus names come from decision 6's two-step
  resolution (user-manager environment → the session's `Display` / the
  `wayland-*` sockets, exactly one live), never from the helper's
  inherited environment. Pinned by a test with the binary on PATH and no
  graphical session (the odin "logged out" arm's shape), one with a
  locked graphical session, BOTH repeated with an SSH session of the same
  uid present (seatless, must not count), one with a second logind graphical
  session of the uid in `State=online` (switch-user; must refuse
  `pin_required`), one where the helper's inherited
  `DISPLAY`/`WAYLAND_DISPLAY` name a dead socket while the resolution
  finds a live one (must pass), one per resolution step with the earlier
  step empty, one with step (1) naming a DEAD socket (must fall through to
  step (2), never refuse — G10's state 5), one with step (1) empty or
  dead and two live `wayland-*` sockets (must refuse `pin_required`), and
  a fake-helper test for the before-`ready` placement.

*Close texts (2026-10-14, gortyn/7.2a — the Linux helper core and its prompts; built
on mac-dev and odin-dev with the operator present, two sub-PRs into `gortyn/phase-7`:
#643 (merged `668106a6`, head `5fa9fa69`) and #647 (code head `b8ee9eb0`, CI run
38647660989 green on every lane, its Windows job re-run after a runner restart); P7-10
at odin's desktop 2026-10-14 14:57–15:49 PDT; the record `results/M7.2a.jsonl`; every
splice below was run, failed and restored):*

- **P7-6 — The crate** `proxenos-factor`: a Linux binary over `pcsc` 2.9 / `pcsc-sys`
  (flagged, MIT, under `cargo deny` in the license job), `#![forbid(unsafe_code)]` (the
  FFI is `pcsc-sys`'s); off Linux `main` refuses in one line and the logic below the
  transport compiles and is tested on every target (the Windows lane and `gate.sh win`).
  Deviation (Q-A, ruled 2026-10-14: "Hosted job is fine assuming it's only going to be
  running the small binary and it takes a few minutes"): `libpcsclite-dev` is on a hosted
  `factor-helper` job of its own, the msrv and toolchain-canary lanes, and not on the
  self-hosted linux lane, which excludes the crate (`PROXENOS_GATE_NO_PCSC=1` names the
  skip in `gate.sh` on a box without pcsc-lite). Discriminates: an `unsafe {}` block
  spliced into `main.rs` is refused by `cargo build -p proxenos-factor`.
- **P7-7 — `sign`** Readiness 1–8 in order, each to its string before `ready`; one PIN
  entry, one VERIFY, a wrong PIN `pin_wrong` with no re-prompt (Q15); the sign loop
  re-issues GENERAL AUTHENTICATE only on `6982` after `TOUCH_WINDOW_FLOOR` (7 s, half
  G2's 14.46 s window); DER → low-S r‖s; one line per exit. G2 showed a re-issued GA
  needs no fresh VERIFY, so the PIN is zeroized as soon as the VERIFY is sent — no
  retained PIN. Deviations, each ruled 2026-10-14: no PC/SC transaction before `ready`
  (a card in another client's transaction delays readiness, measured on odin: connect
  10.0 s, SELECT 6.0 s, no `SharingViolation` — `future/0259`), so steps 5–6 are plain
  commands and every verdict an answer gives is confirmed by one more pass from a fresh
  SELECT, and only SELECT + VERIFY + GA run in one transaction; only `Yubico YubiKey…`
  readers are queried, case-sensitive ("we'll just do yubikeys for now";
  "Exact match" — `future/0258`); a reset before `ready` reads `token_busy`; the factor
  file is opened as proxd's read opens it (one shared 16 KiB cap,
  `proxenos_piv_attestation::MAX_ENROLLMENT_FILE_BYTES`); the helper dies with proxd
  (proxd passes its pid, `PROXENOS_APPROVAL_PARENT_PID`; a parent gone at startup exits
  before any prompt, later it kills its process group, prompt included); after the
  prompt, a reset at the transaction's begin (another client's, while the person typed)
  is reconnected once (`SCardReconnect`) and begun again, the one VERIFY held until then;
  a key of another algorithm in 9c reads `key_invalidated` (#644's delta review, routed
  here); a card removed after `ready` reads `token_absent` (spent, `approval_failed`;
  ruled 2026-10-14, it names the fact — 7.2a's reversible default read
  `helper_unavailable`), as the Mac's retry read already does. Discriminates:
  the VERIFY transaction's SELECT spliced out → `the_g1_vector_signs_end_to_end` red;
  `normalize_s` skipped → `the_high_s_twin_normalizes_to_the_low_s_vector` red; the floor
  test `>=` → `>` → `a_6982_sooner_than_the_floor_ends_the_ask_and_the_floor_itself_re_issues`
  red; the reset arm removed, `6a88` unconfirmed, or the algorithm guard disabled →
  `each_readiness_failure_is_its_string_before_ready` red; the reconnect arm removed →
  `a_reset_during_the_prompt_is_reconnected_once` red; the group kill as SIGCONT →
  `a_killed_proxd_takes_the_helper_and_its_prompt_with_it` red on odin.
  *Amended 2026-10-15 (the code security review, S1 and S2):* the helper hardens itself
  first in every mode, before its arguments are acted on — `RLIMIT_CORE` 0, soft and hard
  (`17412477`), then non-dumpable (`8c7e89f8`, shipped after odin's live sign of
  2026-10-16 03:35Z showed pcscd and polkit admitting a non-dumpable helper on the wheel
  path) — and a hardening failure is `failed helper_unavailable` before `ready`, nothing
  spent (operator ruling 2026-10-15); readiness step 5 also refuses `key_invalidated`
  unless the token reports the key generated on it with PIN ALWAYS + touch ALWAYS
  (`e9fc9831`; the Mac helper's raw read runs the same code). Discriminates:
  `harden_sets_the_core_limit_to_zero_soft_and_hard`, `harden_makes_the_process_not_dumpable`
  (odin) and `harden_is_the_first_thing_the_linux_entry_point_does` (`bd278362`);
  `the_enrolled_key_off_enrolls_rules_is_key_invalidated` and its twin
  `ready_iff_generated_and_always_always` — each red under its splice (the review record's
  §Fixes as landed).
  *Amended 2026-10-16 (the GPT-6 Astra pass, A1; the review record's §Addendum):* the core
  limit is one byte, soft and hard, not zero (0 where the inherited hard limit is already 0,
  below), and the helper writes a zero core-dump filter before it turns non-dumpable
  (`d18f8232`). A prompt program the helper execs is dumpable again after exec and inherits
  both: the kernel aborts a piped core at a one-byte limit before any crash handler runs, and
  (by the kernel's source) writes no file core below a page. The filter goes first because a
  non-dumpable process can no longer write its own (`EACCES`). The abort, the inheritance and
  the `EACCES` were measured on odin, 2026-10-16 09:49:28Z. A failure of any step, the filter
  write included, is `failed helper_unavailable` before `ready` (operator ruling 2026-10-16),
  except the one below. An inherited hard core limit of 0 makes the one-byte limit unsettable
  (`EPERM`); there the helper sets 0, soft and hard, and goes on (operator ruling 2026-10-16,
  `09336ec4`, `bdf84f1b`). A crash handler that honours the limit then stores nothing, and
  one that ignores it (Apport, per its source) may keep the prompt's register notes, never
  its memory; proxd warns at startup or at its first ask, and enroll warns for its own limit
  (`09336ec4`, `760398a3`, `05206074`, `cf779754`, `cd95d0cd`). This covers the prompts the
  helper execs. It does not cover a prompter the helper does not start: pinentry-gnome3 has
  the D-Bus-activated gcr-prompter collect the PIN, and gcr-prompter holds it too
  (`future/0305`). Discriminates:
  `harden_sets_a_one_byte_core_limit_and_clears_the_dump_filter`,
  `harden_refuses_when_the_coredump_filter_write_fails` (the order by every `harden()` test,
  non-root Linux),
  `harden_under_a_hard_core_limit_of_0_sets_0_and_still_clears_the_dump_filter`,
  `the_core_limit_warning_is_due_at_a_hard_limit_of_0_only_where_the_pin_prompt_can_run`,
  `the_startup_warns_on_linux_at_a_hard_core_limit_of_0_only_where_the_pin_prompt_can_run`,
  `after_the_startup_warning_no_ask_warns_at_a_hard_core_limit_of_0`,
  `after_a_silent_startup_the_first_ask_to_find_a_yubikey_warns_once`,
  `an_ask_at_a_nonzero_hard_core_limit_is_silent_and_leaves_the_warning_due`,
  `the_core_limit_falls_back_to_0_only_where_the_hard_limit_reads_0` and
  `the_hard_core_limit_is_read_from_its_own_column` (the fallback only where the hard limit
  reads 0, `bdf84f1b`), `the_enroll_hard_core_limit_0_line_is_the_approved_text`,
  `an_audit_ask_and_an_identities_read_at_a_hard_core_limit_of_0_are_silent`, and CI's
  factor-helper step (the real helper proceeds under a hard core limit of 0 and refuses under
  a seccomp filter) — each red under its splice on odin.
- **P7-8 — `enroll`** `proxenos-factor enroll <dir> --serial <n> [--replace]`, every
  refusal before the PIN: the directory as proxd reads it, the serial-pinned token, GET
  METADATA 9c (P-256, generated, PIN + touch ALWAYS), ATTEST through decision 18's ONE
  decode and refusal predicate, the cross-check against GET METADATA / GET SERIAL, f9
  stored as given, the file absent unless `--replace`, PIN retries left, no leftover
  temporary; then a prompt in reach, ONE PIN, ONE VERIFY, the touch line said after the
  VERIFY with a 30 s budget, one proving signature that must verify under the slot's key,
  and a 0600 `O_CREAT|O_EXCL|O_NOFOLLOW` write, linked (or renamed with `--replace`) into
  `yubikey_piv-<serial>-9c.json`. Deviation: none from the item; the PIN-counter, directory,
  leftover and touch-deadline refusals are added (#647's reviews). Discriminates: the
  imported-origin check removed → `each_refusal_before_the_pin` red; `check_dir` removed →
  `a_directory_proxd_would_not_read_is_refused_first` red; the touch prompt moved before
  the VERIFY → `the_proof_is_one_pin_one_verify_one_signature_under_the_slots_key` red;
  an early temporary → `nothing_is_on_disk_while_the_pin_is_asked` red.
  *Amended 2026-10-15 (the code security review's S1):* `enroll` hardens first too
  (P7-7's amendment); on a hardening failure it prints one line on stderr, writes nothing
  and exits non-zero.
- **P7-9 — The APDU module** SELECT, VERIFY (padded 6–8, any other length unsent),
  GENERAL AUTHENTICATE, GET DATA, GET METADATA, ATTEST, GET SERIAL, GET RESPONSE: pure
  functions over bytes, every builder equal to the command 7.0 recorded and every parser
  run on the recorded responses (`tests/vectors/recorded-7.0.json`); chaining bounded in
  bytes and rounds. Deviation: none. Discriminates: the GA template's `7c` → `7d` →
  `every_builder_is_the_command_the_token_answered` red.
- **P7-10 — The real enroll + sign** on odin-dev at its desktop through askpass
  (gnome-ssh-askpass), 39070350, first on the `bf4b8b59` tree (helper sha256
  `46adb445…0de1`), then again on the final code head `b8ee9eb0` (helper `6fa6c853…3b73`)
  once #644's reconnect sat on both PIN transactions: enroll at 14:59 and, with
  `--replace`, at 15:49, each 1 PIN + 1 touch → `yubikey_piv-39070350-9c.json` (0600,
  the same key `0433ce40…`; it stays for 7.5); sign through proxd's own runner
  (`live_touch_tests`, unix since `bf4b8b59`) at 15:10 and at 15:30 — on `b8ee9eb0`
  ready after 185 ms, signed in 12.41 s, `verify=true`, the nonce-flipped control
  `false`. Beside them (on `bf4b8b59`; their paths unchanged since): the helper in proxd's user-service context (`systemd-run --user`)
  reached `ready` (pcscd admits that context on odin; 0 PIN, 0 touch); gnome-ssh-askpass
  exits 255 on Cancel, 0 on OK. Deviation (ruled 2026-10-14): 39070350 stays at factory
  PIN/PUK as a test-only key — the runbook's change step was exercised on 31781758 in 7.0;
  before odin's enrollment gates anything beyond test arms, its PIN and PUK change first
  (the 7.5 kickoff carries it). The first sign's 32.55 s ask → signature was run friction
  (the long pasted command's window covered the card); the second, from a short script,
  took 12.41 s, inside proxd's 30 s default.
  Discriminates: the run's own control — the same signature over a request with one nonce
  bit flipped does not verify.
- **P7-11 — askpass / pinentry discovery** `PROMPT_PATHS` in order, every askpass before
  any pinentry; askpass gets the sheet line + " — YubiKey PIN:" and only the resolved
  names; pinentry is driven over Assuan with the whole sheet in `SETDESC`, at the limit
  measured on pinentry 1.3.3 (`SETDESC` + 993 bytes `OK`, + 994 refused; `ASSUAN_MAX_LINE`
  1001), its `D` line read byte-wise into a zeroizing buffer, the reap after `BYE`
  bounded at 100 ms (odin: a whole pinentry run 2–42 ms); no program → `pin_required`
  before `ready`. Deviation (Q-B (a), ruled): a sheet over the line is refused after
  `ready` as `helper_unavailable`, never cut, and no VERIFY is sent without a `D` line;
  proxd's sheets are pinned inside the limit (`sheet_tests`, `PINENTRY_MAX_LINE`).
  Discriminates: a pinentry before the first askpass →
  `the_shipped_order_puts_every_askpass_before_pinentry` red; the line bound + 1, or the
  reap's grace at 10 ms → `pinentry_is_driven_over_assuan_and_only_a_d_line_is_a_pin` red.
- **P7-13 — No prompt in reach** The live-session check before `ready`, a port of 7.0's
  `g10-check.sh`: the one-session rule over ONE `loginctl show-session` call (blocks
  keyed by `Id=`), `session_locked` for `LockedHint=yes`, and decision 6's two-step
  resolution, never the inherited environment; every arm the item lists is a test
  (`session_tests.rs`). Deviation: for an x11 session neither step takes a wayland socket,
  and step 1's `DISPLAY` must be the session's own (#647's reviews). Discriminates: the
  rule `counted == 1` → `>= 1` → `a_second_online_graphical_session_is_pin_required` red;
  the session-display check disabled →
  `an_x11_session_resolves_its_display_at_each_step_and_never_a_wayland_socket` red;
  counted, unfiltered blocks →
  `the_logged_in_desktop_is_ready_at_step_one_with_or_without_an_ssh_session` red.
  *Amended 2026-10-15 (the code security review, S3 and S4):* step 1 takes the manager's
  `WAYLAND_DISPLAY` only as a bare `wayland-N` equal to the ONE live `wayland-*` socket
  under the probe's runtime dir, and never the manager's `XDG_RUNTIME_DIR` (`2094be86`;
  decision 6 amended); under a Wayland session the manager's `DISPLAY` and `XAUTHORITY`
  pass only when the X server behind the display is this uid's — its peer uid read in
  libxcb's connect order, the abstract name, then the path; a TCP or any other non-`:N`
  form never passes — else both are dropped (`72b7f335`). Discriminates:
  `two_live_wayland_sockets_at_either_step_is_pin_required` (inverted, was
  `…_at_step_two_…`), `step_one_takes_only_a_bare_wayland_name_under_the_runtime_dir`,
  `under_wayland_display_passes_only_to_this_uids_x_server` (odin), and the x11 step-1 row
  of `an_x11_session_resolves_its_display_at_each_step_and_never_a_wayland_socket`
  (`bd278362`).

**7.2b — banner, Mac mode, packaging**
- **P7-12 The banner.** `notify-send` with the sheet line, on the D-Bus
  address decision 6's display resolution found; none → skipped with a
  WARN; failure to post is a WARN, never a refusal.
- **P7-14 The Mac mode.** The Swift format-2 reader (kind-named object,
  no `blob_hex`); `sign` on a format-2 file and `enroll --kind
  yubikey_piv` through CryptoTokenKit; low-S with a high-S vector arm; the banner per G9; one
  binary, both kinds; `enroll` takes `--serial`, `--attestation` and
  `--attestation-issuer`, decodes the LEAF through the linked
  `proxenos-factor-ffi` staticlib (the issuer stored as given; the
  staticlib's own workspace, its lock + `/macos/proxenos-factor-ffi` in
  the security-PRs-ON dependabot entry (decision 18), the `cargo build` +
  link step in
  `scripts/build-approval-helper-macos.sh` — this item's, since the PR
  lane builds the helper with that script on every PR, `ci.yml:684`; the
  FFI workspace's OWN `cargo fmt --check`, `cargo clippy --locked
  --all-targets -- -D warnings` and `cargo test --locked` as a step of
  the macos job, copied from the ios lane's FFI step (`ci.yml:2787-2793`)
  — `scripts/gate.sh` covers only the main workspace, so the shim's gate
  is this lane step (the attestation crate itself is a workspace member
  and gets the full gate); every
  `extern "C"` with a `// SAFETY:`, the C header), refuses before writing,
  and parses no X.509 in Swift (decision 18, Q17); the
  `ykman`-vs-`TKSmartCard` attestation choice (Q1-b) and, on a G4 pass,
  the GET METADATA / GET SERIAL cross-check are this item's; one
  `SecKeyCreateSignature` per ask (a second call only on G9's cached-PIN
  reading, never a second dialog), with a wrong-PIN → `pin_wrong` arm and
  a touch-expiry arm pinned to G9's measured errors.
- **P7-15 Packaging.** The Linux bundle and selfhost ship `proxenos-factor`
  (the FFI build/link step is P7-14's, so the Mac mode's sub-PR links on
  the PR lane); the DMG is byte-identical in its file list;
  `scripts/check-approval-helper-macos.sh` still passes; the FFI's lock,
  its dependabot entry and the build step are P7-14's (one owner: they
  land in the Mac mode's sub-PR); the macOS
  signing-files enforcer (decision 18; ruled 2026-10-13): a script in the
  shape of `ios/tools/assert-bounded-egress.sh` holding
  `crates/proxenos-piv-attestation/`, `macos/proxenos-factor-ffi/`,
  `scripts/build-approval-helper-macos.sh` (the link line, #5) and the
  Swift wrapper's own file `macos/proxenos-approval/FactorFFI.swift`
  byte-unchanged vs the base ref passed as arg 1 (`main.swift` is not
  pinned; the review round checks it declares no FFI binding),
  HAND-RUN like the iOS script (which no workflow calls): the base is the
  integration branch during the phase and `main` after the close; it runs
  in the pre-push review round and in the security review; an intended
  change lands only with the FAIL line in the commit body (the
  `GrantDiff.swift` precedent). On the PR lane runs ONLY its
  mutation-harness twin, proving the script fires on a one-byte edit to
  each pinned path (in a scratch copy, never the tree). A PR-lane pin
  would go red on the phase-close PR itself (the integration branch →
  `main` changes every pinned file by design) and the merge queue carries
  no label escape, so the pin stays hand-run (ruled 2026-10-13: "may get
  added to CI later but not yet").

*Close texts (2026-10-14, gortyn/7.2b — the Linux banner, the Mac mode and its raw reads,
packaging and the Mac signing-files pin; built on mac-dev and odin-dev with the operator
present, two sub-PRs into `gortyn/phase-7`: #644 (merged `e4307f9d`, head `595ea776`, CI
run 38655736271 green on every lane) and #651 (head `0d9ed172`, CI run 38681756273 green
on every lane, its `/review` CLEAR after two rounds; Branch bundles run 38688864198 green
on all seven jobs); the Mac arms 2026-10-14 (#644's E0–E6 and E2′–E6′,
`results/transcripts/M7.2b-mac-arms.txt`; #651's F1–F4 and G12,
`results/transcripts/M7.2b-sub-pr-2-arms.txt`) and the Linux banner at odin's desktop
2026-10-14 23:43 PDT; the record `results/M7.2b.jsonl`; every splice below was run,
failed and restored):*

- **P7-12 — The banner** At every ask, after `ready` and before the PIN prompt,
  `/usr/bin/notify-send` (never `PATH`) posts "Proxenos", the sheet line and the touch
  cue "Enter the PIN, then touch the YubiKey when it blinks." on the session bus step 7
  resolved (`Display::get("DBUS_SESSION_BUS_ADDRESS")`). Its environment is the
  display's names only, its body `&`/`<`/`>`-escaped (no sheet proxd writes holds one),
  its wait at most 1 s, then killed; `enroll` posts none. Seen at odin's KDE desktop
  2026-10-14 23:43 PDT on the Linux branch bundle's own `proxenos-factor` (sha256
  `550b6bf3…32ce`), launched in the user manager's context as proxd spawns it: the banner
  photographed (`results/transcripts/M7.2b-l1-banner.jpg`), the ask `ok`, verified under
  39070350's key. Deviation (ruled 2026-10-14, the operator: "A is fine"): no WARN. The
  helper has no channel for one (proxd nulls its stderr, `runner.rs:304`;
  `proxenos-approval/1` has no warning line), so a skipped or failed banner is silent, as
  on the Mac, and never a refusal; the wording here is corrected at 7.4. Discriminates:
  the `<` escape removed, `--` dropped or the environment not cleared →
  `the_sheet_and_the_cue_post_on_the_resolved_bus_with_only_its_names` red; the bus
  unchecked → `no_bus_address_is_skipped_unrun` red; a 6 s wait →
  `a_failure_is_let_go_and_a_hang_is_killed_at_the_wait` red; the call removed from
  `answer` → `the_g1_vector_signs_end_to_end` red.
- **P7-14 — The Mac mode** One binary, both kinds: the Swift format-2 reader; `sign` and
  `enroll --kind yubikey_piv` through CryptoTokenKit, one `SecKeyCreateSignature` per ask
  (one PIN dialog, never a second); low-S through the linked `proxenos-factor-ffi` (its
  own workspace, lock, security-PRs-ON dependabot entry and macos-lane gate step; a
  high-S arm); `enroll` takes `--serial`, `--attestation` and `--attestation-issuer`,
  decodes the LEAF through the shim (Swift parses no X.509) and refuses before writing;
  the `osascript` banner with the touch cue and, at a touch expiry, "No touch on the
  YubiKey: this request was not approved." (#644). The token's raw reads, through
  `proxenos-piv-card` (#651, D1 ruled B-Rust: 7.2a's APDUs, serial pinning and readiness
  rules, shared, so the Mac reaches Linux's verdicts with Linux's code): readiness before
  `ready` (`smartcard_unavailable`, `token_absent`, `token_busy`, `key_invalidated`,
  `pin_blocked`); after a CryptoTokenKit −5, the retry read names it (0 → `pin_blocked`,
  any left → `pin_wrong`, the token held or gone → `token_busy` / `token_absent`, any other
  failure `pin_blocked`); `enroll`'s GET METADATA / GET SERIAL cross-check (Q1-b's "run
  it" default) and the PIN's retries before the PIN; an f9 issuer refused unless ONE DER
  certificate (the operator's addition, 2026-10-14); `classifyToken`'s rows in a test
  executable on the macos lane (D5, option 3). Every raw read is transaction-free,
  before or after CryptoTokenKit's call, never during it (G4). Observed: #644's E0–E6
  and E2′–E6′ (the PIN dialog naming the request, three screenshots; E1's file a daemon
  test vector); #651's F1 (`ok`, verified: the raw readiness passed, so macOS names the
  reader "Yubico YubiKey …"), F2 (`token_absent` at 54 ms, unplugged), F3 (`enroll` `ok`
  on 39070350, the fingerprint 7.2a's Linux enroll recorded) and F4 (the test key only:
  three wrong PINs → `pin_blocked` by the raw read, then a PUK unblock); 31781758 was
  sent no wrong PIN. Deviations: (1) G12 FAILS (2026-10-14: after CryptoTokenKit's
  −3/6982 the PIV applet is deselected, `6d00`, and after a SELECT the touched GA answers
  `6982`), so A+ stands: the "no touch" banner, then proxd's deadline
  (`approval_timeout`); `touch_timeout` is shelved as `future/0260`, per its Warrant;
  (2) a wrong PIN is not `pin_wrong` at once: Apple's dialog re-asks in place, so one ask
  can spend every try (G9 d2; D2 accepted, (i)), and the item's arm is the −5's read
  above; (3) the PIN dialog names its own request (`localizedReason`, #644's 47fc6692),
  not the plan-time "Apple's text", corrected at 7.4; (4) the touch floor is 12 s from
  the call's start (ruled 2026-10-14). Discriminates: E1's vector spliced (the serial,
  the printed fingerprint, the policy) →
  `the_mac_helpers_enrolled_file_reads_as_one_yubikey_factor` red; the shim's
  `pin_blocked` → CARD → `each_readiness_failure_is_its_code` red, no fresh SELECT →
  `pin_retries_is_a_fresh_select_then_the_counter` red, `serial_mismatch` or `imported`
  remapped → `the_cross_check_holds_the_token_to_its_attestation` red, a PEM accepted →
  `the_issuer_check_admits_one_der_certificate_only` red; the moved cross-check's key,
  either serial, origin, policy or status unchecked → `every_disagreement_refuses` or
  `slot_metadata_refuses_each_rule` red; the classifier's depth cap at 7, its floor
  strict, 6982 unchecked, −5 as #644's mapping, no descent or −25308 unmapped, and the
  −5 read's held token back to `pin_blocked` or its off-by-one → each its Swift rows red.
  *Amended 2026-10-15 (the code security review):* deviation (5), S19: the helper selects
  its CryptoTokenKit key by SEC1 public-key equality over every token, not by a
  `kSecAttrTokenID` lookup — CryptoTokenKit names a PIV token by its CHUID GUID, not the
  serial (G4), so a token-id lookup could not pin the serial; a second token presenting
  the enrolled public key could receive the PIN, never produce a signature that verifies
  (§The normative surface's wording is 7.4's, an operator question; the optional
  one-match tightening not taken, a recorded residual). The helper watches proxd as the
  Linux helper does (`ParentWatch.swift`, `0b5db971`, S5): a parent gone at startup exits
  1 with nothing written, a parent gone later kills the helper's group; live on mac-dev
  2026-10-16 04:25Z, a Touch ID sheet up and the stand-in proxd SIGKILLed, the helper was
  gone 62 ms later and the sheet vanished (an earlier attempt that night, the lid closed,
  raised no sheet and does not count). Both modes refuse
  `session_locked` before `ready` unless the session is on the console
  (`kCGSessionOnConsoleKey`; `9930d8bc`, S6 — measured 2026-10-16 03:58Z on mac-dev: a
  fast-user-switched-away session passed the lock check). `sign` reads the factor file as
  the Linux helper does (a regular file of this euid, `mode & 0o077 == 0`) and both
  `enroll` modes check the factors directory first, with proxd's refusal strings
  (`ac24c86d`, S20). The raw readiness read refuses a key off enroll's rules (S2, the
  shared code, P7-7's amendment). S7, measured 2026-10-16 03:48Z on mac-dev: the
  CryptoTokenKit PIN dialog (coreautha, a system process) stays open after a deadline
  kill of the helper's group, so S5's watch does not close it either — named G-item S7
  for 7.5 (Cancel closed the orphaned dialog, the operator at the seat, 2026-10-16
  ~03:50Z; the next ask's readiness after it is unmeasured, left to the G-item and 7.5's
  legs). Discriminates: `tests/ParentWatchTests.swift`, `tests/SessionTests.swift` and
  `tests/FactorFileTests.swift` rows, each red under its splice (the review record's
  §Fixes as landed), plus the macos smoke's whole-line call-site pins.
- **P7-15 — Packaging** A Linux bundle must carry `proxenos-factor`
  (`package-proxd-bundle.sh` refuses one without, by name); ci.yml's
  `proxd-artifact-linux`, branch-bundles.yml and release.yml install `libpcsclite-dev`
  and build it, with proxd in a cargo invocation of its own on every Linux path that
  ships it (#651's review: its features never depend on its companions; measured, the
  helper's own build 13.16 s). Proved by Branch bundles 38688864198: its Linux bundle
  carries the helper (sha256 `550b6bf3…32ce`), the binary P7-12's arm ran. selfhost
  installs it in `builds/<sha>/` beside proxd, prunes it with its build and names it in
  `status`; a source build without pcsc-lite WARNs and installs without it, never a
  stale copy. The DMG's file list is unchanged (the helper is still one Mach-O);
  `check-approval-helper-macos.sh` passes (the macos lane; the evidence helper built
  locally). The macOS signing-files pin `macos/tools/assert-signing-files.sh <base-ref>`,
  hand-run: every pinned path in the tree, byte-unchanged against the merge base, and
  nothing untracked inside one; its mutation twin `macos/tools/test-assert-signing-files.sh`
  is the only part on the PR lane (`agent-hooks`). Deviations: (1) the pin holds a FIFTH
  path, `crates/proxenos-piv-card/` (ruled 2026-10-14, the operator: "pin the fifth
  path"); (2) the release AppImage carries `proxenos-factor` too, copied beside the
  stable proxd by the app's `deploy_bundled_copies` (the operator: "probably include it
  with release whichever is more straightforward"); (3) the pin's FAIL line for this
  phase's intended change is in 0b20f37f's body and #651's description, since no earlier
  commit had the pin to run. Discriminates: the twin turns red on each enforcer splice
  (check 2 always passing, check 3 removed, check 1 never recording, the fifth path
  dropped, the changed files unnamed); `test-selfhost-layout.sh` turns red with the
  install removed, the prune entry removed, the WARN removed or the stamp gated on
  Darwin; a Linux bundle packaged without the helper is refused.
  *Amended 2026-10-15 (the code security review, S8 and S9):* the app's Linux refresh
  stages every bundled file first and renames proxd LAST (`c9e384cd`), and stops an
  active unit whose bundled files will change before any file moves, starting it after
  (`f4700be7`, operator ruling 2026-10-15); a failed install puts the whole old set back —
  each replaced file moved aside to `<dest>.prev` first, every one renamed back, newest
  first, on any failure, files new to the set removed, a directory at a destination
  refused — and starts the stopped unit on it (`a354ecc3`, found by the local pre-check
  before the first push). *Amended again 2026-10-15 (#665's review round, operator
  ruling):* `enable()` (launch at login) copies files ONLY on a first install — with a
  `proxd` already at the stable path, running or stopped, it replaces no installed binary,
  never touches a running unit's files or unit file, and its status says it is using the
  installed daemon (`11c3e7d0`, `57ee38a8`); the refresh, the only replacer, stops
  every running unit (active, activating, reloading or deactivating; an unreadable state
  counts as running) before anything moves, a unit-file change included (`f100ff0e`), and
  re-checks its own strictly-newer gate against the connected daemon (`0f6893dc`); each
  replaced file moves aside to a unique name, so an earlier leftover is never renamed over
  (`b7e17ee0`); a rollback that cannot put the old set back never starts the unit and its
  error names what was not restored (`f100ff0e`). A disable-and-marker layer added in
  `0f6893dc` was deleted by the operator's ruling of the same day (`b7e17ee0`): an install
  the rollback cannot undo (a rename-back failing after a failed rename, or a single fault
  that kills the install between renames) leaves the unit stopped but enabled, a recorded
  residual with a manual recovery; refresh, the toggle and Restart are serialized by one
  in-process lock (`6c55965f`). selfhost removes a stale `proxenos-factor`, `proxenos-approval`
  or `firecracker` in each no-helper or no-VMM arm of a reused build dir (`4fd4d698`), so
  "never a stale copy" now holds for a same-stamp reinstall. Discriminates (odin):
  `a_failed_sibling_leaves_the_old_proxd_in_place`,
  `a_running_unit_is_stopped_before_its_files_move_and_started_after`,
  `a_failed_install_starts_the_stopped_unit_on_the_old_set` (with a `proxd.prev` row),
  `a_failed_install_puts_the_whole_old_set_back`; the layout rows
  `same-stamp-drops-stale` and `same-stamp-drops-stale-approval`; the bundle's helper
  refusal gains its negative pin, `scripts/test-package-bundle-helpers.sh` (`bd278362`).

**7.3 — live (dark until the review)**
- **P7-16 Selection.** Native-first default order; `prefer_factor` moves
  one kind to the front; file-name order within a kind; an unknown
  `prefer_factor` refuses startup (tested beside `timeout_secs`'s), a
  KNOWN kind with no helper on this platform parses and is simply never
  first (a test on each platform's lane), and the file-only guard
  (`no_flag_or_env_var_sets_the_approval_keys`, `approval.rs:285`, which
  today rejects CLI names containing "approval" or "timeout_secs") extends
  to "prefer_factor" so no later flag or env var can reorder factors.
- **P7-17 Fallback inside one ask.** Only before `ready`; one deadline, one
  permit; the row's factor; the WARN for a skipped factor. Both orderings
  tested (the first factor fails before `ready`, the second answers; the
  first answers `ready` then fails — no fallback, spent).
- **P7-18 `log_startup` on `unix`**, naming helpers by kind.
- **P7-19 Fake helpers for two kinds** in the ask rig; every phase-6
  lifecycle pin re-run with two enrolled factors.

*Close texts (2026-10-15, gortyn/7.3 — the selection, the fallback and `prefer_factor`,
landed DARK until the security review; built on mac-dev and odin-dev, the operator present
for the plan and the PRD lines and away for the reviews, one sub-PR into `gortyn/phase-7`:
#654 (code head `8975dd8c`, CI run 38708960545 green on every lane; its `/review` rounds
38706441014 and the delta 38707897929 closed at the round cap with no MAJOR); the record
`results/M7.3.jsonl`; every splice below was run on `8975dd8c`, failed its named pin and was
restored. Also carried from 7.2a, ruled 2026-10-14 with its PRD lines approved in session:
`proxenos-factor` reads a card removed after `ready` as `token_absent`, was
`helper_unavailable` — spliced back, `after_ready_each_end_is_one_line_and_no_pin_is_sent_without_an_entry`
red, `20261015-092433Z-63898-000000`):*

- **P7-16 — Selection** One pure order, `ask::ordered`: the preferred kind first, then
  native first (`macos_secure_enclave` → `yubikey_piv`, an exhaustive `native_rank`), then
  `read_enrolled`'s file-name order within a kind (a stable sort), built ONCE per ask from
  the ask's own enrollment read. `[approval] prefer_factor` is file-only
  (`ApprovalFileConfig.prefer_factor: Option<String>`, the normative surface's type), judged
  against the FULL `FactorKind` vocabulary on every platform; an unknown name refuses startup
  beside `timeout_secs`'s refusal, naming the key and the set; a non-string is serde's error
  naming the key. A known kind with no helper here parses and never leads:
  `a_preferred_kind_leads_only_where_its_platform_serves_it` runs BOTH unix helper maps on
  every lane (Linux's: the token answers; macOS's: the preference leads) and pins
  `Platform::CURRENT` to the lane's map. The file-only guard
  `no_flag_or_env_var_sets_the_approval_keys` extends to "prefer_factor" and now reads `-`
  as `_`. NOT routed in production: `const SELECTION: Selection = Selection::Dark`
  (`grants/signing/ask.rs`) keeps phase-6's `enrolled.first()`, `prefer_factor` read and
  logged only, until 7.5 flips it (with `Live`'s `expect(dead_code)` and
  `the_production_selection_is_dark_until_the_review`). Discriminates: Dark routing the
  selection → `native_first_is_not_file_name_order_and_dark_keeps_the_first_file` red
  (`20261015-092355Z-62131-000000`); the preference ignored →
  `prefer_factor_tries_the_token_first_and_touch_id_answers_without_it` red (`20261015-092425Z-63545-000000`);
  `ordered` returning nothing → `the_order_is_preferred_then_native_then_file_name` red
  (`20261015-092501Z-65048-000000`); the property twin `ask_selection_proptest` (512 cases: a permutation, the
  preference a prefix, native rank after it, file order within a kind).
- **P7-17 — Fallback inside one ask** The readiness step loops over the candidates under
  the ONE deadline (from enqueue) and the ONE sheet permit; withdrawal is read before each
  try; the next is tried only after `Readiness::Failed` — never after `DeadlinePassed`
  (`approval_timeout`, unspent) and never after `ready` (today's path verbatim: one spend
  over the set, one sheet, one answer, `counted` only on a finite allowance). The row's
  factor fields name the factor that answered `ready`, absent otherwise; a pre-`ready` exit
  carries only the last-tried factor's failure; an earlier one is a tracing WARN naming its
  kind, fingerprint and failure (Q8), pinned through a thread-local subscriber (Q1, the
  `grants/install.rs` pattern; no production counter). Both orderings tested, plus every
  candidate failing (one streak advance), the deadline and a withdrawal during a later try,
  a factor enrolled mid-ask never tried, and G6's shape (two tokens of one kind, the first
  absent, the second answers). "Fall back on `DeadlinePassed`" is an equivalent mutant: the
  deadline is shared and `start_sign` checks the clock before spawning, so a further try
  returns at once and the row is the same. Discriminates: a fallback after `ready` →
  `a_factor_failing_after_ready_never_falls_back` red (`20261015-092308Z-59745-000000`); a second spend in one
  ask → `a_factor_failing_before_ready_falls_back_inside_the_one_ask` red (`20261015-092332Z-60836-000000`);
  `counted = true` on an unlimited allowance → the same pin red (`20261015-092340Z-61203-000000`); factor fields
  on a no-`ready` row → `every_factor_failing_before_ready_is_one_exit_with_the_last_failure`
  red (`20261015-092348Z-61717-000000`); withdrawal unread on the last try →
  `a_withdrawal_during_a_later_try_ends_the_ask_unspent` red (`20261015-092410Z-62821-000000`); no candidates →
  `a_factor_failing_after_ready_never_falls_back` red (`20261015-092437Z-64198-000000`). The mutation gate over
  the milestone's production diff (`20261015-085418Z-98865-000000`): 29 mutants generated, 18 caught,
  7 unviable; 2 timed out — `candidates` / `ordered` → empty, where every ask ends
  `prompt_unavailable` and the rig's 15 s waits overrun the mutant timeout (the gate's
  verdict is therefore `instrument_error`), each proved caught by a fast splice above —
  and 2 missed: the Live order arm's `unserved.is_empty()` guard → true / false,
  unreachable while SELECTION is the `Dark` constant (P7-18's line).
  *Amended 2026-10-15 (the code security review, S11, S12 and S23; `bd278362`):* a helper
  that dies before `ready` is `Readiness::Failed(HelperUnavailable)` and falls back like
  any other failure (`a_helper_dying_before_ready_falls_back_like_any_failure`); the one
  deadline is pinned with the first candidate failing late
  (`the_one_deadline_holds_through_a_later_readiness`,
  `the_one_deadline_holds_through_a_later_sheet`); three candidates
  (`two_failures_before_ready_hand_the_ask_to_the_third_factor`); and the answer verifies
  only under the readied factor's key
  (`a_signature_by_another_enrolled_factors_key_is_signature_invalid`). The skipped-factor
  WARN now says the next factor is asked only while the deadline allows (F1-2).
- **P7-18 — `log_startup` on `unix`** The enrollment-reading block is `cfg(unix)` (the
  stub `not(unix)`), naming each helper by kind; every platform names `prefer_factor`.
  Where the line describes asks (posture `on`, a helper) it states the selection — while
  dark, that the key is read but not yet routed; at `audit` and `on` a preferred kind with
  no helper in the map "never leads here", then the one clause about the preference; it
  never branches on a helper file's presence or an enrollment (D2). Pinned by
  `the_startup_line_names_prefer_factor_and_whether_it_can_lead_here` (seven rows: three
  maps × postures, each its own state dir). Discriminates: `log_startup` emptied (the
  mutation gate's `replace log_startup with ()`, caught); the notice's posture gate, the
  one-clause guard and the `asks` posture half each removed → red; under a temporarily
  `Live` SELECTION (its control green) the Live arm's guard removed → red
  (`20261015-092541Z-66363-000000`), the mutation gate's two survivors. `scripts/gate.sh win`
  before every push.
  *Amended 2026-10-15 (the code security review's S10, `90340a8c`):* the startup line is
  no longer the only one naming a refused factor file: the per-ask enrollment read WARNs
  each refusal (its path and reason, none of the file's bytes) once per change — when it
  first appears, again only if its reason changes or it clears and returns; the first ask
  after startup repeats once what the startup line named. Pinned by
  `a_refusal_after_startup_warns_once_and_again_only_when_it_changes`.
- **P7-19 — Fake helpers for two kinds** `ask_tests.rs` is compiled three times: one
  factor; two factors (a YubiKey's format-2 file — 7.0's recorded 5.8.0 leaf with its point
  spliced to a rig key, `future/0242` — beside Touch ID's) under the production `Dark`
  selection; and the same two `Live` with `prefer_factor = "yubikey_piv"`, so the YubiKey
  answers every phase-6 lifecycle pin (spend, sheet, verify, decline, timeout,
  withdrawal). The `audit` posture's would-be ask with two factors is the two-factor build
  of `the_posture_table`. The tables over a fixed enrolled set (7.1's and 7.3's) run once
  (`one_factor_only!`, `ask_factor_tests.rs`). Deviation: the two-factor pass covers
  `ask_tests.rs` (the ask's lifecycle), not the door's `agent/approval_tests.rs`, whose
  subject is the door. Discriminates: dropping the third build's preference →
  20 of its 48 tests red (restored, 2026-10-15, `e9824633`'s body).

**7.4 — docs**
- **P7-20 The ADR 0034 amendment** (below). **P7-21 The invariants delta**
  (below). **P7-22 The runbook + fragments.**

**7.5 — legs + close**
- **P7-23 L1** (decision 12). **P7-24 L2.** **P7-25 The close** (`0.30.0`,
  `verify-close.sh`, the phase-7 entry CLOSED, `docs/versioning.md`).

*Close texts (2026-10-22, gortyn/7.5 — the SELECTION flip, the legs and the close; L1 on
odin-dev at its desktop and L2 on mac-dev, the operator at both seats for every touch and
PIN, on `d519ce7b` from branch-bundles run 39846164156; the flip's sub-PR #722 (its `/review`
rounds closed at the cap, the rule-F simplest version by the operator's ruling of
2026-10-22); the close's own review on #722's close head; the record `results/M7.5.jsonl`;
P7-20…P7-22 shipped at 7.4 and are closed here):*

- **P7-20 — The ADR 0034 amendment** Shipped at 7.4 (#719, merged `91502ccb`): ADR 0034's
  "Amendment 2026-10-21 — gortyn/phase-7" (`0f0e0726`)
  (its PRD's decisions 1, 5, 6, 7, 8, as the ADR states). The custody consequence names
  APDU tracing (`e417c2b5`, S14). There is ONE custody list with three exceptions, worded the same everywhere it appears
  (`369ddf80`, the operator's ruling of 2026-10-21). Deviation: it is dated 2026-10-21, at
  7.4, not "at the close" as §The ADR 0034 amendment drafted; the operator ruled the
  wording at 7.4. Discriminates: docs, no test. Every name it cites resolves
  (`tracker.mjs cite`, CI `docs-tracker`).
- **P7-21 — The invariants delta** Shipped at 7.4 (`9577627c`):
  - §Factor-signed grant plane: the enrolled set, native-first selection,
    `[approval].prefer_factor`, and fallback only before readiness under one deadline and
    one sheet permit;
  - the factor value sets grown by one each;
  - N12's prose names both host helpers (S15);
  - the normative surface's key match states the public-key equality the Mac helper uses
    (S19);
  - the `unsafe` allow-list gains the two C-interface shims (`a9bec0cc`, S16; its README
    section corrected in `c1ae1ef5`).

  It describes the LIVE selection, which is why phase-7 merges to `main` only after 7.5's
  flip (the coordinator's ruling of 2026-10-21). Deviation: none from the drafted delta.
  Discriminates: docs; `tracker.mjs cite` resolves every cited name, and the docs-cited
  kind count stays 61 (`docs_cite_current_*`).
- **P7-22 — The runbook + fragments** Shipped at 7.4: `docs/user/yubikey-approval.md`
  (`9d37a58e`). Its sections: generate-once in the first paragraph; the PIN/PUK change;
  Linux pcscd and polkit; enroll at each seat; `prefer_factor` and the rollback block;
  two keys at a seat; another program holding the key; never enable APDU tracing; a
  mistyped PIN; recovery; the hard-core-limit-0 section (`a6a80ab5`, `a298d192`, measured
  on odin: `M7.4-core-limit-odin.txt`); "why does the YubiKey never ask". The three
  changelog lines the fragments missed are `896bf131`. Deviation: the core-limit section
  corrects the kickoff's premise (a user unit with `LimitCORE=1` under `* hard core 0`
  starts silently at 0, measured). Discriminates: docs; `M7.4-askpass-containers.txt` and
  `M7.4-core-limit-odin.txt` hold the runbook's two measured claims.
- **P7-23 — L1** Shipped 2026-10-22 21:02–21:12Z on odin-dev at its desktop session (KVM).
  - **The build:** `d519ce7b` from branch-bundles run 39846164156, with the security
    review's dispositions and 7.5's flip (`SELECTION = Live`, S22). Enforcement `on`.
  - **The allowance:** grant set seq 13, `touch-odin-dev-github-finite-1` (6 uses).
  - **The factor:** YubiKey 39070350 (fw 5.8.0), enrolled at 7.2a; the file stayed, and
    no re-enroll was needed.
  - **How each arm ran:** ONE sandbox from the test recipe `touch-l1-odin` made one
    userauth sign to github.com with the scratch key, after an action card and the
    operator's "ready".

  The seven arms, each a row in odin's chain (`M7.5.jsonl`; `transcripts/M7.5-l1-odin.txt`):
  - pass: `grant.allowed`, `yubikey_piv` / `pin_touch`, `counted true`, wait 12 535 ms;
  - wrong PIN: `approval_failed` / `pin_wrong`, spent; the prompt was not shown again (the
    operator); the retry counter went 3/3 → 2/3 (`ykman piv info` over ssh before and
    after);
  - no touch, after the correct PIN: `approval_timeout` at 30 000 ms, spent; the counter
    went back to 3/3 (Q1: the next correct VERIFY resets it, read after);
  - cancel: `approval_declined`, spent;
  - screen locked: `session_locked`, not spent;
  - unplugged: `token_absent`, not spent;
  - desktop logged out (the greeter alone on seat0, proxd reached over ssh):
    `pin_required`, not spent.

  The chain counts exactly 4 `counted true` rows for the grant (2 of 6 left).

  Departures:
  1. The three pre-readiness refusals name no grant or factor on the row: the allowance is
     chosen only at the spend (`ask.rs`'s `Ending::Unspent { grant_id: None }`).
  2. In arm 6 another YubiKey (the keyring key) was briefly attached to odin through the
     KVM; the serial-pinned helper still read 39070350 as absent.
  3. The rig printed `rc=0` on the first two arms (a remote `$?` expansion); its stderr
     line is the ssh outcome.
  4. odin's first update ran its pre-P7-15 `selfhost`, which installed no
     `proxenos-factor` (the startup line said `(absent)`). `selfhost rollback` plus the
     same bundle again put it beside proxd (`transcripts/M7.5-seats.txt`). The operator
     ruled on 2026-10-22 not to file it: no seat runs 0.29.x after its update.

  Posture after L1, the operator's call (2026-10-22): odin stays at `on`, to approve
  there. The operator unplugs 39070350 when away, so an unattended ask refuses
  `token_absent` before readiness. The operator's stated intent (2026-10-22): a later
  ceremony grants odin the allowances to self-host there with YubiKey approval; at seq 13
  odin's own seat has only L1's test allowance. 39070350 stays at its factory PIN and PUK
  (operator ruling, 2026-10-22: a test-only key reset regularly for ceremonies and
  scenarios). That lifts the 2026-10-14 condition to change them before odin's enrollment gated more than
  test arms. A Linux seat with an enrolled YubiKey asks from 0.30.0 on, which supersedes
  phase-6's "Linux refuses" close texts going forward; those stay as pinned (the
  operator's ruling of 2026-10-21).
- **P7-24 — L2** Shipped 2026-10-22 21:29–21:47Z on mac-dev (AVF, `d519ce7b`, enforcement
  `on`).
  - **The factors:** Touch ID, and the keyring YubiKey 31781758, enrolled ~21:23Z through
    `proxenos-approval enroll --kind yubikey_piv` (fingerprint `ecd59c14…8d42`, 7.2b's E1
    key).
  - **The allowance:** `touch-mac-dev-github-finite-2` (6 uses, a new key, ruled
    2026-10-22). It replaces the spent `touch-mac-dev-github-finite-1`, revoked by
    omission at seq 13.
  - **`prefer_factor`:** `[approval].prefer_factor = "yubikey_piv"` was set for the
    token-first arms.

  The four arms (`transcripts/M7.5-l2-mac.txt`):
  - plugged in: `grant.allowed`, `yubikey_piv` / `pin_touch`, counted (the CryptoTokenKit
    dialog, then the touch);
  - unplugged: `grant.allowed`, `macos_secure_enclave`, counted, no factor failure on the
    row; the log's WARN "an approval factor failed before ready; asking with the next
    enrolled factor … `token_absent`";
  - `prefer_factor` removed (restart), token plugged in: `grant.allowed`,
    `macos_secure_enclave`, counted; no dialog, no token WARN, and the retry counter
    unchanged at 2/3;
  - wrong PIN: per the operator's ruling of 2026-10-22, ONE wrong PIN. The dialog shook
    and re-asked in place (the operator), then Cancel: `approval_declined`, spent; the
    counter went 3/3 → 2/3.

  The chain counts 4 `counted true` rows for the grant across the four arms, and 5 with
  S7-1 below (1 of 6 left).

  Departures:
  1. The wrong-PIN arm's `pin_wrong` is unreachable on macOS from one entry. The platform's
     dialog re-asks in place (7.0 G9). A single wrong entry ends only in Cancel or a
     correct PIN; the call fails only at the third, which blocks the PIN (`pin_blocked`,
     `ClassifyToken.swift`'s `pinFailure`). Decision 12's L2 row is amended below.
  2. Two rig launches raised no ask before the runner was fixed: AVF needs a workspace;
     the guest's `/tmp` is read-only.
  3. Bitwarden, the upstream agent for the new key, raised its own key-use confirmation
     after proxd's approval. The operator approved it; it is not proxd's factor.

  **G-item S7, disposed here** (the security review's S7, measured by the operator's
  choice, 2026-10-22), with `prefer_factor` still set:
  - S7-1: the dialog was left alone. `approval_timeout` at 30 001 ms, spent; the dialog
    stayed on screen after the helper's group was killed (the 2026-10-16 finding,
    reproduced).
  - S7-2, the next ask with the orphan up: its readiness blocked for the whole deadline.
    `approval_timeout`, `counted false`, no factor or grant on the row. No new dialog;
    the Touch ID fallback never got a turn. The rig's own `ykman` reads blocked too while
    the orphan held the token.
  - The correct PIN typed into the orphaned dialog reset the counter (2/3 → 3/3) and
    approved nothing: no grant row followed. The touch fell through to the key's OTP
    slot.

  The disposition: a token-first Mac seat stalls, unspent, until the orphaned dialog is
  answered or cancelled. Native-first, the default, never asks the token first. Filed
  as owed/gortyn/phase-7/02, promoted to future/0315 (operator ruling, 2026-10-22).

  Posture after L2 (operator ruling, 2026-10-22): mac-dev ends WITHOUT the
  `prefer_factor` line, Touch ID first (removed at 21:48Z), so the rollback block on that
  line no longer applies there. 31781758 ends at 3/3.
- **P7-25 — The close** Shipped:
  - `0.30.0`, the phase's one minor bump (`cargo clean` at the bump);
    `tools/release/verify-close.sh 0.30.0` is run once the bump reaches `main` (it reads
    the post-merge CI dispatch's three bundles);
  - the phase-7 entry CLOSED in `docs/prds/gortyn/README.md`; `docs/versioning.md` gains
    its row;
  - CLAUDE.md's Status names the close and enforcement `on` at mac-dev AND odin-dev; the
    kind count stays 61;
  - `.claude/rules/mesh.md`'s runtime-approval headline names the YubiKey and "fallback
    only before readiness" (landed at 7.4);
  - `measure.py --claude-md` run;
  - the flip's `/review xhigh fable` round, a delta at the cap, and the rule-F simplest
    version (the operator's ruling of 2026-10-22) on #722;
  - the 20 phase-touched record pins each carry a `Re-verified:` line in the close commit:
    13 `mechanical`, 3 edited before their own record (two splices from P7-1's close
    text), and 4 M6.1 pins superseded by gortyn/7.1 and 7.2a (operator ruling,
    2026-10-22).

  The close triage (operator rulings, 2026-10-22): `owed/gortyn/phase-7/01` (the Linux
  enroll does not create the factors directory) is a Follow-up, fixed by the next gortyn
  phase close; `owed/gortyn/phase-7/02` (S7's stall) is promoted to future/0315. Rollback note: a seat that sets `[approval].prefer_factor` must
  remove it before rolling back below 0.30.0, which refuses the key at startup (the
  runbook's section).

  *Amended 2026-10-22 (after the close):* `owed/gortyn/phase-7/01` is Fixed by #735, a
  patch ahead of the next close. After #734's review withdrew candidate 1 (`enroll`
  creating the directory), the operator ruled that proxd on Linux creates it at startup
  (operator ruling, 2026-10-22).

*Amended 2026-10-22 (gortyn/7.5):*
- **P7-16:** the production pin is now `the_production_selection_is_live_after_the_review`
  (`SELECTION = Live`, `64bf554d`). The M7.3 pin it replaces is superseded by gortyn/7.5
  (operator ruling, 2026-10-22). `Dark` stays as the rollback, which is three edits.
- **P7-18:** the dark clause reads "prefer_factor is read but not routed (the selection is
  dark)", reachable only after a rollback. Both live clauses are pinned: `ORDERED`
  (`cae3374b`) and `NATIVE` (`d519ce7b`). Each was proved red by a splice of its arm. The
  close's review round added two rows with no preference set (the `Settings` default),
  proved red by routing an unset preference to `ORDERED`'s arm. "Every platform names
  `prefer_factor`" holds when one is set: an unset preference leaves the field out, as it
  did at 7.3, and the rows now assert both.
- **P7-19:** the two-factor build follows `SELECTION`, Live since 7.5. It pins whichever
  selection production runs, and a rollback re-points it (operator ruling, 2026-10-22,
  `d519ce7b`). Residual: under Live, a pre-`ready` fault row spawns two fake helpers inside
  the 12 s deadline, as the token-first build already did.

## Evidence plan

- 7.0 → clauses 1 + 2 (`M7.0`): real hardware, and numbers later decisions
  derive from (the touch window, latencies, the PIN cadence).
- 7.1 and 7.3 → clause 3 (`M7.1`, `M7.3`): discriminating splices on a
  pinned head (`panoptest check integrity-file`; hand-spliced semantic
  mutations through the `discriminate` suite).
- 7.2a's real enroll + sign through askpass on odin's desktop → clause 1
  (`M7.2a`); 7.2b's banner on a GUI session and the Mac-mode sign + enroll
  through CryptoTokenKit on mac-dev → clause 1 (`M7.2b`).
- 7.5 → clause 1 (`M7.5`).
- After close, `piv-live` on odin-dev (serial-pinned, hand-invoked, its own
  panoptest gate) is the re-runnable Linux instrument; a run id in a
  later PR is clause-1 evidence only with the operator's touch recorded.
- A measured correction of a stated fact (the touch window, CryptoTokenKit
  caching, the re-issue semantics) closes with a classified
  `scripts/prose-grep.sh '<term>' crates/ docs/` sweep per term, every hit
  classified.

Order, always: push → every lane green → collect → commit the record → push.

## Warrant

| Item | Released build produces it? | Who needs it | The commitment | The cheapest alternative |
|---|---|---|---|---|
| The thesis goal — a screenless factor on Linux and a token on macOS: `yubikey_piv`, `pin_touch`, the six failure strings, format 2, the second helper, the selection order | Not a fix: a new capability. Today `0.29.0` refuses every human-in-loop record on Linux (`prompt_unavailable`) | Every Linux seat's operator at `on` (today: odin-dev; released users on the RELEASE gate), and Mac operators who prefer a token | Three append-only value sets grown (permanent); a second enrollment format every later daemon must parse; a second helper binary in every Linux bundle; the `pcsc` dependency and a build-image package | Touch ID only (Linux has no Touch ID: refuses forever — loses); FIDO2 (a new op kind + verify path: MORE permanent mechanism — loses, §Alternatives) |
| The `pcsc` / `pcsc-sys` dependency; a direct `x509-cert` edge for the new `proxenos-piv-attestation` crate (decision 18; ruled 2026-10-13 over the planned `x509-parser`: three crates new to the lock, over the `der` stack the default `mesh` proxd already links); the `proxenos-factor-ffi` workspace inside the Mac helper (Q17) | — | The Linux helper; the attestation decode; the Mac enroll | A vendored-advisory surface; `libpcsclite` on build images and seats | The `yubikey` crate (pulls the same `pcsc` plus more — loses); PKCS#11 via OpenSC/ykcs11 (a module PATH = a config key, and a third library — loses) |
| `[approval].prefer_factor` | — | A seat whose operator wants the token to win over the native factor (mac-dev for the demo) | One permanent launch-default key under the existing table; its default is the behaviour without it | A fixed token-first order (loses: changes a Mac operator's everyday approvals whenever the key is plugged in); a fixed native-first order with no key (loses: the token can never be preferred on a Mac with Touch ID except in clamshell) |

**Warrant:** the thesis goal → not a fix; consumers = Linux seats at `on`
and token-preferring Mac operators; commits to the three appends, format
2, the second helper, one dependency and one config key (decision 16);
the cheapest alternative (Touch ID only) refuses Linux forever and loses. A headless `unlock` session was
drafted, warranted on a false premise (odin-dev as headless), and rejected
by the operator on principle (decision 15). No other permanent mechanism (no kind, tag,
field, second key, migration or repair path).

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (what ends it) |
|---|---|---|---|---|
| Approval request | Unchanged from phase-6: domain label, op kind, nonce, the sign-request digest, grant id, sandbox id | proxd → the helper (stdin) → the token (as a SHA-256 digest) | RAM only | The life of the ask |
| Sheet text | Unchanged: sandbox label, recipe, destination, user or namespace, short key fingerprint, allowance id | proxd → the helper → the PIN prompt (Linux desktop), the banner | Not stored by Proxenos. The banner: Linux desktops keep notification HISTORY per the desktop (GNOME: until dismissed or logout; KDE: its history applet); macOS Notification Center: until dismissed or the system's limit | On screen for the ask's life; the history is the desktop's, outside Proxenos, cleared by the user or the desktop's own policy |
| The PIN prompt's text | The sheet line (Linux desktop) or Apple's own text (macOS); never the PIN | the helper → the prompt program / ctkd | Not stored | The prompt's life |
| The PIN | Digits | the human → the prompt program → the helper's RAM (`Zeroizing`) → VERIFY through pcsc-lite → pcscd's socket → pcscd (root) → its reader driver (libccid) → the card (Linux; the code security review's S14); the human → ctkd → whichever CryptoTokenKit token presents the enrolled public key (macOS: the helper selects the key by public-key equality across every token, P7-14 deviation (5), S19) | NEVER proxd. NEVER disk, with three exceptions: note 1's two, and APDU tracing (below). Never a Proxenos socket: pcscd's socket carries the VERIFY. pcscd's APDU tracing (`pcscd --apdu`, libccid's log level; off by default, root to enable) would journal it; the runbook's "never enable APDU tracing" is 7.4's. macOS: ctkd's cache, per G9. | Linux desktop: until the one VERIFY (zeroized as soon as it is sent; G2: a re-issued GENERAL AUTHENTICATE needs no fresh VERIFY); macOS: per G9 (operation or insertion); headless: no PIN is ever entered (`pin_required` before `ready`) |
| Factor signature | P-256 r‖s over the request | the token → the helper → proxd | RAM | Discarded after verification |
| Enrollment file (format 2) | format, kind, policy, SEC1 public key, created_at; serial, slot, firmware, attestation DER, issuer DER (public key, slot, serial, firmware and policy re-derived from the DER on every read, decision 18) | `enroll` → disk → proxd (read) and the helper (read) | `<state_dir>/approval/factors/yubikey_piv-<serial>-9c.json`, 0600 | Until removal or `--replace` |
| Approval rows | Unchanged fields; new STRING values: `factor_kind = yubikey_piv`, `factor_policy = pin_touch`, the six `factor_failure` values; the key fingerprint. The serial NEVER reaches a row (Q11) | proxd → the seat's audit chain | `audit_entries` | Permanent |
| pcscd's own logs (H) | pcscd / polkit journal lines naming the reader and the requesting uid, per the distribution's config | pcscd → the system journal | The journal | The journal's retention, outside Proxenos; the runbook names it |
| Helper stderr | Nothing (the protocol goes to stdout; stderr discarded) | — | — | None |
| Process arguments (the code security review's S17) | The sheet line (askpass's prompt argument, `notify-send`'s body); the factor file's path, whose name holds the token's serial (`<helper> sign <factor_file>`). No PIN, no key | proxd → the helper's argv; the helper → askpass's and `notify-send`'s argv; readable by every local uid for the process's life (Linux `/proc/<pid>/cmdline` unless `hidepid`; macOS `ps`, the helper's argv). The serial never reaches a row (Q11) but rides argv | Not stored by Proxenos | The process's life: the prompt's, the banner's (at most 1 s), the helper's ask |
| Ceremony artifacts (7.5's allowances) | The allowance manifests; the phone's diff screenshots | the operator → `results/transcripts/M7-*` | Git | Permanent |

**1. How the PIN stays off disk (Linux).** Before it reads a PIN, the helper
sets its core-file limit to one byte (it stays 0 where the hard limit is
already 0, Exception 1), clears its core-dump filter, and marks itself
non-dumpable (S1). Any askpass or pinentry the helper starts inherits the
limit and the filter, so if either process crashes at the one-byte limit, the
kernel aborts the core dump before any crash handler receives it (measured on
odin with systemd-coredump, 2026-10-16). If any of these steps fails, the
helper refuses to run; where the hard core limit is 0, it runs at a limit of 0
instead of one byte (Exception 1).

**Exception 1 (a host whose hard core limit is 0).** On a host whose hard
core limit is already 0, the limit stays at 0: a crash handler that honours
the limit (systemd-coredump) stores nothing, but one that ignores it (such as
Apport) can record the prompt's register state, which may hold PIN digits,
though never its memory, because the cleared filter excludes it; proxd warns
about this at startup or at its first ask.

**Exception 2 (GNOME's prompter).** pinentry-gnome3 doesn't collect the PIN
itself: gcr-prompter, which the desktop starts over D-Bus, shows the dialog
and holds the PIN too, so neither protection reaches it. Its core limit is the
desktop session's, not the helper's, so a crash handler can keep that
process's core: systemd-coredump when the session's limit allows one, and one
that ignores the limit (such as Apport) whatever it is. The helper reaches
pinentry-gnome3 only when none of the five askpass programs it tries first is
installed (`future/0305`).

On macOS the PIN goes to ctkd and never reaches the helper.
*Amended 2026-10-16 (the Astra pass, A1). S1 originally set a zero core
limit; see P7-7's close text.*

No approval artifact crosses a machine boundary. The fleet-scoped case
remains `future/0097`'s.

## Custody table

The SSH keys are unchanged. One new key per enrolled token: the PIV
factor key.

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Factor key: generation | The token, by `ykman piv keys generate … 9c` (ON the token: `enroll` reads it from GET METADATA's origin byte, and on Linux the token answers ATTEST, which an imported key refuses, G5; the stored leaf's signature is never verified, decision 18's trust note, so after `enroll` it proves nothing to the daemon; every sign re-reads the origin, S2 — corrected 2026-10-15, the code security review's S23, F3-1) | Non-extractable P-256; PIN ALWAYS + touch ALWAYS | No one; the token signs, the key never leaves |
| Factor key: at rest | Slot 9c | Hardware-held | The token's holder, with the PIN and a touch |
| Factor key: use | The token, per ask, after VERIFY and a touch | One signature over the pre-hashed request | A human with the PIN at the token |
| Factor key: backup / recovery | None on the key. Recovery = a second enrolled key (G6) or re-enrollment with a new key | — | The operator, locally |
| Factor key: invalidation | `--replace`, the file removed, the token lost, the slot regenerated (the metadata's public key then differs → `key_invalidated`; since S2 also a key the token reports imported or off PIN ALWAYS + touch ALWAYS) | — | — |
| The PIN | Human memory; the OS smart-card stack (macOS ctkd) or the prompt program's process (Linux desktop) | Plaintext in RAM for the stated retention; `Zeroizing` in our processes | The human and the token's verifier; in transit on Linux, pcscd (root) and its reader driver (S14; root already reaches the helper); on macOS, ctkd and whichever token presents the enrolled public key (S19: a second token presenting it could receive the PIN, never produce a signature that verifies); never proxd; never disk, with three exceptions: the prompt's register state where the hard core limit is 0 and the crash handler ignores the limit; a crash of a prompter the helper does not start (pinentry-gnome3's gcr-prompter, whose limit is the session's; `future/0305`); and, if an operator turns on pcscd's or libccid's APDU tracing (off by default; the runbook forbids it), the system journal (S14); the data inventory's note 1 |
| PUK and the management key | The operator, outside Proxenos (factory defaults on both keys as of 2026-10-12; the runbook's pre-enroll step changes the PIN and the PUK, and says why the management key may stay default: whoever holds it can only regenerate the slot, which `key_invalidated` already covers) | — | The operator only; a blocked PIN is recovered with the PUK outside Proxenos (the runbook says how, never the helper) |
| Attestation leaf + issuer | The enrollment file | Public DER | Anyone with the file; the LEAF's extensions are decoded and checked by the daemon on every read (decision 18); the issuer is stored as given; the chain is NOT verified daemon-side (deferred, `future/0242`) |
| Factor public key | The enrollment file; the rows carry its fingerprint | Public | Anyone |
| Nonce and signature | proxd RAM | Ephemeral | The daemon process |

No new secret is stored by Proxenos.

## Approval surface

Two surfaces, the plan-template's four questions for each.

| Question | The phone (the allowance, at ceremony time) | The seat (the ask, at use time) |
|---|---|---|
| What does the approver see? | Unchanged cards; the human-in-loop row names no factor — "each use needs a user-verified human approval at this seat, by any factor enrolled there" — which stays true as kinds are added (ruled 2026-10-13: "Yes, let's go generic"); the signed FORMAT is unchanged | The banner and (Linux desktop) the PIN prompt carrying proxd's sheet line; macOS's own PIN dialog with Apple's text; then a touch on a key with NO display at all |
| Can a compromised composer change what is signed without changing what the approver sees? | No: the rendered fields are the binding's fields (gortyn/1.1); the copy change is text only | Yes, trivially: the text is proxd's, and a compromised proxd can lie — ADR 0034 d2's residual, bounded by d3 (a touch only spends an allowance the phone already approved on its own screen); a compromised proxd needs no touch at all |
| Diff or inventory? | A diff | Neither: context, deliberately not diff-shaped; the touch confirms THAT the human was asked, never WHAT |
| Where does naming come from? | Approver-side: the phone's petnames | proxd's own records through the one rendering rule (O3); never a guest byte; the PIN prompt program renders the line as given |

The residual stated plainly, as the ADR does: a YubiKey has no display; a
human who touches it confirms presence and, with the PIN, identity, never
comprehension. Everything above exists so that a lying prompt cannot turn
that touch into authority the phone had not already granted.

## Disclosure

**Disclosure:** `changelog.d/<slug>.md` fragments in the commits that make
each change (section `Added`: the YubiKey factor on Linux and macOS, the
`proxenos-factor` helper in the Linux bundle;
`[approval].prefer_factor`; `Changed`: a Mac with both factors enrolled
tries Touch ID first unless `prefer_factor` says otherwise, the phone's
human-in-loop copy; a wrong PIN after the prompt spends a use); the
`0.30.0` release notes; the runbook `docs/user/yubikey-approval.md`; the
ADR 0034 amendment; the invariants delta. Build-side: Linux builds of the
workspace need `libpcsclite-dev`; the macOS helper build runs `cargo`
for the FFI staticlib before `swiftc`.

## Evidence

**Evidence:** 7.0 → clauses 1 + 2 (`M7.0`); 7.1, 7.3 → clause 3; 7.2a,
7.2b, 7.5 → clause 1; 7.4 → none (docs). A measured correction closes with
the classified prose-grep sweep (§Evidence plan).

## Session plan

The coordinator creates `gortyn/phase-7`, opens its integration PR DRAFT on
the first diff, and checks each accumulated head before another merge.
Builders work in their own worktrees, report handoff values to the
coordinator, and collect records only after a CI-green push. Every loop
names its end. Hardware windows on Thor (mac-dev) and Odin are reserved
with the operator: the 7.0 hardware day, 7.2a's real enroll, 7.5's legs.

| Wave | Session (kickoff) | Scope | Model | Why the cut |
|---|---|---|---|---|
| 1 | Review (`.claude/kickoff-gortyn-7-review.md`) | After merge: the Fable design review of this PRD → the operator's rulings on the NEW questions it raises (Q1–Q14 are settled) → Codex rounds (the operator's) until CLEAR | Fable; Codex | Before any append; the header's order |
| 2 | 7.0 (`kickoff-gortyn-7.0.md`) | The spike on mac-dev + odin-dev, the operator present; GO/NO-GO | Opus 5.5, operator | After CLEAR (the header's order); hardware decides the vocabulary |
| 3 | 7.1 (`kickoff-gortyn-7.1.md`) | Vocabulary, inert; the phone commit on top of T3 | Opus 5.5 | Needs GO; T3 is on `main` (`409e9003`) |
| 4 | 7.2a (`kickoff-gortyn-7.2a.md`) | The helper core + the Linux prompts | Opus 5.5, high | Needs 7.1's parse and G3 passed (else operator); closes only with G10 passed |
| 4 | 7.2b (`kickoff-gortyn-7.2b.md`) | The banner, the Mac mode, packaging | Opus 5.5 | Opens with the Mac mode (needs G9 passed, else operator); P7-12 and P7-15 land after 7.2a's crate merges |
| 5 | 7.3 (`kickoff-gortyn-7.3.md`) | Live, dark; the verdict path; `prefer_factor` | Opus 5.5, high | Needs 7.2a + 7.1 |
| 5 | Security review (`kickoff-gortyn-7-security-review.md`) | Code-complete review of 7.1–7.3; fixes | Fable (review); Opus 5.5 (fixes) | The ship gate |
| 6 | 7.4 (`kickoff-gortyn-7.4.md`) | Docs: amendment, invariants, runbook | Opus 5.5 | After the review's dispositions |
| 6 | 7.5 + close (`kickoff-gortyn-7.5.md`) | The legs, `M7.5`, `0.30.0` | Opus 5.5, operator | Push → green → collect → record |

~8–9 sessions in 6 waves. The first session that pushes (7.0's sub-PR, or
the coordinator's branch cut) opens the DRAFT integration PR. Every
background loop has a deadline or a stop command and is confirmed stopped
at the session's close.

## The invariants delta (drafted 2026-10-12; lands at 7.4, final at the close)

- **§Factor-signed grant plane**, the "Runtime approval consumes" paragraph
  gains: the enrolled set may hold more than one factor; selection is
  native-first by kind (`macos_secure_enclave`, then `yubikey_piv`, then
  file-name order), `[approval].prefer_factor` moving one kind to the
  front, and fallback happens ONLY before readiness, under ONE
  deadline and ONE sheet permit, the row naming the factor that answered
  `ready`; a factor's PIN never reaches proxd and never touches disk;
  helpers are resolved by kind beside proxd, never from `PATH`, the
  environment or a flag; every factor is user-verified at ENDPOINT scope
  (a YubiKey PIN + touch at the seat, Touch ID at the seat); format 1 is
  Mac-only and format 2 is every other kind, whose public key, slot,
  serial, firmware and policy the daemon re-derives from its attestation
  on every read and re-checks with the one two-arm refusal predicate and
  the decode's policy refusal (`attestation_refused`, D1 / #7); the
  four factor value sets'
  new values; the `unsafe` allow-list is AMENDED (operator ruling
  2026-10-13, verbatim "I want … the unsafe allow-list"; NORMATIVE text —
  this is the DRAFT 7.4 writes, never written here): the four workspace
  crates (`proxenos-ipc`, `proxenos-sandbox`, `proxenos-agent-entrypoint`,
  `proxenos-hcs`) stay; a SECOND enumerated list names the C-interface
  shims OUTSIDE the main workspace that link into a signed app —
  `ios/mesh-cert-ffi` (already shipping: the pre-existing, previously
  unlisted exception this amendment regularizes) and
  `macos/proxenos-factor-ffi` — under the same per-block `// SAFETY:`
  rule; a further shim is an amendment, never a quiet addition.
  `proxenos-factor` and `proxenos-piv-attestation` have no `unsafe`. The
  matching CLAUDE.md one-liner (draft for 7.4): "`unsafe` only in
  `proxenos-ipc`, `proxenos-sandbox`, `proxenos-agent-entrypoint`,
  `proxenos-hcs`, and the two out-of-workspace C-interface shims
  `ios/mesh-cert-ffi` and `macos/proxenos-factor-ffi`; each block has a
  `// SAFETY:`". The THIRD site 7.4 writes: `README.md`'s "How it's
  built" bullet ("except in four crates", `README.md:646`), since the
  invariant says the list is enumerated identically in README.md and the
  CLAUDE.md checklist (invariants.md `:3481-3483` at the review's base).
- **§The daemon launch-defaults config file**, the `[approval]` entry of
  the as-built `FileConfig` list gains `prefer_factor` (gortyn/phase-7:
  one kind name, file-only, unknown refuses startup, absent = native-first).
- `.claude/rules/mesh.md`: the one-line headline gains "(or a YubiKey PIN +
  touch at that seat)" and "fallback only before readiness".
- The proto comments at `audit_events.proto:825-828` and `:899-901`
  list the new values.

## The ADR 0034 amendment (draft; ONE, at the close)

*Amended 2026-MM-DD (gortyn/phase-7; its PRD's decisions 1, 5, 6, 7, 8).*

- **Decision 2.** A YubiKey PIV key behind PIN + touch is at the screenless
  tier, as the ADR already says; the desktop prompt's text and the banner
  are the daemon's — context, not a trusted display. Human-in-the-loop is
  a person AT the seat: no session PIN over SSH, no headless mode.
- **Decision 6.** gortyn/phase-7 uses PIN + touch at ENDPOINT scope only
  (the seat's own sandboxes); whether PIN + touch licenses fleet scope is
  the decision of the phase that adds `phone_signed` registration and
  re-presents peer-bound records. The PIN's cadence is the platform's:
  per ask where the helper verifies (Linux desktop) and per [operation |
  insertion — G9] on macOS;
  the token's policy is PIN ALWAYS in every case (Q9).
- **Decision 8.** Six factor-failure values are appended under
  `approval_failed`: `token_absent`, `token_busy`, `smartcard_unavailable`,
  `pin_required`, `pin_wrong`, `pin_blocked`. A wrong PIN after readiness
  is an answered ask that spends; before readiness nothing is spent.
- **Decision 9.** Strings only: the factor kind, policy and the failure
  values are new VALUES of the existing fields; the factor recorded is the
  one that answered `ready`. The token's serial is not recorded (Q11).
- **Custody consequence.** The PIN is held by the OS smart-card stack, the
  prompt program and, on Linux, the helper until its one VERIFY; never by
  proxd, and never on disk, with three exceptions: the prompt's register state
  where the hard core limit is 0 and the crash handler ignores the limit; a
  crash of a prompter the helper does not start (pinentry-gnome3's
  gcr-prompter, whose limit is the session's; `future/0305`); and, if an
  operator turns on pcscd's or libccid's APDU tracing (off by default; the
  runbook forbids it), the system journal (the code security review's S14).
- The body's "Status stays Draft" sentence (`0034:30`) is corrected to the
  as-built status.

## Considered alternatives (recorded to avoid re-litigation)

- **The PIN in the enrollment file.** A secret on disk the daemon can read;
  ADR 0034 assumes the daemon compromised. Rejected.
- **Touch-only (`touch` policy, no PIN).** Presence, not a user-verified
  factor (ADR 0034 d6); a stolen plugged-in token approves. Rejected
  without the appended loosening field, which this phase does not add.
- **A PIN cached inside proxd** (an IPC `unlock` tag). A new tag and a
  secret in the daemon. Rejected.
- **The `yubikey` crate.** Pulls `pcsc` plus a large surface this phase
  does not use; six APDUs replayed from recordings are smaller and
  reviewable. Rejected (H: revisit if the APDU module exceeds ~400 lines).
- **FIDO2 / CTAP.** A new op kind and verify path; raw CTAP needs admin on
  Windows. Rejected; a `yubikey_fido2` kind later would be an append.
- **A `proxenos-factor unlock` session** (the planning design had it
  everywhere; the 2026-10-05 ruling made it headless-only; the prep draft
  warranted it on odin-dev being headless). Rejected 2026-10-12 on
  principle: human-in-the-loop is one person at the seat, and a PIN typed
  over SSH while someone touches the key splits that person in two. A
  headless seat refuses `pin_required` before `ready`, nothing spent;
  no `future/` item.
- **A text-first protocol version 2** (Q2, rejected 2026-10-12): proxd sends the
  DRAFT sheet before readiness so the PIN can be verified with the text in
  view and spend nothing when wrong. It buys that only on Linux desktops;
  on macOS the dialog is inside the signing call, so it buys nothing;
  it adds a protocol version per helper kind and a state-machine phase
  with both orderings to test. Rejected by default.
- **A pre-`ready` generic PIN on Linux desktops** (Q2, rejected 2026-10-12): spends
  nothing on a wrong PIN, blind entry, inconsistent with macOS. Rejected
  by default.
- **Raw PC/SC on macOS with a helper-drawn prompt** (Q9, rejected 2026-10-12):
  per-ask PIN guaranteed; against the OS-prompt ruling; needs G4. Rejected
  by default.
- **PKCS#11 (OpenSC / ykcs11).** A third library on every Linux seat,
  with its own module-path configuration and its own update cadence,
  between proxd and the card; six replayed APDUs are smaller and
  reviewable. Rejected on the library alone (the "a config key" argument
  is withdrawn since Q13 accepted one).
- **A serial field on the rows** (Q11). Permanent, no named consumer; the
  file carries it. Rejected 2026-10-12.

## Rulings (2026-10-12; the defaults stand except Q10, rejected, and Q13, replaced)

The session's report (a `.claude/` scratch file, git-ignored, not in the
tree) carried each with its trade-offs in prose; the prose that survives is
§Locked decisions + §Considered alternatives. In the order the operator asked;
each default was ruled on 2026-10-12 and is now the locked decision cited:

- **Q2 — PIN before context.** Default: decision 6. Alternatives: the
  text-first protocol v2; a pre-`ready` generic PIN on Linux desktops.
- **Q9 — what `pin_touch` promises** (the side agent's caching note).
  Default: decision 7. Alternatives: raw PC/SC per-ask PIN on macOS;
  unplug between asks; per-insertion everywhere, said in the copy.
- **Q10 — build `unlock` this phase?** Default was yes; the operator
  ruled NO on principle (decision 15, §Alternatives): human-in-the-loop
  is a person at the seat. The draft's warrant had rested on odin-dev
  being headless, which it is not.
- **Q11 — the serial on a row?** Default: no.
- **Q12 — the d6 tension.** Default: endpoint scope now; the amendment
  says PIN + touch MAY go fleet-wide later.
- **Q1-b — Mac enroll's attestation input.** Default: `ykman piv keys
  attest` output passed in. Conditional by design: G4 decides whether raw
  APDUs through `TKSmartCard` are possible beside CryptoTokenKit; if so,
  dropping the `ykman` step is 7.2b's kickoff-level choice (the Mac enroll is
  P7-14's), not a re-ruling.
- **Q4, Q5, Q6, Q7, Q8** — the kickoff's defaults (decisions 13, 14, 12, 9, 5).
- **Q3** — settled by the release-readiness PRD: a wrong Mac PIN spends.
- **Q13 — factor preference** (raised by a side agent after the PR
  opened). The draft's token-first constant would have changed a Mac
  operator's everyday Touch ID approvals whenever the key was plugged in.
  Ruled: native-first default + `[approval].prefer_factor` (decision 16).
  Alternatives: the token-first constant; native-first with no key.
- **Q14 — one token, many seats** (the operator's point: the YubiKey is
  the one factor that travels). Ruled: stated as decision 17 with the
  generate-once rule; still endpoint scope.
- **Q15 — wrong-PIN retries per ask** (the design review's round 1,
  2026-10-12). Ruled (a): ONE VERIFY per ask on Linux — a wrong PIN ends
  the ask `pin_wrong`, spent, no re-prompt (decision 6; P7-7; L1's arm).
  Alternative: re-prompt to the retry limit inside the ask (Touch ID's
  `not_matched` shape) — forgiving, but one ask could block the PIN.
- **Q16 — where the Mac enroll reads serial, firmware and the policy**
  (the design review's round 1, 2026-10-12). Ruled: the attestation
  certificate's Yubico extensions, decoded by ONE Rust function the
  daemon runs on every read, the Linux helper cross-checks against the
  APDUs, and Swift never parses (decision 18, with the operator's
  code-isolation ask: the `mesh-cert-ffi` pattern named as the option).
  Alternative: GET METADATA on the Mac too — the whole Mac enroll becomes
  G4-conditional.
- **Q17 — the Mac enroll's inputs and decision 18's home** (the design
  review's round 2, the fixer's finding, 2026-10-12). Ruled: the proposal —
  the decode in a NEW small crate `proxenos-piv-attestation`; the
  `proxenos-factor-ffi` staticlib BUILT this phase and linked into the Swift
  helper by the existing build script, so the Mac enroll refuses before
  writing and fills every field; the issuer DER a Mac input from `ykman piv
  certificates export f9`. Alternative: no FFI, `--firmware` from `ykman`,
  the daemon's first read as the enforcement (decision 4's "before
  writing" Linux-only) — rejected.
- **The Mac one-dialog rule** (the round-2 pre-check's finding, raised to
  the operator by a side agent, 2026-10-12). Ruled: keep (a) as written —
  one `SecKeyCreateSignature` per ask, a second call only if G9 shows a
  silent cached-PIN re-sign; if G9 shows per-operation PIN with no silent
  re-sign, OR a dialog that re-asks in place to the retry limit (one call
  could then block the PIN), 7.2b's kickoff puts (a) vs (b) (re-prompt to
  the deadline, Linux parity, several dialogs per ask) back to the
  operator with the measurement. Reversible: helper behaviour only.
- **The macOS signing-files enforcer** (raised by the design review at
  Q17's isolation, 2026-10-13; relayed by the coordinator, verbatim: "Yes,
  7.2b deliverable makes sense for the enforcer"). Ruled: a 7.2b
  deliverable (P7-15) — a byte-pin over the attestation crate, the FFI
  crate and the Swift wrapper in its own file (`FactorFFI.swift`, so
  `main.swift`'s other edits never fire it), the iOS `SIGNING_FILES`
  pattern with a mutation twin. Alternative: review-only (the security review's lens)
  with no enforcer — rejected, since the isolation's point was a
  stricter, enforced bar. Its trigger (the coordinator's design finding,
  2026-10-13; the operator, verbatim: "I'm good with the recommendation.
  This may get added to CI later but not yet.", and in the review session:
  "To be clear, yes, option a) for now"): HAND-RUN like the iOS
  enforcer, the base ref as arg 1 (the integration branch during the
  phase, `main` after the close), in the pre-push review round and by the
  security review; an intended change lands with its FAIL line in the
  commit body; CI runs ONLY the mutation twin. Rejected: a PR-lane pin
  with a label escape (no such mechanism exists; the merge queue carries
  no labels and its base is `main`, so the phase-close PR would go red by
  design); a PR-lane pin only for base-`main` PRs (red at the close,
  needs the escape anyway).
- **D1 — the daemon's read re-applies enroll's refusals** (the `/review
  medium` on PR #615, 2026-10-13; the operator, verbatim: "I want the
  shared check for D1, and the unsafe allow-list."). Ruled: ONE refusal
  predicate in `proxenos-piv-attestation`, applied by `enroll` before
  writing and by `read_enrolled` on every read after the disagreement
  check; the imported-key and duplicate-slot refusals stay `enroll`-only
  (decision 18, decision 4, P7-2). Alternative: narrow "re-checks
  everything" to "re-checks agreement" — rejected (it leaves the
  hand-written-file hole). **Narrowed the same day** (the `/review delta`'s
  #1/#2; the operator: "Yes on everything else"): TWO arms — firmware ≥
  5.3 and slot == 9c — no `expected` parameter; serial == the name is the
  disagreement check and `--serial` at enroll; the policy pair is refused
  inside the decode for both callers; one discriminating read-time test
  per arm (the proposed serial and policy arms could never fire at read).
- **The `unsafe` allow-list** (the same review's operator item: the FFI's
  `unsafe` sits outside the four-crate list while the invariants say "no
  other crate", and `ios/mesh-cert-ffi` was already a silent exception).
  Ruled (the same words): the four workspace crates stay; a SECOND
  enumerated list names the out-of-workspace C-interface shims that link
  into a signed app — `ios/mesh-cert-ffi` and `macos/proxenos-factor-ffi`
  — under the same per-block `// SAFETY:` rule; a further shim is an
  amendment. NORMATIVE: drafted in §The invariants delta (with the
  CLAUDE.md one-liner) for 7.4 to write; nothing in `invariants.md` or
  CLAUDE.md changes in this PR. **When it lands** (the delta's #6, ruled
  2026-10-13, verbatim: "We can defer the unsafe until 7.4; I'm not
  concerned about it existing ephemerally in the feature branch"): the
  amendment stays 7.4's — sub-PRs land on `gortyn/phase-7` and `main`
  moves once at the close, so `main` never carries the shim's `unsafe`
  un-amended; the ONE constraint: 7.4's amendment is on `gortyn/phase-7`
  before the phase-close PR to `main` merges (the 7.4 row; the close).
- **`attestation_refused`** (the delta's #7, ruled 2026-10-13, "Yes"):
  a read-time refusal of a file whose JSON AGREES with its attestation
  but whose attestation fails the predicate or the decode's policy
  refusal gets its own appended `Rejected` string, `attestation_refused`,
  never `KindDataMismatch` ("the JSON disagrees"); the appended rejection
  strings are THREE (`BadToken`, `KindDataMismatch`,
  `AttestationRefused`) — the thesis and the gortyn README say so.
  Alternative: reuse `KindDataMismatch` — rejected (append-only vocab:
  choosing later costs an entry anyway, and the row would misname the
  fault).
- **The build script joins the pinned set** (the delta's #5, ruled
  2026-10-13, "Yes"): `scripts/build-approval-helper-macos.sh` is pinned
  beside the attestation crate, the FFI crate and `FactorFFI.swift`,
  because it is the link line that decides what the helper binds; the pin
  still holds one way only, and the pre-push review round checks that
  `main.swift` declares no FFI binding (a process line, no new check).
- **A YubiKey seat's timeout** (7.0 G2's question for 7.4, put after the
  close, 2026-10-13; the operator, verbatim: "Yes, I think that makes
  sense. 15s is too short for a PIN entry (fine for touchid/windows hello
  though probably)"). Ruled: 7.4's runbook tells a YubiKey seat to keep
  `timeout_secs` at 30 or more (the default is 30): the 15 s option holds
  one 14.5 s touch window and leaves a typed PIN a few seconds. The set
  {15, 30, 60, 90}, its default and other factors' guidance are
  unchanged. Alternative: no YubiKey-specific line — rejected (a PIN
  entry does not fit 15 s). *(2026-12-27: a request that waits out the time
  after a decline can leave its prompt only seconds, at any timeout:
  `future/0334`.)*

## Risks

- **logind absent or answering "no session" with a person present** (a
  container seat, a non-systemd distribution, a user service that cannot
  see the session). Safe (every ask refuses `pin_required` before `ready`,
  nothing spent) but silent: the runbook's "why does the YubiKey never
  ask" entry starts with `loginctl show-session`; G10 measures odin's
  five states so the check is pinned to readings.
- **pcscd absent or polkit refusing on servers.** Noticed by G3 and
  `smartcard_unavailable` before `ready` (nothing spent, the row
  `approval_failed`). Bounded by the runbook's rule file.
- **The Linux build dependency.** `libpcsclite-dev` on every Linux CI
  image and on odin's SHARED base image (a box-contract change, stated in
  the docs with its in-repo assertion). Noticed by the first 7.2a push;
  bounded by the target `cfg`s, which keep the build dependency Linux-only:
  `proxenos-factor` is a workspace member built on every target (its entry
  point refuses off Linux), `pcsc` links `PCSC.framework` on macOS and is
  named nowhere on Windows (corrected 2026-10-15, the code security
  review's S23, F8-5).
- **Card contention.** `gpg-agent` is installed on mac-dev; scdaemon or
  yubikey-agent holding the card is `token_busy` before `ready`. The
  runbook names the exclusive-holder cases.
- **The touch window vs the deadline.** ~15 s (H) against 15–90 s; G2
  decides the re-issue loop; the 15 s option may be too short for a
  YubiKey and the PRD will say so if measured. (Measured 2026-10-13, 7.0
  G2: 14.46–14.49 s, N 20. At the 15 s option one touch window fits and no
  re-issue does; 30 s holds two, 60 s four, 90 s six (the GAs that finished
  inside each deadline; the harness's loop, with no outside deadline,
  overran every one — 15 s ended at 29.0 s; under the runner's deadline
  kill the ask ends on time, but a GA killed mid-window leaves the card
  busy for the next ask). An abandoned ask
  holds the card for the rest of its window: the next connect waited
  11.5 s on macOS and on pcscd alike, then worked. The deadline also
  covers the PIN: macOS's PIN dialog stayed open 4.9–10.8 s for a correct
  entry (N 7, G4 + G9) and a whole ask — dialog, PIN, touch — took
  7.0–13.1 s (N 5),
  so 15 s leaves a typed PIN only a few seconds of slack; a typed PIN at
  a Linux askpass is unmeasured (7.2a's real enroll + sign). Ruled
  2026-10-13: 7.4's runbook tells a YubiKey seat to keep 30 s or more —
  §Rulings.)
- **CryptoTokenKit PIN caching** (decision 7). G9 decides what macOS's
  cadence is; the copy never over-promises.
- **The macOS banner from a bare binary** (decision 9).
- **Operator hardware time.** The spike, 7.2a's real enroll and 7.5 need
  the operator at two machines with two keys.
- **The dedicated key** (serial 39070350) is IN HAND since 2026-10-12
  (both keys' `ykman piv info` read that day, §7.0), so no spike arm
  waits on hardware; the destructive arms name 39070350 and no other.
- **A `cfg(unix)` leak** from the widened module gates: the Windows lane
  is the instrument; `gate.sh win` locally before every push.
- **An attestation-read policy on macOS** (decision 18's trust note).
  Until the chain is verified, a Mac row's `factor_policy` rests on the
  attestation DER the operator passed in; bounded by the daemon-uid
  requirement (no new authority); Linux cross-checks the token for files
  `enroll` wrote, and every sign reads the token's policy and origin
  (amended 2026-10-15, the code security review's S2); on a G4
  pass the Mac enroll does the same by default (7.2b's kickoff-level
  choice, a stated deviation if dropped).
- **Rollback.** Every append is inert without a helper beside proxd; a
  seat rolls back by removing `proxenos-factor` (Linux) or the format-2
  file; a `0.29.0` daemon refuses format 2 and keeps Touch ID. A
  `prefer_factor` line BLOCKS a rollback below `0.30.0`: `[approval]` is
  `deny_unknown_fields`, so a `0.29.x` daemon refuses to start on it —
  remove the line before downgrading (the runbook's `prefer_factor`
  section says so, as the Touch ID runbook does for the whole table).

## Deferred (named)

- **Fleet scope**: `phone_signed` registration; PIN + touch at fleet scope;
  re-presenting peer-bound records (phase-6 §Additivity's second
  consequence); the tenant's `prompt_unavailable` becoming askable.
- **Attestation-chain verification** daemon-side (Yubico's root pinned;
  `future/0242`, hardening, minor, not a release gate — the prerequisite of
  the fleet-scope item above; its triggers: fleet scope, a G4 failure or
  7.2b dropping the Mac cross-check, the phase close as a re-assessment) —
  lands in decision 18's one function, so the daemon gets it on every read.
- **Windows**: the Smart Card KSP factor and G11 (the successor phase after
  gortyn/phase-8); Windows Hello only if H0 finds P-256 r‖s.
- **`future/0097`** (needs the `Publish` source); **`0168`**; **`0171`**.
- **The factor list in the desktop app** (T4).
- **Recovery ergonomics**: a PUK flow inside the helper (never; the runbook
  points at `ykman`).

## Size and sessions

Re-derived from phase-6's measured over-run (2–3× the bottom-up estimate;
tests at ~3:1). Bottom-up: 7.1 ~350–550 prod / ~700–1,100 test (decision
18's decode function and its read-time check, ~100–150 / ~200–300, added
2026-10-12); 7.2a
~620–1,000 / ~1,500–2,500 (the APDU module and its replays; the prompt
discovery and the live-session check with its ten-reading matrix, moved
from 7.2b); 7.2b ~180–300 / ~250–450 (+ Swift ~150–250; the `unlock`
session's ~150/~350 removed by the Q10 ruling; the `proxenos-factor-ffi`
staticlib, its header and build step ~100–150 / ~100–200 added by Q17); 7.3 ~250–400 / ~1,000–1,600 (`prefer_factor`'s ~50/~100 included);
review fixes ~13 %. Bottom-up sum: Rust ~1.4–2.25k production,
~3.45–5.65k test.
**The figure this PRD carries applies the multiplier phase-6 carried for
itself (`phase-6-touch-approval.md:5010-5012`, "phase-5's over-run
applied": ~1.5–1.7× its bottom-up for production, ~2.3–2.7× for tests —
ASSUMED to hold here until the 7.0 close measures the APDU module) and
the ~13 % review share (`phase-6-touch-approval.md:5008`, #414): Rust
~2.4–4.3k production and ~9–17k test, Swift ~250–450, scripts/CI
~100–200, docs ~800–1,200; ~8–9 sessions in 6 waves** (§Session plan; the
session count comes from the
milestone cuts, not from the line figure), plus the operator's hardware
day and the 7.5 legs. The 7.0 spike's close re-derives this figure from
the APDU module's measured size. (Re-derived 2026-10-13: the spike's APDU
module `spikes/piv-approval/src/piv.rs` is 343 code lines, logging
included, and the helper's flow on it ~110 more — ~450 spike-grade lines for
what 7.2a's bottom-up prices at ~620–1,000 production lines together with
`enroll`, the prompt discovery and the live-session check; inside the
range, so the figure stands.)

## Review record

### Fable design review, round 1 — 2026-10-12 (an independent session, against `main` `49fc7d25`, the #603 merge)

**Verdict: FINDINGS** — no blocker, no major; 11 `patch` (minor and nit:
F1–F5, F7–F12 — the slot F6 became Q16 when its fix proved to be a
design change, so there is no F6; the earlier "12" was a count error,
corrected 2026-10-13 at the `/review`'s P5), 2 `design` (Q15, Q16, put
to the operator with no text written until ruled). Every code anchor in §References and every `cited` claim in the
five PR-round fix commits (`f4fb8ecc`, `13101d74`, `03deff3c`, `c2deafbb`,
`d68f45df`) was re-resolved at the merge commit and holds; the counts
match the tree (registered audit kinds 60, `AGENT_REQUEST_REASONS` 45,
`DenyReason` 16, `FACTOR_FAILURES` 8, `Rejected` 18); the §Size arithmetic
re-derives. The display passage of decision 6 was read under the scope
ruling only: nothing found shows an approval without a person present or a
wrong spend or count; one note is recorded "G10 decides" and changes
nothing. By lens:

1. **Additivity and the spend rule.** F1 (`patch`): the `audit` posture's
   would-be ask was unstated under selection → decision 5's "At `audit`"
   bullet (`would_ask`, `ask.rs:499-507`: the set, no helper, one use). Q15
   (`design`, below): wrong-PIN retries per ask. F2 (`patch`): G9 gains the
   wrong-PIN-at-the-dialog arm.
2. **The vocabulary.** F3 (`patch`): P7-1's discriminator adds
   `FactorFailure::from_helper` for the six (`helper_may_report`,
   `approval.rs:213-215`). F4 (`patch`): P7-2 names `Malformed` for a
   format-2 file with a format-1 blob and for the flipped pin's "V1 body
   with `format: 2`" row.
3. **Helpers and trust.** F5 (`patch`, flagged for the operator's veto,
   kept): `sign <file>` is spawned the same way on both platforms
   (`runner.rs:187-189`); both formats name the kind inside the file;
   `--kind` stays on `enroll` only. Q16 (`design`, below): the Mac enroll's
   serial / firmware / policy source. F7 (`patch`): G2's "reset" is a
   card-level reconnect, never `ykman piv reset`. F8 (`patch`): G5's
   import arm names 39070350. F9 (`patch`): G3 and G4 state a PASS line.
4. **The config key.** No findings: `Settings::resolve` runs on every
   platform (`main.rs:226`), `FactorKind::from_str_exact` is
   platform-neutral, the guard test (`approval.rs:285`) extends as
   stated, the rollback block is pinned to `config.rs:105`.
5. **Milestone ownership and evidence.** Every P7 item is under exactly one
   milestone; the P7-13 exception is stated. F10 (`patch`): the 7.2b row
   names G10's hold on the Linux banner's evidence. F11 (`patch`): 7.2b
   opens with P7-14 and lands P7-12 / P7-15 after 7.2a's crate merges.
6. **Multi-seat and multi-factor.** No findings; noted: the Mac file name
   `macos_secure_enclave.json` (`main.swift:41`) sorts before
   `yubikey_piv-*`, so even file-name order is native-first.
7. **Overclaims and anchors.** F12 (nit): `main.rs:233` → `:234`. "G10
   decides", unchanged: decision 6 states the GNOME / Plasma 6 compositor
   placement and the SDDM / GDM leader as fact while their fix commits mark
   them `assumed`; the passage is labelled CANDIDATE and G10 measures
   `Leader` and its owner, which covers it.
8. **The umbrella's consistency.** The five supersession notes
   (`release-readiness/README.md:260`, `:836`, `:854`, `:872`, `:1061`) say
   what this PRD says.

The G-gates, each: G1 ✓ · G2 calibration (F7) · G3 criterion F9, hold ✓ ·
G4 criterion F9 · G5 ✓ (+ F8) · G6 ✓ · G7 ✓ · G8 ✓ · G9 ✓ (+ F2) · G10 ✓ ·
G11 ✓.

### Fable design review, round 2 — 2026-10-12 (the reviewer's end-to-end read of round 1 and the rulings; the local fixer pass; the read-only pre-check)

**Verdict: FINDINGS** — no major. The reviewer's read: four minors (the
Swift helper does read the attestation's public key, through Apple's
`SecCertificate`; `public_key_sec1_hex` among the daemon's checks; the
Linux cross-check is at `enroll`, readiness check 5 covers the key; the
Warrant row names the direct `x509-parser` edge). The fixer pass
(`/code-review medium --fix`): seven findings, five kept (the slot from
the subject CN; `x509-parser` over `asn1-rs` / `der-parser`, not the
RustCrypto `der`; the `proxenos-factor` → `proxenos-grants` edge FLAGGED —
superseded by Q17: the helper does NOT depend on `proxenos-grants`;
the Swift raw-APDU rule conditional on G4; Q15 pinned to one PIN ENTRY —
a re-VERIFY from the retained PIN if G2 requires it, never a second
prompt), one part-reverted (the retry count keeps its §7.0 cite), one
settled by the readiness narrowing, one left open as **Q17** (the Mac
enroll's `firmware` / issuer-DER source and decision 4's refuse-before-
write under decision 18 — a design gap; the operator's). The pre-check
(lens: ADR 0034 d4/d9 + the invariants' runtime-approval paragraph):
three minors, all applied — the re-VERIFY wording carried to §The
normative surface and P7-7; the Mac helper's touch-timeout behaviour
stated in the same state as Linux (one `SecKeyCreateSignature` per ask,
a second call only on G9's cached-PIN reading, never a second dialog;
wrong-PIN arms in P7-14 and L2; G9's touch-expiry reading); all five
re-derived values named at every site with a "public key ≠ the
attestation's key" arm in P7-2.

### Fable design review, round 3 — 2026-10-12 (the final read-only pre-check on the rulings' text; the operator AWAY)

**Verdict: FINDINGS — 2 MAJOR, 6 minor, all in the reviewer's own
rulings text (fix-introduced), none in a ruling.** The loop stopped on the
MAJORs; the `rr-arbiter` ruled (verbatim): "RULING: PROCEED … on both, as
`patch`-class corrections of the reviewer's own text (neither adds a
check, dependency, platform behaviour or normative claim; neither touches
invariants.md/CLAUDE.md/an ADR; no spend, row, vocabulary or file-format
change)" — listed here for the operator's veto and **RATIFIED by the
operator on 2026-10-13 (~00:20 PDT, relayed by the coordinator, verbatim:
"I ratify them" — PC3-1 and PC3-2 both)**; the arbiter's operator checks
stand as the operator's own checklist: (a) `ykman piv certificates export f9 - | openssl x509
-noout -subject -text` on either key confirms the f9 subject is not
"YubiKey PIV Attestation 9c" and carries no `.3.8`; (b) the one-dialog
re-put has two triggers and ruling 5's line is unchanged; (c) the round-3
diff adds no issuer check and no format-2 field change; (d) the G4
cross-check stays a kickoff-level choice.
1. **MAJOR PC3-1** — three sites sent the ISSUER DER through decision 18's
   one function, which requires a slot CN and the `.3.8` policy the f9
   device certificate lacks (every genuine enroll would refuse) → only
   the LEAF is decoded; the issuer is stored as given, unverified, until
   chain verification lands (decisions 3 and 18, the Linux crate, Swift,
   P7-14, the custody row).
2. **MAJOR PC3-2** — decision 6 said a Mac ask "cannot block the PIN by
   itself" as fact while G9 measures whether the dialog re-asks in place
   → conditional on G9, and "the dialog re-asks to the retry limit" is a
   second trigger returning (a) vs (b) to the operator (decision 6,
   §Rulings; ruling 5's record line unchanged).
3. minors: PC3-3 the FFI build/link step, its lock and dependabot entry
   are P7-14's (the PR lane builds the helper on every PR, `ci.yml:684`),
   P7-15 keeps the Linux shipping; PC3-4 decision 3 restated per Q17 —
   three inputs, the FFI the only attestation parser, `SecCertificate`
   dropped; PC3-5 the four cross-check sites agree: on a G4 pass the Mac
   `enroll` runs it by default, 7.2b's kickoff-level choice, a stated
   deviation if dropped; PC3-6 the FLAG paragraph names the helper's real
   deps (`pcsc`, `zeroize`, `sha2`, `p256`, `serde` / `serde_json`) and
   limits "not `proxenos-grants`" to the helper; PC3-7 the "signing-file"
   claim for `main.swift` is dropped — no byte-pin enforcer exists for
   `macos/` and none is added (SUPERSEDED 2026-10-13 by the enforcer
   ruling: 7.2b adds one over the wrapper's own file; this line is the
   as-built record of round 3); PC3-8 the `/macos/proxenos-factor-ffi`
   dependabot entry is named (`scripts/check-lockfiles.sh:36-44`).

### Round 3's narrowed delta pre-check — 2026-10-12: **CLEAR** after two minors

Two minors on the round-3 text, folded into the CLEAR commit (the cap
allows no further round; small minors are fixed, not filed): the FLAG
clause had called `pcsc` a workspace dep (it is the new, flagged one);
the FFI's dependabot entry is the security-PRs-ON cargo entry (the file's
rule: CI builds it on a PR — the `macos` job builds the helper on every
PR), not the no-PR entry `/ios/mesh-cert-ffi` sits in. **Verdict: CLEAR**
— every ruling to that point carried to every site (the 2026-10-13
rulings that followed — the enforcer, its trigger — are recorded in
§Rulings and dated where they supersede round-3 text); no `assumed` claim stands as
normative text; every one-platform statement names the other platforms'
state; nothing contradicts ADR 0034 d4/d9. The round-3 corrections were
ratified by the operator on 2026-10-13 (above).

### The operator's rulings — 2026-10-12 (round 1, in session)

Each put in prose first — options, pros and cons, impacts, one-way-door
nature — then ruled one at a time.

1. **The plan and the twelve patches — RULED: as written** [the
   operator's words verbatim; eleven were written, F1–F5 and F7–F12 — F6
   never existed, see round 1's P5 correction of 2026-10-13],
   F5 kept (no
   `--kind` on `sign`; the operator was offered the veto).
2. **Q15 — RULED: (a), ONE VERIFY per ask** (the recommendation). Where it
   landed: decision 6 (dated), §The normative surface's readiness
   paragraph, P7-7, decision 12's L1 wrong-PIN arm, §Rulings.
3. **Q16 — RULED: the proposal plus the code isolation** (the operator's
   question: can the trust-critical part be excised and locked down like
   the iOS app's Rust FFI; the review session answered with decision 18's
   one function, daemon-checked on every read, the `mesh-cert-ffi` pattern
   as the named FFI option, and the trust note). Where it landed: decisions
   2, 3 and 18 (new), §The normative surface (grants, `enrollment.rs`, the
   crate, Swift, the FLAG paragraph), G4 and G5, the 7.1 row, P7-2, P7-8,
   P7-14, the data inventory, the custody table, §Deferred, §Risks, the
   invariants delta, §Rulings, §Size.
4. **Q17 — RULED: the proposal** ("keep the recommended", 2026-10-12, as
   the operator left): the new small crate, the FFI built this phase, the
   f9 issuer as a Mac input. Where it landed: the thesis, decisions 4 and
   18, §The normative surface (the grants paragraph, the new crate, the
   Linux crate, Swift, packaging, the FLAG paragraph), the 7.1 and 7.2b
   rows, P7-14, P7-15, §Disclosure, the Warrant table, the invariants
   delta, §Rulings, §Size.
5. **The Mac one-dialog rule — RULED: keep (a)** (the recommendation; G9
   re-puts it with the measurement if the PIN is per-operation with no
   silent re-sign). Where it landed: §Rulings; decision 6 and P7-14 as the
   round-2 delta wrote them.

### Code-complete security review — 2026-10-15 (the ship gate over 7.1–7.3)

Recorded in [`phase-7-code-security-review.md`](phase-7-code-security-review.md):
`gortyn/phase-7` at `2e62b1ca` against `c5e01fae`, an Opus 5.5 orchestrator
over 16 finder runs (14 on Fable 5.1), 10 Opus 5.5 attackers and 8 Opus 5.5
verifiers. No critical, no major; 18 minor, 2 downgraded to nit, 3 nit rows,
5 refuted. The operator approved every disposition on 2026-10-15. The
behaviour fixes land on `gortyn/7-security-fixes` (a sub-PR after the
record), each pinned and proved red under a splice of its fix; the DARK
switch stays Dark until every disposition that precedes the flip lands
(that sub-PR merged, the items owed by 7.4 landed, S6 and S7 measured and
dispositioned). Where a fix changes a stated fact (decision 6's step (1),
S3; decision 18's trust note, S2), the fix sub-PR amends the text, dated.
*Amended 2026-10-15:* the fixes as landed are ten behaviour fixes in thirteen
commits (S1 in two, S8 in three), one test commit and one doc commit; S6 and S7
were measured on mac-dev (2026-10-16 03:58Z and 03:48Z) — S6 confirmed
and fixed, S7
confirmed and named a G-item for 7.5 — and the record's §Fixes as landed
lists each fix, its pins and its splices.

## References

- ADR 0034; ADR 0029 (d6: mint-on-demand stays with the live channel).
- The gortyn/phase-6 PRD (§Locked decisions, §Additivity, §6.0, the
  required blocks, §The invariants delta) and its code security review.
- The release-readiness PRD §T5, §Defaults, §Rulings 2026-10-05.
- `future/0063` (role 3), `0097`, `0168`, `0171`.
- Code anchors at `d3fedc74`: `crates/proxenos-grants/src/approval.rs`
  (:43, :80, :86, :105, :114, :140, :159, :184, :380, :405);
  `crates/proxenos-grants/src/verify.rs:968-975`;
  `crates/proxenos-daemon/src/grants/signing/ask.rs` (:14-45, :164, :845);
  `crates/proxenos-daemon/src/approval.rs:22-40, :162`;
  `approval/runner.rs:7-17, :51, :54, :77-87`; `approval/enrollment.rs:68-84,
  :156, :245-248`; `main.rs:224-236`; `macos/proxenos-approval/main.swift`
  (:43, :190, :226-242); `ios/ProxenosRoot/ProxenosRoot/GrantDiff.swift:549-558`
  (`:541-563` after gortyn/7.1);
  `crates/proxenos-grants/tests/integration/approval_table.rs:349-371,
  :382-389`; `crates/proxenos-daemon/src/approval/enrollment_tests.rs:218-227`;
  `proto/audit_events.proto:825-828, :899-902`;
  `ios/tools/assert-bounded-egress.sh:45-58, :206-210`;
  `scripts/build-app-dmg-macos.sh:142-154`; `scripts/codesign-proxd-macos.sh:98-106`;
  `.github/workflows/ci.yml:306-322, :1137, :1323`; `Cargo.toml:213`.
- Yubico: PIV application notes (slot 9c, GET METADATA `f7`, ATTEST `f9`,
  PIN and touch policies; firmware 5.3 for metadata); Apple: CryptoTokenKit
  and the built-in PIV token; OpenSSH `SSH_ASKPASS`; GnuPG pinentry.
