// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Per-connection egress handling: identify the sandbox, parse the
//! `CONNECT`, match the policy, re-check the capability, audit, and (on
//! allow) byte-copy a TLS tunnel through to the real destination. A declared
//! fleet seat (`<uuid>.mesh`, gortyn/phase-5) is never resolved: it goes to
//! the mesh dial seam, the host's fleet-SSH dialer, and every refusal on that
//! path fails closed.
//!
//! The proxy is **CONNECT-style passthrough** (locked in the v1.0/3.2 design
//! note): it reads the destination from the `CONNECT` request line but
//! never sees the TLS bytes that follow — credentials brokered into
//! `Authorization` headers stay end-to-end encrypted.

// Windows enters the transport-neutral serving path through its per-UVM
// HvSocket accept loop. Keep the non-Unix dead-code allowance for helpers whose
// Unix attribution arm is intentionally absent there; it is inert on
// macOS/Linux.
#![cfg_attr(not(unix), allow(dead_code))]

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use proxenos_audit::{AuditLogExt, build_event};
use proxenos_capabilities::address::{AddressClass, classify};
use proxenos_capabilities::{
    CapabilityError, CapabilityGrant, CheckContext, NetworkPolicy, Protocol, is_mesh_host,
    mesh_seat_of_host,
};
#[cfg(unix)]
use proxenos_ipc::read_peer_info;
use proxenos_proto::audit as audit_proto;
use proxenos_types::{CapabilityId, SandboxId};
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, copy_bidirectional};
use tokio::net::TcpStream;
#[cfg(unix)]
use tokio::net::UnixStream;
use tokio::sync::{OwnedSemaphorePermit, watch};
use uuid::Uuid;

use super::EgressProxy;
use super::connect_parser::parse_connect;
use super::mesh::{
    MeshDialActor, MeshDialFailure, MeshDialSeam, MeshPrecheckRefusal, MeshStreamSlot,
};
use super::policy_registry::RegisteredPolicy;

/// Upper bound on the `CONNECT` header block we will buffer before
/// giving up. A well-formed CONNECT is a few hundred bytes; anything
/// larger is malformed or hostile.
const MAX_HEAD_BYTES: usize = 8 * 1024;

/// Handle a single accepted **UDS** egress connection (Linux). Resolve
/// the originating sandbox from the peer's PID, then hand off to the
/// transport-neutral [`serve`]. Errors are logged and the connection
/// dropped; this never propagates — one bad connection must not take
/// down the accept loop.
///
/// Unix-only: `UnixStream` + the `SO_PEERCRED` PID lookup (`read_peer_info`)
/// have no Windows analogue. The Windows backend attributes by HvSocket `VmId`,
/// not peer PID, and will hand its stream to [`serve`] directly (M12.4).
#[cfg(unix)]
pub(super) async fn handle_uds_connection(
    proxy: &EgressProxy,
    client: UnixStream,
    permit: tokio::sync::OwnedSemaphorePermit,
) {
    // 1. Identify the originating sandbox from the peer's PID. A
    //    connection we cannot attribute is dropped silently (no policy
    //    to check it against, no sandbox to attribute an audit row to).
    let pid = match read_peer_info(&client) {
        Ok(info) => match info.pid {
            Some(pid) => pid,
            None => {
                tracing::warn!("egress connection with no peer pid; dropping");
                return;
            }
        },
        Err(e) => {
            tracing::warn!(error = %e, "failed to read egress peer credentials; dropping");
            return;
        }
    };
    let sandbox_id = match proxy.attribution.lookup_pid(pid).await {
        Some(id) => id,
        None => {
            tracing::warn!(pid, "egress connection from unattributed pid; dropping");
            return;
        }
    };
    serve(proxy, sandbox_id, client, permit).await;
}

