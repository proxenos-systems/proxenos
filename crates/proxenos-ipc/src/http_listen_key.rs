// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key of the host inference listener (`future/0179`):
//! `<state_dir>/http-listen.key`, 32 random bytes as text behind a fixed
//! prefix, so that a leaked one can be found by search.
//!
//! The daemon makes it, and the desktop app's core and `proxd http-key` read
//! the same file, so the rule lives here, in the crate they share:
//!
//! - owner-only from creation (`owner_only`), and never replaced but by
//!   [`renew_http_listen_key`], which a person asks for;
//! - judged on the handle it is read through: on unix by mode, owner and, on
//!   macOS, extended allow entries; on Windows by the trusted files' rule, the
//!   directory judged too;
//! - a file that is refused, cannot be read or is not whole is an ERROR, never
//!   "absent": the caller keeps the listener shut;
//! - only the path is ever in an error, never what the file holds.

use std::path::{Path, PathBuf};

use zeroize::Zeroizing;

use crate::owner_only::{OwnerOnlyError, create_custody, temporary};

/// The key file's name in the state directory.
pub const HTTP_LISTEN_KEY_FILE: &str = "http-listen.key";

/// What every key starts with.
const PREFIX: &str = "pxk_";
/// The hex digits after it: 32 bytes.
const DIGITS: usize = 64;

/// The host listener's key. It has no `Display`, and `Debug` hides it.
pub struct HttpListenKey(Zeroizing<String>);

impl std::fmt::Debug for HttpListenKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HttpListenKey(<redacted>)")
    }
}

impl HttpListenKey {
    /// The key itself, for the request header or a person who asked to see it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    fn generate() -> Self {
        let mut bytes = Zeroizing::new([0u8; DIGITS / 2]);
        rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, bytes.as_mut());
        let digits = Zeroizing::new(proxenos_types::hex(bytes.as_ref()));
        // Sized first: a growing `String` would leave a copy behind.
        let mut key = Zeroizing::new(String::with_capacity(PREFIX.len() + DIGITS));
        key.push_str(PREFIX);
        key.push_str(&digits);
        Self(key)
    }

    /// The key in a file's bytes: the prefix and 64 lowercase hex digits, with
    /// nothing around them but the one line end that an editor adds.
    fn from_file(bytes: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(bytes).ok()?;
        let text = text.strip_suffix('\n').unwrap_or(text);
        let text = text.strip_suffix('\r').unwrap_or(text);
        let digits = text.strip_prefix(PREFIX)?;
        let whole = digits.len() == DIGITS
            && digits
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        whole.then(|| Self(Zeroizing::new(text.to_string())))
    }
}

/// Why the key file gave no key. Every variant names the path and none the
/// content.
#[derive(Debug, thiserror::Error)]
pub enum HttpListenKeyError {
    /// Somebody else could read or change the file, or it could not be judged,
    /// read or written.
    #[error(transparent)]
    Custody(#[from] OwnerOnlyError),
    /// Something other than a file is at the key's name.
    #[error("{path} is not a file (a link to nothing, a folder?)")]
    NotAFile {
        /// The key file's path.
        path: String,
    },
    /// The state directory is another account's than the one that asked for a
    /// new key, so the daemon would refuse the file that this one makes.
    #[cfg_attr(
        unix,
        error(
            "{dir} belongs to another account, and a proxd of that account would refuse a key that \
             this one makes: run it without sudo, as the account that runs proxd. If proxd itself \
             runs as this account, delete http-listen.key there and start proxd again: it makes a \
             new key. Nothing was changed"
        )
    )]
    #[cfg_attr(
        windows,
        error(
            "{dir} belongs to another account, and proxd would refuse a key that this one makes: \
             run it as the account that runs proxd. Nothing was changed"
        )
    )]
    OtherAccount {
        /// The state directory.
        dir: String,
    },
    /// The file does not hold one whole key (a write cut short included).
    #[error("{path} does not hold a whole key")]
    Malformed {
        /// The key file's path.
        path: String,
    },
}

