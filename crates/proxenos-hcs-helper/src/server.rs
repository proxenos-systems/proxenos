// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helper server: bind the scoped pipe and serve VM-lifecycle requests.

use std::collections::HashMap;
use std::ffi::OsString;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use anyhow::Context;
use proxenos_hcs::ComputeSystem;
use proxenos_ipc::{Connection, Listener, PeerInfo};
use proxenos_proto::hcs_helper::{
    CreateUvm, HelperRequest, HelperResponse, ShutdownUvm, StartUvm, helper_request,
};
use proxenos_types::Guid;
use tokio_util::sync::CancellationToken;

use crate::stop_policy::Stop;

/// The helper's per-VM handle table. The `ComputeSystem` handle is process-bound
/// and last-handle-close terminates the UVM, so the helper holds it for the UVM's
/// lifetime; `Arc` so a lifecycle op can clone the handle out and drop the lock
/// before the (blocking, up-to-60s) HCS call.
type VmMap = Arc<Mutex<HashMap<Guid, Arc<ComputeSystem>>>>;

/// Run the helper server until `shutdown` is cancelled: bind the scoped pipe
/// (`pipe_name`, ACL'd by [`crate::sddl::helper_pipe_sddl`] to `LocalSystem` +
/// `allow_sid`, and owned by this process's own token user — review W1) and
/// serve one VM-lifecycle request per accepted connection. Failing to resolve
/// that user fails the bind rather than falling back to the token's default
/// owner.
pub async fn run_helper(
    pipe_name: OsString,
    allow_sid: &str,
    shutdown: CancellationToken,
) -> anyhow::Result<()> {
    let owner_sid = proxenos_ipc::current_process_user_sid()
        .context("resolve the helper's own user SID (the helper pipe's owner)")?;
    let sddl = crate::sddl::helper_pipe_sddl(&owner_sid, allow_sid);
    let listener =
        Listener::bind_pipe_scoped(pipe_name, &sddl).context("bind scoped helper pipe")?;
    let vms: VmMap = Arc::new(Mutex::new(HashMap::new()));
    tracing::info!(
        allow_sid,
        owner_sid,
        "helper listening for VM-lifecycle requests"
    );

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => {
                tracing::info!("helper shutdown requested; exiting accept loop");
                break;
            }
            res = listener.accept() => match res {
                Ok((peer, conn)) => {
                    let vms = vms.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle_connection(conn, peer, vms).await {
                            tracing::warn!(error = format!("{e:#}"), "helper connection error");
                        }
                    });
                }
                Err(e) => tracing::warn!(error = %e, "helper accept failed; continuing"),
            },
        }
    }
    Ok(())
}

/// Serve exactly one request on `conn` (the daemon opens a fresh connection per
/// lifecycle op; the helper holds VM handles across connections).
async fn handle_connection(mut conn: Connection, peer: PeerInfo, vms: VmMap) -> anyhow::Result<()> {
    let req: HelperRequest = match conn.recv().await.context("recv helper request")? {
        Some(r) => r,
        None => return Ok(()), // peer closed without a request
    };
    let request_id = req.request_id;
    let resp = process(req, &vms, peer).await;
    conn.send(&resp).await.context("send helper response")?;
    tracing::debug!(request_id, ok = resp.ok, "helper request served");
    Ok(())
}

async fn process(req: HelperRequest, vms: &VmMap, peer: PeerInfo) -> HelperResponse {
    let request_id = req.request_id;
    let result = match req.body {
        Some(helper_request::Body::Create(c)) => do_create(c, vms, peer).await,
        Some(helper_request::Body::Start(s)) => do_start(s, vms).await,
        Some(helper_request::Body::Shutdown(s)) => do_shutdown(s, vms).await,
        None => Err(anyhow::anyhow!("empty helper request body")),
    };
    match result {
        Ok(()) => HelperResponse {
            request_id,
            ok: true,
            error: String::new(),
        },
        Err(e) => {
            tracing::warn!(request_id, error = format!("{e:#}"), "helper op failed");
            HelperResponse {
                request_id,
                ok: false,
                error: format!("{e:#}"),
            }
        }
    }
}

