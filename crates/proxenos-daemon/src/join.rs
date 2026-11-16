// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join ceremony's machine-side steps (`docs/prds/join-ceremony/`, the
//! base part): `proxd identity` today. None of them starts the daemon or
//! opens its store, and their output is not a scripting contract yet.
//!
//! **The exclusion.** Daemon startup, `proxd join` and `proxd leave` share one
//! exclusion over the state directory: [`proxenos_store::EarlyLock`], then the
//! state directory's preparation, then `daemon.lock` (which a daemon built
//! before the early lock still takes, so a running older daemon is refused
//! too). `proxd identity` takes it only when it must WRITE under the state
//! dir (rr-join-j2-identity-1: make a key, or write a missing or stale
//! identity file): showing an identity whose keys and file exist changes
//! nothing, so a person need not stop a running daemon just to read it again.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// The identity file's name under `<state_dir>/mesh/`. The `.proxid`
/// extension (and the phone's type name for it) is PROVISIONAL
/// (rr-join-j2-idfile-1): it gets a prior-art check and the phone builder's
/// confirmation before the first tester build.
pub const IDENTITY_FILE: &str = "identity.proxid";

/// The keys and the proposed name `proxd identity` shows.
pub struct Identity {
    pub endpoint_id: [u8; 32],
    pub capability_pubkey: [u8; 32],
    pub proposed_petname: String,
}

impl Identity {
    /// The ceremony request's `new` entry, exactly (`CeremonyRequest.swift`
    /// `New`: `endpoint_id`, `capability_pubkey`, optional
    /// `proposed_petname`), on one line: what the phone takes as pasted text
    /// and as the identity file.
    pub fn new_member_entry(&self) -> String {
        format!(
            "{{\"endpoint_id\":\"{}\",\"capability_pubkey\":\"{}\",\"proposed_petname\":{}}}",
            proxenos_types::hex(&self.endpoint_id),
            proxenos_types::hex(&self.capability_pubkey),
            serde_json::to_string(&self.proposed_petname).expect("a string always serializes"),
        )
    }

    /// The eight key-binding words over the pair: the daemon's own rendering
    /// (the same function its `capability key loaded` line uses), which the
    /// phone asks the person to enter.
    pub fn words(&self) -> String {
        proxenos_mesh_cert::key_binding_confirmation_words(
            &self.endpoint_id,
            &self.capability_pubkey,
        )
    }
}

fn mesh_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("mesh")
}

/// The locks join, leave and a key-making `identity` hold until they exit:
/// the early lock first, the state directory prepared under it, then
/// `daemon.lock`. Busy anywhere refuses before any further change.
pub struct Exclusion {
    _state: proxenos_store::StateLock,
    _early: proxenos_store::EarlyLock,
}

/// Take [`Exclusion`] for `state_dir`, phrasing a busy refusal for the person
/// at the terminal.
pub fn exclude(state_dir: &Path) -> Result<Exclusion> {
    let early =
        proxenos_store::EarlyLock::acquire(state_dir).map_err(|e| lock_failure(e, state_dir))?;
    proxenos_store::prepare_state_dir(&early)
        .with_context(|| format!("prepare state dir at {}", state_dir.display()))?
        .log(state_dir);
    let state =
        proxenos_store::StateLock::acquire(state_dir).map_err(|e| lock_failure(e, state_dir))?;
    Ok(Exclusion {
        _state: state,
        _early: early,
    })
}

/// A failure to take one of [`exclude`]'s locks, phrased by its cause: only a
/// held lock is "in use"; anything else (an unwritable parent, a custody or
/// I/O fault) names the early lock's path and passes the cause through.
fn lock_failure(error: proxenos_store::StoreError, state_dir: &Path) -> anyhow::Error {
    if matches!(error, proxenos_store::StoreError::AlreadyLocked) {
        return anyhow::Error::new(error).context(busy_text(state_dir));
    }
    let lock = proxenos_store::early_lock_path(state_dir)
        .map(|p| format!(" ({})", p.display()))
        .unwrap_or_default();
    anyhow::Error::new(error).context(format!(
        "could not take the state directory's lock{lock} for {}: the account must be able to \
         create that file beside the state directory",
        state_dir.display()
    ))
}

fn busy_text(state_dir: &Path) -> String {
    format!(
        "this state directory ({}) is in use: stop the Proxenos daemon (and any other \
         `proxd join` or `proxd leave`) first, then run this again. A daemon from an \
         older Proxenos build must be stopped too, and kept stopped until this finishes",
        state_dir.display()
    )
}

