# The 10.5b rehearsal fixtures — real Apple-signed sandbox JWS

These files are the exact compact JWS **Apple** signed for the byzantion/10.5b
device-leg rehearsal (2026-08-05/06 UTC; the run record is
`docs/prds/byzantion/results/M10.5b.jsonl`). They are the conformance contract
the in-process Apple-shaped chain (`tests/common/mod.rs`) cannot provide:
proof that the H6 predicate accepts Apple's real output. The
`appstore_fixtures` section of `tests/entitlementd.rs` consumes them on every
default-build test run (a storekit-dev build compiles no Apple anchor and
cannot).

**They carry no key material** — Apple holds the only signing key; the x5c
chains inside are Apple's public certificates. The transaction identifiers are
throwaway sandbox ones. Committing them is sanctioned verbatim by the PRD's
10.5b hard-gate clause.

**They cannot rot:** the predicate checks certificate validity at each
artifact's own `signedDate`, never at wall clock.

## Provenance

- Deployment: `https://entitlement.proxenos.systems`, image
  `proxenos-entitlementd:m1051-728de4a` (the 10.5.1 pin; never instrumented —
  capture is post-hoc via the App Store Server API from a local build).
- Identity: bundle id `<rehearsal-bundle-id>`, products
  `<rehearsal-product-ids>` (monthly and yearly), environment Sandbox
  (Runbook 3 step 0 — the namespaced throwaway identity; production ids
  differ on purpose). The signed payloads still carry the rehearsal's real
  ids as captured: Apple's signature pins them, so they stay (owed
  release-readiness t13/86 lists them).
- Captured with (Runbook 3 step 9; sandbox history is kept only 30 days):

  ```
  proxenos-entitlementd appstore … notification-history \
    --from 2026-08-06T00:20:00Z --dump-dir <this dir>
  proxenos-entitlementd appstore … status 2000001216928020 --dump-dir <this dir>
  ```

## Naming

`notification-<signedDateMs>-<TYPE>[-<SUBTYPE>].jws` ·
`transaction-<signedDateMs>.jws` · `renewal-<signedDateMs>.jws` —
chronology-sortable, written by `--dump-dir` with overwrite refused. Names are
for humans: the tests classify every file by its VERIFIED content, never by
filename.

## The recorded lifecycle

TEST (wiring check) → SUBSCRIBED/INITIAL_BUY (free-trial purchase; folded
`ignored/unknown_transaction` because it beat the `/v1/subscribe` bind — the
notification rail never creates a row) → DID_RENEW (trial→paid conversion) →
DID_CHANGE_RENEWAL_STATUS/AUTO_RENEW_DISABLED (cancel; touch, not deactivate)
→ EXPIRED/VOLUNTARY (deactivated; the next mint answered 403
`subscription_inactive`).