async fn do_create(c: CreateUvm, vms: &VmMap, peer: PeerInfo) -> anyhow::Result<()> {
    let vm_id = Guid::from_str(&c.vm_id).context("parse create vm_id")?;
    if vms.lock().expect("vm map poisoned").contains_key(&vm_id) {
        anyhow::bail!("vm_id {vm_id} already created");
    }
    let document = c.document_json;
    // M5 (release-readiness harness image, defense in depth): this process is
    // LocalSystem, so it refuses a document whose disks the connecting
    // principal does not own before HCS sees it — the attachment set is read
    // back from the document itself, never trusted from its builder, and a
    // document HCS could read differently (a repeated key, a device proxd
    // never emits) is refused outright. So is any other setting proxd does not
    // write, at every level (owed release-readiness/t6/02), and a RAM disk, which
    // the document's types admit and proxd never sends.
    let attachments =
        proxenos_hcs::document_disk_attachments(&document).map_err(|e| anyhow::anyhow!(e))?;
    proxenos_hcs::check_document_keys(&document).map_err(|e| anyhow::anyhow!(e))?;
    proxenos_hcs::check_no_ram_disk(&document).map_err(|e| anyhow::anyhow!(e))?;
    let peer_sid = peer.sid.clone();
    // HcsCreateComputeSystem is blocking and needs the elevated token the helper
    // holds; spawn_blocking keeps the accept loop responsive. The owner reads
    // are file I/O too, so they ride the same task.
    let cs = tokio::task::spawn_blocking(move || {
        crate::attachment_policy::check_disk_owners(&attachments, peer_sid.as_deref(), |path| {
            proxenos_hcs::file_owner_sid(std::path::Path::new(path)).map_err(|e| e.to_string())
        })
        .map_err(|e| anyhow::anyhow!(e))?;
        ComputeSystem::create(vm_id, &document).context("HcsCreateComputeSystem")
    })
    .await
    .context("join create task")??;
    vms.lock()
        .expect("vm map poisoned")
        .insert(vm_id, Arc::new(cs));
    tracing::info!(
        %vm_id,
        sandbox_id = %c.sandbox_id,
        client_pid = ?peer.pid,
        "helper created UVM (holding handle)"
    );
    Ok(())
}

async fn do_start(s: StartUvm, vms: &VmMap) -> anyhow::Result<()> {
    let vm_id = Guid::from_str(&s.vm_id).context("parse start vm_id")?;
    let cs = vms
        .lock()
        .expect("vm map poisoned")
        .get(&vm_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("start: unknown vm_id {vm_id}"))?;
    tokio::task::spawn_blocking(move || cs.start())
        .await
        .context("join start task")?
        .context("HcsStartComputeSystem")?;
    tracing::info!(%vm_id, "helper started UVM");
    Ok(())
}

