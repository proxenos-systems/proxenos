// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The per-user daemon's client for delegating VM lifecycle to the helper.

use std::ffi::OsString;
use std::time::Duration;

use anyhow::Context;
use proxenos_ipc::Connection;
use proxenos_proto::hcs_helper::{
    CreateUvm, HelperRequest, HelperResponse, SharedFolder, ShutdownUvm, StartUvm, helper_request,
};
use proxenos_types::Guid;

/// How long [`HelperClient::shutdown_uvm`] waits, from the connect to the answer.
/// The helper's own stop waits for HCS's operations for [`proxenos_hcs::STOP_WAITS_MS`] at
/// most, 100 s. The 20 s left over have to cover the way to the helper and the HCS calls
/// themselves, which have no bound. A stop that needs longer may still work unconfirmed.
const STOP_DEADLINE: Duration = Duration::from_secs(120);
const _: () = assert!(STOP_DEADLINE.as_millis() > proxenos_hcs::STOP_WAITS_MS as u128);

/// Client the per-user daemon uses to delegate the three elevated HCS-lifecycle
/// calls to the privileged helper. Each call opens a fresh connection to the
/// helper pipe (the helper holds the per-VM handles across connections), sends one
/// request, and awaits the response. The daemon never holds an HCS handle or the
/// elevated token — only the `vm_id` GUID, which is all it needs to bind the
/// HvSocket data-planes itself.
#[derive(Clone)]
pub struct HelperClient {
    pipe_name: OsString,
    stop_deadline: Duration,
}

impl HelperClient {
    /// Target the helper at `pipe_name` (typically
    /// [`proxenos_ipc::default_helper_pipe_name`]).
    pub fn new(pipe_name: impl Into<OsString>) -> Self {
        Self {
            pipe_name: pipe_name.into(),
            stop_deadline: STOP_DEADLINE,
        }
    }

    /// The same client with another deadline for a stop, for a test that waits
    /// it out. Never in a production build: nothing here holds the value above
    /// the helper's own waits, as the assertion on [`STOP_DEADLINE`] does.
    #[cfg(any(test, feature = "test-seams"))]
    #[must_use]
    pub fn with_stop_deadline(mut self, stop_deadline: Duration) -> Self {
        self.stop_deadline = stop_deadline;
        self
    }

    /// Ask the helper to `HcsCreateComputeSystem` (and hold the handle) for a UVM
    /// the daemon has minted (`vm_id`) and described (`document_json`).
    pub async fn create_uvm(
        &self,
        sandbox_id: &str,
        vm_id: Guid,
        document_json: String,
    ) -> anyhow::Result<()> {
        self.call(HelperRequest {
            request_id: 0,
            body: Some(helper_request::Body::Create(CreateUvm {
                sandbox_id: sandbox_id.to_string(),
                vm_id: vm_id.to_string(),
                document_json,
            })),
        })
        .await
        .map(drop)
        .context("helper create_uvm")
    }

    /// Ask the helper to `HcsStartComputeSystem` and to add `shares`, each with this
    /// process's own rights, without admin rights. `Ok` means that the guest can mount
    /// every one: a helper from before owed release-readiness/t6/03 starts the UVM,
    /// drops the shares and does not say how many it added, and that is an error.
    pub async fn start_uvm(&self, vm_id: Guid, shares: Vec<SharedFolder>) -> anyhow::Result<()> {
        let asked = shares.len();
        let answer = self
            .call(HelperRequest {
                request_id: 0,
                body: Some(helper_request::Body::Start(StartUvm {
                    vm_id: vm_id.to_string(),
                    shares,
                })),
            })
            .await
            .context("helper start_uvm")?;
        match answer.shares_added {
            _ if asked == 0 => Ok(()),
            Some(added) if usize::try_from(added) == Ok(asked) => Ok(()),
            Some(added) => Err(anyhow::anyhow!(
                "the helper shared {added} of {asked} folders with the sandbox"
            )),
            None => Err(anyhow::anyhow!(
                "the installed helper is older than proxd and cannot share folders: install it \
                 again"
            )),
        }
    }

    /// Ask the helper to shut down + drop the handle (terminating the UVM).
    /// Idempotent on the helper side: a `vm_id` that Windows does not know succeeds. One
    /// that only the helper does not know is stopped by its id if Windows lists it as ours;
    /// else, as when Windows has lost its owner, the call is an error.
    ///
    /// Bounded, the connect included: the caller holds the sandbox's cleanup gate
    /// across it, and a helper that cannot make its next pipe instance leaves
    /// a connected client waiting (`docs/future/0262`). No answer in time is an
    /// unconfirmed stop like any other error: the VM may still stop, and a caller
    /// with a row keeps everything for a retry. A failed create has no row: a
    /// task of the backend goes on asking for it.
    /// The other two calls have no deadline, since a create that timed out could
    /// leave a VM nobody tracks (`docs/future/0090`).
    pub async fn shutdown_uvm(&self, vm_id: Guid) -> anyhow::Result<()> {
        let stop = self.call(HelperRequest {
            request_id: 0,
            body: Some(helper_request::Body::Shutdown(ShutdownUvm {
                vm_id: vm_id.to_string(),
            })),
        });
        tokio::time::timeout(self.stop_deadline, stop)
            .await
            .unwrap_or_else(|_| {
                Err(anyhow::anyhow!(
                    "no answer from the helper within {:?}",
                    self.stop_deadline
                ))
            })
            .map(drop)
            .context("helper shutdown_uvm")
    }

