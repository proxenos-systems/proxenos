// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `[mesh]` config-table wiring (byzantion/1.3): convert the unconditional
//! serde shape ([`MeshFileConfig`]) into the supervisor's
//! [`proxenos_mesh::MeshConfig`]. Wiring only — validation errors here fail
//! daemon startup (a present `[mesh]` table means the operator wants mesh; a
//! half-working mesh would betray that intent), and all supervisor logic
//! lives in the `proxenos-mesh` crate.

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use std::sync::Arc;

use anyhow::Context;
use prost::Message as _;
use proxenos_audit::{AuditEvent, AuditLog, build_event};
use proxenos_mesh::{
    CapabilityEnvelopePayload, CoordinatorPeer, KeepaliveConfig, MeshConfig, MeshEvent, StaticPeer,
    VerifierPolicy,
};
use proxenos_mesh_cert::{CapabilityEnvelope, is_canonical_device_uuid};
use proxenos_proto::audit as audit_proto;

use crate::config::MeshFileConfig;

/// The platform default for mDNS LAN discovery when `[mesh]` is present and
/// `lan_discovery` is absent (fix/macos-mdns).
///
/// OFF on macOS: the system `mDNSResponder` is the single, always-running
/// Bonjour stack that owns UDP 5353 for the whole host, and Darwin's
/// `SO_REUSEPORT` load-balances unicast replies across the reuse group — so a
/// second private 5353 listener (`iroh-mdns-address-lookup` → `swarm-discovery`)
/// silently starves system discovery (AirPrint/AirPlay/`.local`). No amount of
/// socket-option tuning fixes it on Darwin; the correct macOS approach is to
/// delegate to the system responder (`DNSServiceRegister`/`Browse`), tracked as
/// `future/0054`.
///
/// ON elsewhere: Linux servers typically run no mDNS responder at all (LAN
/// discovery is useful and harmless there), and the Windows native responder is
/// designed to share 5353 (multicast delivered to all joined sockets). Both
/// platforms still carry a milder residual risk where a responder IS present
/// (desktop `avahi-daemon`, Apple Bonjour on Windows) — `lan_discovery = false`
/// opts out there, and `lan_discovery = true` opts back in on macOS.
///
/// A mesh with a relay never depends on this (peers are found via the relay +
/// coordinator); a mesh with no relay does: its peers are found only by LAN
/// discovery or by `direct_hints` on a `[[mesh.peers]]` entry, which hold only
/// until that peer restarts (proxd binds no fixed port).
const LAN_DISCOVERY_DEFAULT: bool = !cfg!(target_os = "macos");

/// The `[mesh]` table's `verifier_policy`: the daemon's, and the one `proxd
/// join` and `proxd leave` verify a snapshot under, so the join accepts what
/// the daemon will.
pub fn verifier_policy(file: &MeshFileConfig) -> anyhow::Result<VerifierPolicy> {
    Ok(match file.verifier_policy.as_deref() {
        // Absent = Production: default-strict, explicit opt-DOWN — the
        // fail-closed direction for a product config (the relay-server's
        // REQUIRED-key precedent was considered and rejected for proxd).
        None | Some("production") => VerifierPolicy::Production,
        Some("allow-dev-software") => VerifierPolicy::AllowDevSoftware,
        Some(other) => anyhow::bail!(
            "[mesh] verifier_policy must be \"production\" or \"allow-dev-software\" \
             (got {other:?})"
        ),
    })
}

