// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The app-supplied harness home (PRD ux.md D6, 0141 A+, ruled 2026-10-13).
//!
//! Where a recipe's harness role binds a host folder, the app core supplies
//! `<collection>/<recipe name>/harness` instead of asking for one:
//! `~/.proxenos/recipes` on Linux/macOS and `%LOCALAPPDATA%\proxenos-recipes`
//! on Windows (CX-Q01). The NAME keys the folder because ids change on every
//! save (0142). This module is the ONE rule that both builds the path and
//! refuses a name that cannot safely be one (arbiter ruling 2, CX-Q02/Q03);
//! the frontend never constructs it (the `wildcard_note` precedent).
//!
//! What it promises, and what it does not:
//! - Each missing level is created `0700` on Unix; an existing level is never
//!   chmodded, renamed, emptied or repaired (0141 B-lite, #629, refuses to
//!   adopt a managed level with any group/other bit, operator ruling F4).
//! - `recipes`, `<name>` and `harness` are opened without following links
//!   and must be directories this account owns; `~/.proxenos` itself may be
//!   the operator's own link and is not checked.
//! - The payload is never parsed, never deleted, and no control metadata is
//!   written for B to interpret.
//! - It is NOT cross-daemon exclusivity: two launches of one name share the
//!   folder unless the daemon's own check (B-lite) refuses the second.

use std::path::{Path, PathBuf};

/// The collection's leaf under the account's root: `~/.proxenos/recipes` on
/// Unix, `%LOCALAPPDATA%\proxenos-recipes` on Windows.
#[cfg(unix)]
const UNIX_DOT_DIR: &str = ".proxenos";
#[cfg(unix)]
const UNIX_COLLECTION: &str = "recipes";
#[cfg(windows)]
const WINDOWS_COLLECTION: &str = "proxenos-recipes";
const HARNESS_LEAF: &str = "harness";

/// The longest name the rule admits: one path component on every platform.
const MAX_NAME_BYTES: usize = 255;

/// Why a recipe name cannot name a harness folder, as the plain line the
/// launch dialog shows. `None` = the name is safe.
pub(crate) fn name_refusal(name: &str) -> Option<String> {
    const WAY_OUT: &str = "Launch it from the CLI with an explicit harness path.";
    if name.is_empty() {
        return Some(format!(
            "This recipe has no name to keep a harness folder under. {WAY_OUT}"
        ));
    }
    if name.len() > MAX_NAME_BYTES {
        return Some(format!(
            "This recipe's name is longer than {MAX_NAME_BYTES} bytes, too long for a folder name. {WAY_OUT}"
        ));
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Some(format!(
            "This recipe's name uses characters other than letters, digits, dots, underscores and hyphens, so it cannot name a folder. {WAY_OUT}"
        ));
    }
    if name == "." || name == ".." {
        return Some(format!(
            "A recipe named {name} cannot name a folder. {WAY_OUT}"
        ));
    }
    if name.ends_with('.') {
        return Some(format!(
            "This recipe's name ends with a dot, which Windows drops from folder names. {WAY_OUT}"
        ));
    }
    if is_windows_device_name(name) {
        return Some(format!(
            "This recipe's name is a reserved Windows device name, so it cannot name a folder. {WAY_OUT}"
        ));
    }
    None
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, any case, with or
/// without an extension (Windows reserves the stem before the first dot).
fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" => true,
        _ => {
            let (head, digit) = stem.split_at(stem.len().saturating_sub(1));
            (head == "COM" || head == "LPT") && matches!(digit.as_bytes(), [b'1'..=b'9'])
        }
    }
}

