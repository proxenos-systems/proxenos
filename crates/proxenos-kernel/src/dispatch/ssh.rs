// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The fleet-SSH dial door — IPC tags 102–103 (gortyn/2.2 P2-7, P2-9,
//! P2-11): the second mode-switching RPC on this surface (the tag-91
//! contract verbatim — every refusal answers in RPC mode BEFORE any switch),
//! the post-switch byte relay over the kernel's [`SshStream`], and the
//! `KnownHostsCommand` read of the pin store.
//!
//! proxd never terminates SSH: the relay moves the ssh client's own
//! transport bytes and counts them; it cannot read them.

use super::*;
use crate::ssh::{PinError, PinVerdict, SshDialActor, SshDialError, SshStream};
use std::path::Path;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

/// Post-switch chunk bound, BOTH directions — the workspace's ONE
/// `proxenos_types::SSH_CHUNK_MAX`, shared with the client so the two ends
/// cannot drift. The mesh splice reads 32 KiB chunks and the IPC frame cap
/// is 16 MiB; 64 KiB is the plan's ceiling and the client's read size. An
/// oversize inbound chunk is a non-conforming client and ends the relay.
pub(crate) const SSH_CHUNK_MAX: usize = proxenos_types::SSH_CHUNK_MAX;
/// `SshClosed.reason` — the target closed the stream cleanly.
pub(crate) const SSH_CLOSE_EOF: &str = "eof";
/// `SshClosed.reason` — a stream fault (read/write error, or an oversize
/// inbound chunk). A revoked admission surfaces here: the target closes the
/// QUIC connection and the dialer's read errors.
pub(crate) const SSH_CLOSE_ERROR: &str = "error";
/// `SshClosed.reason` — the daemon is shutting down.
pub(crate) const SSH_CLOSE_SHUTDOWN: &str = "shutdown";
/// `SshClosed.reason` — the dial's `SshDial` capability was revoked while the
/// relay ran, from any session or by a cascade (owed/release-readiness/t13/14).
/// The egress proxy's refusal word for the same event.
pub(crate) const SSH_CLOSE_CAPABILITY_REVOKED: &str = "capability_revoked";
/// `SshClosed.reason` — the dial's `SshDial` capability expired while the
/// relay ran (owed/release-readiness/t13/14).
pub(crate) const SSH_CLOSE_CAPABILITY_EXPIRED: &str = "capability_expired";
/// How long the `closed` frame waits for a client that does not read. After that
/// the connection closes without it.
const CLOSED_FRAME_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// The project-authored substitute for a target refusal reason that is not
/// one of the registered `DenyReason` strings — a peer-authored string never
/// reaches an operator's terminal unclassified (the tag-98 `gate_reason`
/// rule); every registered reason passes byte-exact (future/0096).
pub(crate) const UNREGISTERED_REFUSAL_REASON: &str = "unregistered_refusal_reason";

