// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join's own settings file, `<state_dir>/join.toml`: the second source of
//! launch defaults, under `config.toml` (`docs/architecture/invariants.md`, the
//! launch-defaults bullet). `proxd join` writes it whole, `proxd leave` deletes
//! it, and the daemon reads it once, at its start.
//!
//! Its presence turns the mesh on, as a `[mesh]` table does. It is settings, not
//! trust: a coordinator that it names must still be a member, and a relay outside
//! the signed set is still dropped.
//!
//! Compiled into a build without the mesh too: that build must refuse the file,
//! not pass over it.

use std::path::Path;

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};

use crate::config::{MeshCoordinatorEntry, MeshEntitlementConfig, MeshFileConfig};

/// The file's name, beside `config.toml`. No setting moves it.
pub const JOIN_FILE: &str = "join.toml";

/// Everything the file may hold. An unknown key refuses the start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JoinFile {
    /// The SHA-256 of the root public key that the file was written for.
    pub root_sha256: String,
    pub coordinator: Option<Coordinator>,
    pub entitlement: Option<Entitlement>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Coordinator {
    pub endpoint_id: String,
    pub relay_url: String,
}

/// An address and the relays its vouchers go to belong together: always both.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entitlement {
    pub url: String,
    pub managed_suffixes: Vec<String>,
}

impl JoinFile {
    /// The root's hash as bytes, for the comparison with the root that the daemon
    /// pins. [`load`] has checked its form.
    pub fn root_sha256(&self) -> Option<[u8; 32]> {
        decode_hex32(&self.root_sha256)
    }

    /// The whole file, with the lines that say whose it is.
    #[cfg(feature = "mesh")]
    pub fn to_text(&self) -> anyhow::Result<String> {
        let items = toml::to_string(self).context("write the join's settings as TOML")?;
        Ok(format!(
            "# `proxd join` wrote this file. The next join replaces it, and `proxd leave`\n\
             # removes it, with anything you add here. Your own settings go in config.toml,\n\
             # which wins over this file.\n\n{items}"
        ))
    }
}

/// Read the file through `config.toml`'s own reader, which on Windows judges the
/// custody of the handle it reads from. Only a file that is not there is absent;
/// any other failure refuses the start.
pub fn load(state_dir: &Path) -> anyhow::Result<Option<JoinFile>> {
    let path = state_dir.join(JOIN_FILE);
    judge(&path, proxenos_ipc::read_trusted_file(&path)).with_context(|| unusable(state_dir))
}

/// What a refused start says of the file: its name, and the way on.
pub fn unusable(state_dir: &Path) -> String {
    format!(
        "{} is the settings file that `proxd join` wrote, and it cannot be used. Join this \
         mesh again, or run `proxd leave` and then join",
        state_dir.join(JOIN_FILE).display()
    )
}

fn judge(path: &Path, read: std::io::Result<Vec<u8>>) -> anyhow::Result<Option<JoinFile>> {
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
    };
    let text = String::from_utf8(bytes)
        .map_err(|_| anyhow::anyhow!("read {}: not UTF-8", path.display()))?;
    let file: JoinFile = toml::from_str(&text)
        .map_err(|e| anyhow::Error::msg(crate::config::without_the_line(&text, e)))
        .with_context(|| format!("parse {}", path.display()))?;
    if file.root_sha256().is_none() {
        bail!("root_sha256 is not 64 hex characters");
    }
    if let Some(coordinator) = &file.coordinator
        && decode_hex32(&coordinator.endpoint_id).is_none()
    {
        bail!("the coordinator's endpoint_id is not 64 hex characters");
    }
    Ok(Some(file))
}

/// A build without the mesh refuses the file, as it refuses a `[mesh]` table.
#[cfg(not(feature = "mesh"))]
pub fn refuse_if_unbuilt(state_dir: &Path, file: Option<&JoinFile>) -> anyhow::Result<()> {
    if file.is_some() {
        bail!(
            "this machine joined a mesh ({} is there), but this proxd was built without mesh \
             support (--no-default-features): use a proxd with the default `mesh` feature. To \
             leave the mesh, run that proxd's `leave`",
            state_dir.join(JOIN_FILE).display()
        );
    }
    Ok(())
}

/// Which file a setting came from, for the line at the start. Never a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Default,
    Config,
    JoinFile,
    Both,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Default => "the default",
            Source::Config => "config.toml",
            Source::JoinFile => JOIN_FILE,
            Source::Both => "config.toml and join.toml",
        }
    }
}

/// The mesh settings that the daemon starts with.
#[derive(Debug, PartialEq)]
pub struct Merged {
    /// `None`: neither file turns the mesh on.
    pub mesh: Option<MeshFileConfig>,
    pub coordinators_from: Source,
    pub entitlement_from: Source,
}

/// Put the join's file under the typed `[mesh]` table. What a person typed wins:
/// - An entitlement table with an address or suffixes supplies the whole pair, so
///   that one ring's request never goes to another ring's address.
/// - A typed coordinator wins for its own id; the others stand beside the join's.
pub fn merge(typed: Option<MeshFileConfig>, join: Option<JoinFile>) -> Merged {
    let typed_coordinators = typed
        .as_ref()
        .and_then(|m| m.coordinators.as_ref())
        .is_some_and(|c| !c.is_empty());
    let typed_pair = typed_pair_wins(typed.as_ref());
    let typed_from = |typed: bool| {
        if typed {
            Source::Config
        } else {
            Source::Default
        }
    };
    let mut merged = Merged {
        mesh: typed,
        coordinators_from: typed_from(typed_coordinators),
        entitlement_from: typed_from(typed_pair),
    };
    let Some(join) = join else { return merged };
    let mesh = merged.mesh.get_or_insert_default();
    if let Some(coordinator) = join.coordinator {
        let id = decode_hex32(&coordinator.endpoint_id);
        let list = mesh.coordinators.get_or_insert_default();
        if !list.iter().any(|c| decode_hex32(&c.endpoint_id) == id) {
            list.push(MeshCoordinatorEntry {
                endpoint_id: coordinator.endpoint_id,
                relay_url: Some(coordinator.relay_url),
            });
            merged.coordinators_from = if typed_coordinators {
                Source::Both
            } else {
                Source::JoinFile
            };
        }
    }
    if let Some(pair) = join.entitlement
        && !typed_pair
    {
        let table = mesh
            .entitlement
            .get_or_insert_with(MeshEntitlementConfig::default);
        table.url = Some(pair.url);
        table.managed_suffixes = Some(pair.managed_suffixes);
        merged.entitlement_from = Source::JoinFile;
    }
    merged
}

/// Whether `config.toml`'s own `[mesh.entitlement]` table wins over the pair that a join
/// saves: either line alone does.
pub(crate) fn typed_pair_wins(typed: Option<&MeshFileConfig>) -> bool {
    typed
        .and_then(|m| m.entitlement.as_ref())
        .is_some_and(|e| e.url.is_some() || e.managed_suffixes.is_some())
}

/// 64 hex digits and nothing else: `from_str_radix` alone takes a leading `+`.
pub(crate) fn decode_hex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
#[path = "join_file_tests.rs"]
mod tests;
