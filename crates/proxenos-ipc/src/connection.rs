// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A bidirectional, length-delimited prost frame transport over a
//! stream socket.
//!
//! `Connection` is intentionally generic over the prost message type so
//! the daemon and test client can share one type. The daemon calls
//! `recv::<ClientFrame>` and `send::<&ServerFrame>`; the client mirrors
//! them.
//!
//! ## Transport-agnostic since 4.5b
//!
//! The inner stream is a trait object
//! (`Box<dyn AsyncReadWriteUnpin>`); UDS connections (production
//! client + daemon-on-Linux) and vsock connections (daemon-on-macOS
//! AVF guests) both produce the same `Connection` type. The codec
//! itself was already transport-agnostic; the trait-object boxing
//! generalizes the storage. One heap allocation per Connection at
//! construction; negligible.

use crate::codec::{MAX_FRAME_BYTES, build_codec};
use crate::error::IpcError;
use crate::peer::PeerInfo;

use bytes::{Bytes, BytesMut};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use std::io;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{Framed, LengthDelimitedCodec};

#[cfg(windows)]
use proxenos_types::Guid;
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use tokio::net::UnixStream;

/// Marker trait combining the `AsyncRead + AsyncWrite + Unpin + Send`
/// bounds the Connection's stream needs. Auto-implemented for any type
/// satisfying those bounds; lets `Connection` hold its inner stream as
/// a single trait object regardless of transport (UDS, vsock from 4.5b,
/// HvSocket from v1.0/phase-12, and — the once-hypothetical QUIC, now
/// realized — iroh mesh bi-streams behind the `mesh` feature, ADR 0015).
pub trait AsyncReadWriteUnpin: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T> AsyncReadWriteUnpin for T where T: AsyncRead + AsyncWrite + Unpin + Send {}

/// A length-delimited prost transport over an arbitrary stream socket.
pub struct Connection {
    framed: FramedTransport,
    peer: PeerInfo,
}

type FramedTransport = Framed<Box<dyn AsyncReadWriteUnpin>, LengthDelimitedCodec>;

/// The independently pollable write half of a borrowed [`Connection`].
///
/// Created by [`Connection::split`]. Dropping both halves releases the
/// borrow and makes the original connection usable again.
pub struct ConnectionWriteHalf<'a> {
    framed: SplitSink<&'a mut FramedTransport, Bytes>,
}

/// The independently pollable read half of a borrowed [`Connection`].
///
/// Created by [`Connection::split`]. Dropping both halves releases the
/// borrow and makes the original connection usable again.
pub struct ConnectionReadHalf<'a> {
    framed: SplitStream<&'a mut FramedTransport>,
}

impl Connection {
    /// Connect to a daemon listening at the Unix-socket `path`. The
    /// peer credentials of the daemon (server side) are read into
    /// [`PeerInfo`]; the client does not itself verify them — that's
    /// an application-level decision.
    #[cfg(unix)]
    pub async fn connect(path: &Path) -> Result<Self, IpcError> {
        let stream = UnixStream::connect(path).await?;
        let peer = crate::peer::read_peer_info(&stream)?;
        Ok(Self::from_parts(stream, peer))
    }