/// Serve one accepted egress connection whose originating `sandbox_id`
/// is already resolved. Transport-neutral: the UDS path
/// ([`handle_uds_connection`]) resolves the sandbox from the peer PID,
/// and the macOS per-VM vsock listener (v1.0/3.5) knows it from the VM's
/// CID — both call here with any [`AsyncRead`]`+`[`AsyncWrite`] byte
/// stream. Reads the `CONNECT`, matches the policy, re-checks the
/// capability, audits, and (on allow) splices an end-to-end-encrypted
/// tunnel.
pub(super) async fn serve<S>(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    mut client: S,
    permit: tokio::sync::OwnedSemaphorePermit,
) where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Shared with a name's lookup (row 6f), which may outlive this
    // connection past `RESOLVE_DEADLINE`: the permit is released when both
    // have ended.
    let permit = Arc::new(permit);
    // 2. Load the sandbox's registered egress policy.
    let reg = match proxy.registry.get(sandbox_id).await {
        Some(reg) => reg,
        None => {
            tracing::warn!(
                sandbox_id = %sandbox_id.0,
                "egress connection from sandbox with no registered policy; dropping"
            );
            return;
        }
    };

    // 3. Read and parse the CONNECT request line.
    let head = match read_head(&mut client, proxy.head_read_deadline).await {
        Ok(head) => head,
        Err(e) => {
            tracing::warn!(error = %e, sandbox_id = %sandbox_id.0, "failed to read CONNECT head");
            return;
        }
    };
    let target = match parse_connect(&head) {
        Ok(target) => target,
        Err(e) => {
            tracing::warn!(error = %e, sandbox_id = %sandbox_id.0, "malformed CONNECT request");
            let _ = client.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
            return;
        }
    };

    let event_id = Uuid::new_v4().to_string();
    // Wall-clock birth of this connection: the `started_at` of its
    // `network_connections` row, allowed or denied, and the start of the
    // `duration_ms` its close records.
    let started_wall = OffsetDateTime::now_utc();

    // The one policy read (ADR 0037): which DECLARED protocol admits this
    // (host, port), in port-affine order. The proxy is CONNECT-passthrough
    // — it never sees the stream and never classifies it — so the label
    // every row of this connection carries is the recipe author's
    // declaration when one admits, and otherwise the same scheme-default
    // macro that leads the port-affine order (`:22` → `ssh`, `:443` →
    // `https`, anything else → `tcp`). Computed before the attempt row
    // because that row is emitted before the decision.
    let admitting = reg.policy.admitting_protocol(&target.host, target.port);
    let protocol = admitting
        .unwrap_or(match target.port {
            22 => Protocol::Ssh,
            443 => Protocol::Https,
            _ => Protocol::Tcp,
        })
        .as_str();

    // 4. The connection has a recognizable target: record the attempt.
    emit_attempted(
        proxy,
        sandbox_id,
        &reg,
        &target.host,
        target.port,
        protocol,
        &event_id,
    )
    .await;

    // gortyn/5.1 P5-2a: the proxy claims the WHOLE `.mesh` suffix,
    // normalized exactly as `DnsHostPattern::matches` normalizes a target,
    // whatever the port or the admitting label. A claimed host is mesh or
    // refuse — it never reaches step 8's `TcpStream::connect`, the system
    // resolver (gortyn/phase-2 decision 8's "mesh or nothing"). Defence in
    // depth behind the shape rule at the writer and use doors.
    let mesh = is_mesh_host(&target.host);
    // The canonical seat a `.mesh` request names, once row 5 has admitted it.
    let seat = if mesh {
        mesh_request_admitted(&reg.policy, &target.host, target.port, admitting)
    } else {
        None
    };

    // 5. Policy match: some declared destination must admit (host, port)
    //    under one of ITS declared protocols. `None` is the same refusal
    //    as before; `allow_http` and the explicit-ports rule for `Tcp`
    //    are inside `permits`. A `.mesh` host must ALSO pass the whole-
    //    request, whole-policy check (P5-2a; the Codex review's Q4).
    if admitting.is_none() || (mesh && seat.is_none()) {
        refuse(
            proxy,
            sandbox_id,
            &reg,
            &mut client,
            &target.host,
            target.port,
            protocol,
            &event_id,
            "destination_not_in_policy",
            Refused::Final,
            started_wall,
        )
        .await;
        return;
    }

    // Subscribed BEFORE step 6 (owed/release-readiness/t13/04): a revocation
    // that commits before the check is refused by it, and one after this line
    // marks the receiver, so the tunnel re-checks as soon as it is spliced.
    let revocations = proxy.capabilities.revocations();

    // 6. Per-connection capability re-check (catches revoke/expiry/
    //    attenuation since sandbox-create — never cached, per Principle
    //    16).
    let policy_expiry = match network_policy_check(
        proxy,
        sandbox_id,
        &reg,
        format!("egress CONNECT {}:{}", target.host, target.port),
    )
    .await
    {
        Ok(expiry) => expiry,
        Err(reason) => {
            warn_if_revoked(
                proxy,
                &reg,
                sandbox_id,
                RevokedGrant::NetworkPolicy,
                reg.capability_id,
                reason,
            )
            .await;
            refuse(
                proxy,
                sandbox_id,
                &reg,
                &mut client,
                &target.host,
                target.port,
                protocol,
                &event_id,
                reason,
                Refused::Final,
                started_wall,
            )
            .await;
            return;
        }
    };

    // 6a. gortyn/5.3 P5-2b: a `.mesh` request re-checks the pre-issued
    //     `SshDial` too, for EXACTLY this seat — refused before step 7.
    let dial_expiry = match &seat {
        None => None,
        Some(seat) => match ssh_dial_check(
            proxy,
            sandbox_id,
            &reg,
            seat,
            format!("egress CONNECT {seat}.mesh:22 (ssh dial)"),
        )
        .await
        {
            Ok(expiry) => expiry,
            Err(reason) => {
                if let Some(dial) = reg.ssh_dial_capability_id {
                    warn_if_revoked(proxy, &reg, sandbox_id, RevokedGrant::SshDial, dial, reason)
                        .await;
                }
                refuse(
                    proxy,
                    sandbox_id,
                    &reg,
                    &mut client,
                    &target.host,
                    target.port,
                    protocol,
                    &event_id,
                    reason,
                    Refused::Final,
                    started_wall,
                )
                .await;
                return;
            }
        },
    };

    // 6b–6e. gortyn/5.3 P5-2c, P5-7: the `.mesh` branch's LOCAL rungs — the
    //     seam unset, the seat's own device, an unpinned seat (or a pin-store
    //     fault), and the stream caps, per sandbox and per target. Each is
    //     decidable from this seat's own state, so each is refused BEFORE
    //     step 7 with no mesh contact: the audit never reads `allowed` for a
    //     local refusal (the 2026-09-27 design review's F3).
    let mesh_leg = match &seat {
        None => None,
        Some(seat) => match mesh_local_rungs(proxy, sandbox_id, &reg, seat) {
            Ok(leg) => Some(leg),
            Err(reason) => {
                refuse(
                    proxy,
                    sandbox_id,
                    &reg,
                    &mut client,
                    &target.host,
                    target.port,
                    protocol,
                    &event_id,
                    reason,
                    Refused::Final,
                    started_wall,
                )
                .await;
                return;
            }
        },
    };

    // The earliest expiry among the rows 6 and 6a judged.
    let expires_at = match (policy_expiry, dial_expiry) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };

    // 6f. future/0158: the resolved-address floor, for a host outside the
    //     `.mesh` suffix only (a `.mesh` request never resolves). The name is
    //     resolved ONCE, after every policy and capability row (a refused
    //     name never reaches DNS) and before `allowed`; every answer is
    //     judged, and step 8 dials exactly the judged addresses — no second
    //     resolution, so nothing between the check and the dial.
    let upstream = if mesh_leg.is_some() {
        None
    } else {
        // Row 5 admitted this host, so a protocol admits it.
        let admitted_as = admitting.unwrap_or(Protocol::Tcp);
        let judged = resolve_and_judge(
            proxy,
            &reg.policy,
            &target.host,
            target.port,
            admitted_as,
            &permit,
        )
        .await;
        match judged {
            Ok(addrs) => Some(addrs),
            Err(reason) => {
                // A resolution failure may be transient (a resolver timeout,
                // SERVFAIL): it answers `502` as a failed upstream did before
                // future/0158, so a client that retries on 5xx still retries
                // (the operator's ruling, 2026-10-29). The floor's refusals
                // are final: `403`.
                let answer = if reason == "dns_resolution_failed" {
                    Refused::Transient
                } else {
                    Refused::Final
                };
                refuse(
                    proxy,
                    sandbox_id,
                    &reg,
                    &mut client,
                    &target.host,
                    target.port,
                    protocol,
                    &event_id,
                    reason,
                    answer,
                    started_wall,
                )
                .await;
                return;
            }
        }
    };

    // 6g. A revocation or expiry that landed while the name resolved is
    //     judged here, before `allowed`, so a slow answer never reads as
    //     `allowed` followed by a cut. The `splice` re-judge still covers
    //     the connect.
    let mut revocations = revocations;
    if upstream.is_some()
        && (revocations.has_changed().unwrap_or(true)
            || expires_at.is_some_and(|at| at <= OffsetDateTime::now_utc()))
    {
        revocations.borrow_and_update();
        if let Err(reason) = network_policy_check(
            proxy,
            sandbox_id,
            &reg,
            format!(
                "egress CONNECT {}:{} (after resolution)",
                target.host, target.port
            ),
        )
        .await
        {
            warn_if_revoked(
                proxy,
                &reg,
                sandbox_id,
                RevokedGrant::NetworkPolicy,
                reg.capability_id,
                reason,
            )
            .await;
            refuse(
                proxy,
                sandbox_id,
                &reg,
                &mut client,
                &target.host,
                target.port,
                protocol,
                &event_id,
                reason,
                Refused::Final,
                started_wall,
            )
            .await;
            return;
        }
    }

    let judge = Rejudge {
        seat: seat.as_deref(),
        revocations,
        expires_at,
    };

    // Counted first, then the stop is looked at. The accept loops still serve
    // while proxd stops: a connection its wait does not see has seen the stop,
    // and ends here with no `allowed` row that nothing would close. Held until
    // the closing records are written.
    let _work = proxy.work.token();
    if proxy.shutdown.is_cancelled() {
        tracing::info!(
            sandbox_id = %sandbox_id.0,
            "egress connection ended before it was allowed: proxd is stopping"
        );
        return;
    }

    // 7. Allowed.
    emit_allowed(
        proxy,
        sandbox_id,
        &reg,
        &target.host,
        target.port,
        protocol,
        &event_id,
        started_wall,
    )
    .await;

    // 8. Open the upstream. A declared seat is the mesh dial — NEVER the
    //    resolver, whatever else fails (gortyn/phase-2 decision 8's "mesh or
    //    nothing") — and anything else is the TCP connect to the real
    //    destination. `mesh_leg` is `None` only for a host outside the
    //    `.mesh` suffix: row 5 refused every `.mesh` request it did not admit,
    //    and every later `.mesh` refusal returned above.
    match mesh_leg {
        Some(leg) => {
            let actor = MeshDialActor {
                user: reg.owner,
                session: reg.session,
                sandbox: sandbox_id,
            };
            // The slot moves into the dial: its work, then the stream, hold it.
            let dialed = tokio::select! {
                dialed = leg.seam.dial(&leg.seat, actor, leg.slot) => dialed,
                () = proxy.shutdown.cancelled() => {
                    stopped_while_opening(proxy, sandbox_id, &reg, &event_id, client, started_wall)
                        .await;
                    return;
                }
            };
            match dialed {
                Ok(upstream) => {
                    splice(
                        proxy,
                        sandbox_id,
                        &reg,
                        &event_id,
                        client,
                        upstream,
                        started_wall,
                        judge,
                    )
                    .await;
                }
                // proxd's stop closes the mesh too, so it can fail the dial
                // itself. Asked here, with the failure in hand, because the
                // stop always comes before it. Only this class can come from
                // the stop: a refusal is the target's own answer, and the host
                // key is judged once the dial has succeeded.
                Err(MeshDialFailure::Dial(_)) if proxy.shutdown.is_cancelled() => {
                    stopped_while_opening(proxy, sandbox_id, &reg, &event_id, client, started_wall)
                        .await;
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        sandbox_id = %sandbox_id.0,
                        seat = %leg.seat,
                        "egress mesh dial failed"
                    );
                    let status = mesh_dial_status_line(&e);
                    upstream_failed(
                        proxy,
                        sandbox_id,
                        &reg,
                        &event_id,
                        client,
                        started_wall,
                        status.as_bytes(),
                    )
                    .await;
                }
            }
        }
        None => {
            let connected = tokio::select! {
                connected = TcpStream::connect(upstream.as_deref().unwrap_or_default()) => {
                    connected
                }
                () = proxy.shutdown.cancelled() => {
                    stopped_while_opening(proxy, sandbox_id, &reg, &event_id, client, started_wall)
                        .await;
                    return;
                }
            };
            match connected {
                Ok(upstream) => {
                    splice(
                        proxy,
                        sandbox_id,
                        &reg,
                        &event_id,
                        client,
                        upstream,
                        started_wall,
                        judge,
                    )
                    .await;
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        host = %target.host,
                        port = target.port,
                        "egress upstream connect failed"
                    );
                    upstream_failed(
                        proxy,
                        sandbox_id,
                        &reg,
                        &event_id,
                        client,
                        started_wall,
                        UPSTREAM_CONNECT_FAILED,
                    )
                    .await;
                }
            }
        }
    }
}

