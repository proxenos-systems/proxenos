// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the helper does with the connected user's own rights (owed
//! release-readiness/t6/03). It is LocalSystem and may open what that user may not,
//! so it opens the folders of a start, and the files that a VM boots from, as that
//! user first. Windows then serves the folders with the same rights.

use std::fs::File;
use std::io;
use std::os::windows::io::AsHandle as _;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use proxenos_hcs::{ComputeSystem, UserToken, UserTokenError};
use proxenos_ipc::{PeerInfo, PipeClientProcess};
use proxenos_proto::hcs_helper::SharedFolder;

/// How long adding all the folders of one start may take together.
const SHARES_TIMEOUT: Duration = Duration::from_secs(30);

/// The client of one connection. Its process may be missing, and only what needs the
/// user's rights then refuses: a stop does not.
pub(crate) struct Client {
    pub(crate) peer: PeerInfo,
    process: io::Result<PipeClientProcess>,
    /// A test's stand-in for a path that does not answer: the opens wait for it.
    #[cfg(test)]
    pub(crate) hold_opens: Option<std::sync::Mutex<std::sync::mpsc::Receiver<()>>>,
}

impl Client {
    pub(crate) fn new(peer: PeerInfo, process: io::Result<PipeClientProcess>) -> Self {
        Self {
            peer,
            process,
            #[cfg(test)]
            hold_opens: None,
        }
    }

    /// Reads the token, and so runs where the paths are opened: on a blocking thread.
    fn user_token(&self) -> Result<UserToken, UserTokenError> {
        #[cfg(test)]
        if let Some(hold) = &self.hold_opens {
            let _ = hold.lock().unwrap().recv_timeout(Duration::from_secs(5));
        }
        let process = self.process.as_ref().map_err(|e| UserTokenError::Io {
            context: "open the process on the pipe",
            source: io::Error::new(e.kind(), e.to_string()),
        })?;
        let user = self.peer.sid.as_deref().unwrap_or_default();
        UserToken::of_process(process.as_handle(), user)
    }

    /// Open the files that a VM boots from as the user, and refuse one that they may not
    /// read. LocalSystem may read each, so there is nothing to check for it.
    ///
    /// The path has to be the file's own: Windows opens it again, with rights of its
    /// own, and a link on the way, or a drive letter that only the user's logon session
    /// knows, could lead it to another file. With no link in the path, a file that is
    /// held open keeps its place: neither it nor a folder above it can be moved. So the
    /// caller holds the files until Windows has opened them.
    pub(crate) fn open_boot_files(&self, files: &[String]) -> anyhow::Result<Vec<File>> {
        let token = match self.user_token() {
            Ok(token) => token,
            Err(UserTokenError::LocalSystem) => return Ok(Vec::new()),
            Err(e) => {
                return Err(e).context("the rights of the client's process cannot be checked");
            }
        };
        files
            .iter()
            .map(|path| open_in_place(&token, path))
            .collect()
    }

