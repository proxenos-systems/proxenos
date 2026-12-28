// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The grant set a seat keeps of its own:
//! `<state_dir>/mesh/grant-set.kept.bin`, the newest set it installed, byte
//! for byte, beside the kept member list and written by the same writer
//! ([`crate::kept_list`]). The file at `[grants] set_path` is the operator's
//! and proxd never writes it. The installed set's number lives in memory, so
//! this file is what a start knows of the sets installed before it.
//!
//! The start reads the file here; what the start then makes of it and of the
//! operator's file is the poller's (`install.rs`).

use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use prost::Message as _;
use proxenos_mesh::keryx::SetToGive;
use proxenos_mesh_cert::{GrantSet, GrantSetRootSignature, grant_set_root_signature};
use tokio::sync::watch;

use crate::kept_list::{RETRY, write_installs, write_kept};

/// The kept file and the name it is written through, under the mesh folder.
pub const KEPT_SET_FILE: &str = "grant-set.kept.bin";
pub const KEPT_SET_TEMP: &str = "grant-set.kept.bin.tmp";

/// An installed set that waits to be written, with its number.
#[derive(Clone)]
struct Waiting {
    seq: u64,
    bytes: Vec<u8>,
}

impl AsRef<[u8]> for Waiting {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

/// What the seat's state says of its grant set beside the set in force
/// ([`crate::keryx`]): which set the kept file holds, and which one waits or was
/// refused. Unlike a [`SetKeeper`] it does not keep the writer from ending.
#[derive(Clone, Default)]
pub(crate) struct SetRecord(Arc<Mutex<Recorded>>);

#[derive(Default)]
struct Recorded {
    /// The payload hash of the set in the kept file.
    saved: Option<[u8; 32]>,
    held_back: Option<HeldBack>,
    /// The newest set that was installed in this run, as it can be given to other seats.
    in_force: Option<SetToGive>,
}

/// The newest set the pinned root signed for this seat, while it is not in force.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeldBack {
    pub(crate) seq: u64,
    pub(crate) payload_sha256: [u8; 32],
    /// Why the gate refused it; `None` while it was not judged.
    pub(crate) refused: Option<&'static str>,
}

impl SetRecord {
    fn lock(&self) -> MutexGuard<'_, Recorded> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The kept file holds the set with this payload hash.
    pub(crate) fn set_saved(&self, payload_sha256: Option<[u8; 32]>) {
        self.lock().saved = payload_sha256;
    }

    pub(crate) fn is_saved(&self, payload_sha256: [u8; 32]) -> bool {
        self.lock().saved == Some(payload_sha256)
    }

    pub(crate) fn hold_back(&self, set: Option<HeldBack>) {
        self.lock().held_back = set;
    }

    /// `set` was installed. Of two installs close together the older one may be told
    /// last, and changes nothing then.
    pub(crate) fn set_in_force(&self, set: SetToGive) {
        let mut recorded = self.lock();
        if recorded
            .in_force
            .as_ref()
            .is_none_or(|last| last.seq < set.seq)
        {
            recorded.in_force = Some(set);
        }
    }

    pub(crate) fn in_force(&self) -> Option<SetToGive> {
        self.lock().in_force.clone()
    }

    pub(crate) fn held_back(&self) -> Option<HeldBack> {
        self.lock().held_back.clone()
    }
}

/// Where the install gate leaves a set it installed, to be saved.
#[derive(Clone)]
pub(crate) struct SetKeeper {
    installs: watch::Sender<Option<Waiting>>,
    record: SetRecord,
}

impl SetKeeper {
    /// A keeper nobody writes for: what it is given is dropped.
    #[cfg(test)]
    pub(crate) fn unwritten() -> Self {
        Self {
            installs: watch::channel(None).0,
            record: SetRecord::default(),
        }
    }

    pub(crate) fn record(&self) -> &SetRecord {
        &self.record
    }

    /// Have `bytes`, the set installed at `seq`, saved. Only a higher number
    /// than the one last left here is taken, so of two installs close
    /// together the older one cannot be what the file ends with.
    pub(crate) fn keep(&self, seq: u64, bytes: &[u8]) {
        self.installs.send_if_modified(|waiting| {
            if waiting.as_ref().is_some_and(|w| w.seq >= seq) {
                return false;
            }
            *waiting = Some(Waiting {
                seq,
                bytes: bytes.to_vec(),
            });
            true
        });
    }
}

