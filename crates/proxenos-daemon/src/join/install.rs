// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Installing the trust files, and removing them again (`proxd leave`), under
//! the ownership contract (choice G(b), rr-join-g-owns-1; the record's form
//! ruled as plan §B under rr-join-j2-plan-2 c1-c5).
//!
//! **The install record** (`<state_dir>/mesh/join-install.json`) is the durable
//! evidence of which destinations a join installed. It is written BEFORE any
//! trust file, says `installing` until both are in place and `installed`
//! after, and names (relative to the state directory) the two destinations
//! and every temporary name the join uses, so a leave after any interruption
//! knows exactly what may be the join's. It holds the root's full public key,
//! so a snapshot stays judgeable after the root file is gone, and this
//! machine's endpoint id. Public bytes only; never transmitted. Each
//! destination is MARKED in it only after this join's own link to it
//! succeeded: leave deletes only marked destinations, and a destination that
//! is present but unmarked refuses the whole leave (it may be another
//! program's, even with equal bytes).
//!
//! **The settings file** (`<state_dir>/join.toml`, `join_file.rs`) is written
//! last, over a completed install. The record gets it as a third entry, marked,
//! BEFORE the file is put in place, so a stop between the two leaves a mark with
//! no file, which leave accepts. The mark alone is the evidence: a file that no
//! longer reads is still the join's, since a start refused by it sends the person
//! to leave. A file there that no record names is never adopted, replaced or
//! deleted.
//!
//! **Custody.** Every file here is created owner-only from creation (Unix:
//! mode 0600 at `open(2)` in the 0700 mesh directory; Windows:
//! `create_custody_file`, the posture the daemon's trusted-file reader admits)
//! and read back with `proxenos_ipc::read_trusted_file_and_dir`, the
//! daemon's own reader for the root and snapshot. On Unix that reader judges
//! nothing itself (it is `std::fs::read`): there the custody is the 0700
//! state and mesh directories, prepared under the exclusion before anything
//! is read (c1). On Windows it judges the file's owner and DACL on the read
//! handle, and its directory.
//!
//! **No replace.** A trust file goes in by `hard_link(temp, destination)`,
//! which fails if the destination exists on both platforms. The first record
//! goes in the same way on Unix; on Windows it goes in by a rename that refuses
//! a taken name, because Windows can refuse to replace a freshly hard-linked
//! file while antivirus scans it. A file that appears after the checks (a
//! courier, a person) is never replaced (c2). A file system with no hard links
//! (FAT, exFAT) refuses the join by name at its first link: the record's on
//! Unix, before anything is installed; the root key's on Windows, when only the
//! join's own record and the root key's temp file are in place, which `proxd
//! leave` removes. A trust file never falls back to a rename or a copy (c3).
//! The one list that is replaced is a finished join's own `snapshot.bin`, by a
//! re-join's newer one ([`replace_snapshot`]); a list that a courier writes there
//! between the re-join's last look and its rename is replaced too.
//!
//! **Ownership** (G(b)): the root is the join's while its bytes equal the
//! recorded root; the snapshot is the join's while it verifies under the
//! recorded root (a membership update the courier wrote in place included).
//! A pathname or equal contents is never proof: with no record, an occupied
//! destination refuses. The one exception is what proxd keeps of its own,
//! the member list (`kept_list.rs`) and the grant set (`grants/kept.rs`),
//! whose names are proxd's: leave removes them by name, regular files only,
//! and a join refuses beside either.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::grants::{KEPT_SET_FILE, KEPT_SET_TEMP};
use crate::join_file::JOIN_FILE;
use crate::kept_list::{KEPT_LIST_FILE, KEPT_LIST_TEMP};

/// The trust files' names under `<state_dir>/mesh/` (the daemon's defaults,
/// `mesh.rs` `config_from_file`).
pub const ROOT_FILE: &str = "root-pub.sec1";
pub const SNAPSHOT_FILE: &str = "snapshot.bin";
/// The install record and the temporary name it is written through.
pub const RECORD_FILE: &str = "join-install.json";
pub const RECORD_TEMP: &str = "join-install.json.tmp";
const ROOT_TEMP: &str = "root-pub.sec1.join-tmp";
const SNAPSHOT_TEMP: &str = "snapshot.bin.join-tmp";
const SETTINGS_TEMP: &str = "join.toml.join-tmp";
/// The one version this build writes and reads.
const RECORD_VERSION: u32 = 2;

/// The installed root differs from the one this join received, or equals it and
/// no join record says that a join put it there ([`own_install`] takes the one
/// that a join did install).
#[derive(Debug, PartialEq, Eq)]
pub enum RootRefusal {
    /// The installed root's path, shown.
    SameRoot(String),
    /// The installed root's path, shown.
    DifferentRoot(String),
}

impl std::fmt::Display for RootRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RootRefusal::SameRoot(path) => write!(
                f,
                "this machine already has this mesh's root key installed ({path}), and no join \
                 record says this command put it there, so the join will not replace or adopt it. \
                 If it is not needed, move it away, then join again"
            ),
            RootRefusal::DifferentRoot(path) => write!(
                f,
                "this machine already belongs to another mesh: a different root key is \
                 installed ({path}). A machine belongs to one mesh at a time: run `proxd \
                 leave`, then join this one"
            ),
        }
    }
}

impl std::error::Error for RootRefusal {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Installing,
    Installed,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: u32,
    state: State,
    root_pub_hex: String,
    endpoint_id_hex: String,
    record_temp: String,
    files: Vec<RecordFile>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordFile {
    path: String,
    temp: String,
    /// Set only after this join's own link to `path` succeeded. Absent reads
    /// as false: a record without marks claims no destination.
    #[serde(default)]
    linked: bool,
}

impl Record {
    fn new(state: State, root_pub: &[u8], endpoint_id: &[u8; 32]) -> Self {
        Record {
            version: RECORD_VERSION,
            state,
            root_pub_hex: proxenos_types::hex(root_pub),
            endpoint_id_hex: proxenos_types::hex(endpoint_id),
            record_temp: rel(RECORD_TEMP),
            files: expected_files(false),
        }
    }

