// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The rig's shared Firecracker guest image: a test daemon's
//! `${state_dir}/firecracker-guest` holds links into ONE shared unpack, made by
//! [`link_shared_images`](crate::common::link_shared_images), and proxd keeps
//! them across a restart instead of unpacking its own ~540 MB copy.
//! Linux-only: no other target embeds this image.

use crate::common::LiveDaemon;
use anyhow::{Context, Result, ensure};
use proxenos_sandbox::firecracker_guest_image as guest;
use std::path::Path;

/// Each file under `${state_dir}/firecracker-guest` is a symlink to its
/// namesake in `<private>/<hash>/firecracker-guest`, outside the state dir, and
/// the `.hash` read through its link is the embedded archive's: proxd found it
/// current and did not unpack.
fn assert_linked_to_the_shared_copy(state_dir: &Path, hash: &str) -> Result<()> {
    let paths = guest::guest_image_paths(state_dir);
    let sentinel = state_dir.join("firecracker-guest").join(".hash");
    for link in [&paths.kernel, &paths.rootdisk, &sentinel] {
        let meta =
            std::fs::symlink_metadata(link).with_context(|| format!("lstat {}", link.display()))?;
        ensure!(
            meta.file_type().is_symlink(),
            "{} is not a symlink: the fixture fell back (its stderr line says why) \
             or proxd unpacked its own guest image",
            link.display()
        );
        let target = std::fs::read_link(link)?;
        let image = target.parent().context("the link target has no parent")?;
        let per_hash = image.parent().context("the image dir has no parent")?;
        let private = per_hash
            .parent()
            .context("the per-hash dir has no parent")?;
        ensure!(
            target.is_absolute()
                && !target.starts_with(state_dir)
                && target.file_name() == link.file_name()
                && image.file_name() == Some("firecracker-guest".as_ref())
                && per_hash.file_name() == Some(hash.as_ref())
                && private
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("proxenos-test-fc-guest-u")),
            "{} is not <base>/proxenos-test-fc-guest-u<uid>/{hash}/firecracker-guest/<file>",
            target.display()
        );
    }
    let on_disk = std::fs::read_to_string(&sentinel)?;
    ensure!(
        on_disk.trim() == hash,
        "the shared copy's .hash is {on_disk:?}, not {hash}"
    );
    Ok(())
}

#[tokio::test]
async fn a_test_daemon_links_the_shared_guest_image_and_keeps_it_across_a_restart() -> Result<()> {
    if guest::FIRECRACKER_GUEST_IMAGE_TARBALL.is_empty() {
        crate::common::defer_firecracker_tier(
            "a_test_daemon_links_the_shared_guest_image_and_keeps_it_across_a_restart",
            "this build embeds no Firecracker guest image",
        );
        return Ok(());
    }
    let _serial = crate::common::serial_guard().await;
    let hash = proxenos_types::hex(&guest::embedded_hash());
    let mut daemon = LiveDaemon::spawn().await?;
    assert_linked_to_the_shared_copy(daemon.state_dir.path(), &hash)?;
    daemon.restart().await?;
    assert_linked_to_the_shared_copy(daemon.state_dir.path(), &hash)
}