/// The keeper for the install gate, and the one writer of the kept set in
/// `mesh_dir`; the caller spawns the writer. It ends when the last keeper is
/// dropped, never on the shutdown signal, and then tries a set that still
/// waits a few more times.
pub(crate) fn keep_grant_set(
    mesh_dir: &Path,
) -> (SetKeeper, impl Future<Output = ()> + Send + use<>) {
    let (installs, installed) = watch::channel(None);
    let record = SetRecord::default();
    let saved = record.clone();
    let writer = write_installs(
        mesh_dir.join(KEPT_SET_FILE),
        installed,
        RETRY,
        move |to, set| {
            write_kept(to, KEPT_SET_TEMP, set)?;
            saved.set_saved(root_signature(set).ok().map(|signed| signed.payload_sha256));
            Ok(())
        },
        set_not_saved,
    );
    (SetKeeper { installs, record }, writer)
}

/// What the writer says of a grant set it could not save: while proxd runs,
/// and with `stopping` after its last try.
fn set_not_saved(path: &Path, error: &std::io::Error, stopping: bool) {
    if stopping {
        tracing::warn!(
            target: "grants",
            path = %path.display(),
            error = %error,
            "proxd stops and the installed grant set was not saved: the next start may use \
             an older one"
        );
    } else {
        tracing::warn!(
            target: "grants",
            path = %path.display(),
            error = %error,
            "the installed grant set was not saved; it is in use, and saving it is tried again"
        );
    }
}

/// What a set's signature says under the key that the set names, or a word for why it
/// says nothing.
pub(super) fn root_signature(bytes: &[u8]) -> Result<GrantSetRootSignature, &'static str> {
    let set = GrantSet::decode(bytes).map_err(|_| "decode")?;
    grant_set_root_signature(&set).map_err(|e| e.reason())
}

/// The kept set as the start read it: its bytes, and what its signature says
/// under the key it names. Whether that key is this seat's root, and whether
/// the set is for this seat, is judged when both are known.
#[derive(Debug)]
pub(crate) struct KeptSet {
    pub(crate) bytes: Vec<u8>,
    pub(crate) signed: GrantSetRootSignature,
}

/// The kept set's boot read, beside the operator's file's and before any task
/// starts. No kept set is the state of a seat that has installed none. One
/// that cannot be read refuses the start, as the other trust files do. One
/// that is read and whose signature does not verify under the key it names
/// (cut short, changed anywhere, or of a format this build does not know)
/// refuses the start too and names the remedy: skipped quietly, the start
/// would be on the operator's file alone, and an older set there would put a
/// grant back in force that a newer set had left out. The member list
/// ignores such a file of its own; this differs on purpose.
pub(crate) async fn read_kept_grant_set(
    mesh_dir: &Path,
    set_path: &Path,
) -> anyhow::Result<Option<KeptSet>> {
    let path = mesh_dir.join(KEPT_SET_FILE);
    kept_set_verdict(
        &path,
        set_path,
        proxenos_ipc::read_trusted_file_and_dir_at_boot(&path).await,
    )
}

/// [`read_kept_grant_set`]'s judgment, platform-neutral so its table runs on
/// every lane.
fn kept_set_verdict(
    path: &Path,
    set_path: &Path,
    read: std::io::Result<Vec<u8>>,
) -> anyhow::Result<Option<KeptSet>> {
    let bytes = match read {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(anyhow::Error::new(e).context(format!(
                "read proxd's own copy of the grant set at {} (do not remove it: without it \
                 this start cannot tell which grant set is the newest)",
                path.display()
            )));
        }
    };
    match root_signature(&bytes) {
        Ok(signed) => Ok(Some(KeptSet { bytes, signed })),
        Err(reason) => anyhow::bail!(
            "proxd's own copy of the grant set at {} is damaged, or was written by a newer \
             proxd ({reason}), so this start cannot tell which grant set is the newest. If this \
             machine ran a newer proxd before, start that one again. Otherwise, in this order: \
             put the newest grant set that the root signed for this seat at {}, remove {}, and \
             start proxd again. Without its copy proxd installs the set it finds there, an \
             older one too: if you are not sure which is the newest, sign a new one first",
            path.display(),
            set_path.display(),
            path.display()
        ),
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