/// The `.mesh` branch past step 7's rungs: the seam, the seat and the
/// stream slot the dial takes.
struct MeshLeg {
    seam: Arc<dyn MeshDialSeam>,
    seat: String,
    slot: MeshStreamSlot,
}

/// Rows 6b–6e for a seat row 5 admitted, in their order; `Err` is the
/// appended denial reason.
///
/// - 6b: the seam unset — mesh is off on this seat (`mesh_unavailable`).
/// - 6c, 6d: the seam's local pre-check — the seat's own device
///   (`mesh_self_target`), no pin for it (`mesh_seat_unpinned`), or a
///   pin-store fault (`internal`, never an absent pin).
/// - 6e: the stream caps, taken LAST, so a refused request never holds a slot:
///   the sandbox's own (`mesh_stream_limit`), then the one that all sandboxes
///   share per target (`mesh_target_stream_limit`), whose refusal gives the
///   first one back. Never queued: over a cap is a refusal the sandbox can see.
fn mesh_local_rungs(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    seat: &str,
) -> Result<MeshLeg, &'static str> {
    let seam = proxy.mesh_dial.get().cloned().ok_or("mesh_unavailable")?;
    seam.precheck(seat).map_err(|refusal| {
        if let MeshPrecheckRefusal::PinStoreFault(fault) = &refusal {
            tracing::warn!(
                sandbox_id = %sandbox_id.0,
                seat,
                error = %fault,
                "egress mesh branch could not read the host's ssh pin store; refused"
            );
        }
        refusal.denial_reason()
    })?;
    let own = Arc::clone(&reg.mesh_streams)
        .try_acquire_owned()
        .map_err(|_| "mesh_stream_limit")?;
    let target = proxy
        .mesh_dial
        .target_place(seat)
        .ok_or("mesh_target_stream_limit")?;
    Ok(MeshLeg {
        seam,
        seat: seat.to_owned(),
        slot: MeshStreamSlot::new(own, target),
    })
}

