// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Named-pipe security descriptors, and the SIDs that go in them (v1.0/phase-12
//! M12.5b + R39, Windows).
//!
//! BOTH named pipes this project serves are created with a SCOPED security
//! descriptor: the M12.5b helper <-> daemon control pipe
//! ([`crate::Listener::bind_pipe_scoped`], CONNECT restricted to the per-user
//! daemon's SID + `LocalSystem`), and — since R39 — the daemon's own host
//! listener ([`crate::Listener::bind_pipe`], the same two principals via
//! [`host_pipe_sddl`]). The host listener previously took the OS DEFAULT
//! named-pipe DACL, which grants `Everyone` read; four places in this crate
//! asserted "the pipe ACL is the access boundary" while no ACL had ever been
//! constructed for it.
//!
//! [`PipeSecurity`] wraps the
//! `ConvertStringSecurityDescriptorToSecurityDescriptorW` ->
//! `SECURITY_ATTRIBUTES` path; the owned descriptor lives as long as the listener
//! (each accepted pipe instance is recreated with it) and is freed with
//! `LocalFree` on drop.
//!
//! All `unsafe` Win32 FFI in this crate stays here + `peer.rs` +
//! `user_lookup.rs` + `file_acl.rs` (`proxenos-ipc` is one of the
//! allowed-`unsafe` crates).

use std::ffi::c_void;
use std::io;

use windows_sys::Win32::Foundation::{HANDLE, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;

/// SDDL revision passed to `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
const SDDL_REVISION_1: u32 = 1;

/// An owned, self-relative `SECURITY_DESCRIPTOR` parsed from an SDDL string,
/// suitable for building the `SECURITY_ATTRIBUTES` passed when creating a
/// named-pipe instance. Immutable after construction (the kernel copies the
/// descriptor into the pipe object at `CreateNamedPipe` time), so it is
/// `Send`/`Sync`.
pub(crate) struct PipeSecurity {
    /// `LocalAlloc`'d by `ConvertStringSecurityDescriptorToSecurityDescriptorW`;
    /// freed exactly once in `Drop`. Never null after a successful construction.
    descriptor: *mut c_void,
}

impl PipeSecurity {
    /// Parse `sddl` (e.g. `"D:P(A;;FA;;;SY)(A;;FA;;;<sid>)"`) into an owned
    /// security descriptor, or an OS error if the string is malformed.
    pub(crate) fn from_sddl(sddl: &str) -> io::Result<Self> {
        let wide: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
        let mut descriptor: *mut c_void = std::ptr::null_mut();
        // SAFETY: `wide` is a valid NUL-terminated UTF-16 buffer alive for the
        // call. On success the function LocalAlloc's a self-relative security
        // descriptor into `descriptor` (owned by us, freed in Drop); the optional
        // out-size pointer is null. On failure it returns 0 and leaves
        // `descriptor` null.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        debug_assert!(!descriptor.is_null());
        Ok(Self { descriptor })
    }

    /// A `SECURITY_ATTRIBUTES` referencing this descriptor. The returned value
    /// borrows `self` (its `lpSecurityDescriptor` points into `self.descriptor`),
    /// so it must not outlive `self` and is only valid to pass to a
    /// `CreateNamedPipe`-family call while `self` is alive.
    pub(crate) fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.descriptor,
            bInheritHandle: 0,
        }
    }
}

impl Drop for PipeSecurity {
    fn drop(&mut self) {
        if !self.descriptor.is_null() {
            // SAFETY: `descriptor` was LocalAlloc'd by
            // ConvertStringSecurityDescriptorToSecurityDescriptorW and is freed
            // exactly once here.
            unsafe {
                LocalFree(self.descriptor as _);
            }
        }
    }
}

// SAFETY: the descriptor is immutable after construction and only read by the
// kernel during CreateNamedPipe; there is no interior mutability.
unsafe impl Send for PipeSecurity {}
unsafe impl Sync for PipeSecurity {}

