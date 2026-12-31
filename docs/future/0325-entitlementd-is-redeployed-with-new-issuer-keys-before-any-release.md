# future/0325 — entitlementd is redeployed on new hosts with new issuer keys before any release

> **Status:** Open
> **Kind:** hardening
> **Blocking:** **Gate RELEASE** of the release-readiness PRD (Appendix B, so REL-9 covers it).
> Until entitlementd is rebuilt from #807's merge, its voucher issuer key and its App Store
> Connect JWT signing run on crypto-bigint 0.5.5 (RUSTSEC-2026-0387), the one shipped
> component (entitlementd) whose secret-key paths the advisory reaches. Every issuer key that
> signed on a pre-#807 entitlementd, production or beta, is replaced. Filed on the operator's
> ruling of 2026-11-04 (paraphrased: redeploy the key; the beta and production rings are
> expected to run on new hosts). This supersedes the PRD's W2 step "keep the issuer key, so
> relay pins do not move". Done when, for each ring (`future/0057`): the new entitlementd has
> run its own `keygen` and the old issuer key file was never copied; that ring's relays pin
> only the new issuer public key; seats fetch from the new service; `strings` on the new binary
> shows crypto-bigint 0.7.10 or later and tokio 1.53.3 or later, and no crypto-bigint older
> than 0.7.10; and, before the old host retires, entitlementd's full log there has been read
> (mints per day over its whole span, and any source-capacity WARN) and the result recorded with
> the period it covered. A mint-volume anomaly is a security event.

## The gap

RUSTSEC-2026-0387 is timing variability in crypto-bigint 0.5.5 arithmetic that is meant to be
constant-time. It matters only where that arithmetic touches a secret scalar. Before #807, the
one shipped component doing secret-key P-256 work was entitlementd:

- the voucher issuer key, which signs every admitted `POST /v1/voucher`;
- the App Store Connect API key, which signs entitlementd's JWTs to Apple.

Every seat-side path (proxd, the app, iOS, the factor tools) verifies or parses only, and the
hardware keys sign on the Secure Enclave or a YubiKey. #807 (merged as `b32b2f50`) moved
entitlementd to the 0.14 curves (crypto-bigint 0.7.10). A running entitlementd keeps the old
arithmetic until it is rebuilt from that merge or later and redeployed.

A key that signed on the old arithmetic may have leaked timing information through those
signatures. Rebuilding the binary does not change that, so the keys themselves are replaced.

## The redeploy, per ring

A ring is `{issuer keypair, entitlementd, relay set, app build}` (`future/0057`). For each
ring that is stood up or carried forward (beta and production):

1. Build entitlementd from #807's merge or later, and check the binary before it signs:
   `strings` on it shows crypto-bigint 0.7.10 or later and tokio 1.53.3 or later, and no
   crypto-bigint older than 0.7.10 (#807's verify card prints the exact `crypto-bigint-X.Y.Z` and
   `tokio-X.Y.Z` strings to compare).
2. Run `proxenos-entitlementd keygen --out <seed> --pub-out <pub>` on the new host. It refuses
   to overwrite an existing seed file. The old issuer key file is never copied to the new
   host.
