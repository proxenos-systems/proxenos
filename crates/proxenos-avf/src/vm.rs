// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One virtual machine and the serial queue every call on it runs on.

use crate::config::{ConsoleOutput, VmSpec, build_configuration, describe};
use crate::error::AvfError;
use crate::listener::{self, Backlog, Listener};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2::exception::catch;
use objc2::rc::{Retained, autoreleasepool};
use objc2::{AllocAnyThread, Message};
use objc2_foundation::NSError;
use objc2_virtualization::{
    VZVirtualMachine, VZVirtualMachineConfiguration, VZVirtualMachineState,
};
use std::cell::Cell;
use std::future::Future;
use std::panic::AssertUnwindSafe;
use tokio::sync::oneshot;

/// A value only ever touched on one VM's serial dispatch queue.
///
/// The wrapper is what lets `!Send` Objective-C handles sit in `Send + Sync` Rust
/// types: the bound it asserts is discharged at each [`OnQueue::get`] and
/// [`OnQueue::into_inner`], which are `unsafe` so that every access states it is on
/// the queue.
pub(crate) struct OnQueue<T>(T);

// SAFETY: code reaches the value only through `get`/`into_inner`, whose callers promise to
// be on the owning VM's serial queue, which is the synchronization the framework requires
// of its callers. Drop glue also reaches it, with no `unsafe`: so each wrapper is consumed
// by `into_inner` on the queue, or is a `retained` clone moved into a block that runs
// there, and none is dropped elsewhere. Moving the wrapper between threads touches no
// Objective-C state.
unsafe impl<T> Send for OnQueue<T> {}
// SAFETY: as above; a shared reference gives nothing without the `unsafe` accessor.
unsafe impl<T> Sync for OnQueue<T> {}

impl<T> OnQueue<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(value)
    }

    /// # Safety
    ///
    /// The caller is running on the owning VM's serial queue.
    pub(crate) unsafe fn get(&self) -> &T {
        &self.0
    }

    /// # Safety
    ///
    /// The caller is running on the owning VM's serial queue, and the value does not
    /// leave it.
    pub(crate) unsafe fn into_inner(self) -> T {
        self.0
    }
}

impl<T: Message> OnQueue<Retained<T>> {
    /// Another strong reference, for a block that must own one. Safe off the queue: this
    /// only retains, the retain count is atomic, and the framework's queue rule covers its
    /// properties and methods, none of which this calls.
    pub(crate) fn retained(&self) -> Self {
        Self(self.0.clone())
    }
}

/// Runs `work` on `queue` and returns its result, blocking the calling thread for the
/// round trip. The pool drains whatever the framework autoreleased before the block ends:
/// `dispatch_sync` runs its block on the calling thread when it can, and a tokio worker has
/// no pool of its own that drains. Defensive: no pin sees it, because removing it leaves
/// the failed-build pin green (and a real VM's teardown is the live leak pin's to measure).
pub(crate) fn sync_on<R: Send>(queue: &DispatchQueue, work: impl FnOnce() -> R + Send) -> R {
    let mut out = None;
    queue.exec_sync(|| out = Some(autoreleasepool(|_| work())));
    out.expect("dispatch_sync returns only after its block ran")
}

/// `VZVirtualMachineState`. The framework's enum is open, and a raw value this crate
/// does not know reads as [`VmState::Error`]: an unknown state is never mistaken for a
/// healthy one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VmState {
    /// Stopped: never started, or stopped.
    Stopped,
    /// Running.
    Running,
    /// Paused.
    Paused,
    /// Failed, or a state this crate does not know.
    Error,
    /// Starting.
    Starting,
    /// Pausing.
    Pausing,
    /// Resuming.
    Resuming,
    /// Stopping.
    Stopping,
    /// Saving state.
    Saving,
    /// Restoring state.
    Restoring,
}

