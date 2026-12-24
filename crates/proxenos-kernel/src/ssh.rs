// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The kernel's outbound ssh seam (gortyn/2.1 P2-2): the [`SshDialer`]
//! trait the daemon implements over its mesh supervisor's `SshClient` and
//! installs into [`crate::Kernel::ssh_dialer`] after mesh startup — the
//! `peer_audit` idiom, in its own per-plane module (the 2.2 IPC door grows
//! `dispatch/ssh.rs` beside it).
//!
//! The kernel side stays mesh-free: no iroh, no ALPN — and unlike the stoa
//! seam there is no capability key ANYWHERE in an ssh dial (admission
//! authority lives on the target, whose plane judges the dialer's device
//! uuid at admission; the wire carries no envelope). Hence no
//! `outbound_ready` and no mint-shaped error variants.

use async_trait::async_trait;
use proxenos_types::{SandboxId, SessionId, UserId};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The dial's stream bound — the kernel's OWN trait, not the transport
/// crate's `MeshStream`, because that seam is `mesh`-feature-gated and this
/// module compiles in the no-mesh build too (the opt-out lane; the seam is
/// simply never SET there). The bound is identical, so any transport stream
/// — and the daemon's counting guard around one — boxes into it via the
/// blanket impl.
pub trait SshStream: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> SshStream for T {}

/// Why an outbound ssh dial failed — [`crate::stoa::PeerAuditError`]'s shape
/// minus the mint variants (see the module docs). The 2.2 dispatch arm maps
/// these onto the eight wire error codes (no new codes, the standing rule):
/// `UnknownPeer` → `not_found`, `Unavailable` → `unavailable`, `Refused` →
/// `permission_denied`, `Protocol` → `internal`.
#[derive(Debug)]
pub enum SshDialError {
    /// The named peer device is not in this seat's installed authorized set.
    UnknownPeer(String),
    /// The mesh/peer is unreachable (dial failure, timeout, supervisor
    /// stopped, or mesh off on this seat).
    Unavailable(String),
    /// The target refused admission; carries the append-only denial reason
    /// VERBATIM (future/0096 — the door relays it unedited).
    Refused(String),
    /// A structural fault — a protocol violation, including the
    /// empty-host_keys version-skew refusal (the P2-4 dialer half).
    Protocol(String),
}

/// What a successful dial returns: the RAW admitted stream — already
/// wrapped in the daemon's flow-audit close guard, so dropping it lands the
/// `ssh.stream_closed` row — and the target's pin material (non-empty by
/// construction: an empty set refused pre-splice inside the mesh leg).
pub struct SshDialed {
    /// The admitted stream, raw both ways from byte 0. The caller pumps —
    /// proxd never terminates SSH.
    pub stream: Box<dyn SshStream>,
    /// The target's sshd host public keys, one `"<type> <base64>"` line per
    /// key — the 2.2 pin store's input.
    pub host_keys: Vec<String>,
}

/// The LOCAL principal driving one dial — the dialed-side
/// `ssh.stream_closed` row's actor columns, never on the wire: the target
/// attributes the dialer by its device uuid from its own admission snapshot,
/// not by anything the dialer asserts.
///
/// The host door (tag 102) supplies its session's user and session and no
/// sandbox; the egress branch (gortyn/5.3 P5-4) supplies the sandbox's owner,
/// its registered session and the sandbox itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SshDialActor {
    /// The user the dial acts for.
    pub user: Option<UserId>,
    /// The session driving the dial.
    pub session: Option<SessionId>,
    /// The sandbox the dial is for; `None` on the host door.
    pub sandbox: Option<SandboxId>,
}

/// The outbound ssh seam: implemented by the daemon over the mesh
/// supervisor's `SshClient` and installed into
/// [`crate::Kernel::ssh_dialer`] after mesh startup. Never set when mesh is
/// off; the 2.2 dispatch arm answers `unavailable` then.
#[async_trait]
pub trait SshDialer: Send + Sync {
    /// Open one admitted ssh stream to `target_service` on
    /// `peer_device_uuid` (a live outbound connection is reused when the
    /// supervisor's registry holds one).
    ///
    /// `actor` is the LOCAL principal driving the dial (the doors supply the
    /// real caller; tests synthesize one) — see [`SshDialActor`].
    ///
    /// `slot` is a caller-held bound on concurrent streams — the egress
    /// branch's caps, per sandbox (gortyn/5.3 P5-7) and per target seat
    /// (`future/0165`); the host door has none. It
    /// belongs to the dial's WORK, not to the caller (the Codex review's Q1):
    /// an implementation drops it at once if the call is cancelled before the
    /// dial is enqueued, and otherwise moves it into whatever outlives the
    /// caller — the detached post-enqueue work, then the returned stream — so
    /// it is released only when the dial fails or that stream (even one a
    /// cancelled caller orphaned) drops.
    async fn open_ssh(
        &self,
        peer_device_uuid: String,
        target_service: String,
        actor: SshDialActor,
        slot: Option<proxenos_sandbox::egress::MeshStreamSlot>,
    ) -> Result<SshDialed, SshDialError>;
}

// =============================================================================
// The host-key pin store (gortyn/2.2 P2-11)
// =============================================================================

/// The state-dir subdirectory the pin store lives in (`<state_dir>/ssh/`).
pub const SSH_STATE_SUBDIR: &str = "ssh";
/// The pin file's name under [`SSH_STATE_SUBDIR`]. OpenSSH known_hosts
/// format — see [`SshPinStore`].
pub const SSH_PIN_FILE: &str = "host-pins";
/// The known_hosts host token the store writes for a seat: `<uuid>.mesh`,
/// the same token the operator's `ssh` searches for.
const MESH_SUFFIX: &str = ".mesh";
/// The `pinned_at` a hand-authored entry reports when its timestamp
/// comment is absent (the daemon always writes one).
const PINNED_AT_UNKNOWN: &str = "unknown";
/// The most host keys ONE target may serve. sshd serves one key per
/// `HostKey` type and a stock build carries three (rsa, ecdsa, ed25519), so
/// sixteen is generous.
///
/// The ceiling exists because the served set's only OTHER bound is the mesh
/// decision frame's 4 MiB cap (`proxenos_mesh::coord::MAX_FRAME_LEN`): an
/// admitted target could otherwise persist megabytes of well-formed lines
/// under its own uuid, and every later dial and tag-103 read re-parses the
/// whole file — all seats — under this store's process-wide mutex.
pub const MAX_SERVED_KEYS: usize = 16;
/// The most bytes ONE served `"<type> <base64>"` line may carry. A
/// 16384-bit RSA public key — the largest `ssh-keygen` will generate — is
/// ~2.8 KiB in base64, so 16 KiB leaves room for a key type OpenSSH has not
/// shipped yet. Same rationale as [`MAX_SERVED_KEYS`].
pub const MAX_SERVED_KEY_BYTES: usize = 16 * 1024;