/// `proxd identity`: make both mesh keys if absent (under [`exclude`]), then
/// write the identity file and print the identity, its path and the words.
pub fn identity(state_dir: &Path, out: &mut impl Write) -> Result<()> {
    let mesh = mesh_dir(state_dir);
    let transport_path = mesh.join("transport.key");
    let capability_path = mesh.join("capability.key");
    // rr-join-j2-identity-1: the exclusion whenever the step would WRITE under
    // the state dir (make a key, or write a missing or stale identity file),
    // none to read existing keys and print.
    let mut exclusion = if transport_path.exists() && capability_path.exists() {
        None
    } else {
        Some(exclude(state_dir)?)
    };
    let (transport, capability) = if exclusion.is_some() {
        (
            proxenos_mesh::load_or_create_transport_key(&transport_path)
                .context("make or load this machine's transport key")?,
            proxenos_mesh::load_or_create_capability_key(&capability_path)
                .context("make or load this machine's capability key")?,
        )
    } else {
        read_keys(&transport_path, &capability_path)?
    };
    let identity = Identity {
        endpoint_id: transport.endpoint_id(),
        capability_pubkey: capability.public_bytes(),
        proposed_petname: crate::node::peek_node_name(state_dir)?.to_string(),
    };

    let entry = identity.new_member_entry();
    let contents = format!("{entry}\n");
    let file = mesh.join(IDENTITY_FILE);
    let current = match std::fs::read_to_string(&file) {
        Ok(existing) => existing == contents,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(e) => return Err(e).with_context(|| format!("read {}", file.display())),
    };
    // Writing the file changes the state directory, so it happens only under
    // the exclusion (CLAUDE.md's Tooling line, rr-join-j2-tooling-1). Busy,
    // the identity is still shown; the file is left as it was.
    if !current && exclusion.is_none() {
        exclusion = match exclude(state_dir) {
            Ok(held) => Some(held),
            // Busy: shown, not saved. Anything else (a custody refusal, an
            // unwritable parent) is an error, never "in use".
            Err(e) if is_busy(&e) => None,
            Err(e) => return Err(e),
        };
    }
    let saved = current || exclusion.is_some();
    if !current && saved {
        write_identity_file(&file, &contents)?;
    }
    drop(exclusion);

    writeln!(
        out,
        "This machine's identity, for the phone's \"Add a machine\":"
    )?;
    writeln!(out)?;
    writeln!(out, "{entry}")?;
    writeln!(out)?;
    if saved {
        writeln!(
            out,
            "Also saved as {} (send it to the phone, or paste the line above).",
            file.display()
        )?;
    } else {
        writeln!(
            out,
            "Not saved to {}: the state directory is in use. Paste the line above, or stop \
             the Proxenos daemon and run `proxd identity` again to save it.",
            file.display()
        )?;
    }
    writeln!(out)?;
    writeln!(out, "The phone will ask for these eight words:")?;
    writeln!(out)?;
    writeln!(out, "    {}", identity.words())?;
    Ok(())
}

/// The keys, read WITHOUT the exclusion: load-only loaders, so this path can
/// never create a key (rr-join-j2-identity-1). A key that is absent here (it
/// vanished after the caller saw it) is reported, not made.
fn read_keys(
    transport_path: &Path,
    capability_path: &Path,
) -> Result<(
    proxenos_mesh::TransportKey,
    proxenos_mesh_cert::CapabilityKey,
)> {
    let transport = proxenos_mesh::load_transport_key(transport_path)
        .context("load this machine's transport key")?;
    let capability = proxenos_mesh::load_capability_key(capability_path)
        .context("load this machine's capability key")?
        .with_context(|| {
            format!(
                "this machine's capability key at {} is gone; run `proxd identity` again \
                 (with the daemon stopped, it makes a new one)",
                capability_path.display()
            )
        })?;
    Ok((transport, capability))
}

/// Whether `error` is a busy exclusion (another daemon start, join or leave
/// holds a lock), as opposed to any other failure to take it.
fn is_busy(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        matches!(
            cause.downcast_ref::<proxenos_store::StoreError>(),
            Some(proxenos_store::StoreError::AlreadyLocked)
        )
    })
}

