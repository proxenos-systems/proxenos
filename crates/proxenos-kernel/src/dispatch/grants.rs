// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The installed-grants read — IPC tag 99 (gortyn/1.1, ADR 0029).

use super::*;

/// Authorize a grant-plane READ.
///
/// Today this requires [`CapabilityGrant::SystemMetadata`] — the existing
/// "read this seat's own security state" grant, which already gates
/// `QueryAudit` at tag 13. Splitting the grant plane onto a narrower
/// `GrantObserve` is a one-line change HERE (swap the required grant), not a
/// scatter of call-site edits, which is the whole reason this wrapper exists
/// rather than an inline `require_session_grant` — the `gate_pool_read` seam,
/// applied to a surface whose split has been anticipated but not yet earned.
///
/// **Two triggers mint that split. Either one fires ⇒ mint it BEFORE the
/// change lands, not after.**
///
/// 1. **A second local principal appears** — a multi-user seat, an org tier, or
///    any non-owner session that should read seat facts without reading the
///    authorization graph. On a seat whose identity store refuses a second user
///    the boundary protects nobody, which is why it is deferred — but the
///    disclosure it would buy is SUBSTANTIAL, and larger than an earlier draft
///    of this note claimed. The three set-lifecycle `grant.*` kinds expose only
///    set metadata plus the ids of revoked and duplicated grants; they carry no
///    class, subject, validity window, budget or per-operation denial reason.
///    THIS surface adds all of those AND the bindings — which peer seats may
///    dial SSH in, which providers and models are authorized. It is the whole
///    authorization graph, not a marginal extension of what the chain already
///    shows.
/// 2. **Anyone proposes a grant-read op on the stoa vocabulary.** This is the
///    sharper trigger and it fails OPEN. `daemon/src/stoa.rs` states the rule
///    that each op's envelope must dominate the SAME grant the local gate for
///    that read demands, and it gates `Op::QueryAudit` on `SystemMetadata`.
///    Adding `Op::QueryInstalledGrants` under that rule would mechanically
///    hand it `SystemMetadata` too, so **every fleet peer already holding a
///    `query_audit` envelope would gain the peer seat's binding graph with no
///    new authorization decision anywhere.** Minting the narrower grant first
///    is what forces that decision to be made explicitly. Nothing in gortyn/1.1
///    adds such an op — the vocabulary stays `query_audit` + `query_pools` —
///    but the coupling is invisible from the stoa side and must not be
///    rediscovered.
async fn require_grant_read(
    kernel: &Kernel,
    conn: &mut Connection,
    request_id: u64,
    user_id: UserId,
    session_id: SessionId,
    op: &str,
) -> Result<bool, KernelError> {
    require_session_grant(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &CapabilityGrant::SystemMetadata,
        op,
    )
    .await
}

/// Handle `QueryInstalledGrants` (tag 99): the seat's factor-grant plane,
/// RAM-only advisory and strictly LOCAL — no dial, no mint, and no `grant.*`
/// audit kind, on the tag-97/98 rule that reads are not consequential
/// operations. The capability gate still appends its own `capability.checked`
/// or `capability.denied`, exactly as for every gated RPC; "no audit" here
/// means no kind of this subsystem's own, never no attribution.
///
/// A seat with nothing installed answers a SUCCESS whose `installed_set` is
/// absent, with the plane fields still populated — a state, not an error. A
/// kernel with no plane at all is a different thing entirely and answers
/// `unavailable`: every daemon builds one, so its absence is a wiring fault
/// (the pool-registry-absent shape, and kernel-level tests are the only place
/// it occurs).
pub(crate) async fn handle_query_installed_grants(
    ctx: &mut DispatchCtx<'_>,
) -> Result<(), KernelError> {
    let kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    if !require_grant_read(
        kernel,
        conn,
        request_id,
        ctx.user.id,
        ctx.session_id,
        "query_installed_grants",
    )
    .await?
    {
        return Ok(());
    }
    let Some(plane) = &kernel.grants else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "the grant plane is not available on this daemon",
        )
        .await?;
        return Ok(());
    };

    // ONE clock sample for the whole response: age, staleness and every
    // per-record window verdict must answer about the SAME instant. Sampling
    // twice would let one response's fields describe different moments — a
    // record reporting itself outside a window it was inside when the set's
    // age was computed.
    let evaluated_at_unix = now_unix();
    let response = proto::QueryInstalledGrantsResponse {
        evaluated_at_unix,
        posture: plane.posture().as_str().to_string(),
        configured_staleness_secs: plane.configured_staleness_secs(),
        local_device_uuid: plane.seat_device_uuid().unwrap_or_default(),
        latched_subject_user: plane.subject_user().unwrap_or_default(),
        installed_set: plane
            .installed()
            .map(|set| installed_set_to_proto(plane, &set, evaluated_at_unix)),
        members: kernel
            .seat_states
            .get()
            .map(|states| states.members(plane))
            .unwrap_or_default(),
    };
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::QueryInstalledGrants(response)),
    })
    .await?;
    Ok(())
}