    /// Whether this record names the join's settings file.
    fn names_settings(&self) -> bool {
        self.files.iter().any(|f| f.path == JOIN_FILE)
    }
}

fn rel(name: &str) -> String {
    format!("mesh/{name}")
}

/// The files that a record names, none marked; `settings`: the settings file too.
fn expected_files(settings: bool) -> Vec<RecordFile> {
    let mut files = vec![
        RecordFile {
            path: rel(ROOT_FILE),
            temp: rel(ROOT_TEMP),
            linked: false,
        },
        RecordFile {
            path: rel(SNAPSHOT_FILE),
            temp: rel(SNAPSHOT_TEMP),
            linked: false,
        },
    ];
    if settings {
        files.push(RecordFile {
            path: JOIN_FILE.to_string(),
            temp: SETTINGS_TEMP.to_string(),
            linked: false,
        });
    }
    files
}

/// The points an install and the settings' write pass, in order: the test rigs
/// stop a join at each to prove what a later join and leave do after an
/// interruption there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Point {
    RecordTempWritten,
    Recorded,
    RootTempWritten,
    RootLinked,
    RootMarkTempWritten,
    RootMarked,
    RootTempRemoved,
    SnapshotTempWritten,
    SnapshotLinked,
    InstalledTempWritten,
    Installed,
    SnapshotTempRemoved,
    SettingsMarkTempWritten,
    SettingsMarked,
    SettingsTempWritten,
    SettingsPlaced,
}

/// The install's three seams: the link that places a trust file (and, except
/// on Windows, the first record), the write that fills and syncs each new
/// file, and a call after each [`Point`].
/// [`Seams::real`] is the join's; tests substitute one to stop the install at
/// a point, to change what the link meets, or to fail a write as a full disk
/// does.
pub struct Seams<'a> {
    pub link: &'a mut dyn FnMut(&Path, &Path) -> std::io::Result<()>,
    pub write: &'a mut dyn FnMut(&mut File, &[u8]) -> std::io::Result<()>,
    pub after: &'a mut dyn FnMut(Point) -> std::io::Result<()>,
}

impl Seams<'_> {
    /// Run `f` with the real seams: `std::fs::hard_link`, [`write_and_sync`],
    /// and no stop.
    pub fn real<T>(f: impl FnOnce(&mut Seams<'_>) -> T) -> T {
        let mut link = |from: &Path, to: &Path| std::fs::hard_link(from, to);
        let mut write = write_and_sync;
        let mut after = |_: Point| Ok(());
        f(&mut Seams {
            link: &mut link,
            write: &mut write,
            after: &mut after,
        })
    }
}

/// A refusal's account of what has not changed, true at its site: before
/// any exclusion is taken, nothing at all.
pub(crate) const NOTHING_CHANGED: &str = "nothing was changed";
/// After the exclusion has taken its locks and prepared the state directory
/// (its mode, the lock files): nothing the join installs or leave removes.
pub(crate) const NOTHING_INSTALLED_OR_REMOVED: &str = "nothing was installed or removed";

/// The destinations as the join and leave name them.
pub struct Paths {
    /// The state directory's mesh folder, holding every name below.
    mesh: PathBuf,
    /// This machine's transport key: its endpoint id must be the record's.
    transport_key: PathBuf,
    pub root: PathBuf,
    pub snapshot: PathBuf,
    pub record: PathBuf,
    pub record_temp: PathBuf,
    root_temp: PathBuf,
    snapshot_temp: PathBuf,
    /// The join's settings file, beside `config.toml`, and its temporary file.
    pub settings: PathBuf,
    settings_temp: PathBuf,
    /// proxd's own kept member list and its temporary file: never the join's,
    /// so no record names them. Their names are proxd's own.
    kept: PathBuf,
    kept_temp: PathBuf,
    /// proxd's own kept grant set and its temporary file, on the same terms.
    kept_set: PathBuf,
    kept_set_temp: PathBuf,
}

impl Paths {
    pub fn new(state_dir: &Path) -> Self {
        let mesh = state_dir.join("mesh");
        Paths {
            mesh: mesh.clone(),
            transport_key: mesh.join("transport.key"),
            root: mesh.join(ROOT_FILE),
            snapshot: mesh.join(SNAPSHOT_FILE),
            record: mesh.join(RECORD_FILE),
            record_temp: mesh.join(RECORD_TEMP),
            root_temp: mesh.join(ROOT_TEMP),
            snapshot_temp: mesh.join(SNAPSHOT_TEMP),
            settings: state_dir.join(JOIN_FILE),
            settings_temp: state_dir.join(SETTINGS_TEMP),
            kept: mesh.join(KEPT_LIST_FILE),
            kept_temp: mesh.join(KEPT_LIST_TEMP),
            kept_set: mesh.join(KEPT_SET_FILE),
            kept_set_temp: mesh.join(KEPT_SET_TEMP),
        }
    }

