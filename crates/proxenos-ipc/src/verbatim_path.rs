// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One spelling for a path that Windows gave back (owed release-readiness/t6/03).

use std::path::{Path, PathBuf};

/// `path` without the `\\?\` that `std::fs::canonicalize` and `opened_path`
/// put in front, where a drive letter follows it. Any other form (a share on another
/// machine, a volume's name) stays as it is.
///
/// The two spellings are not always the same file: without the prefix Windows drops a
/// trailing dot or space of a name. So a caller that hands the short one on has its file
/// compared again where it is opened.
pub fn without_verbatim_drive_prefix(path: &Path) -> PathBuf {
    let short = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"));
    match short.map(|short| (short, short.as_bytes())) {
        Some((short, [letter, b':', b'\\', ..])) if letter.is_ascii_alphabetic() => short.into(),
        _ => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_drive_path_loses_the_prefix() {
        for (given, wanted) in [
            (r"\\?\C:\g\bzImage", r"C:\g\bzImage"),
            (r"\\?\c:\", r"c:\"),
            (r"C:\g\bzImage", r"C:\g\bzImage"),
            (r"\\?\UNC\host\share\f", r"\\?\UNC\host\share\f"),
            (r"\\?\Volume{0}\f", r"\\?\Volume{0}\f"),
            (r"\\?\C:f", r"\\?\C:f"),
            (r"\\?\1:\f", r"\\?\1:\f"),
            (r"\\.\C:\f", r"\\.\C:\f"),
        ] {
            assert_eq!(
                without_verbatim_drive_prefix(Path::new(given)),
                Path::new(wanted),
                "{given}"
            );
        }
    }
}