/// Row 6f (future/0158): resolve `host` ONCE and judge every answer; `Ok`
/// is the addresses step 8 dials, in resolver order, and `Err` the appended
/// denial reason:
///
/// - no answer, a resolver error, or none within `proxy.resolve_deadline`:
///   `dns_resolution_failed`;
/// - ANY address the floor forbids: `destination_address_forbidden` — one
///   bad answer refuses the whole name (rr-egress-hardening-4: a mixed
///   answer for an admitted name is itself the rebinding signal);
/// - ANY private address while no destination admitting the request under
///   `protocol` opts in (`NetworkPolicy::admits_private`):
///   `destination_address_private`.
async fn resolve_and_judge(
    proxy: &EgressProxy,
    policy: &NetworkPolicy,
    host: &str,
    port: u16,
    protocol: Protocol,
    permit: &Arc<OwnedSemaphorePermit>,
) -> Result<Vec<SocketAddr>, &'static str> {
    // The lookup runs on ONE detached task holding a share of the
    // connection's permit, whichever resolver answers, so a lookup the
    // deadline gives up on keeps the permit until the resolver returns:
    // lookups in flight never exceed `MAX_INFLIGHT_EGRESS` (the operator's
    // ruling rr-main-findings-2). The system path differs from a test's only
    // in the future awaited here (`lookup_host` runs `getaddrinfo` on the
    // blocking pool and this task awaits it to the end).
    let answer: std::pin::Pin<
        Box<dyn std::future::Future<Output = std::io::Result<Vec<SocketAddr>>> + Send>,
    > = match &proxy.resolver {
        Some(resolve) => resolve(host.to_owned(), port),
        None => {
            let host = host.to_owned();
            Box::pin(async move {
                tokio::net::lookup_host((host.as_str(), port))
                    .await
                    .map(|addrs| addrs.collect::<Vec<_>>())
            })
        }
    };
    let held = Arc::clone(permit);
    let lookup = tokio::spawn(async move {
        let _held = held;
        answer.await
    });
    let answer = match tokio::time::timeout(proxy.resolve_deadline, lookup).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(e)) => {
            tracing::warn!(error = %e, host, port, "egress name lookup task failed; refused");
            return Err("dns_resolution_failed");
        }
        Err(_) => {
            tracing::warn!(
                host,
                port,
                deadline_secs = proxy.resolve_deadline.as_secs_f64(),
                "egress name did not resolve within the resolve deadline; refused (the lookup \
                 keeps this connection's in-flight permit until the resolver gives up)"
            );
            return Err("dns_resolution_failed");
        }
    };
    let addrs = match answer {
        Ok(addrs) if !addrs.is_empty() => addrs,
        Ok(_) => {
            tracing::warn!(host, port, "egress name resolved to no address; refused");
            return Err("dns_resolution_failed");
        }
        Err(e) => {
            tracing::warn!(error = %e, host, port, "egress name did not resolve; refused");
            return Err("dns_resolution_failed");
        }
    };
    let mut private = None;
    for addr in &addrs {
        match floor_class(proxy, addr.ip()) {
            AddressClass::Forbidden => {
                tracing::warn!(
                    host,
                    port,
                    address = %addr.ip(),
                    "egress name resolved to an address the floor forbids; refused"
                );
                return Err("destination_address_forbidden");
            }
            AddressClass::Private => private = private.or(Some(addr.ip())),
            AddressClass::Public => {}
        }
    }
    if let Some(address) = private
        && !policy.admits_private(host, port, protocol)
    {
        tracing::warn!(
            host,
            port,
            %address,
            "egress name resolved to a private address and no admitting destination \
             sets allow_private_addresses; refused"
        );
        return Err("destination_address_private");
    }
    Ok(addrs)
}

/// [`classify`], except that a proxy built
/// [`with_loopback_upstream_for_tests`](EgressProxy::with_loopback_upstream_for_tests)
/// treats a loopback address (`127/8`, `::1`, or their IPv4-mapped forms) as
/// public. No production proxy sets that.
fn floor_class(proxy: &EgressProxy, ip: IpAddr) -> AddressClass {
    let class = classify(ip);
    let loopback = match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => {
            v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback())
        }
    };
    if class == AddressClass::Forbidden && proxy.loopback_upstream && loopback {
        AddressClass::Public
    } else {
        class
    }
}

/// Where a sandbox reads its egress refusal notice (`future/0214`): the path
/// a refusal's status line points at. The notice holds one line per (host
/// group, reason) and never a host.
pub(crate) const EGRESS_NOTICE_PATH: &str = "/run/proxenos/egress-refusal";

/// How a refused CONNECT answers: `403` for a refusal that stands, `502` for
/// one that may pass (a name that did not resolve: a client that retries on
/// `5xx` still retries — the operator's ruling, 2026-10-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    Final,
    Transient,
}

/// The ONE status line every egress refusal answers with (`future/0214`,
/// Layer 1; the operator's Q2 ruling, 2026-11-04):
/// `HTTP/1.1 403 Forbidden (proxenos: <reason>; why: /run/proxenos/egress-refusal)`
/// and no body — measured, no client shows a CONNECT body, while npm, go,
/// pip and `curl -v` print the reason phrase. `reason` is `&'static`: a
/// registered string or a closed token the daemon owns, never a host or any
/// byte the sandbox or a peer chose. `points_to_notice` is false where no
/// notice line is written for the refusal (no denied row), or where the
/// sandbox's guest cannot hold the file (HCS today,
/// [`super::EgressNotice::delivers`]).
fn refusal_status_line(answer: Refused, reason: &'static str, points_to_notice: bool) -> String {
    let status = match answer {
        Refused::Final => "403 Forbidden",
        Refused::Transient => "502 Bad Gateway",
    };
    if points_to_notice {
        format!("HTTP/1.1 {status} (proxenos: {reason}; why: {EGRESS_NOTICE_PATH})\r\n\r\n")
    } else {
        format!("HTTP/1.1 {status} (proxenos: {reason})\r\n\r\n")
    }
}

/// A TCP upstream that refused or never answered the connect: an outage,
/// not a refusal — nothing was refused, so the line names no reason.
const UPSTREAM_CONNECT_FAILED: &[u8] = b"HTTP/1.1 502 Bad Gateway\r\n\r\n";

/// A `.mesh` dial failure's status line (`future/0214`, the operator's Q3
/// ruling): `403` for a target's refusal or an unverified host key, `502`
/// otherwise, each naming its closed token — built from the failure's CLASS
/// alone, never its message. No notice pointer: the row reads `allowed`, so
/// no notice line is written.
fn mesh_dial_status_line(failure: &MeshDialFailure) -> String {
    let answer = if failure.is_final() {
        Refused::Final
    } else {
        Refused::Transient
    };
    refusal_status_line(answer, failure.phrase_token(), false)
}

/// Write `status` to the client of an allowed connection; `true` once all of
/// it is written. proxd's stop gives up on a client that does not read, so the
/// closing records behind this write are not held; a line the client has room
/// for is still written during the stop (`biased`).
async fn answer<C>(proxy: &EgressProxy, client: &mut C, status: &[u8]) -> bool
where
    C: AsyncWrite + Unpin,
{
    tokio::select! {
        biased;
        written = client.write_all(status) => written.is_ok(),
        () = proxy.shutdown.cancelled() => false,
    }
}

