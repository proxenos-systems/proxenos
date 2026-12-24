// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Transport-secret custody (byzantion/1.3, pre-coordinator bootstrap): the
//! Ed25519 iroh `SecretKey` — the stable `EndpointId` is load-bearing, certs
//! bind it — is generated on first mesh startup and persisted PLAINTEXT at
//! `<state_dir>/mesh/transport.key` with the sshd posture:
//!
//! - created atomically with owner-only custody in force BEFORE the first
//!   secret byte lands (unix: mode 0600 set at `open(2)`, never
//!   chmod-after-write; Windows: `proxenos_ipc::create_owner_only_file` — a
//!   share-nothing handle whose protected owner-only DACL is set while nobody
//!   else can open the file at all);
//! - startup HARD-REFUSES a key file readable beyond its owner, and on unix
//!   one owned by any user but the process's effective user (root included:
//!   a root process's own files pass, and a non-root process reads a
//!   root-owned key only through a grant beyond its mode); on Windows one
//!   owned by anyone but the daemon's account, SYSTEM or Administrators
//!   (owed release-readiness/t9/111);
//! - on macOS it also refuses a key file carrying an extended ALLOW entry,
//!   its own or inherited, and the create path refuses a new file that
//!   inherited one from its directory before the first secret byte (owed
//!   release-readiness/t9/110; the read is `proxenos_ipc`'s);
//! - `Zeroizing` in memory; never logged (the `EndpointId` is what's logged).
//!
//! **Custody equivalence (byzantion/7.3, `future/0036` half b — stated
//! once):** unix `0600` + refuse-group/world ↔ Windows owner-only DACL +
//! refuse any grant beyond owner/SYSTEM/Administrators (the Win32-OpenSSH
//! user-key posture). The Windows check cannot exclude SYSTEM/Administrators
//! — they can take ownership regardless; a file ACL is no boundary against
//! the OS TCB, exactly as `0600` is none against root. Its job is the same
//! as unix's: no OTHER USER can read the key. Same refusal
//! ([`KeyfileError::InsecurePermissions`]), same never-logged handling, same
//! no-at-rest-wrap posture; the Win32 FFI lives in `proxenos-ipc` (this
//! crate stays `unsafe`-free).
//!
//! No at-rest wrap (decision 2026-07-03): the daemon reads the key unattended
//! (launchd/systemd/logon task), so a passphrase is out and a wrap key needs
//! custody of its own. DPAPI-wrapping on Windows is DECLINED for the same
//! parity reason (byzantion/phase-7 ledger entry 2 — it would fork the
//! on-disk format for zero cross-seat benefit); the recorded stronger tier
//! is `future/0032` VBS/VSM custody. The NAMED residual gap is backup
//! exfiltration — bounded by the three-keys rule (impersonate ONE device's
//! `EndpointId`; never grants, never the root), and recovery is the frozen
//! retirement mechanism (re-mint + snapshot omission).
//!
//! File format: 64 lowercase hex chars encoding the 32-byte Ed25519 seed —
//! the same shape as the spike provisioner's `<device>.secret` artifacts, so
//! an operator can seed a daemon's identity by copying a provisioned secret
//! into place (the live-run mechanism). Two Windows provisioning traps: the
//! copied file must be plain ASCII with no BOM (PowerShell 5's `>`/`Out-File`
//! write UTF-16 — use `Set-Content -Encoding ascii -NoNewline`), and a file
//! copied in by a DIFFERENT account is owned by that account, so any grant
//! back to the daemon's user reads as "beyond the file owner" and is refused
//! — transfer ownership too (the `chown` analogue, from an elevated prompt:
//! `icacls "<path>" /setowner *<daemon-account-sid>`; the refusal prints it
//! filled in, and says the next load also refuses a DACL that still grants
//! another account).
//!
//! Since byzantion/3.1 the same custody discipline covers the seat's
//! **capability signing key** (`<state_dir>/mesh/capability.key` — the
//! private half of the cert's tag-9 slot, [`load_capability_key`]): same
//! file format, same owner-only refusal (the custody equivalence above),
//! same never-logged rule. It is OPTIONAL at daemon startup (absent = the
//! outbound-refusal posture of the phase-3 rider — inbound serving and
//! envelope verification need only cert slots), and daemon startup never
//! generates it.
//!
//! Since the join ceremony's seat step (`proxd identity` / `proxd join`), the
//! seat MAY make its own capability key, [`load_or_create_capability_key`],
//! through the same create path as the transport key. This reverses the
//! byzantion/3.1 choice that keys are only ever provisioned elsewhere: that
//! choice's reason was that a self-minted key no cert attests can sign
//! nothing anyone accepts, and the join step makes the key exactly so that a
//! ceremony puts it into a cert. What it removes is the one place owed
//! release-readiness/t13/83 says a private key must never be made: a
//! composing machine. A provisioned key copied into place is still loaded
//! unchanged, and a build without this generator still loads a key one made.

use std::io::Write;
use std::path::Path;

use zeroize::Zeroizing;

/// The daemon's mesh transport identity. Deliberately opaque: no `Display`,
/// no secret accessor outside the crate, and `Debug` redacts to the loggable
/// half ([`endpoint_id`](Self::endpoint_id)) — the `Secret` discipline.
pub struct TransportKey {
    secret: iroh::SecretKey,
}

impl std::fmt::Debug for TransportKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let id = self.endpoint_id();
        write!(f, "TransportKey(endpoint_id={})", encode_hex(&id))
    }
}

impl TransportKey {
    /// The public `EndpointId` — the mesh address, and the only half that may
    /// be logged.
    pub fn endpoint_id(&self) -> [u8; 32] {
        *self.secret.public().as_bytes()
    }

    pub(crate) fn secret(&self) -> iroh::SecretKey {
        self.secret.clone()
    }
}

