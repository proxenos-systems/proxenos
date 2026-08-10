# future/0066 — Proxenos Root: the ceremony diff view persists after signing

> **Status:** Resolved
> **Kind:** defect
> **Severity:** low
> **Resolved:** gortyn/1.1 B4 follow-up (2026-08-10) — `approveAndSign`'s
> success arm now retires the whole imported-request state (request,
> diff, allocations, edited petnames, preflight refusals, loss-path
> confirmations); the post-sign surface is the status line + the
> import-independent export row. A sign failure still keeps the request
> visible beside its refusal. The stale view was worse than cosmetic:
> the diff re-rendered against the RELOADED baseline as a phantom
> "will sign epoch N+1" ceremony over already-applied rows.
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
