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

/// A stop the helper may report.
#[derive(Debug, PartialEq, Eq)]
pub enum Stop {
    /// The helper holds no VM of that id and Windows lists none: it is already gone.
    Unknown,
    /// HCS confirmed the stop, or the helper held the VM and Windows lists it no more. A
    /// handle that was held is released.
    Confirmed,
}

/// Stop the VM `vm_id`: a graceful `shutdown`, and when that fails a forced
/// `terminate`, whose result then decides. Only a confirmed stop removes the
/// entry, so after an `Err` a retry still has the handle, and a second stop
/// arriving during the first is never told that the VM is gone.
///
/// When both calls fail, the VM is stopped by its id: a restart of Windows' VM service
/// makes the handle useless while the VM runs on. No list of error codes decides this, for
/// two such restarts gave two (`0x800706b5` and `0x800706bf`, measured on a Windows box in
/// December 2026). An id that this helper does not hold is stopped so too, since it may
/// itself have restarted. Then `look_up` decides: a VM that Windows does not list is gone,
/// ours is opened anew and ended by `terminate_by_id`, and another owner's is an error and
/// not touched. That restart also makes Windows forget the owner, so a VM listed without
/// one is ours only when this helper made it and still holds it; else it may be anybody's,
/// and is an error too. Nor is a held VM opened by its id once its entry is gone or
/// another's: another stop ended first, and a new VM may have the id.
///
/// A VM that this helper holds is gone only when a second list, after `pause`, lacks it
/// too; if that one has it, it is an error and the handle is kept. A service that has just
/// started might not list all of its VMs yet: never seen, and not measured after a crash.
/// A helper that holds no handle believes one list.
///
/// Blocks for as long as these calls do.
pub fn stop_uvm<H>(
    vms: &Mutex<HashMap<Guid, Arc<H>>>,
    vm_id: Guid,
    shutdown: impl FnOnce(&H) -> Result<(), HcsError>,
    terminate: impl FnOnce(&H) -> Result<(), HcsError>,
    look_up: impl Fn() -> Result<Listed, HcsError>,
    pause: impl FnOnce(),
    terminate_by_id: impl FnOnce() -> Result<(), HcsError>,
) -> Result<Stop, HcsError> {
    let holds = |vm: &Arc<H>| {
        let map = vms.lock().expect("vm map poisoned");
        map.get(&vm_id)
            .is_some_and(|current| Arc::ptr_eq(current, vm))
    };
    let stop_by_id = |held: Option<&Arc<H>>| match look_up()? {
        Listed::No if held.is_some() => {
            pause();
            match look_up()? {
                Listed::No => Ok(Stop::Unknown),
                Listed::Ours | Listed::Unowned | Listed::Anothers => Err(HcsError::Handle {
                    context: "stop by id",
                    detail: "Windows' list lacked this VM, and the next one did not; nothing \
                             was opened",
                }),
            }
        }
        Listed::No => Ok(Stop::Unknown),
        Listed::Unowned if held.is_none() => Err(HcsError::Handle {
            context: "stop by id",
            detail: "Windows lists this VM without an owner, as after a restart of its VM \
                     service, and this helper does not hold it; it is left alone. An \
                     administrator can end it with `hcsdiag kill` and its id",
        }),
        Listed::Ours | Listed::Unowned if held.is_some_and(|vm| !holds(vm)) => {
            Err(HcsError::Handle {
                context: "stop by id",
                detail: "this helper no longer holds the VM that this stop was for: another \
                         stop ended first; nothing was opened",
            })
        }
        Listed::Ours | Listed::Unowned => stopped(terminate_by_id()).map(|()| Stop::Confirmed),
        Listed::Anothers => Err(HcsError::Handle {
            context: "stop by id",
            detail: "Windows lists this VM with another owner; it is left alone",
        }),
    };
    let vm = vms.lock().expect("vm map poisoned").get(&vm_id).cloned();
    let Some(vm) = vm else {
        return stop_by_id(None);
    };
    if let Err(e) = shutdown(&vm) {
        tracing::warn!(%vm_id, error = %e, "HcsShutDownComputeSystem failed; terminating");
        if let Err(e) = stopped(terminate(&vm)) {
            tracing::warn!(%vm_id, error = %e, "terminate failed too; stopping the VM by its id");
            stop_by_id(Some(&vm))?;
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
            || unreachable!("waited"),
            || unreachable!("stopped by its id"),
        )
    }

    /// A running VM's shutdown fails with `0x80070032`. When its terminate
    /// fails too, by the handle and by the id, on any result but "already stopped",
    /// nothing is confirmed: an error, the handle kept, and a retry that works then
    /// releases it.
    #[test]
    fn a_failed_terminate_keeps_the_handle_and_is_an_error() {
        // Access denied; a wait that timed out; invalid state.
        for hr in [0x8007_0005, 0x8007_05b4, 0x8037_0105] {
            let vms = one_vm();
            let err = stop_uvm(
                &vms,
                VM,
                |_| failed(0x8007_0032),
                |_| failed(hr),
                || Ok(Listed::Ours),
                || unreachable!("waited"),
                || failed(hr),
            )
            .unwrap_err();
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

    /// As above, but the second stop's handle is dead, so it would go by the id: that is
    /// the new VM's by now, or nobody's. Nothing is opened, and it is an error.
    #[test]
    fn a_late_stop_by_id_opens_no_new_vm_of_the_same_id() {
        for listed in [Listed::Ours, Listed::Unowned] {
            for new in [Some(Arc::new(())), None] {
                let vms = one_vm();
                let error = stop_uvm(
                    &vms,
                    VM,
                    |_| failed(0x8007_06bf),
                    |_| failed(0x8007_06bf),
                    || {
                        let mut map = vms.lock().unwrap();
                        map.remove(&VM);
                        map.extend(new.clone().map(|new| (VM, new)));
                        Ok(listed)
                    },
                    || unreachable!("waited"),
                    || unreachable!("{listed:?}: opened"),
                )
                .unwrap_err();
                assert!(error.to_string().contains("no longer holds"), "{error}");
                match (new, vms.lock().unwrap().get(&VM)) {
                    (Some(new), Some(kept)) => assert!(Arc::ptr_eq(&new, kept)),
                    (new, kept) => assert_eq!((new, kept), (None, None)),
                }
            }
        }
    }

    /// Owed release-readiness/t6/08. A handle from before a restart of Windows' VM service
    /// fails for a VM that runs on, and not always with the same code; a helper that
    /// restarted holds none: then Windows' own list decides. "Gone" is said only when
    /// Windows does not list the VM, and nothing but ours is opened: without an owner, only
    /// one that is held.
    #[test]
    fn a_vm_without_a_handle_that_answers_is_stopped_by_its_id() {
        const DEAD: u32 = 0x8007_06b5;
        /// What the handle's shutdown and terminate say, and none when it is not held: the
        /// two codes measured after such a restart, access denied, a wait that timed out,
        /// and one that nobody has seen.
        const HANDLE: [Option<(u32, u32)>; 6] = [
            Some((DEAD, DEAD)),
            Some((0x8007_06bf, 0x8007_06bf)),
            Some((0x8007_0032, 0x8007_0005)),
            Some((0x8007_0032, 0x8007_05b4)),
            Some((0x8000_ffff, 0x8000_ffff)),
            None,
        ];
        const STOPPED: u32 = 0x8037_0110;
        const DENIED: u32 = 0x8037_011b;
        /// What the list says; the terminate's HRESULT, 0 for one that worked and none
        /// when it may not run; the stop or a part of its error.
        type Row = (Result<Listed, u32>, Option<u32>, Result<Stop, &'static str>);
        for handle in HANDLE {
            let holds = handle.is_some();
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
                let row = format!("handle {handle:x?}, {listed:x?}, {terminate:x?}");
                let vms = one_vm();
                let id = if holds {
                    VM
                } else {
                    Guid::from_bytes([0x5b; 16])
                };
                let terminated = std::cell::Cell::new(false);
                let (lists, pauses) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
                let stop = stop_uvm(
                    &vms,
                    id,
                    |_| failed(handle.expect("not held").0),
                    |_| failed(handle.expect("not held").1),
                    || {
                        lists.set(lists.get() + 1);
                        listed.map_err(|hr| failed(hr).unwrap_err())
                    },
                    || pauses.set(pauses.get() + 1),
                    || {
                        terminated.set(true);
                        match terminate.unwrap_or_else(|| panic!("{row}: opened")) {
                            0 => Ok(()),
                            hr => failed(hr),
                        }
                    },
                );
                assert_eq!(terminated.get(), terminate.is_some(), "{row}");
                // Only "gone" of a VM that is held takes a second list, after a pause.
                let again = usize::from(holds && matches!(listed, Ok(Listed::No)));
                assert_eq!((lists.get(), pauses.get()), (1 + again, again), "{row}");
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

    /// A held VM that one list lacks is not gone when the next list has it, or cannot be
    /// read: an error, nothing opened, and the handle kept, for without it an unowned VM is
    /// not ended any more.
    #[test]
    fn a_held_vm_that_only_one_list_lacks_is_not_gone() {
        const DENIED: u32 = 0x8037_011b;
        for (second, wanted) in [
            (Ok(Listed::Ours), "the next one did not"),
            (Ok(Listed::Unowned), "the next one did not"),
            (Ok(Listed::Anothers), "the next one did not"),
            (Err(DENIED), "0x8037011b"),
        ] {
            let vms = one_vm();
            let paused = std::cell::Cell::new(false);
            let error = stop_uvm(
                &vms,
                VM,
                |_| failed(0x8007_06bf),
                |_| failed(0x8007_06bf),
                || match paused.get() {
                    false => Ok(Listed::No),
                    true => second.map_err(|hr| failed(hr).unwrap_err()),
                },
                || paused.set(true),
                || unreachable!("{second:?}: opened"),
            )
            .unwrap_err();
            assert!(error.to_string().contains(wanted), "{second:?}: {error}");
            assert!(held(&vms), "{second:?}: the handle is kept");
        }
    }
}