    /// Open every folder of a start as the user. All are open before the VM starts, or
    /// it does not start. `None`: the start shares nothing, and asks nothing of the
    /// client.
    pub(crate) fn open_shares(
        &self,
        shares: Vec<SharedFolder>,
    ) -> anyhow::Result<Option<OpenShares>> {
        if shares.is_empty() {
            return Ok(None);
        }
        let token = self.user_token().map_err(|e| {
            anyhow::anyhow!("cannot share folders with the sandbox for proxd's process: {e}")
        })?;
        let shares = shares
            .into_iter()
            .map(|share| {
                let path = share.host_path;
                let read_only = share.read_only.with_context(|| {
                    format!("cannot share {path} with the sandbox: writable or not was not said")
                })?;
                let folder = token.open_folder(Path::new(&path)).map_err(|e| {
                    anyhow::anyhow!("cannot share {path} with the sandbox: {}", why(&e))
                })?;
                Ok(OpenShare {
                    name: share.name,
                    path,
                    read_only,
                    _folder: folder,
                })
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Some(OpenShares { token, shares }))
    }
}

/// Open `path` as the user, if it is the file's own path (see
/// [`Client::open_boot_files`]).
fn open_in_place(token: &UserToken, path: &str) -> anyhow::Result<File> {
    let file = token
        .open_file(Path::new(path))
        .map_err(|e| anyhow::anyhow!("refusing a VM that boots from {path}: {}", why(&e)))?;
    let own =
        proxenos_ipc::opened_path(&file).with_context(|| format!("find where {path} lies"))?;
    let own = proxenos_ipc::without_verbatim_drive_prefix(&own);
    let given = proxenos_ipc::without_verbatim_drive_prefix(Path::new(path));
    // Windows gives the name as it is on the disk. proxd sends that name; one from before
    // owed release-readiness/t6/03 sent the path as it stood, perhaps in another case.
    anyhow::ensure!(
        own.as_os_str().eq_ignore_ascii_case(given.as_os_str()),
        "refusing a VM that boots from {path}: that leads to {}",
        own.display()
    );
    Ok(file)
}

/// Windows' reason, in the user's words where it is the usual one.
fn why(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "your Windows account may not open it".to_owned(),
        _ => error.to_string(),
    }
}

struct OpenShare {
    name: String,
    path: String,
    read_only: bool,
    /// Held until Windows has answered for all, so that the folder is not moved away in
    /// between, and no longer: a user may move their own folder while a sandbox runs. A
    /// link on the way to it is not held. What the guest can reach, the token decides.
    _folder: File,
}

/// The folders of one start, each held open, and the rights they are served with.
pub(crate) struct OpenShares {
    token: UserToken,
    shares: Vec<OpenShare>,
}

impl OpenShares {
    /// Add every folder to the running compute system. An error leaves some added; the
    /// guest has not been told of any, and the daemon ends the VM.
    pub(crate) fn add_to(&self, system: &ComputeSystem) -> anyhow::Result<u32> {
        let deadline = Instant::now() + SHARES_TIMEOUT;
        for share in &self.shares {
            let left = deadline.saturating_duration_since(Instant::now());
            system
                .add_plan9_share(&share.name, &share.path, share.read_only, &self.token, left)
                .with_context(|| format!("cannot share {} with the sandbox", share.path))?;
        }
        u32::try_from(self.shares.len()).context("the number of shares")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// This test's own process at the other end of a pipe, as the accept hands it
    /// out. Both ends close again; the process stays held.
    async fn this_client() -> Client {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            r"\\.\pipe\proxenos-hcs-helper-test-shares-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let listener = proxenos_ipc::Listener::bind_pipe(name.clone()).expect("bind");
        let (accepted, _client) = tokio::join!(
            listener.accept_with_client_process(),
            proxenos_ipc::Connection::connect_pipe(&name)
        );
        let (peer, _conn, process) = accepted.expect("accept");
        Client::new(peer, process)
    }

    /// Take the inherited entries of `path` away and name `sid` in it, with full rights
    /// and `passed_on` to what is below.
    fn icacls(path: &Path, sid: &str, passed_on: &str) {
        let done = Command::new("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r"])
            .arg(format!("*{sid}:{passed_on}F"))
            .output()
            .expect("INSTRUMENT: icacls runs");
        assert!(done.status.success(), "INSTRUMENT: icacls {done:?}");
    }

    /// Name `sid` in the access list of `path`, and nobody else: read back.
    fn only_for(path: &Path, sid: &str, passed_on: &str) {
        use proxenos_ipc::DaclEntry;

        icacls(path, sid, passed_on);
        let read = proxenos_ipc::read_object_security(path).expect("INSTRUMENT: read");
        let entries = read.security().dacl.as_deref();
        assert!(
            matches!(entries, Some([DaclEntry::Allow { sid: named, .. }]) if named == sid),
            "INSTRUMENT: not {sid} alone: {entries:?}"
        );
    }

    const PASSED_ON: &str = "(OI)(CI)";