/// Resolve the `[mesh]` table against `<state_dir>` defaults. The transport
/// key path is NOT configurable — it lives at
/// `<state_dir>/mesh/transport.key` beside the rest of the daemon's state.
pub fn config_from_file(file: MeshFileConfig, state_dir: &Path) -> anyhow::Result<MeshConfig> {
    let mesh_dir = state_dir.join("mesh");
    // Resolved here AND in main (a pure, cheap call over a borrow) rather than
    // threaded back through this signature: the supervisor needs only the
    // suffixes, the refresh task needs only the url + cadence, and a tuple
    // return would churn every caller for no gain.
    let entitlement = crate::entitlement::Settings::resolve(file.entitlement.as_ref());
    let policy = verifier_policy(&file)?;
    let mut static_peers = Vec::new();
    for (i, peer) in file.peers.unwrap_or_default().into_iter().enumerate() {
        let id = decode_hex32(&peer.endpoint_id).with_context(|| {
            format!(
                "[[mesh.peers]] entry {i}: endpoint_id must be 64 hex chars \
                 (got {:?})",
                peer.endpoint_id
            )
        })?;
        let mut hints = Vec::new();
        for hint in peer.direct_hints.unwrap_or_default() {
            let addr: SocketAddr = hint.parse().with_context(|| {
                format!("[[mesh.peers]] entry {i}: direct_hints entry {hint:?} is not ip:port")
            })?;
            hints.push(addr);
        }
        static_peers.push(StaticPeer {
            id,
            relay_url: peer.relay_url,
            hints,
        });
    }
    let mut coordinators = Vec::new();
    for (i, entry) in file
        .coordinators
        .unwrap_or_default()
        .into_iter()
        .enumerate()
    {
        let id = decode_hex32(&entry.endpoint_id).with_context(|| {
            format!(
                "[[mesh.coordinators]] entry {i}: endpoint_id must be 64 hex chars \
                 (got {:?})",
                entry.endpoint_id
            )
        })?;
        coordinators.push(CoordinatorPeer {
            id,
            relay_url: entry.relay_url,
            // No config key for coordinator hints (deliberate — see the
            // CoordinatorPeer field docs).
            hints: vec![],
        });
    }
    let snapshot_path = file
        .snapshot_path
        .unwrap_or_else(|| mesh_dir.join("snapshot.bin"));
    let root_pub_path = file
        .root_pub_path
        .unwrap_or_else(|| mesh_dir.join("root-pub.sec1"));
    // proxd writes the kept list; these two are the operator's files and never
    // written by it (ADR 0020 decision 1).
    for (key, named) in [
        ("[mesh] snapshot_path", &snapshot_path),
        ("[mesh] root_pub_path", &root_pub_path),
    ] {
        crate::kept_list::refuse_own_file(key, named, &mesh_dir)?;
    }
    Ok(MeshConfig {
        root_pub_path,
        snapshot_path,
        // Wired by main beside the writer that fills it (`kept_list`).
        kept_list: None,
        transport_key_path: mesh_dir.join("transport.key"),
        // byzantion/3.1: like transport.key, a fixed path under the mesh
        // state dir — not a config key. Optional at startup (the phase-3
        // rider); provisioned beside the transport secret.
        capability_key_path: mesh_dir.join("capability.key"),
        policy,
        relay_urls: file.relay_urls.unwrap_or_default(),
        relay_selection: file.relay_selection,
        // byzantion/10.5a: the CACHED voucher rides the first bind. Read here
        // (not in the refresh task) because bind happens inside
        // `MeshSupervisor::start`, and a seat that restarted with a valid
        // voucher must not spend a managed-relay deny waiting for the task's
        // first pass. An unreadable/absent cache is simply no credential.
        // Read raw: `start` judges it ONCE against the pinned root it reads
        // from `root_pub_path` above, override included, and presents it only
        // if it names that root (R4b, `docs/future/0215`).
        relay_auth_token: crate::entitlement::read_cached_voucher_at_start(&mesh_dir),
        managed_relay_suffixes: entitlement.managed_suffixes,
        // Wired by main beside the events sender: the channel's other half is
        // the refresh task, which config resolution never sees.
        entitlement_refresh: None,
        keepalive: KeepaliveConfig {
            // `.max(1)`: a zero interval would make tokio's interval panic —
            // clamp like the poll below rather than crash on a config typo.
            interval: Duration::from_secs(file.keepalive_interval_secs.unwrap_or(10).max(1)),
            degraded_misses: file.keepalive_degraded_misses.unwrap_or(2),
            gone_misses: file.keepalive_gone_misses.unwrap_or(4),
        },
        // `.max(1)`: the teardown-latency bound never busy-loops.
        poll_interval: Duration::from_secs(file.snapshot_poll_secs.unwrap_or(5).max(1)),
        static_peers,
        coordinators,
        // Absent = the platform default (the ratified rider, macOS-scoped at
        // fix/macos-mdns): ON everywhere EXCEPT macOS, where proxd's private
        // mDNS 5353 socket collides with the always-running system
        // `mDNSResponder` and silently breaks ALL Bonjour (AirPrint/AirPlay/
        // `.local`). See LAN_DISCOVERY_DEFAULT. Either default is overridable
        // in-file: `lan_discovery = false` opts out on Linux/Windows,
        // `lan_discovery = true` opts back in on macOS (accepting the trade).
        lan_discovery: file.lan_discovery.unwrap_or(LAN_DISCOVERY_DEFAULT),
        // Absent = OFF (byzantion/4.2 — the byte-identical-daemon default):
        // the flag publishes only beside a configured stoa handler (the
        // supervisor's honest-signal AND).
        advertise_inference: file.serve_inference.unwrap_or(false),
        // Absent = OFF (byzantion/5.4, ADR 0020 — the same default): the
        // supervisor builds the embedded coordinator's serving state itself
        // (a plain bool, deliberately no handler seam).
        serve_coordinator: file.serve_coordinator.unwrap_or(false),
        loopback_only: false,
        // The audit pump's sender is wired by main (startup owns the
        // channel); config resolution stays pure.
        events: None,
        // The serving-side stoa handler is wired by main beside the events
        // sender (it wraps the kernel, which config resolution never sees).
        stoa_handler: None,
        inference_handler: None,
        // gortyn/1.1: the serving-side ssh handler is wired by main (it wraps
        // the grant plane, which config resolution never sees). Deliberately
        // NO `advertise_ssh` bool twin: the handler IS the resolved value of
        // `[mesh].serve_ssh`, so the bind and the gate have nothing to
        // disagree about. It publishes no ssh directory flag: gortyn/2.1
        // P2-2 resolves canonical device UUIDs through the verified snapshot;
        // the advisory directory contributes only relay hints, so an ssh flag
        // would add no routing fact.
        ssh_handler: None,
        // gortyn/4.2: the serving-side agent handler is wired by main iff
        // `[mesh].serve_ssh_agent` (it wraps the grant plane and the upstream
        // agent socket, which config resolution never sees).
        ssh_agent_handler: None,
        keryx_handler: None,
        // gortyn/1.1: the membership handle the grant plane shares is
        // allocated by main (which owns both consumers) and injected there,
        // beside the events sender — config resolution stays pure.
        authorized: None,
    })
}