/// Build the scoped SDDL for the daemon's HOST named pipe: the pipe object is
/// OWNED by `owner_sid` (`O:`), and a protected (`P`, no inherited ACEs) DACL
/// grants full access to `LocalSystem` (`SY`) and to `owner_sid`, and to
/// nobody else. The host listener, its agent-door twin, and the test rig
/// `create_owned_pipe_instance` all build this ONE string.
///
/// The DACL is the twin of `proxenos_hcs_helper::sddl::helper_pipe_sddl` and
/// deliberately the same shape — one string, one place, no builder.
/// Duplicated rather than shared because `proxenos-ipc` must not depend on the
/// helper crate (the helper depends on this one) and a one-line `format!` is
/// not worth a third crate.
///
/// `SY` is granted for the same reason the helper pipe grants it: a
/// `LocalSystem` service (an installer, a future supervisor) must be able to
/// reach the daemon without the DACL naming a human account. For the DACL,
/// elevation is not a separate case — an elevated process runs with the SAME
/// user SID, so `owner_sid` covers both postures, exactly as the M12.5b
/// HvSocket bind SDDL concluded. For the OWNER it is: elevation keeps the user
/// SID but changes the token's default owner to `BUILTIN\Administrators`, so
/// without the explicit `O:` an elevated proxd's pipe would be owned by that
/// group, and `Connection::connect_pipe`'s server-owner check (gortyn/phase-8
/// review W1: `LocalSystem` or the caller's own SID only) would refuse it.
pub(crate) fn host_pipe_sddl(owner_sid: &str) -> String {
    format!("O:{owner_sid}D:P(A;;FA;;;SY)(A;;FA;;;{owner_sid})")
}

/// The current process token's user SID as a string (e.g. `S-1-5-21-...`).
///
/// A deliberate ~30-line duplicate of `proxenos_hcs::current_user_sid`:
/// `proxenos-ipc` cannot depend on `proxenos-hcs` (that crate is the
/// Windows-only HCS/WinSock binding and takes a dev-dependency on THIS crate),
/// and the alternative — a fifth crate holding one Win32 token query — buys
/// nothing. Same reasoning that put a second `SDDL_REVISION_1` in
/// `file_acl.rs`.
///
/// Read from the token once per process and cached (review #667 #9: every
/// `Connection::connect_pipe` asks): a process token's user never changes
/// for the process's life (impersonation changes a THREAD's token, which this
/// does not read). Only a successful read is cached
/// (`pipe_server::read_once`), so a transient failure is retried on the next
/// call.
pub fn current_process_user_sid() -> io::Result<String> {
    static OWN_SID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    crate::pipe_server::read_once(&OWN_SID, read_process_user_sid)
}

/// The token read behind [`current_process_user_sid`].
fn read_process_user_sid() -> io::Result<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::TOKEN_QUERY;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    // SAFETY: `GetCurrentProcess` returns a pseudo-handle needing no close.
    // `OpenProcessToken` writes an owned token handle into `token` on success,
    // which is closed exactly once below.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = token_user_sid_string(token);
        CloseHandle(token);
        result
    }
}

