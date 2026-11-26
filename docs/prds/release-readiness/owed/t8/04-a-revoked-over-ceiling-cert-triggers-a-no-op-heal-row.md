# owed/release-readiness/t8/04 — A revoked over-ceiling cert triggers a no-op heal row
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** None: Nothing for a user: it needs a snapshot an honest phone never emits (a
> revoked device with an over-ceiling cert, or two certs for one device), and the effect is one
> extra `mesh.snapshot_installed{source=reevaluate}` row per such cert per epoch, with membership
> unchanged (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — T8.3 (B2), the Fable adversarial pass on the ceiling and the heal

`AuthorizedSet::from_snapshot` records a cert's expiry for the heal when
`verify_cert` refuses it for the remaining-life ceiling
(`crates/proxenos-mesh-cert/src/lib.rs`, the drop arm). That happens before
the per-cert revocation skip and the keep-first duplicate skip, because a
refused cert yields no payload to check. When the clock later admits such a
cert, the heal (the install gate's same-bytes re-evaluate: the seat's
`SupervisorCore::reevaluate`, and since T8 D2(b) the relay's
`AgoraState::reevaluate`) rebuilds the set from the same bytes. The rebuilt
cert is then skipped as revoked, or as a LATER duplicate of an admitted
`device_uuid`, so membership is unchanged. A seat's heal still writes one
`mesh.snapshot_installed{source=reevaluate}` row at the unchanged epoch; a
relay's logs `snapshot_installed` and pushes the unchanged epoch.

Bounds: one row per such cert, at most once per epoch: the rebuild clears the
record, so the heal is never due again for it. In these two cases nothing is
admitted and no connection changes. It needs a snapshot that both revokes a
device and carries an over-ceiling cert for it, or carries two certs for one
`device_uuid`. An honest phone emits neither.

Not this item: when the over-ceiling cert is the EARLIER of two certs for one
`device_uuid`, its drop lets keep-first admit the later one. The heal then
admits the earlier cert and drops the later one, a same-epoch binding swap
with a `PeerRemoved` row. That is the heal's ruled consequence (c), the set a
fresh boot at the same clock builds. Any cert-verify drop of the earlier cert
does the same at install, before T8.3 too. It is a real membership change,
not a no-op row.

Candidate fixes:
- record a ceiling drop only for a cert that the later skips would admit.
  This needs the refused cert's `device_uuid`, for example by decoding the
  payload in the drop arm;
- or write the heal's row only when the rebuilt membership differs from the
  current set. This changes when the audit row is written, so it is the
  operator's call.