/// The verdict of [`SshPinStore::pin_or_verify`] — the node.rs pin-file
/// table (PRD decision 4): first connect pins; a later mismatch is a hard
/// error naming the seat, refused PRE-SPLICE; operator removal of the
/// entry re-pins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinVerdict {
    /// No entry existed: the served set is now pinned. Proceed.
    Pinned,
    /// The served set equals the pinned set. Proceed.
    Verified,
    /// The served set differs from the pinned set (any rotation, addition
    /// or removal — exact set equality). The caller refuses the dial.
    Mismatch {
        /// When the conflicting entry was pinned (RFC 3339, or `unknown`
        /// for a hand-authored entry without its timestamp comment).
        pinned_at: String,
    },
}

/// The verdict of [`SshPinStore::verify_only`] — the egress branch's
/// host-key check (gortyn/5.2 P5-3a). Unlike [`PinVerdict`] there is no
/// `Pinned`: trust in a seat's host key is created only by an operator action
/// on the host (the tag-102 door's first-contact pin, PRD decision 4), so the
/// branch reports an absent pin and never writes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinCheck {
    /// The served set equals the pinned set.
    Verified,
    /// The served set differs from the pinned set (exact set equality, as
    /// [`PinVerdict::Mismatch`]).
    Mismatch {
        /// When the conflicting entry was pinned (RFC 3339, or `unknown`).
        pinned_at: String,
    },
    /// The store holds no entry for the seat, or there is no pin file at
    /// all. NEVER a read or parse fault: those are `Err`.
    Unpinned,
}

/// Why the pin store could not answer safely. Every variant is a pre-switch
/// fault the door maps to `internal` — a pin store that cannot be read is
/// never "no pin", and malformed peer material is never persisted
/// (fail-closed rather than silently re-pinning or poisoning the file).
#[derive(Debug, thiserror::Error)]
pub enum PinError {
    /// Filesystem I/O on the pin file or its directory.
    #[error("ssh host-key pin store fault at {path}: {source}")]
    Io {
        /// The path the operation was against.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The dial handed over no host keys. Defensive: the mesh leg already
    /// refuses an empty acceptance as version skew.
    #[error("the target served no host keys; nothing to pin")]
    EmptyServedSet,
    /// One peer-provided host-key line was not exactly `"<type> <base64>"`.
    /// The position is safe to report; the untrusted line itself is not.
    #[error(
        "target served malformed ssh host key at position {position}; expected <type> <base64>"
    )]
    MalformedServedKey {
        /// 1-based position in the served key list.
        position: usize,
    },
    /// The target served more lines than [`MAX_SERVED_KEYS`]. Refused
    /// before the store lock, so nothing is read or written.
    #[error("target served {count} ssh host keys; at most {MAX_SERVED_KEYS} are accepted")]
    TooManyServedKeys {
        /// How many lines the target served.
        count: usize,
    },
    /// One peer-provided line was longer than [`MAX_SERVED_KEY_BYTES`].
    /// Only the position and the length are reported — never the bytes.
    #[error(
        "target served an oversize ssh host key at position {position}: {bytes} bytes exceeds \
         the {MAX_SERVED_KEY_BYTES}-byte maximum"
    )]
    OversizeServedKey {
        /// 1-based position in the served key list.
        position: usize,
        /// The offending line's length in bytes.
        bytes: usize,
    },
    /// A non-comment line that is not `<uuid>.mesh <type> <base64>`.
    #[error("malformed ssh host-key pin file {path} at line {line}")]
    Malformed {
        /// The pin file.
        path: PathBuf,
        /// 1-based line number.
        line: usize,
    },
    /// The pin timestamp could not be formatted (never expected).
    #[error("pin timestamp: {0}")]
    Time(#[from] time::error::Format),
}

/// One seat's pinned entry: the canonical key set and when it was pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PinEntry {
    pinned_at: String,
    /// Sorted, deduplicated `"<type> <base64>"` lines.
    keys: Vec<String>,
}

/// The parsed pin file: canonical device uuid → entry.
#[derive(Debug, Default, PartialEq, Eq)]
struct PinFile {
    entries: BTreeMap<String, PinEntry>,
}

/// The daemon-owned host-key pin store — `<state_dir>/ssh/host-pins` in
/// OpenSSH known_hosts format (PRD decision 4; the format is a recorded
/// deviation from the phase plan's `host-pins.toml`: one whitespace parser,
/// no serde in the kernel, and the operator's re-pin remedy is stock
/// `ssh-keygen -R <uuid>.mesh -f <path>`).
///
/// ```text
/// # proxd ssh host-key pins (OpenSSH known_hosts format). The daemon owns this file.
/// # Re-pin a seat whose sshd host keys rotated: ssh-keygen -R <uuid>.mesh -f <this path>
/// # pinned <uuid>.mesh 2026-08-24T10:00:00Z
/// <uuid>.mesh ssh-ed25519 AAAA...
/// ```
///
/// Semantics: keyed by the target's `device_uuid` (the cert-bound identity,
/// stable across transport-key rotation); the pin material is PUBLIC host
/// keys only, learned from `SshAccepted.host_keys` under channel auth.
/// Every call re-reads the file under one process-wide mutex, so an
/// operator's manual removal is honoured without a restart; writes are
/// atomic (tmp + rename), the directory 0700 and the file 0600 on Unix
/// (owner-only DACL on Windows). Unset on a kernel — `Kernel::ssh_pins`
/// absent — means the ssh doors answer `unavailable`, never "skip pinning".
pub struct SshPinStore {
    path: PathBuf,
    lock: std::sync::Mutex<()>,
    /// [`Self::device_for_hostkey`]'s fingerprint index, keyed by the exact
    /// pin-file TEXT it was built from. See that method for why.
    hostkey_index: std::sync::Mutex<Option<HostkeyIndex>>,
}

