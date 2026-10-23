# future/0259 — A YubiKey held in another client's PC/SC transaction delays the helper's readiness until it ends

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not a release gate. Reopens if a seat sees approval asks
> delayed or timing out (`approval_timeout`, no factor failure) while another
> program uses a YubiKey — most plausibly OpenSC or p11-kit holding a touch
> wait on a second key.
> **Related:** `crates/proxenos-piv-card/src/card.rs` (its module doc,
> `open_pinned`); `future/0258` (which readers are queried); the gortyn/
> phase-7 PRD §7.0 G2 (an abandoned ask holds the card ~11.5 s) and G3 (an
> exclusive holder fails the connect); PR #643's `/review`.

**What was measured.** On odin (pcsc-lite, YubiKey 39070350, 2026-10-14), a
throwaway probe held a PC/SC transaction on the key while a second process
used it. A fresh SHARED `SCardConnect` waited 10.0 s and a plain SELECT on an
already-open connection waited 6.0 s — each exactly the holder's remaining
hold — then succeeded. No call answered `SharingViolation`; with no holder,
connect took 1.5 ms and SELECT 0.8 ms. `SCardBeginTransaction` waits the same
way. Only a client holding the card EXCLUSIVELY (scdaemon's default) fails
the connect at once, which the helper reads as `token_busy` (7.0, G3).

**What it means for an ask.** `proxenos-factor`'s readiness talks to every
Yubico reader on the seat before `ready`. If any of those cards — the
enrolled token or another YubiKey — sits in another program's transaction,
readiness waits for that transaction to end. The holds 7.0 saw are bounded:
an abandoned ask ~11.5 s, a touch wait ~14.5 s. The ask is late, or, when the
hold outlasts proxd's deadline (≥ 30 s for a YubiKey seat), ends
`approval_timeout` before `ready`. Nothing is approved and nothing is spent;
proxd's one sheet permit is held for the wait, so other sandboxes' asks wait
behind it.

**What would close it.** A bounded wait per reader: each reader's
identification on its own thread with its own PC/SC context and a time
limit, an expiry counted as busy (a blocked call cannot be cancelled, so its
thread is abandoned until the helper exits). The serial scan would then
answer `token_busy` for a held enrolled token within the limit, and skip a
held foreign key. The limit wants a number: well above the 1.5 ms connect,
well below the deadline — chosen against a measurement on a seat that sees
the delay.