/// A different spelling of `name` that already owns its folder: a registered
/// recipe (enabled or not — the unique index is partial,
/// `0005_harness_recipes.sql`) or a retained folder on disk. Checked
/// case-insensitively on EVERY platform (a case-insensitive filesystem would
/// otherwise hand one recipe another's login state). Exact-name reuse is
/// intentional and never a collision. The launching name is ASCII, but a
/// registered name (the daemon checks only non-empty) or a kept folder need
/// not be, and APFS folds more than ASCII: it answers `key` for `\u{212A}ey`
/// (KELVIN SIGN), `pass` for `pa\u{17F}s` (LONG S), and `ss` for `\u{1E9E}`
/// (measured on this repo's macOS dev seat, 2026-10-13). The comparison here
/// is uppercase-then-lowercase, which catches the first two but not every
/// full case fold; [`folded_by_filesystem`] closes the rest for kept folders
/// by asking the filesystem itself. A non-ASCII registered name cannot own
/// the conventional folder through this app or B-lite (both refuse the name).
pub(crate) fn case_collision<'a>(
    name: &str,
    registered: impl IntoIterator<Item = &'a str>,
    retained: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let fold = |s: &str| s.to_uppercase().to_lowercase();
    let folded = fold(name);
    let twin = |other: &str| other != name && fold(other) == folded;
    if let Some(other) = registered.into_iter().find(|o| twin(o)) {
        return Some(format!(
            "A recipe named {other} already owns this harness folder on a filesystem that ignores case. Rename one of them, or launch from the CLI with an explicit harness path."
        ));
    }
    if let Some(other) = retained.into_iter().find(|o| twin(o)) {
        return Some(format!(
            "A kept harness folder named {other} differs from this recipe's name only by case. Rename the recipe, or launch from the CLI with an explicit harness path."
        ));
    }
    None
}

/// The filesystem's own answer, for whatever folding it does (APFS, NTFS, a
/// case-insensitive ext4): `<collection>/<name>` resolves, yet no entry is
/// spelled exactly `name`, so the volume folded another entry onto it.
/// `listed` is the collection's [`listing`]. `None` when the exact entry is
/// there or nothing resolves.
pub(crate) fn folded_by_filesystem(
    collection: &Path,
    name: &str,
    listed: &Listing,
) -> Option<String> {
    if listed.has_exact(name) {
        return None;
    }
    std::fs::symlink_metadata(collection.join(name)).ok().map(|_| {
        "Another entry in the harness collection answers to this recipe's name under a different spelling on this filesystem. Rename the recipe, or launch from the CLI with an explicit harness path.".to_string()
    })
}

/// The collection for this account. Unix: `<home>/.proxenos/recipes`.
/// Windows: `<local app data>/proxenos-recipes`, and NO roaming fallback —
/// an unavailable local root is a refusal (D6).
#[cfg(unix)]
pub(crate) fn collection(home: Option<PathBuf>) -> Result<PathBuf, String> {
    home.map(|h| h.join(UNIX_DOT_DIR).join(UNIX_COLLECTION))
        .ok_or_else(|| "This account's home folder could not be found, so the app cannot keep a harness folder.".to_string())
}

#[cfg(windows)]
pub(crate) fn collection(local_app_data: Option<PathBuf>) -> Result<PathBuf, String> {
    local_app_data
        .map(|l| l.join(WINDOWS_COLLECTION))
        .ok_or_else(|| "This account's local app data folder could not be found, so the app cannot keep a harness folder.".to_string())
}

/// `<collection>/<name>/harness`. Callers run [`name_refusal`] first.
pub(crate) fn home_path(collection: &Path, name: &str) -> PathBuf {
    collection.join(name).join(HARNESS_LEAF)
}

/// What the collection holds: the kept homes (directories) and every other
/// entry (a file, a link). Names are lossy: a non-UTF-8 entry cannot collide
/// with an ASCII name anyway.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Listing {
    pub homes: Vec<String>,
    pub others: Vec<String>,
}

impl Listing {
    /// Whether an entry is spelled exactly `name`, folder or not.
    fn has_exact(&self, name: &str) -> bool {
        self.homes.iter().chain(&self.others).any(|e| e == name)
    }
}

/// List the collection. A missing collection is empty; a failure to list
/// it, OR to read any one entry or its type, is a refusal, never "no
/// collision": a skipped entry could be exactly the case twin the checks
/// exist to catch.
pub(crate) fn listing(collection: &Path) -> Result<Listing, String> {
    let entries = match std::fs::read_dir(collection) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Listing::default()),
        Err(e) => {
            return Err(format!(
                "The harness folders in {} could not be listed: {e}",
                collection.display()
            ));
        }
    };
    classify(
        entries.map(|entry| {
            let entry = entry?;
            // `file_type` does not follow a link: a link is never a home.
            let is_dir = entry.file_type()?.is_dir();
            Ok((entry.file_name().to_string_lossy().into_owned(), is_dir))
        }),
        collection,
    )
}

