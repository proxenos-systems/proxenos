// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The member list a seat keeps of its own (release-readiness t13/215):
//! `<state_dir>/mesh/snapshot.kept.bin`, the newest list it installed, byte
//! for byte. `snapshot.bin` is the operator's and proxd never writes it, so
//! without this file a list that came over the mesh is gone at a restart.
//!
//! The daemon writes; the supervisor reads at start and only sends
//! ([`proxenos_mesh::KeptList`]), because the mesh crate is shared with the
//! standalone agora, which keeps nothing (ADR 0020).

use std::future::Future;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use prost::Message as _;
use proxenos_mesh::{KeptList, MeshConfig, SavedList};
use proxenos_mesh_cert::{SignedSnapshot, SnapshotHashes};
use tokio::sync::watch;

use crate::grants::{KEPT_SET_FILE, KEPT_SET_TEMP};

/// The kept file and the name it is written through, under the mesh folder.
pub const KEPT_LIST_FILE: &str = "snapshot.kept.bin";
pub const KEPT_LIST_TEMP: &str = "snapshot.kept.bin.tmp";

/// How long a list that could not be written waits for its next try.
pub(crate) const RETRY: Duration = Duration::from_secs(60);

/// The tries left to a list that is still not written when proxd stops, and
/// the pause before each: about a second, well inside the daemon's drain. A
/// scanner can hold the file for a moment on Windows, as at the boot read.
const LAST_TRIES: u32 = 10;
const LAST_PAUSE: Duration = Duration::from_millis(100);

/// Refuse a config `key` that names a file proxd writes here itself: a list
/// that comes over the mesh, or a grant set the seat installs, would replace
/// the operator's file.
///
/// The kept file need not be there yet, so the folder is compared resolved and
/// the name without letter case (one file on macOS and Windows; elsewhere a
/// name nobody needs). A link to the file counts once the file is there.
pub fn refuse_own_file(key: &str, named: &Path, mesh_dir: &Path) -> anyhow::Result<()> {
    let absolute = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let resolved = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let (named, mesh_dir) = (absolute(named), absolute(mesh_dir));
    let same_folder = named
        .parent()
        .is_some_and(|dir| resolved(dir) == resolved(&mesh_dir));
    for (own, what) in [
        (KEPT_LIST_FILE, "member list"),
        (KEPT_LIST_TEMP, "member list"),
        (KEPT_SET_FILE, "grant set"),
        (KEPT_SET_TEMP, "grant set"),
    ] {
        let same_name = named
            .file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(own));
        let own = mesh_dir.join(own);
        if (same_folder && same_name) || resolved(&named) == resolved(&own) {
            anyhow::bail!(
                "{key} names {}, which is proxd's own copy of the {what}: give {key} a \
                 file of its own",
                own.display()
            );
        }
    }
    Ok(())
}

/// Have the supervisor read and keep its member list in `mesh_dir`. The
/// returned task is the one writer; the caller spawns it. It ends when the
/// supervisor drops its sender, never on the shutdown signal: the supervisor
/// can still finish an install after that. With it, which list the kept file
/// holds, for what the seat says of its list ([`crate::keryx`]).
pub fn keep_member_list(
    cfg: &mut MeshConfig,
    mesh_dir: &Path,
) -> (SavedList, impl Future<Output = ()> + Send + use<>) {
    let (installs, installed) = watch::channel(None);
    let path = mesh_dir.join(KEPT_LIST_FILE);
    let saved = SavedList::default();
    cfg.kept_list = Some(KeptList {
        path: path.clone(),
        installs,
        saved: saved.clone(),
    });
    let written = saved.clone();
    let writer = write_installs(
        path,
        installed,
        RETRY,
        move |to, list| {
            write_kept(to, KEPT_LIST_TEMP, list)?;
            // It was installed, so the root's signature on it is good.
            let list = SignedSnapshot::decode(list).ok();
            written.set(list.map(|list| SnapshotHashes::payload_of(&list)));
            Ok(())
        },
        list_not_saved,
    );
    (saved, writer)
}

