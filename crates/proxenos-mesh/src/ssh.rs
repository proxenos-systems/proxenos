// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The `proxenos/ssh/1` admission seam (gortyn/1.1, ADR 0029) — **RESERVED,
//! NOT BOUND.**
//!
//! This module reserves the ALPN name and the shape of the serving-side seam
//! and stops there. Nothing in this PR binds `proxenos/ssh/1`: no
//! `MeshConfig` field carries an [`SshHandler`], `MeshSupervisor::start`
//! never pushes the ALPN onto the endpoint's offer list, and
//! `SupervisorCore::register` closes any `ConnKind::Ssh` connection
//! `ssh-not-served` unconditionally. An inbound ssh connection is therefore
//! unreachable through the transport (the ALPN is not offered) AND refused if
//! it somehow arrives (fail closed, the coord/a2a idiom).
//!
//! Reserved now rather than at first use because an ALPN string is
//! wire-visible forever and the registry is append-only: gortyn/phase-1's
//! spike gate G1 calls for a `proxenos/ssh/1` accept-gate stub, and
//! gortyn/phase-2's stream bridge dials a fresh bidi stream on this ALPN over
//! the warm iroh connection. Naming it here keeps the enforcement PR's mesh
//! diff to wiring.
//!
//! What the enforcement increment adds on top of this file: the wire frames
//! (an encoded open — [`SshOpen`] below is the seam type, NOT yet a frame —
//! plus `SshAccepted`/`SshRefused`), `serve_ssh_conn` on `a2a::serve_conn`'s
//! shape, the `MeshConfig` handler field resolved from `[mesh].serve_ssh`,
//! the conditional `alpns.push` in `start()`, and the `register()` arm that
//! hands a configured handler the connection instead of closing it.
//!
//! **The ALPN string is frozen forever; this Rust seam is not.** The registry
//! row commits `proxenos/ssh/1` permanently, but [`SshHandler`], [`SshOpen`]
//! and [`SshAdmission`] carry no wire representation and have no PRODUCTION
//! implementor (only this module's test stub) — the enforcement increment may
//! reshape them freely. They exist so that increment's mesh diff is wiring
//! rather than design, not as a frozen contract.
//!
//! > **The `sweep()` landmine.** When the handler lands, its sweep clause
//! > must be scoped to `ConnKind::Ssh`. An UNSCOPED grant-coverage clause
//! > added to the existing `sweep()` applies ssh admission policy to EVERY
//! > connection kind and closes any connection lacking incidental ssh
//! > coverage. Presence, a2a, coord and inference are not grant-covered in
//! > the general case, so the realistic blast radius is fleet-wide.
//! >
//! > House the test in the
//! > `register_routes_*_fail_closed_and_the_sweep_covers_it` family — but
//! > that family's SHAPE does not discriminate here. Every assertion in it
//! > concerns the connection of the kind under test, so an ssh clone passes
//! > whether the new clause is scoped or is a bare registry-wide sweep. The
//! > assertion that actually catches the landmine is the complementary one:
//! > a live presence (or a2a/coord/inference) connection must still be
//! > REGISTERED after the grant sweep has run.
//! >
//! > Note the predicate split at that boundary: the sweep asks
//! > `proxenos_grants::covered` (retention — ledger and staleness skipped by
//! > design), while [`SshHandler::admit`] asks `proxenos_grants::verify`
//! > (a new operation — budget spent, staleness enforced). Swapping them is
//! > a fail-open in one direction and a torn-down live stream in the other.
//!
//! Like the a2a and inference modules, this crate carries the WIRE only and
//! stays audit-free and grant-blind: the injected handler (the daemon) runs
//! the whole gate and writes the seat's audit chain.

use proxenos_ipc::MeshId;
use proxenos_mesh_cert::AuthorizedSet;