    fn the_user() -> String {
        proxenos_ipc::current_process_user_sid().expect("INSTRUMENT: the user")
    }

    /// A folder whose access list names `sid` alone, removed at the end with the one above
    /// it. That one passes the user's entry down, so that a new folder in it has only
    /// inherited entries. Straight in the temp folder it can have entries of its own for
    /// its maker, which stay when the inherited ones are taken away.
    struct Folder(PathBuf);

    impl Folder {
        fn only_for(sid: &str) -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let above = std::env::temp_dir().join(format!(
                "proxenos-helper-share-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&above).expect("INSTRUMENT: create");
            icacls(&above, &the_user(), PASSED_ON);
            let path = above.join("folder");
            std::fs::create_dir(&path).expect("INSTRUMENT: create");
            std::fs::write(path.join("file"), b"x").expect("INSTRUMENT: write");
            only_for(&path, sid, PASSED_ON);
            Self(path)
        }

        fn own() -> Self {
            Self::only_for(&the_user())
        }

        fn share(&self, read_only: Option<bool>) -> SharedFolder {
            SharedFolder {
                name: "proxenos_mount_0".into(),
                host_path: self.0.to_str().expect("utf-8").into(),
                read_only,
            }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            // The owner may always give the folder its inherited list back.
            let _ = Command::new("icacls").arg(&self.0).arg("/reset").output();
            let _ = std::fs::remove_dir_all(self.0.parent().expect("the one above"));
        }
    }

    const LOCAL_SYSTEM: &str = "S-1-5-18";
    /// winerror.h
    const ERROR_UNTRUSTED_MOUNT_POINT: i32 = 448;

    fn refusal<T>(result: anyhow::Result<T>) -> String {
        match result {
            Ok(_) => panic!("not refused"),
            Err(e) => format!("{e:#}"),
        }
    }

    /// One folder that the user may not open refuses the whole start, in words the
    /// user can act on. The user's own folders open, and are held.
    #[tokio::test]
    async fn a_start_with_a_folder_closed_to_the_user_is_refused() {
        let client = this_client().await;
        let own = Folder::own();
        let closed = Folder::only_for(LOCAL_SYSTEM);
        let error =
            refusal(client.open_shares(vec![own.share(Some(false)), closed.share(Some(true))]));
        assert_eq!(
            error,
            format!(
                "cannot share {} with the sandbox: your Windows account may not open it",
                closed.0.display()
            )
        );

        let open = client
            .open_shares(vec![own.share(Some(false)), own.share(Some(true))])
            .expect("the user's own")
            .expect("two shares");
        assert_eq!(open.shares.len(), 2);
        assert!(!open.shares[0].read_only && open.shares[1].read_only);
        let moved = own.0.with_extension("moved");
        std::fs::rename(&own.0, &moved).expect_err("held while the shares are open");
        drop(open);
        std::fs::rename(&own.0, &moved).expect("let go");
        std::fs::rename(&moved, &own.0).expect("INSTRUMENT: back for the clean-up");
    }

    #[tokio::test]
    async fn a_share_that_does_not_say_whether_it_is_writable_is_refused() {
        let own = Folder::own();
        let error = refusal(this_client().await.open_shares(vec![own.share(None)]));
        assert!(error.contains("writable or not was not said"), "{error}");
    }

    /// Without the client's process a start with shares and a create are refused; a
    /// start without shares asks nothing of it.
    #[tokio::test]
    async fn a_missing_client_process_refuses_only_what_needs_the_users_rights() {
        let own = Folder::own();
        let client = Client::new(this_client().await.peer, Err(io::Error::other("gone")));
        let error = refusal(client.open_shares(vec![own.share(Some(false))]));
        assert!(
            error.contains("open the process on the pipe: gone"),
            "{error}"
        );
        refusal(client.open_boot_files(&[]));
        assert!(client.open_shares(Vec::new()).expect("no shares").is_none());
    }

