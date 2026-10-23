# future/0315 — an orphaned CryptoTokenKit dialog stalls a token-first Mac seat's next ask

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. A Mac seat reaches it only with `[approval].prefer_factor = "yubikey_piv"`; revisit before a release documents token-first Macs.
> **Origin:** owed/gortyn/phase-7/02

## The gap

On macOS the YubiKey's PIN dialog belongs to CryptoTokenKit (`coreautha`), not to the
helper. A deadline kill of the helper's process group leaves it on screen (the security
review's S7, 2026-10-16), and while it is up it holds the token. Measured on mac-dev on
2026-10-22, with `[approval].prefer_factor = "yubikey_piv"`
(`results/transcripts/M7.5-l2-mac.txt`, runs `s7-orphan-1` and `s7-next-1`):
- the orphaning ask ended `approval_timeout`, spent;
- the next ask's readiness blocked for the whole deadline and ended `approval_timeout`,
  `counted false`, with no factor or grant on the row;
- no new dialog appeared, and the Touch ID fallback never got a turn.

Every ask stalls the same way until someone answers or cancels the orphaned dialog. A
correct PIN typed into it resets the retry counter and approves nothing; no row follows.

## Bounds

- **Narrow.** Only a Mac seat that prefers the token reaches it. The default is native
  first, so Touch ID asks and the token is never tried first. mac-dev ends phase-7
  without the `prefer_factor` line (operator ruling, 2026-10-22).
- **Fails closed.** Nothing is spent and nothing is approved. The seat recovers when the
  dialog is cancelled.
- **The cost:** a stalled ask burns its whole deadline, and the fallback the selection
  promises ("the next only after a failure before ready") does not happen. Readiness
  never fails; it waits.

## Candidate fixes

1. Bound the token's readiness read by a share of the deadline: a timeout before `ready` is
   a pre-readiness fault (`token_busy`), so the next candidate (Touch ID) is asked inside
   the one deadline. A rig row with a readiness that never returns.
2. Have the Mac helper close the dialog it opened before exiting on a deadline kill. This
   needs an API that cancels a pending `SecKeyCreateSignature`/LAContext. Unmeasured
   whether one exists for CryptoTokenKit's dialog.
