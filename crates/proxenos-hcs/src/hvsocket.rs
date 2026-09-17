// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The host HvSocket listener (`cfg(target_os = "windows")`). Binds an AF_HYPERV
//! stream socket for a per-UVM service GUID and accepts the guest's control
//! connection, yielding an owned socket + the connecting UVM's hypervisor-stamped
//! `VmId`. All WinSock `unsafe` FFI is confined here.

use std::os::windows::io::{FromRawSocket, OwnedSocket, RawSocket};
use std::sync::Once;

use proxenos_types::Guid;
use windows_sys::Win32::Networking::WinSock::{
    INVALID_SOCKET, SOCKADDR, SOCKET, SOCKET_ERROR, WSADATA, WSAGetLastError, WSAStartup, accept,
    bind, closesocket, getpeername, listen, socket,
};
use windows_sys::core::GUID;

use crate::error::HcsError;
use crate::service::{fields_to_guid, guid_to_fields};

// hvsocket.h constants — windows-sys exposes none of these.
const AF_HYPERV: i32 = 34;
const HV_PROTOCOL_RAW: i32 = 1;
const SOCK_STREAM: i32 = 1;

/// `SOCKADDR_HV` from `hvsocket.h`: AF_HYPERV addressing is `(VmId, ServiceId)`.
/// Embeds `windows_sys::core::GUID` (align 4) — NOT a `[u8; 16]` (align 1), which
/// would misalign `ServiceId` and corrupt the wire address.
#[repr(C)]
#[derive(Clone, Copy)]
struct SockaddrHv {
    family: u16,
    reserved: u16,
    vm_id: GUID,
    service_id: GUID,
}

// Layout guard: { u16, u16, GUID, GUID } = 4 + 16 + 16 = 36, align 4 (GUID.data1: u32).
const _: () = {
    assert!(core::mem::size_of::<SockaddrHv>() == 36);
    assert!(core::mem::align_of::<SockaddrHv>() == 4);
    assert!(core::mem::offset_of!(SockaddrHv, vm_id) == 4);
    assert!(core::mem::offset_of!(SockaddrHv, service_id) == 20);
};

fn to_win_guid(g: Guid) -> GUID {
    let (data1, data2, data3, data4) = guid_to_fields(g);
    GUID {
        data1,
        data2,
        data3,
        data4,
    }
}

fn from_win_guid(w: GUID) -> Guid {
    fields_to_guid(w.data1, w.data2, w.data3, w.data4)
}

/// Initialize WinSock once per process; never `WSACleanup` — a library can't tear
/// down process-global WinSock (std leaks its own init the same way). A raw
/// windows-sys `socket()` does not trigger std's lazy WinSock init, so we must.
fn ensure_wsa_started() {
    static WSA_INIT: Once = Once::new();
    WSA_INIT.call_once(|| {
        // SAFETY: WSAStartup with version 2.2 into a zeroed WSADATA out-param. A
        // nonzero return surfaces lazily as a socket() failure.
        let mut data: WSADATA = unsafe { core::mem::zeroed() };
        let _ = unsafe { WSAStartup(0x0202, &mut data) };
    });
}

fn last_wsa() -> i32 {
    // SAFETY: WSAGetLastError reads thread-local WinSock error state.
    unsafe { WSAGetLastError() }
}

fn close_socket(sock: SOCKET) {
    // SAFETY: sock is a valid socket handle; closesocket releases it.
    unsafe {
        closesocket(sock);
    }
}

/// A host-side HvSocket listener.
pub struct HvSocketListener {
    sock: SOCKET,
}

