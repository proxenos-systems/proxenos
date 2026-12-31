// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Windows IPC-seam behavior tests (v1.0/phase-12 M12.1, R39).
//!
//! Exercises the `cfg(windows)` transport seam against the real OS:
//!  1. the named-pipe host `Listener` round-trip + `GetNamedPipeClientProcessId`
//!     PID attribution and `ImpersonateNamedPipeClient` SID attribution,
//!  2. the DACL the host listener actually binds, read back off the live pipe
//!     object — the assertion that "scoped" is a property of the pipe rather
//!     than of the string we passed, and
//!  3. `Connection::from_owned_hvsocket` over a loopback TCP socketpair — a real
//!     `AF_HYPERV` socket needs the `proxenos-hcs` `HvSocketListener` (M12.2);
//!     the socketpair proves the constructor + `PeerInfo.vm_id` wiring + the
//!     async-stream adoption without it,
//!  4. the host agent door's pipe — the daemon pipe's `-agent` twin — and the
//!     same DACL read back off it (gortyn/8.3), and
//!  5. the raw accept that door uses: the same attribution, unframed bytes.
//!
//! Windows-only and **opt-in** (`PROXENOS_RUN_WINDOWS_IPC_TESTS=1`). The
//! `windows` CI job arms the opt-in for its nextest step on both the hosted and
//! the self-hosted arm, so all five real-OS seam assertions execute on every PR. The
//! pure logic (the `Guid` newtype, the `PeerInfo` shape) remains covered by
//! cross-platform unit tests that always run.

#![cfg(windows)]

use proxenos_ipc::{Connection, Listener};
use proxenos_proto::ipc::{PingRequest, PingResponse};
use proxenos_types::Guid;
use std::sync::atomic::{AtomicU32, Ordering};

fn opt_in() -> bool {
    std::env::var_os("PROXENOS_RUN_WINDOWS_IPC_TESTS").is_some()
}

static PIPE_SEQ: AtomicU32 = AtomicU32::new(0);

/// Unique per `(process, sequence)` so parallel/repeated runs never collide on
/// the pipe name.
fn unique_pipe_name() -> String {
    let n = PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!(r"\\.\pipe\proxenos-test-{}-{}", std::process::id(), n)
}

#[tokio::test]
async fn named_pipe_roundtrip_attributes_client_pid() {
    if !opt_in() {
        eprintln!("skipping named_pipe_roundtrip: set PROXENOS_RUN_WINDOWS_IPC_TESTS=1");
        return;
    }
    let name = unique_pipe_name();
    let listener = Listener::bind_pipe(name.clone()).expect("bind_pipe");

    let server = tokio::spawn(async move {
        let (peer, mut conn) = listener.accept().await.expect("accept");
        // The connecting client is this very test process.
        assert_eq!(
            peer.pid,
            Some(std::process::id() as i32),
            "named-pipe peer pid should be the connecting client's pid"
        );
        assert!(peer.cid.is_none(), "named-pipe peer carries no vsock CID");
        assert!(peer.vm_id.is_none(), "host listener carries no VmId");
        // R39: and a REAL SID, not the `uid: 0` placeholder that used to be
        // the whole of a Windows peer's identity. The connecting client is
        // this process, so the SID it carries is this process's user.
        assert_eq!(
            peer.sid.as_deref(),
            Some(
                proxenos_hcs::current_user_sid()
                    .expect("current user SID")
                    .as_str()
            ),
            "named-pipe peer must carry the connecting client's real SID"
        );
        assert_eq!(
            peer.uid, 0,
            "the uid placeholder is unchanged; the SID is the identity"
        );
        let req: Option<PingRequest> = conn.recv().await.expect("recv");
        assert!(req.is_some(), "expected a PingRequest");
        conn.send(&PingResponse {
            daemon_version: "pipe-test".into(),
            sandbox_unavailable_reason: None,
        })
        .await
        .expect("send PingResponse");
    });

    let mut client = Connection::connect_pipe(&name).await.expect("connect_pipe");
    client
        .send(&PingRequest {})
        .await
        .expect("send PingRequest");
    let resp: PingResponse = client
        .recv()
        .await
        .expect("recv")
        .expect("server responds before closing");
    assert_eq!(resp.daemon_version, "pipe-test");

    server.await.expect("server task");
}