    /// The mesh folder is judged as itself before anything in it is read
    /// for ownership or written: a link to another directory (another seat's
    /// restored backup, say) would make every name below someone else's, and
    /// this machine's key read through it would vouch for that seat.
    /// `outcome` says truly what has not changed at the caller's site:
    /// [`NOTHING_CHANGED`] before any exclusion (identity),
    /// [`NOTHING_INSTALLED_OR_REMOVED`] after the exclusion has prepared the
    /// state directory (join, leave).
    pub(crate) fn mesh_is_a_directory(&self, outcome: &str) -> Result<()> {
        match std::fs::symlink_metadata(&self.mesh) {
            Ok(meta) if meta.is_dir() => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Ok(_) => bail!(
                "{} is a link or not a directory, so {outcome}: the mesh folder must be a real \
                 directory inside the state directory, not a link to another",
                self.mesh.display()
            ),
            Err(e) => Err(e)
                .with_context(|| format!("could not check {}, so {outcome}", self.mesh.display())),
        }
    }

    /// The by-hand removal, for every refusal that leaves it to the person:
    /// it names only `proved` files (proved to be this join's), or none, and
    /// says apart from them that proxd's own copies go with the member list.
    /// Left behind, either copy refuses the next join.
    pub fn by_hand(&self, proved: &[&PathBuf]) -> String {
        format!(
            "{}. proxd's own copies of the member list and of the grant set, {KEPT_LIST_FILE} \
             and {KEPT_SET_FILE}, go too if you remove the member list.",
            self.by_hand_files(proved)
        )
    }

    /// [`by_hand`](Self::by_hand)'s files alone.
    fn by_hand_files(&self, proved: &[&PathBuf]) -> String {
        if proved.is_empty() {
            return "Nothing here is proved to be this join's, so no file is named for removal: \
                    with the daemon stopped, check each file under the mesh directory, and \
                    join.toml beside config.toml, yourself before removing any"
                .to_string();
        }
        // Each path quoted (with escapes): a state directory named "seat, backup"
        // would otherwise read as two paths in this comma-separated list.
        let list: Vec<String> = proved.iter().map(|p| format!("{p:?}")).collect();
        let mesh = if proved
            .iter()
            .any(|p| **p == self.root || **p == self.snapshot)
        {
            ". Then remove the [mesh] table from config.toml, if it has one, or the daemon will \
             not start"
        } else {
            ""
        };
        format!(
            "To remove what is proved to be this join's, keep the daemon stopped and delete {}{mesh}",
            list.join(", ")
        )
    }
}

/// Read a trust-path file in custody: `Ok(None)` only when it is absent.
fn read_in_custody(path: &Path) -> Result<Option<Vec<u8>>> {
    match proxenos_ipc::read_trusted_file_and_dir(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("read {}", path.display())),
    }
}

/// Whether anything is at `path` itself: a symlink, dangling or not, counts.
fn exists(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e).with_context(|| format!("check {}", path.display())),
    }
}

/// Whether this machine's own finished join installed `received_root`, so that a
/// join on it again is a re-join. `false` leaves the answer to
/// [`check_destinations`]. A join that stopped part-way refuses, but for one that
/// was writing the settings file its record names; so does a settings file that the
/// record does not name. Nothing is changed.
pub fn own_install(paths: &Paths, received_root: &[u8], endpoint_id: &[u8; 32]) -> Result<bool> {
    paths.mesh_is_a_directory(NOTHING_INSTALLED_OR_REMOVED)?;
    if read_in_custody(&paths.root)?.is_none_or(|root| root != received_root)
        || !exists(&paths.record)?
    {
        return Ok(false);
    }
    for path in [
        &paths.record,
        &paths.root,
        &paths.snapshot,
        &paths.kept,
        &paths.settings,
        &paths.settings_temp,
    ] {
        if exists(path)? && !std::fs::symlink_metadata(path)?.file_type().is_file() {
            bail!(
                "{} is not a regular file (a link or a directory), so {NOTHING_INSTALLED_OR_REMOVED}",
                path.display()
            );
        }
    }
    let record = read_in_custody(&paths.record)?
        .context("the join record is gone")
        .and_then(|bytes| parse_record(&bytes))
        .with_context(|| {
            format!(
                "{} is not a join record this build reads, so {NOTHING_INSTALLED_OR_REMOVED}",
                paths.record.display()
            )
        })?;
    if record.root_pub_hex != proxenos_types::hex(received_root)
        || record.endpoint_id_hex != proxenos_types::hex(endpoint_id)
    {
        bail!(
            "{} is another join's record: it names another root key or another machine, so \
             {NOTHING_INSTALLED_OR_REMOVED}",
            paths.record.display()
        );
    }
    let mut left = None;
    if matches!(record.state, State::Installing) {
        left = Some(&paths.record);
    }
    for temp in [&paths.record_temp, &paths.root_temp, &paths.snapshot_temp] {
        if exists(temp)? {
            left = Some(temp);
        }
    }
    if let Some(left) = left {
        bail!(
            "a previous join on this machine was interrupted ({} is present): run `proxd \
             leave` first, then join again",
            left.display()
        );
    }
    // A temporary file that the record names is the join's own, from a write that
    // stopped: [`write_settings`] takes it away.
    for path in [&paths.settings, &paths.settings_temp] {
        if !record.names_settings() && exists(path)? {
            bail!(
                "{} is already present and no join record says this command put it there, so the \
                 join will not replace or adopt it. If it is not needed, move it away, then join \
                 again",
                path.display()
            );
        }
    }
    Ok(true)
}

/// The member lists on the machine, in custody: `snapshot.bin`, and the one that
/// proxd kept.
pub fn lists(paths: &Paths) -> Result<[Option<Vec<u8>>; 2]> {
    Ok([
        read_in_custody(&paths.snapshot)?,
        read_in_custody(&paths.kept)?,
    ])
}