/// Why a mesh key (transport or capability — the message names the path)
/// could not be loaded or created.
#[derive(Debug, thiserror::Error)]
pub enum KeyfileError {
    /// Reading, creating, or renaming the key file failed.
    #[error("mesh key io at {path}: {source}")]
    Io {
        /// The offending path.
        path: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The key file is readable beyond its owner — refused wholesale (the
    /// sshd posture). Unix: group/world bits set; fix the mode (0600).
    /// Windows: the DACL grants a principal beyond owner/SYSTEM/
    /// Administrators; fix the ACL or re-provision. The custody equivalence
    /// is in the module docs; the fields are per-platform because the unix
    /// evidence is a mode word and the Windows evidence is a principal — a
    /// sentinel in the other field would be a field that lies.
    #[cfg_attr(
        unix,
        error("mesh key at {path} is group/world-accessible (mode {mode:o}); refusing")
    )]
    #[cfg_attr(
        windows,
        error(
            "mesh key at {path} is accessible to {principal} beyond owner/SYSTEM/Administrators; refusing"
        )
    )]
    InsecurePermissions {
        /// The offending path.
        path: String,
        /// The observed permission bits.
        #[cfg(unix)]
        mode: u32,
        /// The offending principal, rendered `NAME (SID)` (the SID is always
        /// present — account names are locale-dependent).
        #[cfg(windows)]
        principal: String,
    },
    /// The key file is owned by someone who can rewrite or re-grant it —
    /// refused wholesale, as a mode beyond the owner is. Unix: a user other
    /// than the process's effective user; fix the owner (chown it to the
    /// user the service runs as) or re-provision. Windows (owed
    /// release-readiness/t9/111): an owner outside the trusted files' set
    /// (the daemon's account, SYSTEM, Administrators); fix it, from an
    /// elevated prompt, with `icacls "<path>" /setowner *<daemon-account-sid>`
    /// (the message prints it filled in, and says the next load also refuses
    /// a DACL that still lets another account in) or re-provision.
    #[cfg(any(unix, windows))]
    #[cfg_attr(
        unix,
        error(
            "mesh key at {path} is owned by uid {owner}, not this process's user (uid {euid}); refusing"
        )
    )]
    #[cfg_attr(
        windows,
        error(
            "mesh key at {path} is owned by {owner}, not this process's account, SYSTEM or Administrators; refusing. Fixing the owner may not be enough: the next load also refuses the file if its permissions let another account in, and names that account. Make this process's account its owner, from an elevated prompt: icacls \"{path}\" /setowner *{account}"
        )
    )]
    ForeignOwner {
        /// The offending path.
        path: String,
        /// The file's owner: a uid on unix; `NAME (SID)` on Windows (the
        /// SID always present, as in `InsecurePermissions`).
        #[cfg(unix)]
        owner: u32,
        #[cfg(windows)]
        owner: String,
        /// This process's account SID, the owner the printed fix sets.
        #[cfg(windows)]
        account: String,
        /// The process's effective user.
        #[cfg(unix)]
        euid: u32,
    },
    /// macOS (owed release-readiness/t9/110): the key file carries an
    /// extended access entry that ALLOWS access, its own or inherited. Such
    /// an entry grants access in addition to the mode (acl(3)), so a 0600
    /// file can still let another user in; refused like a mode beyond the
    /// owner. Deny entries pass. Fix: remove the file's entries.
    #[cfg(target_os = "macos")]
    #[error(
        "mesh key at {path} carries an extended access entry allowing access its mode does \
         not show; refusing. Remove the file's entries: chmod -N '{path}'"
    )]
    ExtendedAllowEntry {
        /// The offending path.
        path: String,
    },
    /// macOS (owed release-readiness/t9/110): a new key file, opened
    /// owner-only, came with an extended allow entry inherited from its
    /// directory; it is removed before any secret byte is written. Fix:
    /// remove the directory's entries.
    #[cfg(target_os = "macos")]
    #[error(
        "a new mesh key at {path} inherited an extended access entry allowing access from \
         {dir}; refusing, and nothing was written. Remove the entries of the directory \
         and of everything in it: chmod -R -N '{dir}'"
    )]
    InheritedAllowEntry {
        /// The key's path.
        path: String,
        /// The directory it inherits from.
        dir: String,
    },
    /// The key file is not 64 hex chars encoding 32 bytes (a write cut
    /// short included): never read, never replaced.
    #[error(
        "mesh key at {path} is not a complete key (expected 64 hex characters); proxd will not \
         replace it, and removing it makes this machine a new identity"
    )]
    Malformed {
        /// The offending path.
        path: String,
    },
    /// Something is at the key's name, but it does not lead to a file (a
    /// link to nothing): never replaced.
    #[error(
        "mesh key at {path} is not a readable key file (a link to nothing?); proxd will not \
         replace it"
    )]
    NotAKeyFile {
        /// The offending path.
        path: String,
    },
}

impl KeyfileError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        Self::Io {
            path: path.display().to_string(),
            source,
        }
    }
}

/// Load the transport key at `path`, refusing to generate one — the
/// injected-key custody posture (byzantion/2.1: agora's transport identity is
/// deployment-provisioned; a service that silently minted its own key on a
/// fresh box would mint a NEW identity nobody certified). Same permission and
/// format checks as [`load_or_create_transport_key`]; an absent file is an
/// error naming the provisioning requirement.
pub fn load_transport_key(path: &Path) -> Result<TransportKey, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            load(path)
        }
        Err(e) => Err(KeyfileError::Io {
            path: path.display().to_string(),
            source: std::io::Error::new(
                e.kind(),
                format!(
                    "{e} (this loader never generates a key; provision one — 64 hex chars encoding the Ed25519 seed, mode 0600, owned by the user this process runs as)"
                ),
            ),
        }),
    }
}

/// Load the transport key at `path`, generating and persisting a fresh one on
/// first startup. See the module docs for the custody discipline.
pub fn load_or_create_transport_key(path: &Path) -> Result<TransportKey, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            load(path)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match create_seed_file(path)? {
            Some(seed) => Ok(TransportKey {
                secret: iroh::SecretKey::from_bytes(&seed),
            }),
            // A key appeared after the check above: it is kept, and loaded.
            None => Ok(TransportKey {
                secret: iroh::SecretKey::from_bytes(&*load_appeared(path)?),
            }),
        },
        Err(e) => Err(KeyfileError::io(path, e)),
    }
}

/// Load the seat's OPTIONAL capability signing key at `path`
/// (byzantion/3.1): `Ok(None)` when the file is absent — the outbound-refusal
/// startup posture (a keyless seat serves stoa and verifies envelopes fine;
/// the byzantion/3.2 outbound arm refuses loudly naming this file). This
/// loader never generates: daemon startup uses it, and a seat makes its key
/// only through the join step's [`load_or_create_capability_key`] (or has one
/// provisioned). A present file gets exactly the transport key's permission
/// and format checks.
pub fn load_capability_key(
    path: &Path,
) -> Result<Option<proxenos_mesh_cert::CapabilityKey>, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            let seed = read_seed(path)?;
            Ok(Some(proxenos_mesh_cert::CapabilityKey::from_seed(&seed)))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(KeyfileError::io(path, e)),
    }
}

/// Load the seat's capability signing key at `path`, generating and
/// persisting a fresh one when the file is absent — the join ceremony's seat
/// step, never daemon startup (see the module docs). Exactly the transport
/// key's custody: the same create path (owner-only from creation, atomic,
/// the 0700 parent on unix), and a present file gets the same permission and
/// format checks as `load_capability_key`. This module owns the seed bytes:
/// `CapabilityKey` exports none, so the key is built from the seed it wrote.
pub fn load_or_create_capability_key(
    path: &Path,
) -> Result<proxenos_mesh_cert::CapabilityKey, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            let seed = read_seed(path)?;
            Ok(proxenos_mesh_cert::CapabilityKey::from_seed(&seed))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match create_seed_file(path)? {
            Some(seed) => Ok(proxenos_mesh_cert::CapabilityKey::from_seed(&seed)),
            // A key appeared after the check above: it is kept, and loaded.
            None => Ok(proxenos_mesh_cert::CapabilityKey::from_seed(
                &*load_appeared(path)?,
            )),
        },
        Err(e) => Err(KeyfileError::io(path, e)),
    }
}

