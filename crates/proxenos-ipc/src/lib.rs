// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Length-delimited prost IPC transport with per-platform peer attribution.
//!
//! The daemon's **host listener** binds a Unix-domain socket on Unix (peer UID
//! verified via `SO_PEERCRED` on Linux / `getpeereid` on macOS) or a **named
//! pipe** on Windows (peer PID via `GetNamedPipeClientProcessId`; the pipe ACL
//! is the access boundary — NT has no UID analog). Per-sandbox control channels
//! are adopted from an already-open socket — a vsock fd on Unix
//! (`Connection::from_owned_vsock_fd`) or an HvSocket on Windows
//! (`Connection::from_owned_hvsocket`, the AVF/HCS twin). Every transport
//! carries the same length-delimited prost frames (`proxenos_proto::ipc`) over
//! the one transport-agnostic [`Connection`].
//!
//! The native-Windows sandbox tier is the HCS Linux-UVM backend (ADR 0013) —
//! there is no WSL2 path; this `cfg(windows)` seam (named-pipe listener +
//! HvSocket adoption + `PeerInfo.vm_id`) is its foundation (v1.0/phase-12
//! M12.1). `vsock` (macOS/Linux) stays Unix-only; `user_lookup` (UID↔name on
//! Unix, SID↔name on Windows) is compiled everywhere with a per-platform arm.
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(missing_docs)]

mod error;

pub use error::IpcError;

// Owed release-readiness/t8/05: whether the system clock is synchronised (the
// Linux read; elsewhere it cannot tell).
mod clock_sync;
// Cross-platform modules. The frame codec and `Connection`/`Listener`/
// `PeerInfo` shapes are shared; per-target internals (UDS/vsock vs named
// pipe/HvSocket) cfg-gate inside each module, mirroring `peer.rs`'s existing
// `cfg(target_os = ...)` `read_peer_info` split.
#[cfg(any(unix, windows))]
mod codec;
#[cfg(any(unix, windows))]
mod connection;
// Windows-only: what waits in a console's input, dropped before a question.
#[cfg(windows)]
mod console_input;
// gortyn/phase-8 review W44: the Windows state directory's custody rule, the
// platform-neutral decision (its tables run on every lane); the reads and
// writes are `file_acl`'s.
mod dir_custody;
// Windows-only (owed release-readiness/t9/156 and t9/168): this process loads
// DLLs from the Windows system folder only.
#[cfg(windows)]
mod dll_search;
#[cfg(any(unix, windows))]
mod listener;
#[cfg(any(unix, windows))]
mod peer;
// Windows-only: owner-scoped file-ACL custody for the mesh key files
// (byzantion/7.3, `future/0036` half b) — the safe API proxenos-mesh calls
// (that crate is `unsafe`-free; the Win32 FFI lives here).
#[cfg(windows)]
mod file_acl;
// macOS-only (owed release-readiness/t9/110): whether a file or directory
// carries an extended allow entry, the read behind the owner-only checks of
// the mesh key files and the state directory (both crates are `unsafe`-free).
#[cfg(target_os = "macos")]
mod macos_acl;
// The host inference listener's key file (`future/0179`): one rule for the
// daemon, which makes it, and the app's core and `proxd http-key`, which read it.
#[cfg(any(unix, windows))]
mod http_listen_key;
// Owner-only custody of a small secret file (the mesh keys): the check before a
// read, and the create that never replaces a file.
#[cfg(any(unix, windows))]
mod owner_only;
// gortyn/8.1 (P8-7a): who may serve an upstream agent pipe — the
// platform-neutral comparison; the owner read is `pipe_security`'s.
mod pipe_server;
// Windows-only: scoped named-pipe security descriptor (the M12.5b helper pipe ACL).
#[cfg(windows)]
mod pipe_security;
// Windows-only (owed release-readiness/t13/156): a rename that refuses a taken
// name, for the join's first install record.
#[cfg(windows)]
mod rename_new;
// The host path of a folder that a sandbox is given: no link in it but the
// system's own.
#[cfg(any(unix, windows))]
mod shared_path;
// Unix-only: whether something still listens on a socket file, before a bind takes
// its path (`docs/future/0020`).
#[cfg(unix)]
mod socket_look;
// Windows-only (owed release-readiness/t9/156 and t9/168): the system folder,
// here and not in `proxenos-hcs`, which the doctor must not depend on.
#[cfg(windows)]
mod system_dir;
// Which process owns each TCP socket (`docs/future/0284`): the rows on every
// platform, their Windows read beside the crate's other Win32 FFI.
mod tcp_table;
// Windows-only (gortyn/phase-8 review W3): whether this process's token holds
// a group, enabled — the network-logon read behind the serve_ssh_agent refusal.
#[cfg(windows)]
mod token_groups;
// `mesh` feature only (ADR 0015): the graduated mesh transport seam —
// `MeshTransport`/`MeshConn`/`MeshStream` with `IrohTransport` behind it, plus
// the H1 `after_handshake` admission gate. OFF by default so the workspace
// gate never compiles iroh.
#[cfg(feature = "mesh")]
mod transport;
// OS-user resolution: `getpwuid_r` on Unix, a `None` fallback elsewhere
// (the named-pipe peer carries no uid).
#[cfg(any(unix, windows))]
mod user_lookup;
// The spelling of a path that Windows gave back (owed release-readiness/t6/03).
mod verbatim_path;
// Unix-only: vsock transport (macOS AVF / Linux).
#[cfg(unix)]
mod vsock;

