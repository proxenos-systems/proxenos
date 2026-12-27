// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What the Virtualization framework is given for a shared folder.
//!
//! The framework takes a path and opens it itself, some time after proxd has
//! looked at it. So it gets the folder's number, `/.vol/<device>/<number>`, which
//! leads to that folder whatever stands at its path by then. That holds as long as
//! the volume stays mounted, and only on one that never gives a number to another
//! object; the volume is asked, and where it answers that it may, the framework gets
//! the path. Everything else that goes wrong is a refusal, never the path, since a
//! failure can be brought about from outside.
//!
//! Nothing here opens the folder.

use crate::error::SandboxError;
use crate::spec::Mount;
use proxenos_ipc::{SHARED_PATH_LIMIT, SHARED_PATH_PLACES, SharedPathError, resolve_shared_path};
use rustix::fs::{AtFlags, CWD, FileType, Stat, statat};
use rustix::io::Errno;
use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::Semaphore;

/// `AT_SYMLINK_NOFOLLOW_ANY` of `sys/fcntl.h`, which neither `libc` nor `rustix`
/// has: a link in an earlier part of the path is an error (`ELOOP`), and one at
/// its end is looked at itself.
const NOFOLLOW_ANY: AtFlags = AtFlags::from_bits_retain(0x0800);

/// A shared folder as the framework gets it. Made only by [`share_folders`], so
/// that no share reaches the framework by another way.
#[derive(Debug)]
pub(super) struct ShareFolder(PathBuf);

impl ShareFolder {
    pub(super) fn as_path(&self) -> &Path {
        &self.0
    }
}

/// What to give for one folder.
#[derive(Debug)]
enum Given {
    Number(PathBuf),
    /// The path as it is, and why.
    Path(&'static str),
}

/// The places of these looks, daemon-wide. Those at create have their own.
static LOOKING: Semaphore = Semaphore::const_new(SHARED_PATH_PLACES);

/// The folder of each `Bind`, in the order of `mounts`, or the refusal of the
/// first that is not given: a link in its path, no folder there, no answer.
pub(super) async fn share_folders(mounts: &[Mount]) -> Result<Vec<ShareFolder>, SandboxError> {
    let mut folders = Vec::new();
    for mount in mounts {
        if let Mount::Bind { host, .. } = mount {
            folders.push(share_folder(host, SHARED_PATH_LIMIT, given_for).await?);
        }
    }
    Ok(folders)
}

/// `look` at `host` off the async workers, for at most `limit`, the wait for a
/// place included. A look that is given up keeps its thread and its place until
/// the system answers.
async fn share_folder(
    host: &Path,
    limit: Duration,
    look: impl FnOnce(&Path) -> Result<Given, SharedPathError> + Send + 'static,
) -> Result<ShareFolder, SandboxError> {
    let looked_at = host.to_path_buf();
    let looking = async move {
        let place = LOOKING.acquire().await;
        tokio::task::spawn_blocking(move || {
            let _until_answered = place;
            look(&looked_at)
        })
        .await
    };
    let given = match tokio::time::timeout(limit, looking).await {
        Ok(looked) => looked.map_err(|e| SandboxError::Backend(format!("share look task: {e}")))?,
        Err(_) => Err(unreadable(
            host,
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("no answer within {} seconds", limit.as_secs()),
            ),
        )),
    };
    match given.map_err(|refusal| SandboxError::InvalidSpec(refusal.to_string()))? {
        Given::Number(number) => Ok(ShareFolder(number)),
        Given::Path(why) => {
            tracing::info!(
                host = %host.display(),
                why,
                "a shared folder is given to the framework by its path, not by its number"
            );
            Ok(ShareFolder(host.to_path_buf()))
        }
    }
}

/// The folder at `host` by its number, or why its path is given.
fn given_for(host: &Path) -> Result<Given, SharedPathError> {
    let seen = folder_at(host)?;
    given_by(host, seen, volume_formats(host))
}