/// A fingerprint -> unique owning seat map, built from one pin-file text.
/// `None` marks a fingerprint more than one seat pins (ambiguous: no owner).
struct HostkeyIndex {
    text: String,
    owners: std::collections::HashMap<
        proxenos_ssh_agent_broker::fingerprint::Fingerprint,
        Option<String>,
    >,
}

impl SshPinStore {
    /// A store rooted at `<state_dir>/ssh/host-pins`. Nothing is created
    /// until the first pin.
    pub fn new(state_dir: &Path) -> Self {
        Self {
            path: state_dir.join(SSH_STATE_SUBDIR).join(SSH_PIN_FILE),
            lock: std::sync::Mutex::new(()),
            hostkey_index: std::sync::Mutex::new(None),
        }
    }

    /// The pin file's path — named in the mismatch refusal so the operator
    /// knows what to `ssh-keygen -R` against.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The node.rs table: pin on first connect, verify thereafter, refuse a
    /// mismatch. `served` is the target's `"<type> <base64>"` set exactly as
    /// the dial handed it over; order and duplicates are irrelevant.
    pub fn pin_or_verify(
        &self,
        device_uuid: &str,
        served: &[String],
    ) -> Result<PinVerdict, PinError> {
        let served = canonical_key_set(served)?;
        if served.is_empty() {
            return Err(PinError::EmptyServedSet);
        }
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut file = self.read_file()?;
        match file.entries.get(device_uuid) {
            Some(entry) if entry.keys == served => Ok(PinVerdict::Verified),
            Some(entry) => Ok(PinVerdict::Mismatch {
                pinned_at: entry.pinned_at.clone(),
            }),
            None => {
                let pinned_at = time::OffsetDateTime::now_utc()
                    .format(&time::format_description::well_known::Rfc3339)?;
                file.entries.insert(
                    device_uuid.to_owned(),
                    PinEntry {
                        pinned_at,
                        keys: served,
                    },
                );
                self.write_file(&file)?;
                Ok(PinVerdict::Pinned)
            }
        }
    }

    /// Verify `served` against the seat's pin WITHOUT ever writing
    /// (gortyn/5.2 P5-3a): no file is created when absent and no line is
    /// appended — the one behaviour in which the egress branch's trust
    /// policy differs from the host door's [`Self::pin_or_verify`].
    ///
    /// It shares that method's served-key validation (empty, malformed and
    /// over-size sets stay errors, refused before the lock) and its key-set
    /// canonicalizer, and reads the current store under the same mutex, so
    /// an operator's removal is seen at once. No entry, or no file, is
    /// [`PinCheck::Unpinned`]; an unreadable or malformed store is an error,
    /// never `Unpinned` (the Codex review's F3).
    pub fn verify_only(&self, device_uuid: &str, served: &[String]) -> Result<PinCheck, PinError> {
        let served = canonical_key_set(served)?;
        if served.is_empty() {
            return Err(PinError::EmptyServedSet);
        }
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let file = self.read_file()?;
        Ok(match file.entries.get(device_uuid) {
            Some(entry) if entry.keys == served => PinCheck::Verified,
            Some(entry) => PinCheck::Mismatch {
                pinned_at: entry.pinned_at.clone(),
            },
            None => PinCheck::Unpinned,
        })
    }

    /// The pinned `"<type> <base64>"` lines for a seat — the tag-103 read's
    /// key-only payload. The current client renders each as an invocation-local
    /// wildcard line after querying this exact device UUID. Empty = no pin yet,
    /// which is a state, never an error.
    pub fn pinned_keys(&self, device_uuid: &str) -> Result<Vec<String>, PinError> {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let file = self.read_file()?;
        Ok(file
            .entries
            .get(device_uuid)
            .map(|e| e.keys.clone())
            .unwrap_or_default())
    }

