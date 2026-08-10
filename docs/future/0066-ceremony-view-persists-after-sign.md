# future/0066 — Proxenos Root: the ceremony diff view persists after signing

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking — cosmetic-with-a-safe-floor. Observed live
> at the epoch-18 transition (2026-08-10, gortyn/1.1 B4): after Face-ID
> signing, the imported request's diff rows and sign affordance remained
> on screen instead of clearing to a signed-state summary. The floor is
> safe: the replay ledger refuses a second sign of the same request
> ("already signed"), and the signed artifact's export lives in the
> import-independent Signed-artifacts history (the future/0044 fix), so
> nothing can be lost or double-signed. But a stale approval surface
> after the act is operator-confusing in the flow where confusion costs
> most. A request-clear path exists (`ContentView.swift:609`) but does
> not fire on the sign path. Fix shape: on successful sign, clear the
> imported-request state (or recompute the view against the advanced
> baseline) and render a "signed epoch N — exported below" banner in its
> place.

## Related

- [`0044-ceremony-app-export-lost-on-replay-import.md`](0044-ceremony-app-export-lost-on-replay-import.md)
  — the export half of post-sign state, already fixed; this is the
  display half.
- [`0056-ceremony-operator-ux.md`](0056-ceremony-operator-ux.md) — the
  composer-side operator-surface ledger this belongs beside.