/// proxd's stop while step 8 opens the upstream, one for both upstreams: the
/// close of a failed upstream, but no status line and no WARN, because the
/// upstream did not fail.
async fn stopped_while_opening<C>(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    event_id: &str,
    client: C,
    started_at: OffsetDateTime,
) {
    tracing::info!(
        sandbox_id = %sandbox_id.0,
        "egress connection ended at daemon shutdown, before its upstream was open"
    );
    close_unopened(proxy, sandbox_id, reg, event_id, client, started_at).await;
}

/// End an allowed connection whose upstream never opened: the client's end
/// first, then the unclean, zero-byte close.
async fn close_unopened<C>(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    event_id: &str,
    client: C,
    started_at: OffsetDateTime,
) {
    drop(client);
    emit_closed(proxy, sandbox_id, reg, event_id, 0, 0, started_at, false).await;
}

/// Step 8's failure shape, one for both upstreams: `status` after the
/// `allowed` row, then an unclean, zero-byte close. The mirror table has no
/// clean-close column, so there the row reads allowed, 0 bytes, ended; only
/// the audit row tells it from an empty tunnel.
async fn upstream_failed<C>(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    event_id: &str,
    mut client: C,
    started_at: OffsetDateTime,
    status: &[u8],
) where
    C: AsyncWrite + Unpin,
{
    answer(proxy, &mut client, status).await;
    close_unopened(proxy, sandbox_id, reg, event_id, client, started_at).await;
}

/// 9. Tell the client the tunnel is up, then splice the two streams until
///    both directions end. `copy_bidirectional` shuts each half on EOF, so a
///    half-close crosses in either direction (P5-8 for the mesh branch: the
///    dialed stream's guard forwards it as a QUIC FIN). The proxy's
///    `shutdown` ends the tunnel early as an unclean close, and drops the
///    upstream, when proxd stops. `judge` ends it the same way once the
///    authority it was admitted under is refused
///    (owed/release-readiness/t13/04), the cut that the
///    `MAX_INFLIGHT_EGRESS` permit and the mesh slot are released on.
#[allow(clippy::too_many_arguments)]
async fn splice<C, U>(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    event_id: &str,
    mut client: C,
    mut upstream: U,
    started_at: OffsetDateTime,
    mut judge: Rejudge<'_>,
) where
    C: AsyncRead + AsyncWrite + Unpin,
    U: AsyncRead + AsyncWrite + Unpin,
{
    // A revocation or expiry that landed during the dial or connect is
    // judged before the `200`, so the sandbox writes nothing under it.
    let moved = judge.revocations.has_changed().unwrap_or(true)
        || judge
            .expires_at
            .is_some_and(|at| at <= OffsetDateTime::now_utc());
    let early = if moved {
        judge.revocations.borrow_and_update();
        recheck(proxy, sandbox_id, reg, judge.seat).await
    } else {
        None
    };
    let ending = if let Some(refusal) = early {
        // After `allowed`, so no denied row and no notice line: the phrase
        // names the reason but points at no file (`future/0214`, Q9).
        let status = refusal_status_line(Refused::Final, refusal.reason, false);
        answer(proxy, &mut client, status.as_bytes()).await;
        Ending::Cut(refusal)
    } else {
        if !answer(
            proxy,
            &mut client,
            b"HTTP/1.1 200 Connection established\r\n\r\n",
        )
        .await
        {
            drop(client);
            drop(upstream);
            emit_closed(proxy, sandbox_id, reg, event_id, 0, 0, started_at, false).await;
            return;
        }

        // `copy_bidirectional` returns (client→upstream, upstream→client):
        // the first is bytes uploaded, the second bytes downloaded. On an
        // I/O error mid-stream the counts are not recoverable from this
        // primitive, nor when the shutdown or the cut drops the copy; each
        // reports a non-clean close with zeroed counters
        // (owed/release-readiness/t13/13).
        tokio::select! {
            copied = copy_bidirectional(&mut client, &mut upstream) => Ending::Copied(copied),
            () = proxy.shutdown.cancelled() => Ending::Shutdown,
            refusal = tunnel_refusal(proxy, sandbox_id, reg, judge) => Ending::Cut(refusal),
        }
    };
    // The physical end comes first: neither side waits on the audit writes
    // below (a cut reaches the seat before its close row is written).
    drop(client);
    drop(upstream);
    let (uploaded, downloaded, clean) = match &ending {
        Ending::Copied(Ok((up, down))) => (*up, *down, true),
        Ending::Copied(Err(e)) => {
            tracing::warn!(error = %e, "egress tunnel copy error");
            (0, 0, false)
        }
        Ending::Shutdown => {
            tracing::info!(
                sandbox_id = %sandbox_id.0,
                "egress tunnel ended at daemon shutdown"
            );
            (0, 0, false)
        }
        Ending::Cut(refusal) => {
            tracing::info!(
                sandbox_id = %sandbox_id.0,
                capability_id = %refusal.capability.0,
                reason = refusal.reason,
                "egress tunnel cut: the authority it was admitted under was refused"
            );
            (0, 0, false)
        }
    };
    emit_closed(
        proxy, sandbox_id, reg, event_id, uploaded, downloaded, started_at, clean,
    )
    .await;
    if let Ending::Cut(refusal) = ending {
        warn_if_revoked(
            proxy,
            reg,
            sandbox_id,
            refusal.grant,
            refusal.capability,
            refusal.reason,
        )
        .await;
    }
}

/// How a splice ended.
enum Ending {
    Copied(std::io::Result<(u64, u64)>),
    Shutdown,
    Cut(TunnelRefusal),
}

/// What a live tunnel re-judges (owed/release-readiness/t13/04): the
/// authority its CONNECT was admitted under, re-checked when the engine's
/// revocation generation moves or the earliest of its capabilities' expiries
/// passes.
struct Rejudge<'a> {
    /// The `.mesh` seat, whose `SshDial` is re-checked too; `None` for TCP.
    seat: Option<&'a str>,
    /// Subscribed before the CONNECT's own check.
    revocations: watch::Receiver<u64>,
    expires_at: Option<OffsetDateTime>,
}

/// The refusal that cut a live tunnel.
struct TunnelRefusal {
    grant: RevokedGrant,
    capability: CapabilityId,
    reason: &'static str,
}

/// The longest the expiry wait sleeps before it reads the wall clock again.
/// `check` judges expiry by the wall clock, but tokio's timer runs on
/// `Instant`, which does not advance while the host is suspended on macOS
/// (`CLOCK_UPTIME_RAW`) or Linux (`CLOCK_MONOTONIC`); the daemon's resume
/// detector relies on that gap (`proxenos-daemon`'s `host_clock`). There, one
/// sleep computed at admission could outlive a suspend by its whole length.
/// Windows' `Instant` counts sleep (`docs/future/0154`), so there the slices
/// are only redundant. A wake costs no read: only a wall clock past the expiry
/// runs `check`.
const EXPIRY_POLL: std::time::Duration = std::time::Duration::from_secs(1);

