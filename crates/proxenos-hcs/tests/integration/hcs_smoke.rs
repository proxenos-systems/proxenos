// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

//! Live HCS binding smoke test (v1.0/phase-12 M12.2).
//!
//! Boots a throwaway Linux UVM from a staged kernel + initramfs, then proves the
//! binding end to end in the **production host-listen direction** (the host
//! `HvSocketListener::bind`/`accept`s; the guest `/init` connects out — the
//! inverse of the spike, which had the host connect to a guest echo server):
//! create -> start -> HvSocket round-trip -> shutdown. This also resolves the
//! host-listen addressing the spike did not cover (whether a specific-`VmId` bind
//! works, and the `getpeername`-derived peer `VmId`).
//!
//! Windows-only and **opt-in** (`PROXENOS_RUN_WINDOWS_HCS_TESTS=1`), mirroring the
//! M12.1 `windows_seam` + the macOS AVF suites: it runs on the Windows fleet box
//! (Mjolnir) under an elevated token (`HcsCreateComputeSystem` requires it), not
//! in the cross-platform gate. When opt-in but the staged artifacts are missing it
//! **panics loudly** rather than self-skipping — a misconfigured run must fail, not
//! green-falsely. The pure logic (document builder, service GUID, GUID conversion)
//! is covered by cross-platform unit tests that always run.
//!
//! Build + stage the guest artifacts per `tests/guest/README.md`.

#![cfg(windows)]

use std::io::Read;
use std::time::Duration;

use proxenos_hcs::{
    ComputeSystem, ComputeSystemDocument, HvSocketListener, SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES,
    service_guid_for_port,
};
use proxenos_types::Guid;

const SMOKE_MARKER: &str = "PROXENOS-HCS-SMOKE-HELLO";
const CONTROL_PORT: u32 = 52000;

fn opt_in() -> bool {
    std::env::var_os("PROXENOS_RUN_WINDOWS_HCS_TESTS").is_some()
}

fn required_path(var: &str) -> String {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => v,
        _ => panic!(
            "PROXENOS_RUN_WINDOWS_HCS_TESTS is set but {var} is missing. The smoke test needs a \
             staged kernel + initramfs and an elevated token. Set {var} to the absolute path of \
             the guest artifact on this host (see tests/guest/README.md)."
        ),
    }
}

/// Boot a throwaway UVM, accept the guest's HvSocket control connection, verify the
/// stamped `VmId` + the marker round-trip, then shut down.
#[tokio::test]
async fn boot_accept_roundtrip_shutdown() {
    if !opt_in() {
        eprintln!("skipping boot_accept_roundtrip: set PROXENOS_RUN_WINDOWS_HCS_TESTS=1");
        return;
    }
    let kernel = required_path("PROXENOS_HCS_SMOKE_KERNEL");
    let initrd = required_path("PROXENOS_HCS_SMOKE_INITRD");

    // The compute-system id GUID doubles as the HvSocket VmId.
    let id = Guid::from_bytes(*uuid::Uuid::new_v4().as_bytes());
    let service = service_guid_for_port(CONTROL_PORT);
    let pipe = format!(r"\\.\pipe\proxenos-hcs-smoke-{}", std::process::id());

    let document = ComputeSystemDocument::new("proxenos-hcs-smoke")
        .kernel(
            &kernel,
            &initrd,
            "console=ttyS0,115200 earlyprintk=ttyS0 loglevel=7 rdinit=/init panic=-1 reboot=t",
        )
        .resources(1024, 2)
        .com0_named_pipe(pipe)
        // The BindSecurityDescriptor gates which HOST principal may bind the
        // listener. Production binds as proxd (`SY`/the M12.5 service account); this
        // test binds as the elevated admin running it, so it adds Builtin Admins
        // (`BA`) — still SCOPED (never World), proving the descriptor is enforced
        // (without `BA` the bind is denied WSAEACCES, as it must be).
        .service(
            &service,
            true,
            &[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES, "BA"],
        )
        .to_json();

    let cs = ComputeSystem::create(id, &document).expect("HcsCreateComputeSystem");
    // Listen before boot so the guest's first connect attempt can land. (If a
    // specific-VmId host bind is rejected on this host, that surfaces here — the
    // host-listen addressing the spike did not exercise.)
    let listener = HvSocketListener::bind(id, service).expect("HvSocketListener::bind");
    cs.start().expect("HcsStartComputeSystem");

    let accepted = tokio::time::timeout(Duration::from_secs(90), listener.accept())
        .await
        .expect("guest connected within 90s (host-listen addressing held)")
        .expect("accept");

    assert_eq!(
        accepted.vm_id(),
        id,
        "the hypervisor-stamped peer VmId must equal the compute-system id"
    );

    let owned = accepted.into_owned_socket();
    let mut stream = std::net::TcpStream::from(owned);
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .expect("set_read_timeout");
    let mut buf = [0u8; 256];
    let n = stream.read(&mut buf).expect("read guest marker");
    let received = String::from_utf8_lossy(&buf[..n]);
    assert!(
        received.contains(SMOKE_MARKER),
        "expected {SMOKE_MARKER:?} from the guest, got {received:?}"
    );

    // Closing the accepted socket lets the guest see EOF and power off; exercise the
    // graceful shutdown path (best-effort — a minimal guest may have already
    // stopped), then close the handle (terminates via ShouldTerminateOnLastHandleClosed).
    drop(stream);
    let _ = cs.shutdown();
    cs.close();
}
