// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The managed harness folder's name guard and path (release-readiness
//! `future/0141` B-lite).
//!
//! When a recipe launch on a tier where the harness role binds (the Linux
//! container, macOS AVF, Windows `Native`) supplies no harness path, the
//! daemon supplies `<collection>/<recipe name>/harness` — the harness's
//! `HOME`, kept between launches so its installed tools and login persist.
//! The folder is keyed by the recipe NAME, never its id: ids change on every
//! app save (`future/0142`), names are what an operator recognises.
//!
//! Pure and cfg-free, like `launch_realization`: the platform arrives as a
//! flag and the environment as arguments, so every arm unit-tests on every
//! lane. The filesystem half (no-follow create/adopt, the owner check, the
//! per-daemon exclusivity) lives in the kernel.
//!
//! The rules are the operator's (0141 §Ruled contract for B, 2026-10-13):
//! **refuse, never encode** — a name the guard refuses still launches with an
//! explicit harness path.

use std::fmt;
use std::path::{Path, PathBuf};

/// The payload directory inside a recipe's folder: what the sandbox sees as
/// its harness mount.
pub const PAYLOAD_DIR: &str = "harness";

/// The longest name the guard admits, in bytes (a filename component limit
/// common to every supported filesystem).
pub const MAX_NAME_BYTES: usize = 255;

/// Windows device basenames: a file whose name before the first `.` is one
/// of these opens the device, on every Windows filesystem, in any case.
const WINDOWS_DEVICE_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Why the guard refused a recipe name as a folder name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameRefusal {
    /// The name is empty.
    Empty,
    /// A character outside `[A-Za-z0-9._-]`.
    Charset,
    /// `.` or `..`.
    DotSegment,
    /// A Windows device basename (`CON`, `nul.txt`, `LPT1.log`, …).
    DeviceName,
    /// A trailing `.` (Windows strips it, so two names would share a folder).
    TrailingPeriod,
    /// Longer than [`MAX_NAME_BYTES`].
    TooLong,
}

impl fmt::Display for NameRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "the name is empty",
            Self::Charset => "the name uses a character outside A-Z, a-z, 0-9, '.', '_' and '-'",
            Self::DotSegment => "the name is '.' or '..'",
            Self::DeviceName => {
                "the name is a Windows device name (CON, PRN, AUX, NUL, COM1-9, LPT1-9)"
            }
            Self::TrailingPeriod => "the name ends with a period",
            Self::TooLong => "the name is longer than 255 bytes",
        })
    }
}

/// The recipe name as a folder name, or why it cannot be one.
///
/// The ONE rule: the app core's T4 stopgap applies the same guard, and the
/// kernel builds every managed path through this function.
pub fn segment(name: &str) -> Result<&str, NameRefusal> {
    if name.is_empty() {
        return Err(NameRefusal::Empty);
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(NameRefusal::TooLong);
    }
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err(NameRefusal::Charset);
    }
    if name == "." || name == ".." {
        return Err(NameRefusal::DotSegment);
    }
    if name.ends_with('.') {
        return Err(NameRefusal::TrailingPeriod);
    }
    // Extension-blind: `con.txt` and `con.tar.gz` are the device too.
    let base = name.split('.').next().unwrap_or(name);
    if WINDOWS_DEVICE_NAMES
        .iter()
        .any(|d| d.eq_ignore_ascii_case(base))
    {
        return Err(NameRefusal::DeviceName);
    }
    Ok(name)
}

/// The collection's location could not be derived from the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollectionUnavailable {
    /// Unix: `HOME` is unset.
    NoHome,
    /// Windows: `LOCALAPPDATA` is unset. Never falls back to the ROAMING
    /// profile (ux.md D6): a roamed `HOME` is the replicated filesystem the
    /// one-sandbox guarantee rules out.
    NoLocalAppData,
}

impl fmt::Display for CollectionUnavailable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoHome => "HOME is not set, so the harness folder collection has no location",
            Self::NoLocalAppData => {
                "LOCALAPPDATA is not set, so the harness folder collection has no location \
                 (the roaming profile is never used)"
            }
        })
    }
}

