# owed/release-readiness/t9/68 — Two hex decoders outside the join take a leading `+`

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set one)
> **Filed:** 2026-11-17 — rr-join-j2, from the arbiter's sweep of `from_str_radix` during the fixes for #856's third outside read; outside #856's change; number assigned by proxenos-cf

## The gap

`u8::from_str_radix(.., 16)` accepts a leading `+`, so a two-character
pair such as "+1" parses as 0x01. A decoder that checks only length and
then parses pair by pair therefore takes text that is not all hex digits.
#856 fixed four such decoders (the mesh key files, the daemon's mesh
config ids, the join record, the join block's coordinator id; 7a788da1).
The same sweep found two more places in product code, outside that
change, with three such functions between them:

- `crates/proxenos-agent-entrypoint/src/linux.rs`, `parse_sandbox_id` and
  `parse_nonce_hex` (the pairs at :2209 and :2221): the in-guest agent's
  sandbox id and control-channel nonce, read from what proxd hands the
  guest at boot. Since 8f11cd16 (2026-05-08).
- `crates/proxenos-factor/src/prompt.rs`, `unescape` (:358): Assuan's
  `%XX` decoding of a `D` line from the PIN prompt program, so "%+1"
  decodes as 0x01. Since 33e3b932 (2026-10-14).

Each input comes from a component proxd or the factor itself runs, not
from a stranger, which is why this is hardening, not a defect found by a
stranger's input.

## What closing it would take

The same check #856 added: every character an ASCII hex digit before the
pair is parsed (for `unescape`, both characters after `%`), with a test
per site that "+1" is refused. A small change per crate, plus the
crate's own review.