/// [`given_for`] the folder `seen` at `host`, whose volume says `formats` of itself.
fn given_by(
    host: &Path,
    seen: (rustix::fs::Dev, u64),
    formats: io::Result<libc::vol_capabilities_attr_t>,
) -> Result<Given, SharedPathError> {
    let formats = formats.map_err(|e| unreadable(host, e))?;
    if !never_uses_a_number_again(&formats) {
        return Ok(Given::Path("its volume may use a number again"));
    }
    let number = PathBuf::from(format!("/.vol/{}/{}", seen.0, seen.1));
    match folder_at(&number) {
        Ok(there) if there == seen => Ok(Given::Number(number)),
        _ => Err(unreadable(
            host,
            io::Error::other("it changed during the look"),
        )),
    }
}

/// The device and number of the folder at `path`, without following a link.
fn folder_at(path: &Path) -> Result<(rustix::fs::Dev, u64), SharedPathError> {
    match statat(CWD, path, NOFOLLOW_ANY) {
        Ok(seen) if kind(&seen) == FileType::Directory => Ok((seen.st_dev, seen.st_ino)),
        Ok(seen) if kind(&seen) == FileType::Symlink => Err(link_in(path)),
        Err(Errno::LOOP) => Err(link_in(path)),
        Ok(_) => Err(unreadable(path, Errno::NOTDIR.into())),
        Err(e) => Err(unreadable(path, e.into())),
    }
}

fn kind(seen: &Stat) -> FileType {
    FileType::from_raw_mode(seen.st_mode)
}

/// The refusal of a link in `host`, from a second look, which names it.
fn link_in(host: &Path) -> SharedPathError {
    resolve_shared_path(host)
        .err()
        .unwrap_or_else(|| unreadable(host, Errno::LOOP.into()))
}

fn unreadable(host: &Path, source: io::Error) -> SharedPathError {
    SharedPathError::Unreadable {
        path: host.to_path_buf(),
        part: host.to_path_buf(),
        source,
    }
}

/// Whether a volume says that the number of an object is never given to another:
/// `sys/attr.h` says of `VOL_CAP_FMT_PATH_FROM_ID` that object ids are then
/// "persistent and not recycled". A bit counts only where `valid` has it too.
fn never_uses_a_number_again(formats: &libc::vol_capabilities_attr_t) -> bool {
    let format = libc::VOL_CAPABILITIES_FORMAT;
    formats.capabilities[format] & formats.valid[format] & libc::VOL_CAP_FMT_PATH_FROM_ID != 0
}

