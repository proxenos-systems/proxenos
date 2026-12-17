// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The rig's shared base image (owed/release-readiness/t13/144): a test
//! daemon's `${state_dir}/base-image` is a link into ONE shared unpack, made
//! by [`link_shared_images`](crate::common::link_shared_images), and proxd
//! keeps it across a restart instead of unpacking its own ~0.9 GB copy.
//! Linux-only: no other target embeds a base image.

use crate::common::LiveDaemon;
use anyhow::{Context, Result, ensure};
use std::path::Path;

/// `${state_dir}/base-image` is a symlink to `<private>/<hash>/base-image`
/// outside the state dir, and the `.hash` read through it is the embedded
/// archive's: proxd found it current and did not unpack.
fn assert_linked_to_the_shared_copy(state_dir: &Path, hash: &str) -> Result<()> {
    let dest = proxenos_sandbox::rootfs_path(state_dir);
    let meta =
        std::fs::symlink_metadata(&dest).with_context(|| format!("lstat {}", dest.display()))?;
    ensure!(
        meta.file_type().is_symlink(),
        "{} is not a symlink: the fixture fell back (its stderr line says why) \
         or proxd unpacked its own base image",
        dest.display()
    );
    let target = std::fs::read_link(&dest)?;
    ensure!(
        target.is_absolute() && !target.starts_with(state_dir),
        "{} links to {}, not to a shared copy outside the state dir",
        dest.display(),
        target.display()
    );
    let per_hash = target.parent().context("the link target has no parent")?;
    let private = per_hash
        .parent()
        .context("the per-hash dir has no parent")?;
    ensure!(
        target.file_name() == Some("base-image".as_ref())
            && per_hash.file_name() == Some(hash.as_ref())
            && private
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("proxenos-test-base-image-u")),
        "{} is not <base>/proxenos-test-base-image-u<uid>/{hash}/base-image",
        target.display()
    );
    let on_disk = std::fs::read_to_string(dest.join(".hash"))?;
    ensure!(
        on_disk.trim() == hash,
        "the shared copy's .hash is {on_disk:?}, not {hash}"
    );
    Ok(())
}

#[tokio::test]
async fn a_test_daemon_links_the_shared_base_image_and_keeps_it_across_a_restart() -> Result<()> {
    let _serial = crate::common::serial_guard().await;
    let hash = proxenos_types::hex(&proxenos_sandbox::embedded_hash());
    let mut daemon = LiveDaemon::spawn().await?;
    assert_linked_to_the_shared_copy(daemon.state_dir.path(), &hash)?;
    daemon.restart().await?;
    assert_linked_to_the_shared_copy(daemon.state_dir.path(), &hash)
}