/// Whether `text` holds what looks like a key of the host listener, so that an
/// error or a log line leaves it out. A key that was pasted into the wrong place
/// can stand in any setting.
pub fn shows_a_key(text: &str) -> bool {
    text.contains(PREFIX)
}

/// An error about the `text` of a config.toml, as the number of its line and the
/// parser's `message`: the parser's own form prints the whole line. The message
/// can repeat a value or a setting's name; one that would show a key is left out.
pub fn config_error(text: &str, at: Option<std::ops::Range<usize>>, message: &str) -> String {
    let message = if shows_a_key(message) {
        "the message is left out, it would show a key"
    } else {
        message.trim_end()
    };
    match at {
        None => message.to_string(),
        Some(at) => {
            let before = &text.as_bytes()[..at.start.min(text.len())];
            let line = 1 + before.iter().filter(|byte| **byte == b'\n').count();
            format!("line {line}: {message}")
        }
    }
}

/// Where the key of the daemon with this state directory is.
pub fn http_listen_key_path(state_dir: &Path) -> PathBuf {
    state_dir.join(HTTP_LISTEN_KEY_FILE)
}

/// Read the key. `Ok(None)` only when nothing is at its name.
pub fn read_http_listen_key(state_dir: &Path) -> Result<Option<HttpListenKey>, HttpListenKeyError> {
    let path = http_listen_key_path(state_dir);
    let Some(bytes) = read_file(&path)? else {
        return Ok(None);
    };
    match HttpListenKey::from_file(&bytes) {
        Some(key) => Ok(Some(key)),
        None => Err(HttpListenKeyError::Malformed {
            path: path.display().to_string(),
        }),
    }
}

/// Read the key, or make one when nothing is at its name: the daemon's start.
/// The flag says whether this call made it. The state directory must exist.
pub fn read_or_make_http_listen_key(
    state_dir: &Path,
) -> Result<(HttpListenKey, bool), HttpListenKeyError> {
    if let Some(key) = read_http_listen_key(state_dir)? {
        return Ok((key, false));
    }
    let path = http_listen_key_path(state_dir);
    let key = HttpListenKey::generate();
    if create_custody(&path, key.expose().as_bytes())? {
        return Ok((key, true));
    }
    // A file appeared after the read above: it is kept, and read once.
    match read_http_listen_key(state_dir)? {
        Some(key) => Ok((key, false)),
        None => Err(HttpListenKeyError::NotAFile {
            path: path.display().to_string(),
        }),
    }
}

/// Put a new key in the place of whatever is at the key's name, for a person
/// who asked for one: also the way out of a file that is refused. The new file
/// is complete and owner-only before it takes the name, and a failure before
/// that leaves the old one as it was. A running daemon goes on with the key it
/// has read. Another account than the state directory's is refused before
/// anything is touched.
pub fn renew_http_listen_key(state_dir: &Path) -> Result<HttpListenKey, HttpListenKeyError> {
    check_account(state_dir)?;
    let path = http_listen_key_path(state_dir);
    let next = path.with_extension("next");
    let io = |path: &Path, e| HttpListenKeyError::Custody(OwnerOnlyError::io(path, e));
    // Left by a renewal, or by a first start, that was cut off. A start fails
    // on the second one, and this is the way out.
    for left in [&next, &temporary(&path)] {
        match std::fs::remove_file(left) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(io(left, e)),
            _ => {}
        }
    }
    if !create_custody(&next, HttpListenKey::generate().expose().as_bytes())? {
        return Err(io(&next, std::io::ErrorKind::AlreadyExists.into()));
    }
    if let Err(e) = std::fs::rename(&next, &path) {
        let _ = std::fs::remove_file(&next);
        return Err(io(&path, e));
    }
    // What the next start will read, so what the person is told: with two
    // renewals at the same time it can be the other one's key.
    read_http_listen_key(state_dir)?.ok_or_else(|| io(&path, std::io::ErrorKind::NotFound.into()))
}

/// Refuse to make a key in the state directory of another account (`sudo`).
#[cfg(unix)]
fn check_account(state_dir: &Path) -> Result<(), HttpListenKeyError> {
    use std::os::unix::fs::MetadataExt as _;
    let meta = std::fs::metadata(state_dir).map_err(|e| OwnerOnlyError::io(state_dir, e))?;
    if meta.uid() == rustix::process::geteuid().as_raw() {
        return Ok(());
    }
    Err(HttpListenKeyError::OtherAccount {
        dir: state_dir.display().to_string(),
    })
}