/// Project one installed set onto the wire at `now`.
fn installed_set_to_proto(
    plane: &crate::GrantPlane,
    set: &proxenos_mesh_cert::VerifiedGrantSet,
    now: u64,
) -> proto::InstalledGrantSetProto {
    // The EFFECTIVE ceiling — `min(signer-declared, locally-configured)` —
    // because that is what a verdict would be computed against. Reporting
    // freshness against the configured ceiling alone would tell an operator
    // their set is fine while enforcement denied it for exceeding a cadence the
    // signer asked for.
    let effective_staleness_secs = plane.effective_staleness_secs(set);
    // The SAME predicate the enforcement path uses, not a second copy of the
    // comparison (gortyn/1.1 — `proxenos_grants::verify` is the anti-fork
    // control for the verdict; this is the anti-fork control for reporting it).
    let freshness =
        proxenos_grants::set_freshness(set.issued_at_unix(), now, effective_staleness_secs);
    proto::InstalledGrantSetProto {
        seq: set.seq(),
        set_format_version: set.profile().format_version(),
        issued_at_unix: set.issued_at_unix(),
        age_secs: freshness.age_secs,
        stale: freshness.stale,
        refresh_interval_secs: set.refresh_interval_secs().unwrap_or(0),
        effective_staleness_secs,
        scope_device_uuid: set.scope_device_uuid().unwrap_or_default().to_string(),
        dropped_unverifiable: u32::try_from(set.dropped_unverifiable()).unwrap_or(u32::MAX),
        dropped_duplicate_ids: set.dropped_duplicate_ids().to_vec(),
        // Signed order, verbatim. Never sorted — the signer's ordering is part
        // of what was signed — and never filtered to this seat: a fleet-wide
        // set carries other seats' records, and hiding them would hide exactly
        // the mis-scoped grant an operator opened this surface to find.
        records: set
            .records()
            .iter()
            .map(|record| record_to_proto(record, now))
            .collect(),
    }
}

/// Project one verified record onto the wire at `now`.
fn record_to_proto(
    record: &proxenos_mesh_cert::VerifiedGrantRecord,
    now: u64,
) -> proto::InstalledGrantRecordProto {
    // `valid_at` is the ONLY door to the binding, and deliberately so: it makes
    // a forgotten expiry check a compile-time failure for every enforcement
    // caller. A record outside its window therefore renders its window and no
    // bytes — and `within_validity_window`, not emptiness, is what tells a
    // consumer which case it is looking at, because a signed-EMPTY binding
    // verifies at this layer and fails only at per-class decoding.
    let current = record.valid_at(now);
    proto::InstalledGrantRecordProto {
        grant_id: record.grant_id().to_string(),
        class_discriminant: record.class(),
        record_format_version: record.profile().format_version(),
        // Display text only; a decoder selects its codec from the pair above.
        // An unknown discriminant renders "" rather than guessing — this
        // surface must not invent a name for a class it cannot resolve.
        grant_class: proxenos_grants::GrantClass::from_discriminant(record.class())
            .map(|c| c.as_str().to_string())
            .unwrap_or_default(),
        subject_user: record.subject_user().to_string(),
        seat_device_uuid: record.seat_device_uuid().to_string(),
        not_before_unix: record.not_before_unix(),
        expires_at_unix: record.expires_at_unix(),
        use_count: record.use_count().unwrap_or(0),
        human_in_loop: record.human_in_loop(),
        within_validity_window: current.is_some(),
        binding: current.map(|c| c.binding().to_vec()).unwrap_or_default(),
    }
}

/// Wall-clock unix seconds.
fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