/// A re-join's newer list over the join's own `snapshot.bin`, whole or not at all.
/// The record stands: leave judges the list by the recorded root.
pub fn replace_snapshot(paths: &Paths, snapshot: &[u8], seams: &mut Seams<'_>) -> Result<()> {
    write_new(&paths.snapshot_temp, snapshot, seams)?;
    (seams.after)(Point::SnapshotTempWritten)?;
    replace(&paths.snapshot_temp, &paths.snapshot)?;
    sync_dir(&paths.snapshot)
}

/// The join's checks before it installs anything (its caller holds the
/// exclusion): an installed root refuses as [`RootRefusal`]; an install
/// record, or any destination or temporary name occupied without one,
/// refuses naming what to do. Nothing is changed.
pub fn check_destinations(paths: &Paths, received_root: &[u8]) -> Result<()> {
    paths.mesh_is_a_directory(NOTHING_INSTALLED_OR_REMOVED)?;
    if let Some(installed) = read_in_custody(&paths.root)? {
        let shown = paths.root.display().to_string();
        return Err(if installed == received_root {
            RootRefusal::SameRoot(shown)
        } else {
            RootRefusal::DifferentRoot(shown)
        }
        .into());
    }
    // Only a regular file can be an interrupted join's record; anything else
    // there (a symlink, a directory) takes the generic refusal below.
    let interrupted =
        if std::fs::symlink_metadata(&paths.record).is_ok_and(|m| m.file_type().is_file()) {
            Some(&paths.record)
        } else if !exists(&paths.record)?
            && own_first_record(&paths.record_temp, this_endpoint(paths).as_deref())?
        {
            Some(&paths.record_temp)
        } else {
            None
        };
    if let Some(present) = interrupted {
        bail!(
            "a previous join on this machine was interrupted ({} is present): run `proxd \
             leave` first, then join again",
            present.display()
        );
    }
    for path in [&paths.kept, &paths.kept_temp] {
        if exists(path)? {
            bail!(
                "{} is there: a member list kept from an earlier mesh. Nothing was changed. \
                 Remove it by hand with the daemon stopped, then join again.",
                path.display()
            );
        }
    }
    for path in [&paths.kept_set, &paths.kept_set_temp] {
        if exists(path)? {
            bail!(
                "{} is there: a grant set kept from an earlier mesh. Nothing was changed. \
                 Remove it by hand with the daemon stopped, then join again.",
                path.display()
            );
        }
    }
    for (path, what) in [
        (&paths.record, "not a regular file"),
        (&paths.root, "a root key this command cannot read"),
        (&paths.snapshot, "a membership snapshot"),
        (&paths.record_temp, "a join record's temporary file"),
        (&paths.root_temp, "a join's temporary file"),
        (&paths.snapshot_temp, "a join's temporary file"),
        (&paths.settings, "a join's settings file"),
        (&paths.settings_temp, "a join's temporary file"),
    ] {
        if exists(path)? {
            bail!(
                "{} is already present ({what}) and no join record says this command put it \
                 there, so the join will not replace or adopt it. If it is not needed, move it \
                 away, then join again",
                path.display()
            );
        }
    }
    Ok(())
}

/// Install `root_pub` and `snapshot` (both already verified and confirmed)
/// with the record around them. On any failure after the record exists the
/// files placed so far stay for `proxd leave`, which the error names.
pub fn install(
    paths: &Paths,
    root_pub: &[u8],
    snapshot: &[u8],
    endpoint_id: &[u8; 32],
    seams: &mut Seams<'_>,
) -> Result<()> {
    let mut record = Record::new(State::Installing, root_pub, endpoint_id);
    write_record(
        paths,
        &record,
        true,
        seams,
        [Point::RecordTempWritten, Point::Recorded],
    )
    .context("write the join's install record")?;
    let placed = (|| -> Result<()> {
        // Each destination is marked in the record only after this join's own
        // link to it succeeded, and only then is its temp removed.
        place(
            &paths.root_temp,
            &paths.root,
            root_pub,
            [Point::RootTempWritten, Point::RootLinked],
            seams,
        )?;
        record.files[0].linked = true;
        write_record(
            paths,
            &record,
            false,
            seams,
            [Point::RootMarkTempWritten, Point::RootMarked],
        )
        .context("mark the root key in the join's install record")?;
        remove_temp(&paths.root_temp, &paths.root, Point::RootTempRemoved, seams)?;
        place(
            &paths.snapshot_temp,
            &paths.snapshot,
            snapshot,
            [Point::SnapshotTempWritten, Point::SnapshotLinked],
            seams,
        )?;
        record.files[1].linked = true;
        record.state = State::Installed;
        write_record(
            paths,
            &record,
            false,
            seams,
            [Point::InstalledTempWritten, Point::Installed],
        )
        .context("mark the join's install record complete")?;
        remove_temp(
            &paths.snapshot_temp,
            &paths.snapshot,
            Point::SnapshotTempRemoved,
            seams,
        )
    })();
    placed.context(
        "the join stopped part-way; nothing it placed is in use until the daemon starts: run \
         `proxd leave` to remove it, then join again",
    )
}