/// Sort `(name, is_dir)` entries into a [`Listing`]; the first entry that
/// could not be read refuses the whole listing.
fn classify(
    entries: impl Iterator<Item = std::io::Result<(String, bool)>>,
    collection: &Path,
) -> Result<Listing, String> {
    let mut out = Listing::default();
    for entry in entries {
        let (name, is_dir) = entry.map_err(|e| {
            format!(
                "An entry in {} could not be read, so a matching harness folder cannot be ruled out: {e}",
                collection.display()
            )
        })?;
        if is_dir {
            out.homes.push(name);
        } else {
            out.others.push(name);
        }
    }
    Ok(out)
}

/// A non-folder entry (a file, a link) that answers to `name`: exactly, or
/// under the same fold as [`case_collision`]. It is not a kept home, so it
/// gets its own wording; it still blocks the folder this recipe would use.
pub(crate) fn non_folder_twin(name: &str, others: &[String]) -> Option<String> {
    let fold = |s: &str| s.to_uppercase().to_lowercase();
    let folded = fold(name);
    others.iter().find(|o| fold(o) == folded).map(|o| {
        format!(
            "{o} in the harness collection is not a folder, and it takes the name this recipe's harness folder needs. Move it aside, or launch from the CLI with an explicit harness path."
        )
    })
}

/// Create (or open) `<collection>/<name>/harness` and return its path.
///
/// Unix: each level from the account root down is created `0700` when
/// missing; `recipes`, `<name>` and `harness` are then opened with
/// `O_NOFOLLOW | O_DIRECTORY` relative to their parent's descriptor and must
/// be owned by this account. A link, a non-directory or a foreign owner is
/// refused, and nothing existing is changed.
#[cfg(unix)]
pub(crate) fn ensure_home(home: &Path, name: &str) -> Result<PathBuf, String> {
    use rustix::fs::{CWD, Mode, OFlags, mkdirat, openat};
    use std::os::fd::OwnedFd;

    let private = Mode::RWXU;
    let refuse = |what: &Path, why: String| {
        format!(
            "The harness folder {} cannot be used: {why}",
            what.display()
        )
    };
    // The account root is trusted (D6: pin the OS home).
    let root: OwnedFd = openat(
        CWD,
        home,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|e| refuse(home, format!("the home folder cannot be opened: {e}")))?;
    // `.proxenos` may already exist with the operator's own mode, or be their
    // link: created private when missing, otherwise not checked.
    let dot = home.join(UNIX_DOT_DIR);
    match mkdirat(&root, UNIX_DOT_DIR, private) {
        Ok(()) => {}
        Err(rustix::io::Errno::EXIST) => {}
        Err(e) => return Err(refuse(&dot, format!("it cannot be created: {e}"))),
    }
    let mut parent: OwnedFd = openat(
        &root,
        UNIX_DOT_DIR,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|e| refuse(&dot, format!("it cannot be opened: {e}")))?;
    let me = rustix::process::geteuid();
    let mut path = dot;
    for level in [UNIX_COLLECTION, name, HARNESS_LEAF] {
        path = path.join(level);
        match mkdirat(&parent, level, private) {
            Ok(()) => {}
            Err(rustix::io::Errno::EXIST) => {}
            Err(e) => return Err(refuse(&path, format!("it cannot be created: {e}"))),
        }
        let fd = openat(
            &parent,
            level,
            OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| match e {
            rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR => refuse(
                &path,
                "it is a link or not a folder; the app never follows one.".into(),
            ),
            e => refuse(&path, format!("it cannot be opened: {e}")),
        })?;
        let st =
            rustix::fs::fstat(&fd).map_err(|e| refuse(&path, format!("it cannot be read: {e}")))?;
        if st.st_uid != me.as_raw() {
            return Err(refuse(&path, "it belongs to another account.".into()));
        }
        parent = fd;
    }
    Ok(path)
}

