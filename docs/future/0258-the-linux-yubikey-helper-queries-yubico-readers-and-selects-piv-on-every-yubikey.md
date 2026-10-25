# future/0258 — The Linux YubiKey helper queries only Yubico readers, and SELECTs PIV on every YubiKey it finds

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not a release gate. Reopens on feedback: a user who wants a
> non-Yubico PIV device as an approval factor, or a user whose second
> YubiKey's OpenPGP session (gpg-agent, scdaemon in shared mode) is
> disturbed by an approval ask.
> **Related:** `crates/proxenos-piv-card/src/card.rs` (`open_pinned`,
> `is_yubico_reader`); the gortyn/phase-7 PRD §7.0 (serial pinning; the 7.0
> ruling Q-B — a non-matching key is sent SELECT PIV + GET SERIAL only);
> PR #643's `/review` finding F3.

`proxenos-factor` finds the enrolled token by its serial. Before it sends a
token anything that matters (a VERIFY, a signature), it asks each candidate
for its serial — and on 2026-10-14 the operator ruled which candidates those
are: "we'll just do yubikeys for now; other devices can come based on
feedback".

**What the helper does today.** It queries only readers whose PC/SC name
starts `Yubico YubiKey`, compared with case (pcsc-lite's CCID driver names
a YubiKey's reader from its USB product string; 7.0 recorded `Yubico YubiKey
FIDO+CCID` and `Yubico YubiKey OTP+FIDO+CCID`). Every other reader is
skipped without a single command, so a PIV card in a laptop's built-in
reader, any other vendor's token, and a YubiKey 4 or NEO (`Yubico Yubikey
…`: firmware before 5.3, which cannot be enrolled) are never connected to
and never sent SELECT.

**Two consequences, both deliberate for now.**

- **A non-Yubico PIV device cannot be an approval factor**, even one that
  speaks PIV and holds a P-256 key in 9c. The serial read (GET SERIAL, `f8`)
  and the policy read (GET METADATA, `f7`) are Yubico extensions anyway, and
  the enrollment's attestation is Yubico's format (decision 18). Supporting
  another vendor means another serial source, another policy proof and
  another attestation decode — a design, not a prefilter change.
- **A second YubiKey on the seat still receives SELECT PIV + GET SERIAL** on
  every ask — twice when its serial does not answer the first time (one
  retry closes the race with another client's applet switch). That SELECT
  changes its selected applet: if gpg-agent's scdaemon shares that key and
  had OpenPGP selected, its next command lands on PIV until scdaemon
  re-selects. scdaemon in its default exclusive mode is never
  reached at all (our shared connect fails, `token_busy`), and the helper
  never VERIFYs, signs on or resets a non-matching key.

**What would close each.** For the second YubiKey: identify a token without
selecting an applet on it — for example a serial readable before any SELECT,
if a firmware exposes one, or a per-seat record of which reader holds the
enrolled serial, consulted first. For other vendors: the design above,
driven by a concrete device and a user who needs it.