/// Write the join's settings file, the last of the join's writes: it turns the
/// mesh on. Its caller holds the exclusion and has checked `contents`. A failure
/// up to the rename leaves an earlier settings file as it was; if the sync after
/// it fails, the new file is in place but may not outlast a power cut.
pub fn write_settings(paths: &Paths, contents: &[u8], seams: &mut Seams<'_>) -> Result<()> {
    let bytes = read_in_custody(&paths.record)?
        .with_context(|| format!("{} is absent", paths.record.display()))?;
    let mut record = parse_record(&bytes)?;
    if record.names_settings() {
        // The join's own, from a write that stopped part-way.
        match std::fs::remove_file(&paths.settings_temp) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| format!("remove {}", paths.settings_temp.display()));
            }
            _ => {}
        }
    } else {
        if !matches!(record.state, State::Installed) {
            bail!("the join's trust files are not all in place");
        }
        for path in [&paths.settings, &paths.settings_temp] {
            if exists(path)? {
                bail!(
                    "{} is already present and no join record says this command put it there, \
                     so the join will not replace or adopt it. If it is not needed, move it \
                     away, then join again",
                    path.display()
                );
            }
        }
        record.files = expected_files(true);
        for file in &mut record.files {
            file.linked = true;
        }
        write_record(
            paths,
            &record,
            false,
            seams,
            [Point::SettingsMarkTempWritten, Point::SettingsMarked],
        )
        .context("name the settings file in the join's install record")?;
    }
    write_new(&paths.settings_temp, contents, seams)?;
    (seams.after)(Point::SettingsTempWritten)?;
    replace(&paths.settings_temp, &paths.settings)?;
    sync_dir(&paths.settings)?;
    (seams.after)(Point::SettingsPlaced)?;
    Ok(())
}

/// One trust file: an owner-only temp, written and synced, linked to its
/// destination (never replacing one). Its caller marks it, then removes the
/// temp ([`remove_temp`]).
fn place(
    temp: &Path,
    dest: &Path,
    bytes: &[u8],
    points: [Point; 2],
    seams: &mut Seams<'_>,
) -> Result<()> {
    write_new(temp, bytes, seams)?;
    (seams.after)(points[0])?;
    if let Err(e) = (seams.link)(temp, dest) {
        if e.kind() == std::io::ErrorKind::AlreadyExists {
            bail!(
                "{} appeared while this join was installing (another program wrote it); it \
                 was not replaced",
                dest.display()
            );
        }
        return Err(no_link(e, temp, dest));
    }
    (seams.after)(points[1])?;
    Ok(())
}

fn remove_temp(temp: &Path, dest: &Path, point: Point, seams: &mut Seams<'_>) -> Result<()> {
    std::fs::remove_file(temp).with_context(|| format!("remove {}", temp.display()))?;
    sync_dir(dest)?;
    (seams.after)(point)?;
    Ok(())
}

/// A link that failed other than "already exists": named by its cause.
fn no_link(e: std::io::Error, temp: &Path, dest: &Path) -> anyhow::Error {
    anyhow::Error::new(e).context(format!(
        "link {} to {}: the join needs a file system with hard links (FAT and exFAT have none) \
         and never falls back to a copy",
        temp.display(),
        dest.display()
    ))
}

fn write_record(
    paths: &Paths,
    record: &Record,
    first: bool,
    seams: &mut Seams<'_>,
    points: [Point; 2],
) -> Result<()> {
    let json = serde_json::to_vec(record).expect("the record always serializes");
    write_new(&paths.record_temp, &json, seams)?;
    (seams.after)(points[0])?;
    if first {
        // The first record never replaces a file: one written after the
        // checks is someone else's.
        if let Err(e) = place_first_record(paths, seams) {
            let err = if e.kind() == std::io::ErrorKind::AlreadyExists {
                anyhow::anyhow!(
                    "{} appeared after this join's checks (another program wrote it); it was \
                     not replaced. If it is not needed, move it away, then join again",
                    paths.record.display()
                )
            } else if cfg!(windows) {
                anyhow::Error::new(e).context(format!(
                    "rename {} to {}",
                    paths.record_temp.display(),
                    paths.record.display()
                ))
            } else {
                no_link(e, &paths.record_temp, &paths.record)
            };
            return Err(remove_after_failure(&paths.record_temp, err));
        }
        // A link leaves the temp's name behind; the rename took it.
        #[cfg(not(windows))]
        std::fs::remove_file(&paths.record_temp)
            .with_context(|| format!("remove {}", paths.record_temp.display()))?;
    } else {
        // Later writes replace only the join's own record.
        replace(&paths.record_temp, &paths.record)?;
    }
    sync_dir(&paths.record)?;
    (seams.after)(points[1])?;
    Ok(())
}

/// Give the first record its name, never replacing a file there (the module
/// docs say why the platforms differ).
#[cfg(not(windows))]
fn place_first_record(paths: &Paths, seams: &mut Seams<'_>) -> std::io::Result<()> {
    (seams.link)(&paths.record_temp, &paths.record)
}

#[cfg(windows)]
fn place_first_record(paths: &Paths, _seams: &mut Seams<'_>) -> std::io::Result<()> {
    proxenos_ipc::rename_new(&paths.record_temp, &paths.record)
}

/// Create `path` (it must not exist) owner-only from creation, write `bytes`,
/// and sync it. On a failed write or sync the file this call created is
/// removed: a half-written temp would block both `proxd leave` (it is not the
/// join's by its content) and a new join (it is present).
fn write_new(path: &Path, bytes: &[u8], seams: &mut Seams<'_>) -> Result<()> {
    let mut file = create_owner_only(path).with_context(|| format!("create {}", path.display()))?;
    let written = (seams.write)(&mut file, bytes);
    // Closed before anything else touches it: on Windows the creating handle
    // shares nothing, not even with this process's own by-name calls.
    drop(file);
    written.map_err(|e| {
        remove_after_failure(
            path,
            anyhow::Error::new(e).context(format!("write {}", path.display())),
        )
    })
}

/// Put `temp` in the place of the join's own file at `dest`. A temp left by a
/// failed rename would read as a join that stopped part-way, so it is removed.
fn replace(temp: &Path, dest: &Path) -> Result<()> {
    std::fs::rename(temp, dest).map_err(|e| {
        remove_after_failure(
            temp,
            anyhow::Error::new(e).context(format!("rename to {}", dest.display())),
        )
    })
}