    /// Connect to a daemon listening on vsock at `(cid, port)` (4.5b).
    ///
    /// Used by sandbox-internal entrypoints inside AVF VMs (and by
    /// integration tests). Vsock has no peer-credential mechanism;
    /// the resulting [`PeerInfo`] sets `uid: 0`, `pid: None`,
    /// `cid: Some(cid)` — daemon-side authorization runs through the
    /// `SandboxControlHello` nonce check rather than peer-cred match.
    #[cfg(unix)]
    pub async fn connect_vsock(cid: u32, port: u32) -> Result<Self, IpcError> {
        let stream = crate::vsock::AsyncVsockStream::connect(cid, port)?;
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: Some(cid),
            vm_id: None,
            mesh_id: None,
            sid: None,
        };
        Ok(Self::from_parts(stream, peer))
    }

    /// Adopt an already-open vsock file descriptor produced by a
    /// per-VM listener (e.g., the `OwnedFd` from `proxenos_avf`'s `Listener::accept`)
    /// and wrap it as a `Connection`. Takes ownership of `fd` —
    /// the underlying socket closes when the returned connection
    /// is dropped (4.5c).
    ///
    /// `peer_cid` is recorded in [`PeerInfo::cid`] and is what the
    /// macOS backend's `accept_control_handshake` consults for the
    /// peer-CID attribution check.
    ///
    /// # Safety
    ///
    /// The caller MUST guarantee that `fd` is a valid, owned vsock
    /// stream fd and that no other code holds it. Violating either
    /// condition leaks fds or causes a double-close.
    #[cfg(unix)]
    pub unsafe fn from_owned_vsock_fd(
        fd: std::os::fd::RawFd,
        peer_cid: u32,
    ) -> Result<Self, IpcError> {
        // SAFETY: forwarded — the caller's contract covers it.
        let stream = unsafe { crate::vsock::AsyncVsockStream::from_owned_raw_fd(fd)? };
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: Some(peer_cid),
            vm_id: None,
            mesh_id: None,
            sid: None,
        };
        Ok(Self::from_parts(stream, peer))
    }

    /// Wrap a server-side Unix stream accepted from a per-sandbox
    /// control-channel listener — the Linux analogue of
    /// [`Self::from_owned_vsock_fd`] (4.5c). Reads the connecting
    /// peer's `SO_PEERCRED` into [`PeerInfo`]; `pid` is what the
    /// backend's `accept_control_handshake` consults for its
    /// peer-PID attribution check.
    ///
    /// Unlike the daemon's shared [`crate::Listener`], this performs
    /// **no** UID verification: a per-sandbox listener's origin is
    /// structural (only the owning sandbox's bind-mount can reach the
    /// socket — ADR 0007), and the handshake is authorized by the
    /// `SandboxControlHello` nonce, not by peer UID.
    #[cfg(unix)]
    pub fn from_uds_server(stream: UnixStream) -> Result<Self, IpcError> {
        let peer = crate::peer::read_peer_info(&stream)?;
        Ok(Self::from_parts(stream, peer))
    }

    /// Adopt a server-side Unix stream accepted from a Firecracker
    /// hybrid-vsock port mux (`<uds>_<port>`) and wrap it as a
    /// `Connection` — the Linux micro-VM member of the `from_*`
    /// adoption family (byzantion/8.1, ADR 0023). On hybrid vsock the
    /// transport is an ordinary `UnixStream`: the guest dials
    /// `AF_VSOCK` CID 2 and Firecracker surfaces the connection on the
    /// per-VM mux socket the daemon bound, so the guest's CID is
    /// implied by WHICH mux the connection arrived on — not stamped by
    /// a hypervisor. The caller (the per-VM accept loop) supplies the
    /// `cid` it allocated for that VM at create-time; it lands in
    /// [`PeerInfo::cid`] for the backend's attribution check, exactly
    /// like the AVF path. `SO_PEERCRED` is deliberately NOT read: the
    /// connecting process is the Firecracker VMM, whose PID attributes
    /// nothing.
    ///
    /// Like `from_owned_hvsocket`, a **safe** fn: it adopts an owned
    /// stream, so there is no raw-fd ownership contract to uphold.
    #[cfg(unix)]
    pub fn from_uds_with_cid(stream: UnixStream, cid: u32) -> Self {
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: Some(cid),
            vm_id: None,
            mesh_id: None,
            sid: None,
        };
        Self::from_parts(stream, peer)
    }

    /// Connect to a daemon listening on the named pipe `name` (Windows host
    /// client; the analog of the unix-only `Self::connect` over a UDS path —
    /// plain text, not a doc link: the target is `cfg(unix)` and a link would
    /// break the Windows-target doc build). Retries on `ERROR_PIPE_BUSY` —
    /// the window where every server instance is momentarily busy between
    /// accepts — WITHOUT bound: a pipe that stays busy keeps this future
    /// pending, so a caller that must not hang bounds the call itself
    /// (`proxenos-ssh` runs it inside its pre-switch deadline). The resulting
    /// [`PeerInfo`] records the daemon (server) side.
    ///
    /// **The server is checked** (gortyn/phase-8 review W1): after the open
    /// and before this returns — so before any byte can be written — the pipe
    /// object's OWNER is read through the client handle (`pipe_owner_sid`, the
    /// P8-7a mechanism) and must be `LocalSystem` or this process's own user
    /// SID; anything else (another local account holding the name while proxd
    /// is down, or an elevated server whose default owner is
    /// `BUILTIN\Administrators`) drops the handle unread and fails
    /// [`IpcError::PipeServerNotAdmitted`] naming the owner found. An owner
    /// that cannot be read fails [`IpcError::PipeServerUnverified`], and so
    /// does a caller whose OWN SID cannot be read, before anything is opened
    /// (fail closed whatever the server: review #667 #9). proxd's
    /// own pipe names its owner explicitly (`host_pipe_sddl`'s `O:`), so an
    /// elevated proxd still passes.
    ///
    /// **The name is checked first** (gortyn/phase-8 code security review,
    /// W38): a `name` that is not a local pipe path whose name Win32 opens as
    /// written (`local_pipe_name_opened_as_written`) — a drive path, a relative one, a
    /// remote pipe, or a `/` with its `.` / `..` segments that resolves out of
    /// `pipe\` — fails [`IpcError::PipeNameNotLocal`] before anything is
    /// opened. Every pipe client (`proxenos-ssh`'s dial and known-hosts, the
    /// test client, the HCS helper client) dials through here, so this is
    /// their one name check.
    #[cfg(windows)]
    pub async fn connect_pipe(name: &str) -> Result<Self, IpcError> {
        // Before the open, so a drive path is never opened at all (review
        // W38): the owner check below would refuse a foreign file only after
        // its open.
        if crate::local_pipe_name_opened_as_written(std::path::Path::new(name)).is_none() {
            return Err(IpcError::PipeNameNotLocal {
                pipe: name.to_owned(),
            });
        }
        let own = crate::pipe_security::current_process_user_sid().map_err(|source| {
            IpcError::PipeServerUnverified {
                pipe: name.to_owned(),
                source,
            }
        })?;
        Self::connect_pipe_admitting(name, &crate::pipe_server::connect_pipe_admitted(&own)).await
    }

    /// [`Self::connect_pipe`] with its admitted set as a VALUE: production
    /// passes `connect_pipe_admitted(<own SID>)`; a rig, which cannot serve a
    /// pipe as another account, passes a set without its own SID so its server
    /// stands in for the squatter (the upstream dial's `dial_pipe` pattern).
    #[cfg(windows)]
    pub(crate) async fn connect_pipe_admitting(
        name: &str,
        admitted: &[&str],
    ) -> Result<Self, IpcError> {
        use std::os::windows::io::AsHandle as _;
        use tokio::net::windows::named_pipe::ClientOptions;

        let client = loop {
            match ClientOptions::new().open(name) {
                Ok(c) => break c,
                Err(e) if e.raw_os_error() == Some(crate::ERROR_PIPE_BUSY) => {
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
                Err(e) => return Err(IpcError::Io(e)),
            }
        };
        let client = crate::pipe_server::admit_pipe_server(
            name,
            client,
            |client| crate::pipe_security::pipe_owner_sid(client.as_handle()),
            admitted,
        )?;
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: None,
        };
        Ok(Self::from_parts(client, peer))
    }

    /// Adopt an already-open HvSocket (`SOCKET`) produced by a per-UVM
    /// `HvSocketListener::accept` (the `proxenos-hcs` binding, v1.0/phase-12
    /// M12.2) and wrap it as a `Connection` — the Windows analog of the
    /// macOS/Linux `from_owned_vsock_fd`, the AVF/HCS twin. Takes ownership of
    /// `sock`; the socket closes when the returned connection drops.
    ///
    /// `vm_id` is the connecting UVM's hypervisor-stamped compute-system GUID,
    /// recorded in [`PeerInfo::vm_id`] and consulted by the Windows backend's
    /// `accept_control_handshake` against its backend-local `Guid -> SandboxId`
    /// map. Unlike the macOS `from_owned_vsock_fd`, this is a **safe** fn: it
    /// adopts an owned `OwnedSocket`, so there is no raw-handle ownership
    /// contract for the caller to uphold.
    ///
    /// The inner stream adopts the `SOCKET` as a `tokio::net::TcpStream`:
    /// tokio's mio/AFD readiness reactor (the `\Device\Afd` driver underlies every
    /// WinSock socket regardless of address family) drives the `AF_HYPERV` stream
    /// socket through the AF_INET helper type. Validated on Mjolnir against a live
    /// `HvSocketListener` + a booted Linux UVM (v1.0/phase-12 M12.3, recorded
    /// 2026-06-29 — `proxenos-hcs`'s `hvsocket_async` suite): both async reads and
    /// writes complete end-to-end over a real `AF_HYPERV` socket, so the `TcpStream`
    /// adoption stands (no blocking-thread bridge needed).
    #[cfg(windows)]
    pub fn from_owned_hvsocket(
        sock: std::os::windows::io::OwnedSocket,
        vm_id: Guid,
    ) -> Result<Self, IpcError> {
        let std_stream = std::net::TcpStream::from(sock);
        std_stream.set_nonblocking(true)?;
        let stream = tokio::net::TcpStream::from_std(std_stream)?;
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: Some(vm_id),
            mesh_id: None,
            sid: None,
        };
        Ok(Self::from_parts(stream, peer))
    }

    /// Adopt an iroh mesh bidirectional stream (the H5-proven
    /// `tokio::io::join(recv, send)` bridge) and wrap it as a `Connection` —
    /// the mesh member of the `from_*` adoption family (ADR 0015).
    ///
    /// `mesh_id` is the peer's **TLS-verified** Ed25519 `EndpointId`
    /// (`MeshConn::peer_id`), recorded in [`PeerInfo::mesh_id`]. Unlike the
    /// sandbox channels there is no nonce handshake to run: the transport
    /// itself authenticated the peer (iroh's QUIC/TLS-1.3 handshake proves
    /// possession of the `EndpointId` key) and the admission gate
    /// (`transport::AdmissionHook`) already enforced mesh membership before
    /// any stream could open — the identity is a property of the connection,
    /// not a claim by the guest.
    #[cfg(feature = "mesh")]
    pub fn from_iroh_stream(
        stream: impl tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
        mesh_id: [u8; 32],
    ) -> Self {
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: None,
            mesh_id: Some(mesh_id),
            sid: None,
        };
        Self::from_parts(stream, peer)
    }

    pub(crate) fn from_parts<S: AsyncReadWriteUnpin + 'static>(stream: S, peer: PeerInfo) -> Self {
        let boxed: Box<dyn AsyncReadWriteUnpin> = Box::new(stream);
        Self {
            framed: Framed::new(boxed, build_codec()),
            peer,
        }
    }

    /// The verified peer credentials for this connection.
    pub fn peer(&self) -> &PeerInfo {
        &self.peer
    }

    /// Borrow independently pollable framed write and read halves.
    ///
    /// This is intended for full-duplex relays where a pending write in one
    /// direction must not prevent reads in the other. The halves retain the
    /// same frame-size and prost encoding checks as [`Self::send`] and
    /// [`Self::recv`].
    pub fn split(&mut self) -> (ConnectionWriteHalf<'_>, ConnectionReadHalf<'_>) {
        let (write, read) = (&mut self.framed).split();
        (
            ConnectionWriteHalf { framed: write },
            ConnectionReadHalf { framed: read },
        )
    }

    /// Send a prost message as a 4-byte BE length-prefixed frame.
    ///
    /// Returns `FrameTooLarge` rather than truncating if the encoded message
    /// exceeds [`MAX_FRAME_BYTES`].
    pub async fn send<M: prost::Message>(&mut self, msg: &M) -> Result<(), IpcError> {
        self.framed.send(encode_message(msg)?).await?;
        Ok(())
    }

    /// Receive the next prost message. Returns `Ok(None)` on clean EOF.
    pub async fn recv<M: prost::Message + Default>(&mut self) -> Result<Option<M>, IpcError> {
        decode_message(self.framed.next().await, MAX_FRAME_BYTES)
    }

    /// [`Self::recv`] with a smaller limit for this one frame: a length prefix
    /// over `max_bytes` is refused as soon as it is decoded, with no wait for the
    /// body and no room made for it. The limit is [`MAX_FRAME_BYTES`] again when
    /// the call ends, also when it is cancelled.
    pub async fn recv_at_most<M: prost::Message + Default>(
        &mut self,
        max_bytes: usize,
    ) -> Result<Option<M>, IpcError> {
        struct Limited<'a>(&'a mut FramedTransport);
        impl Drop for Limited<'_> {
            fn drop(&mut self) {
                self.0.codec_mut().set_max_frame_length(MAX_FRAME_BYTES);
            }
        }
        let limited = Limited(&mut self.framed);
        limited.0.codec_mut().set_max_frame_length(max_bytes);
        decode_message(limited.0.next().await, max_bytes)
    }
}