/// The rule by which the daemon will judge the directory when it reads the key.
#[cfg(windows)]
fn check_account(state_dir: &Path) -> Result<(), HttpListenKeyError> {
    let io = |e| OwnerOnlyError::io(state_dir, e);
    let account = crate::current_process_user_sid().map_err(io)?;
    let read = crate::read_object_security(state_dir).map_err(io)?;
    match crate::absent_file_custody(Some(read.security()), &account) {
        Ok(()) => Ok(()),
        Err(crate::CustodyViolation::Owner(_)) => Err(HttpListenKeyError::OtherAccount {
            dir: state_dir.display().to_string(),
        }),
        Err(violation) => Err(io(crate::CustodyRefusal {
            path: state_dir.to_path_buf(),
            found: read.describe(&violation),
            account,
        }
        .into())
        .into()),
    }
}

/// The file's bytes, once custody admits the handle they are read from;
/// `None` only when nothing is at `path`.
#[cfg(unix)]
fn read_file(path: &Path) -> Result<Option<Zeroizing<Vec<u8>>>, HttpListenKeyError> {
    use std::io::{ErrorKind, Read as _};
    let io = |e| OwnerOnlyError::io(path, e);
    let not_a_file = || HttpListenKeyError::NotAFile {
        path: path.display().to_string(),
    };
    // Looked at before the open, which would wait on a named pipe.
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err(not_a_file()),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return match std::fs::symlink_metadata(path) {
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
                Err(e) => Err(io(e).into()),
                Ok(_) => Err(not_a_file()),
            };
        }
        Err(e) => return Err(io(e).into()),
    }
    let file = std::fs::File::open(path).map_err(io)?;
    crate::owner_only::check_open_file(path, &file)?;
    // More than a key and its line end: a longer file is malformed either way.
    let mut bytes = Zeroizing::new(Vec::with_capacity(256));
    file.take(256).read_to_end(&mut bytes).map_err(io)?;
    Ok(Some(bytes))
}