/// Resolves only on a refusal: waits for a revocation or the expiry, then
/// [`recheck`]s. A pass waits again; nothing here can admit. A generation
/// whose sender is gone cuts (`internal`): the proxy holds the engine, so
/// that is unreachable, and fail-closed if it ever is not.
async fn tunnel_refusal(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    mut judge: Rejudge<'_>,
) -> TunnelRefusal {
    // Set when the expiry woke the last pass and the re-check passed anyway
    // (an engine whose clock disagrees by a tick, or a wall clock stepped
    // back): the next expiry wait first sleeps one poll, so the disagreement
    // costs one `check` per poll, never a hot loop.
    let mut backoff = false;
    loop {
        let expiry = async {
            if backoff {
                tokio::time::sleep(EXPIRY_POLL).await;
            }
            match judge.expires_at {
                Some(at) => loop {
                    let left = at - OffsetDateTime::now_utc();
                    if !left.is_positive() {
                        break;
                    }
                    let left = std::time::Duration::try_from(left).unwrap_or(EXPIRY_POLL);
                    tokio::time::sleep(left.min(EXPIRY_POLL)).await;
                },
                None => std::future::pending().await,
            }
        };
        backoff = tokio::select! {
            changed = judge.revocations.changed() => {
                if changed.is_err() {
                    return TunnelRefusal {
                        grant: RevokedGrant::NetworkPolicy,
                        capability: reg.capability_id,
                        reason: "internal",
                    };
                }
                false
            }
            () = expiry => true,
        };
        if let Some(refusal) = recheck(proxy, sandbox_id, reg, judge.seat).await {
            return refusal;
        }
    }
}

/// Rows 6 and 6a again, through `check`, the one judge, with the CONNECT's
/// binding; `None` passes.
async fn recheck(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    seat: Option<&str>,
) -> Option<TunnelRefusal> {
    if let Err(reason) =
        network_policy_check(proxy, sandbox_id, reg, "egress tunnel re-check".to_owned()).await
    {
        return Some(TunnelRefusal {
            grant: RevokedGrant::NetworkPolicy,
            capability: reg.capability_id,
            reason,
        });
    }
    let seat = seat?;
    let reason = ssh_dial_check(
        proxy,
        sandbox_id,
        reg,
        seat,
        format!("egress tunnel re-check {seat}.mesh:22 (ssh dial)"),
    )
    .await
    .err()?;
    // Row 6a refuses with no `SshDial` registered only before a splice, so
    // the id is present here.
    Some(TunnelRefusal {
        grant: RevokedGrant::SshDial,
        capability: reg.ssh_dial_capability_id.unwrap_or(reg.capability_id),
        reason,
    })
}

/// Row 5 for a `.mesh` host (gortyn/5.1 P5-2a; the Codex review's Q4): the
/// check judges the WHOLE request, because `admitting_protocol` returns a
/// protocol, not the row that admitted it, and the mesh dial carries no
/// port — `K.mesh:2222` would reach the same sshd as `:22`. Admitted only
/// if ALL hold: the normalized host is a canonical `<uuid>.mesh`, the port
/// is 22, the admitting protocol is `Ssh`, and EVERY `.mesh` row of the
/// registered policy passes the shape rule. Launch and raw create cannot
/// register a policy with a malformed `.mesh` row, so meeting one means a
/// bypass: every `.mesh` CONNECT then fails closed rather than judging the
/// well-formed rows alone. (Any pattern that can match a `.mesh` host is
/// itself in the suffix, so with the whole policy well-formed the admitting
/// row is exactly this seat's.) Returns the canonical seat uuid on admit.
fn mesh_request_admitted(
    policy: &NetworkPolicy,
    host: &str,
    port: u16,
    admitting: Option<Protocol>,
) -> Option<String> {
    let seat = mesh_seat_of_host(host)?;
    (port == 22 && admitting == Some(Protocol::Ssh) && policy.check_mesh_shape().is_ok())
        .then_some(seat)
}

/// The capability a `capability_revoked` refusal names: row 6's
/// `NetworkPolicy` (every CONNECT) or row 6a's `SshDial` (`.mesh` only).
#[derive(Clone, Copy)]
enum RevokedGrant {
    NetworkPolicy,
    SshDial,
}

/// gortyn/5.3 P5-14 (PRD decision 6, `future/0073`'s option 3): the ONE
/// place a sandbox's operator learns why its egress stopped. A launch's
/// capabilities are bound to the launching session, so a session close
/// refuses every later CONNECT `capability_revoked`; so does an owner's
/// `RevokeCapability`. The rows exist; this WARN names the capability, what
/// its loss refuses, and the recorded revoke reason — facts, never an assumed
/// cause (the gortyn/5.3 security review's U1) — at most ONCE per capability
/// however many CONNECTs follow. The stored reason is read only on the first
/// refusal of each capability, so the refusal path gains at most two reads;
/// a read that fails is named as such, never shown as an absent reason.
async fn warn_if_revoked(
    proxy: &EgressProxy,
    reg: &RegisteredPolicy,
    sandbox_id: SandboxId,
    grant: RevokedGrant,
    capability: CapabilityId,
    reason: &str,
) {
    let warned = match grant {
        RevokedGrant::NetworkPolicy => &reg.policy_revoked_warned,
        RevokedGrant::SshDial => &reg.ssh_dial_revoked_warned,
    };
    if reason != "capability_revoked" || warned.swap(true, Ordering::Relaxed) {
        return;
    }
    let (revoke_reason, revoke_reason_unreadable) = match proxy.capabilities.get(capability).await {
        Ok(Some(cap)) => (cap.revoke_reason, None),
        Ok(None) => (None, Some("the capability row is missing".to_owned())),
        Err(e) => (None, Some(e.to_string())),
    };
    // Only what this CONNECT observed: at 6a the NetworkPolicy passed a
    // moment ago, which says nothing about the next CONNECT.
    let (grant_name, refused) = match grant {
        RevokedGrant::NetworkPolicy => ("NetworkPolicy", "all of this sandbox's egress is refused"),
        RevokedGrant::SshDial => (
            "SshDial",
            "this sandbox's .mesh dials are refused (its NetworkPolicy passed this CONNECT)",
        ),
    };
    tracing::warn!(
        sandbox_id = %sandbox_id.0,
        capability_id = %capability.0,
        grant = grant_name,
        revoke_reason = ?revoke_reason,
        revoke_reason_unreadable = revoke_reason_unreadable.as_deref(),
        "egress refused: this sandbox's {grant_name} capability was revoked; {refused}. If its \
         launching session closed, relaunch it from a session that stays open (future/0073). \
         Later refusals for this capability are not logged again"
    );
}

