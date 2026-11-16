# future/0327 — coord-publish's voucher path is unproven against the real fsn1

> **Status:** Resolved
> **Resolved:** release-readiness W3 (2026-11-13) — the attended check below ran once, typed by the
> operator during W3's house re-root at the beta branch's pinned head `0b80ceda`: `coord-publish
> fetch` through fsn1's entitlement-gated relay with the operator's cached voucher and
> `--policy production` answered a verified `fetch newer` at epoch 2, after the relay admitted it.
> Two deviations, neither bearing on admission: a debug build of the tool, and `--claim-epoch 1`
> against an installed epoch of 2. The negative control, the same probe without `--voucher`, never
> reached the coordinator (a bare dial timeout; fsn1's `entitlement_deny` was not read, so the
> control alone does not show the refusal was the voucher's). The close rests on the positive
> probe's result, which the check section names as sufficient. Evidence, in the W3 record's private evidence
> files (sha256 prefixes): the probe's output `e4ecb1482d2c` and its command `32b2af0f7b6a`; the
> negative control's output `0eb34e0e6a60` is kept as a record, not as discriminating evidence.
> **Kind:** limitation
> **Blocking:** **Gate RELEASE** of the release-readiness PRD (Appendix B, REL-9): before
> `coord-publish` is relied on for an fsn1 revocation, one attended operator window proves its
> `--voucher` rides the real entitlement-gated relay. Until then the ceremony runbook's fsn1
> step falls back to the boot-file copy and records the failure. Filed 2026-11-04 by
> release-readiness T13l (PR #808; number reserved by proxenos-cf, arbiter ruling grant-plane-19 (b)).

## The gap

Future/0056 item 5 (T13l) gave `coord-publish publish` a `--voucher <file>`: a relay voucher set
on the relay's `RelayConfig` at bind, so it rides the relay's FIRST connect (iroh resolves a
relay's auth token once). The real fsn1 is entitlement-gated (ADR 0028: a paid voucher AND
verified-snapshot membership, no exempt path), so without the voucher the publisher cannot reach
fsn1's coordinator at all.

What is proven: `spikes/iroh-mesh/tests/coord_publish_hosted.rs`
`a_voucher_carries_the_publish_through_a_gated_relay` runs the real binary through a LOCAL
entitlement-gated relay (`proxenos_agora::relay::spawn` behind
`MeshAccessControl::with_entitlement`, the agora local twin's shape). Without the voucher the
relay records `entitlement_deny` "missing voucher"; with it the publish lands. Splice C1 (the
token dropped from the `RelayConfig`) made it fail (`20261104-225926Z-87927-000000`, MET).

What is not: the same path against fsn1 itself (its TLS relay URL, the production voucher
issuer, the operator's cached voucher, `--policy production`).

## The check (attended, operator-run; never by a builder session)

From a member workstation, with the installed snapshot and a member's transport key:

    coord-publish fetch --relay-url <fsn1's relay URL> --voucher <the operator's cached relay voucher> \
      --snapshot <the installed snapshot> --secret <a member's key> --root-pub <root-pub.sec1> \
      --agora-id <fsn1's coordinator id> --claim-epoch <installed epoch> --policy production

Record the `RESULT` line. `fetch` publishes nothing, so the check has no fleet effect. Any
fetch RESULT (`fetch newer|not_newer|send_me_yours`, or `fetch refused reason=<r>`) proves the
voucher admitted the connection: the coordinator answered through the gated relay. A `refused`
reason is then a separate question about the claim, not about the voucher. A dial timeout with
fsn1's `entitlement_deny` in its event stream proves the voucher did not.

## Bounds

- Release posture until it runs: the runbook's fsn1 step (docs/prds/gortyn/phase-1-grant-ceremony-runbook.md
  §6) says to do the boot-file copy and record the failure if `coord-publish` cannot reach fsn1.
  The durable step therefore never depends on this path.
- The restart window the boot file closes is separate: `owed/release-readiness/t13/48`, an
  accepted risk for the release.
