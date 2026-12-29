// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join tests' fixture: a state directory whose keys `proxd identity`
//! made, a software mesh root, and snapshots minted under it naming whatever
//! members a test needs. The config file opts into the software root's
//! provenance (`allow-dev-software`), as the daemon's own mesh tests do.

use std::path::{Path, PathBuf};

use prost::Message as _;
use proxenos_mesh_cert::{CertPayload, MeshRoot, RelayEntry};

/// One member a snapshot names.
#[derive(Clone)]
pub struct Member {
    pub uuid: String,
    pub endpoint_id: [u8; 32],
    pub capability_pubkey: [u8; 32],
}

impl Member {
    /// Another machine, with keys made from `n` (distinct per `n`).
    pub fn other(n: u8) -> Member {
        Member {
            uuid: format!("00000000-0000-4000-8000-0000000000{n:02x}"),
            endpoint_id: proxenos_mesh_cert::CapabilityKey::from_seed(&[n; 32]).public_bytes(),
            capability_pubkey: proxenos_mesh_cert::CapabilityKey::from_seed(&[n ^ 0x80; 32])
                .public_bytes(),
        }
    }
}

pub struct Rig {
    _tmp: tempfile::TempDir,
    pub state_dir: PathBuf,
    pub root: MeshRoot,
    pub me: Member,
}

impl Rig {
    /// Keys made by `proxd identity`; a config file with only the dev
    /// provenance opt-in.
    pub fn new() -> Rig {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        super::identity(&state_dir, None, &mut Vec::new()).unwrap();
        let mesh = state_dir.join("mesh");
        let transport = proxenos_mesh::load_transport_key(&mesh.join("transport.key")).unwrap();
        let capability = proxenos_mesh::load_capability_key(&mesh.join("capability.key"))
            .unwrap()
            .unwrap();
        let rig = Rig {
            _tmp: tmp,
            state_dir,
            root: MeshRoot::generate(),
            me: Member {
                uuid: "00000000-0000-4000-8000-00000000aaaa".into(),
                endpoint_id: transport.endpoint_id(),
                capability_pubkey: capability.public_bytes(),
            },
        };
        rig.config("");
        rig
    }

    /// `config.toml`: `[mesh]` with the dev provenance opt-in, then `extra`
    /// (more `[mesh]` keys, or other tables).
    pub fn config(&self, extra: &str) {
        std::fs::write(
            self.state_dir.join("config.toml"),
            format!("[mesh]\nverifier_policy = \"allow-dev-software\"\n{extra}"),
        )
        .unwrap();
    }

    pub fn root_pub(&self) -> Vec<u8> {
        self.root.root_public_sec1()
    }

    /// A snapshot under this rig's root naming `members`, with `relays`
    /// signed (none = the LAN-only posture).
    pub fn snapshot(&self, members: &[Member], relays: &[RelayEntry]) -> Vec<u8> {
        snapshot_under(&self.root, members, relays)
    }

    /// The common case: this machine and one other, no relay.
    pub fn plain_snapshot(&self) -> Vec<u8> {
        self.snapshot(&[self.me.clone(), Member::other(1)], &[])
    }

    pub fn mesh(&self) -> PathBuf {
        self.state_dir.join("mesh")
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.mesh().join(name)
    }
}

pub fn snapshot_under(root: &MeshRoot, members: &[Member], relays: &[RelayEntry]) -> Vec<u8> {
    snapshot_at(1, root, members, relays)
}

/// [`snapshot_under`] with the list's version.
pub fn snapshot_at(
    epoch: u64,
    root: &MeshRoot,
    members: &[Member],
    relays: &[RelayEntry],
) -> Vec<u8> {
    let certs: Vec<_> = members
        .iter()
        .map(|m| {
            root.mint(CertPayload {
                endpoint_id: m.endpoint_id.to_vec(),
                device_uuid: m.uuid.clone(),
                user_id: "u".into(),
                role: "member".into(),
                chain_depth: 1,
                allowed_routes: vec![],
                not_after_unix: super::now_unix() + 30 * 24 * 3600,
                format_version: 0,
                capability_pubkey: m.capability_pubkey.to_vec(),
                transport_key_kind: 0,
                not_before_unix: 0,
                key_provenance: 0,
                issuer_key_sec1: vec![],
            })
            .unwrap()
        })
        .collect();
    root.sign_snapshot_with_relays(epoch, &certs, &[], relays)
        .unwrap()
        .encode_to_vec()
}

pub fn relay(name: &str, url: &str) -> RelayEntry {
    RelayEntry {
        name: name.into(),
        url: url.into(),
        roles: proxenos_mesh_cert::RELAY_ROLE_RELAY,
        region: String::new(),
    }
}

/// Every file under `dir` with its bytes, sorted: a refusal must leave this
/// unchanged.
pub fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap_or_default();
                out.push((path, bytes));
            }
        }
    }
    out.sort();
    out
}