#[tokio::test]
async fn from_owned_hvsocket_roundtrip_over_tcp_socketpair() {
    if !opt_in() {
        eprintln!("skipping from_owned_hvsocket: set PROXENOS_RUN_WINDOWS_IPC_TESTS=1");
        return;
    }
    use std::os::windows::io::OwnedSocket;

    // A connected loopback TCP pair stands in for a real HvSocket: both are
    // WinSock stream sockets, so they drive the same adoption path.
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind tcp");
    let addr = listener.local_addr().expect("local_addr");
    let client_std = std::net::TcpStream::connect(addr).expect("connect tcp");
    let (server_std, _) = listener.accept().expect("accept tcp");

    let vm = Guid::from_bytes([7u8; 16]);
    let mut server = Connection::from_owned_hvsocket(OwnedSocket::from(server_std), vm)
        .expect("from_owned_hvsocket server");
    assert_eq!(server.peer().vm_id, Some(vm), "server records the VmId");
    assert!(server.peer().cid.is_none());

    let mut client =
        Connection::from_owned_hvsocket(OwnedSocket::from(client_std), Guid::from_bytes([0u8; 16]))
            .expect("from_owned_hvsocket client");

    client.send(&PingRequest {}).await.expect("send");
    let req: Option<PingRequest> = server.recv().await.expect("recv");
    assert!(req.is_some(), "server receives the PingRequest");
    server
        .send(&PingResponse {
            daemon_version: "hvsocket-test".into(),
            sandbox_unavailable_reason: None,
        })
        .await
        .expect("send resp");
    let resp: PingResponse = client.recv().await.expect("recv").expect("frame");
    assert_eq!(resp.daemon_version, "hvsocket-test");
}

/// R39: the host listener's pipe object carries a PROTECTED DACL naming
/// exactly `LocalSystem` and the daemon's own user — read back off the live
/// pipe, not merely asserted about the SDDL string we handed to Windows.
///
/// Pre-fix `bind_pipe` passed `security: None` and the kernel applied the
/// DEFAULT named-pipe security descriptor, which grants `Everyone` (`WD`)
/// generic read/write on the pipe instance. That is what made "the pipe ACL is
/// the access boundary" — asserted in four places in `proxenos-ipc` — false
/// for the one pipe that fronts the daemon's whole IPC surface.
#[tokio::test]
async fn host_pipe_dacl_names_only_the_daemon_user_and_system() {
    if !opt_in() {
        eprintln!("skipping host_pipe_dacl: set PROXENOS_RUN_WINDOWS_IPC_TESTS=1");
        return;
    }
    let name = unique_pipe_name();
    let listener = Listener::bind_pipe(name.clone()).expect("bind_pipe");

    // Read the DACL back off the live pipe object, before anything else
    // connects: the readback opens the pipe for READ_CONTROL, which consumes
    // the one idle instance `bind_pipe` stood up. (Connecting a client first
    // makes it fail with ERROR_PIPE_BUSY — observed, not guessed.) The
    // listener is dropped straight after; this asserts the descriptor, not
    // traffic.
    let sddl = read_dacl_sddl(&name).expect("read the pipe's DACL");
    drop(listener);

    let own = proxenos_hcs::current_user_sid().expect("current user SID");
    eprintln!("host pipe DACL: {sddl}");

    // The damning ones first, so a regression's failure line names the actual
    // exposure. The OS default named-pipe descriptor — what this pipe carried
    // before R39, read back on Mjolnir — is
    //   D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;BA)(A;;FR;;;WD)(A;;FR;;;AN)
    // i.e. FILE_GENERIC_READ for Everyone AND for Anonymous, unprotected.
    assert!(
        !sddl.contains(";WD)"),
        "Everyone (WD) must NOT be granted: {sddl}"
    );
    assert!(
        !sddl.contains(";AN)"),
        "Anonymous (AN) must NOT be granted: {sddl}"
    );
    assert!(
        sddl.starts_with("D:P"),
        "the DACL must be protected so no inherited ACE can widen it: {sddl}"
    );
    // And ONLY the two principals that must be there (gortyn/phase-8 review
    // W47): the whole DACL, so an extra ACE (BU, AU, a foreign SID), a deny
    // ACE, or narrower rights fail here, and the fix cannot degenerate into
    // "deny everyone, ourselves included". The live read-back is measured
    // byte-identical to this string (M8.0 transcript). The DACL only: the
    // owner `bind_pipe` names is `connect_pipe`'s check (review W1).
    let own_trustee = sddl_trustee(&own);
    assert_eq!(
        sddl,
        format!("D:P(A;;FA;;;SY)(A;;FA;;;{own_trustee})"),
        "exactly LocalSystem and the daemon's own SID {own}, full access, protected"
    );
}