/// Remove `path`, a temp this join created, after the step that failed with
/// `err`. A failed removal is never dropped: the person is told the file was
/// left and to delete it, and the failed step stays the cause underneath. A
/// temp already gone (NotFound) was not left, so nothing is added.
fn remove_after_failure(path: &Path, err: anyhow::Error) -> anyhow::Error {
    match std::fs::remove_file(path) {
        Ok(()) => err,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => err,
        Err(e) => err.context(format!(
            "{} was left, since removing it failed ({e}); delete it by hand",
            path.display()
        )),
    }
}

/// The real write: all of `bytes`, then a sync.
fn write_and_sync(file: &mut File, bytes: &[u8]) -> std::io::Result<()> {
    file.write_all(bytes).and_then(|()| file.sync_all())
}

#[cfg(unix)]
fn create_owner_only(path: &Path) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(windows)]
fn create_owner_only(path: &Path) -> std::io::Result<File> {
    proxenos_ipc::create_custody_file(path)
}

/// Make a create, link, rename or removal in `file`'s directory durable.
/// Windows has no directory handle to sync: its metadata is journaled.
fn sync_dir(file: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        let dir = file.parent().unwrap_or(Path::new("."));
        File::open(dir)
            .and_then(|d| d.sync_all())
            .with_context(|| format!("sync {}", dir.display()))?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

/// What `proxd leave` removed.
#[derive(Debug, PartialEq)]
pub struct Removed {
    pub files: Vec<PathBuf>,
}

/// `proxd leave`'s ownership checks and removals (its caller holds the
/// exclusion and has applied G1). Every destination is checked before any is
/// deleted; the record goes LAST, so a leave stopped part-way runs again.
pub fn leave(
    paths: &Paths,
    policy: proxenos_mesh_cert::VerifierPolicy,
    now_unix: u64,
) -> Result<Removed> {
    paths.mesh_is_a_directory(NOTHING_INSTALLED_OR_REMOVED)?;
    // Every name is judged as itself first: a link (even to a valid file) or
    // a directory at any of them is not the join's, and nothing is removed.
    // Only "absent" passes unjudged: any other lookup failure refuses, so a
    // later read cannot follow a link this check never saw.
    for path in [
        &paths.record,
        &paths.record_temp,
        &paths.root,
        &paths.snapshot,
        &paths.root_temp,
        &paths.snapshot_temp,
        &paths.kept,
        &paths.kept_temp,
        &paths.kept_set,
        &paths.kept_set_temp,
        &paths.settings,
        &paths.settings_temp,
    ] {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if !meta.file_type().is_file() => bail!(
                "{} is present but is not a regular file (a link or a directory), so `proxd \
                 leave` removes nothing. If it is not needed, move it away, then run `proxd \
                 leave` again",
                path.display()
            ),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).with_context(|| {
                    format!(
                        "could not check {:?}, so `proxd leave` removes nothing",
                        path
                    )
                });
            }
            _ => {}
        }
    }
    let Some(bytes) = read_in_custody(&paths.record)? else {
        // Stopped before its first record was placed: the join's own temp,
        // judged by its content (this build's first record, nothing marked),
        // is all it can have left, so leave removes that and nothing else.
        let others = [
            &paths.root,
            &paths.snapshot,
            &paths.root_temp,
            &paths.snapshot_temp,
            &paths.kept,
            &paths.kept_temp,
            &paths.kept_set,
            &paths.kept_set_temp,
            &paths.settings,
            &paths.settings_temp,
        ];
        // A temp that might be this machine's first record cannot be judged
        // without this machine's key: say so, naming the key, rather than
        // report only that the record is absent.
        let mine = this_endpoint(paths);
        if mine.is_none() && exists(&paths.record_temp)? {
            bail!(
                "this machine's transport key ({}) could not be read, so `proxd leave` cannot \
                 tell whether {} is this machine's join record, and removes nothing. {}",
                paths.transport_key.display(),
                paths.record_temp.display(),
                paths.by_hand(&[])
            );
        }
        // A lookup that fails is an error, named, never "present" or "absent".
        let mut others_present = false;
        for p in others {
            others_present |= exists(p)?;
        }
        if own_first_record(&paths.record_temp, mine.as_deref())? && !others_present {
            std::fs::remove_file(&paths.record_temp)
                .with_context(|| format!("remove {}", paths.record_temp.display()))?;
            sync_dir(&paths.record_temp)?;
            return Ok(Removed {
                files: vec![paths.record_temp.clone()],
            });
        }
        bail!(
            "this machine has no join record ({} is absent), so `proxd leave` cannot tell which \
             trust files a join installed, and removes nothing. {}",
            paths.record.display(),
            paths.by_hand(&[])
        );
    };
    let record = parse_record(&bytes)
        .with_context(|| {
            format!(
                "{} is not a join record this build reads",
                paths.record.display()
            )
        })
        .with_context(|| format!("`proxd leave` removes nothing. {}", paths.by_hand(&[])))?;
    let root = decode_hex(&record.root_pub_hex)
        .filter(|r| r.len() == 65)
        .context("the join record's root key is malformed")?;
    // The record must be THIS machine's: a record of another seat of the same
    // mesh would vouch for files with the same root and a verifying snapshot.
    match this_endpoint(paths) {
        None => bail!(
            "this machine's transport key ({}) could not be read, so `proxd leave` cannot tell \
             whether {} is this machine's join record, and removes nothing. {}",
            paths.transport_key.display(),
            paths.record.display(),
            paths.by_hand(&[])
        ),
        Some(mine) if mine != record.endpoint_id_hex => bail!(
            "{} names a different endpoint id from this machine's transport key (it may be \
             another machine's record, or this machine's key was replaced after the join), so \
             `proxd leave` removes nothing. {}",
            paths.record.display(),
            paths.by_hand(&[])
        ),
        Some(_) => {}
    }
    // A temp beside the record is removed only if it holds a record this
    // build writes: a join stopped mid-rewrite. Anything else refuses first.
    if exists(&paths.record_temp)?
        && !read_in_custody(&paths.record_temp)?
            .and_then(|b| parse_record(&b).ok())
            .is_some_and(|t| {
                // The record's own temp (the first record, stopped between its
                // link and the temp's removal; on Windows one rename does both)
                // or its next step: never an earlier one, which no rewrite leaves.
                t.root_pub_hex == record.root_pub_hex
                    && t.endpoint_id_hex == record.endpoint_id_hex
                    && step(&t)
                        .zip(step(&record))
                        .is_some_and(|(t, r)| t == r || t == r + 1)
            })
    {
        bail!(
            "{} is present but is not a join record this build wrote, so `proxd leave` removes \
             nothing. If it is not needed, move it away, then run `proxd leave` again",
            paths.record_temp.display()
        );
    }

    // The record names the settings file before the join writes it, or its temp:
    // with a record that does not, neither can be the join's. Left there it would
    // stop the daemon's start once the root is gone, so the whole leave refuses.
    if !record.names_settings() {
        for path in [&paths.settings, &paths.settings_temp] {
            if exists(path)? {
                bail!(
                    "{} is present, but this machine's join record does not name it, so the join \
                     did not write it and `proxd leave` removes nothing. If it is not needed, \
                     move it away, then run `proxd leave` again",
                    path.display()
                );
            }
        }
    }

    // The trust-file temps are the join's only by their content: the root
    // temp holds the recorded root; the snapshot temp verifies under the
    // RECORDED root, never a root it claims itself.
    let foreign_temp = |temp: &Path| {
        anyhow::anyhow!(
            "{} is present but does not hold what this machine's join wrote there, so `proxd \
             leave` removes nothing. If it is not needed, move it away, then run `proxd leave` \
             again",
            temp.display()
        )
    };
    if read_in_custody(&paths.root_temp)?.is_some_and(|b| b != root) {
        return Err(foreign_temp(&paths.root_temp));
    }
    if let Some(bytes) = read_in_custody(&paths.snapshot_temp)?
        && verify_under(&bytes, &root, now_unix, policy).is_err()
    {
        return Err(foreign_temp(&paths.snapshot_temp));
    }

    // What is proved the join's so far: its record, and each temp and settings
    // file present (checked above); then each MARKED destination that passes its
    // check.
    let mut proved: Vec<&PathBuf> = vec![&paths.record];
    for path in [
        &paths.record_temp,
        &paths.root_temp,
        &paths.snapshot_temp,
        &paths.settings,
        &paths.settings_temp,
    ] {
        if exists(path)? {
            proved.push(path);
        }
    }
    let root_now = read_in_custody(&paths.root)?;
    let snapshot_now = read_in_custody(&paths.snapshot)?;
    let snapshot_check = snapshot_now
        .as_ref()
        .map(|b| verify_under(b, &root, now_unix, policy));
    let root_owned = record.files[0].linked && root_now.as_ref().is_some_and(|b| *b == root);
    let snapshot_owned =
        record.files[1].linked && snapshot_check.as_ref().is_some_and(|c| c.is_ok());
    if root_owned {
        proved.push(&paths.root);
    }
    if snapshot_owned {
        proved.push(&paths.snapshot);
    }

    if record.files[0].linked && root_now.is_some() && !root_owned {
        bail!(
            "{} is not the root key this machine's join installed (its bytes differ), so \
             `proxd leave` removes nothing. {}",
            paths.root.display(),
            paths.by_hand(&proved)
        );
    }
    if let Some(Err(e)) = &snapshot_check
        && record.files[1].linked
    {
        bail!(
            "{} does not verify under the root key this machine's join installed ({e}), so \
             it may not be the join's and `proxd leave` removes nothing. {}",
            paths.snapshot.display(),
            paths.by_hand(&proved)
        );
    }

    // An unmarked root whose bytes are not the recorded root's cannot be the
    // join's (the join writes only that root), so it is never offered under
    // "If the join placed it". A snapshot that fails to verify keeps that
    // conditional: a snapshot the join placed can since have expired.
    if !record.files[0].linked && root_now.as_ref().is_some_and(|b| *b != root) {
        bail!(
            "{} is not the root key this machine's join recorded (its bytes differ), so the \
             join did not place it: keep it, and `proxd leave` removes nothing. {}",
            paths.root.display(),
            paths.by_hand(&proved)
        );
    }
    // A destination the record does not mark as linked by this join is not
    // proven the join's, whatever it holds: the whole leave refuses first.
    for (dest, linked, present) in [
        (&paths.root, record.files[0].linked, root_now.is_some()),
        (
            &paths.snapshot,
            record.files[1].linked,
            snapshot_now.is_some(),
        ),
    ] {
        // The join marks the root, durably, before it starts placing the
        // snapshot: with the root unmarked it cannot have placed one, so a
        // snapshot there is not offered for removal, even conditionally.
        if !linked && present && *dest == paths.snapshot && !record.files[0].linked {
            bail!(
                "{} is present, but this machine's join stopped before placing a member list (its \
                 record does not mark the root key, which the join places first), so the join did \
                 not place it: keep it, and `proxd leave` removes nothing. {}",
                dest.display(),
                paths.by_hand(&proved)
            );
        }
        if !linked && present {
            let with_dest: Vec<&PathBuf> = proved.iter().copied().chain([dest]).collect();
            bail!(
                "{} is present, but this machine's join record does not show the join placed it \
                 (the join may have stopped just after placing it, or another program wrote it), \
                 so `proxd leave` removes nothing. If the join placed it: {}. If another program \
                 placed it: keep it. {}",
                dest.display(),
                paths.by_hand_files(&with_dest),
                paths.by_hand(&proved)
            );
        }
    }

    let mut removed = Vec::new();
    for path in [
        // The settings file before all: without it, and with no `[mesh]` table
        // typed, the mesh is off, so a leave stopped here still lets the daemon
        // start.
        record.names_settings().then_some(&paths.settings),
        record.names_settings().then_some(&paths.settings_temp),
        // Then the root: a leave stopped anywhere after it leaves nothing a
        // start accepts. With the root still there, a start would use whatever
        // list is left, or take one from a coordinator, and either can be older
        // than the list this seat had.
        record.files[0].linked.then_some(&paths.root),
        Some(&paths.root_temp),
        Some(&paths.snapshot_temp),
        record.files[1].linked.then_some(&paths.snapshot),
        Some(&paths.kept),
        Some(&paths.kept_temp),
        Some(&paths.kept_set),
        Some(&paths.kept_set_temp),
        Some(&paths.record_temp),
        Some(&paths.record),
    ]
    .into_iter()
    .flatten()
    {
        match std::fs::remove_file(path) {
            Ok(()) => removed.push(path.clone()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(e).with_context(|| {
                    format!(
                        "remove {} (run `proxd leave` again once the cause is fixed)",
                        path.display()
                    )
                });
            }
        }
        // Each removal is durable before the next, also one that an earlier
        // leave made: after a power cut a later one could have lasted without
        // the root's, or the record's without the others'. No test can show
        // this.
        sync_dir(path)?;
    }
    Ok(Removed { files: removed })
}

