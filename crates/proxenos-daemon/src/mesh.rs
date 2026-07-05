// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! `[mesh]` config-table wiring (byzantion/1.3): convert the unconditional
//! serde shape ([`MeshFileConfig`]) into the supervisor's
//! [`proxenos_mesh::MeshConfig`]. Wiring only — validation errors here fail
//! daemon startup (a present `[mesh]` table means the operator wants mesh; a
//! half-working mesh would betray that intent), and all supervisor logic
//! lives in the `proxenos-mesh` crate.

use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use anyhow::Context;
use proxenos_mesh::{CoordinatorPeer, KeepaliveConfig, MeshConfig, StaticPeer, VerifierPolicy};

use crate::config::MeshFileConfig;

/// Resolve the `[mesh]` table against `<state_dir>` defaults. The transport
/// key path is NOT configurable — it lives at
/// `<state_dir>/mesh/transport.key` beside the rest of the daemon's state.
pub fn config_from_file(file: MeshFileConfig, state_dir: &Path) -> anyhow::Result<MeshConfig> {
    let mesh_dir = state_dir.join("mesh");
    let policy = match file.verifier_policy.as_deref() {
        // Absent = Production: default-strict, explicit opt-DOWN — the
        // fail-closed direction for a product config (the relay-server's
        // REQUIRED-key precedent was considered and rejected for proxd).
        None | Some("production") => VerifierPolicy::Production,
        Some("allow-dev-software") => VerifierPolicy::AllowDevSoftware,
        Some(other) => anyhow::bail!(
            "[mesh] verifier_policy must be \"production\" or \"allow-dev-software\" \
             (got {other:?})"
        ),
    };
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
    Ok(MeshConfig {
        root_pub_path: file
            .root_pub_path
            .unwrap_or_else(|| mesh_dir.join("root-pub.sec1")),
        snapshot_path: file
            .snapshot_path
            .unwrap_or_else(|| mesh_dir.join("snapshot.bin")),
        transport_key_path: mesh_dir.join("transport.key"),
        policy,
        relay_urls: file.relay_urls.unwrap_or_default(),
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
        // Absent = ON when [mesh] is present (the ratified rider); the
        // explicit opt-out is `lan_discovery = false`.
        lan_discovery: file.lan_discovery.unwrap_or(true),
        loopback_only: false,
    })
}

fn decode_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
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
            verifier_policy: None,
            keepalive_interval_secs: None,
            keepalive_degraded_misses: None,
            keepalive_gone_misses: None,
            peers: None,
            coordinators: None,
            lan_discovery: None,
        }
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
    fn defaults_enable_lan_discovery_and_no_coordinators() {
        let cfg = config_from_file(empty_table(), Path::new("/s")).unwrap();
        assert!(cfg.coordinators.is_empty());
        assert!(cfg.lan_discovery, "absent = ON when [mesh] is present");

        let mut t = empty_table();
        t.lan_discovery = Some(false);
        assert!(!config_from_file(t, Path::new("/s")).unwrap().lan_discovery);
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
}