impl ConnectionWriteHalf<'_> {
    /// Send a prost message as a 4-byte BE length-prefixed frame.
    ///
    /// Returns `FrameTooLarge` rather than truncating if the encoded message
    /// exceeds [`MAX_FRAME_BYTES`].
    pub async fn send<M: prost::Message>(&mut self, msg: &M) -> Result<(), IpcError> {
        self.framed.send(encode_message(msg)?).await?;
        Ok(())
    }
}

impl ConnectionReadHalf<'_> {
    /// Receive the next prost message. Returns `Ok(None)` on clean EOF.
    pub async fn recv<M: prost::Message + Default>(&mut self) -> Result<Option<M>, IpcError> {
        decode_message(self.framed.next().await, MAX_FRAME_BYTES)
    }
}

fn encode_message<M: prost::Message>(msg: &M) -> Result<Bytes, IpcError> {
    let len = msg.encoded_len();
    if len > MAX_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge {
            size: len,
            max: MAX_FRAME_BYTES,
        });
    }
    let mut buf = BytesMut::with_capacity(len);
    msg.encode(&mut buf)?;
    Ok(buf.freeze())
}

fn decode_message<M: prost::Message + Default>(
    frame: Option<Result<BytesMut, io::Error>>,
    max_bytes: usize,
) -> Result<Option<M>, IpcError> {
    match frame {
        None => Ok(None),
        Some(Ok(bytes)) => Ok(Some(M::decode(bytes)?)),
        Some(Err(e)) => Err(map_decode_error(e, max_bytes)),
    }
}

