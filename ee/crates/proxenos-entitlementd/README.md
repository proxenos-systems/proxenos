# proxenos-entitlementd

The entitlement service core (byzantion/10.3, ADR 0028) — the ee/
(commercial-tier) workspace's first crate. Mints relay-entitlement vouchers
(`proxenos-mesh-cert`'s 10.1 artifact) for subscribed mesh roots.

Licensed `LicenseRef-Proxenos-Commercial` (see `ee/COMMERCIAL-LICENSE.md`) —
**not** AGPL. It consumes the AGPL `proxenos-mesh-cert` by path, the one
allowed edge direction (ADR 0010).

## Pieces

- **`store`** — the rail-agnostic SQLite subscription store; both rail
  discriminants (`app_store` | `comp`) and the H5(a) bind-uniqueness /
  rebind-bookkeeping schema from birth. Its OWN append-only migration set
  (`migrations/`); the root workspace's migrations are untouched.
- **`signer`** — issuer-key custody (the keyfile.rs sshd posture: 64-hex
  seed, 0600, zeroizing, never auto-generated) + the `VoucherSigner` seam;
  the software P-256 signer is the only implementer (KMS/HSM deferred —
  ADR 0028 decision 6).
- **`routes`** — `/healthz` + `POST /v1/voucher` (the body carries the FULL
  65-byte SEC1 root key, never the bare hash; typed refusals `unknown_root` /
  `subscription_inactive` / `malformed_root_key` / `rate_limited`), with a
  per-source-IP fixed-window rate limit (the H4 tail).
- **`comp`** — the on-box operator CLI semantics (`add | list | remove`),
  direct store writes, deliberately no admin HTTP endpoint.

## Run

```
proxenos-entitlementd keygen --out issuer.key
proxenos-entitlementd comp add <root_pub_hash> --until never --db ent.db
proxenos-entitlementd serve --db ent.db --issuer-key-file issuer.key
curl -s localhost:8650/v1/voucher -d '{"root_pub_sec1":"<130-hex>"}' \
  -H 'content-type: application/json'
```

No rail is wired at 10.3 (the App Store rail is 10.4); rows enter via the
comp CLI. The deployable (Docker + compose, TLS at the front proxy) is 10.4.
