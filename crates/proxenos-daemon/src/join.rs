// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The join ceremony's machine-side steps (`docs/prds/join-ceremony/`, the
//! base part): `proxd identity`, `proxd join` and `proxd leave`. None of them
//! starts the daemon or opens its store, and their output is not a scripting
//! contract yet.
//!
//! **`proxd join`, in its normative order:** the exclusion; its preconditions
//! (both keys present, the trust paths their defaults (G1), no installed root
//! but this machine's own finished join of the same one, no destination occupied
//! without a record); then verify the snapshot against the root it came with and
//! refuse unless it names this machine's endpoint id AND capability key; then the
//! root-key confirmation; then the settings, checked against the list given, and
//! the confirmation of an entitlement address of the person's own; then, on a
//! re-join, the choice of the list (`rejoin.rs`), which refuses unless the list
//! given is the one that stays installed, and comes after the last prompt so that
//! a list written meanwhile counts; then install with the record; then the
//! settings file, last of the writes; then what is left for the person to do and
//! the join code. A refused confirmation writes nothing and sends nothing (this
//! build sends nothing at all). Refused settings write no settings file: the trust
//! files are installed, and a re-join can repair it.
//!
//! **The exclusion.** Daemon startup, `proxd join` and `proxd leave` share one
//! exclusion over the state directory: [`proxenos_store::EarlyLock`], then the
//! state directory's preparation, then `daemon.lock` (which a daemon built
//! before the early lock still takes, so a running older daemon is refused
//! too). `proxd identity` takes it only when it must WRITE under the state
//! dir (rr-join-j2-identity-1: make a key, or write a missing or stale
//! identity file): showing an identity whose keys and file exist changes
//! nothing, so a person need not stop a running daemon just to read it again.

mod code;
mod config_lines;
mod confirm;
mod install;
mod intake;
mod rejoin;
#[cfg(test)]
mod rig;
mod settings;
mod terminal;

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub use intake::Input;
pub use terminal::{stdin, terminal_prompt};

/// The identity file's name under `<state_dir>/mesh/`. The `.proxid`
/// extension is permanent: LLM Root opens files that end in it
/// (rr-operator-3476).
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
    let early = proxenos_store::EarlyLock::acquire(state_dir)
        .map_err(|e| lock_failure(e, state_dir, false))?;
    // An older daemon holds only `daemon.lock`: an existing one is probed
    // (taken, released) before preparing, so a busy refusal changes nothing
    // in the state directory (the early lock beside it is this exclusion's
    // own file, never deleted).
    // Not held: Windows custody's refusal path probes the same file.
    // Only an answer of "absent" skips the probe: any other (a permission
    // error included) probes, and refuses before preparing if it fails.
    if !std::fs::symlink_metadata(state_dir.join("daemon.lock"))
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
    {
        let lock = state_dir.join("daemon.lock");
        drop(
            proxenos_store::StateLock::acquire(state_dir).map_err(|e| match e {
                proxenos_store::StoreError::AlreadyLocked
                | proxenos_store::StoreError::LockIsALink { .. } => {
                    lock_failure(e, state_dir, false)
                }
                other => anyhow::Error::new(other).context(format!(
                    "could not open {} to check for a running daemon, so nothing in the state \
                     directory was changed: the account must be able to open it (was the state \
                     directory's permission changed?)",
                    lock.display()
                )),
            })?,
        );
    }
    proxenos_store::prepare_state_dir(&early)
        .with_context(|| format!("prepare state dir at {}", state_dir.display()))?
        .log(state_dir);
    let state = proxenos_store::StateLock::acquire(state_dir)
        .map_err(|e| lock_failure(e, state_dir, true))?;
    Ok(Exclusion {
        _state: state,
        _early: early,
    })
}