/// The collection of managed harness folders: `~/.proxenos/recipes` on
/// Linux and macOS, `%LOCALAPPDATA%\proxenos-recipes` on Windows.
///
/// The Unix `recipes/` level keeps the folders out of `~/.proxenos` itself,
/// which selfhost shares (`selfhost/{bin,state}`, `updater.key`): a recipe
/// named `selfhost` must not land in that namespace.
pub fn collection_dir(
    windows: bool,
    home: Option<&Path>,
    local_app_data: Option<&Path>,
) -> Result<PathBuf, CollectionUnavailable> {
    if windows {
        local_app_data
            .map(|d| d.join("proxenos-recipes"))
            .ok_or(CollectionUnavailable::NoLocalAppData)
    } else {
        home.map(|h| h.join(".proxenos").join("recipes"))
            .ok_or(CollectionUnavailable::NoHome)
    }
}

/// The harness payload directory for a guarded name: `<collection>/<name>/harness`.
pub fn payload_path(collection: &Path, segment: &str) -> PathBuf {
    collection.join(segment).join(PAYLOAD_DIR)
}

/// The first of `others` that differs from `name` only in ASCII case — the
/// collision the ruled contract refuses on every platform (a case-insensitive
/// filesystem would give both names ONE folder). An exact match is not a
/// collision: the same name reuses its folder.
pub fn case_sibling<'a>(name: &str, others: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    others
        .into_iter()
        .find(|other| *other != name && other.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segment_refuses_each_ruled_shape() {
        let long = "a".repeat(MAX_NAME_BYTES + 1);
        let cases: &[(&str, NameRefusal)] = &[
            ("", NameRefusal::Empty),
            ("/", NameRefusal::Charset),
            ("a/b", NameRefusal::Charset),
            ("a\\b", NameRefusal::Charset),
            ("a b", NameRefusal::Charset),
            ("héros", NameRefusal::Charset),
            ("~x", NameRefusal::Charset),
            ("a@b", NameRefusal::Charset),
            (".", NameRefusal::DotSegment),
            ("..", NameRefusal::DotSegment),
            ("name.", NameRefusal::TrailingPeriod),
            ("CON", NameRefusal::DeviceName),
            ("con", NameRefusal::DeviceName),
            ("con.txt", NameRefusal::DeviceName),
            ("Nul.tar.gz", NameRefusal::DeviceName),
            ("aux", NameRefusal::DeviceName),
            ("prn", NameRefusal::DeviceName),
            ("COM1", NameRefusal::DeviceName),
            ("lpt9.log", NameRefusal::DeviceName),
            (&long, NameRefusal::TooLong),
        ];
        for (name, want) in cases {
            assert_eq!(segment(name), Err(*want), "{name:?}");
        }
    }

    #[test]
    fn segment_admits_ordinary_names_unchanged() {
        let longest = "a".repeat(MAX_NAME_BYTES);
        for name in [
            "claude-code",
            "Hermes",
            "pi_1.2",
            "-x",
            ".hidden",
            "CONSOLE",
            "COM10",
            "com",
            "lpt",
            &longest,
        ] {
            assert_eq!(segment(name), Ok(name), "{name:?}");
        }
    }

    #[test]
    fn collection_dir_per_platform() {
        assert_eq!(
            collection_dir(false, Some(Path::new("/home/op")), None),
            Ok(PathBuf::from("/home/op/.proxenos/recipes"))
        );
        // Unix ignores LOCALAPPDATA; Windows ignores HOME.
        assert_eq!(
            collection_dir(false, None, Some(Path::new("/x"))),
            Err(CollectionUnavailable::NoHome)
        );
        assert_eq!(
            collection_dir(true, Some(Path::new("/home/op")), Some(Path::new("/lad"))),
            Ok(Path::new("/lad").join("proxenos-recipes"))
        );
        assert_eq!(
            collection_dir(true, Some(Path::new("/home/op")), None),
            Err(CollectionUnavailable::NoLocalAppData)
        );
    }

    #[test]
    fn payload_path_maps_a_name_to_its_harness_dir() {
        let collection = collection_dir(false, Some(Path::new("/home/op")), None).unwrap();
        assert_eq!(
            payload_path(&collection, segment("claude-code").unwrap()),
            PathBuf::from("/home/op/.proxenos/recipes/claude-code/harness")
        );
    }

    #[test]
    fn case_sibling_ignores_an_exact_match_and_finds_a_case_variant() {
        assert_eq!(case_sibling("hermes", ["hermes", "pi"]), None);
        assert_eq!(case_sibling("hermes", ["pi", "Hermes"]), Some("Hermes"));
        assert_eq!(case_sibling("HERMES", ["hermes"]), Some("hermes"));
        assert_eq!(case_sibling("hermes", ["hermes2"]), None);
    }
}