/// The audit pump (byzantion/2.1): consume the supervisor's [`MeshEvent`]
/// feed and append the three `mesh.*` kinds — KERNEL-INITIATED (all-`None`
/// actors, the probe-path idiom) until `Requestor::FleetPeer` threads real
/// attribution (byzantion/phase-3). Append failures warn and keep pumping:
/// audit pressure must never take the mesh down, and the chain's own
/// verification catches gaps loudly.
pub async fn audit_pump(
    audit: Arc<dyn AuditLog>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<MeshEvent>,
) {
    while let Some(ev) = rx.recv().await {
        let event = audit_event_for(ev);
        if let Err(e) = audit.append(event).await {
            tracing::warn!(error = %e, "mesh audit append failed");
        }
    }
    tracing::debug!("mesh audit pump stopped");
}

/// One [`MeshEvent`] → one kernel-initiated audit entry (all-`None` actors).
fn audit_event_for(ev: MeshEvent) -> AuditEvent {
    match ev {
        MeshEvent::SnapshotInstalled {
            epoch,
            members,
            authority_key_sec1,
            source,
            peer_device_uuid,
        } => build_event(
            audit_proto::MeshSnapshotInstalledPayload {
                epoch,
                members: u32::try_from(members).unwrap_or(u32::MAX),
                authority_key_hex: hex(&authority_key_sec1),
                source: source.to_string(),
                peer_device_uuid,
            },
            None,
            None,
            None,
            None,
        ),
        MeshEvent::SnapshotRejected {
            reason,
            source,
            peer_device_uuid,
            suppressed,
        } => build_event(
            audit_proto::MeshSnapshotRejectedPayload {
                reason,
                source: source.to_string(),
                suppressed,
                peer_device_uuid,
            },
            None,
            None,
            None,
            None,
        ),
        MeshEvent::PeerRemoved { peer, epoch } => build_event(
            audit_proto::MeshPeerRemovedPayload {
                peer_endpoint_id: hex(&peer),
                epoch,
            },
            None,
            None,
            None,
            None,
        ),
    }
}