/// The file's bytes, once custody admits the handle they are read from and its
/// directory; `None` only when nothing is at `path`.
#[cfg(windows)]
fn read_file(path: &Path) -> Result<Option<Zeroizing<Vec<u8>>>, HttpListenKeyError> {
    match crate::read_trusted_file_and_dir(path) {
        Ok(bytes) => Ok(Some(Zeroizing::new(bytes))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(OwnerOnlyError::io(path, e).into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A state directory in custody, as `prepare_state_dir` leaves one.
    fn state_dir() -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("state");
        #[cfg(unix)]
        std::fs::create_dir(&dir).unwrap();
        #[cfg(windows)]
        crate::create_owner_only_dir(&dir, &crate::current_process_user_sid().unwrap()).unwrap();
        (root, dir)
    }

    /// Put `bytes` at the key's name, owner-only.
    fn plant(dir: &Path, bytes: &[u8]) {
        assert!(create_custody(&http_listen_key_path(dir), bytes).unwrap());
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_first_start_makes_a_key_and_the_next_one_keeps_it() {
        let (_root, dir) = state_dir();
        assert!(read_http_listen_key(&dir).unwrap().is_none());
        assert!(names(&dir).is_empty(), "a read makes nothing");

        let (made, new) = read_or_make_http_listen_key(&dir).unwrap();
        assert!(new);
        let digits = made.expose().strip_prefix("pxk_").unwrap();
        assert_eq!(digits.len(), 64);
        assert!(digits.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(names(&dir), [HTTP_LISTEN_KEY_FILE], "no temporary is left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let meta = std::fs::metadata(http_listen_key_path(&dir)).unwrap();
            assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        }

        let (again, new) = read_or_make_http_listen_key(&dir).unwrap();
        assert!(!new);
        assert_eq!(again.expose(), made.expose());
        let read = read_http_listen_key(&dir).unwrap().unwrap();
        assert_eq!(read.expose(), made.expose());

        // Another directory gets another key.
        let (_root, other) = state_dir();
        let (other, _) = read_or_make_http_listen_key(&other).unwrap();
        assert_ne!(other.expose(), made.expose());
        assert_eq!(format!("{made:?}"), "HttpListenKey(<redacted>)");
    }

    /// Refused by both readers, never replaced, and the error names the path
    /// and nothing that the file holds.
    fn refused_and_kept(dir: &Path, row: &str, before: &[u8]) {
        for error in [
            read_http_listen_key(dir).map(|_| ()).err(),
            read_or_make_http_listen_key(dir).map(|_| ()).err(),
        ] {
            let text = error.unwrap_or_else(|| panic!("{row}: a key")).to_string();
            assert!(text.contains(HTTP_LISTEN_KEY_FILE), "{row}: {text}");
            assert!(!text.contains("pxk_"), "{row}: the key is named: {text}");
        }
        assert_eq!(
            std::fs::read(http_listen_key_path(dir)).unwrap(),
            before,
            "{row}: the file changed"
        );
        assert_eq!(names(dir), [HTTP_LISTEN_KEY_FILE], "{row}");
    }

    #[test]
    fn a_file_without_one_whole_key_is_refused_and_kept() {
        let hex = "0f".repeat(32);
        for (row, bytes) in [
            ("empty", String::new()),
            ("cut short", format!("pxk_{}", &hex[..40])),
            ("no prefix", hex.clone()),
            ("another prefix", format!("sk_{hex}")),
            ("one digit more", format!("pxk_{hex}0")),
            ("capitals", format!("pxk_{}", hex.to_uppercase())),
            ("not hex", format!("pxk_{}", "g".repeat(64))),
            ("a space before", format!(" pxk_{hex}")),
            ("a space after", format!("pxk_{hex} ")),
            ("an empty line after", format!("pxk_{hex}\n\n")),
            ("two keys", format!("pxk_{hex}\npxk_{hex}\n")),
            ("long", format!("pxk_{hex}{}", " ".repeat(4096)) + "x"),
        ] {
            let (_root, dir) = state_dir();
            plant(&dir, bytes.as_bytes());
            refused_and_kept(&dir, row, bytes.as_bytes());
        }
        let (_root, dir) = state_dir();
        plant(&dir, &[0xff, 0xfe, b'p']);
        refused_and_kept(&dir, "not text", &[0xff, 0xfe, b'p']);

        // The control: the same digits, whole, with the line end of an editor.
        for end in ["", "\n", "\r\n"] {
            let (_root, dir) = state_dir();
            plant(&dir, format!("pxk_{hex}{end}").as_bytes());
            let key = read_http_listen_key(&dir).unwrap().unwrap();
            assert_eq!(key.expose(), format!("pxk_{hex}"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_others_can_read_is_refused_and_kept() {
        use std::os::unix::fs::PermissionsExt;
        for mode in [0o640, 0o604, 0o620, 0o644] {
            let (_root, dir) = state_dir();
            let (key, _) = read_or_make_http_listen_key(&dir).unwrap();
            let path = http_listen_key_path(&dir);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            refused_and_kept(&dir, &format!("mode {mode:o}"), key.expose().as_bytes());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_with_an_extended_allow_entry_is_refused_and_kept() {
        let (_root, dir) = state_dir();
        let (key, _) = read_or_make_http_listen_key(&dir).unwrap();
        let status = std::process::Command::new("/bin/chmod")
            .args(["+a", "nobody allow read"])
            .arg(http_listen_key_path(&dir))
            .status()
            .unwrap();
        assert!(status.success(), "INSTRUMENT: chmod +a");
        refused_and_kept(&dir, "an allow entry", key.expose().as_bytes());
    }

    /// The Windows twin: Everyone may read the file, or change its directory.
    #[cfg(windows)]
    #[test]
    fn a_file_that_others_can_read_is_refused_and_kept() {
        for (row, on_dir, grant) in [
            ("the file", false, "*S-1-1-0:(R)"),
            ("its directory", true, "*S-1-1-0:(M)"),
        ] {
            let (_root, dir) = state_dir();
            let (key, _) = read_or_make_http_listen_key(&dir).unwrap();
            let path = http_listen_key_path(&dir);
            let out = std::process::Command::new("icacls")
                .arg(if on_dir { &dir } else { &path })
                .args(["/grant", grant])
                .output()
                .unwrap();
            assert!(out.status.success(), "INSTRUMENT: icacls: {out:?}");
            refused_and_kept(&dir, row, key.expose().as_bytes());
        }
    }

    /// Something that is no file at the key's name is refused at once, a named
    /// pipe too, whose open would wait for a writer. Nothing is made.
    #[cfg(unix)]
    #[test]
    fn what_is_not_a_file_is_refused_at_once() {
        for row in ["a folder", "a link to nothing", "a named pipe"] {
            let (_root, dir) = state_dir();
            let path = http_listen_key_path(&dir);
            match row {
                "a folder" => std::fs::create_dir(&path).unwrap(),
                "a link to nothing" => {
                    std::os::unix::fs::symlink(dir.join("nowhere"), &path).unwrap();
                }
                _ => {
                    let status = std::process::Command::new("mkfifo")
                        .args(["-m", "600"])
                        .arg(&path)
                        .status()
                        .unwrap();
                    assert!(status.success(), "INSTRUMENT: mkfifo");
                }
            }
            let (sent, answer) = std::sync::mpsc::channel();
            let asked = dir.clone();
            std::thread::spawn(move || {
                let _ = sent.send([
                    read_http_listen_key(&asked).map(|_| ()),
                    read_or_make_http_listen_key(&asked).map(|_| ()),
                ]);
            });
            let answers = answer
                .recv_timeout(std::time::Duration::from_secs(20))
                .unwrap_or_else(|_| panic!("{row}: no answer"));
            for answer in answers {
                assert!(
                    matches!(answer, Err(HttpListenKeyError::NotAFile { .. })),
                    "{row}: {answer:?}"
                );
            }
            assert_eq!(names(&dir), [HTTP_LISTEN_KEY_FILE], "{row}");
        }
    }

    /// Many first starts at once leave one key, and each of them that got a key
    /// got that one.
    #[test]
    fn first_starts_at_the_same_time_agree_on_one_key() {
        for _ in 0..20 {
            let (_root, dir) = state_dir();
            let gate = std::sync::Barrier::new(8);
            let keys: Vec<String> = std::thread::scope(|s| {
                let starts: Vec<_> = (0..8)
                    .map(|_| {
                        s.spawn(|| {
                            gate.wait();
                            read_or_make_http_listen_key(&dir)
                                .ok()
                                .map(|(key, _)| key.expose().to_string())
                        })
                    })
                    .collect();
                starts
                    .into_iter()
                    .filter_map(|t| t.join().unwrap())
                    .collect()
            });
            let kept = read_http_listen_key(&dir).unwrap().expect("one key");
            assert!(!keys.is_empty(), "no start got a key");
            assert!(keys.iter().all(|k| k == kept.expose()), "two keys");
        }
    }

    /// A renewal replaces a good key, a refused file and an unfinished
    /// renewal's leftover, and leaves one owner-only file.
    #[test]
    fn a_renewal_puts_a_new_key_in_place_of_whatever_is_there() {
        let (_root, dir) = state_dir();
        let first = renew_http_listen_key(&dir).unwrap();
        let read = read_http_listen_key(&dir).unwrap().unwrap();
        assert_eq!(read.expose(), first.expose());

        std::fs::write(dir.join("http-listen.next"), "left behind").unwrap();
        let second = renew_http_listen_key(&dir).unwrap();
        assert_ne!(second.expose(), first.expose());
        let read = read_http_listen_key(&dir).unwrap().unwrap();
        assert_eq!(read.expose(), second.expose());

        let path = http_listen_key_path(&dir);
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, "loose and not a key").unwrap();
        read_http_listen_key(&dir).unwrap_err();
        let third = renew_http_listen_key(&dir).unwrap();
        let read = read_http_listen_key(&dir).unwrap().unwrap();
        assert_eq!(read.expose(), third.expose());
        assert_eq!(names(&dir), [HTTP_LISTEN_KEY_FILE]);
    }

    /// A first start that was cut off leaves its temporary file, on which every
    /// later start fails, naming it. A renewal clears it.
    #[test]
    fn a_renewal_is_the_way_out_of_a_start_that_was_cut_off() {
        let (_root, dir) = state_dir();
        let left = dir.join("http-listen.key.tmp");
        std::fs::write(&left, "pxk_0123").unwrap();
        for _ in 0..2 {
            let error = read_or_make_http_listen_key(&dir).unwrap_err().to_string();
            assert!(error.contains(&left.display().to_string()), "{error}");
            assert_eq!(names(&dir), ["http-listen.key.tmp"]);
        }
        let key = renew_http_listen_key(&dir).unwrap();
        assert_eq!(names(&dir), [HTTP_LISTEN_KEY_FILE]);
        let (started, new) = read_or_make_http_listen_key(&dir).unwrap();
        assert!(!new);
        assert_eq!(started.expose(), key.expose());
    }

    /// A renewal by another account than the directory's (`sudo`) is refused
    /// before anything is touched. The directory is one that every unix has and
    /// that is root's; the control is every other test here.
    #[cfg(unix)]
    #[test]
    fn a_renewal_in_another_accounts_directory_is_refused() {
        if rustix::process::geteuid().is_root() {
            eprintln!("skipped: root owns the directory that this test asks about");
            return;
        }
        let error = renew_http_listen_key(Path::new("/")).unwrap_err();
        assert!(
            matches!(&error, HttpListenKeyError::OtherAccount { dir } if dir == "/"),
            "{error:?}"
        );
        for way in ["without sudo", "delete http-listen.key there"] {
            assert!(error.to_string().contains(way), "{error}");
        }
    }

    /// The Windows twin: a directory that the daemon would refuse is refused
    /// before the old key goes. (Another owner needs a privilege that a test
    /// does not have, so the row is a grant.)
    #[cfg(windows)]
    #[test]
    fn a_renewal_in_a_directory_out_of_custody_changes_nothing() {
        let (_root, dir) = state_dir();
        let (key, _) = read_or_make_http_listen_key(&dir).unwrap();
        let out = std::process::Command::new("icacls")
            .arg(&dir)
            .args(["/grant", "*S-1-1-0:(M)"])
            .output()
            .unwrap();
        assert!(out.status.success(), "INSTRUMENT: icacls: {out:?}");
        renew_http_listen_key(&dir).unwrap_err();
        let kept = std::fs::read_to_string(http_listen_key_path(&dir)).unwrap();
        assert_eq!(kept, key.expose());
        assert_eq!(names(&dir), [HTTP_LISTEN_KEY_FILE]);
    }

    /// An error about config.toml gives the line's number and the parser's
    /// words, unless they show a key.
    #[test]
    fn a_config_error_leaves_out_a_message_that_shows_a_key() {
        let text = "one = 1\ntwo = 2\nthree = 3\n";
        for (at, message, says) in [
            (Some(8..11), "wrong type\n", "line 2: wrong type"),
            (Some(0..1), "wrong type", "line 1: wrong type"),
            (Some(900..901), "at the end", "line 4: at the end"),
            (None, "no place", "no place"),
            (
                Some(16..17),
                "unknown field `pxk_0a`",
                "line 3: the message is left out, it would show a key",
            ),
            (
                None,
                "a string \"pxk_0a\"",
                "the message is left out, it would show a key",
            ),
        ] {
            assert_eq!(config_error(text, at, message), says);
        }
    }

    /// A renewal that cannot take the name leaves what is there, and no file
    /// with a key beside it.
    #[test]
    fn a_renewal_that_fails_leaves_the_old_state() {
        let (_root, dir) = state_dir();
        let path = http_listen_key_path(&dir);
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("inside"), "kept").unwrap();
        renew_http_listen_key(&dir).unwrap_err();
        assert_eq!(names(&dir), [HTTP_LISTEN_KEY_FILE]);
        assert_eq!(
            std::fs::read_to_string(path.join("inside")).unwrap(),
            "kept"
        );
    }
}