/// `SshDial` (tag 102): dial the fleet-SSH bridge to one seat and
/// mode-switch this connection into the byte relay.
///
/// Returns `Ok(true)` once the door has begun to send the OK (the caller must
/// then exit the dispatch loop). Every refusal answers an Error frame BEFORE any
/// switch and returns `Ok(false)` with the connection still in RPC mode —
/// the ladder order is normative (`invariants.md` §Mesh): uuid → service →
/// self (gortyn/5.3 P5-15) → dial seam → pin store → capability → dial →
/// pin → the capability again, only when a revocation or its expiry landed
/// since the capability rung (owed/release-readiness/t13/14).
pub(crate) async fn handle_ssh_dial(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SshDialRequest,
) -> Result<bool, KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    let user_id = ctx.user.id;
    let session_id = ctx.session_id;
    let shutdown = ctx.shutdown;

    let Ok(target) = Uuid::parse_str(&req.target_device_uuid).map(|u| u.to_string()) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "target_device_uuid is not a UUID",
        )
        .await?;
        return Ok(false);
    };
    let service = if req.target_service.is_empty() {
        proxenos_grants::binding::TARGET_SERVICES[0]
    } else {
        req.target_service.as_str()
    };
    // ONE home for the service vocabulary: the grant class's own list. A
    // second service arrives as an admission-v2 profile there, never as a
    // door-local string.
    if !proxenos_grants::binding::TARGET_SERVICES.contains(&service) {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "target_service is not a known fleet-SSH service",
        )
        .await?;
        return Ok(false);
    }
    // gortyn/5.3 P5-15: this seat's own device, refused before the seam —
    // a seat dialing itself is refused at both ends (gortyn/phase-4's
    // doctrine; the agent door's `refuse_forward_seat_if_local`). Without it
    // the mesh answered a misleading `unavailable` (the transport refuses to
    // connect to its own endpoint). A seat that cannot name itself skips the
    // rung; the dial decides.
    if crate::ssh_egress::is_own_seat(kernel.grants.as_deref(), &target) {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "target_device_uuid is this seat's own device; a seat never dials itself",
        )
        .await?;
        return Ok(false);
    }
    let Some(dialer) = kernel.ssh_dialer.get() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "ssh dialing is not configured on this seat (no [mesh] config, or a mesh-less build)",
        )
        .await?;
        return Ok(false);
    };
    let Some(pins) = kernel.ssh_pins.get() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "the ssh host-key pin store is not available on this daemon",
        )
        .await?;
        return Ok(false);
    };
    // gortyn/2.2 P2-9: seq-2 grants are UNCOUNTED on this door. The target's
    // ssh-admission verdict spends nothing (`GrantLedger` untouched) and the
    // dialer keeps no per-dial budget; the pass proves the local check ran
    // and binds nothing further — the seam takes no pass because admission
    // authority lives on the TARGET. The named deferred pair: counted ssh
    // budgets + the tag-99 spent-count read (phase-1's deferral does not
    // fire this phase).
    let required = CapabilityGrant::SshDial {
        target_device_uuids: vec![target.clone()],
    };
    // Subscribed BEFORE the check (owed/release-readiness/t13/14, t13/04's
    // order): a revocation that commits before the check is refused by it,
    // and one after this line marks the receiver, so it is judged before the
    // switch or by the relay.
    let mut revocations = kernel.capabilities.revocations();
    let Some(pass) = check_supplied_capability(
        kernel,
        conn,
        request_id,
        user_id,
        session_id,
        &req.dial_capability_id,
        &required,
        "ssh_dial",
    )
    .await?
    else {
        return Ok(false);
    };
    let held = HeldCapability::new(kernel, &pass, required, session_id, "ssh_dial re-check");

    let dialed = match dialer
        .open_ssh(
            target.clone(),
            service.to_owned(),
            SshDialActor {
                user: Some(user_id),
                session: Some(session_id),
                // The host door dials for the operator's session, never for
                // a sandbox: its flow row keeps `actor_sandbox` NULL.
                sandbox: None,
            },
            // No per-door stream cap: the cap is the egress branch's alone,
            // whose untrusted caller is a sandbox (gortyn/phase-5 decision 5).
            None,
        )
        .await
    {
        Ok(d) => d,
        Err(e) => {
            let (code, message) = ssh_dial_error_wire_code(&e, &target);
            send_error(conn, request_id, code, &message).await?;
            return Ok(false);
        }
    };
    // The pin check is the LAST rung and runs on the admitted stream's
    // material; a refusal here drops the stream pre-splice — the guard
    // lands a zero-byte `clean = false` flow row by design (one row per
    // ACCEPTED stream per end).
    match pins.pin_or_verify(&target, &dialed.host_keys) {
        Ok(PinVerdict::Pinned | PinVerdict::Verified) => {}
        Ok(PinVerdict::Mismatch { pinned_at }) => {
            drop(dialed);
            let message = pin_mismatch_message(&target, &pinned_at, pins.path());
            send_error(conn, request_id, error_codes::PERMISSION_DENIED, &message).await?;
            return Ok(false);
        }
        Err(e) => {
            drop(dialed);
            send_error(
                conn,
                request_id,
                error_codes::INTERNAL,
                &pin_fault_message(&e),
            )
            .await?;
            return Ok(false);
        }
    }

    // A revocation or expiry that landed during the dial is judged before
    // the switch, so the client never relays a byte under it and the refusal
    // keeps the tag-91 contract (an Error frame, the connection still in RPC
    // mode).
    if let Err(e) = held.check_if_due(&mut revocations).await {
        drop(dialed);
        map_capability_error_to_wire(conn, request_id, e).await?;
        return Ok(false);
    }

    let refused = async { ssh_refusal_close_reason(held.refusal(revocations).await.as_ref()) };
    switch_to_ssh_relay(conn, request_id, dialed.stream, shutdown, refused).await?;
    Ok(true)
}

