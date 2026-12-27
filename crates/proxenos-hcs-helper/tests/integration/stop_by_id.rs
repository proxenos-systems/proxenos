// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Owed release-readiness/t6/08 with real VMs: the helper stops a VM that it holds no
//! working handle for, by its id. Opt-in (`PROXENOS_RUN_WINDOWS_HCS_TESTS=1`), with admin
//! rights and the guest's kernel and boot disk, as the live tests of `proxenos-sandbox`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use proxenos_hcs::{ComputeSystem, ComputeSystemDocument, Listed, VM_OWNER};
use proxenos_hcs_helper::{HelperClient, run_helper};
use proxenos_types::Guid;
use tokio_util::sync::{CancellationToken, DropGuard};

fn opt_in(test: &str) -> bool {
    let run = std::env::var_os("PROXENOS_RUN_WINDOWS_HCS_TESTS").is_some();
    if !run {
        eprintln!("skipping {test}: opt-in — set PROXENOS_RUN_WINDOWS_HCS_TESTS=1.");
    }
    run
}

fn guest_file(var: &str) -> String {
    std::env::var(var).unwrap_or_else(|_| panic!("the live tests need {var}"))
}

/// A new id: the time in nanoseconds, which no two calls here share.
fn new_id() -> Guid {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    std::thread::sleep(Duration::from_millis(1));
    Guid::from_bytes(now.as_nanos().to_be_bytes())
}

/// A VM of `owner`. The guest gets none of proxd's settings, so its first program ends
/// and the kernel stops there (`panic=0`). The VM runs on, which is all these tests need.
fn document(owner: &str, id: Guid) -> String {
    ComputeSystemDocument::new(owner)
        .kernel(
            guest_file("PROXENOS_WINDOWS_GUEST_KERNEL"),
            "console=ttyS0,115200 root=/dev/sda ro panic=0",
        )
        .scsi_rootdisk(guest_file("PROXENOS_WINDOWS_GUEST_ROOTDISK"))
        .resources(1024, 1)
        .com0_named_pipe(format!(r"\\.\pipe\proxenos-stop-by-id-{id}"))
        .to_json()
}

/// A helper of its own in this process, with an empty table.
async fn helper(name: &str) -> (HelperClient, DropGuard) {
    let pipe = format!(
        r"\\.\pipe\proxenos-hcs-helper-test-{name}-{}",
        std::process::id()
    );
    let me = proxenos_hcs::current_user_sid().expect("the current user's SID");
    let token = CancellationToken::new();
    tokio::spawn({
        let (pipe, token) = (pipe.clone(), token.clone());
        async move {
            run_helper(pipe.into(), &me, token)
                .await
                .expect("the helper")
        }
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    (HelperClient::new(pipe), token.drop_guard())
}

/// How many worker processes Windows runs for the VM: seen from outside HCS.
fn workers(id: Guid) -> usize {
    let count = format!(
        "@(Get-CimInstance Win32_Process -Filter \"Name='vmwp.exe'\" | \
         Where-Object {{ $_.CommandLine -like '*{id}*' }}).Count"
    );
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &count])
        .output()
        .expect("INSTRUMENT: powershell runs");
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim()
        .parse()
        .unwrap_or_else(|_| panic!("INSTRUMENT: the count of worker processes: {out:?}"))
}

/// Wait until the VM has ended: no worker process, and Windows lists it no more. Both may
/// follow the stop's answer by a moment.
fn assert_ended(id: Guid) {
    let start = Instant::now();
    loop {
        let (workers, listed) = (workers(id), ComputeSystem::look_up(id));
        if workers == 0 && matches!(listed, Ok(Listed::No)) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "the VM ran on: {workers} worker processes, {listed:?}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn log_to_the_test() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_test_writer()
        .try_init();
}

/// A helper that restarted holds no VM. Asked for one that runs on, it ends it, and does
/// not call it gone. Another owner's VM it refuses, and leaves running.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_hcs_a_new_helper_stops_our_vm_and_no_other() {
    if !opt_in("live_hcs_a_new_helper_stops_our_vm_and_no_other") {
        return;
    }
    log_to_the_test();
    let (first, _first) = helper("first").await;
    let (second, _second) = helper("second").await;

    let ours = new_id();
    let made = first.create_uvm("stop-by-id", ours, document(VM_OWNER, ours));
    made.await.expect("create");
    first.start_uvm(ours, Vec::new()).await.expect("start");
    assert_eq!(workers(ours), 1, "INSTRUMENT: the VM runs");
    assert_eq!(ComputeSystem::look_up(ours).unwrap(), Listed::Ours);
    second.shutdown_uvm(ours).await.expect("stopped by its id");
    // The first helper's handle answers "already stopped", and closes with this. Had the
    // VM run on, this would end it, so its worker is counted first.
    let after = Instant::now();
    while workers(ours) > 0 {
        assert!(after.elapsed() < Duration::from_secs(10), "the VM ran on");
        std::thread::sleep(Duration::from_millis(200));
    }
    first.shutdown_uvm(ours).await.expect("already stopped");
    assert_ended(ours);
    second.shutdown_uvm(ours).await.expect("gone");

    let others = new_id();
    let system = ComputeSystem::create(others, &document("proxenos-hcs-helper-test", others))
        .expect("create another owner's VM");
    system.start().expect("start it");
    assert_eq!(workers(others), 1, "INSTRUMENT: the other VM runs");
    let refused = second.shutdown_uvm(others).await.expect_err("not ours");
    assert!(
        format!("{refused:#}").contains("another owner"),
        "{refused:#}"
    );
    assert_eq!(workers(others), 1, "another owner's VM was stopped");
    system.terminate().expect("end it with its own handle");
}