/// Windows: each level under the local app data root is created when missing
/// (inheriting that root's per-account permissions); an existing level that
/// is a link or reparse point, or not a folder, is refused.
///
/// Gap, by necessity (future/0251): the app crate may not use `unsafe`, and
/// an owner-SID check needs Win32 security calls, so an existing level's
/// OWNER is not checked here. Only an administrator or SYSTEM can plant a
/// folder under another account's local app data.
#[cfg(windows)]
pub(crate) fn ensure_home(local_app_data: &Path, name: &str) -> Result<PathBuf, String> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

    let mut path = local_app_data.to_path_buf();
    for level in [WINDOWS_COLLECTION, name, HARNESS_LEAF] {
        path = path.join(level);
        let check = |p: &Path| -> Result<bool, String> {
            match std::fs::symlink_metadata(p) {
                Ok(m)
                    if m.file_type().is_symlink()
                        || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 =>
                {
                    Err(format!(
                        "The harness folder {} cannot be used: it is a link or reparse point; the app never follows one.",
                        p.display()
                    ))
                }
                Ok(m) if !m.is_dir() => Err(format!(
                    "The harness folder {} cannot be used: it is not a folder.",
                    p.display()
                )),
                Ok(_) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(format!(
                    "The harness folder {} cannot be read: {e}",
                    p.display()
                )),
            }
        };
        if !check(&path)? {
            match std::fs::create_dir(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => {
                    return Err(format!(
                        "The harness folder {} cannot be created: {e}",
                        path.display()
                    ));
                }
            }
            // Re-check what is there now: a racing creator may have planted
            // a link between the probe and the create.
            check(&path)?;
        }
    }
    Ok(path)
}

/// How a recipe's role is realized at launch — the app core's mirror of the
/// kernel's `launch_realization`
/// (`crates/proxenos-kernel/src/recipe_launch.rs`), decided by the REQUESTED
/// kind and the host platform, never the backend's display name. Only
/// `native_vm` on Linux or Windows makes the harness guest scratch and the
/// workspace optional; everything else binds both (Windows `native` runs
/// virtualized on HCS too, and still binds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Realization {
    /// A host folder is bound; the launch must supply one.
    Bind,
    /// Guest tmpfs: the harness always; the workspace when none is chosen.
    /// A host path for a harness here is refused by the daemon.
    Temporary { workspace_optional: bool },
}