pub(crate) use proxenos_types::hex;

/// The issuer that a refused envelope claims, for the refusal's audit row: `""` when it
/// has no readable payload, or claims something that is no device uuid. Nothing is
/// verified here. The sender chooses that text and the row is permanent, so only the one
/// form that a member's uuid has goes in.
pub(crate) fn claimed_issuer(envelope: &CapabilityEnvelope) -> String {
    CapabilityEnvelopePayload::decode(envelope.payload.as_slice())
        .map(|payload| payload.issuer_device_uuid)
        .ok()
        .filter(|claim| is_canonical_device_uuid(claim))
        .unwrap_or_default()
}

fn decode_hex32(s: &str) -> Option<[u8; 32]> {
    // Every character a hex digit: `from_str_radix` alone takes a leading `+`.
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_table() -> MeshFileConfig {
        MeshFileConfig {
            root_pub_path: None,
            snapshot_path: None,
            snapshot_poll_secs: None,
            relay_urls: None,
            relay_selection: None,
            verifier_policy: None,
            keepalive_interval_secs: None,
            keepalive_degraded_misses: None,
            keepalive_gone_misses: None,
            peers: None,
            coordinators: None,
            lan_discovery: None,
            serve_inference: None,
            serve_coordinator: None,
            serve_ssh: None,
            serve_ssh_agent: None,
            serve_signed_state: None,
            ssh_host_keys_dir: None,
            ssh_target_port: None,
            use_fleet_inference: None,
            fleet_view_poll_secs: None,
            entitlement: None,
        }
    }

    /// R4b (`docs/future/0215`): an overridden `root_pub_path` resolves into
    /// `cfg.root_pub_path`, the field `MeshSupervisor::start` reads the pinned
    /// root from — the ONE read; the refresh task names the root `start`
    /// pinned — while the cache is passed through raw for `start` to judge.
    /// This pins the resolution half.
    /// A peer's endpoint id is 64 hex digits, nothing else: "+1" x 32 is
    /// 64 characters a radix parse would take, and the config refuses it.
    #[test]
    fn a_peer_id_that_is_not_all_hex_digits_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let table: MeshFileConfig = toml::from_str(&format!(
            "[[peers]]\nendpoint_id = \"{}\"\n",
            "+1".repeat(32)
        ))
        .expect("mesh table");
        let Err(err) = config_from_file(table, dir.path()) else {
            panic!("a peer id of \"+1\" x 32 was accepted");
        };
        assert!(
            format!("{err:#}").contains("endpoint_id must be 64 hex chars"),
            "{err:#}"
        );
    }

    #[test]
    fn an_overridden_root_path_resolves_and_the_cache_passes_through_raw() {
        let dir = tempfile::tempdir().unwrap();
        let mesh_dir = dir.path().join("mesh");
        crate::entitlement::write_cached_voucher(&mesh_dir, "dG9rZW4").unwrap();
        let elsewhere = dir.path().join("etc/root-pub.sec1");
        let mut t = empty_table();
        t.root_pub_path = Some(elsewhere.clone());
        let cfg = config_from_file(t, dir.path()).unwrap();
        assert_eq!(cfg.root_pub_path, elsewhere);
        assert_eq!(cfg.relay_auth_token.as_deref(), Some("dG9rZW4"));
    }

    #[test]
    fn defaults_resolve_under_the_state_dir() {
        let cfg = config_from_file(empty_table(), Path::new("/tmp/sd")).unwrap();
        assert_eq!(cfg.root_pub_path, Path::new("/tmp/sd/mesh/root-pub.sec1"));
        assert_eq!(cfg.snapshot_path, Path::new("/tmp/sd/mesh/snapshot.bin"));
        assert_eq!(
            cfg.transport_key_path,
            Path::new("/tmp/sd/mesh/transport.key")
        );
        assert_eq!(
            cfg.policy,
            VerifierPolicy::Production,
            "absent = production"
        );
        assert!(cfg.relay_urls.is_empty());
        assert!(
            cfg.relay_selection.is_none(),
            "absent = all-authorized (byzantion/5.3)"
        );
        assert_eq!(cfg.poll_interval, Duration::from_secs(5));
        assert_eq!(cfg.keepalive.interval, Duration::from_secs(10));
        assert_eq!(cfg.keepalive.degraded_misses, 2);
        assert_eq!(cfg.keepalive.gone_misses, 4);
        assert!(cfg.static_peers.is_empty());
        assert!(!cfg.loopback_only);
    }

    #[test]
    fn policy_strings_resolve_and_unknown_refuses() {
        let mut t = empty_table();
        t.verifier_policy = Some("production".into());
        assert_eq!(
            config_from_file(t, Path::new("/s")).unwrap().policy,
            VerifierPolicy::Production
        );
        let mut t = empty_table();
        t.verifier_policy = Some("allow-dev-software".into());
        assert_eq!(
            config_from_file(t, Path::new("/s")).unwrap().policy,
            VerifierPolicy::AllowDevSoftware
        );
        let mut t = empty_table();
        t.verifier_policy = Some("strict".into());
        assert!(config_from_file(t, Path::new("/s")).is_err());
    }

    #[test]
    fn zero_intervals_clamp_instead_of_panicking() {
        let mut t = empty_table();
        t.snapshot_poll_secs = Some(0);
        t.keepalive_interval_secs = Some(0);
        let cfg = config_from_file(t, Path::new("/s")).unwrap();
        assert_eq!(cfg.poll_interval, Duration::from_secs(1));
        assert_eq!(cfg.keepalive.interval, Duration::from_secs(1));
    }

    #[test]
    fn lan_discovery_default_is_platform_scoped_and_overridable() {
        // fix/macos-mdns: absent = the platform default (OFF on macOS to avoid
        // the system-mDNSResponder 5353 collision, ON elsewhere).
        let cfg = config_from_file(empty_table(), Path::new("/s")).unwrap();
        assert!(cfg.coordinators.is_empty());
        assert_eq!(
            cfg.lan_discovery,
            !cfg!(target_os = "macos"),
            "absent = OFF on macOS, ON elsewhere"
        );

        // The file value always wins, in both directions, on every platform.
        let mut t = empty_table();
        t.lan_discovery = Some(false);
        assert!(!config_from_file(t, Path::new("/s")).unwrap().lan_discovery);

        let mut t = empty_table();
        t.lan_discovery = Some(true);
        assert!(config_from_file(t, Path::new("/s")).unwrap().lan_discovery);
    }

    #[test]
    fn relay_selection_passes_through_verbatim() {
        // byzantion/5.3: selection is the supervisor's concern (names
        // resolve against the INSTALLED ceiling, not at config time) — the
        // wiring passes it through untouched, including the empty list (an
        // explicit opt-out of every relay).
        let mut t = empty_table();
        t.relay_selection = Some(vec!["fsn1".into(), "hel1".into()]);
        let cfg = config_from_file(t, Path::new("/s")).unwrap();
        assert_eq!(
            cfg.relay_selection.as_deref(),
            Some(&["fsn1".to_string(), "hel1".to_string()][..])
        );

        let mut t = empty_table();
        t.relay_selection = Some(vec![]);
        let cfg = config_from_file(t, Path::new("/s")).unwrap();
        assert_eq!(cfg.relay_selection.as_deref(), Some(&[][..]));
    }

    #[test]
    fn serve_inference_defaults_off_and_opts_in() {
        // byzantion/4.2: absent = OFF (the byte-identical-daemon default).
        let cfg = config_from_file(empty_table(), Path::new("/s")).unwrap();
        assert!(!cfg.advertise_inference, "absent = OFF");

        let mut t = empty_table();
        t.serve_inference = Some(true);
        let cfg = config_from_file(t, Path::new("/s")).unwrap();
        assert!(cfg.advertise_inference);
    }

    #[test]
    fn serve_coordinator_defaults_off_and_opts_in() {
        // byzantion/5.4: absent = OFF (the byte-identical-daemon default);
        // the supervisor's fail-closed binding rides this resolved bool.
        let cfg = config_from_file(empty_table(), Path::new("/s")).unwrap();
        assert!(!cfg.serve_coordinator, "absent = OFF");

        let mut t = empty_table();
        t.serve_coordinator = Some(true);
        let cfg = config_from_file(t, Path::new("/s")).unwrap();
        assert!(cfg.serve_coordinator);
    }

    #[test]
    fn coordinators_convert_and_malformed_entries_refuse() {
        use crate::config::MeshCoordinatorEntry;
        let mut t = empty_table();
        t.coordinators = Some(vec![
            MeshCoordinatorEntry {
                endpoint_id: "cc".repeat(32),
                relay_url: Some("https://fsn1.relay.proxenos.systems".into()),
            },
            MeshCoordinatorEntry {
                endpoint_id: "dd".repeat(32),
                relay_url: None,
            },
        ]);
        let cfg = config_from_file(t, Path::new("/s")).unwrap();
        assert_eq!(cfg.coordinators.len(), 2);
        assert_eq!(cfg.coordinators[0].id, [0xcc; 32]);
        assert_eq!(
            cfg.coordinators[0].relay_url.as_deref(),
            Some("https://fsn1.relay.proxenos.systems")
        );
        assert!(cfg.coordinators[1].relay_url.is_none());

        let mut t = empty_table();
        t.coordinators = Some(vec![MeshCoordinatorEntry {
            endpoint_id: "nope".into(),
            relay_url: None,
        }]);
        assert!(config_from_file(t, Path::new("/s")).is_err());
    }

    #[test]
    fn mesh_events_convert_to_kernel_initiated_audit_entries() {
        use prost::Message;
        let ev = audit_event_for(MeshEvent::SnapshotInstalled {
            epoch: 2,
            members: 3,
            authority_key_sec1: vec![0xab, 0xcd],
            source: "coordinator",
            peer_device_uuid: String::new(),
        });
        assert_eq!(ev.kind, "mesh.snapshot_installed");
        assert!(
            ev.actor_user.is_none()
                && ev.actor_session.is_none()
                && ev.actor_task.is_none()
                && ev.actor_sandbox.is_none(),
            "kernel-initiated: all-None actors until FleetPeer (phase-3)"
        );
        let p = audit_proto::MeshSnapshotInstalledPayload::decode(ev.payload.as_slice()).unwrap();
        assert_eq!(
            (
                p.epoch,
                p.members,
                p.authority_key_hex.as_str(),
                p.source.as_str()
            ),
            (2, 3, "abcd", "coordinator")
        );

        // byzantion/5.4: the append-only source growth — an inbound-publish
        // install rides the SAME kind (the kind SET is unchanged at 51;
        // only the payload's source string grows).
        let ev = audit_event_for(MeshEvent::SnapshotInstalled {
            epoch: 9,
            members: 2,
            authority_key_sec1: vec![0xab],
            source: "publish",
            peer_device_uuid: String::new(),
        });
        assert_eq!(ev.kind, "mesh.snapshot_installed");
        let p = audit_proto::MeshSnapshotInstalledPayload::decode(ev.payload.as_slice()).unwrap();
        assert_eq!(
            (p.source.as_str(), p.peer_device_uuid.as_str()),
            ("publish", "")
        );

        // `future/0102`: the row names the member that handed the list over.
        let ev = audit_event_for(MeshEvent::SnapshotInstalled {
            epoch: 10,
            members: 2,
            authority_key_sec1: vec![0xab],
            source: "peer",
            peer_device_uuid: "seat-b".into(),
        });
        let p = audit_proto::MeshSnapshotInstalledPayload::decode(ev.payload.as_slice()).unwrap();
        assert_eq!(
            (p.source.as_str(), p.peer_device_uuid.as_str()),
            ("peer", "seat-b")
        );

        let ev = audit_event_for(MeshEvent::SnapshotRejected {
            reason: "verify: nope".into(),
            source: "file",
            peer_device_uuid: String::new(),
            suppressed: 0,
        });
        assert_eq!(ev.kind, "mesh.snapshot_rejected");
        let p = audit_proto::MeshSnapshotRejectedPayload::decode(ev.payload.as_slice()).unwrap();
        assert_eq!(
            (p.reason.as_str(), p.source.as_str()),
            ("verify: nope", "file")
        );
        // R27's honesty clause rides the same kind as an append-only field,
        // and `0` encodes to nothing — a steady-state row is byte-identical
        // to a pre-0.24.1 writer's.
        assert_eq!(p.suppressed, 0);
        let ev_suppressed = audit_event_for(MeshEvent::SnapshotRejected {
            reason: "verify: nope".into(),
            source: "peer",
            peer_device_uuid: "seat-b".into(),
            suppressed: 17,
        });
        let p = audit_proto::MeshSnapshotRejectedPayload::decode(ev_suppressed.payload.as_slice())
            .unwrap();
        assert_eq!(p.suppressed, 17, "the rolled-up count reaches the chain");
        assert_eq!(
            (p.source.as_str(), p.peer_device_uuid.as_str()),
            ("peer", "seat-b")
        );

        let ev = audit_event_for(MeshEvent::PeerRemoved {
            peer: [0x11; 32],
            epoch: 4,
        });
        assert_eq!(ev.kind, "mesh.peer_removed");
        let p = audit_proto::MeshPeerRemovedPayload::decode(ev.payload.as_slice()).unwrap();
        assert_eq!(
            (p.peer_endpoint_id.as_str(), p.epoch),
            ("11".repeat(32).as_str(), 4)
        );
    }

    #[test]
    fn peers_convert_and_malformed_entries_refuse() {
        use crate::config::MeshPeerEntry;
        let id_hex = "aa".repeat(32);
        let mut t = empty_table();
        t.peers = Some(vec![MeshPeerEntry {
            endpoint_id: id_hex,
            relay_url: Some("https://fsn1.relay.proxenos.systems".into()),
            direct_hints: Some(vec!["127.0.0.1:52400".into()]),
        }]);
        let cfg = config_from_file(t, Path::new("/s")).unwrap();
        assert_eq!(cfg.static_peers.len(), 1);
        assert_eq!(cfg.static_peers[0].id, [0xaa; 32]);
        assert_eq!(cfg.static_peers[0].hints.len(), 1);

        let mut t = empty_table();
        t.peers = Some(vec![MeshPeerEntry {
            endpoint_id: "not-hex".into(),
            relay_url: None,
            direct_hints: None,
        }]);
        assert!(config_from_file(t, Path::new("/s")).is_err());

        let mut t = empty_table();
        t.peers = Some(vec![MeshPeerEntry {
            endpoint_id: "bb".repeat(32),
            relay_url: None,
            direct_hints: Some(vec!["nonsense".into()]),
        }]);
        assert!(config_from_file(t, Path::new("/s")).is_err());
    }

    /// Astra review A8-02, the snapshot tick's glue on Windows, through a real
    /// supervisor started from the production config path: a snapshot file
    /// that comes to grant another principal keeps the installed snapshot at
    /// every later tick, a newer one written into it included, and WARNs once
    /// per refused file rather than once per tick; once the entry is removed,
    /// the newer snapshot installs at the next tick.
    #[cfg(windows)]
    #[tokio::test]
    async fn a_refused_snapshot_at_a_tick_keeps_the_installed_one_and_warns() {
        use prost::Message as _;
        let log = tempfile::NamedTempFile::new().unwrap();
        // Thread-local, never global (F-51); the run loop runs on this thread.
        let _subscriber = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .without_time()
                .with_ansi(false)
                .with_writer(log.reopen().unwrap())
                .finish(),
        );
        let warned = || {
            std::fs::read_to_string(log.path())
                .unwrap()
                .matches("snapshot file not installed")
                .count()
        };
        let root = proxenos_mesh_cert::MeshRoot::generate();
        let snap = |epoch: u64| {
            root.sign_snapshot(epoch, &[], &[])
                .expect("sign snapshot")
                .encode_to_vec()
        };
        let dir = tempfile::tempdir().unwrap();
        crate::custody_dir(dir.path());
        let mesh = dir.path().join("mesh");
        std::fs::create_dir_all(&mesh).unwrap();
        std::fs::write(mesh.join("root-pub.sec1"), root.root_public_sec1()).unwrap();
        let snapshot = mesh.join("snapshot.bin");
        std::fs::write(&snapshot, snap(1)).unwrap();
        let icacls = |args: &[&str]| {
            let status = std::process::Command::new("icacls")
                .arg(&snapshot)
                .args(args)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("INSTRUMENT: icacls runs");
            assert!(status.success(), "INSTRUMENT: icacls {args:?}");
        };
        let table: MeshFileConfig = toml::from_str("lan_discovery = false").expect("mesh table");
        let mut cfg = config_from_file(table, dir.path()).unwrap();
        cfg.loopback_only = true;
        cfg.poll_interval = Duration::from_millis(20);
        let authorized = Arc::new(std::sync::RwLock::new(
            proxenos_mesh::AuthorizedSet::default(),
        ));
        cfg.authorized = Some(authorized.clone());
        let epoch = || authorized.read().unwrap().epoch();
        let sup = proxenos_mesh::MeshSupervisor::start(cfg).await.unwrap();
        assert_eq!(epoch(), 1, "INSTRUMENT: the boot install, in custody");
        let token = tokio_util::sync::CancellationToken::new();
        let run = tokio::spawn(sup.run(token.clone()));

        icacls(&["/grant", "*S-1-1-0:(R)"]);
        // A newer snapshot into the same file: it keeps the entry just added.
        std::fs::write(&snapshot, snap(2)).unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert_eq!(epoch(), 1, "the refused snapshot stays out");
        let first = warned();
        assert!(
            (1..=2).contains(&first),
            "one WARN per refused file: {first}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(warned(), first, "not one per tick");
        let logs = std::fs::read_to_string(log.path()).unwrap();
        assert!(
            logs.contains("(S-1-1-0)") && logs.contains("/reset"),
            "{logs}"
        );

        icacls(&["/remove:g", "*S-1-1-0"]);
        for _ in 0..500 {
            if epoch() == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(epoch(), 2, "fixed, the newer snapshot installs");
        token.cancel();
        tokio::time::timeout(Duration::from_secs(10), run)
            .await
            .expect("the run loop stops")
            .expect("the run loop does not panic");
    }
}
