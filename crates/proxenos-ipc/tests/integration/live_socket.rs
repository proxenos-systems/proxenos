// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A bind never takes a socket that something listens on, and a listener deletes
//! only the socket it made (`docs/future/0020`). With real sockets: Linux and
//! macOS answer differently for a listener whose queue is full.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use proxenos_ipc::{IpcError, Listener, refuse_socket_in_use};

struct Paths {
    dir: tempfile::TempDir,
    socket: PathBuf,
}

impl Paths {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("daemon.sock");
        Self { dir, socket }
    }

    /// Each daemon has a discovery file of its own, in its state directory.
    fn discovery(&self, daemon: &str) -> PathBuf {
        self.dir.path().join(format!("{daemon}-socket-path"))
    }

    async fn bind(&self, daemon: &str) -> Result<Listener, IpcError> {
        Listener::bind(self.socket.clone(), self.discovery(daemon)).await
    }
}

fn file(path: &Path) -> (u64, u64) {
    let meta = std::fs::symlink_metadata(path).unwrap();
    (meta.dev(), meta.ino())
}

/// `bind`'s error, for a listener that cannot be printed.
fn refused(bound: Result<Listener, IpcError>) -> IpcError {
    match bound {
        Ok(_) => panic!("the bind took the path"),
        Err(error) => error,
    }
}

#[tokio::test]
async fn a_live_listener_keeps_its_socket() {
    let paths = Paths::new();
    let first = paths.bind("first").await.unwrap();
    let before = file(&paths.socket);

    let error = refused(paths.bind("second").await);
    assert!(matches!(error, IpcError::SocketInUse { .. }), "{error}");
    let error = refuse_socket_in_use(&paths.socket).await.unwrap_err();
    assert!(matches!(error, IpcError::SocketInUse { .. }), "{error}");

    assert_eq!(file(&paths.socket), before, "the file is the first one's");
    assert!(
        !paths.discovery("second").exists(),
        "a refused bind writes no discovery file"
    );
    // The two looks are in the first one's queue, each closed again. A client that
    // comes after them is still taken: every connection is closed as soon as it is
    // taken, and the client sees its own end.
    let client = tokio::net::UnixStream::connect(&paths.socket)
        .await
        .unwrap();
    let taken = async {
        loop {
            tokio::select! {
                ready = client.readable() => {
                    ready.unwrap();
                    let read = client.try_read(&mut [0]);
                    if !read.is_err_and(|error| error.kind() == std::io::ErrorKind::WouldBlock) {
                        return;
                    }
                }
                next = first.accept() => drop(next.unwrap()),
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(5), taken)
        .await
        .expect("the first one still takes a client");
}

/// A file, a folder, a link to a live socket and a link to nothing: each stays,
/// and nothing is made at the end of a link.
#[tokio::test]
async fn what_is_not_a_socket_is_left_alone() {
    let paths = Paths::new();
    let elsewhere = paths.dir.path().join("elsewhere.sock");
    let _live = std::os::unix::net::UnixListener::bind(&elsewhere).unwrap();
    let nowhere = paths.dir.path().join("nowhere.sock");
    let link = std::os::unix::fs::symlink::<&Path, &Path>;
    for shape in ["file", "folder", "link to a socket", "link to nothing"] {
        match shape {
            "file" => std::fs::write(&paths.socket, b"mine").unwrap(),
            "folder" => std::fs::create_dir(&paths.socket).unwrap(),
            "link to a socket" => link(&elsewhere, &paths.socket).unwrap(),
            _ => link(&nowhere, &paths.socket).unwrap(),
        }
        let before = file(&paths.socket);
        let error = refused(paths.bind("daemon").await);
        assert!(
            matches!(error, IpcError::NotASocket { .. }),
            "{shape}: {error}"
        );
        let error = refuse_socket_in_use(&paths.socket).await.unwrap_err();
        assert!(
            matches!(error, IpcError::NotASocket { .. }),
            "{shape}, early: {error}"
        );
        assert_eq!(file(&paths.socket), before, "{shape} is left as it is");
        if shape == "folder" {
            std::fs::remove_dir(&paths.socket).unwrap();
        } else {
            std::fs::remove_file(&paths.socket).unwrap();
        }
    }
    assert!(!nowhere.exists(), "no socket at the end of a link");
}

/// A connect that fails in a way that says nothing about a listener refuses at both
/// looks, and the socket stays. Here its path is too long for a connect, which fails
/// for every user; a socket of somebody else's would say "permission denied".
#[tokio::test]
async fn a_look_that_fails_refuses_at_once() {
    let paths = Paths::new();
    let short = paths.dir.path().join("short");
    std::fs::create_dir(&short).unwrap();
    let _live = std::os::unix::net::UnixListener::bind(short.join("daemon.sock")).unwrap();
    let long = paths.dir.path().join("l".repeat(120));
    std::fs::rename(&short, &long).unwrap();
    let socket = long.join("daemon.sock");
    let before = file(&socket);

    let error = refuse_socket_in_use(&socket).await.unwrap_err();
    assert!(matches!(error, IpcError::Bind { .. }), "early: {error}");
    let error = refused(Listener::bind(socket.clone(), paths.discovery("daemon")).await);
    assert!(matches!(error, IpcError::Bind { .. }), "{error}");
    assert_eq!(file(&socket), before, "the socket is left as it is");
}

/// A runtime directory that does not exist holds no socket, so the early look lets the
/// start go on, and only the bind fails. The release guide's check that boots the
/// Linux guest rests on it: its `proxd` unpacks the guest between the two.
#[tokio::test]
async fn a_missing_directory_stops_only_the_bind() {
    let paths = Paths::new();
    let missing = paths.dir.path().join("none");
    let socket = missing.join("daemon.sock");

    refuse_socket_in_use(&socket).await.unwrap();
    let error = refused(Listener::bind(socket, paths.discovery("daemon")).await);
    assert!(matches!(error, IpcError::Bind { .. }), "{error}");
    assert!(!missing.exists(), "nobody makes the directory");
}

/// A daemon that is busy for a moment: its queue is full when the look begins, and
/// it takes its connections 50 ms later. Linux names a full queue; macOS refuses
/// as it does for a dead socket, so there only the later tries can tell.
#[tokio::test]
async fn a_live_listener_with_a_full_queue_keeps_its_socket() {
    use rustix::net::{AddressFamily, SocketAddrUnix, SocketType};

    let paths = Paths::new();
    let raw = rustix::net::socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    rustix::net::bind(&raw, &SocketAddrUnix::new(paths.socket.as_path()).unwrap()).unwrap();
    // 1, not 0: macOS reads a queue of 0 as the system's largest.
    rustix::net::listen(&raw, 1).unwrap();
    let mut waiting = Vec::new();
    while let Ok(client) = tokio::net::UnixStream::connect(&paths.socket).await {
        waiting.push(client);
        assert!(waiting.len() < 64, "INSTRUMENT: the queue never filled");
    }
    let listener = std::os::unix::net::UnixListener::from(raw);
    let busy = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        // Until the test ends the listener takes whatever comes.
        listener.set_nonblocking(true).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < end {
            if listener.accept().is_err() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    });

    let before = file(&paths.socket);
    let error = refused(paths.bind("second").await);
    assert!(matches!(error, IpcError::SocketInUse { .. }), "{error}");
    assert_eq!(file(&paths.socket), before);
    drop(waiting);
    busy.join().unwrap();
}

/// The name leads to another file while the look goes on: somebody is at work
/// there, so the bind refuses and leaves that file. Both files are dead sockets, so
/// nothing but the change can tell.
#[tokio::test]
async fn a_socket_that_changes_during_the_look_is_left_alone() {
    let paths = Paths::new();
    let other = paths.dir.path().join("other.sock");
    drop(std::os::unix::net::UnixListener::bind(&paths.socket).unwrap());
    drop(std::os::unix::net::UnixListener::bind(&other).unwrap());
    let theirs = file(&other);
    assert_ne!(theirs, file(&paths.socket), "INSTRUMENT: two files");

    let (bound, ()) = tokio::join!(paths.bind("daemon"), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::rename(&other, &paths.socket).unwrap();
    });
    let error = refused(bound);
    assert!(matches!(error, IpcError::SocketChanged { .. }), "{error}");
    assert_eq!(file(&paths.socket), theirs, "the other file is left");
}