pub(crate) fn realization(os: &str, kind_requested: &str, role: &str) -> Realization {
    let vm_scratch = kind_requested == "native_vm" && (os == "linux" || os == "windows");
    if !vm_scratch {
        return Realization::Bind;
    }
    Realization::Temporary {
        workspace_optional: role != HARNESS_LEAF,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_rule_refuses_every_ruled_case_and_admits_a_safe_name() {
        for bad in [
            "/",
            "..",
            ".",
            "has space",
            "a/b",
            "a\\b",
            "CON",
            "con",
            "CON.txt",
            "nul.tar.gz",
            "COM1",
            "lpt9.log",
            "name.",
            "naïve",
            "",
        ] {
            assert!(name_refusal(bad).is_some(), "{bad:?} must be refused");
        }
        let long = "a".repeat(256);
        assert!(name_refusal(&long).is_some(), "256 bytes");
        assert_eq!(
            name_refusal(&"a".repeat(255)),
            None,
            "255 bytes is one component"
        );
        for good in [
            "claude-code",
            "hermes_fn",
            "pi.2",
            "COM10",
            "CONSOLE",
            "LPT0",
            ".hidden",
        ] {
            assert_eq!(name_refusal(good), None, "{good:?}");
        }
    }

    #[test]
    fn a_case_twin_is_refused_and_the_exact_name_is_reused() {
        assert!(
            case_collision("Hermes", ["hermes"], []).is_some(),
            "registered twin"
        );
        assert!(
            case_collision("hermes", [], ["HERMES"]).is_some(),
            "retained twin"
        );
        // U+212A KELVIN SIGN: a non-ASCII spelling the filesystem can fold
        // onto an ASCII name (pre-check round 1).
        assert!(
            case_collision("key", [], ["\u{212A}ey"]).is_some(),
            "kelvin, retained"
        );
        assert!(
            case_collision("Key", ["\u{212A}EY"], []).is_some(),
            "kelvin, registered"
        );
        assert!(
            case_collision("pass", ["pa\u{17F}s"], []).is_some(),
            "long s, registered (pre-check round 2)"
        );
        assert_eq!(
            case_collision("hermes", ["hermes", "pi"], ["hermes", "pi"]),
            None,
            "exact-name reuse is intentional"
        );
    }

    #[test]
    fn a_safe_name_builds_the_exact_path() {
        assert_eq!(
            home_path(Path::new("/home/u/.proxenos/recipes"), "claude-code"),
            PathBuf::from("/home/u/.proxenos/recipes/claude-code/harness")
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_unix_collection_is_under_dot_proxenos() {
        assert_eq!(
            collection(Some(PathBuf::from("/home/u"))).unwrap(),
            PathBuf::from("/home/u/.proxenos/recipes")
        );
        assert!(collection(None).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn the_windows_collection_is_local_app_data_with_no_roaming_fallback() {
        assert_eq!(
            collection(Some(PathBuf::from(r"C:\Users\u\AppData\Local"))).unwrap(),
            PathBuf::from(r"C:\Users\u\AppData\Local\proxenos-recipes")
        );
        assert!(collection(None).is_err());
    }

    /// The kernel's matrix, case by case (D6: Linux, Windows and macOS ×
    /// native and native_vm × both roles).
    #[test]
    fn the_realization_mirror_follows_requested_kind_and_platform() {
        use Realization::*;
        for os in ["linux", "windows"] {
            assert_eq!(realization(os, "native", "harness"), Bind, "{os} native");
            assert_eq!(realization(os, "native", "workspace"), Bind, "{os} native");
            assert_eq!(
                realization(os, "native_vm", "harness"),
                Temporary {
                    workspace_optional: false
                },
                "{os} native_vm harness"
            );
            assert_eq!(
                realization(os, "native_vm", "workspace"),
                Temporary {
                    workspace_optional: true
                },
                "{os} native_vm workspace"
            );
        }
        for kind in ["native", "native_vm", "wasm"] {
            assert_eq!(realization("macos", kind, "harness"), Bind, "macos {kind}");
            assert_eq!(
                realization("macos", kind, "workspace"),
                Bind,
                "macos {kind}"
            );
        }
    }

    /// PR #632 F4: one unreadable entry refuses the whole listing — it could
    /// be the very twin the collision checks exist to catch.
    #[test]
    fn an_unreadable_entry_refuses_the_listing() {
        let entries = vec![
            Ok(("pi-other".to_string(), true)),
            Err(std::io::Error::other("EIO")),
            Ok(("PI".to_string(), true)),
        ];
        let err = classify(entries.into_iter(), Path::new("/c")).unwrap_err();
        assert!(err.contains("cannot be ruled out"), "{err}");
    }

    /// F4: a non-folder that takes the name refuses in its own words, never
    /// as "a kept harness folder".
    #[test]
    fn a_non_folder_twin_refuses_in_its_own_words() {
        let others = vec!["PI".to_string()];
        let why = non_folder_twin("pi", &others).unwrap();
        assert!(why.contains("is not a folder"), "{why}");
        assert!(
            non_folder_twin("pi", &["pi".to_string()]).is_some(),
            "exact file"
        );
        assert_eq!(non_folder_twin("pi", &["pie".to_string()]), None);
    }

    #[cfg(unix)]
    mod unix {
        use super::super::*;
        use std::os::unix::fs::{PermissionsExt, symlink};

        fn mode(p: &Path) -> u32 {
            std::fs::metadata(p).unwrap().permissions().mode() & 0o777
        }

        #[test]
        fn every_created_level_is_private_and_the_path_is_exact() {
            let home = tempfile::tempdir().unwrap();
            let got = ensure_home(home.path(), "claude-code").unwrap();
            let dot = home.path().join(".proxenos");
            assert_eq!(got, dot.join("recipes/claude-code/harness"));
            for p in [
                dot.clone(),
                dot.join("recipes"),
                dot.join("recipes/claude-code"),
                got.clone(),
            ] {
                assert_eq!(mode(&p), 0o700, "{}", p.display());
            }
            // A second launch reuses it.
            assert_eq!(ensure_home(home.path(), "claude-code").unwrap(), got);
        }

        #[test]
        fn an_existing_level_keeps_its_mode() {
            let home = tempfile::tempdir().unwrap();
            let dot = home.path().join(".proxenos");
            std::fs::create_dir(&dot).unwrap();
            std::fs::set_permissions(&dot, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::create_dir(dot.join("recipes")).unwrap();
            std::fs::set_permissions(dot.join("recipes"), std::fs::Permissions::from_mode(0o750))
                .unwrap();
            ensure_home(home.path(), "pi").unwrap();
            assert_eq!(mode(&dot), 0o755, "never chmodded");
            assert_eq!(mode(&dot.join("recipes")), 0o750, "never chmodded");
            assert_eq!(mode(&dot.join("recipes/pi")), 0o700, "created private");
        }

        #[test]
        fn a_link_at_any_managed_level_is_refused_and_nothing_is_followed() {
            for at in ["recipes", "recipes/pi", "recipes/pi/harness"] {
                let home = tempfile::tempdir().unwrap();
                let elsewhere = tempfile::tempdir().unwrap();
                let dot = home.path().join(".proxenos");
                let link = dot.join(at);
                std::fs::create_dir_all(link.parent().unwrap()).unwrap();
                symlink(elsewhere.path(), &link).unwrap();
                let err = ensure_home(home.path(), "pi").unwrap_err();
                assert!(err.contains("link"), "{at}: {err}");
                assert_eq!(
                    std::fs::read_dir(elsewhere.path()).unwrap().count(),
                    0,
                    "{at}: nothing was created through the link"
                );
            }
        }

        #[test]
        fn a_file_where_a_folder_belongs_is_refused() {
            let home = tempfile::tempdir().unwrap();
            let dot = home.path().join(".proxenos/recipes/pi");
            std::fs::create_dir_all(&dot).unwrap();
            std::fs::write(dot.join("harness"), b"").unwrap();
            assert!(ensure_home(home.path(), "pi").is_err());
        }

        /// The filesystem's own folding: a kept `\u{1E9E}` answers to `ss` on
        /// APFS (measured), which no comparison here models. Only a
        /// case-insensitive volume shows it, so the folded half runs where
        /// the volume folds.
        #[test]
        fn a_folder_the_filesystem_folds_onto_the_name_is_refused() {
            let home = tempfile::tempdir().unwrap();
            let c = home.path().join("recipes");
            std::fs::create_dir_all(c.join("\u{1E9E}")).unwrap();
            let listed = listing(&c).unwrap();
            assert_eq!(
                folded_by_filesystem(&c, "pi", &listed),
                None,
                "nothing resolves"
            );
            std::fs::create_dir_all(c.join("pi")).unwrap();
            let listed = listing(&c).unwrap();
            assert_eq!(
                folded_by_filesystem(&c, "pi", &listed),
                None,
                "the exact entry"
            );
            if c.join("SS").exists() {
                assert!(
                    folded_by_filesystem(&c, "ss", &listed).is_some(),
                    "folded onto ss"
                );
            }
        }

        #[test]
        fn a_missing_collection_retains_nothing_and_a_listing_names_entries() {
            let home = tempfile::tempdir().unwrap();
            let c = home.path().join(".proxenos/recipes");
            assert_eq!(listing(&c).unwrap(), Listing::default());
            std::fs::create_dir_all(c.join("Hermes")).unwrap();
            std::fs::write(c.join("notes.txt"), b"").unwrap();
            assert_eq!(
                listing(&c).unwrap(),
                Listing {
                    homes: vec!["Hermes".to_string()],
                    others: vec!["notes.txt".to_string()],
                },
                "only directories are kept homes"
            );
        }
    }
}