    /// Optional audit decoration: identify a unique seat whose pinned public
    /// key has this fingerprint. Ambiguous keys name no seat. This read never
    /// creates or updates a pin and must never authorize a signing request.
    ///
    /// Called for every decorated agent row, on BOTH seats of a crossing and
    /// ahead of the reply, so it must not re-decode and re-hash every pinned
    /// key each time (gortyn/4.6 review F-106). The file is still read on
    /// every call — a pin written or edited by anyone is seen at once — but
    /// the fingerprint index is rebuilt only when the TEXT differs from the
    /// one it was built from. Keyed on content rather than mtime, so the
    /// answer is exactly what a fresh walk of the same text would give.
    pub fn device_for_hostkey(
        &self,
        fingerprint: &proxenos_ssh_agent_broker::fingerprint::Fingerprint,
    ) -> Result<Option<String>, PinError> {
        use base64::Engine as _;
        use proxenos_ssh_agent_broker::fingerprint::Fingerprint;

        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let text = match read_pin_text(&self.path) {
            Ok(text) => text,
            // No pin file is no pins: nothing to own the key.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(PinError::Io {
                    path: self.path.clone(),
                    source,
                });
            }
        };
        let mut index = self.hostkey_index.lock().unwrap_or_else(|e| e.into_inner());
        if index.as_ref().is_none_or(|built| built.text != text) {
            let file = parse_pin_file(&text).map_err(|line| PinError::Malformed {
                path: self.path.clone(),
                line,
            })?;
            let mut owners = std::collections::HashMap::new();
            for (device, entry) in file.entries {
                for line in &entry.keys {
                    let Some((_, encoded)) = line.split_once(' ') else {
                        continue;
                    };
                    let Ok(blob) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
                        continue;
                    };
                    owners
                        .entry(Fingerprint::of_blob(&blob))
                        .and_modify(|owner: &mut Option<String>| {
                            // A second seat pinning the same key: no owner.
                            if owner.as_deref() != Some(device.as_str()) {
                                *owner = None;
                            }
                        })
                        .or_insert_with(|| Some(device.clone()));
                }
            }
            *index = Some(HostkeyIndex { text, owners });
        }
        Ok(index
            .as_ref()
            .and_then(|built| built.owners.get(fingerprint).cloned())
            .flatten())
    }

    fn read_file(&self) -> Result<PinFile, PinError> {
        match read_pin_text(&self.path) {
            Ok(text) => parse_pin_file(&text).map_err(|line| PinError::Malformed {
                path: self.path.clone(),
                line,
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(PinFile::default()),
            Err(source) => Err(PinError::Io {
                path: self.path.clone(),
                source,
            }),
        }
    }

    fn write_file(&self, file: &PinFile) -> Result<(), PinError> {
        write_atomic(&self.path, &render_pin_file(file)).map_err(|source| PinError::Io {
            path: self.path.clone(),
            source,
        })
    }
}

/// Canonicalize a served key set: whitespace-normalized `"<type> <base64>"`
/// lines, sorted and deduplicated. Empty lines vanish. Everything else is
/// refused BEFORE the store lock and before any read or write — a wrong
/// field count (naming the offender's 1-based position), a set over
/// [`MAX_SERVED_KEYS`], or a line over [`MAX_SERVED_KEY_BYTES`] — so peer
/// material can neither make the file unreadable nor grow it without bound.
fn canonical_key_set(served: &[String]) -> Result<Vec<String>, PinError> {
    if served.len() > MAX_SERVED_KEYS {
        return Err(PinError::TooManyServedKeys {
            count: served.len(),
        });
    }
    let mut keys = Vec::new();
    for (index, line) in served.iter().enumerate() {
        let position = index + 1;
        if line.len() > MAX_SERVED_KEY_BYTES {
            return Err(PinError::OversizeServedKey {
                position,
                bytes: line.len(),
            });
        }
        let mut fields = line.split_whitespace();
        let Some(key_type) = fields.next() else {
            continue;
        };
        let Some(key_b64) = fields.next() else {
            return Err(PinError::MalformedServedKey { position });
        };
        if fields.next().is_some() {
            return Err(PinError::MalformedServedKey { position });
        }
        keys.push(format!("{key_type} {key_b64}"));
    }
    keys.sort();
    keys.dedup();
    Ok(keys)
}

/// `<uuid>.mesh` → the canonical uuid string, or `None` for anything else.
fn mesh_host_uuid(host: &str) -> Option<String> {
    let bare = host.strip_suffix(MESH_SUFFIX)?;
    uuid::Uuid::parse_str(bare).ok().map(|u| u.to_string())
}

/// Parse the known_hosts-format pin file. Blank lines and comments are
/// skipped, except `# pinned <uuid>.mesh <ts>` which records the entry's
/// timestamp; every other line must be exactly `<uuid>.mesh <type>
/// <base64>`. `Err(line)` names the first malformed line (1-based) — the
/// caller fails closed on it.
fn parse_pin_file(text: &str) -> Result<PinFile, usize> {
    let mut keys: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut pinned_at: BTreeMap<String, String> = BTreeMap::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('#') {
            let mut fields = rest.split_whitespace();
            if fields.next() == Some("pinned")
                && let Some(host) = fields.next()
                && let Some(ts) = fields.next()
                && let Some(uuid) = mesh_host_uuid(host)
            {
                pinned_at.insert(uuid, ts.to_owned());
            }
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [host, key_type, key_b64] = fields[..] else {
            return Err(idx + 1);
        };
        let Some(uuid) = mesh_host_uuid(host) else {
            return Err(idx + 1);
        };
        keys.entry(uuid)
            .or_default()
            .push(format!("{key_type} {key_b64}"));
    }
    let entries = keys
        .into_iter()
        .map(|(uuid, mut keys)| {
            keys.sort();
            keys.dedup();
            let pinned_at = pinned_at
                .remove(&uuid)
                .unwrap_or_else(|| PINNED_AT_UNKNOWN.to_owned());
            (uuid, PinEntry { pinned_at, keys })
        })
        .collect();
    // Timestamps without key lines (an orphan comment `ssh-keygen -R`
    // leaves behind) are dropped: an entry IS its key lines.
    Ok(PinFile { entries })
}

/// Render the pin file: the header, then per seat (sorted) its timestamp
/// comment and key lines.
fn render_pin_file(file: &PinFile) -> String {
    let mut out = String::from(
        "# proxd ssh host-key pins (OpenSSH known_hosts format). The daemon owns this file.\n\
         # Re-pin a seat whose sshd host keys rotated: ssh-keygen -R <uuid>.mesh -f <this path>\n",
    );
    for (uuid, entry) in &file.entries {
        out.push_str(&format!(
            "# pinned {uuid}{MESH_SUFFIX} {}\n",
            entry.pinned_at
        ));
        for key in &entry.keys {
            out.push_str(&format!("{uuid}{MESH_SUFFIX} {key}\n"));
        }
    }
    out
}

/// Atomic owner-only write: `create_dir_all` (0700 on Unix), a fresh
/// `<name>.tmp` created exclusively (0600 on Unix, owner-only DACL on
/// Windows), written, synced, then renamed over the final path — the
/// `write_cached_voucher` precedent with the permission bits the store's
/// custody row requires.
fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("pin path has no parent"))?;
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let tmp = dir.join(format!("{SSH_PIN_FILE}.tmp"));
    match std::fs::remove_file(&tmp) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    #[cfg(unix)]
    let mut f = {
        use std::os::unix::fs::OpenOptionsExt as _;
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?
    };
    // Astra review A8-02: granting this daemon's account and SYSTEM, the
    // posture `read_pin_text` admits. The owner-granting create would grant
    // BUILTIN\Administrators when proxd runs elevated (the elevated token's
    // default owner), which the read refuses.
    #[cfg(windows)]
    let mut f = proxenos_ipc::create_custody_file(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

/// The pin file's text. On Windows the file, and `ssh\` holding it, are
/// judged in custody on the handle the bytes come from (Astra review A8-02):
/// a pin is what the `.mesh` host-key answer trusts, so a file another
/// account could write is refused, an `io::Error` the callers report as
/// [`PinError::Io`]. Absent is `NotFound` when `ssh\` is absent too or in
/// custody; beside an `ssh\` another account could delete from, it refuses
/// (a deleted pin file would read as no pins, and the next dial would pin
/// whatever key it is served). Off Windows it is the plain read. Not UTF-8 is
/// `InvalidData`, as `read_to_string` gave.
fn read_pin_text(path: &Path) -> std::io::Result<String> {
    let bytes = proxenos_ipc::read_trusted_file_and_dir(path)?;
    String::from_utf8(bytes).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod pin_tests {
    use super::*;

    const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    const OTHER: &str = "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e";
    const ED: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPinKeyOne";
    const RSA: &str = "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQPinKeyTwo";
    const ROTATED: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIRotatedKey";

    /// A store over a fresh state directory. On Windows the directory is
    /// taken into custody first (Astra review A8-02): the pin read refuses a
    /// file, or an `ssh\`, granting anyone but this account and SYSTEM, and a
    /// bare temporary directory carries the profile's entries (the CI lane's
    /// grant `BUILTIN\Administrators`).
    fn store() -> (tempfile::TempDir, SshPinStore) {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        proxenos_ipc::adopt_owner_only_dir(
            dir.path(),
            &proxenos_ipc::current_process_user_sid().unwrap(),
        )
        .unwrap();
        let store = SshPinStore::new(dir.path());
        (dir, store)
    }

    /// Astra review A8-02, on every lane: both pin reads go through
    /// `read_pin_text`, which reads through the custody reader, and the
    /// Windows write grants the account (`create_custody_file`), never the
    /// owner; no plain read of the pin file remains.
    #[test]
    fn the_pin_file_is_read_in_custody_and_written_granting_the_account() {
        let code: String = include_str!("ssh.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let production = code
            .split_once(concat!("#[cfg(test)]\n", "mod pin_tests {\n"))
            .expect("the test module")
            .0;
        assert_eq!(
            production
                .matches(concat!("match read_pin_text", "(&self.path) {"))
                .count(),
            2,
            "device_for_hostkey and read_file"
        );
        assert!(!production.contains("read_to_string(&self.path)"));
        assert!(!production.contains("fs::read(&self.path)"));
        let helper = production
            .split_once("fn read_pin_text(path: &Path) -> std::io::Result<String> {")
            .expect("the helper")
            .1
            .split_once("\n}\n")
            .unwrap()
            .0;
        assert!(
            helper.contains(concat!(
                "proxenos_ipc::read_trusted_file",
                "_and_dir(path)?"
            )),
            "{helper}"
        );
        assert!(production.contains(concat!(
            "let mut f = proxenos_ipc::create_custody",
            "_file(&tmp)?;"
        )));
        assert!(!production.contains(concat!("create_owner_only", "_file(&tmp)")));
    }

    /// Astra review A8-02, the Windows glue: a pin proxd wrote reads back; the
    /// same pin file granting another principal, or `ssh\` doing so, makes
    /// the pin read an I/O error carrying the custody refusal, never "no pin".
    #[cfg(windows)]
    #[test]
    fn a_pin_file_or_ssh_dir_granting_another_principal_refuses_the_read() {
        fn icacls(path: &Path, args: &[&str]) {
            let status = std::process::Command::new("icacls")
                .arg(path)
                .args(args)
                .stdout(std::process::Stdio::null())
                .status()
                .expect("INSTRUMENT: icacls runs");
            assert!(status.success(), "INSTRUMENT: icacls {args:?}");
        }
        let (_dir, store) = store();
        assert_eq!(
            store.pin_or_verify(SEAT, &served(&[ED])).unwrap(),
            PinVerdict::Pinned
        );
        assert_eq!(
            store.verify_only(SEAT, &served(&[ED])).unwrap(),
            PinCheck::Verified,
            "the written pin reads back in custody"
        );
        let ssh = store.path().parent().unwrap().to_path_buf();
        for granted in [store.path().to_path_buf(), ssh] {
            icacls(&granted, &["/grant", "*S-1-1-0:(W)"]);
            match store.verify_only(SEAT, &served(&[ED])) {
                Err(PinError::Io { source, .. }) => {
                    let refusal = proxenos_ipc::custody_refusal(&source)
                        .unwrap_or_else(|| panic!("not a custody refusal: {source}"));
                    assert_eq!(refusal.path, granted);
                }
                other => panic!(
                    "{}: expected a refused read, got {other:?}",
                    granted.display()
                ),
            }
            icacls(&granted, &["/remove:g", "*S-1-1-0"]);
        }
    }

    fn served(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn fingerprint_lookup_is_unique_read_only_and_tolerates_unusable_key_lines() {
        use base64::Engine as _;
        use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
        let (_dir, store) = store();
        let fp = Fingerprint::of_blob(b"public key blob");
        assert_eq!(store.device_for_hostkey(&fp).unwrap(), None);
        assert!(!store.path().exists());
        let key = format!(
            "ssh-ed25519 {}",
            base64::engine::general_purpose::STANDARD.encode(b"public key blob")
        );
        store
            .pin_or_verify(SEAT, &[key.clone(), "ssh-ed25519 invalid!".into()])
            .unwrap();
        let before = std::fs::read(store.path()).unwrap();
        assert_eq!(
            store.device_for_hostkey(&fp).unwrap().as_deref(),
            Some(SEAT)
        );
        assert_eq!(
            store
                .device_for_hostkey(&Fingerprint::of_blob(b"other"))
                .unwrap(),
            None
        );
        assert_eq!(std::fs::read(store.path()).unwrap(), before);
        store.pin_or_verify(OTHER, &[key]).unwrap();
        assert_eq!(
            store.device_for_hostkey(&fp).unwrap(),
            None,
            "a key shared by seats has no unique derived owner"
        );
        std::fs::write(store.path(), "malformed pin line\n").unwrap();
        assert!(store.device_for_hostkey(&fp).is_err());
        // An edit from OUTSIDE the store is seen at once, whatever was indexed
        // before (gortyn/4.6 review F-106: the index is keyed on the text).
        std::fs::write(store.path(), &before).unwrap();
        assert_eq!(
            store.device_for_hostkey(&fp).unwrap().as_deref(),
            Some(SEAT),
            "the index is rebuilt from the restored text"
        );
        // An EQUAL-LENGTH edit (one seat's uuid swapped for another's, the
        // file size unchanged) must change the answer too: the index is keyed
        // on the text itself, never on a length or an mtime (round 2).
        assert_eq!(SEAT.len(), OTHER.len(), "the swap keeps the length");
        let swapped = String::from_utf8(before.clone())
            .unwrap()
            .replace(SEAT, OTHER);
        assert_eq!(swapped.len(), before.len());
        std::fs::write(store.path(), &swapped).unwrap();
        assert_eq!(
            store.device_for_hostkey(&fp).unwrap().as_deref(),
            Some(OTHER),
            "the swapped owner is seen at once"
        );
        std::fs::remove_file(store.path()).unwrap();
        assert_eq!(store.device_for_hostkey(&fp).unwrap(), None);
    }

    #[test]
    fn first_connect_pins_and_the_file_is_known_hosts_format() {
        let (_dir, store) = store();
        assert_eq!(store.pinned_keys(SEAT).unwrap(), Vec::<String>::new());
        assert_eq!(
            store.pin_or_verify(SEAT, &served(&[RSA, ED])).unwrap(),
            PinVerdict::Pinned
        );
        let text = std::fs::read_to_string(store.path()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("# proxd ssh host-key pins"));
        assert!(lines[1].contains("ssh-keygen -R <uuid>.mesh"));
        assert!(
            lines[2].starts_with(&format!("# pinned {SEAT}.mesh 20")),
            "timestamp comment: {}",
            lines[2]
        );
        // Key lines are sorted: ssh-ed25519 < ssh-rsa.
        assert_eq!(lines[3], format!("{SEAT}.mesh {ED}"));
        assert_eq!(lines[4], format!("{SEAT}.mesh {RSA}"));
        assert_eq!(lines.len(), 5);
        assert_eq!(store.pinned_keys(SEAT).unwrap(), served(&[ED, RSA]));
    }

    #[test]
    fn a_matching_served_set_verifies_regardless_of_order_or_duplicates() {
        let (_dir, store) = store();
        store.pin_or_verify(SEAT, &served(&[ED, RSA])).unwrap();
        let before = std::fs::read_to_string(store.path()).unwrap();
        assert_eq!(
            store
                .pin_or_verify(SEAT, &served(&[RSA, ED, RSA, &format!("  {ED} ")]))
                .unwrap(),
            PinVerdict::Verified
        );
        assert_eq!(
            std::fs::read_to_string(store.path()).unwrap(),
            before,
            "a verify never rewrites the file"
        );
    }

    #[test]
    fn a_rotated_added_or_removed_key_is_a_mismatch_naming_pinned_at() {
        let (_dir, store) = store();
        store.pin_or_verify(SEAT, &served(&[ED, RSA])).unwrap();
        for (label, set) in [
            ("rotated", served(&[ROTATED, RSA])),
            ("added", served(&[ED, RSA, ROTATED])),
            ("removed", served(&[ED])),
        ] {
            match store.pin_or_verify(SEAT, &set).unwrap() {
                PinVerdict::Mismatch { pinned_at } => {
                    assert!(pinned_at.starts_with("20"), "{label}: {pinned_at}")
                }
                other => panic!("{label}: expected Mismatch, got {other:?}"),
            }
        }
        // The pin is untouched by a mismatch.
        assert_eq!(store.pinned_keys(SEAT).unwrap(), served(&[ED, RSA]));
    }

    #[test]
    fn removing_the_entry_re_pins_the_new_set_and_drops_the_orphan_comment() {
        let (_dir, store) = store();
        store.pin_or_verify(SEAT, &served(&[ED])).unwrap();
        // The operator's `ssh-keygen -R` shape: key lines gone, comment
        // left behind.
        let text = std::fs::read_to_string(store.path()).unwrap();
        let without_keys: String = text
            .lines()
            .filter(|l| !l.starts_with(&format!("{SEAT}.mesh ")))
            .map(|l| format!("{l}\n"))
            .collect();
        assert!(without_keys.contains("# pinned"));
        std::fs::write(store.path(), without_keys).unwrap();
        assert_eq!(store.pinned_keys(SEAT).unwrap(), Vec::<String>::new());
        assert_eq!(
            store.pin_or_verify(SEAT, &served(&[ROTATED])).unwrap(),
            PinVerdict::Pinned
        );
        let text = std::fs::read_to_string(store.path()).unwrap();
        assert_eq!(
            text.matches("# pinned").count(),
            1,
            "the orphan comment is dropped on rewrite: {text}"
        );
        assert_eq!(store.pinned_keys(SEAT).unwrap(), served(&[ROTATED]));
    }

    #[test]
    fn a_manual_removal_is_honoured_without_restart() {
        let (_dir, store) = store();
        store.pin_or_verify(SEAT, &served(&[ED])).unwrap();
        assert!(matches!(
            store.pin_or_verify(SEAT, &served(&[ROTATED])).unwrap(),
            PinVerdict::Mismatch { .. }
        ));
        std::fs::remove_file(store.path()).unwrap();
        // Same store instance, no restart: the re-read sees the removal.
        assert_eq!(
            store.pin_or_verify(SEAT, &served(&[ROTATED])).unwrap(),
            PinVerdict::Pinned
        );
    }

    #[test]
    fn an_empty_served_set_is_refused_and_pins_nothing() {
        let (_dir, store) = store();
        assert!(matches!(
            store.pin_or_verify(SEAT, &[]).unwrap_err(),
            PinError::EmptyServedSet
        ));
        assert!(matches!(
            store
                .pin_or_verify(SEAT, &served(&["", "   "]))
                .unwrap_err(),
            PinError::EmptyServedSet
        ));
        assert!(!store.path().exists());
    }

    /// Both malformed shapes — a THIRD field and a type with no base64 —
    /// are refused, each naming its own 1-based position. The offender sits
    /// at index 1 in both cases so the reported position is exactly 2: a
    /// position derived from the index by anything but `+ 1` (0, or the
    /// index itself) fails here, on BOTH refusal arms.
    #[test]
    fn a_malformed_served_key_is_refused_before_it_can_poison_the_store() {
        let (_dir, store) = store();
        let extra_field = format!("{ED} target-authored-comment");
        for malformed in [extra_field.as_str(), "ssh-ed25519"] {
            let err = store
                .pin_or_verify(SEAT, &served(&[RSA, malformed]))
                .unwrap_err();
            assert!(
                matches!(err, PinError::MalformedServedKey { position: 2 }),
                "served {malformed:?}: expected position 2, got {err:?}"
            );
            assert!(
                !store.path().exists(),
                "malformed peer material must not create a pin file"
            );
        }
    }

    /// The served-set ceiling is EXACTLY [`MAX_SERVED_KEYS`]: sixteen keys
    /// pin, seventeen refuse before the lock and write nothing. Without it
    /// the only bound on what one admitted target persists into the shared
    /// file is the mesh decision frame's 4 MiB cap.
    #[test]
    fn the_served_key_count_ceiling_is_exactly_sixteen() {
        let (_dir, store) = store();
        let keys: Vec<String> = (0..=MAX_SERVED_KEYS)
            .map(|i| format!("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPinKey{i:02}"))
            .collect();
        match store.pin_or_verify(SEAT, &keys).unwrap_err() {
            PinError::TooManyServedKeys { count } => assert_eq!(count, MAX_SERVED_KEYS + 1),
            other => panic!("expected TooManyServedKeys, got {other:?}"),
        }
        assert!(!store.path().exists(), "an over-ceiling set pins nothing");
        assert_eq!(
            store.pin_or_verify(SEAT, &keys[..MAX_SERVED_KEYS]).unwrap(),
            PinVerdict::Pinned
        );
        assert_eq!(store.pinned_keys(SEAT).unwrap().len(), MAX_SERVED_KEYS);
    }

    /// The per-key ceiling is EXACTLY [`MAX_SERVED_KEY_BYTES`]: a line of
    /// that length pins, one byte more refuses naming only its position and
    /// its length — never the peer's bytes.
    #[test]
    fn the_served_key_size_ceiling_is_exactly_sixteen_kib() {
        let (_dir, store) = store();
        let padded = |len: usize| format!("ssh-ed25519 {}", "A".repeat(len - "ssh-ed25519 ".len()));
        // The ceilings are pinned as LITERALS, not through the constants:
        // a test that only says "exactly the constant" moves with the
        // constant and cannot tell 16 KiB from a typo (the re-sweep's
        // `16 * 1024` -> `16 + 1024` survivor).
        assert_eq!(MAX_SERVED_KEY_BYTES, 16384);
        assert_eq!(MAX_SERVED_KEYS, 16);
        let over = padded(MAX_SERVED_KEY_BYTES + 1);
        let err = store
            .pin_or_verify(SEAT, &served(&[ED, &over]))
            .unwrap_err();
        match &err {
            PinError::OversizeServedKey { position, bytes } => {
                assert_eq!((*position, *bytes), (2, MAX_SERVED_KEY_BYTES + 1));
            }
            other => panic!("expected OversizeServedKey, got {other:?}"),
        }
        let rendered = err.to_string();
        assert!(
            !rendered.contains("AAAA"),
            "the peer's bytes must not be echoed: {rendered}"
        );
        assert!(!store.path().exists(), "an oversize key pins nothing");

        let at_bound = padded(MAX_SERVED_KEY_BYTES);
        assert_eq!(at_bound.len(), MAX_SERVED_KEY_BYTES);
        assert_eq!(
            store.pin_or_verify(SEAT, &served(&[&at_bound])).unwrap(),
            PinVerdict::Pinned
        );
        assert_eq!(store.pinned_keys(SEAT).unwrap(), served(&[&at_bound]));
    }

    #[test]
    fn a_malformed_line_fails_closed_naming_the_line() {
        let (_dir, store) = store();
        store.pin_or_verify(SEAT, &served(&[ED])).unwrap();
        let mut text = std::fs::read_to_string(store.path()).unwrap();
        text.push_str("not-a-mesh-host ssh-ed25519 AAAA\n");
        std::fs::write(store.path(), &text).unwrap();
        let expected_line = text.lines().count();
        for result in [
            store.pinned_keys(SEAT).map(|_| ()),
            store.pin_or_verify(SEAT, &served(&[ED])).map(|_| ()),
        ] {
            match result.unwrap_err() {
                PinError::Malformed { line, .. } => assert_eq!(line, expected_line),
                other => panic!("expected Malformed, got {other:?}"),
            }
        }
    }

    #[test]
    fn hand_authored_entries_parse_with_an_unknown_timestamp() {
        let (_dir, store) = store();
        std::fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        std::fs::write(store.path(), format!("{}.mesh {ED}\n", SEAT.to_uppercase())).unwrap();
        assert_eq!(store.pinned_keys(SEAT).unwrap(), served(&[ED]));
        assert_eq!(
            store.pin_or_verify(SEAT, &served(&[ROTATED])).unwrap(),
            PinVerdict::Mismatch {
                pinned_at: PINNED_AT_UNKNOWN.to_owned()
            }
        );
    }

    #[test]
    fn two_seats_coexist_in_one_file() {
        let (_dir, store) = store();
        store.pin_or_verify(SEAT, &served(&[ED])).unwrap();
        store.pin_or_verify(OTHER, &served(&[RSA])).unwrap();
        assert_eq!(store.pinned_keys(SEAT).unwrap(), served(&[ED]));
        assert_eq!(store.pinned_keys(OTHER).unwrap(), served(&[RSA]));
        assert_eq!(
            store.pin_or_verify(SEAT, &served(&[ED])).unwrap(),
            PinVerdict::Verified
        );
        assert_eq!(
            store.pin_or_verify(OTHER, &served(&[ED])).unwrap(),
            PinVerdict::Mismatch {
                pinned_at: store_pinned_at(&store, OTHER)
            }
        );
    }

    /// gortyn/5.2 P5-3a: `verify_only` answers every row and writes on NONE —
    /// the store's bytes are identical before and after each call, and an
    /// absent file stays absent (no file, no directory). A splice that routes
    /// it through `pin_or_verify` pins on the unpinned rows and reds the
    /// byte check.
    #[test]
    fn verify_only_answers_every_row_and_never_writes() {
        // (label, prepare the store, the served set, the expected answer).
        type Expect = fn(&Result<PinCheck, PinError>) -> bool;
        type Row<'a> = (&'a str, fn(&SshPinStore), Vec<String>, Expect);
        let pinned = |store: &SshPinStore| {
            store.pin_or_verify(SEAT, &served(&[ED, RSA])).unwrap();
        };
        let rows: Vec<Row> = vec![
            ("verified", pinned, served(&[RSA, ED, ED]), |r| {
                matches!(r, Ok(PinCheck::Verified))
            }),
            (
                "mismatch",
                pinned,
                served(&[ROTATED, RSA]),
                |r| matches!(r, Ok(PinCheck::Mismatch { pinned_at }) if pinned_at.starts_with("20")),
            ),
            (
                "another seat pinned",
                |store| {
                    store.pin_or_verify(OTHER, &served(&[ED])).unwrap();
                },
                served(&[ED]),
                |r| matches!(r, Ok(PinCheck::Unpinned)),
            ),
            (
                "absent file",
                |_| {},
                served(&[ED]),
                |r| matches!(r, Ok(PinCheck::Unpinned)),
            ),
            (
                "malformed store",
                |store| {
                    std::fs::create_dir_all(store.path().parent().unwrap()).unwrap();
                    std::fs::write(store.path(), "not a pin line\n").unwrap();
                },
                served(&[ED]),
                |r| matches!(r, Err(PinError::Malformed { line: 1, .. })),
            ),
            (
                "unreadable store",
                |store| std::fs::create_dir_all(store.path()).unwrap(),
                served(&[ED]),
                |r| matches!(r, Err(PinError::Io { .. })),
            ),
            (
                "empty served set",
                |_| {},
                served(&[]),
                |r| matches!(r, Err(PinError::EmptyServedSet)),
            ),
            (
                "malformed served key",
                |_| {},
                served(&["ssh-ed25519"]),
                |r| matches!(r, Err(PinError::MalformedServedKey { position: 1 })),
            ),
            (
                "too many served keys",
                |_| {},
                (0..=MAX_SERVED_KEYS)
                    .map(|i| format!("ssh-ed25519 KEY{i}"))
                    .collect(),
                |r| matches!(r, Err(PinError::TooManyServedKeys { .. })),
            ),
            (
                "an over-size served key",
                |_| {},
                vec![format!("ssh-ed25519 {}", "A".repeat(MAX_SERVED_KEY_BYTES))],
                |r| matches!(r, Err(PinError::OversizeServedKey { position: 1, .. })),
            ),
        ];
        for (label, prepare, set, expected) in rows {
            let (dir, store) = store();
            prepare(&store);
            let snapshot = |store: &SshPinStore| {
                (
                    std::fs::read(store.path()).ok(),
                    store.path().exists(),
                    dir.path().join(SSH_STATE_SUBDIR).exists(),
                )
            };
            let before = snapshot(&store);
            let answer = store.verify_only(SEAT, &set);
            assert!(expected(&answer), "{label}: got {answer:?}");
            assert_eq!(snapshot(&store), before, "{label}: the store never changes");
        }
    }

    fn store_pinned_at(store: &SshPinStore, uuid: &str) -> String {
        let text = std::fs::read_to_string(store.path()).unwrap();
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("# pinned {uuid}.mesh ")))
            .unwrap()
            .to_owned()
    }

    /// A pin PATH that cannot be read for any reason other than absence is
    /// an I/O fault — never "no pin" (fail-closed): a directory squatting on
    /// the path makes both doors refuse rather than silently re-pin.
    #[test]
    fn an_unreadable_pin_path_is_an_io_fault_not_no_pin() {
        let (_dir, store) = store();
        std::fs::create_dir_all(store.path()).unwrap();
        assert!(matches!(
            store.pinned_keys(SEAT).unwrap_err(),
            PinError::Io { .. }
        ));
        assert!(matches!(
            store.pin_or_verify(SEAT, &served(&[ED])).unwrap_err(),
            PinError::Io { .. }
        ));
    }

    /// A non-comment line with the wrong field count fails closed naming
    /// ITS line — the bad line sits in the middle so the number is not
    /// derivable from the line count.
    #[test]
    fn a_wrong_field_count_line_fails_closed_naming_its_line() {
        let (_dir, store) = store();
        std::fs::create_dir_all(store.path().parent().unwrap()).unwrap();
        std::fs::write(
            store.path(),
            format!("# header\n{SEAT}.mesh {ED}\ntwo fields\n{OTHER}.mesh {RSA}\n# trailer\n"),
        )
        .unwrap();
        match store.pinned_keys(SEAT).unwrap_err() {
            PinError::Malformed { line, .. } => assert_eq!(line, 3),
            other => panic!("expected Malformed, got {other:?}"),
        }
    }

    /// A stale `.tmp` that cannot be removed (a directory squats on it)
    /// surfaces the REMOVAL error — the write never proceeds to a later
    /// `create_new`, whose `AlreadyExists` would misdescribe the fault.
    #[test]
    fn an_unremovable_stale_tmp_surfaces_the_removal_error() {
        let (_dir, store) = store();
        let tmp = store
            .path()
            .parent()
            .unwrap()
            .join(format!("{SSH_PIN_FILE}.tmp"));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("squatter"), b"x").unwrap();
        match store.pin_or_verify(SEAT, &served(&[ED])).unwrap_err() {
            PinError::Io { source, .. } => assert_ne!(
                source.kind(),
                std::io::ErrorKind::AlreadyExists,
                "the removal error, not a later create error: {source}"
            ),
            other => panic!("expected Io, got {other:?}"),
        }
        assert!(!store.path().exists(), "nothing was pinned");
    }

    #[cfg(unix)]
    #[test]
    fn the_pin_dir_and_file_are_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let (_dir, store) = store();
        store.pin_or_verify(SEAT, &served(&[ED])).unwrap();
        let dir_mode = std::fs::metadata(store.path().parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        let file_mode = std::fs::metadata(store.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
        assert_eq!(file_mode, 0o600);
        assert!(
            !store.path().with_extension("tmp").exists()
                && !store
                    .path()
                    .parent()
                    .unwrap()
                    .join("host-pins.tmp")
                    .exists(),
            "no tmp file left behind"
        );
    }
}
