# future/0261 — Consecutive approval asks invite a reflex approval, and a repeat of the same action reads the same

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not a release gate today. Whether anything is built in
> gortyn/phase-7 is decided at 7.4's kickoff (the operator's ruling,
> 2026-10-14); any build needs the operator's words first, since it changes
> the approval door's behaviour on every factor.
> **Related:** `crates/proxenos-daemon/src/grants/signing/ask.rs` (the order:
> the sandbox's line H1, its backoff H2, THE sheet permit);
> `crates/proxenos-daemon/src/approval/sheet.rs` (`SheetText`, `finish`);
> `macos/proxenos-approval/main.swift` (`signYubikey`'s `localizedReason`);
> PR #644 (47fc6692, the PIN-dialog text); the gortyn/phase-6 PRD (one
> sheet daemon-wide) and the phase-7 PRD, decision 9.

**The concern** (the operator, 2026-10-14, during gortyn/7.2b's Mac arms).
Raised as a concern about "stacking", and clarified: it "has nothing to do
with the notification text". It is the reflex between consecutive asks. A
person who has just approved one ask is primed to approve the next one the
same way, with a finger on Touch ID or a PIN and a touch on a YubiKey,
without reading what it asks.

**What holds today.** Each ask's own surface names its own request: the Touch
ID sheet, the Mac PIN dialog since #644 ("proxenos-approval is trying to
<sheet>."), the Linux prompt and banner. So an ask for a DIFFERENT action
reads differently from the one just approved. Two things are not covered.

- **A repeat of the same action reads the same.** proxd's sheet holds nothing
  per ask: `SheetText::finish` formats the action, the asker, the key and the
  allowance, with no count and no time. Two back-to-back asks for the same
  push from the same sandbox show identical text on every platform, and #644's
  dialog fix cannot mark the second.
- **Nothing slows an approved stream.** The ask door serializes asks (one
  sheet permit, daemon-wide) and backs a sandbox off after asks that end
  WITHOUT an approval (H2: `timeout × 2^(k−1)`, capped at 16 × the timeout).
  An approval resets that streak (`StreakStep::Reset`), so asks that are each
  approved follow one another as fast as they arrive.

**Who can be in the state.** Every seat with an enrolled factor: today the
operator's seats; after release, any user whose agents make repeated signing
requests (a push loop, a retrying tool). It is worst for the factor whose
answer is fastest (Touch ID).

**The open question, with the recommendation.** Should proxd pause after
any ANSWERED ask, across every approval factor, before it shows the next
sheet? The recommendation is yes. The pause belongs at the ask door, before
the sheet permit is granted to the next ask, so it holds for Touch ID and
YubiKey alike, on every platform, with no helper change. Its length is
unmeasured. A number needs a measurement (how long a reflex approval takes
against a deliberate one) before it is chosen, and the operator's words
before any build. Considered beside it: a per-ask mark in the sheet (a count
or a time since the last answer), which changes the sheet's text on every
platform and leaves the pace alone.