/// gortyn/8.3 (P8-18): the host agent door's pipe — the daemon pipe's `-agent`
/// twin, bound through `Listener::bind_pipe` exactly as the daemon binds it —
/// carries the host pipe's protected DACL, read back off the LIVE pipe object.
/// The door forwards under the owner's capabilities, so this DACL is the whole
/// of who may reach it from another account (0082's probe re-runs it live).
#[tokio::test]
async fn agent_door_pipe_dacl_names_only_the_daemon_user_and_system() {
    if !opt_in() {
        eprintln!("skipping agent_door_pipe_dacl: set PROXENOS_RUN_WINDOWS_IPC_TESTS=1");
        return;
    }
    let daemon_pipe = unique_pipe_name();
    let door = proxenos_ipc::agent_door_pipe_name(std::path::Path::new(&daemon_pipe))
        .expect("a pipe path has a door twin");
    assert_eq!(door.to_str(), Some(format!("{daemon_pipe}-agent").as_str()));
    let listener = Listener::bind_pipe(door.as_os_str()).expect("bind the door twin");

    // As above: the readback consumes the one idle instance, so nothing else
    // connects first.
    let sddl = read_dacl_sddl(door.to_str().expect("utf-8")).expect("read the door's DACL");
    drop(listener);

    let own = proxenos_hcs::current_user_sid().expect("current user SID");
    eprintln!("agent door pipe DACL: {sddl}");
    assert!(
        !sddl.contains(";WD)"),
        "Everyone (WD) must NOT be granted: {sddl}"
    );
    assert!(
        !sddl.contains(";AN)"),
        "Anonymous (AN) must NOT be granted: {sddl}"
    );
    assert!(
        sddl.starts_with("D:P"),
        "the DACL must be protected: {sddl}"
    );
    // Exactly the host pipe's DACL, nothing more (review W47; see above).
    let own_trustee = sddl_trustee(&own);
    assert_eq!(
        sddl,
        format!("D:P(A;;FA;;;SY)(A;;FA;;;{own_trustee})"),
        "exactly LocalSystem and the daemon's own SID {own}, full access, protected"
    );
}