fn map_decode_error(e: io::Error, max_bytes: usize) -> IpcError {
    // LengthDelimitedCodec rejects oversized lengths with InvalidData.
    if e.kind() == io::ErrorKind::InvalidData {
        let msg = e.to_string().to_lowercase();
        if msg.contains("max") || msg.contains("frame") {
            return IpcError::FrameTooLarge {
                size: 0,
                max: max_bytes,
            };
        }
    }
    if e.kind() == io::ErrorKind::UnexpectedEof {
        return IpcError::PeerClosed;
    }
    IpcError::Io(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prost::Message;

    /// W38's call site, which the name table below cannot see:
    /// `connect_pipe` refuses a name `local_pipe_name_opened_as_written`
    /// rejects (`None`) BEFORE anything is opened — the check and its
    /// `PipeNameNotLocal` return come ahead of the dial, and the open lives
    /// only in `connect_pipe_admitting`.
    /// `connect_pipe` is `cfg(windows)`, so a scrape is its only every-lane
    /// pin. Comment lines dropped, CRLF normalized (a Windows checkout).
    #[test]
    fn connect_pipe_checks_the_name_before_the_dial() {
        let code: String = include_str!("connection.rs")
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect();
        let anchor = concat!("pub async fn connect_pipe", "(name: &str)");
        let body = code
            .split_once(anchor)
            .unwrap_or_else(|| panic!("connection.rs no longer contains `{anchor}`"))
            .1
            .split_once("\n    }\n")
            .expect("`connect_pipe` is unclosed")
            .0;
        let at = |needle: &str| {
            body.find(needle)
                .unwrap_or_else(|| panic!("`connect_pipe` no longer contains `{needle}`"))
        };
        let checked = at(concat!(
            "if crate::local_pipe_name_opened_as_written",
            "(std::path::Path::new(name)).is_none() {"
        ));
        let refused = at("return Err(IpcError::PipeNameNotLocal {");
        let dialed = at("Self::connect_pipe_admitting(name,");
        assert!(
            checked < refused && refused < dialed,
            "the name is refused before the dial: {body}"
        );
        assert!(
            !body.contains(".open("),
            "`connect_pipe` opens nothing itself"
        );
    }

    /// W38: `connect_pipe`'s name check, on every lane. The accepted rows are
    /// every name a caller dials (the default pipe, its `-agent` twin, the
    /// HCS helper's, the test rigs'); each refused row in the second table
    /// passes the PREFIX test alone, so only `pipe_name_opens_as_written`
    /// refuses it.
    #[test]
    fn connect_pipe_dials_only_a_local_pipe_opened_as_written_table() {
        let pipe_name_is_dialable = |name: &str| {
            crate::local_pipe_name_opened_as_written(std::path::Path::new(name)).is_some()
        };
        for name in [
            r"\\.\pipe\proxenos",
            r"\\.\pipe\proxenos-agent",
            r"\\.\pipe\proxenos-dev-agent",
            r"\\.\pipe\proxenos-hcs-helper",
            r"\\.\pipe\proxenos-hcs-helper-test-4242-7",
            r"\\.\pipe\proxenos-e2e-7",
            r"\\.\pipe\proxenos-test-owner-w1-host-4242-1760000000123456789",
            r"\\.\pipe\pro.xenos",
            r"\\.\PIPE\Proxenos",
            r"\\?\pipe\proxenos",
            r"\\?\pipe\proxenos-agent",
        ] {
            assert!(pipe_name_is_dialable(name), "{name}");
        }
        for name in [
            r"\\.\pipe\../x",
            r"\\.\pipe\x/../y",
            r"\\.\pipe\./x",
            r"\\.\pipe\x/..",
            r"\\.\pipe\x/y",
            r"\\.\pipe\x/../../UNC/h/p/n",
            r"\\.\pipe\x/../../C:/probe.txt",
            r"\\?\pipe\a/../proxenos",
            r"\\.\pipe\x.",
            r"\\.\pipe\x ",
            r"\\.\pipe\proxenos-agent.",
        ] {
            assert!(
                crate::is_local_pipe_path(std::path::Path::new(name)),
                "{name}: the prefix test alone admits it"
            );
            assert!(!pipe_name_is_dialable(name), "{name}");
        }
        // Refused by the prefix test as written: the hook form unmapped
        // (`connect_pipe` takes the mapped name), mixed slashes, a file, a
        // remote pipe, the drive path the `\\` fold leaves.
        for name in [
            "//./pipe/proxenos",
            "//?/pipe/x",
            r"//./pipe\x",
            r"\\./pipe/x",
            r"//.\pipe/x",
            r"\\.\pipe/x/..",
            r"\.\pipe\proxenos",
            r"\\server\pipe\proxenos",
            r"C:\Users\x\not-a-pipe",
            "proxenos",
            "",
        ] {
            assert!(!pipe_name_is_dialable(name), "{name}");
        }
    }
    use proxenos_proto::ipc::PingResponse;

    #[test]
    fn encoded_len_under_max_is_accepted_at_compute() {
        let msg = PingResponse {
            daemon_version: "0.0.1".into(),
        };
        assert!(msg.encoded_len() < MAX_FRAME_BYTES);
    }

    /// Pins [`map_decode_error`]'s substring classification against the REAL
    /// codec error: `LengthDelimitedCodec` signals an oversized frame as
    /// `InvalidData` with a message the classifier substring-matches
    /// ("max"/"frame"). If a tokio-util upgrade rewords that message, this
    /// fails loudly instead of oversized frames silently reclassifying to
    /// `IpcError::Io`.
    #[test]
    fn oversized_frame_error_from_the_real_codec_classifies_as_frame_too_large() {
        use tokio_util::codec::Decoder;

        let mut codec = build_codec();
        // A 4-byte big-endian length prefix one past the cap; the codec
        // rejects it before reading any body bytes.
        let mut buf = BytesMut::from(&((MAX_FRAME_BYTES as u32) + 1).to_be_bytes()[..]);

        let err = codec
            .decode(&mut buf)
            .expect_err("a length prefix over MAX_FRAME_BYTES must be rejected");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        match map_decode_error(err, MAX_FRAME_BYTES) {
            IpcError::FrameTooLarge { max, .. } => assert_eq!(max, MAX_FRAME_BYTES),
            other => panic!("expected FrameTooLarge, got {other:?}"),
        }
    }
    /// `recv_at_most` limits its one frame: a frame at the limit arrives, one
    /// past it is refused on its length prefix alone, and the next `recv` takes
    /// a frame of any size again, also after a cancelled call.
    #[cfg(unix)]
    #[tokio::test]
    async fn recv_at_most_limits_one_frame() {
        use tokio::io::AsyncWriteExt as _;
        let message = |bytes: usize| PingResponse {
            daemon_version: "v".repeat(bytes),
        };
        let limit = message(100).encoded_len();
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut ours = Connection::from_uds_server(ours).unwrap();
        let mut theirs = Connection::from_uds_server(theirs).unwrap();

        theirs.send(&message(100)).await.unwrap();
        let got: PingResponse = ours.recv_at_most(limit).await.unwrap().unwrap();
        assert_eq!(got, message(100), "a frame at the limit arrives");

        let idle = std::time::Duration::from_millis(20);
        let cancelled = tokio::time::timeout(idle, ours.recv_at_most::<PingResponse>(limit)).await;
        assert!(cancelled.is_err(), "nothing was sent");
        theirs.send(&message(5000)).await.unwrap();
        let got: PingResponse = ours.recv().await.unwrap().unwrap();
        assert_eq!(got, message(5000), "the limit went with the call");

        let (ours, mut raw) = UnixStream::pair().unwrap();
        let mut ours = Connection::from_uds_server(ours).unwrap();
        let prefix = u32::try_from(limit + 1).unwrap().to_be_bytes();
        raw.write_all(&prefix).await.unwrap();
        let bound = std::time::Duration::from_secs(5);
        let refused = tokio::time::timeout(bound, ours.recv_at_most::<PingResponse>(limit))
            .await
            .expect("refused on the prefix, with no body sent");
        assert!(
            matches!(refused, Err(IpcError::FrameTooLarge { max, .. }) if max == limit),
            "{refused:?}"
        );
    }
}