/// The sshd-posture refusal: a key file readable beyond its owner is never
/// read (the custody equivalence in the module docs), nor on unix one owned
/// by another user, nor on Windows one owned outside the daemon's account,
/// SYSTEM and Administrators. Check-then-read has the same TOCTOU shape on both
/// platforms (`metadata`/ACL read, then a fresh open) — deliberate parity
/// with the unix arm, not a Windows gap.
fn check_permissions(path: &Path, meta: &std::fs::Metadata) -> Result<(), KeyfileError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        check_unix(path, meta.mode(), meta.uid(), rustix::process::geteuid())?;
    }
    // After the mode and owner, which do not show an extended entry.
    #[cfg(target_os = "macos")]
    {
        let file = std::fs::File::open(path).map_err(|e| KeyfileError::io(path, e))?;
        if proxenos_ipc::has_extended_allow_entry(&file).map_err(|e| KeyfileError::io(path, e))? {
            return Err(KeyfileError::ExtendedAllowEntry {
                path: path.display().to_string(),
            });
        }
    }
    #[cfg(windows)]
    {
        // ACLs live on the file's security descriptor, not in `Metadata` —
        // the callers' stat result is only their existence probe here.
        let _ = meta;
        // The owner first, as the trusted files' rule judges it: an owner can
        // rewrite the DACL, and the DACL check below tolerates the owner.
        if let Some(owner) =
            proxenos_ipc::file_owner_refused(path).map_err(|e| KeyfileError::io(path, e))?
        {
            return Err(KeyfileError::ForeignOwner {
                path: path.display().to_string(),
                owner,
                account: proxenos_ipc::current_process_user_sid()
                    .map_err(|e| KeyfileError::io(path, e))?,
            });
        }
        if let Some(principal) =
            proxenos_ipc::acl_grants_beyond_owner(path).map_err(|e| KeyfileError::io(path, e))?
        {
            return Err(KeyfileError::InsecurePermissions {
                path: path.display().to_string(),
                principal,
            });
        }
    }
    #[cfg(not(any(unix, windows)))]
    compile_error!(
        "mesh key custody is unimplemented on this target: keyfile.rs enforces 0600 on \
         unix and an owner-only DACL on Windows. A new target must add its arm here - \
         never fall through to Ok(())."
    );
    Ok(())
}

/// The unix rule on a file's `mode` and `owner` for a process whose
/// effective user is `euid`: no group/world bit (checked first), and the
/// owner is `euid` itself. Root is not also accepted: a root process's
/// own files pass, and a non-root process reads a root-owned key only
/// through a grant beyond its mode, the case this refuses.
#[cfg(unix)]
fn check_unix(
    path: &Path,
    mode: u32,
    owner: u32,
    euid: rustix::process::Uid,
) -> Result<(), KeyfileError> {
    if mode & 0o077 != 0 {
        return Err(KeyfileError::InsecurePermissions {
            path: path.display().to_string(),
            mode: mode & 0o777,
        });
    }
    if owner != euid.as_raw() {
        return Err(KeyfileError::ForeignOwner {
            path: path.display().to_string(),
            owner,
            euid: euid.as_raw(),
        });
    }
    Ok(())
}

/// The key at `path` after the create path met a file there: loaded ONCE
/// through the usual checks, never retried. A name that still reads absent
/// (a link to nothing) is refused, not replaced.
fn load_appeared(path: &Path) -> Result<Zeroizing<[u8; 32]>, KeyfileError> {
    match std::fs::metadata(path) {
        Ok(meta) => {
            check_permissions(path, &meta)?;
            read_seed(path)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(KeyfileError::NotAKeyFile {
            path: path.display().to_string(),
        }),
        Err(e) => Err(KeyfileError::io(path, e)),
    }
}

/// Read + decode the 64-hex seed file (permission check is the caller's).
fn read_seed(path: &Path) -> Result<Zeroizing<[u8; 32]>, KeyfileError> {
    let text =
        Zeroizing::new(std::fs::read_to_string(path).map_err(|e| KeyfileError::io(path, e))?);
    decode_hex32(text.trim()).ok_or_else(|| KeyfileError::Malformed {
        path: path.display().to_string(),
    })
}

fn load(path: &Path) -> Result<TransportKey, KeyfileError> {
    let seed = read_seed(path)?;
    Ok(TransportKey {
        secret: iroh::SecretKey::from_bytes(&seed),
    })
}

/// Generate a fresh 32-byte seed and persist it at `path` with the custody
/// discipline in the module docs; the one create path both keys share.
/// `Ok(None)` when a file appeared at `path` meanwhile: it is never replaced.
fn create_seed_file(path: &Path) -> Result<Option<Zeroizing<[u8; 32]>>, KeyfileError> {
    create_seed_file_with(path, &|from, to| std::fs::hard_link(from, to))
}

type Link<'a> = &'a dyn Fn(&Path, &Path) -> std::io::Result<()>;
type WriteAll<'a> = &'a dyn Fn(&mut std::fs::File, &[u8]) -> std::io::Result<()>;

/// Make a seat's mesh folder if it is absent. An existing one is left as it is.
pub fn create_mesh_dir(dir: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    // The 0700 dir mode has no Windows twin BY DESIGN (byzantion/7.3):
    // the key file's own DACL is the enforced boundary; the folder rides
    // the state directory's inheritance. Don't add one.
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)
}

/// [`create_seed_file`] with its link as a seam: the tests make it fail as a
/// file system without hard links does.
fn create_seed_file_with(
    path: &Path,
    link: Link<'_>,
) -> Result<Option<Zeroizing<[u8; 32]>>, KeyfileError> {
    create_seed_file_seams(path, link, &write_and_sync)
}