3. Bring the new service live where seats fetch (`[mesh.entitlement] url`, or the
   hostname's DNS) BEFORE the relays switch, and run step 4 straight after it, in one
   window. A seat that fetches between the two holds a new-key voucher. Its live relay
   connection keeps the credential it was created with (`set_relay_auth`'s doc in
   `crates/proxenos-mesh/src/supervisor.rs`), but any relay connection it opens in the gap
   presents the new-key voucher, which the still-old-pinned relay refuses. Keep the gap
   short. Keeping `entitlement.proxenos.systems` for the production ring avoids a phone
   build: the phone's entitlement origin is a build constant.
4. Point that ring's relays at the new public key. Agora's `[relay.entitlement] issuer_pubs`
   is a list of key files and accepts several, so the old key's file is REMOVED, not kept
   beside the new one: a relay that still pins the old key still accepts a voucher the old
   key signed. This departs on purpose from the overlap rotation in the entitlementd README
   (§Rotation: pin both, rotate the mint, unpin after 8 days): a possibly exposed key gets no
   overlap (operator ruling, 2026-11-04). Only the house root's seats hold old-key vouchers:
   no other mesh fetches from the old deployment (§The old host's logs), and the beta box is
   built from #807's merge or later, which its own step-1 check confirms (§The App Store
   Connect keys). If a ring was ever served by a pre-#807 entitlementd, its seats are in the
   same check. Each such seat is refused from its relay's restart until H7's forced refresh
   fetches a new-key voucher and the endpoint rebinds with it: minutes as read from the code
   (`force_entitlement_refresh` and `maybe_enqueue_rebind` in
   `crates/proxenos-mesh/src/supervisor.rs`, each at most once per 10 min), not measured over
   a real network. On loopback (`tools/reroot/rehearse-loopback.sh`, steps 13 and 15) a seat
   that had fetched nothing since it last bound came back within seconds, and one that still
   reached the old service after about 10 minutes. A seat that has fetched since then, as
   each does at its start, first binds again with its saved old-key voucher, and can need
   about 10 minutes more; that is read from the code. *2026-12-31: such a seat now binds
   again with its saved old-key voucher only if a relay could answer that one differently
   (`worth_a_rebind`); else it waits for the forced refresh and binds with the new-key
   voucher. Read from the code, not run.* A seat that already fetched a new-key
   voucher in the gap needs only the rebind. That holds only because step 3 came first: a seat
   whose URL still reaches the old service is refused again at every refresh. A seat presents
   its voucher only to a
   relay under its `[mesh.entitlement] managed_suffixes`, so if the redeploy changes a
   relay's hostname, every seat's suffixes must cover the new one, or that seat is refused
   there for good. mac-dev and odin-dev run enforcement `on`, so they are checked first:
   their entitlement URL is confirmed to reach the new service before the relay restart, and
   their re-admission is confirmed after it.

The release-readiness PRD's W2 step (§The beta ring and the cutover, Rings) said to keep the
production issuer key so relay pins do not move. This item supersedes that step; the PRD
carries a dated reading note on it.

## The old host's logs

Before the old host retires, read entitlementd's FULL log there and record what it shows:
the `voucher minted` count per day over the log's whole span, and any "rate limiter at
source capacity" WARN, with the period the log covered. A timing attack on a signing key
needs many signatures, so a mint-volume anomaly is a security event, and it is recorded as
one. No log is enabled for this read, and nothing is copied off the box.

*2026-11-12: read on the box during W2. The log covered 2026-08-07T18:08:25Z to
2026-11-12T19:23:07Z: 538 lines, 534 voucher mints, no anomaly. The copy in the operator's archive was counted right
after copying, before the container was recreated, and had the same 538 lines. By the operator's later decision
(rr-w2-plan-25) the stopped container's log was also copied to the operator's archive, beside the
database archive and under its custody and end date, so the last clause above no longer holds for
that log.*

The record also states what the old deployment never kept:

- No request's source address: the reverse proxy in front of it has no access log, and
  entitlementd's `voucher minted` line carries no address
  (`ee/crates/proxenos-entitlementd/src/routes.rs`).
- No per-source 429: entitlementd returns `rate_limited` without a log line, and logs only
  when the limiter's source map is full.

So a request burst from many addresses cannot be shown from this host, and the read does
not claim to.

The old deployment predates release-readiness T8.1, so its log carries `root=` at INFO. The
redeploy brings it under `future/0189` (no per-root identifier at INFO or above) and the
host's 14-day journald bound (`future/0283`). Until the redeploy, no mesh other than the
operator's own (house) root, and no TestFlight or store build, fetches vouchers from the old
deployment; any other mesh's first fetch comes from a redeployed service.

## The App Store Connect keys

An exposed ASC key is rotated under T1+T2's "ASC key rotation" row of the release-readiness
PRD, not here (operator ruling, 2026-11-04).

The only ASC key known to have signed on a pre-#807 entitlementd is the throwaway rehearsal
key (the custody table's revoked row), which W2 step 8 revokes and deletes. The PBC beta ASC
key and the production ASC key are exposed only if one signs on an entitlementd built before
#807's merge. The beta box at W2 step 1 must therefore be built from that merge or later. If
any such key signs on an older build, it is rotated under that row too, not under this item.

## Beta is done (2026-12-26)

The beta ring meets this item, and only production is left. Its service was set up in November
2026 on a new host, from a build that holds #807's merge, and made its own issuer key there. There
was no beta key before it, so none was copied, and there is no old beta host whose log is still to
be read. Read on the hosts on 2026-12-26: the beta relay pins one issuer, whose key id is also that
of the public key file on the entitlement host; the running program names `crypto-bigint` 0.7.10 and
`tokio` 1.53.3, and no other version of either. The beta seats fetch from this service, and the relay
admits them.