/// Read a token's `TokenUser` SID and stringify it.
///
/// Shared by [`current_process_user_sid`] (the daemon's own token, for the
/// pipe DACL) and by `peer::read_named_pipe_client_sid` (the CLIENT's token,
/// reached by impersonation, for attribution) — the two halves of R39, so the
/// SID in the DACL and the SID in `PeerInfo` are produced by one function and
/// cannot disagree in format.
///
/// # Safety
/// `token` must be a valid token handle opened with `TOKEN_QUERY`.
pub(crate) unsafe fn token_user_sid_string(token: HANDLE) -> io::Result<String> {
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_USER, TokenUser};

    // SAFETY: `token` is a live handle opened with `TOKEN_QUERY` — the
    // caller's obligation under this fn's `# Safety` clause, upheld by
    // `current_process_user_sid` (OpenProcessToken) and by
    // `peer::read_named_pipe_client_sid` (OpenThreadToken), each of which
    // closes it only after this returns.
    //
    // `GetTokenInformation` is called in the documented size-then-fill shape:
    // the first call passes a null buffer and length 0, is EXPECTED to fail,
    // and writes only `len`; a zero `len` means it failed for some other
    // reason and we bail before allocating. The second call gets a buffer we
    // own of exactly `len` bytes.
    //
    // `token_user` reinterprets that filled buffer as the `TOKEN_USER` the
    // API just wrote there, and `User.Sid` points INTO `buf` rather than to a
    // separate allocation — so `buf` must outlive the
    // `ConvertSidToStringSidW` call that reads through it, and it does (it
    // lives to the end of the block).
    //
    // On success `ConvertSidToStringSidW` LocalAlloc's a NUL-terminated
    // UTF-16 string into `wstr`; that terminator is what bounds the walk
    // below, and the slice is built from the count found strictly before it.
    // `from_utf16_lossy` COPIES, so the `LocalFree` that follows cannot
    // invalidate the returned `String`. `wstr` is freed exactly once, on the
    // only path that reaches a non-null value — the failure arm leaves it
    // null, so there is nothing to free and nothing leaked.
    unsafe {
        let mut len: u32 = 0;
        // First call sizes the buffer (returns 0 + ERROR_INSUFFICIENT_BUFFER).
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u8; len as usize];
        if GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) == 0 {
            return Err(io::Error::last_os_error());
        }
        let token_user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut wstr: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(token_user.User.Sid, &mut wstr) == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut n = 0usize;
        while *wstr.add(n) != 0 {
            n += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(wstr, n));
        LocalFree(wstr.cast());
        Ok(sid)
    }
}

// The ungated `crate::ERROR_PIPE_BUSY` is the platform's value, not a guess.
const _: () =
    assert!(crate::ERROR_PIPE_BUSY == windows_sys::Win32::Foundation::ERROR_PIPE_BUSY as i32);

/// The impersonation level the daemon grants an upstream agent pipe's SERVER
/// when it dials it (gortyn/8.1, P8-7; PRD decision 4): the `security_qos_flags`
/// both upstream dials and the startup probe pass, set HERE and nowhere else.
///
/// ANONYMOUS — the server can neither impersonate nor even identify the daemon
/// — the least that serves the seat, MEASURED on mjolnir (M8.1, 2026-10-13):
/// from the seat's own shape (an Interactive task, session 1) the agent lists
/// AND signs at anonymous, identification and impersonation alike (inferred,
/// not read from the agent's source: it resolves its client through the
/// client process rather than pipe impersonation). Lowered from tokio's
/// identification default by the operator's ruling the same day. Also
/// measured: from a NETWORK logon (an SSH session) the agent lists but
/// refuses to sign through this dial at ALL THREE levels, impersonation
/// included (M8.1, 4fcd3a68) — so no level makes an SSH-launched proxd sign,
/// and it is not a supported seat. (gortyn/8.0's `ssh-keygen -Y sign` did sign
/// from such a session; what differs is NOT the level, and is not known.)
/// Raising the level would hand the daemon's token to whoever serves the pipe,
/// which only the owner check before the first frame bounds.
///
/// `SECURITY_SQOS_PRESENT` is folded in: `SECURITY_ANONYMOUS` is 0, which
/// alone means "no QoS given" — and CreateFile's default is IMPERSONATION.
/// With it folded the value means anonymous to ANY consumer; tokio's
/// `ClientOptions::security_qos_flags` ORs the same bit in itself, so the
/// flags reaching CreateFileW are bit-identical to before (review N2).
pub const UPSTREAM_PIPE_QOS: u32 = windows_sys::Win32::Storage::FileSystem::SECURITY_SQOS_PRESENT
    | windows_sys::Win32::Storage::FileSystem::SECURITY_ANONYMOUS;

// The reviewed level (gortyn/8.1, operator ruling 2026-10-13): changing
// `UPSTREAM_PIPE_QOS` is a security decision and fails the build until this
// pin moves with it (review N1). SQOS_PRESENT = 0x0010_0000, ANONYMOUS = 0.
const _: () = assert!(UPSTREAM_PIPE_QOS == 0x0010_0000);