/// What the volume that holds `path` says of itself. A link in an earlier part of
/// `path` is an error; at its end it is the link's own volume that answers.
/// The manual page has this for a volume's root only. The kernel takes any path on
/// the volume (`getvolattrlist` in xnu's `vfs_attrlist.c`, on macOS 14, the oldest
/// that proxd runs on, too), and an error is a refusal, not the path.
fn volume_formats(path: &Path) -> io::Result<libc::vol_capabilities_attr_t> {
    /// The answer to a request for this one attribute.
    #[repr(C, packed(4))]
    struct Answer {
        length: u32,
        formats: libc::vol_capabilities_attr_t,
    }
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: both are plain C data, for which all zeroes is a value.
    let (mut asked, mut answer): (libc::attrlist, Answer) = unsafe { std::mem::zeroed() };
    asked.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
    asked.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_CAPABILITIES;
    // SAFETY: `path` ends with a NUL, `asked` is a whole attribute list, and the
    // call writes at most the size of `answer` into it.
    let done = unsafe {
        libc::getattrlist(
            path.as_ptr(),
            (&raw mut asked).cast(),
            (&raw mut answer).cast(),
            size_of::<Answer>(),
            libc::FSOPT_NOFOLLOW_ANY,
        )
    };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    if answer.length as usize != size_of::<Answer>() {
        return Err(io::Error::from(io::ErrorKind::InvalidData));
    }
    Ok(answer.formats)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary folder by its resolved path, as the create core hands one over.
    fn folder() -> (tempfile::TempDir, PathBuf) {
        let base = tempfile::tempdir().unwrap();
        let resolved = std::fs::canonicalize(base.path()).unwrap();
        (base, resolved)
    }

    /// A folder is given by its number. A link in its path is refused by name, at
    /// the end or above it, and so is what is no folder or cannot be looked at.
    #[test]
    fn a_folder_is_given_by_its_number_and_a_link_is_refused() {
        let (_base, at) = folder();
        std::fs::create_dir_all(at.join("folder/sub")).unwrap();
        std::fs::write(at.join("folder/marker"), "own").unwrap();
        std::fs::write(at.join("file"), "x").unwrap();
        std::os::unix::fs::symlink(at.join("folder"), at.join("link")).unwrap();

        let Ok(Given::Number(number)) = given_for(&at.join("folder")) else {
            panic!("not by its number: {:?}", given_for(&at.join("folder")));
        };
        assert!(number.starts_with("/.vol"), "{number:?}");
        assert_eq!(std::fs::read(number.join("marker")).unwrap(), b"own");

        for name in ["link", "link/", "link/sub"] {
            let refusal = given_for(&at.join(name)).unwrap_err().to_string();
            let leads_to = format!(
                "a link to \"{}\". Proxenos does not follow",
                at.join("folder").display()
            );
            assert!(refusal.contains(&leads_to), "{name}: {refusal}");
        }
        for (name, reason) in [
            ("file", "Not a directory"),
            ("file/sub", "Not a directory"),
            ("missing", "No such file or directory"),
            ("missing/sub", "No such file or directory"),
        ] {
            let refusal = given_for(&at.join(name)).unwrap_err().to_string();
            let says = format!("cannot be checked: {reason}");
            assert!(refusal.contains(&says), "{name}: {refusal}");
        }
        // The system's own link is one too: a resolved path has none.
        let refusal = given_for(Path::new("/tmp")).unwrap_err().to_string();
        assert!(refusal.contains("\"/tmp\""), "{refusal}");
    }

    /// What takes the folder's name afterwards is not what the number leads to.
    #[test]
    fn the_number_leads_to_the_folder_whatever_takes_its_name() {
        let (_base, at) = folder();
        for name in ["own", "beside"] {
            std::fs::create_dir(at.join(name)).unwrap();
            std::fs::write(at.join(name).join("marker"), name).unwrap();
        }
        let given = match given_for(&at.join("own")).unwrap() {
            Given::Number(number) => number,
            Given::Path(why) => panic!("not by its number: {why}"),
        };
        std::fs::rename(at.join("own"), at.join("moved")).unwrap();
        std::os::unix::fs::symlink(at.join("beside"), at.join("own")).unwrap();
        assert_eq!(std::fs::read(at.join("own/marker")).unwrap(), b"beside");
        assert_eq!(std::fs::read(given.join("marker")).unwrap(), b"own");

        std::fs::remove_dir_all(at.join("moved")).unwrap();
        assert!(!given.exists(), "a removed folder's number leads nowhere");
    }

    /// A folder whose volume may use a number again is given by its path. `/dev` is
    /// such a volume on every Mac.
    #[tokio::test]
    async fn a_folder_without_a_lasting_number_is_given_by_its_path() {
        let given = share_folder(Path::new("/dev"), SHARED_PATH_LIMIT, given_for);
        assert_eq!(given.await.unwrap().as_path(), Path::new("/dev"));
    }

    /// Each share gets its own folder, by its number, whatever stands between them.
    #[tokio::test]
    async fn each_bind_gets_its_own_folder_by_its_number() {
        let (_base, at) = folder();
        let mut mounts = vec![Mount::DaemonSocket];
        for name in ["one", "two"] {
            std::fs::create_dir(at.join(name)).unwrap();
            std::fs::write(at.join(name).join("marker"), name).unwrap();
            mounts.push(Mount::Bind {
                host: at.join(name),
                guest: Path::new("/").join(name),
                readonly: false,
            });
            mounts.push(Mount::Tmpfs {
                guest: "/scratch".into(),
                size_bytes: 1 << 20,
            });
        }
        let folders = share_folders(&mounts).await.unwrap();
        let read: Vec<_> = folders
            .iter()
            .map(|f| {
                assert!(f.as_path().starts_with("/.vol"), "{f:?}");
                std::fs::read_to_string(f.as_path().join("marker")).unwrap()
            })
            .collect();
        assert_eq!(read, ["one", "two"]);
    }

    /// What fails for the moment of a look is refused, never given by its path: the
    /// folder is gone, the way to it is closed, or its volume gives no answer. So is
    /// a number that leads to a folder of another device.
    #[test]
    fn a_folder_that_changes_during_the_look_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path, mode| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let (_base, at) = folder();
        let own = at.join("above/own");
        std::fs::create_dir_all(&own).unwrap();
        let seen = folder_at(&own).unwrap();
        let changed = "cannot be checked: it changed during the look";
        let refusal = |formats| given_by(&own, seen, formats).unwrap_err().to_string();

        let said = refusal(Err(Errno::NOENT.into()));
        assert!(said.contains("cannot be checked: No such file"), "{said}");

        // Root can look through a folder of mode 0000.
        if !rustix::process::geteuid().is_root() {
            mode(&at.join("above"), 0o000);
            let said = refusal(volume_formats(&at));
            mode(&at.join("above"), 0o755);
            assert!(said.contains(changed), "closed: {said}");
        }
        assert!(
            matches!(
                given_by(&own, seen, volume_formats(&own)),
                Ok(Given::Number(_))
            ),
            "open again"
        );

        std::fs::remove_dir(&own).unwrap();
        std::fs::create_dir(&own).unwrap();
        let said = refusal(volume_formats(&own));
        assert!(said.contains(changed), "another folder: {said}");

        // The system volume has a device number of its own and answers a look with
        // that of the data volume it is joined to.
        let root = Path::new("/");
        let system = rustix::fs::statvfs(root).unwrap().f_fsid as rustix::fs::Dev;
        let (device, number) = folder_at(root).unwrap();
        assert_ne!(system, device, "one device number");
        let by_system = given_by(root, (system, number), volume_formats(root));
        let said = by_system.unwrap_err().to_string();
        assert!(said.contains(changed), "another device: {said}");
    }

    /// The bit counts only where the volume says that it knows it.
    #[test]
    fn a_volume_has_to_say_that_a_number_is_not_used_again() {
        let bit = libc::VOL_CAP_FMT_PATH_FROM_ID;
        for (set, valid, says_so) in [
            (bit, bit, true),
            (u32::MAX, u32::MAX, true),
            (bit, 0, false),
            (0, bit, false),
            (!bit, u32::MAX, false),
            (bit, !bit, false),
        ] {
            let mut formats = libc::vol_capabilities_attr_t {
                capabilities: [0; 4],
                valid: [0; 4],
            };
            formats.capabilities[libc::VOL_CAPABILITIES_FORMAT] = set;
            formats.valid[libc::VOL_CAPABILITIES_FORMAT] = valid;
            assert_eq!(
                never_uses_a_number_again(&formats),
                says_so,
                "{set:#x} {valid:#x}"
            );
        }
    }

    /// A folder that gives no answer is refused at the limit, and its look keeps
    /// its place until the answer comes.
    #[tokio::test]
    async fn a_folder_that_gives_no_answer_is_refused_at_the_limit() {
        let (answer, answered) = std::sync::mpsc::channel::<()>();
        let (ended, end) = tokio::sync::oneshot::channel();
        let look = move |_: &Path| {
            let _ = answered.recv();
            let _ = ended.send(LOOKING.available_permits());
            Ok(Given::Path(""))
        };
        let refused = tokio::time::timeout(
            Duration::from_secs(5),
            share_folder(Path::new("/net/x"), Duration::from_millis(50), look),
        )
        .await
        .expect("an answer at the limit");
        match refused {
            Err(SandboxError::InvalidSpec(said)) => assert!(
                said.contains("\"/net/x\" cannot be checked: no answer within "),
                "{said}"
            ),
            got => panic!("{got:?}"),
        }
        drop(answer);
        let free = tokio::time::timeout(Duration::from_secs(10), end)
            .await
            .expect("the look ends with the answer")
            .unwrap();
        assert!(free < SHARED_PATH_PLACES, "the look held its place: {free}");
        let all = LOOKING.acquire_many(SHARED_PATH_PLACES as u32);
        let back = tokio::time::timeout(Duration::from_secs(10), all).await;
        assert!(back.is_ok(), "the look gives its place back");
    }
}
