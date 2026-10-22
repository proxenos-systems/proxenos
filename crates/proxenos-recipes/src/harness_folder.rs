// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The managed harness folder's location (release-readiness `future/0141`
//! B-lite, keyed by the recipe id since release-readiness T13, `future/0268`).
//!
//! When a recipe launch on a tier where the harness role binds (the Linux
//! container, macOS AVF, Windows `Native`) supplies no harness path, the
//! daemon supplies `<collection>/<recipe id>/harness` — the harness's
//! `HOME`, kept between launches so its installed tools and login persist.
//! The per-recipe directory `<collection>/<recipe id>/` holds the recipe's
//! harness data. The id is stable for the recipe's life (an edit is an
//! in-place update), so a rename moves nothing on disk; a canonical UUID
//! (lowercase, hyphenated, 36 ASCII bytes) can never collide by case, is
//! never a Windows device name and never `.`/`..`, so it needs no name guard.
//!
//! Pure and cfg-free, like `launch_realization`: the platform arrives as a
//! flag and the environment as arguments, so every arm unit-tests on every
//! lane. The filesystem half (no-follow create/adopt, the owner check, the
//! per-daemon exclusivity, the collection refusal) lives in the kernel.

use crate::RecipeId;
use std::fmt;
use std::path::{Path, PathBuf};

/// The payload directory inside a recipe's folder: what the sandbox sees as
/// its harness mount.
pub const PAYLOAD_DIR: &str = "harness";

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

/// The harness payload directory of the recipe `id`:
/// `<collection>/<recipe id>/harness`.
pub fn payload_path(collection: &Path, id: &RecipeId) -> PathBuf {
    collection.join(id.0.to_string()).join(PAYLOAD_DIR)
}

/// The harness image file name on Firecracker and macOS AVF: no extension,
/// no OS file association (design Q6, as ruled 2026-10-19).
pub const IMAGE_FILE: &str = "harness_image";

/// The harness image file name on Windows HCS: the Hyper-V worker takes the
/// virtual-disk format from the extension and refuses an extensionless file
/// (the 2026-10-20 measurement, F-3; the operator's Q6 amendment).
pub const IMAGE_FILE_VHDX: &str = "harness_image.vhdx";

/// The harness image of the recipe `id` (release-readiness harness image):
/// `<collection>/<recipe id>/harness_image`, `harness_image.vhdx` on Windows.
/// It sits beside the payload folder, which an image tier never uses.
pub fn image_path(windows: bool, collection: &Path, id: &RecipeId) -> PathBuf {
    let name = if windows { IMAGE_FILE_VHDX } else { IMAGE_FILE };
    collection.join(id.0.to_string()).join(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn image_path_per_platform() {
        let id = RecipeId(Uuid::from_u128(7));
        assert_eq!(
            image_path(false, Path::new("/c"), &id),
            PathBuf::from(format!("/c/{}/harness_image", id.0))
        );
        assert_eq!(
            image_path(true, Path::new("/c"), &id),
            PathBuf::from(format!("/c/{}/harness_image.vhdx", id.0))
        );
        assert_eq!(
            image_path(false, Path::new("/c"), &id).parent(),
            payload_path(Path::new("/c"), &id).parent(),
            "the image sits in the recipe's own directory, beside the payload folder"
        );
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
    fn payload_path_maps_an_id_to_its_harness_dir() {
        let collection = collection_dir(false, Some(Path::new("/home/op")), None).unwrap();
        let id = RecipeId(Uuid::from_u128(0x5eed_c1a0_de00_4000_8000_0000_0000_0001));
        assert_eq!(
            payload_path(&collection, &id),
            PathBuf::from(
                "/home/op/.proxenos/recipes/5eedc1a0-de00-4000-8000-000000000001/harness"
            )
        );
    }
}