/// The file goes away while the look goes on, as when a daemon ends in that
/// moment: the path is free, and the start goes on.
#[tokio::test]
async fn a_socket_that_goes_away_during_the_look_leaves_the_path_free() {
    let paths = Paths::new();
    drop(std::os::unix::net::UnixListener::bind(&paths.socket).unwrap());

    let (bound, ()) = tokio::join!(paths.bind("daemon"), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        std::fs::remove_file(&paths.socket).unwrap();
    });
    let _listener = bound.unwrap_or_else(|error| panic!("the path was free: {error}"));
    tokio::net::UnixStream::connect(&paths.socket)
        .await
        .expect("the new listener answers");
}

/// An older proxd that takes the path without a look makes a socket of its own
/// there. The listener that ends later leaves it.
#[tokio::test]
async fn a_listener_leaves_its_successors_socket() {
    let paths = Paths::new();
    let first = paths.bind("first").await.unwrap();
    std::fs::remove_file(&paths.socket).unwrap();
    let _successor = std::os::unix::net::UnixListener::bind(&paths.socket).unwrap();
    let theirs = file(&paths.socket);

    drop(first);
    assert_eq!(file(&paths.socket), theirs, "the successor's socket stays");
    assert!(
        !paths.discovery("first").exists(),
        "the discovery file was the first one's own"
    );
}