impl VmState {
    pub(crate) fn from_raw(raw: isize) -> Self {
        match raw {
            0 => Self::Stopped,
            1 => Self::Running,
            2 => Self::Paused,
            4 => Self::Starting,
            5 => Self::Pausing,
            6 => Self::Resuming,
            7 => Self::Stopping,
            8 => Self::Saving,
            9 => Self::Restoring,
            _ => Self::Error,
        }
    }
}

/// The queue's label, without the NUL that `DispatchQueue::new` panics on: a sandbox
/// label reaches here, and no label may take the daemon down.
pub(crate) fn queue_label(label: &str) -> String {
    format!("systems.proxenos.avf.{}", label.replace('\0', ""))
}

/// A stop's outcome once its handler has answered. A failed answer on a VM that reads
/// `Stopped` is still a stopped VM: the header says a guest that stops first makes the
/// handler fail, and `destroy` must not call that unconfirmed. `state` is read only on a
/// failure, so a clean stop costs no extra queue round trip.
pub(crate) async fn settled<F: Future<Output = VmState>>(
    answered: Result<(), AvfError>,
    state: impl FnOnce() -> F,
) -> Result<(), AvfError> {
    let Err(error) = answered else {
        return Ok(());
    };
    if state().await == VmState::Stopped {
        Ok(())
    } else {
        Err(error)
    }
}

/// A stop the framework has been handed: the block of [`Vm::request_stop`] ran. Dropping it
/// abandons only the wait; the stop is the framework's. It owns a strong reference to its own VM,
/// so the state it settles on can only be that VM's. It therefore holds back the VM's release, and
/// with it the console's EOF, until it is settled or dropped, as a `Listener` does.
///
/// The order of the drops decides which one is synchronous: `Vm`'s drop waits for its release
/// block, this handle's does not, so settle or drop the handle BEFORE the `Vm` and the `Vm`'s drop
/// is the last release; a handle outliving its `Vm` releases on the queue asynchronously, and
/// nothing a caller can await marks that moment. The console's EOF follows the framework's own
/// teardown either way (`ConsoleOutput`), so a caller that needs it observed polls to a bound.
#[must_use = "a dispatched stop's outcome is only known through `settled`"]
pub struct StopHandle {
    answer: oneshot::Receiver<Result<(), AvfError>>,
    /// `None` once it has moved onto the queue, by `read_state` or by `drop`.
    vm: Option<OnQueue<Retained<VZVirtualMachine>>>,
    queue: DispatchRetained<DispatchQueue>,
}

impl StopHandle {
    /// Waits for this stop's completion handler. `Ok` means the VM is stopped, the guest
    /// having possibly got there first. Nothing here blocks a thread, so a caller's timeout
    /// around it can fire on a hung queue; such a timeout is
    /// [`AvfError::HandlerTimedOut`].
    pub async fn settled(mut self) -> Result<(), AvfError> {
        let answered = (&mut self.answer)
            .await
            .unwrap_or(Err(AvfError::CompletionLost));
        settled(answered, || self.read_state()).await
    }

    /// The state, read on the queue without blocking the caller, for a wait a timeout must be
    /// able to interrupt. The VM reference goes with the block and is released on the queue. An
    /// answer the queue can no longer give reads as `Error`.
    async fn read_state(&mut self) -> VmState {
        let vm = self
            .vm
            .take()
            .expect("only `settled` reads the state, once, and `drop` runs after it");
        let (reply, answer) = oneshot::channel();
        self.queue.exec_async(move || {
            // SAFETY: on the VM's queue, on the strong reference this block owns, which is
            // released on the queue when the block ends.
            let VZVirtualMachineState(raw) = unsafe { vm.get().state() };
            // A dropped receiver is a caller that timed out.
            let _ = reply.send(raw);
        });
        answer.await.map_or(VmState::Error, VmState::from_raw)
    }
}

impl Drop for StopHandle {
    /// Releases the VM reference on its queue without waiting: a caller abandoning a wait on a
    /// hung queue must not block on that queue here.
    fn drop(&mut self) {
        if let Some(vm) = self.vm.take() {
            self.queue.exec_async(move || {
                // SAFETY: on the VM's queue, and the value is released right here.
                drop(unsafe { vm.into_inner() });
            });
        }
    }
}