/// The mode switch, then the relay: after the OK frame, the connection carries
/// SshClientFrame / SshServerFrame until close. The OK waits for as long as a
/// client that does not read leaves no room for it: a refusal or a shutdown
/// ends that wait too. The dialed stream is then dropped and the connection
/// closes with no `closed` frame, because a part of the OK may be out.
async fn switch_to_ssh_relay(
    conn: &mut Connection,
    request_id: u64,
    stream: Box<dyn SshStream>,
    shutdown: &CancellationToken,
    refused: impl std::future::Future<Output = &'static str>,
) -> Result<(), KernelError> {
    tokio::pin!(refused);
    let ok = proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SshDial(
            proto::SshDialResponse {},
        )),
    };
    tokio::select! {
        biased;
        sent = conn.send(&ok) => sent?,
        _ = shutdown.cancelled() => return Ok(()),
        _ = &mut refused => return Ok(()),
    }
    run_ssh_relay(conn, stream, shutdown, refused).await;
    Ok(())
}

/// The close reason for a held `SshDial` that was refused
/// ([`HeldCapability::refusal`]). A refusal that is neither a revocation nor
/// an expiry (a store fault, a generation whose sender is gone) is `error`.
fn ssh_refusal_close_reason(refusal: Option<&CapabilityError>) -> &'static str {
    match refusal {
        Some(CapabilityError::Revoked) => SSH_CLOSE_CAPABILITY_REVOKED,
        Some(CapabilityError::Expired) => SSH_CLOSE_CAPABILITY_EXPIRED,
        _ => SSH_CLOSE_ERROR,
    }
}

/// `SshKnownHosts` (tag 103): the pinned host keys for one seat — the
/// `KnownHostsCommand` read. `SystemMetadata`-gated like the local audit
/// read; LOCAL, RAM+file only, never a dial; an unpinned seat is an EMPTY
/// answer (a state), an unset store is `unavailable`.
pub(crate) async fn handle_ssh_known_hosts(
    ctx: &mut DispatchCtx<'_>,
    req: proto::SshKnownHostsRequest,
) -> Result<(), KernelError> {
    let kernel: &Kernel = ctx.kernel;
    let conn = &mut *ctx.conn;
    let request_id = ctx.request_id;
    if !require_session_grant(
        kernel,
        conn,
        request_id,
        ctx.user.id,
        ctx.session_id,
        &CapabilityGrant::SystemMetadata,
        "ssh_known_hosts",
    )
    .await?
    {
        return Ok(());
    }
    let Some(pins) = kernel.ssh_pins.get() else {
        send_error(
            conn,
            request_id,
            error_codes::UNAVAILABLE,
            "the ssh host-key pin store is not available on this daemon",
        )
        .await?;
        return Ok(());
    };
    let Some(target) = parse_mesh_host(&req.host) else {
        send_error(
            conn,
            request_id,
            error_codes::BAD_REQUEST,
            "host is not a device uuid (bare or <uuid>.mesh)",
        )
        .await?;
        return Ok(());
    };
    let lines = match pins.pinned_keys(&target) {
        Ok(lines) => lines,
        Err(e) => {
            send_error(
                conn,
                request_id,
                error_codes::INTERNAL,
                &pin_fault_message(&e),
            )
            .await?;
            return Ok(());
        }
    };
    conn.send(&proto::ServerFrame {
        request_id,
        body: Some(proto::server_frame::Body::SshKnownHosts(
            proto::SshKnownHostsResponse { lines },
        )),
    })
    .await?;
    Ok(())
}