/// gortyn/8.3 (P8-18): the RAW accept the host agent door uses. The client is
/// attributed exactly as `accept` attributes it — this process's PID and real
/// SID, read inside `proxenos-ipc` — and the bytes pass through unframed in
/// both directions: an ssh-agent request goes in as five bytes and comes out
/// as the same five, which `accept`'s length-delimited codec would not allow.
#[tokio::test]
async fn raw_pipe_accept_attributes_the_client_and_passes_bytes_through() {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    if !opt_in() {
        eprintln!("skipping raw_pipe_accept: set PROXENOS_RUN_WINDOWS_IPC_TESTS=1");
        return;
    }
    const REQUEST_IDENTITIES: [u8; 5] = [0, 0, 0, 1, 11];
    const AGENT_FAILURE: [u8; 5] = [0, 0, 0, 1, 5];
    let name = unique_pipe_name();
    let listener = Listener::bind_pipe(name.clone()).expect("bind_pipe");

    let server = tokio::spawn(async move {
        let proxenos_ipc::RawPipeClient::Attributed(peer, mut stream) =
            listener.accept_raw_pipe().await.expect("accept_raw_pipe")
        else {
            panic!("an identification-level client is attributed, never anonymous");
        };
        assert_eq!(
            peer.pid,
            Some(std::process::id() as i32),
            "the client's pid"
        );
        assert_eq!(
            peer.sid.as_deref(),
            Some(
                proxenos_hcs::current_user_sid()
                    .expect("current user SID")
                    .as_str()
            ),
            "the client's real SID"
        );
        let mut request = [0u8; 5];
        stream.read_exact(&mut request).await.expect("read");
        assert_eq!(request, REQUEST_IDENTITIES, "raw bytes, no framing");
        stream.write_all(&AGENT_FAILURE).await.expect("write");
        stream.flush().await.expect("flush");
        // Keep the server end alive until the client has read the reply.
        let mut eof = [0u8; 1];
        let _ = stream.read(&mut eof).await;
    });

    let mut client = tokio::net::windows::named_pipe::ClientOptions::new()
        .open(&name)
        .expect("open the pipe");
    client.write_all(&REQUEST_IDENTITIES).await.expect("write");
    let mut reply = [0u8; 5];
    client.read_exact(&mut reply).await.expect("read");
    assert_eq!(reply, AGENT_FAILURE);
    drop(client);
    server.await.expect("server task");
}

/// The SDDL trustee token Windows itself emits for `sid`.
///
/// `ConvertSecurityDescriptorToStringSecurityDescriptorW` abbreviates well-known
/// trustees to their two-letter SDDL alias — `S-1-5-18` serializes as `SY`,
/// `S-1-5-20` as `NS` — so matching the raw SID text against a read-back
/// descriptor silently misses EXACTLY when the daemon runs as a service
/// account, while passing for an interactive user whose SID has no alias. That
/// is not hypothetical: the first routed CI run of this suite failed here on
/// the Windows runner, whose service identity is NETWORK SERVICE, against a
/// descriptor (`D:P(A;;FA;;;SY)(A;;FA;;;NS)`) that was entirely correct.
///
/// Ask Windows which spelling it would use instead of carrying a hand-written
/// alias table that can drift from the OS: round-trip a one-ACE descriptor
/// naming this SID through the same serializer the assertion reads.
fn sddl_trustee(sid: &str) -> String {
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW,
    };
    use windows_sys::Win32::Security::DACL_SECURITY_INFORMATION;

    const SDDL_REVISION_1: u32 = 1;

    let input = format!("D:(A;;FA;;;{sid})");
    let wide: Vec<u16> = input.encode_utf16().chain(std::iter::once(0)).collect();
    let mut sd: *mut c_void = std::ptr::null_mut();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 buffer alive for the call.
    // On success the function LocalAlloc's a descriptor into `sd`, freed exactly
    // once below; the optional out-size pointer is null.
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wide.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    assert!(ok != 0, "could not parse the probe descriptor {input}");

    let mut wstr: *mut u16 = std::ptr::null_mut();
    let mut len: u32 = 0;
    // SAFETY: `sd` is the descriptor parsed above and is still alive. On success
    // the function LocalAlloc's a NUL-terminated string into `wstr`, freed once.
    let ok = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut wstr,
            &mut len,
        )
    };
    assert!(
        ok != 0,
        "could not re-serialize the probe descriptor {input}"
    );
    // SAFETY: `wstr` is a NUL-terminated UTF-16 buffer of `len` code units.
    let out = unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(wstr, len as usize)) };
    // SAFETY: both allocations came from Win32 LocalAlloc and are freed once.
    unsafe {
        LocalFree(wstr.cast());
        LocalFree(sd.cast());
    }

    // `D:(A;;FA;;;NS)` -> `NS`. The trustee is the last field of the sole ACE.
    // The API's out-length COUNTS the terminating NUL, so the string ends
    // "NS)\0" and a naive trim_end_matches(')') strips nothing.
    let out = out.trim_end_matches('\0');
    let trustee = out
        .rsplit_once(';')
        .map(|(_, tail)| tail.trim_end_matches(')'))
        .unwrap_or_default();
    assert!(
        !trustee.is_empty(),
        "unexpected round-tripped descriptor shape: {out}"
    );
    trustee.to_string()
}

