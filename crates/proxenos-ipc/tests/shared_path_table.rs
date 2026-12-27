// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! `resolve_shared_path` over real folders: the user's links are refused, the
//! system's are followed. The walk's own table, with folders of root's, is in
//! `src/shared_path_tests.rs`; the property twin is `shared_path_proptest.rs`. On
//! Windows every link is refused, by what its reparse tag stands for.

#[cfg(unix)]
mod unix {
    use proxenos_ipc::{SharedPathError, resolve_shared_path};
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::{Path, PathBuf};

    fn refused(path: &Path) -> (PathBuf, PathBuf) {
        match resolve_shared_path(path) {
            Err(SharedPathError::Link {
                path: given,
                link,
                target,
            }) => {
                assert_eq!(given, path);
                (link, target)
            }
            got => panic!("{}: {got:?}", path.display()),
        }
    }

    #[test]
    fn a_users_link_is_refused_wherever_it_stands() {
        let tmp = tempfile::tempdir().unwrap();
        // The scratch folder may lie behind a link of the system (`/var` on macOS).
        let base = fs::canonicalize(tmp.path()).unwrap();
        fs::create_dir_all(base.join("real/sub")).unwrap();
        fs::write(base.join("real/file"), "x").unwrap();
        symlink("real", base.join("link")).unwrap();
        symlink("nowhere", base.join("dangling")).unwrap();
        symlink("real/file", base.join("to-file")).unwrap();

        for plain in ["real", "real/sub", "real/file", "real/not-yet"] {
            let path = base.join(plain);
            assert_eq!(resolve_shared_path(&path).unwrap(), path);
            // The same through the scratch folder's own spelling.
            assert_eq!(resolve_shared_path(&tmp.path().join(plain)).unwrap(), path);
        }
        let link = (base.join("link"), base.join("real"));
        let slash = PathBuf::from(format!("{}/", base.join("link").display()));
        for path in [
            base.join("link"),
            slash,
            base.join("link/sub"),
            base.join("link/../real"),
            base.join("real/../link/sub"),
        ] {
            assert_eq!(refused(&path), link, "{}", path.display());
        }
        assert_eq!(
            refused(&base.join("dangling")),
            (base.join("dangling"), base.join("nowhere"))
        );
        assert_eq!(
            refused(&base.join("to-file")),
            (base.join("to-file"), base.join("real/file"))
        );
    }

    /// The machine's own links: `/tmp` and `/var` on macOS, `/bin` or `/var/run` on
    /// most Linux systems. One without any has nothing to show here.
    #[test]
    fn a_link_of_the_system_is_followed() {
        if rustix::process::geteuid().is_root() {
            eprintln!("SKIP a_link_of_the_system_is_followed: running as root");
            return;
        }
        let mut seen = 0;
        for path in ["/tmp", "/var", "/bin", "/var/run"].map(Path::new) {
            if !fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
                continue;
            }
            assert_eq!(
                resolve_shared_path(path).unwrap(),
                fs::canonicalize(path).unwrap(),
                "{}",
                path.display()
            );
            seen += 1;
        }
        if cfg!(target_os = "macos") {
            assert!(seen >= 2, "macOS has /tmp and /var");
        }
    }
}

#[cfg(windows)]
mod windows {
    use proxenos_ipc::{SharedPathError, resolve_shared_path};
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt as _;
    use std::os::windows::io::AsRawHandle as _;
    use std::path::Path;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_REPARSE_POINT;

    /// A junction: it needs no privilege, as a symbolic link does.
    fn junction(link: &Path, to: &Path) {
        let status = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, to])
            .status()
            .expect("INSTRUMENT: cmd runs");
        assert!(status.success(), "INSTRUMENT: mklink /J");
    }

    /// Make the empty folder at `path` a reparse point whose tag does not stand
    /// for another name, as the placeholder of a cloud folder is.
    fn placeholder(path: &Path) {
        // No Microsoft tag (bit 31), no name surrogate (bit 29). Such a tag comes
        // with a GUID: REPARSE_GUID_DATA_BUFFER is the tag, the length of the data,
        // two reserved bytes, the GUID, then the data (none).
        let mut buffer = Vec::from(0x0000_0B1D_u32.to_le_bytes());
        buffer.extend([0u8; 4]);
        buffer.extend([0x5A_u8; 16]);
        let folder = fs::OpenOptions::new()
            .write(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
            .expect("INSTRUMENT: open the folder");
        let mut returned = 0u32;
        // SAFETY: the handle is live for the call; `buffer` is readable for the
        // length that is passed; no output buffer; `returned` is a writable local.
        let ok = unsafe {
            DeviceIoControl(
                folder.as_raw_handle(),
                FSCTL_SET_REPARSE_POINT,
                buffer.as_ptr().cast(),
                buffer.len() as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(ok, 0, "INSTRUMENT: {}", std::io::Error::last_os_error());
    }

    #[test]
    fn a_junction_is_refused_and_a_cloud_placeholder_is_not() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path();
        fs::create_dir_all(base.join("real").join("sub")).unwrap();
        junction(&base.join("link"), &base.join("real"));
        for path in [base.join("link"), base.join("link").join("sub")] {
            match resolve_shared_path(&path) {
                Err(SharedPathError::Link { link, target, .. }) => {
                    assert_eq!(link, base.join("link"));
                    assert!(target.ends_with("real"), "{}", target.display());
                }
                got => panic!("{}: {got:?}", path.display()),
            }
        }
        for plain in ["real", "real/sub", "real/not-yet"] {
            assert_eq!(
                resolve_shared_path(&base.join(plain)).unwrap(),
                base.join(plain.replace('/', "\\"))
            );
        }

        fs::create_dir(base.join("cloud")).unwrap();
        placeholder(&base.join("cloud"));
        let seen = fs::symlink_metadata(base.join("cloud")).unwrap();
        assert!(
            std::os::windows::fs::MetadataExt::file_attributes(&seen) & 0x400 != 0,
            "INSTRUMENT: it is a reparse point"
        );
        assert_eq!(
            resolve_shared_path(&base.join("cloud")).unwrap(),
            base.join("cloud")
        );
    }
}