/// Whether `temp` holds the join's own FIRST record: this build's format,
/// "installing", nothing marked. Its content, not its name, is the evidence.
fn own_first_record(temp: &Path, this_endpoint: Option<&str>) -> Result<bool> {
    Ok(read_in_custody(temp)?
        .and_then(|b| parse_record(&b).ok())
        .is_some_and(|r| {
            matches!(r.state, State::Installing)
                && r.files.iter().all(|f| !f.linked)
                && Some(r.endpoint_id_hex.as_str()) == this_endpoint
        }))
}

/// This machine's endpoint id (hex), from its transport key read load-only;
/// `None` when the key is absent or unreadable.
fn this_endpoint(paths: &Paths) -> Option<String> {
    proxenos_mesh::load_transport_key(&paths.transport_key)
        .ok()
        .map(|k| proxenos_types::hex(&k.endpoint_id()))
}

/// Whether `bytes` is a signed snapshot that verifies under `root`, and if
/// not, why (a fixed sentence: no input is in it).
pub(super) fn verify_under(
    bytes: &[u8],
    root: &[u8],
    now_unix: u64,
    policy: proxenos_mesh_cert::VerifierPolicy,
) -> Result<(), proxenos_mesh_cert::CertError> {
    let snapshot = <proxenos_mesh_cert::SignedSnapshot as prost::Message>::decode(bytes)
        .map_err(|_| proxenos_mesh_cert::CertError::BadPayload)?;
    proxenos_mesh_cert::AuthorizedSet::from_snapshot(&snapshot, root, now_unix, policy).map(|_| ())
}