/// [`create_seed_file_with`] with each file's write and sync as a seam too:
/// the tests make a write fail part-way, as a full disk does.
fn create_seed_file_seams(
    path: &Path,
    link: Link<'_>,
    write: WriteAll<'_>,
) -> Result<Option<Zeroizing<[u8; 32]>>, KeyfileError> {
    let mut seed = Zeroizing::new([0u8; 32]);
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, seed.as_mut());
    let hex = Zeroizing::new(encode_hex(seed.as_ref()));

    if let Some(parent) = path.parent() {
        create_mesh_dir(parent).map_err(|e| KeyfileError::io(parent, e))?;
    }

    // Custody at creation: `<path>.tmp` is written owner-only before the
    // first secret byte lands (unix 0600 at open(2); Windows a share-nothing
    // handle with the protected owner-only DACL), then hard-linked to `path`,
    // which never replaces a file and is the same file, DACL included.
    let tmp = path.with_extension("key.tmp");
    write_new_owner_only(&tmp, path, hex.as_bytes(), write)?;
    let linked = link(&tmp, path);
    let removed = std::fs::remove_file(&tmp);
    // Only a file system with no hard links answers these (macOS exFAT
    // answers ENOTSUP, measured). Linux's link(2) gives EPERM for one too, as
    // vfat, which has no link operation (read, not measured). Its other three
    // EPERM causes (a directory, another owner's file under
    // protected_hardlinks, a file marked immutable or append-only) do not fit
    // the temp, our own file just created, and the in-place path never
    // replaces a key either way. Elsewhere EPERM means other things, so it
    // stays Linux only. Windows has no such code here, so no link
    // error there takes the in-place path; an existing key is still loaded.
    #[cfg(unix)]
    let no_hard_links = |e: &std::io::Error| {
        e.raw_os_error().is_some_and(|code| {
            code == libc::ENOTSUP
                || code == libc::EOPNOTSUPP
                || (cfg!(target_os = "linux") && code == libc::EPERM)
        })
    };
    #[cfg(not(unix))]
    let no_hard_links = |_: &std::io::Error| false;
    let placed = match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        // No hard link here: create the key at its name directly,
        // create-new, so still never a replace. A write cut short leaves a
        // file the load path refuses as malformed.
        Err(e) if no_hard_links(&e) => {
            match write_new_owner_only(path, path, hex.as_bytes(), write) {
                Err(KeyfileError::Io { source, .. })
                    if source.kind() == std::io::ErrorKind::AlreadyExists =>
                {
                    Ok(false)
                }
                other => other.map(|()| true),
            }
        }
        // Any other link error is returned, never hidden behind a write in
        // place: the temp is removed and nothing is at the key's name.
        Err(e) => Err(KeyfileError::io(path, e)),
    };
    match placed {
        // The link step failed (or the write in place after it): its error
        // is the cause, and a temp that could not be removed is named on it,
        // never hidden behind it.
        Err(KeyfileError::Io { path, source }) => Err(KeyfileError::Io {
            path,
            source: left_behind(source, &tmp, removed),
        }),
        // Not `Io`: on macOS, `InheritedAllowEntry` (the new file inherited
        // an allow entry). The removal's error comes first, as before.
        Err(other) => {
            removed.map_err(|e| KeyfileError::io(&tmp, e))?;
            Err(other)
        }
        Ok(placed) => {
            removed.map_err(|e| KeyfileError::io(&tmp, e))?;
            Ok(placed.then_some(seed))
        }
    }
}

/// `err`, the failed step's error, after the removal of `left`, a file this
/// creation made: when that removal failed too (other than NotFound, a file
/// already gone), the error says the file was left and to delete it, with
/// `err` underneath. Its kind stays `err`'s, which the in-place branch
/// matches on.
fn left_behind(err: std::io::Error, left: &Path, removal: std::io::Result<()>) -> std::io::Error {
    match removal {
        Ok(()) => err,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => err,
        Err(e) => std::io::Error::new(
            err.kind(),
            format!(
                "{} was left, since removing it failed ({e}); delete it by hand: {err}",
                left.display()
            ),
        ),
    }
}

/// Create `path` (it must not exist) owner-only from creation, write `bytes`
/// and sync. On a failed write the file this call created is removed, and a
/// removal that fails too is named on the error ([`left_behind`]). `key` is
/// the key's own path, which a refusal names (`path` may be its temp).
fn write_new_owner_only(
    path: &Path,
    key: &Path,
    bytes: &[u8],
    write: WriteAll<'_>,
) -> Result<(), KeyfileError> {
    // Only the macOS ACL refusal names it.
    #[cfg(not(target_os = "macos"))]
    let _ = key;
    #[cfg(unix)]
    let mut file = {
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        opts.open(path).map_err(|e| KeyfileError::io(path, e))?
    };
    #[cfg(windows)]
    let mut file =
        proxenos_ipc::create_owner_only_file(path).map_err(|e| KeyfileError::io(path, e))?;
    // The mode is 0600 from the open, but on macOS the new file also takes a
    // copy of each inheritable entry of its directory, allow entries
    // included (measured: module docs of `proxenos_ipc`'s `macos_acl`). So
    // it is judged here, before the first secret byte, and removed if it
    // fails.
    #[cfg(target_os = "macos")]
    {
        let refusal = match proxenos_ipc::has_extended_allow_entry(&file) {
            Ok(false) => None,
            // Named by the key's path, not the temp's (`key` is `path` or
            // its sibling, so the directory is the same).
            Ok(true) => Some(KeyfileError::InheritedAllowEntry {
                path: key.display().to_string(),
                // A bare file name's parent is the empty path, which the
                // pasted fix could not name: the current directory then.
                dir: key
                    .parent()
                    .filter(|dir| !dir.as_os_str().is_empty())
                    .unwrap_or_else(|| Path::new("."))
                    .display()
                    .to_string(),
            }),
            Err(e) => Some(KeyfileError::io(path, e)),
        };
        if let Some(refusal) = refusal {
            drop(file);
            let removed = std::fs::remove_file(path);
            if removed.is_err() {
                let cause = std::io::Error::other(refusal.to_string());
                return Err(KeyfileError::io(path, left_behind(cause, path, removed)));
            }
            return Err(refusal);
        }
    }
    // Closed before any cleanup: with the share-nothing Windows handle open,
    // even our own by-name remove_file would fail.
    let written = write(&mut file, bytes);
    drop(file);
    if let Err(e) = written {
        let removed = std::fs::remove_file(path);
        return Err(KeyfileError::io(path, left_behind(e, path, removed)));
    }
    Ok(())
}

/// The real write: all of `bytes`, then a sync.
fn write_and_sync(file: &mut std::fs::File, bytes: &[u8]) -> std::io::Result<()> {
    file.write_all(bytes).and_then(|()| file.sync_all())
}

use proxenos_types::hex as encode_hex;