/// Row 6: the registered `NetworkPolicy`, re-checked per CONNECT and on a
/// live tunnel's re-judge. `Ok` admits, with the judged row's expiry (the
/// pass's, never a later read); `Err(reason)` refuses.
async fn network_policy_check(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    operation_summary: String,
) -> Result<Option<OffsetDateTime>, &'static str> {
    let ctx = CheckContext {
        calling_task: None,
        calling_session: Some(reg.session),
        calling_sandbox: Some(sandbox_id),
        operation_summary,
    };
    proxy
        .capabilities
        .check(
            reg.capability_id,
            &CapabilityGrant::NetworkPolicy(reg.policy.clone()),
            ctx,
        )
        .await
        .map(|pass| pass.expires_at())
        .map_err(|e| denial_reason(&e))
}

/// Row 6a (gortyn/5.3 P5-2b): the registry-held `SshDial`, re-checked per
/// CONNECT like the `NetworkPolicy` beside it, so a revocation refuses the
/// next CONNECT. `Ok` admits, with the judged row's expiry; `Err(reason)`
/// refuses.
///
/// The required value is EXACTLY `SshDial{[seat]}`, never empty: the empty
/// set is the lattice bottom, which every `SshDial` covers, so an empty
/// requirement would let a capability for one seat pass a CONNECT to another
/// (the P4-34b shape). `calling_sandbox` is set; the binding is the
/// registered session. No ownership pre-check: the id comes from the
/// registry, minted by `recipe_launch` for this sandbox's owner — never from
/// the client. No id registered is the policy disagreeing with the
/// capabilities: the policy declares a seat that nothing authorizes dialing.
async fn ssh_dial_check(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    seat: &str,
    operation_summary: String,
) -> Result<Option<OffsetDateTime>, &'static str> {
    let Some(dial) = reg.ssh_dial_capability_id else {
        return Err("policy_disagrees_with_capability");
    };
    let ctx = CheckContext {
        calling_task: None,
        calling_session: Some(reg.session),
        calling_sandbox: Some(sandbox_id),
        operation_summary,
    };
    let required = CapabilityGrant::SshDial {
        target_device_uuids: vec![seat.to_owned()],
    };
    proxy
        .capabilities
        .check(dial, &required, ctx)
        .await
        .map(|pass| pass.expires_at())
        .map_err(|e| denial_reason(&e))
}

/// Read the request head up to and including the terminating
/// `\r\n\r\n`. Reads one byte at a time so we never consume any tunnel
/// bytes that follow the header block.
///
/// `deadline` is ONE wall-clock budget for the entire head, not a per-read
/// timeout: a client dripping a byte at a time would renew a per-read timer
/// forever while `MAX_HEAD_BYTES` — a size bound, reached only once bytes
/// actually arrive — never fires. Elapsing maps to `TimedOut`, which `serve`
/// handles like any other head-read error: log and drop. No audit kind is
/// needed because the connection never reaches a decision.
async fn read_head<S: AsyncRead + Unpin>(
    client: &mut S,
    deadline: std::time::Duration,
) -> std::io::Result<String> {
    tokio::time::timeout(deadline, read_head_inner(client))
        .await
        .unwrap_or_else(|_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "CONNECT head not completed within the read deadline",
            ))
        })
}

async fn read_head_inner<S: AsyncRead + Unpin>(client: &mut S) -> std::io::Result<String> {
    let mut buf = Vec::with_capacity(256);
    let mut byte = [0u8; 1];
    loop {
        let n = client.read(&mut byte).await?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "connection closed before CONNECT head completed",
            ));
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        if buf.len() > MAX_HEAD_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "CONNECT head exceeded maximum size",
            ));
        }
    }
    String::from_utf8(buf)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "CONNECT head not UTF-8"))
}

/// Map a capability-check failure to its append-only network denial
/// reason string (see `proxenos_audit::NETWORK_DENIAL_REASONS`).
fn denial_reason(err: &CapabilityError) -> &'static str {
    match err {
        CapabilityError::Revoked => "capability_revoked",
        CapabilityError::Expired => "capability_expired",
        CapabilityError::NotFound
        | CapabilityError::GrantExceeded
        | CapabilityError::BindingMismatch => "policy_disagrees_with_capability",
        _ => "internal",
    }
}

