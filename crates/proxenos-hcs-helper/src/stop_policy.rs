// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! When the helper may report a UVM stopped (owed release-readiness/t6/04, t6/08).
//! The daemon takes that report as its observation of the stop: it closes the
//! sandbox's row and releases the harness image's lock on it. So a stop HCS
//! did not confirm is an error, and the VM's handle is kept for the retry; and
//! a VM is gone only when Windows itself does not list it.
//!
//! Pure: the HCS calls are injected, so the rule is tested on every lane; the
//! Windows server passes those of `ComputeSystem`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use proxenos_hcs::{HcsError, Listed};
use proxenos_types::Guid;

/// `HCS_E_SYSTEM_ALREADY_STOPPED`: what both calls return for a VM that
/// stopped on its own, or whose start failed (measured on a Windows seat,
/// 2026-10-20: `results/HarnessImage.jsonl`). A created, never-started VM
/// needs no case: its terminate succeeds.
const ALREADY_STOPPED: i32 = 0x8037_0110_u32 as i32;

/// `RPC_S_UNKNOWN_IF`: what both calls return on a handle from before a restart of
/// Windows' VM service (`vmcompute`), each time, while the VM runs on (measured on a
/// Windows box, 2026-12-23). It says nothing about the VM, so it is never a stop.
const DEAD_HANDLE: i32 = 0x8007_06b5_u32 as i32;

/// A stop the helper may report.
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    /// The helper holds no VM of that id and Windows lists none: it is already gone.
    Unknown,
    /// HCS confirmed the stop, and the handle is released.
    Confirmed,
}