/// A failure to take one of [`exclude`]'s locks, phrased by its cause: only a
/// held lock is "in use"; anything else (an unwritable parent, a custody or
/// I/O fault) names the early lock's path and passes the cause through.
/// `prepared`: the state directory has been prepared (after the probe), so a
/// refusal may claim only that nothing was installed or removed.
fn lock_failure(
    error: proxenos_store::StoreError,
    state_dir: &Path,
    prepared: bool,
) -> anyhow::Error {
    if matches!(error, proxenos_store::StoreError::AlreadyLocked) {
        return anyhow::Error::new(error).context(busy_text(state_dir));
    }
    // Its own sentence names the link and the fix; the access advice below
    // would mislead.
    if matches!(error, proxenos_store::StoreError::LockIsALink { .. }) {
        return anyhow::Error::new(error).context(if prepared {
            install::NOTHING_INSTALLED_OR_REMOVED
        } else {
            "nothing in the state directory was changed"
        });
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
/// `node_name` is the `--node-name` / `PROXENOS_NODE_NAME` override.
pub fn identity(state_dir: &Path, node_name: Option<&str>, out: &mut impl Write) -> Result<()> {
    // The mesh folder is judged before anything under it is looked at, read
    // or made, on both paths below and before any exclusion: through a link,
    // the keys and the identity file would be another seat's.
    install::Paths::new(state_dir).mesh_is_a_directory(install::NOTHING_CHANGED)?;
    // The name the daemon's first start will pin, resolved before anything is
    // made: a pin and a differing override refuse here as that start would.
    let proposed_petname = crate::node::peek_node_name(state_dir, node_name)?.to_string();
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
        proposed_petname,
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

/// The confirmation's terminal: shows the prompt and reads one line, or
/// `Ok(None)` when there is no terminal to ask on.
pub type Prompt<'a> = &'a mut dyn FnMut(&str) -> Result<Option<String>>;

/// What the person gave beside the inputs. Without `root_fingerprint` or
/// `confirm_entitlement_host`, the unattended forms of the two confirmations, the
/// person is asked on the terminal.
#[derive(Default)]
pub struct Given<'a> {
    pub root_fingerprint: Option<&'a str>,
    pub entitlement_url: Option<&'a str>,
    pub managed_suffix: Option<&'a str>,
    pub confirm_entitlement_host: Option<&'a str>,
}

/// `proxd join`: see the module docs for its order.
pub fn join(
    state_dir: &Path,
    inputs: &[Input<'_>],
    given: &Given<'_>,
    stdin: &mut dyn std::io::Read,
    prompt: Prompt<'_>,
    out: &mut dyn Write,
) -> Result<()> {
    install::Seams::real(|seams| join_with(state_dir, inputs, given, stdin, prompt, out, seams))
}

fn join_with(
    state_dir: &Path,
    inputs: &[Input<'_>],
    given: &Given<'_>,
    stdin: &mut dyn std::io::Read,
    prompt: Prompt<'_>,
    out: &mut dyn Write,
    seams: &mut install::Seams<'_>,
) -> Result<()> {
    let own_pair = match (given.entitlement_url, given.managed_suffix) {
        (Some(url), Some(suffix)) => Some(settings::given_pair(url, suffix)?),
        (None, None) if given.confirm_entitlement_host.is_none() => None,
        _ => bail!("give --entitlement-url and --managed-suffix together, or neither"),
    };
    // Held from the first check through the last change (choice E1); the
    // state directory is prepared under it before anything is read (c1).
    let _exclusion = exclude(state_dir)?;
    let paths = install::Paths::new(state_dir);
    // The mesh folder is judged before anything in it is read: the keys,
    // and the trust paths' directory, all sit under it.
    paths.mesh_is_a_directory(install::NOTHING_INSTALLED_OR_REMOVED)?;
    let file = crate::config::load(state_dir)?;
    check_trust_paths(file.mesh.as_ref(), &paths)?;
    let policy = policy(file.mesh.as_ref())?;
    let (endpoint_id, capability) = machine_keys(state_dir)?;
    let received = intake::receive(inputs, stdin)?;
    let rejoin = install::own_install(&paths, &received.root_pub, &endpoint_id)?;
    if !rejoin {
        install::check_destinations(&paths, &received.root_pub)?;
    }

    let set = verify(&received, &endpoint_id, &capability, policy)?;
    writeln!(
        out,
        "The snapshot verifies under the root key it came with, and names this machine."
    )?;

    let typed = match given.root_fingerprint {
        Some(typed) => typed.to_string(),
        None => prompt(confirm::PROMPT)?.context(
            "there is no terminal to type the root key's 16 characters on: give them with \
             --root-fingerprint",
        )?,
    };
    if !confirm::matches(&received.root_pub, &typed) {
        bail!(confirm::NO_MATCH);
    }
    writeln!(
        out,
        "Root key confirmed ({}).",
        confirm::fingerprint(&received.root_pub)
    )?;

    // Checked against the list given, which is the one that stays installed:
    // `select`, below, keeps another by refusing.
    let mesh = file.mesh.as_ref();
    let selection = mesh.and_then(|m| m.relay_selection.as_deref());
    let settings = settings::resolve(
        &set,
        received.coordinator.as_ref(),
        selection,
        own_pair.as_ref(),
        &endpoint_id,
    );
    if let Ok(settings) = &settings
        && let Some(pair) = &settings.entitlement
        && !crate::entitlement::built_in_pairs().contains(pair)
    {
        confirm_host(pair, given.confirm_entitlement_host, prompt)?;
    }

    // After the last prompt: a newer list that a courier wrote while a person was
    // typing is seen here, and stays.
    let list = if rejoin {
        let [file, kept] = install::lists(&paths)?;
        let installed = rejoin::Installed {
            file: file.as_deref(),
            kept: kept.as_deref(),
            settings: paths.settings.exists(),
        };
        rejoin::select(
            &installed,
            &received.snapshot,
            &received.root_pub,
            now_unix(),
            policy,
        )?
    } else {
        rejoin::Selected::Install
    };
    match list {
        rejoin::Selected::Keep => {}
        rejoin::Selected::Install if rejoin => {
            install::replace_snapshot(&paths, &received.snapshot, seams)?;
        }
        rejoin::Selected::Install => install::install(
            &paths,
            &received.root_pub,
            &received.snapshot,
            &endpoint_id,
            seams,
        )?,
    }

    // Before anything more is printed: a closed output must not end the join between
    // the installed root and the settings that turn the mesh on.
    let settings = match settings {
        Ok(settings) => {
            let root = proxenos_mesh_cert::SnapshotHashes::root_of(&received.root_pub);
            let written = crate::join_file::JoinFile {
                root_sha256: proxenos_types::hex(&root),
                coordinator: settings.coordinator,
                entitlement: settings.entitlement,
            };
            install::write_settings(&paths, written.to_text()?.as_bytes(), seams).context(
                "the root key and the snapshot are installed, but the settings file may not have \
                 been written: run `proxd join` again; if it refuses, do what it says",
            )?;
            Ok(written)
        }
        Err(reason) => Err(reason),
    };
    writeln!(out)?;
    match settings {
        Ok(written) => {
            writeln!(
                out,
                "This mesh's settings are in {}. The next join replaces that file, and `proxd \
                 leave` removes it.",
                paths.settings.display()
            )?;
            // What the daemon will ask vouchers for, by the rule of its own start.
            let merged = crate::join_file::merge(file.mesh, Some(written.clone()));
            let table = merged.mesh.as_ref().and_then(|m| m.entitlement.as_ref());
            let in_force = crate::entitlement::Settings::resolve(table);
            if set.relays().is_empty() {
                writeln!(out)?;
                print_no_relay_lines(state_dir, &set, &endpoint_id, out)?;
            } else if let Some(coordinator) = &written.coordinator {
                let relay = &coordinator.relay_url;
                let vouchers = settings::vouchers(&in_force, relay);
                if vouchers == settings::Vouchers::Right {
                    // The right one will be asked for: nothing to say.
                } else if vouchers == settings::Vouchers::WrongAddress {
                    let config = state_dir.join("config.toml");
                    write!(out, "{}", config_lines::wrong_address(relay, &config))?;
                } else if merged.entitlement_from == crate::join_file::Source::Config {
                    writeln!(
                        out,
                        "No relay voucher will be asked for {relay}: the [mesh.entitlement] \
                         settings in {} win over this join's, and they do not cover that relay. If \
                         that relay needs a subscription, correct or remove those settings.",
                        state_dir.join("config.toml").display()
                    )?;
                } else {
                    writeln!(
                        out,
                        "No relay voucher will be asked for {relay}: it is outside this machine's \
                         relay-subscription settings. If that relay needs a subscription, run \
                         `proxd join` again with the --entitlement-url and --managed-suffix that \
                         its notice gives."
                    )?;
                }
                writeln!(out, "Start the daemon.")?;
            } else {
                writeln!(
                    out,
                    "The snapshot signs relays, but this machine's relay_selection selects none of \
                     them, so the mesh is on without a relay."
                )?;
                writeln!(out, "Start the daemon.")?;
            }
        }
        Err(reason) => {
            let no_relay = set.relays().is_empty();
            let config = state_dir.join("config.toml");
            let typed = config_lines::Typed::of(file.mesh.as_ref());
            let typed_pair = config_lines::TypedPair::of(file.mesh.as_ref());
            // What the daemon would use as things stand. A settings file that does not
            // read stops its start, and that start says so.
            let earlier = crate::join_file::load(state_dir).ok().flatten();
            let merged = crate::join_file::merge(file.mesh, earlier);
            let table = merged.mesh.as_ref().and_then(|m| m.entitlement.as_ref());
            let in_force = crate::entitlement::Settings::resolve(table);
            let mesh = merged.mesh.as_ref();
            let selection = mesh.and_then(|m| m.relay_selection.as_deref());
            let pair = own_pair.as_ref().map(|given| {
                let hint = received.coordinator.as_ref();
                settings::unsaved_pair(&set, selection, hint, given, &in_force, &endpoint_id)
            });
            if paths.settings.exists() {
                write!(
                    out,
                    "{}",
                    config_lines::refused_beside(
                        &reason,
                        &paths.settings,
                        &config,
                        pair,
                        typed_pair
                    )
                )?;
            } else if no_relay {
                print_no_relay_lines(state_dir, &set, &endpoint_id, out)?;
                writeln!(out)?;
                if received.coordinator.is_some() {
                    writeln!(out, "{}", config_lines::IGNORED_HINT)?;
                    if let Some(pair) = pair {
                        write!(
                            out,
                            "{}",
                            config_lines::pair_not_saved(&reason, pair, &config, typed_pair)
                        )?;
                    }
                } else {
                    writeln!(out, "No settings file is written: {reason}.")?;
                }
            } else {
                write!(
                    out,
                    "{}",
                    config_lines::refused(
                        &reason,
                        &config,
                        typed,
                        settings::both_rings_in_use(&set, selection),
                        pair,
                        typed_pair
                    )
                )?;
            }
            if let Some(ring) = settings::ring_pair_to_set(&set, selection, &in_force) {
                write!(
                    out,
                    "{}",
                    config_lines::ring_pair(&reason, pair, &ring, &config, typed_pair)
                )?;
            }
        }
    }
    writeln!(out)?;
    writeln!(
        out,
        "Joined. Type this join code into the phone to finish adding this machine:"
    )?;
    writeln!(out)?;
    writeln!(
        out,
        "    {}",
        code::join_code(&received.snapshot, &endpoint_id)
    )?;
    Ok(())
}

/// A pair of the person's own decides where this mesh's root key is sent: shown
/// whole, and taken only with its host typed back.
fn confirm_host(
    pair: &crate::join_file::Entitlement,
    unattended: Option<&str>,
    prompt: Prompt<'_>,
) -> Result<()> {
    let typed = match unattended {
        Some(typed) => typed.to_string(),
        None => prompt(&format!(
            "This mesh's settings file will name {} for relay vouchers, for relays under {}. Unless \
             config.toml sets url or managed_suffixes under [mesh.entitlement], which then win, \
             that host receives this mesh's root public key and this machine's network address.\n\
             Type the address's host name to go on: ",
            pair.url,
            pair.managed_suffixes.join(", ")
        ))?
        .context(
            "there is no terminal to confirm the entitlement address on: give its host with \
             --confirm-entitlement-host",
        )?,
    };
    let url = url::Url::parse(&pair.url).context("the entitlement address")?;
    if url.host_str() != Some(typed.trim().to_ascii_lowercase().as_str()) {
        bail!(
            "That is not the host of the entitlement address, so {}.",
            install::NOTHING_INSTALLED_OR_REMOVED
        );
    }
    Ok(())
}

/// The lines for a mesh with no relay, which only `config.toml` can hold.
fn print_no_relay_lines(
    state_dir: &Path,
    set: &proxenos_mesh_cert::AuthorizedSet,
    this_machine: &[u8; 32],
    out: &mut dyn Write,
) -> Result<()> {
    writeln!(
        out,
        "Add these lines to {} (leave out any it already has), then start the daemon:",
        state_dir.join("config.toml").display()
    )?;
    writeln!(out)?;
    let is_mac = cfg!(target_os = "macos");
    let lines = config_lines::no_relay_lines(set, this_machine, "[mesh]\n".into(), is_mac);
    write!(out, "{lines}")?;
    Ok(())
}

/// `proxd leave`: remove what this machine's join installed and proxd's own
/// kept member list and kept grant set, and nothing else (G(b)). The keys, the
/// identity file and `config.toml` stay.
pub fn leave(state_dir: &Path, out: &mut dyn Write) -> Result<()> {
    let _exclusion = exclude(state_dir)?;
    let paths = install::Paths::new(state_dir);
    paths.mesh_is_a_directory(install::NOTHING_INSTALLED_OR_REMOVED)?;
    let file = crate::config::load(state_dir)?;
    check_trust_paths(file.mesh.as_ref(), &paths)?;
    let removed = install::leave(&paths, policy(file.mesh.as_ref())?, now_unix())?;
    writeln!(out, "Left the mesh. Removed:")?;
    for path in &removed.files {
        writeln!(out, "    {}", path.display())?;
    }
    if file.mesh.is_some() {
        writeln!(out)?;
        writeln!(
            out,
            "{} still has a [mesh] table: the daemon will not start until you remove it \
             (or join a mesh again). This machine's keys are kept.",
            state_dir.join("config.toml").display()
        )?;
    }
    let enforce = file.grants.as_ref().and_then(|g| g.enforce.as_deref());
    let enforce = enforce.filter(|v| matches!(*v, "audit" | "on"));
    let left = match (file.ssh_agent_forward_seat.is_some(), enforce) {
        (false, None) => None,
        (true, None) => Some((
            "ssh_agent_forward_seat, which needs".to_string(),
            "remove it",
        )),
        (false, Some(v)) => Some((
            format!("[grants] enforce = {v:?}, which needs"),
            "set it to \"off\"",
        )),
        (true, Some(v)) => Some((
            format!("ssh_agent_forward_seat and [grants] enforce = {v:?}, which need"),
            "remove the first and set the second to \"off\"",
        )),
    };
    if let Some((settings, cure)) = left {
        writeln!(out)?;
        writeln!(
            out,
            "{} still sets {settings} the mesh: the daemon will not start until you {cure} \
             (or join a mesh again).",
            state_dir.join("config.toml").display()
        )?;
    }
    Ok(())
}

/// G1 (rr-join-g-paths-1): a typed `root_pub_path` or `snapshot_path` must
/// be the default under `<state_dir>/mesh/`, spelled absolutely; anything
/// else refuses before any change. Resolves means: absolute, not itself a
/// symlink, its file name the default's, and its directory canonically the
/// mesh directory.
fn check_trust_paths(
    mesh: Option<&crate::config::MeshFileConfig>,
    paths: &install::Paths,
) -> Result<()> {
    let Some(mesh) = mesh else { return Ok(()) };
    for (key, typed, default) in [
        ("root_pub_path", &mesh.root_pub_path, &paths.root),
        ("snapshot_path", &mesh.snapshot_path, &paths.snapshot),
    ] {
        let Some(typed) = typed else { continue };
        if !resolves_to(typed, default) {
            bail!(
                "config.toml sets [mesh] {key} = {:?}, which is not this state directory's \
                 default ({}). The join installs only at the defaults: remove the key, or \
                 install the trust files by hand",
                typed.display().to_string(),
                default.display()
            );
        }
    }
    Ok(())
}

fn resolves_to(typed: &Path, default: &Path) -> bool {
    let canonical_dir = |p: &Path| p.parent().and_then(|d| std::fs::canonicalize(d).ok());
    // Only "absent" passes unjudged: a spelling whose lookup fails otherwise
    // (a trailing `/` on a file answers ENOTDIR) is not the default, though
    // `file_name` and `parent` ignore the separator.
    let not_a_link = match std::fs::symlink_metadata(typed) {
        Ok(meta) => !meta.file_type().is_symlink(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    typed.is_absolute()
        && not_a_link
        && typed.file_name() == default.file_name()
        && canonical_dir(typed).is_some()
        && canonical_dir(typed) == canonical_dir(default)
}

fn policy(
    mesh: Option<&crate::config::MeshFileConfig>,
) -> Result<proxenos_mesh_cert::VerifierPolicy> {
    mesh.map_or(Ok(proxenos_mesh_cert::VerifierPolicy::Production), |m| {
        crate::mesh::verifier_policy(m)
    })
}

/// This machine's endpoint id and capability key, loaded (never made: the
/// phone signed keys that must already exist).
fn machine_keys(state_dir: &Path) -> Result<([u8; 32], proxenos_mesh_cert::CapabilityKey)> {
    let mesh = mesh_dir(state_dir);
    let transport_path = mesh.join("transport.key");
    let capability_path = mesh.join("capability.key");
    if !transport_path.exists() || !capability_path.exists() {
        bail!(
            "this machine has no mesh keys yet: run `proxd identity` first and add the machine \
             on the phone with what it shows"
        );
    }
    let (transport, capability) = read_keys(&transport_path, &capability_path)?;
    Ok((transport.endpoint_id(), capability))
}

/// The snapshot verified under the root it came with (the policy the daemon
/// will use), naming this machine's endpoint id AND binding this machine's
/// capability key. The binding is proved with public API only
/// (rr-join-j2-plan-2 Q8): an envelope this machine signs with its own key,
/// addressed to itself, verifies against the set only if the set's cert for
/// this endpoint carries this key.
fn verify(
    received: &intake::Received,
    endpoint_id: &[u8; 32],
    capability: &proxenos_mesh_cert::CapabilityKey,
    policy: proxenos_mesh_cert::VerifierPolicy,
) -> Result<proxenos_mesh_cert::AuthorizedSet> {
    use prost::Message as _;
    let now = now_unix();
    // The decoder's own error is dropped: it can print the sender's bytes (a
    // field key as a number), and nothing of the input shows before the prompt.
    let snapshot = proxenos_mesh_cert::SignedSnapshot::decode(received.snapshot.as_slice())
        .map_err(|_| anyhow::anyhow!("the snapshot given is not a membership snapshot"))?;
    let set = proxenos_mesh_cert::AuthorizedSet::from_snapshot(
        &snapshot,
        &received.root_pub,
        now,
        policy,
    )
    .map_err(|e| anyhow::anyhow!("the snapshot does not verify under the root key given: {e}"))?;
    let not_this_machine = || {
        anyhow::anyhow!(
            "the snapshot does not name this machine (endpoint id {}): it was made for another \
             machine, or this machine's keys changed after `proxd identity` showed them",
            proxenos_types::hex(endpoint_id)
        )
    };
    let device = set
        .sole_device_uuid_of(endpoint_id)
        .filter(|_| set.contains(endpoint_id))
        .ok_or_else(not_this_machine)?
        .to_string();
    let envelope = proxenos_mesh_cert::mint_envelope(
        capability,
        proxenos_mesh_cert::CapabilityEnvelopePayload {
            format_version: 0,
            grant_payload: b"proxenos/join/binding-check".to_vec(),
            issuer_device_uuid: device.clone(),
            audience_device_uuid: device,
            issued_at_unix: now,
            expires_at_unix: now + 60,
            on_behalf_of_session: "proxd-join".to_string(),
        },
    )
    .context("sign the capability-key check")?;
    proxenos_mesh_cert::verify_envelope(&envelope, endpoint_id, &set, now).map_err(|_| {
        anyhow::anyhow!(
            "the snapshot names this machine but binds a different capability key to it, so \
             it was not made from this machine's identity: nothing is installed"
        )
    })?;
    Ok(set)
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "join/join_tests.rs"]
mod join_tests;

#[cfg(all(test, unix))]
#[path = "join/terminal_tests.rs"]
mod terminal_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn run(state_dir: &Path) -> Result<String> {
        let mut out = Vec::new();
        identity(state_dir, None, &mut out)?;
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

    /// The phone reads this line and shows no words of its own before a person
    /// has entered these: both sides are held to the same committed vectors.
    #[test]
    fn the_identity_and_its_words_match_the_phones_vectors() {
        let file: serde_json::Value =
            serde_json::from_str(include_str!("../tests/vectors/join-phone-v1.json")).unwrap();
        let identities = file["identities"].as_array().unwrap();
        assert!(identities.len() >= 2, "the vector file lost its identities");
        for v in identities {
            let key = |name: &str| -> [u8; 32] {
                let hex = v[name].as_str().unwrap();
                std::array::from_fn(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            };
            let identity = Identity {
                endpoint_id: key("endpoint_id_hex"),
                capability_pubkey: key("capability_pubkey_hex"),
                proposed_petname: v["name"].as_str().unwrap().to_owned(),
            };
            assert_eq!(identity.new_member_entry(), v["line"].as_str().unwrap());
            assert_eq!(identity.words(), v["words"].as_str().unwrap());
        }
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
