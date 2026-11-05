# future/0068 — symbolon identity rendering (digest-derived halves, kintsugi joinery)

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Nothing — moved to a later branding pass after the public
> release (the operator's W-C ruling, 2026-10-12, in the UX PRD
> docs/prds/release-readiness/ux.md); the T4 build renders the key-binding
> words and a `rotation pending` badge only. Formerly hoisted (2026-10-06)
> into ux-desktop (T4) and ux-phone (T3) pass 2. Operator-stated pre-release UX intent (2026-08-11, session F —
> recorded beside the key-binding confirmation-words landing at `5d9979f`):
> extend the brand mark into a functional identity rendering. Natural vehicles:
> an app Fleet-pane increment for the seat half, the next phone increment for
> the ceremony half; the derivation vectors cut with whichever lands first.
> **Trigger:** a deeper branding pass after the public release (ruled
> 2026-10-12 in the UX PRD, docs/prds/release-readiness/ux.md, W-C): neither
> the T4 build nor T3 pass 2 cuts the label or the vectors. The T4 "panes"
> build renders the key-binding words and a `rotation pending` badge on the
> Fleet pane's "This seat" (derived from the status read); the seam, its
> domain label and its vectors wait for that pass.

*2026-11-04: the static symbolon mark is the app logo again everywhere
(desktop, favicon, Tauri icon, and the iOS app icons on
release-readiness/beta-2, #813), by the operator's decision,
its seam 10 units wide, as in the master artwork from this date (it was 6);
the identity-derived seam below stays deferred.*

The Proxenos mark is already a symbolon — `app/src/lib/Symbolon.svelte`, a
split token whose halves key together, with a STATIC tooth pattern at the
seam (identical in every render; branding only). The intent: make the seam
IDENTITY-DERIVED, so the two halves become a visual sibling of the
key-binding confirmation words — a rendering family per binding, the jagged
edge's tooth pattern derived from the same `endpoint_id ‖
capability_pubkey` pair, the phone rendering one half beside a ceremony row
and the seat/app rendering the other. Matching edges = the same binding; a
mismatched seam is a rotation in flight or a substituted key. A FULLY
VALIDATED pair renders **gold joinery** at the seam — kintsugi: the repair
is part of the history, which is the right read for a rotation that
completed its ceremony (a healed seam, not a scar).

Design rails, settled now so the eventual increment inherits them:

- **A new domain label** (ADR 0030 d4 as amended: a second rendering of
  the same identifier is a NEW label, never a silent construction change)
  — e.g. `proxenos-confirmation-symbolon-v1\0`, enlisted in
  `ALL_DOMAIN_LABELS` with the length pin bumped, plus committed
  cross-language vectors mapping digest bytes → tooth geometry (Swift, the
  app, and optionally Rust all render it; the confirmation-words fixtures
  are the pattern to copy).
- **Gold is machine-earned, never eyeballed**: the kintsugi seam renders
  ONLY on byte-equality of the underlying keys — the app comparing the
  tag-98 live pair against the snapshot's (`rotation_pending = false`, the
  field shipped at `5d9979f`), the phone comparing a ceremony row against
  its baseline. Un-joined jagged halves render exactly where
  `rotation_pending = true`. The human visual match covers only the
  cross-device gap no single machine can close — the same trust topology
  as the words.
- **Complements the words, never replaces them.** Humans are poor at
  precise visual matching (near-match acceptance is the documented failure
  mode of image-based verification schemes), and a tooth pattern carries
  fewer human-distinguishable bits than the words family's 64. The
  symbolon is the ergonomic/affective layer and the brand made functional;
  the 8-word rendering remains the high-entropy channel an operator can
  read aloud across surfaces.
- **Prior-art note** (the naming discipline): the symbolon IS the security
  prior art here — the broken-token tally (the tessera hospitalis) whose
  jagged edges authenticate the counterpart; the rare case where the brand
  name and the mechanism are the same object. Kintsugi is a descriptive
  aesthetic term, not a coined name.

Not scheduled — recorded so the paradigm and its rails survive the session
that stated them.