fn decode_hex32(s: &str) -> Option<Zeroizing<[u8; 32]>> {
    // Every character a hex digit: `from_str_radix` alone takes a leading
    // `+`, so "+1" would pass as a byte.
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Zeroizing::new([0u8; 32]);
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Provision a key file with the platform's owner-only custody — the
    /// same posture the loaders demand, so every test is hermetic against
    /// the ambient umask (unix) and the tempdir's inherited DACL (Windows:
    /// a volume-root `%TEMP%` inherits `C:\`'s `BUILTIN\Users` grant, which
    /// the real check refuses).
    fn provision(path: &Path, contents: &str) {
        std::fs::write(path, contents).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
        #[cfg(windows)]
        proxenos_ipc::set_owner_only_acl(path).unwrap();
    }

    /// Grant Everyone (S-1-1-0) read alongside the owner — the Windows twin
    /// of `chmod 0640` for the refusal tests. icacls is fine for SETTING in
    /// a test (the phase-7 ledger-3 objection is to PARSING its localized
    /// output in production); `*S-1-1-0` is the locale-independent SID form.
    #[cfg(windows)]
    fn grant_everyone_read(path: &Path) {
        let out = std::process::Command::new("icacls")
            .arg(path)
            .args(["/grant", "*S-1-1-0:(R)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "icacls /grant failed: {out:?}");
    }

    #[test]
    fn first_startup_creates_0600_and_reload_is_stable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mesh").join("transport.key");
        let key = load_or_create_transport_key(&path).unwrap();
        let id = key.endpoint_id();

        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let mode = std::fs::metadata(&path).unwrap().mode();
            assert_eq!(mode & 0o777, 0o600, "mode set at creation");
            let dir_mode = std::fs::metadata(path.parent().unwrap()).unwrap().mode();
            assert_eq!(dir_mode & 0o777, 0o700, "key dir created private");
        }
        #[cfg(windows)]
        {
            // The 0600 twin: the created key carries the protected
            // owner-only DACL. Deliberately NO parent-dir assert — the dir
            // ACL is out of custody scope (unix 0700 has no Windows twin by
            // design; see create()).
            assert_eq!(
                proxenos_ipc::acl_grants_beyond_owner(&path).unwrap(),
                None,
                "owner-only DACL set at creation"
            );
        }

        // The stable EndpointId is load-bearing: a reload yields the same key.
        let again = load_or_create_transport_key(&path).unwrap();
        assert_eq!(again.endpoint_id(), id);

        // On-disk format matches the provisioner artifacts: 64 hex chars.
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.len(), 64);
        assert!(text.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[cfg(unix)]
    #[test]
    fn group_or_world_accessible_key_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        load_or_create_transport_key(&path).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let err = load_or_create_transport_key(&path).unwrap_err();
        assert!(matches!(
            err,
            KeyfileError::InsecurePermissions { mode: 0o640, .. }
        ));
    }

    /// A key file owned by another user is refused, root included, with the
    /// mode check first (owed release-readiness/t9/103). The rule is read
    /// through `check_unix` on values, since a test cannot make a file owned
    /// by another user; the first row is a real file's mode and owner. Not
    /// pinned here: that `check_permissions` passes the process's real
    /// effective user (its one `geteuid` call); the load tests above load
    /// keys this process wrote, which a wrong user there would refuse.
    #[cfg(unix)]
    #[test]
    fn a_key_file_owned_by_another_user_is_refused() {
        use rustix::process::Uid;
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        load_or_create_transport_key(&path).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        let (mode, me) = (meta.mode(), meta.uid());
        let other = me.wrapping_add(1);
        assert!(check_unix(&path, mode, me, Uid::from_raw(me)).is_ok());
        let err = check_unix(&path, mode, other, Uid::from_raw(me))
            .expect_err("a key owned by another user");
        assert!(
            matches!(err, KeyfileError::ForeignOwner { owner, euid, .. } if owner == other && euid == me),
            "{err:?}"
        );
        assert_eq!(
            err.to_string(),
            format!(
                "mesh key at {} is owned by uid {other}, not this process's user (uid {me}); refusing",
                path.display()
            )
        );
        for (mode, owner, euid, refused) in [
            (0o100600, 0, 1000, "root's key, for another user"),
            (0o100600, 1000, 0, "another user's key, for root"),
            (
                0o100640,
                1001,
                1000,
                "a mode beyond the owner, checked first",
            ),
        ] {
            let err = check_unix(&path, mode, owner, Uid::from_raw(euid)).expect_err(refused);
            if mode & 0o077 != 0 {
                assert!(
                    matches!(err, KeyfileError::InsecurePermissions { .. }),
                    "{refused}: {err:?}"
                );
            } else {
                assert!(
                    matches!(err, KeyfileError::ForeignOwner { .. }),
                    "{refused}: {err:?}"
                );
            }
        }
        assert!(check_unix(&path, 0o100600, 0, Uid::from_raw(0)).is_ok());
    }

    /// The `group_or_world_accessible_key_is_refused` twin (chmod 0640 ↔ an
    /// Everyone read grant), plus the ledger-2 requirement that the error
    /// TEXT names the offending principal.
    #[cfg(windows)]
    #[test]
    fn acl_grant_beyond_owner_key_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        load_or_create_transport_key(&path).unwrap();
        grant_everyone_read(&path);
        let err = load_or_create_transport_key(&path).unwrap_err();
        assert!(matches!(err, KeyfileError::InsecurePermissions { .. }));
        let text = err.to_string();
        assert!(
            text.contains("S-1-1-0"),
            "the refusal names the offending principal: {text}"
        );
    }

    /// Set a file's owner by SID. icacls enables the restore privilege it
    /// needs itself, which only an elevated token holds; only its exit
    /// status is read.
    #[cfg(windows)]
    fn set_owner(path: &Path, sid: &str) {
        let out = std::process::Command::new("icacls")
            .arg(path)
            .args(["/setowner", &format!("*{sid}")])
            .output()
            .expect("INSTRUMENT: icacls runs");
        assert!(
            out.status.success(),
            "INSTRUMENT: icacls /setowner (needs an elevated token): {out:?}"
        );
    }

    /// Owed release-readiness/t9/111, one way: a key file owned outside the
    /// trusted files' set is refused by every loader, the refusal naming the
    /// owner by SID, whether the owner is another account (`NETWORK
    /// SERVICE`) or a group (`BUILTIN\Users`). The DACL grants the creating
    /// token's owner (`BUILTIN\Administrators`, the test running elevated)
    /// and SYSTEM, so only the owner rule can refuse it.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs an elevated token on a Windows host (owed release-readiness/t9/111)"]
    fn a_key_file_owned_outside_the_trusted_set_is_refused() {
        for owner in ["S-1-5-20", "S-1-5-32-545"] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("transport.key");
            load_or_create_transport_key(&path).unwrap();
            set_owner(&path, owner);
            for err in [
                load_or_create_transport_key(&path).err(),
                load_transport_key(&path).err(),
                load_capability_key(&path).err(),
                load_or_create_capability_key(&path).err(),
            ] {
                let err = err.expect("refused");
                assert!(
                    matches!(err, KeyfileError::ForeignOwner { .. }),
                    "{owner}: {err:?}"
                );
                let text = err.to_string();
                assert!(text.contains(owner), "the refusal names the owner: {text}");
                let account = proxenos_ipc::current_process_user_sid().unwrap();
                assert!(
                    text.contains(&format!("/setowner *{account}")),
                    "the fix names this process's account: {text}"
                );
            }
        }
    }

    /// The Windows owner refusal names a fix that works when pasted: the
    /// path quoted (a state directory can hold a space), the account by SID.
    /// Plain, not ignored, so CI's Windows lane runs it.
    #[cfg(windows)]
    #[test]
    fn the_foreign_owner_refusal_prints_a_pasteable_fix() {
        let err = KeyfileError::ForeignOwner {
            path: r"D:\proxenos state\mesh\transport.key".to_string(),
            owner: "NT AUTHORITY\\NETWORK SERVICE (S-1-5-20)".to_string(),
            account: "S-1-5-21-1-2-3-1001".to_string(),
        };
        let text = err.to_string();
        assert!(
            text.ends_with(
                r#": icacls "D:\proxenos state\mesh\transport.key" /setowner *S-1-5-21-1-2-3-1001"#
            ),
            "the command ends the message: {text}"
        );
        assert!(
            text.contains(
                "Fixing the owner may not be enough: the next load also refuses the file if its permissions let another account in, and names that account."
            ),
            "the second refusal is named: {text}"
        );
    }

    /// Owed release-readiness/t9/111, the other way: an owner inside the set
    /// that is not this account loads. `BUILTIN\Administrators` is the one
    /// the test can read through (an elevated token's default owner, as an
    /// elevated proxd's key files have); the DACL is reset to the new
    /// owner's, as such a file's is, since the grant check tolerates only
    /// the file's owner, SYSTEM and Administrators.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs an elevated token on a Windows host (owed release-readiness/t9/111)"]
    fn a_key_file_owned_by_administrators_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        let made = load_or_create_transport_key(&path).unwrap().endpoint_id();
        set_owner(&path, "S-1-5-32-544");
        proxenos_ipc::set_owner_only_acl(&path).unwrap();
        let loaded = load_transport_key(&path).unwrap();
        assert_eq!(loaded.endpoint_id(), made);
    }

    /// Add one macOS extended entry with `chmod +a`; only its exit status
    /// is read.
    #[cfg(target_os = "macos")]
    fn add_acl_entry(path: &Path, entry: &str) {
        let status = std::process::Command::new("/bin/chmod")
            .arg("+a")
            .arg(entry)
            .arg(path)
            .status()
            .expect("run /bin/chmod");
        assert!(status.success(), "chmod +a {entry:?} {}", path.display());
    }

    // owed release-readiness/t9/110: an allow entry on a 0600 key file the
    // process owns is refused by every loader, and the refusal names the fix.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_key_file_with_an_extended_allow_entry_is_refused() {
        // The path is quoted in the fix: a state directory under
        // "Application Support" has a space in it.
        for sub in ["mesh", "mesh dir"] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::create_dir(dir.path().join(sub)).unwrap();
            let path = dir.path().join(sub).join("transport.key");
            load_or_create_transport_key(&path).unwrap();
            add_acl_entry(&path, "nobody allow read");
            for err in [
                load_or_create_transport_key(&path).err(),
                load_transport_key(&path).err(),
                load_capability_key(&path).err(),
                load_or_create_capability_key(&path).err(),
            ] {
                let err = err.expect("refused");
                assert!(
                    matches!(err, KeyfileError::ExtendedAllowEntry { .. }),
                    "{sub}: {err:?}"
                );
                let text = err.to_string();
                assert!(
                    text.contains(&format!("chmod -N '{}'", path.display())),
                    "{sub}: the refusal names the fix: {text}"
                );
            }
        }
    }

    // Deny entries only narrow access (macOS puts one on home folders): a
    // key carrying only those loads.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_key_file_with_only_deny_entries_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        let made = load_or_create_transport_key(&path).unwrap().endpoint_id();
        add_acl_entry(&path, "everyone deny delete");
        add_acl_entry(&path, "nobody deny read");
        assert_eq!(load_transport_key(&path).unwrap().endpoint_id(), made);
    }

    // A key created in a directory with an inheritable allow entry would
    // carry a copy of it: refused before a secret byte is written, nothing
    // left at the key's name or the temp's, and the fix is the directory's.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_key_that_would_inherit_an_allow_entry_is_never_written() {
        for name in ["mesh", "mesh dir"] {
            let dir = tempfile::tempdir().unwrap();
            let mesh = dir.path().join(name);
            std::fs::create_dir(&mesh).unwrap();
            add_acl_entry(&mesh, "nobody allow read,file_inherit");
            let path = mesh.join("transport.key");
            let err = load_or_create_transport_key(&path).unwrap_err();
            assert!(
                matches!(err, KeyfileError::InheritedAllowEntry { .. }),
                "{name}: {err:?}"
            );
            let text = err.to_string();
            assert!(
                text.contains(&format!("chmod -R -N '{}'", mesh.display())),
                "{name}: the refusal names the directory's fix: {text}"
            );
            assert!(
                text.contains(&path.display().to_string()) && !text.contains("transport.key.tmp"),
                "{name}: the refusal names the key, not its temp: {text}"
            );
            let left: Vec<_> = std::fs::read_dir(&mesh).unwrap().collect();
            assert!(left.is_empty(), "{name}: nothing left behind: {left:?}");
        }
    }

    /// The load-bearing Windows creation test (no unix twin): the created
    /// DACL is PROTECTED, so custody holds even under a parent directory
    /// that grants Everyone with inheritance — the actual content of unix's
    /// "mode set at creation, regardless of umask".
    #[cfg(windows)]
    #[test]
    fn created_key_dacl_is_protected_from_a_permissive_parent_dir() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("mesh");
        std::fs::create_dir_all(&parent).unwrap();
        let out = std::process::Command::new("icacls")
            .arg(&parent)
            .args(["/grant", "*S-1-1-0:(OI)(CI)(R)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "icacls on parent failed: {out:?}");

        let path = parent.join("transport.key");
        let key = load_or_create_transport_key(&path).unwrap();
        assert_eq!(
            proxenos_ipc::acl_grants_beyond_owner(&path).unwrap(),
            None,
            "the protected DACL defeats parent-dir inheritance"
        );
        let again = load_or_create_transport_key(&path).unwrap();
        assert_eq!(again.endpoint_id(), key.endpoint_id());
    }

    #[test]
    fn malformed_key_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        provision(&path, "not hex");
        assert!(matches!(
            load_or_create_transport_key(&path).unwrap_err(),
            KeyfileError::Malformed { .. }
        ));
    }

    #[test]
    fn load_only_variant_never_generates_and_adopts_a_provisioned_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");

        // Absent: refused with an error naming the provisioning requirement —
        // the injected-key posture (a fresh box must not mint an identity).
        let err = load_transport_key(&path).unwrap_err();
        assert!(matches!(err, KeyfileError::Io { .. }));
        assert!(err.to_string().contains("never generates"));
        assert!(!path.exists(), "load-only must not create the file");

        // Provisioned: adopts the identity, same checks as the create path.
        let seed = [7u8; 32];
        let expected = *iroh::SecretKey::from_bytes(&seed).public().as_bytes();
        provision(&path, &encode_hex(&seed));
        assert_eq!(load_transport_key(&path).unwrap().endpoint_id(), expected);

        // Loose permissions refused, exactly like the create path's loader.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
            assert!(matches!(
                load_transport_key(&path).unwrap_err(),
                KeyfileError::InsecurePermissions { mode: 0o640, .. }
            ));
        }
        #[cfg(windows)]
        {
            grant_everyone_read(&path);
            assert!(matches!(
                load_transport_key(&path).unwrap_err(),
                KeyfileError::InsecurePermissions { .. }
            ));
        }
    }

    #[test]
    fn capability_key_is_optional_never_generated_and_provision_seeded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("capability.key");

        // Absent: Ok(None) — the outbound-refusal posture, NOT an error and
        // NOT a generation (the file must not appear).
        assert!(load_capability_key(&path).unwrap().is_none());
        assert!(!path.exists(), "the capability loader must never create");

        // Provisioned: adopts the key; the public half is a pure function of
        // the seed (what the ceremony request will carry).
        let seed = [9u8; 32];
        let expected = proxenos_mesh_cert::CapabilityKey::from_seed(&seed).public_bytes();
        provision(&path, &encode_hex(&seed));
        let key = load_capability_key(&path).unwrap().expect("provisioned");
        assert_eq!(key.public_bytes(), expected);

        // Loose permissions refused, exactly like the transport loaders.
        // (The re-provision below restores custody either way — unix by the
        // 0600 chmod, Windows because set_owner_only_acl replaces the whole
        // DACL.)
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
            assert!(matches!(
                load_capability_key(&path).unwrap_err(),
                KeyfileError::InsecurePermissions { mode: 0o640, .. }
            ));
        }
        #[cfg(windows)]
        {
            grant_everyone_read(&path);
            assert!(matches!(
                load_capability_key(&path).unwrap_err(),
                KeyfileError::InsecurePermissions { .. }
            ));
        }

        // Malformed content refused.
        provision(&path, "not hex");
        assert!(matches!(
            load_capability_key(&path).unwrap_err(),
            KeyfileError::Malformed { .. }
        ));
        // 64 characters a radix parse would take, but not 64 hex digits.
        provision(&path, &"+1".repeat(32));
        assert!(matches!(
            load_capability_key(&path).unwrap_err(),
            KeyfileError::Malformed { .. }
        ));
    }

    /// The join step's generator (owed release-readiness/t13/83's seat-made
    /// key): absent → created with the transport key's custody at creation,
    /// and a reload (by either loader) yields the same public key; a
    /// provisioned key is adopted, never replaced; loose permissions and
    /// malformed content refuse exactly as the load-only loader does.
    #[test]
    fn capability_key_generator_creates_in_custody_and_adopts_a_provisioned_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mesh").join("capability.key");

        let made = load_or_create_capability_key(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let mode = std::fs::metadata(&path).unwrap().mode();
            assert_eq!(mode & 0o777, 0o600, "mode set at creation");
            let dir_mode = std::fs::metadata(path.parent().unwrap()).unwrap().mode();
            assert_eq!(dir_mode & 0o777, 0o700, "key dir created private");
        }
        #[cfg(windows)]
        assert_eq!(
            proxenos_ipc::acl_grants_beyond_owner(&path).unwrap(),
            None,
            "owner-only DACL set at creation"
        );
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.len(), 64);
        assert!(text.chars().all(|c| c.is_ascii_hexdigit()));
        assert!(
            !path.with_extension("key.tmp").exists(),
            "no temp file is left behind"
        );

        // Stable: both loaders read back the key the generator made.
        let again = load_or_create_capability_key(&path).unwrap();
        assert_eq!(again.public_bytes(), made.public_bytes());
        let loaded = load_capability_key(&path).unwrap().expect("present");
        assert_eq!(loaded.public_bytes(), made.public_bytes());

        // A provisioned key is adopted as is.
        let other = dir.path().join("provisioned.key");
        let seed = [9u8; 32];
        provision(&other, &encode_hex(&seed));
        assert_eq!(
            load_or_create_capability_key(&other)
                .unwrap()
                .public_bytes(),
            proxenos_mesh_cert::CapabilityKey::from_seed(&seed).public_bytes()
        );
        assert_eq!(
            std::fs::read_to_string(&other).unwrap(),
            encode_hex(&seed),
            "the generator never rewrites a present key"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o640)).unwrap();
            assert!(matches!(
                load_or_create_capability_key(&other).unwrap_err(),
                KeyfileError::InsecurePermissions { mode: 0o640, .. }
            ));
        }
        #[cfg(windows)]
        {
            grant_everyone_read(&other);
            assert!(matches!(
                load_or_create_capability_key(&other).unwrap_err(),
                KeyfileError::InsecurePermissions { .. }
            ));
        }

        provision(&other, "not hex");
        assert!(matches!(
            load_or_create_capability_key(&other).unwrap_err(),
            KeyfileError::Malformed { .. }
        ));
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "not hex");
    }

    #[test]
    fn provisioned_secret_seeds_the_identity() {
        // The live-run mechanism: an operator copies a provisioner-emitted
        // hex secret into place; the daemon adopts that EndpointId.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transport.key");
        let seed = [7u8; 32];
        let expected = *iroh::SecretKey::from_bytes(&seed).public().as_bytes();
        provision(&path, &encode_hex(&seed));
        let key = load_or_create_transport_key(&path).unwrap();
        assert_eq!(key.endpoint_id(), expected);
    }

    /// A key written at the destination after its caller saw none (a person
    /// provisioning one meanwhile) is kept: the create path never replaces
    /// a file, leaves no temp, and reports it so the caller loads that key.
    #[test]
    fn a_key_that_appears_during_creation_is_kept_not_replaced() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("mesh").join("capability.key");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let provisioned = "11".repeat(32);
        std::fs::write(&path, &provisioned).unwrap();
        assert!(create_seed_file(&path).unwrap().is_none());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), provisioned);
        assert!(!path.with_extension("key.tmp").exists(), "a temp was left");
    }

    /// Where the file system has no hard links (the link fails with ENOTSUP,
    /// as macOS exFAT fails it, or EOPNOTSUPP, or on Linux EPERM, as vfat
    /// fails it), the key is created at its name directly, owner-only, and
    /// reloads; a key already there is still never replaced. Unix only:
    /// Windows has no such code, so it never falls back.
    #[cfg(unix)]
    #[test]
    fn without_hard_links_the_key_is_created_in_place_never_replacing() {
        #[cfg(target_os = "linux")]
        let codes = [libc::ENOTSUP, libc::EOPNOTSUPP, libc::EPERM];
        #[cfg(not(target_os = "linux"))]
        let codes = [libc::ENOTSUP, libc::EOPNOTSUPP];
        for code in codes {
            let no_links = |_: &Path, _: &Path| Err(std::io::Error::from_raw_os_error(code));
            let dir = tempfile::TempDir::new().unwrap();
            let path = dir.path().join("mesh").join("transport.key");
            let seed = create_seed_file_with(&path, &no_links)
                .unwrap()
                .expect("created");
            assert_eq!(read_seed(&path).unwrap().as_ref(), seed.as_ref());
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o600);
            }
            assert!(!path.with_extension("key.tmp").exists(), "a temp was left");
            load_or_create_transport_key(&path).unwrap();
            let kept = std::fs::read(&path).unwrap();
            assert!(create_seed_file_with(&path, &no_links).unwrap().is_none());
            assert_eq!(
                std::fs::read(&path).unwrap(),
                kept,
                "an existing key was replaced (code {code})"
            );
        }
    }

    /// A link error that does not say "no hard links here" fails closed
    /// (finding 4): it is returned with the key's path, nothing is written at
    /// the key's name, and no temp is left. Only ENOTSUP/EOPNOTSUPP (and on
    /// Linux EPERM) fall back. The rows: an error with no raw code, on every
    /// platform; a raw EACCES on every unix; a raw EPERM on a unix that is not
    /// Linux, where EPERM does not mean "no hard links".
    #[test]
    fn a_link_error_other_than_no_hard_links_fails_closed() {
        #[cfg(target_os = "linux")]
        let codes: &[i32] = &[libc::EACCES];
        #[cfg(all(unix, not(target_os = "linux")))]
        let codes: &[i32] = &[libc::EACCES, libc::EPERM];
        #[cfg(not(unix))]
        let codes: &[i32] = &[];
        for raw in std::iter::once(None).chain(codes.iter().copied().map(Some)) {
            let make = || match raw {
                None => std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                Some(code) => std::io::Error::from_raw_os_error(code),
            };
            let denied = |_: &Path, _: &Path| Err(make());
            let dir = tempfile::TempDir::new().unwrap();
            let path = dir.path().join("mesh").join("transport.key");
            let created = create_seed_file_with(&path, &denied);
            assert!(
                matches!(
                    &created,
                    Err(KeyfileError::Io { path: p, source })
                        if source.kind() == make().kind()
                            && source.raw_os_error() == raw
                            && *p == path.display().to_string()
                ),
                "raw {raw:?}: {:?}",
                created.map(|s| s.is_some())
            );
            assert!(!path.exists(), "a key was written in place (raw {raw:?})");
            assert!(
                !path.with_extension("key.tmp").exists(),
                "a temp was left (raw {raw:?})"
            );
        }
    }

    /// When a removal after a failed step fails too, the error says which
    /// file was left and to delete it by hand, with the step's own cause
    /// underneath, at each place key creation removes a file it made: the
    /// temp after its own write fails, the temp after a link that fails
    /// closed, and the key itself after a write in place fails (the scoped
    /// review's finding 1 and its keyfile.rs:435). Unix only: a directory its
    /// owner cannot write is how the removal is made to fail, and root
    /// ignores the mode, so it skips. The mode is restored on every exit.
    #[cfg(unix)]
    #[test]
    fn a_failed_removal_after_a_failed_step_is_named_never_hidden() {
        use std::os::unix::fs::PermissionsExt;
        struct Writable<'a>(&'a Path);
        impl Drop for Writable<'_> {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(self.0, std::fs::Permissions::from_mode(0o700));
            }
        }
        // Root's own files are uid 0 (no `unsafe` geteuid in this crate).
        let probe = tempfile::NamedTempFile::new().unwrap();
        if std::os::unix::fs::MetadataExt::uid(&probe.as_file().metadata().unwrap()) == 0 {
            eprintln!("SKIP: root ignores the directory's mode");
            return;
        }
        let full = "no space left on the test's disk";
        let refused = "a link the test refuses";
        for row in [
            "the temp's write",
            "a link that fails closed",
            "the write in place",
            "a temp already gone",
        ] {
            let dir = tempfile::TempDir::new().unwrap();
            let mesh = dir.path().join("mesh");
            std::fs::create_dir_all(&mesh).unwrap();
            let _writable = Writable(&mesh);
            let path = mesh.join("transport.key");
            let tmp = path.with_extension("key.tmp");
            let read_only =
                || std::fs::set_permissions(&mesh, std::fs::Permissions::from_mode(0o500));
            let writes = std::cell::Cell::new(0);
            let write = |file: &mut std::fs::File, bytes: &[u8]| {
                writes.set(writes.get() + 1);
                if row == "a temp already gone" && writes.get() == 1 {
                    std::fs::remove_file(&tmp)?;
                    return Err(std::io::Error::other(full));
                }
                let failing = match row {
                    "the temp's write" => writes.get() == 1,
                    "the write in place" => writes.get() == 2,
                    _ => false,
                };
                if failing {
                    file.write_all(&bytes[..bytes.len() / 2])?;
                    read_only()?;
                    return Err(std::io::Error::other(full));
                }
                write_and_sync(file, bytes)
            };
            let link = |from: &Path, to: &Path| match row {
                "a link that fails closed" => {
                    read_only()?;
                    Err(std::io::Error::other(refused))
                }
                "the write in place" => Err(std::io::Error::from_raw_os_error(libc::ENOTSUP)),
                _ => std::fs::hard_link(from, to),
            };
            let created = create_seed_file_seams(&path, &link, &write);
            let (left, cause, named) = match row {
                "the temp's write" | "a temp already gone" => (&tmp, full, &tmp),
                "a link that fails closed" => (&tmp, refused, &path),
                _ => (&path, full, &path),
            };
            let text = match &created {
                Err(e @ KeyfileError::Io { path: p, .. }) => {
                    assert_eq!(*p, named.display().to_string(), "{row}: {e}");
                    e.to_string()
                }
                other => panic!("{row}: {:?}", other.as_ref().map(|s| s.is_some())),
            };
            if row == "a temp already gone" {
                // Already gone: not left, so the cause alone, no clause.
                assert!(text.contains(cause), "{row}: {text}");
                assert!(!text.contains("was left"), "{row}: {text}");
                assert!(!tmp.exists() && !path.exists(), "{row}: {text}");
                continue;
            }
            let clause = format!("{} was left, since removing it failed (", left.display());
            let at_left = text
                .find(&clause)
                .unwrap_or_else(|| panic!("{row}: {text}"));
            let at_hand = text
                .find("); delete it by hand: ")
                .unwrap_or_else(|| panic!("{row}: {text}"));
            let at_cause = text.find(cause).unwrap_or_else(|| panic!("{row}: {text}"));
            assert!(at_left < at_hand && at_hand < at_cause, "{row}: {text}");
            assert!(
                left.exists(),
                "{row}: the error says {} was left, but it is gone",
                left.display()
            );
            if row != "the write in place" {
                assert!(!path.exists(), "{row}: a key was placed");
            }
        }
    }

    /// A key file cut short (a write that did not finish) is refused by the
    /// load path as malformed, and left as it is: never read, never replaced.
    #[test]
    fn a_torn_key_file_is_refused_and_left_alone() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("transport.key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .unwrap();
        }
        #[cfg(windows)]
        drop(proxenos_ipc::create_owner_only_file(&path).unwrap());
        std::fs::write(&path, "0123abcd").unwrap();
        assert!(matches!(
            load_or_create_transport_key(&path),
            Err(KeyfileError::Malformed { .. })
        ));
        assert!(matches!(
            load_or_create_capability_key(&path),
            Err(KeyfileError::Malformed { .. })
        ));
        assert_eq!(std::fs::read(&path).unwrap(), b"0123abcd");
    }

    /// A dangling link at either key's name is refused once, never retried,
    /// and left as it was.
    #[cfg(unix)]
    #[test]
    fn a_dangling_key_link_is_refused_not_retried() {
        let dir = tempfile::TempDir::new().unwrap();
        let mesh = dir.path().join("mesh");
        std::fs::create_dir_all(&mesh).unwrap();
        for name in ["transport.key", "capability.key"] {
            let path = mesh.join(name);
            std::os::unix::fs::symlink(dir.path().join("nowhere"), &path).unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let p = path.clone();
            std::thread::spawn(move || {
                let r = if p.ends_with("transport.key") {
                    load_or_create_transport_key(&p).err()
                } else {
                    load_or_create_capability_key(&p).err()
                };
                let _ = tx.send(matches!(r, Some(KeyfileError::NotAKeyFile { .. })));
            });
            let refused = rx.recv_timeout(std::time::Duration::from_secs(5));
            assert_eq!(
                refused,
                Ok(true),
                "{name}: not refused as NotAKeyFile within 5 s"
            );
            assert!(
                std::fs::symlink_metadata(&path)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
            assert!(
                !path.with_extension("key.tmp").exists(),
                "{name}: a temp was left"
            );
        }
    }
}