/// A completion block that owns this one call's sender and answers it once.
///
/// The framework copies the block and calls it on the VM's queue. If it never calls
/// it and releases the copy, the sender drops with it and the caller reads
/// [`AvfError::CompletionLost`]. The block holds no reference to the VM, so a
/// completion can never be what releases the last `Vm` on its own queue.
fn completion_block(reply: oneshot::Sender<Result<(), AvfError>>) -> RcBlock<dyn Fn(*mut NSError)> {
    let reply = Cell::new(Some(reply));
    RcBlock::new(move |err: *mut NSError| {
        let Some(reply) = reply.take() else {
            return;
        };
        let result = if err.is_null() {
            Ok(())
        } else {
            // SAFETY: a non-null `err` is the live NSError the framework passes to
            // its handler, valid for this call; it is read and not kept. The pool
            // drains what the description's getters autorelease.
            let detail = autoreleasepool(|_| describe(unsafe { &*err }));
            Err(AvfError::Framework { detail })
        };
        // A dropped receiver is a caller that timed out; the start or stop it asked
        // for still completed, and the block has nothing more to do.
        let _ = reply.send(result);
    })
}

/// One virtual machine and its serial queue. Every method may be called from any thread except
/// the VM's own queue (a delegate callback or a completion block); each runs its framework calls
/// on the queue.
///
/// `state`, `can_stop`, `request_stop`, `listen` and `drop` block the calling thread
/// for one queue round trip (`dispatch_sync`). A stuck queue therefore stalls the caller,
/// which on a tokio worker is that worker. Nothing inside this crate calls them from the
/// queue itself, and no block submitted to the queue holds a `Vm`, so a `Vm` cannot be
/// released from its own queue, which would deadlock.
pub struct Vm {
    /// `None` only inside `drop`, after the handle moved onto the queue.
    vm: Option<OnQueue<Retained<VZVirtualMachine>>>,
    /// Holds the configuration for the VM's life. `initWithConfiguration:queue:` copies
    /// it, and the copy keeps the console's file handles; both are released together in
    /// [`Vm`]'s `Drop`.
    config: Option<OnQueue<Retained<VZVirtualMachineConfiguration>>>,
    queue: DispatchRetained<DispatchQueue>,
}

impl Vm {
    fn handle(&self) -> &OnQueue<Retained<VZVirtualMachine>> {
        self.vm.as_ref().expect("only `drop` takes the handle")
    }

    /// Builds and validates the configuration and creates the VM on a fresh serial
    /// queue. The VM does not start. On an error every object and descriptor built so
    /// far is already released.
    pub fn new(spec: VmSpec<'_>) -> Result<(Self, ConsoleOutput), AvfError> {
        let queue = DispatchQueue::new(&queue_label(spec.label), DispatchQueueAttr::SERIAL);
        let (vm, config, console) = sync_on(&queue, || {
            let (config, console) = build_configuration(&spec)?;
            // SAFETY: on the queue the VM is created for, which is serial
            // (`DispatchQueueAttr::SERIAL` above; the header calls a concurrent one
            // undefined), with a configuration that just passed `validateWithError:`.
            let vm = unsafe {
                VZVirtualMachine::initWithConfiguration_queue(
                    VZVirtualMachine::alloc(),
                    &config,
                    &queue,
                )
            };
            Ok::<_, AvfError>((OnQueue::new(vm), OnQueue::new(config), console))
        })?;
        Ok((
            Self {
                vm: Some(vm),
                config: Some(config),
                queue,
            },
            console,
        ))
    }

    /// The VM's state, read on the queue.
    #[must_use]
    pub fn state(&self) -> VmState {
        VmState::from_raw(sync_on(&self.queue, || {
            // SAFETY: on the VM's queue; `self` keeps the VM alive across this synchronous
            // block.
            let VZVirtualMachineState(raw) = unsafe { self.handle().get().state() };
            raw
        }))
    }