/// What [`write_installs`] says of a member list it could not save: while
/// proxd runs, and with `stopping` after its last try.
fn list_not_saved(path: &Path, error: &std::io::Error, stopping: bool) {
    if stopping {
        tracing::warn!(
            target: "mesh",
            path = %path.display(),
            error = %error,
            "proxd stops and the installed member list was not saved: the next start may use \
             an older one"
        );
    } else {
        tracing::warn!(
            target: "mesh",
            path = %path.display(),
            error = %error,
            "the installed member list was not saved; it is in use, and saving it is \
             tried again"
        );
    }
}

/// The one writer of a kept file: [`keep_member_list`]'s task, and the kept
/// grant set's (`grants::kept`). Its write is a seam: the tests make it fail.
/// `not_saved` says a failed write, once per cause.
pub(crate) async fn write_installs<T>(
    path: PathBuf,
    mut installed: watch::Receiver<Option<T>>,
    retry: Duration,
    write: impl Fn(&Path, &[u8]) -> std::io::Result<()> + Send + Sync + 'static,
    not_saved: fn(&Path, &std::io::Error, bool),
) where
    T: AsRef<[u8]> + Clone + Send + Sync + 'static,
{
    let write = Arc::new(write);
    let save = |list: T| {
        let (to, write) = (path.clone(), write.clone());
        async move {
            tokio::task::spawn_blocking(move || write(&to, list.as_ref()))
                .await
                .unwrap_or_else(|e| Err(std::io::Error::other(e)))
        }
    };
    let mut unsaved = false;
    let mut warned: Option<String> = None;
    loop {
        // A list sent just before the sender went is still answered `Ok`.
        let open = if unsaved {
            tokio::select! {
                sent = installed.changed() => sent.is_ok(),
                () = tokio::time::sleep(retry) => true,
            }
        } else {
            installed.changed().await.is_ok()
        };
        if !open {
            break;
        }
        let Some(list) = installed.borrow_and_update().clone() else {
            continue;
        };
        let written = save(list).await;
        unsaved = written.is_err();
        match written {
            Ok(()) => warned = None,
            // Once per cause; the install stands either way.
            Err(e) if warned.as_deref() != Some(&*e.to_string()) => {
                not_saved(&path, &e, false);
                warned = Some(e.to_string());
            }
            Err(_) => {}
        }
    }
    // The last sender is gone, so proxd is stopping: these tries are the last.
    let Some(list) = installed.borrow().clone().filter(|_| unsaved) else {
        return;
    };
    for left in (0..LAST_TRIES).rev() {
        tokio::time::sleep(LAST_PAUSE).await;
        match save(list.clone()).await {
            Ok(()) => return,
            Err(e) if left == 0 => not_saved(&path, &e, true),
            Err(_) => {}
        }
    }
}

/// Replace `path` with `list`, whole or not at all: a temporary file beside
/// it, named `temp`, closed to others from creation, synced, then renamed
/// over it.
pub(crate) fn write_kept(path: &Path, temp: &str, list: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("the kept file's path has no parent"))?;
    proxenos_mesh::create_mesh_dir(dir)?;
    let temp = dir.join(temp);
    // Left by a write that was cut off. Both creates below refuse a taken name.
    match std::fs::remove_file(&temp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    #[cfg(unix)]
    let mut file = {
        use std::os::unix::fs::OpenOptionsExt as _;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?
    };
    // The posture the start's trusted read admits, elevated or not (Astra
    // review A8-02).
    #[cfg(windows)]
    let mut file = proxenos_ipc::create_custody_file(&temp)?;
    file.write_all(list)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temp, path)?;
    // Windows has no directory handle to sync: its metadata is journaled.
    #[cfg(unix)]
    std::fs::File::open(dir)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
#[path = "kept_list_tests.rs"]
mod tests;