async fn do_shutdown(s: ShutdownUvm, vms: &VmMap) -> anyhow::Result<()> {
    let vm_id = Guid::from_str(&s.vm_id).context("parse shutdown vm_id")?;
    let vms = vms.clone();
    // `Ok` here is the daemon's observed stop: it releases the harness image's
    // lock and the VM's ACE on it. `stop_uvm` holds the rule for it. The HCS
    // calls block (up to 30 s each), and the handle closes on that thread too.
    let stop = tokio::task::spawn_blocking(move || {
        crate::stop_policy::stop_uvm(
            &vms,
            vm_id,
            ComputeSystem::shutdown,
            ComputeSystem::terminate,
        )
    })
    .await
    .context("join shutdown task")?
    .context("the UVM's stop is unconfirmed; its handle is kept for a retry")?;
    match stop {
        // Idempotent: an unknown vm_id is already gone.
        Stop::Unknown => {
            tracing::info!(%vm_id, "helper shutdown: unknown vm_id (already gone)");
        }
        Stop::Confirmed => tracing::info!(%vm_id, "helper shut down UVM"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Owed release-readiness/t6/02, the helper's own call: a create whose
    /// document holds a setting proxd does not write is refused by name, and
    /// no VM is held. Without the check HCS gets the document, and whatever it
    /// answers does not name the key this way.
    #[tokio::test]
    async fn a_create_with_an_unknown_setting_is_refused_before_hcs() {
        let document = proxenos_hcs::ComputeSystemDocument::new("proxenos")
            .to_json()
            .replacen(
                r#""VirtualMachine":{"#,
                r#""VirtualMachine":{"GuestState":{},"#,
                1,
            );
        assert!(document.contains("GuestState"), "INSTRUMENT: {document}");
        let vms: VmMap = Arc::new(Mutex::new(HashMap::new()));
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: None,
        };
        let request = HelperRequest {
            request_id: 7,
            body: Some(helper_request::Body::Create(CreateUvm {
                sandbox_id: "test".to_string(),
                vm_id: Guid::from_bytes([0x5b; 16]).to_string(),
                document_json: document,
            })),
        };
        let response = process(request, &vms, peer).await;
        assert!(!response.ok);
        assert!(
            response.error.contains("unknown field `GuestState`"),
            "{}",
            response.error
        );
        assert!(vms.lock().unwrap().is_empty());
    }

    /// The same for a RAM disk: the helper's own answer names it, and no VM is held.
    #[tokio::test]
    async fn a_create_with_a_ram_disk_is_refused_before_hcs() {
        let vms: VmMap = Arc::new(Mutex::new(HashMap::new()));
        let peer = PeerInfo {
            uid: 0,
            pid: None,
            cid: None,
            vm_id: None,
            mesh_id: None,
            sid: None,
        };
        let request = HelperRequest {
            request_id: 8,
            body: Some(helper_request::Body::Create(CreateUvm {
                sandbox_id: "test".to_string(),
                vm_id: Guid::from_bytes([0x5c; 16]).to_string(),
                document_json: proxenos_hcs::ComputeSystemDocument::new("proxenos")
                    .initrd(r"C:\i")
                    .to_json(),
            })),
        };
        let response = process(request, &vms, peer).await;
        assert!(!response.ok);
        assert!(
            response.error.contains("RAM disk (InitRdPath)"),
            "{}",
            response.error
        );
        assert!(vms.lock().unwrap().is_empty());
    }

    /// Review W1 through the real helper: `run_helper`'s pipe reads back as
    /// owned by this process's own SID through a client handle, and the
    /// daemon's production client (`HelperClient` -> `Connection::connect_pipe`,
    /// admitting `LocalSystem` + the caller's own SID only) is admitted and gets
    /// an answer. On an elevated run (the manual live suites' posture; the CI
    /// Windows lane's saga runner is NETWORK SERVICE, not elevated) this pins
    /// the `O:`: without it the pipe is owned
    /// by `BUILTIN\Administrators` and the client refuses. Not elevated, the
    /// token's default owner is already the user, so the test passes either way.
    /// `ShutdownUvm` for an unknown `vm_id` is idempotent and touches no HCS.
    #[tokio::test]
    async fn the_helper_pipe_is_owned_by_the_helpers_own_sid_and_admitted() {
        use std::os::windows::io::AsHandle as _;
        use tokio::net::windows::named_pipe::ClientOptions;

        let own =
            proxenos_ipc::current_process_user_sid().expect("the current process has a user SID");
        let name = format!(
            r"\\.\pipe\proxenos-hcs-helper-test-owner-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let shutdown = CancellationToken::new();
        let helper = tokio::spawn({
            let (pipe, allow_sid, shutdown) =
                (OsString::from(&name), own.clone(), shutdown.clone());
            async move { run_helper(pipe, &allow_sid, shutdown).await }
        });

        // The bind happens on the spawned task's first poll; wait for it.
        let mut raw = None;
        for _ in 0..100 {
            match ClientOptions::new().open(&name) {
                Ok(client) => {
                    raw = Some(client);
                    break;
                }
                Err(_) => tokio::time::sleep(std::time::Duration::from_millis(20)).await,
            }
        }
        let raw = raw.expect("the helper pipe binds and opens");
        let owner = proxenos_ipc::pipe_owner_sid(raw.as_handle()).expect("the owner reads");
        assert_eq!(
            owner, own,
            "the helper pipe is owned by the helper's own SID"
        );
        drop(raw);

        crate::HelperClient::new(name.clone())
            .shutdown_uvm(proxenos_types::Guid::from_bytes([0x5a; 16]))
            .await
            .expect("the daemon's client admits the helper's pipe and gets an answer");

        shutdown.cancel();
        helper
            .await
            .expect("the helper task joins")
            .expect("the helper exits cleanly");
    }
}