impl HvSocketListener {
    /// Bind + listen an AF_HYPERV stream socket for `service_id`, addressed to
    /// `vm_id` (the per-UVM compute-system GUID).
    ///
    /// This is the production host-listen path the spike did not cover (it did
    /// host-CONNECT). On Mjolnir this resolves the host-listen addressing: if
    /// binding a specific child `VmId` is rejected, the fallback is a wildcard
    /// `VmId` — [`accept`](Self::accept) reads the connecting child's true `VmId`
    /// via `getpeername` either way.
    pub fn bind(vm_id: Guid, service_id: Guid) -> Result<Self, HcsError> {
        ensure_wsa_started();
        // SAFETY: create an AF_HYPERV raw stream socket; INVALID_SOCKET on failure.
        let sock = unsafe { socket(AF_HYPERV, SOCK_STREAM, HV_PROTOCOL_RAW) };
        if sock == INVALID_SOCKET {
            return Err(HcsError::WinSock {
                context: "socket(AF_HYPERV)",
                code: last_wsa(),
            });
        }
        let addr = SockaddrHv {
            family: AF_HYPERV as u16,
            reserved: 0,
            vm_id: to_win_guid(vm_id),
            service_id: to_win_guid(service_id),
        };
        // SAFETY: addr is a valid SOCKADDR_HV of size_of::<SockaddrHv>() bytes.
        let rc = unsafe {
            bind(
                sock,
                (&raw const addr).cast::<SOCKADDR>(),
                core::mem::size_of::<SockaddrHv>() as i32,
            )
        };
        if rc == SOCKET_ERROR {
            let code = last_wsa();
            close_socket(sock);
            return Err(HcsError::WinSock {
                context: "bind(SOCKADDR_HV)",
                code,
            });
        }
        // SAFETY: listen on the bound socket (backlog 1; one control connection).
        let rc = unsafe { listen(sock, 1) };
        if rc == SOCKET_ERROR {
            let code = last_wsa();
            close_socket(sock);
            return Err(HcsError::WinSock {
                context: "listen",
                code,
            });
        }
        Ok(Self { sock })
    }

    /// Accept one HvSocket connection, yielding the owned socket + the connecting
    /// UVM's hypervisor-stamped `VmId`. Runs the blocking WinSock `accept` on the
    /// blocking pool (the per-UVM control listener accepts ~once; tokio/IOCP
    /// integration of an AF_HYPERV socket is M12.3's question).
    pub async fn accept(&self) -> Result<OwnedHvSocket, HcsError> {
        // SOCKET is a usize handle (Send + Copy); move the listening handle into
        // the blocking task. The task never closes it — only the accepted socket.
        let listen_sock = self.sock;
        tokio::task::spawn_blocking(move || blocking_accept(listen_sock))
            .await
            .map_err(|e| HcsError::Io {
                context: "accept join",
                source: std::io::Error::other(e),
            })?
    }
}

/// What an [`HvSocketListener::accept`] failure means for the loop that
/// called it — the WinSock twin of `proxenos_ipc`'s Unix classification
/// (future/0089). `RetryNow`: a per-connection fault (the peer reset or
/// aborted between readiness and accept), accept again at once. `Backoff`:
/// host-wide resource exhaustion, pause before retrying. `Fatal`: the
/// listener itself is unusable (closed, not a socket, invalid) — end the
/// loop, and say so at WARN or above.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptFault {
    /// A per-connection fault; retry immediately.
    RetryNow,
    /// Resource exhaustion; retry after a pause.
    Backoff,
    /// The listener cannot accept again.
    Fatal,
}

/// Classify an `accept` error by its `WSAGetLastError` code. Anything that
/// is not a WinSock code (the blocking task's join error) is fatal: the
/// accept never ran and nothing says a retry would.
pub fn classify_accept_error(e: &HcsError) -> AcceptFault {
    use windows_sys::Win32::Networking::WinSock::{
        WSAECONNABORTED, WSAECONNRESET, WSAEINTR, WSAEMFILE, WSAENOBUFS,
    };
    match e {
        HcsError::WinSock { code, .. } if *code == WSAEMFILE || *code == WSAENOBUFS => {
            AcceptFault::Backoff
        }
        HcsError::WinSock { code, .. }
            if *code == WSAECONNRESET || *code == WSAECONNABORTED || *code == WSAEINTR =>
        {
            AcceptFault::RetryNow
        }
        _ => AcceptFault::Fatal,
    }
}

impl Drop for HvSocketListener {
    fn drop(&mut self) {
        // Closing the listening socket also releases any parked blocking accept().
        close_socket(self.sock);
    }
}

