// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Which member list a re-join on the installed root ends with, decided before
//! anything is changed. The installed list is the one the daemon would start with:
//! the newer of `snapshot.bin` and the list that proxd kept.
//!
//! - An older list than the installed one refuses: it would undo a removal.
//! - Where the join's settings file is there, only the installed list itself is
//!   taken, to repair the settings. A newer one would leave settings checked
//!   against another list, so the person leaves, then joins.

use anyhow::{Result, bail};
use proxenos_mesh_cert::{SignedSnapshot, VerifierPolicy, verify_snapshot_root_signature};

use super::install::verify_under;

/// What the re-join does with the list it was given.
#[derive(Debug, PartialEq, Eq)]
pub enum Selected {
    /// It is the installed one: no list is written.
    Keep,
    Install,
}

/// The lists on the machine, as read in custody: `None` only for an absent file.
pub struct Installed<'a> {
    pub file: Option<&'a [u8]>,
    pub kept: Option<&'a [u8]>,
    /// Whether the join's settings file is there.
    pub settings: bool,
}

/// `candidate` has been verified under `root` and `policy`, and names this machine.
pub fn select(
    installed: &Installed<'_>,
    candidate: &[u8],
    root: &[u8],
    now_unix: u64,
    policy: VerifierPolicy,
) -> Result<Selected> {
    const LEAVE_FIRST: &str = "Nothing was installed or removed. Keep the daemon stopped, run \
                               `proxd leave`, then join again";
    for (what, list) in [
        ("installed member list (snapshot.bin)", installed.file),
        (
            "member list that proxd kept (snapshot.kept.bin)",
            installed.kept,
        ),
    ] {
        if let Some(list) = list
            && let Err(e) = epoch(list, root)
        {
            bail!("the {what} does not verify under this mesh's root key ({e}). {LEAVE_FIRST}");
        }
    }
    if installed.settings && installed.file.is_none() {
        bail!(
            "this machine has the settings of an earlier join, but its member list \
             (snapshot.bin) is gone. {LEAVE_FIRST}"
        );
    }
    let Some((current, current_epoch)) =
        proxenos_mesh::start_list(installed.file, installed.kept, root)
    else {
        return Ok(Selected::Install);
    };
    if let Err(e) = verify_under(current, root, now_unix, policy) {
        bail!("the member list on this machine cannot be used ({e}). {LEAVE_FIRST}");
    }
    if candidate == current {
        // Settings are never written beside an absent `snapshot.bin`: the next
        // repair would refuse them.
        return Ok(if installed.file.is_none() {
            Selected::Install
        } else {
            Selected::Keep
        });
    }
    match epoch(candidate, root)?.cmp(&current_epoch) {
        std::cmp::Ordering::Less => bail!(
            "the member list given is older than the one on this machine. Nothing was installed \
             or removed. Export the current one from the phone, then join again"
        ),
        std::cmp::Ordering::Equal => bail!(
            "the member list given has the same number as the one on this machine, but not the \
             same content. Nothing was installed or removed. Export the current one from the \
             phone, then join again"
        ),
        std::cmp::Ordering::Greater if installed.settings => bail!(
            "the member list given is newer than the one on this machine, and this machine has \
             the settings of an earlier join, which were checked against the older one. \
             {LEAVE_FIRST}"
        ),
        std::cmp::Ordering::Greater => Ok(Selected::Install),
    }
}

/// The epoch of a list that `root` signed.
fn epoch(list: &[u8], root: &[u8]) -> Result<u64, proxenos_mesh_cert::CertError> {
    let list = <SignedSnapshot as prost::Message>::decode(list)
        .map_err(|_| proxenos_mesh_cert::CertError::BadPayload)?;
    Ok(verify_snapshot_root_signature(&list, root)?.epoch)
}

#[cfg(test)]
#[path = "rejoin_tests.rs"]
mod tests;
