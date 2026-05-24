//! Daemon-side handler for the sandbox control-channel handshake
//! (4.4c-1).
//!
//! When the dispatch layer reads a `SandboxControlHello` as the
//! first frame on an accepted connection, it hands the connection
//! plus the hello payload to [`handle_control_connection`], which
//! delegates to the kernel's
//! [`SandboxSupervisor`](proxenos_sandbox::supervisor::SandboxSupervisor)
//! (typically a `NativeLinuxBackend` on Linux) to verify the
//! nonce + peer-cred PID and complete the handshake.
//!
//! On platforms without a sandbox supervisor (currently macOS),
//! `kernel.sandbox_supervisor` is `None`; the handler responds
//! with `unavailable` and closes the connection.

use crate::Kernel;
use crate::error::KernelError;
use crate::error_codes;
use proxenos_ipc::Connection;
use proxenos_proto::ipc::{self, ServerFrame, server_frame};
use proxenos_sandbox::supervisor::SandboxControlHello;
use proxenos_types::SandboxId;
use uuid::Uuid;

/// Handle an inbound control-channel handshake. Consumes the
/// connection: on success, hands it to the supervisor (which
/// installs the per-sandbox `LiveControlChannel` and switches the
/// connection to `SandboxControlFrame` decoding); on any failure,
/// sends an error frame and drops the connection.
pub async fn handle_control_connection(
    kernel: &Kernel,
    mut conn: Connection,
    request_id: u64,
    hello: ipc::SandboxControlHello,
) -> Result<(), KernelError> {
    let supervisor = match &kernel.sandbox_supervisor {
        Some(s) => s.clone(),
        None => {
            send_error(
                &mut conn,
                request_id,
                error_codes::UNAVAILABLE,
                "no sandbox supervisor configured (this platform has no native backend)",
            )
            .await?;
            return Ok(());
        }
    };

    // Decode the sandbox id (16-byte UUID) from the hello.
    let sandbox_id = match Uuid::from_slice(&hello.sandbox_id_bytes) {
        Ok(u) => SandboxId(u),
        Err(_) => {
            send_error(
                &mut conn,
                request_id,
                error_codes::BAD_REQUEST,
                "sandbox_id_bytes must be a 16-byte UUID",
            )
            .await?;
            return Ok(());
        }
    };

    // Nonce must be exactly 32 bytes.
    let nonce: [u8; 32] = match hello.nonce.as_slice().try_into() {
        Ok(n) => n,
        Err(_) => {
            send_error(
                &mut conn,
                request_id,
                error_codes::BAD_REQUEST,
                "nonce must be 32 bytes",
            )
            .await?;
            return Ok(());
        }
    };

    // Hand off to the supervisor. The supervisor verifies the nonce
    // + peer-cred PID, sends `SandboxControlReady` on success, and
    // installs the connection in its per-sandbox channel map. On
    // failure the supervisor closes the connection (and may emit a
    // `sandbox.create_failed` audit with reason `nonce_mismatch`
    // or similar).
    let _ = supervisor
        .accept_control_handshake(
            conn,
            SandboxControlHello {
                sandbox_id,
                nonce,
                request_id,
            },
        )
        .await;
    Ok(())
}

async fn send_error(
    conn: &mut Connection,
    request_id: u64,
    code: &'static str,
    message: &str,
) -> Result<(), KernelError> {
    let frame = ServerFrame {
        request_id,
        body: Some(server_frame::Body::Error(ipc::Error {
            code: code.to_string(),
            message: message.to_string(),
        })),
    };
    conn.send(&frame).await?;
    Ok(())
}