    /// Whether the VM can be stopped, read on the queue. A later [`Vm::request_stop`] decides
    /// for itself; this does not reserve anything.
    #[must_use]
    pub fn can_stop(&self) -> bool {
        // SAFETY: on the VM's queue; `self` keeps the VM alive across this synchronous
        // block.
        sync_on(&self.queue, || unsafe { self.handle().get().canStop() })
    }

    /// Starts the VM and waits for this call's completion handler. Dropping the
    /// future does not cancel the start: the block is already the framework's.
    pub async fn start(&self) -> Result<(), AvfError> {
        let (reply, answer) = oneshot::channel();
        let vm = self.handle().retained();
        self.queue.exec_async(move || {
            autoreleasepool(|_| {
                let block = completion_block(reply);
                // SAFETY: on the VM's queue, on the strong reference this block owns, so
                // the VM outlives the call whatever happened to the `Vm`; the framework
                // copies the block.
                unsafe { vm.get().startWithCompletionHandler(&block) };
            });
        });
        answer.await.map_err(|_| AvfError::CompletionLost)?
    }

    /// Dispatches a stop from any thread but the VM's own queue and returns once the queue block
    /// has run. The
    /// `canStop` guard and `stopWithCompletionHandler:` run in ONE block, so the guard cannot
    /// go stale before the call and a worker thread never touches the framework off-queue.
    /// An `Ok` means the stop was sent, which is why this is apart from the wait: on a hung
    /// queue it does not return, so a caller running it on a blocking thread can time out and
    /// know only that the block was not seen to return ([`AvfError::DispatchTimedOut`]). It
    /// may have run or may still run, so keep the join handle. A VM already past stopping
    /// answers `Refused`, because `canStop` is false.
    pub fn request_stop(&self) -> Result<StopHandle, AvfError> {
        let (reply, answer) = oneshot::channel();
        sync_on(&self.queue, || {
            // SAFETY: on the VM's queue; `self` keeps the VM alive across this synchronous
            // block. The framework copies the block.
            unsafe {
                let vm = self.handle().get();
                if !vm.canStop() {
                    let VZVirtualMachineState(raw) = vm.state();
                    return Err(AvfError::Refused {
                        state: VmState::from_raw(raw),
                    });
                }
                let block = completion_block(reply);
                catch(AssertUnwindSafe(|| vm.stopWithCompletionHandler(&block))).map_err(
                    |exception| AvfError::Threw {
                        detail: exception
                            .map_or_else(|| "a nil exception".to_string(), |e| e.to_string()),
                    },
                )
            }
        })?;
        Ok(StopHandle {
            answer,
            vm: Some(self.handle().retained()),
            queue: self.queue.clone(),
        })
    }

    /// Installs a host-side vsock listener on `port`, on the queue. Dropping the
    /// [`Listener`] removes it and closes what it queued. Install one per port: the
    /// framework silently replaces a port's listener, and dropping the replaced one would
    /// then remove its replacement.
    pub fn listen(&self, port: u32, backlog: Backlog) -> Result<Listener, AvfError> {
        // SAFETY: on the VM's queue; `self` keeps the VM alive across this synchronous block.
        sync_on(&self.queue, || unsafe {
            listener::install(self.handle(), port, backlog, &self.queue)
        })
    }
}

impl Drop for Vm {
    /// Releases the framework objects on their queue, behind every block submitted
    /// before this one (a serial queue is FIFO). That closes the console's guest-facing ends
    /// once no `Listener` or `StopHandle` of this VM still holds a reference: this drop returns
    /// after its own release, which is the last one only if theirs were submitted first.
    fn drop(&mut self) {
        let vm = self.vm.take();
        let config = self.config.take();
        sync_on(&self.queue, move || {
            if let Some(vm) = vm {
                // SAFETY: on the VM's queue, and the value is released right here.
                drop(unsafe { vm.into_inner() });
            }
            if let Some(config) = config {
                // SAFETY: as above.
                drop(unsafe { config.into_inner() });
            }
        });
    }
}