/// Write the identity file (its caller holds the exclusion). It is public
/// (two public keys and a name), so a plain write: temp, sync, rename in the
/// same directory.
fn write_identity_file(path: &Path, contents: &str) -> Result<()> {
    let tmp = path.with_extension("proxid.tmp");
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        anyhow::Error::new(e).context(format!("write {}", path.display()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(state_dir: &Path) -> Result<String> {
        let mut out = Vec::new();
        identity(state_dir, &mut out)?;
        Ok(String::from_utf8(out).unwrap())
    }

    /// A machine with no state at all: both keys made, the entry printed and
    /// saved, the words equal to the library's over the keys on disk, and a
    /// second run shows the same identity (no key replaced).
    #[test]
    fn identity_makes_both_keys_and_shows_the_new_member_entry_and_words() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        let first = run(&state_dir).unwrap();

        let transport =
            proxenos_mesh::load_transport_key(&state_dir.join("mesh/transport.key")).unwrap();
        let capability =
            proxenos_mesh::load_or_create_capability_key(&state_dir.join("mesh/capability.key"))
                .unwrap();
        let ep = proxenos_types::hex(&transport.endpoint_id());
        let cap = proxenos_types::hex(&capability.public_bytes());
        let words = proxenos_mesh_cert::key_binding_confirmation_words(
            &transport.endpoint_id(),
            &capability.public_bytes(),
        );

        let saved = std::fs::read_to_string(state_dir.join("mesh").join(IDENTITY_FILE)).unwrap();
        let entry: serde_json::Value = serde_json::from_str(saved.trim()).unwrap();
        assert_eq!(entry["endpoint_id"], ep.as_str());
        assert_eq!(entry["capability_pubkey"], cap.as_str());
        assert!(entry["proposed_petname"].is_string());
        assert_eq!(
            entry.as_object().unwrap().len(),
            3,
            "exactly the `new` entry's keys"
        );
        assert!(
            first.contains(saved.trim()),
            "the printed line is the file: {first}"
        );
        assert!(first.contains(&words), "the words: {first}");
        assert!(
            !state_dir.join("node-name").exists(),
            "identity never pins the node name"
        );

        assert_eq!(run(&state_dir).unwrap(), first, "stable: no key replaced");
    }

    /// rr-join-j2-identity-1: the read path that runs WITHOUT the exclusion
    /// can never create a key. With the capability key absent at load time it
    /// reports the absence and creates nothing (the load-only loader, not the
    /// generator).
    #[test]
    fn the_unlocked_read_path_never_creates_a_key() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        run(&state_dir).unwrap();
        let transport = state_dir.join("mesh/transport.key");
        let capability = state_dir.join("mesh/capability.key");
        std::fs::remove_file(&capability).unwrap();

        let Err(err) = read_keys(&transport, &capability) else {
            panic!("an absent capability key must be an error on the unlocked path");
        };
        assert!(format!("{err:#}").contains("is gone"), "{err:#}");
        assert!(!capability.exists(), "the unlocked read path made a key");
    }

    /// A lock failure that is not busy names the lock path and never says
    /// "in use" (unix: a 0555 parent; root ignores the mode, so it skips).
    #[cfg(unix)]
    #[test]
    fn an_unwritable_parent_is_not_reported_as_in_use() {
        use std::os::unix::fs::PermissionsExt;
        if rustix::process::geteuid().is_root() {
            eprintln!("SKIP: root ignores the parent's mode");
            return;
        }
        let tmp = tempfile::TempDir::new().unwrap();
        let parent = tmp.path().join("ro");
        std::fs::create_dir(&parent).unwrap();
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();
        let state_dir = parent.join("state");
        let result = run(&state_dir);
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let text = format!(
            "{:#}",
            result.expect_err("an unwritable parent must refuse")
        );
        let lock = proxenos_store::early_lock_path(&state_dir).unwrap();
        assert!(text.contains(&lock.display().to_string()), "{text}");
        assert!(!text.contains("in use"), "{text}");
    }

    /// A failure to take the exclusion that is NOT busy is not "in use".
    #[test]
    fn only_a_held_lock_counts_as_busy() {
        let busy = anyhow::Error::new(proxenos_store::StoreError::AlreadyLocked).context("x");
        assert!(is_busy(&busy));
        let other = anyhow::Error::new(proxenos_store::StoreError::Io(std::io::Error::from(
            std::io::ErrorKind::PermissionDenied,
        )))
        .context("x");
        assert!(!is_busy(&other));
    }

    /// rr-join-j2-identity-1, every arm: with both keys and the file present
    /// a held exclusion does not stop it (nothing to write); with the file
    /// missing it still shows the identity but writes nothing; with a key
    /// missing a held exclusion refuses before the key is made.
    #[test]
    fn identity_takes_the_exclusion_only_when_it_must_write() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state_dir = tmp.path().join("state");
        run(&state_dir).unwrap();

        let held = exclude(&state_dir).unwrap();
        let shown = run(&state_dir).expect("both keys present: no exclusion needed");
        assert!(
            shown.contains("Also saved as"),
            "the file is current: {shown}"
        );

        // The identity file is a state-dir change: with it missing and the
        // exclusion held, the identity is still shown and NOTHING is written.
        let file = state_dir.join("mesh").join(IDENTITY_FILE);
        std::fs::remove_file(&file).unwrap();
        let shown = run(&state_dir).expect("still shown while busy");
        assert!(shown.contains("Not saved to"), "{shown}");
        assert!(
            shown.contains("\"endpoint_id\""),
            "the line is still printed: {shown}"
        );
        assert!(!file.exists(), "no file written outside the exclusion");

        let cap = state_dir.join("mesh/capability.key");
        std::fs::remove_file(&cap).unwrap();
        let err = run(&state_dir).expect_err("a key to make under a held exclusion");
        assert!(format!("{err:#}").contains("is in use"), "{err:#}");
        assert!(!cap.exists(), "a refused run makes no key");
        drop(held);

        run(&state_dir).unwrap();
        assert!(cap.exists(), "released, it makes the key");
        assert!(file.exists(), "and writes the file");
    }
}
