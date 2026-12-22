// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! When the helper may report a UVM stopped (owed release-readiness/t6/04).
//! The daemon takes that report as its observation of the stop: it closes the
//! sandbox's row and releases the harness image's lock on it. So a stop HCS
//! did not confirm is an error, and the VM's handle is kept for the retry.
//!
//! Pure: the two HCS calls are injected, so the rule is tested on every lane;
//! the Windows server passes `ComputeSystem::shutdown` and `::terminate`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use proxenos_hcs::HcsError;
use proxenos_types::Guid;

/// `HCS_E_SYSTEM_ALREADY_STOPPED`: what both calls return for a VM that
/// stopped on its own, or whose start failed (measured on a Windows seat,
/// 2026-10-20: `results/HarnessImage.jsonl`). A created, never-started VM
/// needs no case: its terminate succeeds.
const ALREADY_STOPPED: i32 = 0x8037_0110_u32 as i32;

/// A stop the helper may report.
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    /// The helper holds no VM of that id: it is already gone.
    Unknown,
    /// HCS confirmed the stop, and the handle is released.
    Confirmed,
}

/// Stop the VM `vm_id`: a graceful `shutdown`, and when that fails a forced
/// `terminate`, whose result then decides. Only a confirmed stop removes the
/// entry, so after an `Err` a retry still has the handle, and a second stop
/// arriving during the first is never told that the VM is gone.
///
/// Blocks for as long as the two calls do.
pub fn stop_uvm<H>(
    vms: &Mutex<HashMap<Guid, Arc<H>>>,
    vm_id: Guid,
    shutdown: impl FnOnce(&H) -> Result<(), HcsError>,
    terminate: impl FnOnce(&H) -> Result<(), HcsError>,
) -> Result<Stop, HcsError> {
    let vm = vms.lock().expect("vm map poisoned").get(&vm_id).cloned();
    let Some(vm) = vm else {
        return Ok(Stop::Unknown);
    };
    let stopped = shutdown(&vm).or_else(|e| {
        tracing::warn!(%vm_id, error = %e, "HcsShutDownComputeSystem failed; terminating");
        terminate(&vm)
    });
    match stopped {
        Ok(())
        | Err(HcsError::Hcs {
            hr: ALREADY_STOPPED,
            ..
        }) => {}
        Err(e) => return Err(e),
    }
    // Only the VM just stopped: when another stop of it finished first, a
    // create may already have put a new VM under this id.
    let mut map = vms.lock().expect("vm map poisoned");
    if map
        .get(&vm_id)
        .is_some_and(|current| Arc::ptr_eq(current, &vm))
    {
        map.remove(&vm_id);
    }
    Ok(Stop::Confirmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VM: Guid = Guid::from_bytes([0x5a; 16]);

    /// A map holding one VM, its handle a plain value.
    fn one_vm() -> Mutex<HashMap<Guid, Arc<()>>> {
        Mutex::new(HashMap::from([(VM, Arc::new(()))]))
    }

    fn held(vms: &Mutex<HashMap<Guid, Arc<()>>>) -> bool {
        vms.lock().unwrap().contains_key(&VM)
    }

    fn failed(hr: u32) -> Result<(), HcsError> {
        Err(HcsError::Hcs {
            context: "test",
            hr: hr as i32,
            result_doc: String::new(),
        })
    }

    /// A running VM's shutdown fails with `0x80070032`. When its terminate
    /// fails too, on any result but "already stopped", nothing is confirmed:
    /// an error, the handle kept, and a retry that works then releases it.
    #[test]
    fn a_failed_terminate_keeps_the_handle_and_is_an_error() {
        // Access denied; a wait that timed out; invalid state.
        for hr in [0x8007_0005, 0x8007_05b4, 0x8037_0105] {
            let vms = one_vm();
            let err = stop_uvm(&vms, VM, |_| failed(0x8007_0032), |_| failed(hr)).unwrap_err();
            assert!(err.to_string().contains(&format!("{hr:#010x}")), "{err}");
            assert!(held(&vms), "{hr:#010x}: the handle is kept");
            let retry = stop_uvm(&vms, VM, |_| failed(0x8007_0032), |_| Ok(()));
            assert_eq!(retry.unwrap(), Stop::Confirmed);
            assert!(!held(&vms), "{hr:#010x}: the retry releases it");
        }
    }

    /// The one failure that is a stop: both calls answer "already stopped".
    #[test]
    fn an_already_stopped_vm_is_a_confirmed_stop() {
        let vms = one_vm();
        let stop = stop_uvm(&vms, VM, |_| failed(0x8037_0110), |_| failed(0x8037_0110));
        assert_eq!(stop.unwrap(), Stop::Confirmed);
        assert!(!held(&vms));
    }

    /// Two stops of one VM: the first removed the entry and a create reused the
    /// id before the second finished. The second leaves the new VM's entry.
    #[test]
    fn a_late_stop_keeps_a_new_vm_of_the_same_id() {
        let vms = one_vm();
        let new = Arc::new(());
        let stop = stop_uvm(
            &vms,
            VM,
            |_| failed(0x8037_0110),
            |_| {
                vms.lock().unwrap().insert(VM, Arc::clone(&new));
                failed(0x8037_0110)
            },
        );
        assert_eq!(stop.unwrap(), Stop::Confirmed);
        assert!(Arc::ptr_eq(&vms.lock().unwrap()[&VM], &new));
    }

    /// An id the helper does not hold is already gone, and HCS is not called.
    #[test]
    fn an_unknown_vm_is_already_gone() {
        let vms = one_vm();
        let other = Guid::from_bytes([0x5b; 16]);
        let stop = stop_uvm(&vms, other, |_| unreachable!(), |_| unreachable!());
        assert_eq!(stop.unwrap(), Stop::Unknown);
        assert!(held(&vms), "another VM's entry is untouched");
    }
}
