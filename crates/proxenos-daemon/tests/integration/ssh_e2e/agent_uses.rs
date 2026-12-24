// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! A sandbox may use its SSH agent any number of times
//! (owed/release-readiness/t13/218). Every use is one connection to the daemon's
//! door, which serves `AGENT_DRIVEN_LIMIT` at a time, so each must end with its
//! program. On Firecracker that rests on the format between the guest's relay and
//! proxd: the VMM passes a one-sided vsock shutdown on to nobody.

#![cfg(target_os = "linux")]

use super::g1::{G1Rig, Posture, Tier, rows_of};
use crate::common::{destroy_live_vms, sandbox_destroy};
use anyhow::{Result, ensure};
use proxenos_audit::{AuditLog as _, AuditQuery};
use proxenos_sandbox::agent::AGENT_DRIVEN_LIMIT;
use std::time::Duration;
use time::OffsetDateTime;

/// More than the door serves at once, one after another.
const USES: usize = AGENT_DRIVEN_LIMIT + 8;

/// Boots one Firecracker guest. Needs what the other tests of this tier need, and
/// skips without it (`PROXENOS_REQUIRE_FIRECRACKER_TIER` makes that a failure).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_firecracker_sandbox_uses_its_agent_more_often_than_the_door_serves_at_once() -> Result<()>
{
    let _serial = crate::common::serial_guard().await;
    let test_name = "a_firecracker_sandbox_uses_its_agent_more_often_than_the_door_serves_at_once";
    if let Some(reason) = super::g1::host_tools_skip_reason() {
        eprintln!("skip: {test_name}: {reason}");
        return Ok(());
    }
    let Some(mut rig) =
        G1Rig::boot("agent-uses-fc", Tier::Firecracker, test_name, Posture::Off).await?
    else {
        return Ok(());
    };
    let sandbox_id = rig.launch.sandbox_id.clone();
    let outcome: Result<()> = async {
        let uses = rig
            .exec(
                &format!(
                    "n=0; while [ $n -lt {USES} ]; do ssh-add -l >/dev/null || exit 1; \
                     n=$((n + 1)); echo \"use $n\"; done"
                ),
                30_000,
            )
            .await?;
        ensure!(
            uses.exit == 0,
            "want {USES} answers, then: exit {}; last {:?}; {}",
            uses.exit,
            uses.stdout.lines().last(),
            uses.stderr
        );
        // The last program has just ended; its close crosses two relays.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let before_destroy = OffsetDateTime::now_utc();
        sandbox_destroy(
            &mut rig.daemon,
            &sandbox_id,
            &rig.launch.lifecycle_capability_id,
        )
        .await?;
        let (_store, audit) = rig.daemon.shutdown_and_open_audit().await?;
        let entries = audit.query(AuditQuery::default()).await?;
        let closed: Vec<_> = rows_of(&entries, "agent.connection_closed", &sandbox_id)
            .map(|e| e.timestamp)
            .collect();
        let with_their_program = closed.iter().filter(|&&at| at < before_destroy).count();
        ensure!(
            with_their_program == USES && closed.len() == USES,
            "want {USES} connections, each closed before the destroy; got {} closed, \
             {with_their_program} of them before it",
            closed.len()
        );
        Ok(())
    }
    .await;
    if outcome.is_err() {
        destroy_live_vms(&mut rig.daemon).await;
    }
    outcome
}
