// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The helper server: bind the scoped pipe and serve VM-lifecycle requests.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::File;
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use proxenos_hcs::{ComputeSystem, LIST_AGAIN_AFTER_MS};
use proxenos_ipc::{Connection, Listener};
use proxenos_proto::hcs_helper::{
    CreateUvm, HelperRequest, HelperResponse, ShutdownUvm, StartUvm, helper_request,
};
use proxenos_types::Guid;
use tokio_util::sync::CancellationToken;

use crate::shares::Client;
use crate::stop_policy::Stop;

/// One UVM. The `ComputeSystem` handle is process-bound and last-handle-close
/// terminates the UVM (not after a restart of Windows' VM service, owed
/// release-readiness/t6/08), so the helper holds it for the UVM's lifetime.
struct Vm {
    system: ComputeSystem,
    /// The kernel and the boot disk, held open from the check at the create until
    /// Windows has started the UVM from them (owed release-readiness/t6/03).
    boot_files: Mutex<Vec<File>>,
}

/// The helper's per-VM table; `Arc` so a lifecycle op can clone the entry out and drop
/// the lock before the HCS calls, which block (a stop's waits alone up to
/// `STOP_WAITS_MS`). Nothing opens a path of the client's under this lock either: one on a
/// share that does not answer blocks for as long as Windows waits.
type VmMap = Arc<Mutex<HashMap<Guid, Arc<Vm>>>>;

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
            res = listener.accept_with_client_process() => match res {
                Ok((peer, conn, process)) => {
                    let vms = vms.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle_connection(conn, Client::new(peer, process), vms).await {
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
async fn handle_connection(mut conn: Connection, client: Client, vms: VmMap) -> anyhow::Result<()> {
    let req: HelperRequest = match conn.recv().await.context("recv helper request")? {
        Some(r) => r,
        None => return Ok(()), // peer closed without a request
    };
    let request_id = req.request_id;
    let resp = process(req, &vms, client).await;
    conn.send(&resp).await.context("send helper response")?;
    tracing::debug!(request_id, ok = resp.ok, "helper request served");
    Ok(())
}

async fn process(req: HelperRequest, vms: &VmMap, client: Client) -> HelperResponse {
    let request_id = req.request_id;
    let result = match req.body {
        Some(helper_request::Body::Create(c)) => do_create(c, vms, client).await.map(|()| None),
        Some(helper_request::Body::Start(s)) => do_start(s, vms, client).await.map(Some),
        Some(helper_request::Body::Shutdown(s)) => do_shutdown(s, vms).await.map(|()| None),
        None => Err(anyhow::anyhow!("empty helper request body")),
    };
    match result {
        Ok(shares_added) => HelperResponse {
            request_id,
            ok: true,
            error: String::new(),
            shares_added,
        },
        Err(e) => {
            tracing::warn!(request_id, error = format!("{e:#}"), "helper op failed");
            HelperResponse {
                request_id,
                ok: false,
                error: format!("{e:#}"),
                shares_added: None,
            }
        }
    }
}

async fn do_create(c: CreateUvm, vms: &VmMap, client: Client) -> anyhow::Result<()> {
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
    // write, at every level (owed release-readiness/t6/02), and a RAM disk and a
    // listed share, which the document's types admit and proxd never sends.
    let attachments =
        proxenos_hcs::document_disk_attachments(&document).map_err(|e| anyhow::anyhow!(e))?;
    proxenos_hcs::check_document_keys(&document).map_err(|e| anyhow::anyhow!(e))?;
    proxenos_hcs::check_no_ram_disk(&document).map_err(|e| anyhow::anyhow!(e))?;
    proxenos_hcs::check_no_plan9_share(&document).map_err(|e| anyhow::anyhow!(e))?;
    let boot_files =
        proxenos_hcs::document_boot_files(&document).map_err(|e| anyhow::anyhow!(e))?;
    let client_pid = client.peer.pid;
    // HcsCreateComputeSystem is blocking and needs the elevated token the helper
    // holds; spawn_blocking keeps the accept loop responsive. The owner reads
    // are file I/O too, so they ride the same task.
    let vm = tokio::task::spawn_blocking(move || {
        crate::attachment_policy::check_disk_owners(
            &attachments,
            client.peer.sid.as_deref(),
            |path| {
                proxenos_hcs::file_owner_sid(std::path::Path::new(path)).map_err(|e| e.to_string())
            },
        )
        .map_err(|e| anyhow::anyhow!(e))?;
        // The owner check leaves the boot files out, so they are opened as the
        // client's user (owed release-readiness/t6/03).
        let boot_files = client.open_boot_files(&boot_files)?;
        let system = ComputeSystem::create(vm_id, &document).context("HcsCreateComputeSystem")?;
        anyhow::Ok(Vm {
            system,
            boot_files: Mutex::new(boot_files),
        })
    })
    .await
    .context("join create task")??;
    vms.lock()
        .expect("vm map poisoned")
        .insert(vm_id, Arc::new(vm));
    tracing::info!(
        %vm_id,
        sandbox_id = %c.sandbox_id,
        ?client_pid,
        "helper created UVM (holding handle)"
    );
    Ok(())
}

/// Start a UVM and add its shared folders, each with the rights of the client's user
/// (owed release-readiness/t6/03): opened before the start, so that a folder closed to
/// them starts nothing, and added after it, since Windows takes none before. After an
/// error the UVM may run; the daemon's shutdown ends it.
async fn do_start(s: StartUvm, vms: &VmMap, client: Client) -> anyhow::Result<u32> {
    let vm_id = Guid::from_str(&s.vm_id).context("parse start vm_id")?;
    let vm = vms
        .lock()
        .expect("vm map poisoned")
        .get(&vm_id)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("start: unknown vm_id {vm_id}"))?;
    let (shares, took) = tokio::task::spawn_blocking(move || {
        let shares = client.open_shares(s.shares)?;
        vm.system.start().context("HcsStartComputeSystem")?;
        vm.boot_files.lock().expect("boot files poisoned").clear();
        let started = Instant::now();
        let added = match shares {
            Some(shares) => shares.add_to(&vm.system)?,
            None => 0,
        };
        anyhow::Ok((added, started.elapsed()))
    })
    .await
    .context("join start task")??;
    tracing::info!(
        %vm_id,
        shares,
        shares_ms = took.as_millis() as u64,
        "helper started UVM"
    );
    Ok(shares)
}

async fn do_shutdown(s: ShutdownUvm, vms: &VmMap) -> anyhow::Result<()> {
    let vm_id = Guid::from_str(&s.vm_id).context("parse shutdown vm_id")?;
    let vms = vms.clone();
    // `Ok` here is the daemon's observed stop: it releases the harness image's
    // lock and the VM's ACE on it. `stop_uvm` holds the rule for it. The HCS
    // calls block (their waits alone up to `STOP_WAITS_MS` together), and the handle
    // closes on that thread too.
    let stop = tokio::task::spawn_blocking(move || {
        crate::stop_policy::stop_uvm(
            &vms,
            vm_id,
            |vm: &Vm| vm.system.shutdown(),
            |vm: &Vm| vm.system.terminate(),
            || ComputeSystem::look_up(vm_id),
            || std::thread::sleep(Duration::from_millis(LIST_AGAIN_AFTER_MS.into())),
            || ComputeSystem::open(vm_id)?.terminate(),
        )
    })
    .await
    .context("join shutdown task")?
    .context("the UVM's stop is unconfirmed; it can be asked for again")?;
    match stop {
        // Idempotent: a VM that neither the helper nor Windows knows is already gone.
        Stop::Unknown => {
            tracing::info!(%vm_id, "helper shutdown: unknown to Windows too (already gone)");
        }
        Stop::Confirmed => tracing::info!(%vm_id, "helper shut down UVM"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_ipc::PeerInfo;

    /// Each refusal below comes before anything is asked of the client.
    fn unknown_client() -> Client {
        Client::new(
            PeerInfo {
                uid: 0,
                pid: None,
                cid: None,
                vm_id: None,
                mesh_id: None,
                sid: None,
            },
            Err(std::io::Error::other("no client")),
        )
    }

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
        let request = HelperRequest {
            request_id: 7,
            body: Some(helper_request::Body::Create(CreateUvm {
                sandbox_id: "test".to_string(),
                vm_id: Guid::from_bytes([0x5b; 16]).to_string(),
                document_json: document,
            })),
        };
        let response = process(request, &vms, unknown_client()).await;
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
        let response = process(request, &vms, unknown_client()).await;
        assert!(!response.ok);
        assert!(
            response.error.contains("RAM disk (InitRdPath)"),
            "{}",
            response.error
        );
        assert!(vms.lock().unwrap().is_empty());
    }

    /// The same for a shared folder: a proxd from before owed release-readiness/t6/03
    /// still lists it, and is told that it is the older one. Its documents without
    /// a share have no Plan9 device and get past this check.
    #[tokio::test]
    async fn a_create_that_lists_a_share_is_refused_before_hcs() {
        let vms: VmMap = Arc::new(Mutex::new(HashMap::new()));
        let mut answers = Vec::new();
        for shares in [
            r#""Plan9":{"Shares":[{"Name":"proxenos_mount_0","AccessName":"proxenos_mount_0","Path":"C:\\ws","Port":564,"Flags":12}]}"#,
            r#""Plan9":{"Shares":[]}"#,
        ] {
            let document = proxenos_hcs::ComputeSystemDocument::new("proxenos")
                .plan9_device()
                .to_json()
                .replacen(r#""Plan9":{"Shares":[]}"#, shares, 1);
            assert!(document.contains(shares), "INSTRUMENT: {document}");
            let request = HelperRequest {
                request_id: 9,
                body: Some(helper_request::Body::Create(CreateUvm {
                    sandbox_id: "test".to_string(),
                    vm_id: Guid::from_bytes([0x5d; 16]).to_string(),
                    document_json: document,
                })),
            };
            let response = process(request, &vms, unknown_client()).await;
            assert!(!response.ok);
            answers.push(response.error);
        }
        assert!(answers[0].contains("lists a shared folder"), "{answers:?}");
        // The empty device goes on to the next check, which needs the client.
        assert!(answers[1].contains("no client"), "{answers:?}");
        assert!(vms.lock().unwrap().is_empty());
    }

    /// A path of the client's that does not answer holds its own request and nothing
    /// else: while a create waits for one, the helper answers a start of the same VM. The
    /// runtime has one thread, so an open on it would hold the start too, and so would one
    /// under the table's lock. A stop would do as well, but it asks Windows for the VM.
    #[tokio::test]
    async fn an_open_that_does_not_answer_holds_no_other_request() {
        let vms: VmMap = Arc::new(Mutex::new(HashMap::new()));
        let vm_id = Guid::from_bytes([0x5e; 16]).to_string();
        let (answer, hold) = std::sync::mpsc::channel();
        let mut client = unknown_client();
        client.hold_opens = Some(Mutex::new(hold));
        let create = tokio::spawn({
            let (vms, vm_id) = (Arc::clone(&vms), vm_id.clone());
            async move {
                let body = helper_request::Body::Create(CreateUvm {
                    sandbox_id: "test".to_string(),
                    vm_id,
                    document_json: proxenos_hcs::ComputeSystemDocument::new("proxenos").to_json(),
                });
                let request = HelperRequest {
                    request_id: 10,
                    body: Some(body),
                };
                process(request, &vms, client).await
            }
        });
        // Let the create get to its open.
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        let start = HelperRequest {
            request_id: 11,
            body: Some(helper_request::Body::Start(StartUvm {
                vm_id,
                shares: Vec::new(),
            })),
        };
        // Well before the open gives up by itself, after 5 s.
        let started = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            process(start, &vms, unknown_client()),
        )
        .await
        .expect("the start does not wait for the open");
        assert!(started.error.contains("unknown vm_id"), "{}", started.error);
        assert!(
            !create.is_finished(),
            "the start was answered while the create still waited"
        );
        answer.send(()).expect("the create waits");
        let refused = create.await.expect("the create ends");
        assert!(refused.error.contains("no client"), "{}", refused.error);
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
    /// The answer to a stop of an unknown VM is Windows' own: "gone" with admin rights,
    /// a refusal of the list without them. Either came through the pipe; a list that came
    /// but cannot be read is neither.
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

        if let Err(e) = crate::HelperClient::new(name.clone())
            .shutdown_uvm(proxenos_types::Guid::from_bytes([0x5a; 16]))
            .await
        {
            let e = format!("{e:#}");
            assert!(
                e.contains("helper returned error")
                    && e.contains("HcsEnumerateComputeSystems failed"),
                "the daemon's client admits the helper's pipe and gets Windows' answer: {e}"
            );
        }

        shutdown.cancel();
        helper
            .await
            .expect("the helper task joins")
            .expect("the helper exits cleanly");
    }
}