/// The case itself: Windows' VM service restarts under a running VM. This test restarts
/// nothing. It waits in the folder `PROXENOS_HCS_RESTART_TEST_DIR`: when the file `ready`
/// is there, the VM runs and somebody restarts the service once, then writes `restarted`.
///
/// From before the restart until 30 s after it, no list of Windows' may lack the VM: a
/// helper that does not hold the VM takes one that does for a stop, and the one that holds
/// it takes two. The lists after it name no owner any more. So a
/// helper that does not hold the VM, as one that restarted too, leaves it alone, and the
/// one that made it ends it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_hcs_a_vm_is_stopped_after_the_service_restarted() {
    const TEST: &str = "live_hcs_a_vm_is_stopped_after_the_service_restarted";
    if !opt_in(TEST) {
        return;
    }
    let Some(folder) = std::env::var_os("PROXENOS_HCS_RESTART_TEST_DIR").map(PathBuf::from) else {
        eprintln!("skipping {TEST}: PROXENOS_HCS_RESTART_TEST_DIR is not set.");
        return;
    };
    log_to_the_test();
    let (other, _other) = helper("other").await;
    let (helper, _helper) = helper("restart").await;
    let id = new_id();
    let made = helper.create_uvm("stop-by-id", id, document(VM_OWNER, id));
    made.await.expect("create");
    helper.start_uvm(id, Vec::new()).await.expect("start");
    assert_eq!(workers(id), 1, "INSTRUMENT: the VM runs");

    std::fs::write(folder.join("ready"), id.to_string()).expect("write ready");
    let seen = watch_the_list(id, &folder.join("restarted"));
    assert_eq!(workers(id), 1, "INSTRUMENT: the VM ran through the restart");
    assert!(seen.listed > 0, "Windows never listed the VM again");
    assert_eq!(seen.lacking, 0, "a list lacked a VM that ran on");
    assert_eq!(
        ComputeSystem::look_up(id).unwrap(),
        Listed::Unowned,
        "INSTRUMENT: Windows forgot the owner"
    );

    let refused = other.shutdown_uvm(id).await.expect_err("not held");
    assert!(
        format!("{refused:#}").contains("without an owner"),
        "{refused:#}"
    );
    assert_eq!(
        workers(id),
        1,
        "a VM that the helper does not hold was stopped"
    );
    helper.shutdown_uvm(id).await.expect("stopped by its id");
    assert_ended(id);
}

/// What the lists said after `restarted` was there, and which lacked the VM at any time.
#[derive(Default)]
struct Seen {
    listed: usize,
    lacking: usize,
}

/// Ask for the VM ten times a second, print each answer with its time, log each new one
/// (the log has the clock's time), and end 30 s after the file `restarted` is there.
fn watch_the_list(id: Guid, restarted: &Path) -> Seen {
    const GIVE_UP: Duration = Duration::from_secs(180);
    let start = Instant::now();
    let mut since: Option<Instant> = None;
    let mut seen = Seen::default();
    let mut last = String::new();
    loop {
        if since.is_none() && restarted.exists() {
            println!("{:?}: restarted", start.elapsed());
            since = Some(Instant::now());
        }
        let given_up = since.is_none() && start.elapsed() > GIVE_UP;
        assert!(!given_up, "INSTRUMENT: nobody restarted it");
        let asked = start.elapsed();
        let answer = ComputeSystem::look_up(id);
        println!("{asked:?} to {:?}: {answer:?}", start.elapsed());
        let text = format!("{answer:?}");
        if text != last {
            tracing::info!(answer = %text, "Windows' list changed");
            last = text;
        }
        match answer {
            Ok(Listed::Ours | Listed::Unowned) if since.is_some() => seen.listed += 1,
            Ok(Listed::Ours | Listed::Unowned) | Err(_) => {}
            // Another's would not be stopped either.
            Ok(Listed::No | Listed::Anothers) => seen.lacking += 1,
        }
        if since.is_some_and(|at| at.elapsed() > Duration::from_secs(30)) {
            return seen;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