/// A record this build wrote: its version, and the join's destinations and temps
/// exactly. Anything else is refused, never followed.
fn parse_record(bytes: &[u8]) -> Result<Record> {
    // serde's own error is dropped: it quotes the file's text (an unknown
    // field's name, say), which is not this build's and must not be printed.
    let record: Record =
        serde_json::from_slice(bytes).map_err(|_| anyhow::anyhow!("not a join record"))?;
    if record.version == 1 {
        bail!(
            "an older proxd wrote it. To clean up by hand, see \"When `proxd leave` names no \
             file\" in the guide \"Adding a machine\""
        );
    }
    if record.version != RECORD_VERSION {
        bail!("join record version {} is unknown", record.version);
    }
    let names = |files: &[RecordFile]| -> Vec<(String, String)> {
        files
            .iter()
            .map(|f| (f.path.clone(), f.temp.clone()))
            .collect()
    };
    if names(&record.files) != names(&expected_files(record.names_settings()))
        || record.record_temp != rel(RECORD_TEMP)
    {
        bail!("the join record names files other than the join's defaults");
    }
    // This build always writes both: a record without them is not its own.
    // The root is one the join verified a snapshot under, so it parses as a
    // P-256 key; 65 bytes alone could be any.
    if decode_hex(&record.root_pub_hex)
        .is_none_or(|r| r.len() != 65 || p256::ecdsa::VerifyingKey::from_sec1_bytes(&r).is_err())
        || decode_hex(&record.endpoint_id_hex).is_none_or(|e| e.len() != 32)
    {
        bail!("the join record's root key or endpoint id is malformed");
    }
    if step(&record).is_none() {
        bail!("the join record's state and marks are not a combination this build writes");
    }
    Ok(record)
}

/// Where a record stands among the only four the writer makes, in order:
/// installing with nothing marked, installing with the root marked, installed
/// with both marked (the root is marked first; the snapshot's mark and
/// "installed" are one rewrite), then with the settings file too, marked. `None`
/// for any other combination.
fn step(record: &Record) -> Option<u8> {
    let marks: Vec<bool> = record.files.iter().map(|f| f.linked).collect();
    match (record.state, marks.as_slice()) {
        (State::Installing, [false, false]) => Some(0),
        (State::Installing, [true, false]) => Some(1),
        (State::Installed, [true, true]) => Some(2),
        (State::Installed, [true, true, true]) => Some(3),
        _ => None,
    }
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    // Every character a hex digit: `from_str_radix` alone takes a leading `+`.
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "settings_tests.rs"]
mod settings_tests;