fn blocking_accept(listen_sock: SOCKET) -> Result<OwnedHvSocket, HcsError> {
    // SAFETY: zeroed SOCKADDR_HV out-param (all-integer fields).
    let mut peer: SockaddrHv = unsafe { core::mem::zeroed() };
    let mut plen = core::mem::size_of::<SockaddrHv>() as i32;
    // SAFETY: accept on the listening socket; peer/plen receive the remote address.
    let accepted = unsafe { accept(listen_sock, (&raw mut peer).cast::<SOCKADDR>(), &mut plen) };
    if accepted == INVALID_SOCKET {
        return Err(HcsError::WinSock {
            context: "accept",
            code: last_wsa(),
        });
    }
    // The hypervisor stamps the connecting UVM's VmId; getpeername is the canonical
    // read (falling back to accept's out-param if it ever fails).
    let vm_id = peer_vm_id(accepted).unwrap_or_else(|| from_win_guid(peer.vm_id));
    // SAFETY: `accepted` is a valid, exclusively-owned socket adopted exactly once.
    let socket = unsafe { OwnedSocket::from_raw_socket(accepted as RawSocket) };
    Ok(OwnedHvSocket { socket, vm_id })
}

fn peer_vm_id(sock: SOCKET) -> Option<Guid> {
    // SAFETY: zeroed SOCKADDR_HV out-param.
    let mut name: SockaddrHv = unsafe { core::mem::zeroed() };
    let mut nlen = core::mem::size_of::<SockaddrHv>() as i32;
    // SAFETY: getpeername on a connected socket fills `name`/`nlen`.
    let rc = unsafe { getpeername(sock, (&raw mut name).cast::<SOCKADDR>(), &mut nlen) };
    if rc == 0 {
        Some(from_win_guid(name.vm_id))
    } else {
        None
    }
}

/// An accepted HvSocket connection: the owned socket + the connecting UVM's
/// hypervisor-stamped `VmId`. Convert into the `OwnedSocket` that
/// `proxenos_ipc::Connection::from_owned_hvsocket(sock, vm_id)` adopts.
pub struct OwnedHvSocket {
    socket: OwnedSocket,
    vm_id: Guid,
}

impl OwnedHvSocket {
    /// The connecting UVM's `VmId` (its compute-system GUID), read via `getpeername`.
    pub fn vm_id(&self) -> Guid {
        self.vm_id
    }

    /// Consume into the `OwnedSocket` (for `from_owned_hvsocket`).
    pub fn into_owned_socket(self) -> OwnedSocket {
        self.socket
    }

    /// Consume into the `(OwnedSocket, vm_id)` pair `from_owned_hvsocket` wants.
    pub fn into_parts(self) -> (OwnedSocket, Guid) {
        (self.socket, self.vm_id)
    }
}

#[cfg(test)]
mod accept_fault_tests {
    use super::*;
    use windows_sys::Win32::Networking::WinSock::{
        WSAEBADF, WSAECONNABORTED, WSAECONNRESET, WSAEINTR, WSAEINVAL, WSAEMFILE, WSAENOBUFS,
        WSAENOTSOCK,
    };

    fn winsock(code: i32) -> HcsError {
        HcsError::WinSock {
            context: "accept",
            code,
        }
    }

    /// future/0089: the WSA code table. Proved to discriminate by moving
    /// `WSAEMFILE` to the fatal arm (the exhaustion row goes red).
    #[test]
    fn hvsocket_accept_fault_table() {
        for code in [WSAEMFILE, WSAENOBUFS] {
            assert_eq!(
                classify_accept_error(&winsock(code)),
                AcceptFault::Backoff,
                "WSA {code} is exhaustion, not a broken listener"
            );
        }
        for code in [WSAECONNRESET, WSAECONNABORTED, WSAEINTR] {
            assert_eq!(
                classify_accept_error(&winsock(code)),
                AcceptFault::RetryNow,
                "WSA {code} is a per-connection fault"
            );
        }
        for code in [WSAEBADF, WSAENOTSOCK, WSAEINVAL] {
            assert_eq!(
                classify_accept_error(&winsock(code)),
                AcceptFault::Fatal,
                "WSA {code} means the listener is unusable"
            );
        }
        assert_eq!(
            classify_accept_error(&HcsError::Io {
                context: "accept join",
                source: std::io::Error::other("join"),
            }),
            AcceptFault::Fatal,
            "a blocking-task join error is not a WinSock fault"
        );
    }
}
