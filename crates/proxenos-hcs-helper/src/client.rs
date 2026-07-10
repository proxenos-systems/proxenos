// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The per-user daemon's client for delegating VM lifecycle to the helper.

use std::ffi::OsString;

use anyhow::Context;
use proxenos_ipc::Connection;
use proxenos_proto::hcs_helper::{
    CreateUvm, HelperRequest, HelperResponse, ShutdownUvm, StartUvm, helper_request,
};
use proxenos_types::Guid;

/// Client the per-user daemon uses to delegate the three elevated HCS-lifecycle
/// calls to the privileged helper. Each call opens a fresh connection to the
/// helper pipe (the helper holds the per-VM handles across connections), sends one
/// request, and awaits the response. The daemon never holds an HCS handle or the
/// elevated token — only the `vm_id` GUID, which is all it needs to bind the
/// HvSocket data-planes itself.
#[derive(Clone)]
pub struct HelperClient {
    pipe_name: OsString,
}

impl HelperClient {
    /// Target the helper at `pipe_name` (typically
    /// [`proxenos_ipc::default_helper_pipe_name`]).
    pub fn new(pipe_name: impl Into<OsString>) -> Self {
        Self {
            pipe_name: pipe_name.into(),
        }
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
        .context("helper create_uvm")
    }

    /// Ask the helper to `HcsStartComputeSystem`.
    pub async fn start_uvm(&self, vm_id: Guid) -> anyhow::Result<()> {
        self.call(HelperRequest {
            request_id: 0,
            body: Some(helper_request::Body::Start(StartUvm {
                vm_id: vm_id.to_string(),
            })),
        })
        .await
        .context("helper start_uvm")
    }

    /// Ask the helper to shut down + drop the handle (terminating the UVM).
    /// Idempotent on the helper side (an unknown `vm_id` succeeds).
    pub async fn shutdown_uvm(&self, vm_id: Guid) -> anyhow::Result<()> {
        self.call(HelperRequest {
            request_id: 0,
            body: Some(helper_request::Body::Shutdown(ShutdownUvm {
                vm_id: vm_id.to_string(),
            })),
        })
        .await
        .context("helper shutdown_uvm")
    }

    async fn call(&self, req: HelperRequest) -> anyhow::Result<()> {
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
            Ok(())
        } else {
            anyhow::bail!("helper returned error: {}", resp.error)
        }
    }
}
