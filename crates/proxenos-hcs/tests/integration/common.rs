// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Shared helpers for the Windows-only, opt-in HCS live-UVM integration tests
//! (`hcs_smoke` + `hvsocket_async`). Both boot a throwaway Linux UVM the same way,
//! so the load-bearing intricacy — the bind-the-listener-**before**-`start()`
//! ordering and the scoped (never-World) HvSocket SDDL — lives here once.

#![cfg(windows)]

use std::sync::atomic::{AtomicU32, Ordering};

use proxenos_hcs::{
    ComputeSystem, ComputeSystemDocument, HvSocketListener, SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES,
    service_guid_for_port,
};
use proxenos_types::Guid;

/// The HvSocket control port (the analog of the macOS 52000 control vsock).
pub const CONTROL_PORT: u32 = 52000;

/// The marker the connect-from-guest `/init` sends (newline-terminated on the wire);
/// asserted as a substring by `hcs_smoke` and the raw async probe.
pub const SMOKE_MARKER: &str = "PROXENOS-HCS-SMOKE-HELLO";

/// Windows-only and opt-in, mirroring the macOS AVF suite.
pub fn opt_in() -> bool {
    std::env::var_os("PROXENOS_RUN_WINDOWS_HCS_TESTS").is_some()
}

/// Read a required absolute-path env var; panic loudly (never green-falsely) when
/// opted-in but unset — a misconfigured run must fail, not skip.
fn required_path(var: &str) -> String {
    match std::env::var(var) {
        Ok(v) if !v.is_empty() => v,
        _ => panic!(
            "PROXENOS_RUN_WINDOWS_HCS_TESTS is set but {var} is missing. The HCS tests need a \
             staged kernel + initramfs and an elevated token. Set {var} to the absolute path of \
             the guest artifact on this host (see tests/guest/README.md)."
        ),
    }
}

static PIPE_SEQ: AtomicU32 = AtomicU32::new(0);

/// Unique per `(process, sequence)` so serial boots in one test binary never collide
/// on the COM0 diagnostics pipe.
fn unique_pipe_name() -> String {
    let n = PIPE_SEQ.fetch_add(1, Ordering::Relaxed);
    format!(r"\\.\pipe\proxenos-hcs-{}-{}", std::process::id(), n)
}

/// Boot a throwaway UVM from the staged kernel/initrd and bind the control HvSocket
/// listener **before** `start()` so the guest's first connect attempt lands.
/// `cmdline_extra` is appended to the kernel cmdline (e.g. `proxenos.smoke=frame`);
/// pass `""` for the original marker-only wire stream. Returns the live system (which
/// terminates on drop via `ShouldTerminateOnLastHandleClosed` — so a panicking test
/// still tears the UVM down), the bound listener, and the minted compute-system id
/// (which doubles as the HvSocket `VmId`).
pub fn boot_uvm(cmdline_extra: &str) -> (ComputeSystem, HvSocketListener, Guid) {
    let kernel = required_path("PROXENOS_HCS_SMOKE_KERNEL");
    let initrd = required_path("PROXENOS_HCS_SMOKE_INITRD");

    let id = Guid::from_bytes(*uuid::Uuid::new_v4().as_bytes());
    let service = service_guid_for_port(CONTROL_PORT);

    let mut cmdline = String::from(
        "console=ttyS0,115200 earlyprintk=ttyS0 loglevel=7 rdinit=/init panic=-1 reboot=t",
    );
    if !cmdline_extra.is_empty() {
        cmdline.push(' ');
        cmdline.push_str(cmdline_extra);
    }

    let document = ComputeSystemDocument::new("proxenos-hcs-smoke")
        .kernel(kernel, cmdline)
        .initrd(initrd)
        .resources(1024, 2)
        .com0_named_pipe(unique_pipe_name())
        // The BindSecurityDescriptor gates which HOST principal may bind the listener.
        // Production binds as proxd (`SY`/the M12.5 service account); this test binds as
        // the elevated admin running it, so it adds Builtin Admins (`BA`) — still SCOPED
        // (never World), proving the descriptor is enforced (without `BA` the bind is
        // denied WSAEACCES, as it must be).
        .service(
            &service,
            true,
            &[SID_LOCAL_SYSTEM, SID_VIRTUAL_MACHINES, "BA"],
        )
        .to_json();

    let cs = ComputeSystem::create(id, &document).expect("HcsCreateComputeSystem");
    // Listen before boot so the guest's first connect attempt can land. (If a
    // specific-VmId host bind is rejected on this host, that surfaces here.)
    let listener = HvSocketListener::bind(id, service).expect("HvSocketListener::bind");
    cs.start().expect("HcsStartComputeSystem");
    (cs, listener, id)
}