/// Read a named pipe's DACL back as an SDDL string.
///
/// Test-only Win32. Opens the pipe for `READ_CONTROL` only — which consumes
/// the listener's idle instance, so nothing else may be connected — then
/// `GetSecurityInfo(SE_KERNEL_OBJECT)` on that handle and
/// `ConvertSecurityDescriptorToStringSecurityDescriptorW` to get back the same
/// grammar `bind_pipe` fed in. Reading through the HANDLE rather than by name
/// matters for the pre-fix comparison: a pipe created with NULL security
/// attributes has no DACL that `GetNamedSecurityInfoW(SE_FILE_OBJECT)` will
/// return (it answers ERROR_INVALID_PARAMETER), whereas the kernel-object
/// query returns the default descriptor verbatim — so the discriminating run
/// prints the ACEs that were actually there instead of an errno.
fn read_dacl_sddl(pipe_name: &str) -> Result<String, std::io::Error> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};

    /// `READ_CONTROL` from winnt.h — the standard right needed to read an
    /// object's security descriptor, and nothing else. Frozen NT ABI; declared
    /// locally for the same reason `file_acl.rs` declares its access masks
    /// (windows-sys files them under a module enabled for nothing else).
    const READ_CONTROL: u32 = 0x0002_0000;
    const SDDL_REVISION_1: u32 = 1;

    let pipe = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL)
        .open(pipe_name)?;

    let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: the handle is borrowed from `pipe`, which outlives the call. On
    // success the function LocalAlloc's a security descriptor into `sd`, which
    // we own and free exactly once below; the four optional out-pointers are
    // null because only the DACL is requested.
    let rc = unsafe {
        GetSecurityInfo(
            pipe.as_raw_handle(),
            SE_KERNEL_OBJECT,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if rc != ERROR_SUCCESS {
        return Err(std::io::Error::from_raw_os_error(rc as i32));
    }

    let mut wstr: *mut u16 = std::ptr::null_mut();
    let mut len: u32 = 0;
    // SAFETY: `sd` is the descriptor returned above and is still alive. On
    // success the function LocalAlloc's a NUL-terminated string into `wstr`,
    // freed exactly once below.
    let ok = unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            sd,
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut wstr,
            &mut len,
        )
    };
    if ok == 0 {
        let e = std::io::Error::last_os_error();
        // SAFETY: `sd` was LocalAlloc'd by GetSecurityInfo.
        unsafe { LocalFree(sd.cast()) };
        return Err(e);
    }
    // SAFETY: `wstr` is a NUL-terminated UTF-16 buffer of `len` code units
    // (excluding the terminator) produced by the call above.
    let out = unsafe { String::from_utf16_lossy(std::slice::from_raw_parts(wstr, len as usize)) };
    // SAFETY: both allocations came from Win32 LocalAlloc and are freed once.
    unsafe {
        LocalFree(wstr.cast());
        LocalFree(sd.cast());
    }
    // The out-length counts the terminating NUL. Harmless for the contains()
    // assertions above, but it leaks into their failure messages and would
    // silently defeat any suffix match.
    Ok(out.trim_end_matches('\0').to_string())
}