/// The SID that OWNS the named-pipe object behind `pipe`, read through the
/// CLIENT's handle (gortyn/8.1, P8-7a). The owner belongs to the pipe OBJECT,
/// which every instance shares: it names the creator of the pipe's FIRST
/// instance (or the owner that creator's descriptor set), not necessarily the
/// server of the instance this client joined. That it also names that server
/// rests on the server's DACL denying `FILE_CREATE_PIPE_INSTANCE` to other
/// accounts (measured for the OpenSSH agent's pipe on mjolnir). And a holder
/// of `SeRestorePrivilege` (an elevated administrator or backup operator) can
/// set any owner at all (gortyn/phase-8 review W25). The upstream dial
/// compares it with [`crate::pipe_server_admitted`] before sending a byte.
///
/// The owner rather than `GetNamedPipeServerProcessId` → process → token:
/// that walk names whatever process holds the PID by the time it is opened
/// (the reason `peer.rs` avoids it for the daemon's own attribution), and a
/// non-elevated daemon cannot open a `LocalSystem` service's token at all.
/// Measured on mjolnir (2026-10-13): through a client handle the agent pipe
/// answers `O:SY`. An owner-less descriptor fails the conversion and reads as
/// an error, which the dial treats as a refusal.
pub fn pipe_owner_sid(pipe: std::os::windows::io::BorrowedHandle<'_>) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle as _;
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::{OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID};

    // SAFETY: `pipe` is a handle borrowed for this call, so it stays open
    // until we return. A client pipe handle opened for read carries
    // READ_CONTROL (FILE_GENERIC_READ includes it), which is all
    // `GetSecurityInfo` needs for the owner. On success it LocalAlloc's ONE
    // self-relative descriptor into `descriptor` and points `owner` INTO it
    // (the group/DACL/SACL outs are null: not requested); its return value is
    // the error code itself, not `GetLastError`. `descriptor` is therefore
    // freed exactly once, after the last read through `owner`, on every path
    // past the call; on failure nothing was allocated.
    //
    // `ConvertSidToStringSidW` LocalAlloc's a NUL-terminated UTF-16 string into
    // `wstr` on success; the terminator bounds the walk, `from_utf16_lossy`
    // COPIES, and `wstr` is freed exactly once, on the only path where it is
    // non-null. The error is captured before either free can touch the
    // thread's last-error value.
    unsafe {
        let mut owner: PSID = std::ptr::null_mut();
        let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let status = GetSecurityInfo(
            pipe.as_raw_handle(),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut descriptor,
        );
        if status != 0 {
            return Err(io::Error::from_raw_os_error(status as i32));
        }
        let mut wstr: *mut u16 = std::ptr::null_mut();
        let result = if ConvertSidToStringSidW(owner, &mut wstr) == 0 {
            Err(io::Error::last_os_error())
        } else {
            let mut n = 0usize;
            while *wstr.add(n) != 0 {
                n += 1;
            }
            let sid = String::from_utf16_lossy(std::slice::from_raw_parts(wstr, n));
            LocalFree(wstr.cast());
            Ok(sid)
        };
        LocalFree(descriptor);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_pipe_sddl_is_protected_and_never_world() {
        let sid = "S-1-5-21-720390108-2935705586-3133287330-1000";
        let s = host_pipe_sddl(sid);
        assert_eq!(s, format!("O:{sid}D:P(A;;FA;;;SY)(A;;FA;;;{sid})"));
        // Owned by the daemon's account (review W1), never left to the token's
        // default owner — which is `BUILTIN\Administrators` when elevated.
        assert!(s.starts_with(&format!("O:{sid}D:")));
        // Protected: no inherited ACEs can widen it.
        assert!(s.contains("D:P("));
        // Never World / Everyone (`WD`), never Authenticated Users (`AU`) —
        // the OS default named-pipe DACL grants both, which is the defect.
        assert!(!s.contains(";WD)"));
        assert!(!s.contains(";AU)"));
        // Exactly two ACEs: LocalSystem and the owner.
        assert_eq!(s.matches("(A;;").count(), 2);
    }

    fn rig_name(tag: &str) -> String {
        format!(
            r"\\.\pipe\proxenos-test-owner-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )
    }

    /// P8-7a's first pin, at the read: a pipe whose server sets ITS OWN
    /// account as the owner (`O:<sid>`, so an elevated test process is not
    /// reported as `BUILTIN\Administrators`) reads back as that account
    /// through a CLIENT handle opened at `UPSTREAM_PIPE_QOS`, and the predicate
    /// admits it exactly when the handed set names it.
    #[tokio::test]
    async fn the_owner_read_through_a_client_handle_names_the_pipes_server() {
        use std::os::windows::io::AsHandle as _;
        use tokio::net::windows::named_pipe::ClientOptions;

        let sid = current_process_user_sid().expect("the current process has a user SID");
        let name = rig_name("explicit");
        let security = PipeSecurity::from_sddl(&format!("O:{sid}D:P(A;;FA;;;{sid})"))
            .expect("an owner + DACL SDDL parses");
        // The production creator, so this test adds no `unsafe` block of its
        // own (gortyn/phase-8 review W16); the review's fixes add further
        // blocks in this crate (the gortyn/phase-8 PRD's decision 14
        // amendment).
        let _server = crate::listener::create_pipe_instance(name.as_ref(), true, &security)
            .expect("the rig's pipe binds");
        let client = ClientOptions::new()
            .security_qos_flags(UPSTREAM_PIPE_QOS)
            .open(&name)
            .expect("the rig's pipe opens");

        let owner = pipe_owner_sid(client.as_handle()).expect("the owner reads");
        assert_eq!(owner, sid, "the rig's server is this account");
        assert!(crate::pipe_server_admitted(
            &owner,
            &[crate::LOCAL_SYSTEM_SID, sid.as_str()]
        ));
        assert!(!crate::pipe_server_admitted(
            &owner,
            &[crate::LOCAL_SYSTEM_SID]
        ));
    }

    /// `create_owned_pipe_instance` (gortyn/8.2): the owner reads back as this
    /// process's own SID through a client handle at `UPSTREAM_PIPE_QOS` —
    /// elevated or not — so the upstream dial's production set (`LocalSystem`
    /// + the daemon's own SID) admits a rig's stand-in agent; and a successor
    /// instance carries the same owner.
    #[tokio::test]
    async fn an_owned_pipe_instance_is_owned_by_this_process_elevated_or_not() {
        use std::os::windows::io::AsHandle as _;
        use tokio::net::windows::named_pipe::ClientOptions;

        let sid = current_process_user_sid().expect("the current process has a user SID");
        let name = rig_name("owned");
        let _first =
            crate::create_owned_pipe_instance(name.as_ref(), true).expect("the owned pipe binds");
        let _second = crate::create_owned_pipe_instance(name.as_ref(), false)
            .expect("a successor instance binds");
        // Two opens take the two instances, one each.
        for _ in 0..2 {
            let client = ClientOptions::new()
                .security_qos_flags(UPSTREAM_PIPE_QOS)
                .open(&name)
                .expect("an instance opens");
            let owner = pipe_owner_sid(client.as_handle()).expect("the owner reads");
            assert_eq!(
                owner, sid,
                "the instance is this process's own, never Administrators"
            );
        }
        // A second FIRST instance must not claim a name already served.
        assert!(crate::create_owned_pipe_instance(name.as_ref(), true).is_err());
    }

    /// The same read on a pipe that takes the DEFAULT owner (what the daemon's
    /// rigs bind): the client handle reports exactly what the server's own
    /// handle reports — the object's ground truth.
    #[tokio::test]
    async fn the_client_handle_reads_the_owner_the_server_handle_reads() {
        use std::os::windows::io::AsHandle as _;
        use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

        let name = rig_name("default");
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&name)
            .expect("the rig's pipe binds");
        let truth = pipe_owner_sid(server.as_handle()).expect("the server's handle reads");
        let client = ClientOptions::new()
            .security_qos_flags(UPSTREAM_PIPE_QOS)
            .open(&name)
            .expect("the rig's pipe opens");
        let owner = pipe_owner_sid(client.as_handle()).expect("a client handle reads the owner");
        assert_eq!(owner, truth, "the client sees the object's owner");
        assert!(owner.starts_with("S-1-"), "a SID string: {owner}");
    }

    #[test]
    fn a_real_process_sid_round_trips_into_the_sddl() {
        let sid = current_process_user_sid().expect("the current process has a user SID");
        assert!(
            sid.starts_with("S-1-"),
            "expected an SDDL SID string, got {sid}"
        );
        assert!(host_pipe_sddl(&sid).contains(&sid));
        // And the descriptor actually parses — an SDDL string that Windows
        // refuses would fail the bind at startup rather than here.
        PipeSecurity::from_sddl(&host_pipe_sddl(&sid)).expect("SDDL must parse");
    }

    /// Serve one connection on `server` and count the bytes the client sends
    /// before it goes away (EOF or a broken pipe both end the count).
    fn count_bytes(
        mut server: tokio::net::windows::named_pipe::NamedPipeServer,
    ) -> tokio::task::JoinHandle<usize> {
        use tokio::io::AsyncReadExt as _;
        tokio::spawn(async move {
            server.connect().await.expect("the client opens the pipe");
            let mut seen = Vec::new();
            let _ = server.read_to_end(&mut seen).await;
            seen.len()
        })
    }

    /// Review W1 through the real pipe: `connect_pipe`'s check refuses a
    /// server its set does not name AFTER the open and BEFORE any byte — the
    /// server sees the client come and go with zero bytes — and the error
    /// names the owner it read. A rig cannot serve as another account, so
    /// (the upstream dial's pattern) the set handed in excludes the rig's own
    /// SID and the rig stands in for the squatter. A splice that skips the
    /// owner check hands the connection back and turns this red.
    #[tokio::test]
    async fn connect_pipe_refuses_a_server_outside_the_set_before_a_byte() {
        let own = current_process_user_sid().expect("the current process has a user SID");
        assert_ne!(own, crate::LOCAL_SYSTEM_SID, "the rig is not SYSTEM");
        let name = rig_name("w1-squat");
        let server =
            crate::create_owned_pipe_instance(name.as_ref(), true).expect("the rig's pipe binds");
        let counted = count_bytes(server);
        let refused =
            crate::Connection::connect_pipe_admitting(&name, &[crate::LOCAL_SYSTEM_SID]).await;
        match refused {
            Ok(_) => panic!("a server outside the set was handed to the caller"),
            Err(crate::IpcError::PipeServerNotAdmitted { owner, .. }) => {
                assert_eq!(owner, own, "the refusal names the owner read")
            }
            Err(other) => panic!("refused by something other than the owner check: {other}"),
        }
        assert_eq!(
            counted.await.unwrap(),
            0,
            "no byte reaches a refused server"
        );
    }

    /// Review W1 on the PRODUCTION set: a pipe owned by `BUILTIN\Administrators`
    /// — what an elevated server's pipe is owned by when it names no owner —
    /// is refused by `connect_pipe` itself (§Administrators: never admitted),
    /// before any byte. Only an elevated process may assign that owner, so a
    /// non-elevated run cannot build the rig and says DEFERRED.
    #[tokio::test]
    async fn connect_pipe_refuses_an_administrators_owned_server() {
        const ERROR_INVALID_OWNER: i32 = 1307;
        const ADMINISTRATORS_SID: &str = "S-1-5-32-544";
        let own = current_process_user_sid().expect("the current process has a user SID");
        let name = rig_name("w1-admins");
        let security = PipeSecurity::from_sddl(&format!("O:BAD:P(A;;FA;;;SY)(A;;FA;;;{own})"))
            .expect("an Administrators-owner SDDL parses");
        // The production creator, not a test-only `unsafe` block (review W16).
        let created = crate::listener::create_pipe_instance(name.as_ref(), true, &security);
        let server = match created {
            Ok(server) => server,
            Err(error) if error.raw_os_error() == Some(ERROR_INVALID_OWNER) => {
                eprintln!(
                    "DEFERRED[not-elevated]: connect_pipe_refuses_an_administrators_owned_server \
                     needs an elevated process to assign the Administrators owner"
                );
                return;
            }
            Err(error) => panic!("the rig's pipe binds: {error}"),
        };
        let counted = count_bytes(server);
        match crate::Connection::connect_pipe(&name).await {
            Ok(_) => panic!("an Administrators-owned server was admitted"),
            Err(crate::IpcError::PipeServerNotAdmitted { owner, .. }) => {
                assert_eq!(owner, ADMINISTRATORS_SID)
            }
            Err(other) => panic!("refused by something other than the owner check: {other}"),
        }
        assert_eq!(
            counted.await.unwrap(),
            0,
            "no byte reaches a refused server"
        );
    }

    /// Review W1's other half: proxd's own pipe, bound through
    /// `Listener::bind_pipe` (`host_pipe_sddl`, `O:<own SID>`), is admitted by
    /// the production `connect_pipe` and carries a frame — elevated or not.
    /// On an elevated run (an Administrator console; the CI Windows lane's saga
    /// runner is NETWORK SERVICE, not elevated) this pins the `O:`: without
    /// it the pipe is owned by `BUILTIN\Administrators` and the check refuses.
    #[tokio::test]
    async fn connect_pipe_admits_the_host_pipe_elevated_or_not() {
        use proxenos_proto::ipc::PingRequest;

        let own = current_process_user_sid().expect("the current process has a user SID");
        let name = rig_name("w1-host");
        let listener = crate::Listener::bind_pipe(name.clone()).expect("bind_pipe");
        let server = tokio::spawn(async move {
            let (_peer, mut conn) = listener.accept().await.expect("accept");
            let request: Option<PingRequest> = conn.recv().await.expect("recv");
            request.is_some()
        });
        let mut client = crate::Connection::connect_pipe(&name)
            .await
            .expect("proxd's own pipe is admitted");
        client.send(&PingRequest {}).await.expect("send");
        assert!(server.await.unwrap(), "the frame reached the server");

        // The owner the check admitted is this account, read off the object.
        use std::os::windows::io::AsHandle as _;
        let name2 = rig_name("w1-host-owner");
        let _listener = crate::Listener::bind_pipe(name2.clone()).expect("bind_pipe");
        let raw = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(&name2)
            .expect("the host pipe opens");
        assert_eq!(pipe_owner_sid(raw.as_handle()).expect("owner"), own);
    }

    /// gortyn/phase-8 code security review, W38: `connect_pipe` refuses a
    /// name that is not a local pipe path BEFORE it opens anything. The rig
    /// is the case the owner check cannot catch alone: a regular FILE this
    /// account created opens, and W1 reads its owner like a pipe's — this
    /// account, admitted (or, elevated, Administrators, refused only after
    /// the open). Plus the drive path KnownHostsCommand's `\\` fold used to
    /// hand `known-hosts`, a `..` that resolves out of `pipe\`, and a
    /// relative name.
    #[tokio::test]
    async fn connect_pipe_refuses_a_name_that_is_not_a_local_pipe() {
        let dir = tempfile::tempdir().expect("tempdir");
        let file = dir.path().join("not-a-pipe");
        std::fs::write(&file, b"").expect("the rig's file");
        let file = file.to_str().expect("UTF-8 temp path").to_owned();
        let folded = format!(r"\.\pipe\proxenos-test-w38-{}", std::process::id());
        // A `..` that resolves out of `pipe\`: the prefix test admits it,
        // `pipe_name_opens_as_written` does not (W38's follow-up).
        let climbs = format!(r"\\.\pipe\x/../proxenos-test-w38-{}", std::process::id());
        for name in [file.as_str(), folded.as_str(), climbs.as_str(), "proxenos"] {
            match crate::Connection::connect_pipe(name).await {
                Ok(_) => panic!("{name}: a non-pipe name was opened as a server"),
                Err(crate::IpcError::PipeNameNotLocal { pipe }) => assert_eq!(pipe, name),
                Err(other) => panic!("{name}: refused only after an open: {other}"),
            }
        }
    }
}