/// Stop the VM `vm_id`: a graceful `shutdown`, and when that fails a forced
/// `terminate`, whose result then decides. Only a confirmed stop removes the
/// entry, so after an `Err` a retry still has the handle, and a second stop
/// arriving during the first is never told that the VM is gone.
///
/// Without a handle that answers, the VM is stopped by its id: for a handle that a
/// restart of Windows' VM service has made useless, and for an id that this helper
/// does not hold, since it may itself have restarted. Then `look_up` decides: a VM
/// that Windows does not list is gone, ours is opened anew and ended by
/// `terminate_by_id`, and another owner's is an error and not touched. That restart also
/// makes Windows forget the owner, so a VM listed without one is ours only when this
/// helper made it and still holds it; else it may be anybody's, and is an error too.
///
/// Blocks for as long as these calls do.
pub fn stop_uvm<H>(
    vms: &Mutex<HashMap<Guid, Arc<H>>>,
    vm_id: Guid,
    shutdown: impl FnOnce(&H) -> Result<(), HcsError>,
    terminate: impl FnOnce(&H) -> Result<(), HcsError>,
    look_up: impl FnOnce() -> Result<Listed, HcsError>,
    terminate_by_id: impl FnOnce() -> Result<(), HcsError>,
) -> Result<Stop, HcsError> {
    let stop_by_id = |held: bool| match look_up()? {
        Listed::No => Ok(Stop::Unknown),
        Listed::Unowned if !held => Err(HcsError::Handle {
            context: "stop by id",
            detail: "Windows lists this VM without an owner, as after a restart of its VM \
                     service, and this helper does not hold it; it is left alone. An \
                     administrator can end it with `hcsdiag kill` and its id",
        }),
        Listed::Ours | Listed::Unowned => stopped(terminate_by_id()).map(|()| Stop::Confirmed),
        Listed::Anothers => Err(HcsError::Handle {
            context: "stop by id",
            detail: "Windows lists this VM with another owner; it is left alone",
        }),
    };
    let vm = vms.lock().expect("vm map poisoned").get(&vm_id).cloned();
    let Some(vm) = vm else {
        return stop_by_id(false);
    };
    match shutdown(&vm) {
        Ok(()) => {}
        Err(
            e @ HcsError::Hcs {
                hr: DEAD_HANDLE, ..
            },
        ) => {
            tracing::warn!(%vm_id, error = %e, "the VM's handle is dead; stopping it by its id");
            stop_by_id(true)?;
        }
        Err(e) => {
            tracing::warn!(%vm_id, error = %e, "HcsShutDownComputeSystem failed; terminating");
            stopped(terminate(&vm))?;
        }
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

/// Whether a terminate shows the VM stopped: also when it was so already.
fn stopped(terminated: Result<(), HcsError>) -> Result<(), HcsError> {
    match terminated {
        Err(HcsError::Hcs {
            hr: ALREADY_STOPPED,
            ..
        }) => Ok(()),
        other => other,
    }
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

    /// [`stop_uvm`] of a VM whose handle answers: it is not looked up.
    fn stop_by_handle(
        vms: &Mutex<HashMap<Guid, Arc<()>>>,
        shutdown: impl FnOnce(&()) -> Result<(), HcsError>,
        terminate: impl FnOnce(&()) -> Result<(), HcsError>,
    ) -> Result<Stop, HcsError> {
        stop_uvm(
            vms,
            VM,
            shutdown,
            terminate,
            || unreachable!("looked up"),
            || unreachable!("stopped by its id"),
        )
    }

    /// A running VM's shutdown fails with `0x80070032`. When its terminate
    /// fails too, on any result but "already stopped", nothing is confirmed:
    /// an error, the handle kept, and a retry that works then releases it.
    #[test]
    fn a_failed_terminate_keeps_the_handle_and_is_an_error() {
        // Access denied; a wait that timed out; invalid state.
        for hr in [0x8007_0005, 0x8007_05b4, 0x8037_0105] {
            let vms = one_vm();
            let err = stop_by_handle(&vms, |_| failed(0x8007_0032), |_| failed(hr)).unwrap_err();
            assert!(err.to_string().contains(&format!("{hr:#010x}")), "{err}");
            assert!(held(&vms), "{hr:#010x}: the handle is kept");
            let retry = stop_by_handle(&vms, |_| failed(0x8007_0032), |_| Ok(()));
            assert_eq!(retry.unwrap(), Stop::Confirmed);
            assert!(!held(&vms), "{hr:#010x}: the retry releases it");
        }
    }

    /// The one failure that is a stop: both calls answer "already stopped".
    #[test]
    fn an_already_stopped_vm_is_a_confirmed_stop() {
        let vms = one_vm();
        let stop = stop_by_handle(&vms, |_| failed(0x8037_0110), |_| failed(0x8037_0110));
        assert_eq!(stop.unwrap(), Stop::Confirmed);
        assert!(!held(&vms));
    }

    /// Two stops of one VM: the first removed the entry and a create reused the
    /// id before the second finished. The second leaves the new VM's entry.
    #[test]
    fn a_late_stop_keeps_a_new_vm_of_the_same_id() {
        let vms = one_vm();
        let new = Arc::new(());
        let stop = stop_by_handle(
            &vms,
            |_| failed(0x8037_0110),
            |_| {
                vms.lock().unwrap().insert(VM, Arc::clone(&new));
                failed(0x8037_0110)
            },
        );
        assert_eq!(stop.unwrap(), Stop::Confirmed);
        assert!(Arc::ptr_eq(&vms.lock().unwrap()[&VM], &new));
    }

    /// Owed release-readiness/t6/08. A handle from before a restart of Windows' VM service
    /// answers `0x800706b5` for a VM that runs on, and a helper that restarted holds none:
    /// then Windows' own list decides. "Gone" is said only when Windows does not list the
    /// VM, and nothing but ours is opened: without an owner, only one that is held.
    #[test]
    fn a_vm_without_a_handle_that_answers_is_stopped_by_its_id() {
        const DEAD: u32 = 0x8007_06b5;
        const STOPPED: u32 = 0x8037_0110;
        const DENIED: u32 = 0x8037_011b;
        /// What the list says; the terminate's HRESULT, 0 for one that worked and none
        /// when it may not run; the stop or a part of its error.
        type Row = (Result<Listed, u32>, Option<u32>, Result<Stop, &'static str>);
        for holds in [true, false] {
            let (gone, unowned): (_, Row) = if holds {
                let ended = Ok(Stop::Confirmed);
                (Stop::Confirmed, (Ok(Listed::Unowned), Some(0), ended))
            } else {
                let refused = Err("without an owner");
                (Stop::Unknown, (Ok(Listed::Unowned), None, refused))
            };
            let rows: [Row; 9] = [
                (Ok(Listed::No), None, Ok(gone)),
                (Ok(Listed::Ours), Some(0), Ok(Stop::Confirmed)),
                (Ok(Listed::Ours), Some(STOPPED), Ok(Stop::Confirmed)),
                (Ok(Listed::Ours), Some(DENIED), Err("0x8037011b")),
                (Ok(Listed::Ours), Some(DEAD), Err("0x800706b5")),
                unowned,
                (Ok(Listed::Anothers), None, Err("another owner")),
                (Err(DENIED), None, Err("0x8037011b")),
                (Err(DEAD), None, Err("0x800706b5")),
            ];
            for (listed, terminate, wanted) in rows {
                let row = format!("holds {holds}, {listed:x?}, {terminate:x?}");
                let vms = one_vm();
                let id = if holds {
                    VM
                } else {
                    Guid::from_bytes([0x5b; 16])
                };
                let terminated = std::cell::Cell::new(false);
                let stop = stop_uvm(
                    &vms,
                    id,
                    |_| if holds { failed(DEAD) } else { unreachable!() },
                    |_| unreachable!("{row}: the dead handle is not asked twice"),
                    || listed.map_err(|hr| failed(hr).unwrap_err()),
                    || {
                        terminated.set(true);
                        match terminate.unwrap_or_else(|| panic!("{row}: opened")) {
                            0 => Ok(()),
                            hr => failed(hr),
                        }
                    },
                );
                assert_eq!(terminated.get(), terminate.is_some(), "{row}");
                match (stop, wanted) {
                    (Ok(stop), Ok(wanted)) => {
                        assert_eq!(stop, wanted, "{row}");
                        assert_eq!(held(&vms), !holds, "{row}: only its own entry");
                    }
                    (Err(error), Err(wanted)) => {
                        assert!(error.to_string().contains(wanted), "{row}: {error}");
                        assert!(held(&vms), "{row}: the handle is kept");
                    }
                    (stop, _) => panic!("{row}: {stop:?}"),
                }
            }
        }
    }
}