    /// The file in `folder`, by its own path: a CI runner's temp folder has a short name.
    fn file_in(folder: &Path) -> String {
        let own = std::fs::canonicalize(folder.join("file")).expect("INSTRUMENT: its path");
        let own = proxenos_ipc::without_verbatim_drive_prefix(&own);
        own.to_str().expect("utf-8").to_owned()
    }

    #[tokio::test]
    async fn a_boot_file_closed_to_the_user_is_refused() {
        let client = this_client().await;
        let (own, closed) = (Folder::own(), Folder::own());
        let (open, shut) = (file_in(&own.0), file_in(&closed.0));
        only_for(Path::new(&shut), LOCAL_SYSTEM, "");
        client
            .open_boot_files(std::slice::from_ref(&open))
            .expect("the user's own");
        let error = refusal(client.open_boot_files(&[open, shut.clone()]));
        assert_eq!(
            error,
            format!("refusing a VM that boots from {shut}: your Windows account may not open it")
        );
    }

    /// Windows opens a boot file again, by its path and with its own rights. So the path
    /// must be the file's own: another spelling of it, or one through a junction, is
    /// refused, and the same file by its own path is not, in another case too.
    #[tokio::test]
    async fn a_boot_file_by_another_path_than_its_own_is_refused() {
        let client = this_client().await;
        let folder = Folder::own();
        let own = file_in(&folder.0);
        client
            .open_boot_files(&[own.clone(), own.to_ascii_uppercase(), format!(r"\\?\{own}")])
            .expect("the file's own path");

        let junction = Junction::to(&folder.0);
        let junction = junction.0.join("file").to_str().expect("utf-8").to_owned();
        for other in [format!(r"\\.\{own}"), junction] {
            let error = refusal(client.open_boot_files(std::slice::from_ref(&other)));
            // Windows can forbid a process to follow a junction that a user made (seen
            // in one started over SSH). Then the open itself is refused.
            let why = match std::fs::metadata(&other) {
                Err(e) if e.raw_os_error() == Some(ERROR_UNTRUSTED_MOUNT_POINT) => e.to_string(),
                there => {
                    assert!(there.is_ok(), "INSTRUMENT: {other} leads there");
                    format!("that leads to {own}")
                }
            };
            assert_eq!(
                error,
                format!("refusing a VM that boots from {other}: {why}")
            );
        }
    }

    /// While a boot file is held, its path cannot be made to lead elsewhere: the file
    /// cannot be replaced, and no folder above it can be moved, or emptied for a
    /// junction in its place.
    #[tokio::test]
    async fn a_held_boot_file_keeps_its_place() {
        let client = this_client().await;
        let folder = Folder::own();
        let own = file_in(&folder.0);
        let other = folder.0.join("other");
        std::fs::write(&other, b"y").expect("INSTRUMENT: write");
        let moved = folder.0.with_extension("moved");

        let held = client
            .open_boot_files(std::slice::from_ref(&own))
            .expect("the user's own");
        std::fs::rename(&other, &own).expect_err("the file is replaced");
        std::fs::remove_file(&own).expect_err("the file is removed");
        std::fs::rename(&folder.0, &moved).expect_err("the folder is moved");
        std::fs::remove_dir_all(&folder.0).expect_err("the folder is emptied");
        assert!(Path::new(&own).is_file());

        drop(held);
        std::fs::rename(&folder.0, &moved).expect("let go");
        std::fs::rename(&moved, &folder.0).expect("INSTRUMENT: back for the clean-up");
    }

    /// A second path to a folder, as a junction. No admin rights are needed.
    struct Junction(PathBuf);

    impl Junction {
        fn to(target: &Path) -> Self {
            let link = target.with_extension("junction");
            let done = Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .args([&link, target])
                .output()
                .expect("INSTRUMENT: mklink runs");
            assert!(done.status.success(), "INSTRUMENT: mklink {done:?}");
            Self(link)
        }
    }

    impl Drop for Junction {
        fn drop(&mut self) {
            // Removes the junction, not what it leads to.
            let _ = std::fs::remove_dir(&self.0);
        }
    }
}