/// `<uuid>.mesh` or a bare uuid → the canonical uuid; anything else `None`.
/// The suffix compares ASCII-case-insensitively (OpenSSH lowercases host
/// tokens, an operator may not).
pub(crate) fn parse_mesh_host(host: &str) -> Option<String> {
    let host = host.trim();
    let bare = match host.len().checked_sub(".mesh".len()) {
        Some(cut) if host.is_char_boundary(cut) && host[cut..].eq_ignore_ascii_case(".mesh") => {
            &host[..cut]
        }
        _ => host,
    };
    Uuid::parse_str(bare).ok().map(|u| u.to_string())
}

/// Pure half of the dial-error mapping: [`SshDialError`] → one of the eight
/// append-only wire codes (the table `crate::ssh` documents), plus the
/// message a client renders. `Refused` carries the target's reason — see
/// [`relayable_deny_reason`].
pub(crate) fn ssh_dial_error_wire_code(err: &SshDialError, target: &str) -> (&'static str, String) {
    match err {
        SshDialError::UnknownPeer(device) => (
            error_codes::NOT_FOUND,
            format!("peer device {device} is not in the installed authorized set"),
        ),
        SshDialError::Unavailable(message) => (error_codes::UNAVAILABLE, message.clone()),
        SshDialError::Refused(reason) => {
            let reason = relayable_deny_reason(reason);
            let mut message = format!("target {target} refused the ssh dial: {reason}");
            // The one refusal that no grant explains: the fault is on the target's
            // own machine, so the person who dials gets the sentence too. It is
            // this seat's registered text, never the target's words.
            if reason == proxenos_grants::DenyReason::TargetServiceUnverified.as_str()
                && let Some(text) = proxenos_audit::agent_refusal_gloss(reason)
            {
                message = format!("{message}: {text}");
            }
            (error_codes::PERMISSION_DENIED, message)
        }
        SshDialError::Protocol(message) => (
            error_codes::INTERNAL,
            format!("ssh dial protocol fault: {message}"),
        ),
    }
}

/// A target's refusal reason as the door relays it: byte-exact iff it is one
/// of the registered `grant.denied` reasons (`GRANT_DENIAL_REASONS`, the
/// vocabulary future/0096 asks to surface) that a target can honestly author,
/// else the project-authored [`UNREGISTERED_REFUSAL_REASON`].
///
/// The four approval outcomes are NOT relayed (`LOCAL_ONLY_REASONS`,
/// gortyn/phase-6): only an ask on a seat's own local agent door writes one,
/// and an `ssh-admission` verdict never asks (PRD decision 7), so a target that
/// answers a dial with `approval_declined` is lying or skewed — and printed in
/// the operator's terminal it would read as a human's decision. The same ONE
/// list the agent relay gate refuses, so the two relays cannot drift; what
/// remains relayable is gortyn/1.1's twelve, `target_service_unverified`
/// (future/0284) and `no_capability_key` (coordinator-roles part 1).
pub(crate) fn relayable_deny_reason(reason: &str) -> &str {
    if proxenos_audit::GRANT_DENIAL_REASONS.contains(&reason)
        && !proxenos_audit::LOCAL_ONLY_REASONS.contains(&reason)
    {
        reason
    } else {
        UNREGISTERED_REFUSAL_REASON
    }
}

/// The pin-mismatch refusal: names the seat, when the conflicting entry was
/// pinned, the file, and the remedy. The `host key pin mismatch for` prefix
/// is stable — a client may match it for a friendlier render.
pub(crate) fn pin_mismatch_message(target: &str, pinned_at: &str, path: &Path) -> String {
    format!(
        "host key pin mismatch for {target}.mesh: the served sshd host keys differ from the set \
         pinned at {pinned_at}; if this seat's host keys were legitimately rotated, remove its \
         entry (ssh-keygen -R {target}.mesh -f {path}) and dial again to re-pin",
        path = path.display()
    )
}

pub(crate) fn pin_fault_message(err: &PinError) -> String {
    format!("ssh host-key pin store fault: {err}")
}