    async fn call(&self, req: HelperRequest) -> anyhow::Result<HelperResponse> {
        let name = self.pipe_name.to_string_lossy();
        let mut conn = Connection::connect_pipe(&name)
            .await
            .context("connect helper pipe")?;
        conn.send(&req).await.context("send helper request")?;
        let resp: HelperResponse = conn
            .recv()
            .await
            .context("recv helper response")?
            .ok_or_else(|| anyhow::anyhow!("helper closed without a response"))?;
        if resp.ok {
            Ok(resp)
        } else {
            anyhow::bail!("helper returned error: {}", resp.error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxenos_ipc::Listener;
    use tokio::net::windows::named_pipe::ClientOptions;

    const DEADLINE: Duration = Duration::from_millis(300);
    const PATIENCE: Duration = Duration::from_secs(10);

    /// Owed release-readiness/t6/03: a start is good only when the helper says that it
    /// added every folder. No number is an older helper's answer, and without folders
    /// it is good enough.
    #[tokio::test]
    async fn a_start_fails_unless_every_folder_was_added() {
        let vm = Guid::from_bytes([0x5b; 16]);
        for (n, (asked, added, wanted)) in [
            (2, Some(2), None),
            (0, None, None),
            (0, Some(0), None),
            (2, None, Some("older than proxd")),
            (2, Some(1), Some("shared 1 of 2 folders")),
            (1, Some(2), Some("shared 2 of 1 folders")),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!(
                r"\\.\pipe\proxenos-hcs-helper-test-count-{}-{n}",
                std::process::id()
            );
            let listener = Listener::bind_pipe(name.clone()).expect("bind");
            let folder = SharedFolder {
                name: "proxenos_mount_0".into(),
                host_path: r"D:\ws".into(),
                read_only: Some(false),
            };
            let helper = async {
                let (_, mut conn) = listener.accept().await.expect("accept");
                let request: HelperRequest = conn.recv().await.expect("recv").expect("a request");
                let Some(helper_request::Body::Start(start)) = request.body else {
                    panic!("not a start: {request:?}");
                };
                assert_eq!(start.shares, vec![folder.clone(); asked]);
                let answer = HelperResponse {
                    request_id: request.request_id,
                    ok: true,
                    error: String::new(),
                    shares_added: added,
                };
                conn.send(&answer).await.expect("send");
            };
            let client = HelperClient::new(name.clone());
            let start = client.start_uvm(vm, vec![folder.clone(); asked]);
            let (start, ()) = tokio::time::timeout(PATIENCE, async { tokio::join!(start, helper) })
                .await
                .expect("in time");
            match wanted {
                None => start.unwrap_or_else(|e| panic!("{asked} asked, {added:?} added: {e:#}")),
                Some(wanted) => {
                    let error = format!("{:#}", start.expect_err("not every folder"));
                    assert!(error.contains(wanted), "{error}");
                }
            }
        }
    }

    /// A helper that never answers: its pipe is bound and nothing accepts. A
    /// client connects and waits for the answer, or, with the one instance taken,
    /// cannot even connect. A stop ends as an error either way; a create and a
    /// start go on waiting. Each call has a pipe of its own, since the first
    /// client uses up the only instance.
    #[tokio::test]
    async fn only_a_stop_gives_up_on_a_helper_that_never_answers() {
        let vm = Guid::from_bytes([0x5a; 16]);
        for (case, instance_taken) in [("connected", false), ("no free instance", true)] {
            let mute = |call: &str| {
                let name = format!(
                    r"\\.\pipe\proxenos-hcs-helper-test-mute-{}-{call}-{instance_taken}",
                    std::process::id()
                );
                let listener = Listener::bind_pipe(name.clone()).expect("bind");
                let taken = instance_taken.then(|| ClientOptions::new().open(&name).expect("open"));
                let client = HelperClient::new(name).with_stop_deadline(DEADLINE);
                (client, listener, taken)
            };

            let (client, _listener, _taken) = mute("stop");
            let error = tokio::time::timeout(PATIENCE, client.shutdown_uvm(vm))
                .await
                .unwrap_or_else(|_| panic!("{case}: the stop waited past its deadline"))
                .expect_err("nobody confirmed the stop");
            assert!(
                format!("{error:#}").contains("no answer"),
                "{case}: {error:#}"
            );

            let (client, _listener, _taken) = mute("create");
            let create = client.create_uvm("s", vm, String::new());
            assert!(
                tokio::time::timeout(DEADLINE * 3, create).await.is_err(),
                "{case}: a create has no deadline"
            );

            let (client, _listener, _taken) = mute("start");
            assert!(
                tokio::time::timeout(DEADLINE * 3, client.start_uvm(vm, Vec::new()))
                    .await
                    .is_err(),
                "{case}: a start has no deadline"
            );
        }
    }
}
