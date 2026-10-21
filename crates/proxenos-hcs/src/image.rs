// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The recipe's harness image on HCS, the pure half (release-readiness
//! harness image): the per-VM virtual-account SID, the image's security
//! descriptor, the lock's byte, the reconcile sweep's path filter and the
//! error type. Compiles on every platform so these are unit-tested on every
//! lane; the FFI that uses them is `virtual_disk.rs` (Windows only).
//!
//! The host creates, checks, locks, grants and attaches the VHDX and nothing
//! else: no code here reads or interprets the guest filesystem inside it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use proxenos_types::Guid;

use crate::service::guid_to_fields;

/// The SID prefix every Hyper-V per-VM worker virtual account carries
/// (`NT VIRTUAL MACHINE\<VM GUID>`).
const VM_ACCOUNT_SID_PREFIX: &str = "S-1-5-83-1-";

/// The byte the image lock covers: far past any VHDX's end, so the worker
/// (which never byte-range-locks) never meets it, and an exclusive lock on it
/// is a pure "one proxd holds this image" token (the 2026-10-20 measurement,
/// H4).
pub const IMAGE_LOCK_OFFSET: u64 = 0x7FFF_FFFF_FFFF_FFFE;

/// The SID of the VM's worker virtual account, `S-1-5-83-1-<d0>-<d1>-<d2>-<d3>`:
/// the compute-system GUID's in-memory (Windows `GUID`) bytes read as four
/// little-endian DWORDs. This is the principal the worker opens attachments
/// as, so the per-VM write ACE names exactly one VM.
pub fn vm_account_sid(vm_id: &Guid) -> String {
    let (data1, data2, data3, data4) = guid_to_fields(*vm_id);
    let d1 = u32::from(data2) | (u32::from(data3) << 16);
    let d2 = u32::from_le_bytes([data4[0], data4[1], data4[2], data4[3]]);
    let d3 = u32::from_le_bytes([data4[4], data4[5], data4[6], data4[7]]);
    format!("{VM_ACCOUNT_SID_PREFIX}{data1}-{d1}-{d2}-{d3}")
}

/// Whether `sid` names a per-VM worker virtual account (any VM): the
/// reconcile sweep removes exactly these ACEs, and nothing else.
pub fn is_vm_account_sid(sid: &str) -> bool {
    sid.strip_prefix(VM_ACCOUNT_SID_PREFIX).is_some_and(|rest| {
        let parts: Vec<&str> = rest.split('-').collect();
        parts.len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    })
}

/// The image's security descriptor at create: owned by `owner_sid`, a
/// PROTECTED DACL (no inherited ACE, so an operator's inheritable
/// `Virtual Machines` grant on a parent can never reach it), full access for
/// the owner only, plus READ_CONTROL alone for LocalSystem so the helper can
/// read the owner for its own check (M5) — it reads no data.
pub fn image_sddl(owner_sid: &str) -> String {
    format!("O:{owner_sid}D:P(A;;FA;;;{owner_sid})(A;;RC;;;SY)")
}

/// The files the reconcile sweep may touch: `<collection>\<uuid>\<image_file>`
/// for each direct child of the collection whose name is a UUID and which is
/// a plain directory (not a reparse point). Never recursive, never inside the
/// payload `harness\` folder. `entries` is `(name, is_plain_dir)` per child.
pub fn image_sweep_candidates(
    collection: &Path,
    image_file: &str,
    entries: impl IntoIterator<Item = (OsString, bool)>,
) -> Vec<PathBuf> {
    entries
        .into_iter()
        .filter(|(name, is_plain_dir)| {
            *is_plain_dir
                && name
                    .to_str()
                    .is_some_and(|n| uuid_shaped(n) && n.parse::<Guid>().is_ok())
        })
        .map(|(name, _)| collection.join(name).join(image_file))
        .collect()
}

/// The hyphenated 8-4-4-4-12 form only (a recipe folder's name is the
/// recipe id's `Display`), so a braced or simple spelling is never adopted.
fn uuid_shaped(name: &str) -> bool {
    name.len() == 36
        && name.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// A harness-image operation's failure, typed for the backend's refusal.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    /// Another holder has the image's lock: another sandbox on this proxd,
    /// or another proxd.
    #[error("the harness image is in use by another sandbox or another proxd")]
    InUse,
    /// The file at the image name is not one this daemon may adopt.
    #[error("it {0}")]
    NotAdoptable(String),
    /// An OS call failed.
    #[error("{context}: {source}")]
    Io {
        /// The call, for the message.
        context: &'static str,
        /// The OS error.
        #[source]
        source: std::io::Error,
    },
}

impl ImageError {
    /// The image name holds nothing (the caller creates it).
    pub fn is_not_found(&self) -> bool {
        matches!(self, Self::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    /// Hand-computed: Data1 `0x01234567`; `0xcdef << 16 | 0x89ab`; Data4
    /// `01 23 45 67 | 89 ab cd ef` read little-endian.
    #[test]
    fn vm_account_sid_reads_the_in_memory_guid_as_four_dwords() {
        let g = Guid::from_str("01234567-89ab-cdef-0123-456789abcdef").unwrap();
        assert_eq!(
            vm_account_sid(&g),
            "S-1-5-83-1-19088743-3455027627-1732584193-4023233417"
        );
        assert!(is_vm_account_sid(&vm_account_sid(&g)));
    }

    #[test]
    fn only_per_vm_accounts_match_the_sweep_predicate() {
        assert!(is_vm_account_sid("S-1-5-83-1-1-2-3-4"));
        for other in [
            "S-1-5-83-0",               // the Virtual Machines group
            "S-1-5-83-1-1-2-3",         // too few sub-authorities
            "S-1-5-83-1-1-2-3-4-5",     // too many
            "S-1-5-83-1-1-2-3-x",       // not a number
            "S-1-5-21-1-2-3-1001",      // a user
            "S-1-5-18",                 // LocalSystem
            "S-1-5-83-10-1-2-3-4",      // a prefix look-alike
            "s-1-5-83-1-1-2-3-4-extra", // case and junk
        ] {
            assert!(!is_vm_account_sid(other), "{other}");
        }
    }

    #[test]
    fn the_image_descriptor_is_owner_only_and_protected() {
        assert_eq!(
            image_sddl("S-1-5-21-1-2-3-1001"),
            "O:S-1-5-21-1-2-3-1001D:P(A;;FA;;;S-1-5-21-1-2-3-1001)(A;;RC;;;SY)"
        );
    }

    /// F-6: only `<collection>\<uuid>\<image file>` for a plain directory
    /// named by a hyphenated UUID; nothing else in the collection.
    #[test]
    fn the_sweep_touches_only_exact_image_paths() {
        let c = Path::new(r"C:\Users\u\AppData\Local\proxenos-recipes");
        let id = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
        let got = image_sweep_candidates(
            c,
            "harness_image.vhdx",
            [
                (OsString::from(id), true),
                // A reparse point (junction or symlink) under a UUID name.
                (
                    OsString::from("11111111-2222-4333-8444-555555555555"),
                    false,
                ),
                (OsString::from("harness"), true),
                (OsString::from("not-a-uuid"), true),
                (
                    OsString::from("{6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b}"),
                    true,
                ),
                (OsString::from("6f2a1c3e9b4d4e8f8a1b2c3d4e5f6a7b"), true),
                (
                    OsString::from("6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.bak"),
                    true,
                ),
            ],
        );
        assert_eq!(got, vec![c.join(id).join("harness_image.vhdx")]);
    }
}
