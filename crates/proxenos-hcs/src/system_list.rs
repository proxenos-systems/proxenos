// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What Windows' own list of compute systems says of one of them (owed
//! release-readiness/t6/08). Pure, so it is tested on every platform; the list comes
//! from `ComputeSystem::look_up`.

use std::str::FromStr;

use proxenos_types::Guid;
use serde::Deserialize;

use crate::error::HcsError;

/// The owner that proxd names in the document of each of its VMs, and that Windows
/// lists it with. It guards against a wrong id, not against an admin who gives a VM
/// this name.
pub const VM_OWNER: &str = "proxenos";

/// What Windows knows of a VM's id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Listed {
    /// Windows lists no VM of that id.
    No,
    /// It does, and the owner is [`VM_OWNER`].
    Ours,
    /// It does, and names no owner: so it listed a VM of ours after a restart of its VM
    /// service (measured on a Windows box, 2026-12-26). Others' may stand there so too.
    Unowned,
    /// It does, with another owner.
    Anothers,
}

/// An entry of the list; Windows writes more fields than these.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct System {
    /// A container's need not be a GUID.
    id: String,
    owner: Option<String>,
}

/// Look `id` up in `list`, the result document of `HcsEnumerateComputeSystems`. A list
/// that cannot be read, an empty document included, is an error and never
/// [`Listed::No`].
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) fn find(list: &str, id: Guid) -> Result<Listed, HcsError> {
    let systems: Vec<System> = serde_json::from_str(list).map_err(|source| HcsError::List {
        context: "HcsEnumerateComputeSystems",
        source,
    })?;
    let mut found = Listed::No;
    for system in systems {
        if Guid::from_str(&system.id).ok() != Some(id) {
            continue;
        }
        // Were an id there twice, the entry that says least for us decides.
        match system.owner.as_deref() {
            None => found = Listed::Unowned,
            // Compared whole: this crate's smoke tests own theirs as `proxenos-hcs-smoke`.
            Some(VM_OWNER) if found == Listed::No => found = Listed::Ours,
            Some(VM_OWNER) => {}
            Some(_) => return Ok(Listed::Anothers),
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Guid = Guid::from_bytes([
        0x0a, 0x1b, 0x2c, 0x3d, 0x4e, 0x5f, 0x60, 0x71, 0x82, 0x93, 0xa4, 0xb5, 0xc6, 0xd7, 0xe8,
        0xf9,
    ]);

    /// The fields that Microsoft documents for an entry, with `owner` as given.
    fn entry(id: &str, owner: &str) -> String {
        format!(
            r#"{{"Id":"{id}","SystemType":"VirtualMachine",{owner}"RuntimeId":"{id}","State":"Running"}}"#
        )
    }

    #[test]
    fn an_id_is_ours_only_with_our_whole_owner() {
        let id = ID.to_string();
        let ours = r#""Owner":"proxenos","#;
        let other = entry(&Guid::from_bytes([0x11; 16]).to_string(), ours);
        let container = entry("a-container", ours);
        for (list, wanted) in [
            ("[]".to_string(), Listed::No),
            (format!("[{other},{container}]"), Listed::No),
            (format!("[{other},{}]", entry(&id, ours)), Listed::Ours),
            (
                format!("[{}]", entry(&id.to_uppercase(), ours)),
                Listed::Ours,
            ),
            (format!("[{}]", entry(&id, "")), Listed::Unowned),
            (
                format!("[{}]", entry(&id, r#""Owner":null,"#)),
                Listed::Unowned,
            ),
            (
                format!("[{}]", entry(&id, r#""Owner":"","#)),
                Listed::Anothers,
            ),
            (
                format!("[{}]", entry(&id, r#""Owner":"WSL","#)),
                Listed::Anothers,
            ),
            (
                format!("[{}]", entry(&id, r#""Owner":"proxenos-hcs-smoke","#)),
                Listed::Anothers,
            ),
            (
                format!("[{}]", entry(&id, r#""Owner":"Proxenos","#)),
                Listed::Anothers,
            ),
            // Windows lists an id once. Were it there twice, the entry that says least
            // for us decides, in either order.
            (
                format!("[{},{}]", entry(&id, ours), entry(&id, "")),
                Listed::Unowned,
            ),
            (
                format!("[{},{}]", entry(&id, ""), entry(&id, ours)),
                Listed::Unowned,
            ),
            (
                format!("[{},{}]", entry(&id, ""), entry(&id, r#""Owner":"WSL","#)),
                Listed::Anothers,
            ),
        ] {
            assert_eq!(find(&list, ID).expect(&list), wanted, "{list}");
        }
    }

    /// What is not a list of systems with their ids says nothing about the VM.
    #[test]
    fn a_list_that_cannot_be_read_is_an_error() {
        for list in [
            "",
            "null",
            "{}",
            r#"{"Systems":[]}"#,
            r#"[{"Owner":"proxenos"}]"#,
            r#"[{"id":"x","Owner":"proxenos"}]"#,
            "[",
        ] {
            let error = find(list, ID).expect_err(list);
            assert!(matches!(error, HcsError::List { .. }), "{list}: {error}");
        }
    }
}