/// The post-switch relay: mesh-stream bytes → `output_chunk`s, client
/// `stdin_chunk`s → the mesh stream, until the target closes (`closed{eof}`),
/// a stream fault (`closed{error}`), the daemon stops (`closed{shutdown}`),
/// the dial's capability is refused on a re-check after a revocation or at
/// its expiry (`closed{capability_revoked}` / `closed{capability_expired}`,
/// owed/release-readiness/t13/14), or
/// the client goes away (no frame — nobody to send it to). Runs INLINE on
/// the connection task, like the attach relay, so the dialed stream's
/// flow-audit guard drops here, before the daemon's connection drain
/// reaches the flow-audit pump. Each direction is its own future: target
/// input backpressure cannot starve target output (or shutdown), and partial
/// target writes are counted as they succeed.
pub(crate) async fn run_ssh_relay(
    conn: &mut Connection,
    stream: Box<dyn SshStream>,
    shutdown: &CancellationToken,
    refused: impl std::future::Future<Output = &'static str>,
) {
    let (mut client_tx, mut client_rx) = conn.split();
    let (mut target_rx, mut target_tx) = tokio::io::split(stream);
    let mut bytes_up: u64 = 0;
    let mut bytes_down: u64 = 0;
    let mut cut = false;
    // `None` = the client vanished: nothing to tell, nobody to tell it to.
    let reason: Option<&'static str> = {
        let upstream = async {
            loop {
                let frame = match client_rx.recv::<proto::SshClientFrame>().await {
                    Ok(Some(frame)) => frame,
                    // Client gone (clean EOF or error).
                    Ok(None) | Err(_) => return None,
                };
                let Some(proto::ssh_client_frame::Body::StdinChunk(chunk)) = frame.body else {
                    continue;
                };
                if chunk.len() > SSH_CHUNK_MAX {
                    return Some(SSH_CLOSE_ERROR);
                }

                let mut written = 0;
                while written < chunk.len() {
                    match target_tx.write(&chunk[written..]).await {
                        Ok(0) | Err(_) => return Some(SSH_CLOSE_ERROR),
                        Ok(n) => {
                            written += n;
                            bytes_up += n as u64;
                        }
                    }
                }
            }
        };
        let downstream = async {
            let mut buf = vec![0u8; SSH_CHUNK_MAX];
            loop {
                let n = match target_rx.read(&mut buf).await {
                    Ok(0) => return Some(SSH_CLOSE_EOF),
                    Ok(n) => n,
                    Err(_) => return Some(SSH_CLOSE_ERROR),
                };
                bytes_down += n as u64;
                let frame = proto::SshServerFrame {
                    body: Some(proto::ssh_server_frame::Body::OutputChunk(
                        buf[..n].to_vec(),
                    )),
                };
                if client_tx.send(&frame).await.is_err() {
                    return None;
                }
            }
        };
        tokio::pin!(upstream, downstream, refused);
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => Some(SSH_CLOSE_SHUTDOWN),
            reason = &mut refused => {
                cut = true;
                Some(reason)
            }
            result = &mut downstream => result,
            result = &mut upstream => result,
        }
    };
    // Courtesy FIN so the target's splice reads EOF rather than a reset; a
    // no-op error on a stream that is already dead. Not after a refusal: the
    // guard resets a stream that is dropped without one, and the target then
    // lets go of it at once instead of delivering what it still holds.
    if !cut {
        let _ = target_tx.shutdown().await;
    }
    // The target halves drop HERE, on the connection task: the daemon's
    // `DialedStreamGuard` lands the dialed `ssh.stream_closed` row. Before the
    // `closed` frame, whose send waits while the client does not read.
    drop(target_rx);
    drop(target_tx);
    if let Some(reason) = reason {
        let frame = proto::SshServerFrame {
            body: Some(proto::ssh_server_frame::Body::Closed(proto::SshClosed {
                reason: reason.to_owned(),
                bytes_up,
                bytes_down,
            })),
        };
        let sent = tokio::time::timeout(CLOSED_FRAME_WAIT, client_tx.send(&frame)).await;
        if sent.is_err() {
            tracing::warn!(
                reason,
                bytes_up,
                bytes_down,
                "the ssh dial's client does not read: closed without the closed frame"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::pin::Pin;
    #[cfg(unix)]
    use std::sync::atomic::{AtomicBool, Ordering};
    #[cfg(unix)]
    use std::task::{Context, Poll};

    use super::*;

    /// The close reason of every kind of refusal a held `SshDial` can meet.
    #[test]
    fn a_refused_dial_capability_closes_with_its_reason() {
        for (refusal, reason) in [
            (Some(CapabilityError::Revoked), "capability_revoked"),
            (Some(CapabilityError::Expired), "capability_expired"),
            (Some(CapabilityError::NotFound), "error"),
            (None, "error"),
        ] {
            assert_eq!(ssh_refusal_close_reason(refusal.as_ref()), reason);
        }
    }

    const TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

    /// The (code, message) table for every `SshDialError` variant — only
    /// the eight wire codes, the documented map, and the registered-reason
    /// relay on `Refused`.
    #[test]
    fn ssh_dial_error_wire_codes_are_the_pinned_table() {
        use SshDialError as E;
        let cases: Vec<(E, &str, String)> = vec![
            (
                E::UnknownPeer(TARGET.into()),
                error_codes::NOT_FOUND,
                format!("peer device {TARGET} is not in the installed authorized set"),
            ),
            (
                E::Unavailable("supervisor stopped".into()),
                error_codes::UNAVAILABLE,
                "supervisor stopped".into(),
            ),
            (
                E::Refused("no_matching_grant".into()),
                error_codes::PERMISSION_DENIED,
                format!("target {TARGET} refused the ssh dial: no_matching_grant"),
            ),
            // future/0284: the reason, then the operator's sentence for it.
            (
                E::Refused("target_service_unverified".into()),
                error_codes::PERMISSION_DENIED,
                format!(
                    "target {TARGET} refused the ssh dial: target_service_unverified: this seat \
                     could not confirm that the SSH server (sshd) holds the port, so it did not \
                     connect you."
                ),
            ),
            // coordinator-roles part 1: a reason alone, as the twelve are.
            (
                E::Refused("no_capability_key".into()),
                error_codes::PERMISSION_DENIED,
                format!("target {TARGET} refused the ssh dial: no_capability_key"),
            ),
            (
                E::Refused("<script>alert(1)</script>".into()),
                error_codes::PERMISSION_DENIED,
                format!("target {TARGET} refused the ssh dial: unregistered_refusal_reason"),
            ),
            // gortyn/phase-6: a registered reason no target can honestly
            // author (admission never asks a human) reads as the fixed token,
            // never as "a human declined" in the operator's terminal.
            (
                E::Refused("approval_declined".into()),
                error_codes::PERMISSION_DENIED,
                format!("target {TARGET} refused the ssh dial: unregistered_refusal_reason"),
            ),
            (
                E::Protocol("empty ssh decision".into()),
                error_codes::INTERNAL,
                "ssh dial protocol fault: empty ssh decision".into(),
            ),
        ];
        for (err, code, message) in cases {
            assert_eq!(ssh_dial_error_wire_code(&err, TARGET), (code, message));
        }
    }

    /// Every registered denial reason a target can author relays byte-exact;
    /// the four local-only approval outcomes and anything unregistered are
    /// replaced by the project-authored token.
    #[test]
    fn refused_reason_relay_is_registry_gated() {
        for reason in proxenos_audit::GRANT_DENIAL_REASONS {
            if proxenos_audit::LOCAL_ONLY_REASONS.contains(reason) {
                assert_eq!(
                    relayable_deny_reason(reason),
                    UNREGISTERED_REFUSAL_REASON,
                    "{reason} is local-only: no target can honestly author it"
                );
            } else {
                assert_eq!(relayable_deny_reason(reason), *reason);
            }
        }
        // gortyn/phase-6, spelled out: registered, and never relayed from a
        // target — so exactly gortyn/1.1's twelve, future/0284's one and
        // coordinator-roles part 1's one relay.
        for local_only in [
            "approval_timeout",
            "approval_declined",
            "approval_failed",
            "approval_withdrawn",
        ] {
            assert!(proxenos_audit::GRANT_DENIAL_REASONS.contains(&local_only));
            assert_eq!(
                relayable_deny_reason(local_only),
                UNREGISTERED_REFUSAL_REASON
            );
        }
        assert_eq!(
            proxenos_audit::GRANT_DENIAL_REASONS
                .iter()
                .filter(|r| relayable_deny_reason(r) == **r)
                .count(),
            14,
            "the relay accepts gortyn/1.1's twelve, target_service_unverified, \
             no_capability_key, and nothing a target cannot author"
        );
        for foreign in [
            "",
            "NO_MATCHING_GRANT",
            "no_matching_grant ",
            "\u{1b}[31mred",
            "denied",
        ] {
            assert_eq!(relayable_deny_reason(foreign), UNREGISTERED_REFUSAL_REASON);
        }
    }

    #[test]
    fn parse_mesh_host_table() {
        let upper = TARGET.to_uppercase();
        let cases: Vec<(String, Option<&str>)> = vec![
            (format!("{TARGET}.mesh"), Some(TARGET)),
            (TARGET.to_owned(), Some(TARGET)),
            (format!("{upper}.MESH"), Some(TARGET)),
            (format!("  {TARGET}.mesh\n"), Some(TARGET)),
            (format!("{{{TARGET}}}"), Some(TARGET)),
            ("mac-dev.mesh".into(), None),
            (format!("{TARGET}.mesh.local"), None),
            (format!("[{TARGET}.mesh]:2222"), None),
            (".mesh".into(), None),
            (String::new(), None),
        ];
        for (input, expected) in cases {
            assert_eq!(
                parse_mesh_host(&input).as_deref(),
                expected,
                "input {input:?}"
            );
        }
    }

    #[test]
    fn pin_mismatch_message_names_seat_time_file_and_remedy() {
        let m = pin_mismatch_message(
            TARGET,
            "2026-08-24T10:00:00Z",
            Path::new("/var/lib/proxenos/ssh/host-pins"),
        );
        assert!(m.starts_with(&format!("host key pin mismatch for {TARGET}.mesh:")));
        assert!(m.contains("pinned at 2026-08-24T10:00:00Z"));
        assert!(m.contains(&format!(
            "ssh-keygen -R {TARGET}.mesh -f /var/lib/proxenos/ssh/host-pins"
        )));
    }

    /// t13/219: the dial's OK waits for a client that does not read. `end`
    /// must end that wait: the dialed stream is dropped and the door is done.
    #[cfg(unix)]
    async fn ends_while_the_ok_waits(end: fn(&CancellationToken, &CancellationToken)) {
        use std::time::Duration;
        const DEADLINE: Duration = Duration::from_secs(5);

        let (door_side, client_side) = full_client_socket();
        let (stream, mut far) = tokio::io::duplex(64);
        let (shutdown, refuse) = (CancellationToken::new(), CancellationToken::new());
        let door = tokio::spawn({
            let (shutdown, refuse) = (shutdown.clone(), refuse.clone());
            async move {
                let mut conn = Connection::from_uds_server(door_side).unwrap();
                let refused = async move {
                    refuse.cancelled().await;
                    SSH_CLOSE_CAPABILITY_REVOKED
                };
                switch_to_ssh_relay(&mut conn, 1, Box::new(stream), &shutdown, refused).await
            }
        });
        // Time for the door to park on the OK.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            !door.is_finished(),
            "the door did not wait on the OK: the test means nothing"
        );
        end(&shutdown, &refuse);
        let ended = tokio::time::timeout(DEADLINE, door).await;
        assert!(
            matches!(ended, Ok(Ok(Ok(())))),
            "the door must end while the OK waits, got {ended:?}"
        );
        let mut buf = [0u8; 1];
        let read = tokio::time::timeout(DEADLINE, far.read(&mut buf)).await;
        assert!(
            matches!(read, Ok(Ok(0))),
            "the target must read EOF, got {read:?}"
        );
        drop(client_side);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_refusal_ends_a_dial_whose_ok_waits_for_the_client() {
        ends_while_the_ok_waits(|_shutdown, refuse| refuse.cancel()).await;
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn shutdown_ends_a_dial_whose_ok_waits_for_the_client() {
        ends_while_the_ok_waits(|shutdown, _refuse| shutdown.cancel()).await;
    }

    /// t13/219: a client that has stopped reading holds the `closed` frame
    /// back, but not the dialed stream: that is dropped first.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_client_that_does_not_read_does_not_keep_the_dialed_stream() {
        use std::time::Duration;

        let (door_side, client_side) = full_client_socket();
        let (stream, mut far) = tokio::io::duplex(64);
        let relay = tokio::spawn(async move {
            let mut conn = Connection::from_uds_server(door_side).unwrap();
            let shutdown = CancellationToken::new();
            let refused = std::future::ready(SSH_CLOSE_CAPABILITY_REVOKED);
            run_ssh_relay(&mut conn, Box::new(stream), &shutdown, refused).await;
        });
        // The FIN alone still takes the target's bytes; a dropped stream
        // refuses them.
        let dropped = tokio::time::timeout(Duration::from_secs(5), async {
            while far.write_all(b"x").await.is_ok() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
        assert!(
            dropped.is_ok(),
            "the dialed stream is kept while the closed frame waits"
        );
        assert!(
            !relay.is_finished(),
            "the closed frame did not wait: the test means nothing"
        );
        relay.abort();
        drop(client_side);
    }

    /// A stream that notes whether its own half was ended.
    #[cfg(unix)]
    struct NotesItsEnd(tokio::io::DuplexStream, std::sync::Arc<AtomicBool>);

    #[cfg(unix)]
    impl tokio::io::AsyncRead for NotesItsEnd {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_read(cx, buf)
        }
    }

    #[cfg(unix)]
    impl tokio::io::AsyncWrite for NotesItsEnd {
        fn poll_write(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            data: &[u8],
        ) -> Poll<std::io::Result<usize>> {
            Pin::new(&mut self.0).poll_write(cx, data)
        }

        fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
            Pin::new(&mut self.0).poll_flush(cx)
        }

        fn poll_shutdown(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<std::io::Result<()>> {
            self.1.store(true, Ordering::SeqCst);
            Pin::new(&mut self.0).poll_shutdown(cx)
        }
    }

    /// A refusal cuts: the stream is dropped without its end, which the daemon's guard
    /// turns into a reset. A client that is gone and a stop of the daemon end it.
    #[cfg(unix)]
    #[tokio::test]
    async fn only_a_refused_relay_drops_its_stream_without_an_end() {
        #[derive(Clone, Copy, Debug, PartialEq)]
        enum Why {
            Refused,
            ClientGone,
            DaemonStops,
        }
        for why in [Why::Refused, Why::ClientGone, Why::DaemonStops] {
            let (door_side, client_side) = tokio::net::UnixStream::pair().unwrap();
            let client_side = (why != Why::ClientGone).then_some(client_side);
            let mut conn = Connection::from_uds_server(door_side).unwrap();
            let (stream, _far) = tokio::io::duplex(64);
            let ended = std::sync::Arc::new(AtomicBool::new(false));
            let shutdown = CancellationToken::new();
            if why == Why::DaemonStops {
                shutdown.cancel();
            }
            let refused = async {
                if why != Why::Refused {
                    std::future::pending::<()>().await;
                }
                SSH_CLOSE_CAPABILITY_REVOKED
            };
            let stream = Box::new(NotesItsEnd(stream, ended.clone()));
            let relay = run_ssh_relay(&mut conn, stream, &shutdown, refused);
            tokio::time::timeout(std::time::Duration::from_secs(5), relay)
                .await
                .expect("the relay ends");
            assert_eq!(ended.load(Ordering::SeqCst), why != Why::Refused, "{why:?}");
            drop(client_side);
        }
    }

    #[cfg(unix)]
    #[tokio::test(start_paused = true)]
    async fn the_closed_frame_waits_ten_seconds_for_a_client_that_does_not_read() {
        use std::time::Duration;

        let (door_side, _client_side) = full_client_socket();
        let (stream, _far) = tokio::io::duplex(64);
        let mut conn = Connection::from_uds_server(door_side).unwrap();
        let shutdown = CancellationToken::new();
        let refused = std::future::ready(SSH_CLOSE_CAPABILITY_REVOKED);
        let started = tokio::time::Instant::now();
        let relay = run_ssh_relay(&mut conn, Box::new(stream), &shutdown, refused);
        tokio::time::timeout(Duration::from_secs(60), relay)
            .await
            .expect("the relay ends although the client does not read");
        let waited = started.elapsed();
        assert!(
            (Duration::from_secs(10)..Duration::from_secs(11)).contains(&waited),
            "the closed frame waited {waited:?}"
        );
    }
}