/// What a dialing seat asks for when it opens an ssh stream: the target
/// service on the accepting seat, matched against the `ssh-admission` grant's
/// binding by the handler.
///
/// A seam type, not a frame — nothing encodes it yet. The enforcement
/// increment decides the wire representation (and may carry it as a distinct
/// prost message); the ALPN version is what freezes the stream semantics, not
/// this struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshOpen {
    /// The service the dialer wants to reach on the accepting seat.
    pub target_service: String,
}

/// The accepting seat's admission verdict for one ssh stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SshAdmission {
    /// Admitted — the enforcement increment splices the stream through.
    Accepted,
    /// Refused with an append-only reason string (the
    /// [`crate::a2a::A2aRefused`] vocabulary discipline: refusal reasons are
    /// append-only from birth).
    Refused {
        /// Why (append-only vocabulary).
        reason: String,
    },
}

/// The serving-side admission seam: to be injected via a `MeshConfig` field
/// by the daemon (which wraps its `GrantPlane`), keeping the dependency
/// direction intact — this crate never depends on the kernel and never learns
/// what a grant is. **Fail-closed binding** (the [`crate::a2a::A2aHandler`]
/// precedent): the supervisor will offer `proxenos/ssh/1` iff a handler is
/// configured. No handler is configurable yet, so the ALPN is never offered.
#[async_trait::async_trait]
pub trait SshHandler: Send + Sync {
    /// Admit or refuse one stream from the TLS-verified `peer`. `set` is the
    /// seat's CURRENT installed [`AuthorizedSet`], snapshotted per stream —
    /// every stream re-checks against it (authority is never cached).
    ///
    /// Admitting a stream is a NEW operation, so the daemon's implementor
    /// evaluates `ClassOperation::SshAdmission` through
    /// `proxenos_grants::verify` — the path that spends the counted budget
    /// and enforces set staleness. It must NOT use `proxenos_grants::covered`:
    /// that predicate deliberately skips both the ledger and staleness because
    /// it answers a different question — may an ALREADY-ADMITTED stream stay
    /// up — and it is the sweep's, not admission's. Using it here would admit
    /// on a stale set and never spend a budget.
    ///
    /// (Neither call has a `GrantPlane` wrapper yet; PR-1 ships the plane
    /// inert.) The handler owns all auditing.
    async fn admit(&self, peer: MeshId, set: AuthorizedSet, open: SshOpen) -> SshAdmission;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    struct Stub;

    #[async_trait::async_trait]
    impl SshHandler for Stub {
        async fn admit(&self, _peer: MeshId, _set: AuthorizedSet, open: SshOpen) -> SshAdmission {
            // `proxenos_grants::binding::TARGET_SERVICES` is the frozen
            // vocabulary and holds exactly `["ssh"]`.
            if open.target_service == "ssh" {
                SshAdmission::Accepted
            } else {
                SshAdmission::Refused {
                    reason: "unknown_service".into(),
                }
            }
        }
    }

    /// The seam has no production implementor in this PR, so the ONE property worth
    /// pinning is that it can be held exactly as the supervisor will hold it:
    /// `Arc<dyn SshHandler>`, `Send + Sync`. That makes the enforcement
    /// increment's wiring a compile-time certainty rather than an inspection
    /// — dyn-compatibility is easy to lose to a signature change and
    /// expensive to discover in the PR that depends on it.
    #[tokio::test]
    async fn the_seam_is_dyn_compatible_and_round_trips() {
        fn assert_send_sync<T: Send + Sync>(_: &T) {}

        let handler: Arc<dyn SshHandler> = Arc::new(Stub);
        assert_send_sync(&handler);

        let admitted = handler
            .admit(
                [0u8; 32],
                AuthorizedSet::default(),
                SshOpen {
                    target_service: "ssh".into(),
                },
            )
            .await;
        assert_eq!(admitted, SshAdmission::Accepted);

        let refused = handler
            .admit(
                [0u8; 32],
                AuthorizedSet::default(),
                SshOpen {
                    target_service: "telnet".into(),
                },
            )
            .await;
        assert_eq!(
            refused,
            SshAdmission::Refused {
                reason: "unknown_service".into()
            }
        );
    }
}
