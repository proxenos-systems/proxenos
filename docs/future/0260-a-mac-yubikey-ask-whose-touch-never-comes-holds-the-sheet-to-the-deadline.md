# future/0260 — A Mac YubiKey ask whose touch never comes holds the sheet until proxd's deadline, named `approval_timeout`

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not a release gate. Reopens on either trigger the gortyn/7.2b
> Warrant names: the dead wait measured at M7.2b's E5 judged too long in use,
> or seats raising `[approval].timeout_secs` well past its default of 30 s.
> **Related:** `macos/proxenos-approval/main.swift` (`waitForTheDeadline`,
> the touch-expiry arm), `ClassifyToken.swift` (`touchWindowFloor`);
> `spikes/piv-approval/mac/g12.sh` and `piv-spike g12`; the gortyn/phase-7 PRD
> (P7-14, G9 b, G12); `docs/prds/gortyn/results/transcripts/
> M7.2b-sub-pr-2-arms.txt` (G12); PR #644's Fable plan review (Q1, Q2).

**What happens today (A+, the shipped behaviour).** On a Mac, CryptoTokenKit
asks for the YubiKey PIN inside the one `SecKeyCreateSignature` call, and the
touch window then runs inside that same call. When the touch never comes, the
call ends −3 "SmartCard returned error 6982", about 14.5 s after the PIN. The
helper does two things:
- It posts a second banner: "No touch on the YubiKey: this request was not
  approved".
- It answers nothing, so proxd's deadline (30 s by default) ends the ask as
  `approval_timeout`. Nothing is approved, and the try is spent.

The cost is a dead wait. For the rest of the deadline the daemon-wide sheet
permit is held, so other sandboxes' asks wait behind it.

**Why it is not re-tried (G12, measured 2026-10-14 on 39070350, fw 5.8.0).**
Linux re-issues GENERAL AUTHENTICATE after a touch expiry with no fresh
VERIFY (7.0 G2), inside one PC/SC transaction. On the Mac the PIN was verified
by CryptoTokenKit's own session, so the question was whether that state
survives for a raw GA. It does not:
- After CryptoTokenKit's −3/6982, GET SERIAL with no SELECT answers `6d00`:
  the PIV applet is no longer selected.
- After a fresh SELECT, a GA waits for the touch and then answers `6982`:
  the PIN-verified state is gone.
Re-issuing would need a raw VERIFY, which the Mac design forbids: the PIN
never reaches the helper, only Apple's dialog. A second
`SecKeyCreateSignature` would raise a second PIN dialog, which the
one-dialog-per-ask rule forbids.

**What was shelved: `touch_timeout`.** It is a new `factor_failure` value the
helper would answer at once on the 6982, ending the ask without the dead
wait. It was designed only as G12's fallback, and is not built. By the
Warrant (2026-10-14):
- **Cost:** one append-only value forever (an audit string and a helper token),
  counted in the ADR 0034 amendment.
- **Naming:** one human act would then be named two ways: `approval_timeout`
  on Linux, whose sign loop re-issues GA until the deadline, and
  `approval_failed/touch_timeout` on the Mac.
- **No existing value fits:** none names a missed touch truthfully.
  `not_matched` is a wrong finger, `pin_*` are about the PIN, `token_absent`
  is a missing token, `helper_unavailable` is a helper fault, and `declined` is
  an explicit cancel.
- **The alternative needs the same commitment:** reaching `approval_timeout`
  before the deadline needs a protocol change, a new helper answer token.

**If it reopens:**
1. Measure the dead wait in use (E5 recorded one arm).
2. Decide between appending `touch_timeout` and a protocol-level early
   `approval_timeout`, both permanent mechanism.
3. Get the operator's words before either. ADR 0034's amendment carries the
   vocabulary count.