// ---------------------------------------------------------------------------
// Best-effort audit emission: append failures are logged, not propagated.
// Authorization is separate: the capability check above must succeed (including
// its own audit append) before an allowed connection proceeds. Failure to append
// an egress-specific event does not change that decision, and a denied connection
// stays denied even if its event cannot be recorded. Missing events need not
// leave a detectable gap in the persisted hash chain.
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
async fn emit_attempted(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    host: &str,
    port: u16,
    protocol: &str,
    event_id: &str,
) {
    let payload = audit_proto::NetworkConnectionAttemptedPayload {
        sandbox_id: sandbox_id.0.to_string(),
        recipe_id: reg.recipe_id.clone().unwrap_or_default(),
        destination_host: host.to_string(),
        destination_port: u32::from(port),
        protocol: protocol.to_string(),
        event_id: event_id.to_string(),
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
}

#[allow(clippy::too_many_arguments)]
async fn emit_allowed(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    host: &str,
    port: u16,
    protocol: &str,
    event_id: &str,
    started_at: OffsetDateTime,
) {
    let payload = audit_proto::NetworkConnectionAllowedPayload {
        event_id: event_id.to_string(),
        policy_capability_id: reg.capability_id.0.to_string(),
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
    insert_or_log(
        proxy, event_id, sandbox_id, reg, host, port, protocol, "allowed", None, started_at,
    )
    .await;
}

/// A refusal before `allowed`: the denied row — the audit entry and its
/// `network_connections` mirror — then the sandbox's egress refusal notice
/// line (`future/0214`), then the answer. Every refusal with a denied row
/// writes a notice line, and only those do, so this is the ONE site that may
/// point a status line at the notice, and it does so where the notice is
/// delivered (`EgressNotice::delivers`, never on HCS). Every answer after
/// `allowed` (`mesh_dial_status_line`, the pre-`200` re-judge in `splice`)
/// passes `false`: no denied row, so no line to point at. The answer is
/// written once the notice is published.
/// On the container tier that is the rename into the control directory, so
/// there a refusal is never answered before its line is readable. On AVF and
/// Firecracker it is the latest-value slot: the tag-21 frame, and so the
/// guest's file, may follow the answer (behind a frame already being sent,
/// or before the guest's handshake), as tag 18's SSH notice does. A failed
/// publish is logged and changes nothing: the notice is legibility, never a
/// control.
#[allow(clippy::too_many_arguments)]
async fn refuse<S>(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    client: &mut S,
    host: &str,
    port: u16,
    protocol: &str,
    event_id: &str,
    reason: &'static str,
    answer: Refused,
    started_at: OffsetDateTime,
) where
    S: AsyncWrite + Unpin,
{
    let payload = audit_proto::NetworkConnectionDeniedPayload {
        event_id: event_id.to_string(),
        denial_reason: reason.to_string(),
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
    insert_or_log(
        proxy,
        event_id,
        sandbox_id,
        reg,
        host,
        port,
        protocol,
        "denied",
        Some(reason),
        started_at,
    )
    .await;
    if let Err(error) = reg.notice.refused(host, port, reason).await {
        tracing::warn!(
            %error,
            sandbox_id = %sandbox_id.0,
            reason,
            "egress refusal notice not published; the refusal stands"
        );
    }
    let _ = client
        .write_all(refusal_status_line(answer, reason, reg.notice.delivers()).as_bytes())
        .await;
}

/// The wall-clock time from `started_at` to `ended_at`. The wall clock, not
/// `Instant`, because `Instant` leaves out the time the host slept on macOS
/// and Linux and counts it on Windows (owed/release-readiness/t13/16). A clock
/// set back during the connection can put the end before the start: that is 0.
fn wall_span_ms(started_at: OffsetDateTime, ended_at: OffsetDateTime) -> u64 {
    u64::try_from((ended_at - started_at).whole_milliseconds()).unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn emit_closed(
    proxy: &EgressProxy,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    event_id: &str,
    bytes_uploaded: u64,
    bytes_downloaded: u64,
    started_at: OffsetDateTime,
    clean_close: bool,
) {
    // One reading for both records, so `duration_ms` is the row's `ended_at`
    // minus its `started_at`, in whole milliseconds and never below 0. The
    // audit log stamps its own time.
    let ended_at = OffsetDateTime::now_utc();
    let payload = audit_proto::NetworkConnectionClosedPayload {
        event_id: event_id.to_string(),
        bytes_uploaded,
        bytes_downloaded,
        duration_ms: wall_span_ms(started_at, ended_at),
        clean_close,
    };
    proxy
        .audit
        .append_or_log(build_event(
            payload,
            None,
            Some(reg.session),
            None,
            Some(sandbox_id),
        ))
        .await;
    finish_or_log(proxy, event_id, ended_at, bytes_uploaded, bytes_downloaded).await;
}

/// Best-effort write of the `network_connections` row at the allow/deny
/// decision. A DB error is logged without changing that decision. This
/// queryable mirror and the separately attempted hash-chained audit append
/// can each fail; neither is a guaranteed fallback for the other. The audit
/// log is the canonical record of events that were successfully appended.
/// `protocol` is the label `serve` computed once for the connection — the
/// admitting declared protocol, or the scheme-default macro for a refused
/// target (ADR 0037) — so the mirror row and the audit payloads agree.
#[allow(clippy::too_many_arguments)]
async fn insert_or_log(
    proxy: &EgressProxy,
    event_id: &str,
    sandbox_id: SandboxId,
    reg: &RegisteredPolicy,
    host: &str,
    port: u16,
    protocol: &str,
    decision: &str,
    reason: Option<&str>,
    started_at: OffsetDateTime,
) {
    if let Err(e) = proxy
        .store
        .insert_network_connection(
            event_id,
            sandbox_id,
            reg.recipe_id.as_deref(),
            host,
            port,
            protocol,
            decision,
            reason,
            started_at,
        )
        .await
    {
        tracing::error!(
            error = %e,
            event_id,
            decision,
            "network_connections insert FAILED; queryable record lost (audit chain unaffected)"
        );
    }
}

/// Stamp `ended_at` + final byte counters on an allowed connection's
/// row at close, failing closed like [`insert_or_log`].
async fn finish_or_log(
    proxy: &EgressProxy,
    event_id: &str,
    ended_at: OffsetDateTime,
    bytes_uploaded: u64,
    bytes_downloaded: u64,
) {
    if let Err(e) = proxy
        .store
        .finish_network_connection(event_id, ended_at, bytes_uploaded, bytes_downloaded)
        .await
    {
        tracing::error!(
            error = %e,
            event_id,
            "network_connections finish FAILED; row left in-flight (audit chain unaffected)"
        );
    }
}

#[cfg(test)]
mod refusal_line_tests {
    use super::{EGRESS_NOTICE_PATH, Refused, refusal_status_line};

    /// The builder's rows (`future/0214`; the operator's Q2): the reason phrase
    /// is `<status text> (proxenos: <reason>[; why: <notice>])`, CRLF CRLF, no
    /// body; `502` only for a transient refusal.
    #[test]
    fn the_refusal_status_line_names_the_reason_and_the_notice() {
        let rows: &[(Refused, &str, bool, &str)] = &[
            (
                Refused::Final,
                "destination_not_in_policy",
                true,
                "HTTP/1.1 403 Forbidden (proxenos: destination_not_in_policy; why: /run/proxenos/egress-refusal)\r\n\r\n",
            ),
            (
                Refused::Transient,
                "dns_resolution_failed",
                true,
                "HTTP/1.1 502 Bad Gateway (proxenos: dns_resolution_failed; why: /run/proxenos/egress-refusal)\r\n\r\n",
            ),
            (
                Refused::Final,
                "capability_revoked",
                false,
                "HTTP/1.1 403 Forbidden (proxenos: capability_revoked)\r\n\r\n",
            ),
        ];
        for (answer, reason, notice, want) in rows {
            assert_eq!(refusal_status_line(*answer, reason, *notice), *want);
        }
        assert_eq!(
            EGRESS_NOTICE_PATH,
            format!("/run/proxenos/{}", super::super::EGRESS_REFUSAL_FILENAME)
        );
    }

    /// Every refusal site answers through [`refusal_status_line`]: no bodiless
    /// `403`/`502` byte literal is left in this file but the TCP connect
    /// failure's, which refuses nothing. A site that reverts to a bare
    /// literal reds here, whatever the test of its own path checks.
    #[test]
    fn no_refusal_site_answers_with_a_bare_status_literal() {
        let source = include_str!("proxy.rs");
        let code = source
            .split_once("#[cfg(test)]\nmod refusal_line_tests")
            .map_or(source, |(code, _)| code);
        let needle = concat!("b\"HTTP", "/1.1 ");
        let bare: Vec<&str> = code
            .lines()
            .filter(|line| {
                line.find(needle).is_some_and(|at| {
                    let rest = &line[at + needle.len()..];
                    rest.starts_with("403") || rest.starts_with("502")
                })
            })
            .map(str::trim)
            .collect();
        assert_eq!(
            bare,
            ["const UPSTREAM_CONNECT_FAILED: &[u8] = b\"HTTP/1.1 502 Bad Gateway\\r\\n\\r\\n\";"],
            "a refusal answered with a bare status literal (only a TCP connect \
             failure, an outage, may)"
        );
    }
}