pub use clock_sync::{ClockSync, clock_sync};
#[cfg(any(unix, windows))]
pub use codec::MAX_FRAME_BYTES;
#[cfg(any(unix, windows))]
pub use connection::{Connection, ConnectionReadHalf, ConnectionWriteHalf};
#[cfg(windows)]
pub use console_input::drop_waiting_console_input;
pub use dir_custody::{
    BOOT_READ_ATTEMPTS, BOOT_READ_RETRY_PAUSE, BUILTIN_ADMINISTRATORS_SID, CONTAINER_INHERIT_ACE,
    CustodyRefusal, CustodyViolation, DaclEntry, ERROR_SHARING_VIOLATION, FileStamp,
    OBJECT_INHERIT_ACE, ObjectSecurity, ProgramStep, RefusalLatch, StateObject, TrustedObject,
    absent_file_custody, custody_refusal, file_owner_admitted, file_stamp, is_sharing_violation,
    others_who_can_change, owner_only_dir_sddl, read_trusted_file_and_dir_at_boot, retry_boot_read,
    state_custody, state_dir_adoptable, trusted_file_custody,
};
#[cfg(windows)]
pub use dll_search::{load_dlls_from_system_dir_only, load_system_dll};
// gortyn/phase-8 Astra review A8-01/A8-02: one name on every platform, so a
// call site carries no `cfg`; the Windows reads check custody on the handle
// they read through.
#[cfg(not(windows))]
pub use dir_custody::{read_trusted_file, read_trusted_file_and_dir};
#[cfg(windows)]
pub use file_acl::{
    SecurityRead, adopt_owner_only_dir, create_owner_only_dir, opened_path, read_object_security,
    read_object_security_no_link, read_trusted_file, read_trusted_file_and_dir,
};
#[cfg(windows)]
pub use file_acl::{
    acl_grants_beyond_owner, create_custody_file, create_owner_only_file, file_owner_refused,
    set_owner_only_acl,
};
#[cfg(any(unix, windows))]
pub use http_listen_key::{
    HTTP_LISTEN_KEY_FILE, HttpListenKey, HttpListenKeyError, config_error, http_listen_key_path,
    read_http_listen_key, read_or_make_http_listen_key, renew_http_listen_key, shows_a_key,
};
#[cfg(any(unix, windows))]
pub use listener::Listener;
#[cfg(all(windows, any(test, feature = "test-seams")))]
pub use listener::TEST_PIPE_NAME_ENV;
#[cfg(all(windows, any(test, feature = "test-seams")))]
pub use listener::create_owned_pipe_instance;
#[cfg(windows)]
pub use listener::default_helper_pipe_name;
#[cfg(windows)]
pub use listener::default_pipe_name;
#[cfg(windows)]
pub use listener::{RawPipeClient, host_pipe_name, pipe_exists};
#[cfg(unix)]
pub use listener::{UnixAcceptSupport, default_socket_path};
#[cfg(any(unix, windows))]
pub use listener::{
    agent_door_pipe_name, agent_door_socket_path, is_local_pipe_path, local_pipe_name,
    local_pipe_name_opened_as_written, pipe_name_opens_as_written, runtime_dir_listeners,
};
#[cfg(target_os = "macos")]
pub use macos_acl::has_extended_allow_entry;
#[cfg(all(unix, any(test, feature = "test-seams")))]
pub use owner_only::check_unix;
#[cfg(all(any(unix, windows), any(test, feature = "test-seams")))]
pub use owner_only::{Link, WriteAll, create_owner_only_seams, write_and_sync};
#[cfg(any(unix, windows))]
pub use owner_only::{OwnerOnlyError, check_owner_only, create_owner_only};
#[cfg(windows)]
pub use peer::PipeClientProcess;
#[cfg(unix)]
pub use peer::read_peer_info;
#[cfg(any(unix, windows))]
pub use peer::{PeerInfo, client_pid_i32, current_process_identity};
#[cfg(windows)]
pub use pipe_security::{UPSTREAM_PIPE_QOS, current_process_user_sid, pipe_owner_sid};
pub use pipe_server::{ERROR_PIPE_BUSY, LOCAL_SYSTEM_SID, pipe_server_admitted};
#[cfg(windows)]
pub use rename_new::rename_new;
#[cfg(any(unix, windows))]
pub use shared_path::{
    SHARED_PATH_LIMIT, SHARED_PATH_PLACES, SharedPathError, resolve_shared_path,
};
#[cfg(unix)]
pub use socket_look::{connect_once, refuse_socket_in_use};
#[cfg(windows)]
pub use system_dir::system_dir;
pub use tcp_table::TcpRow;
#[cfg(windows)]
pub use tcp_table::{tcp_rows_v4, tcp_rows_v6};
#[cfg(windows)]
pub use token_groups::{NETWORK_LOGON_SID, current_token_has_enabled_group};
#[cfg(feature = "mesh")]
pub use transport::{
    AdmissionHook, Arrival, BindAddr, BoundAdmissionHook, COORD_ALPN, Candidate, CloseCause,
    ConnRemains, ConnSide, ExemptTransport, INBOUND_HANDSHAKE_DEADLINE, IrohBiStream, IrohConn,
    IrohTransport, KEYLESS_LOCAL_REASON, KEYLESS_PEER_REASON, KeylessAnswer, LetIn,
    MESH_CONNECTION_STREAMS, MESH_CONNECTION_WINDOW, MESH_STREAM_WINDOW, MembershipView, MeshConn,
    MeshError, MeshId, MeshStream, MeshTransport, PathKind, PathMetrics, PlainMeshStream,
    Registrar, RegistrationExemption, STREAM_RESET_PROTOCOL_ERROR, SUBMIT_ALPN, SourceCap,
    keyless_rule, mesh_transport_config,
};
pub use user_lookup::{OsUserName, lookup_local_user, lookup_local_user_by_sid};
pub use verbatim_path::without_verbatim_drive_prefix;
#[cfg(unix)]
pub use vsock::AsyncVsockStream;
