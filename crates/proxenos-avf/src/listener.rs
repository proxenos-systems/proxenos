// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Host-side vsock listeners: a bounded channel of owned descriptors behind a
//! `VZVirtioSocketListenerDelegate`.

use crate::error::AvfError;
use crate::vm::{OnQueue, sync_on};
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{AllocAnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSObject, NSObjectProtocol};
use objc2_virtualization::{
    VZVirtioSocketConnection, VZVirtioSocketDevice, VZVirtioSocketListener,
    VZVirtioSocketListenerDelegate, VZVirtualMachine,
};
use std::os::fd::{BorrowedFd, OwnedFd, RawFd};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::mpsc::error::TrySendError;
use tokio::sync::{Semaphore, mpsc};

/// How many accepted connections a listener holds for its consumer before answering
/// the guest NO. Every pending one is a host descriptor, so the bound is explicit and
/// per port.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backlog(usize);

impl Backlog {
    /// A backlog of `depth` pending connections. A depth tokio's bounded channel cannot
    /// hold, zero or above its permit limit, is an error here and never its panic, which
    /// on the VM's queue would abort the daemon.
    pub fn new(depth: usize) -> Result<Self, AvfError> {
        if depth == 0 || depth > Semaphore::MAX_PERMITS {
            return Err(AvfError::InvalidBacklog { depth });
        }
        Ok(Self(depth))
    }
}

/// The delegate's half of a listener's channel: where admitted descriptors go, and
/// which refusal reasons this listener has already said loudly.
pub(crate) struct Sink {
    tx: mpsc::Sender<OwnedFd>,
    port: u32,
    backlog_full_warned: AtomicBool,
    connection_closed_warned: AtomicBool,
}

/// Why the delegate refused a connection; what its diagnostic says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// The channel holds its depth already.
    BacklogFull,
    /// The framework reported the connection closed (-1).
    ConnectionClosed,
    /// `dup` failed: the process is out of descriptors (`EMFILE`), the fault
    /// `future/0323` ends in.
    DupFailed,
}

/// The level a refusal's diagnostic is written at, given whether this reason has
/// already warned on this listener. The framework runs the delegate per guest connect, so
/// a WARN per refusal would let a flooding guest flood the host's log: the first per reason
/// is WARN, the rest debug, per listener. A failed `dup` is the operator's fault to see and
/// is ERROR every time, as the vendor's callback logged it; no refusal budget can quiet it.
/// Pure, so the table pins it without a subscriber (`refusal_level_table`).
pub(crate) fn refusal_level(refusal: Refusal, warned_before: bool) -> tracing::Level {
    match (refusal, warned_before) {
        (Refusal::DupFailed, _) => tracing::Level::ERROR,
        (_, false) => tracing::Level::WARN,
        (_, true) => tracing::Level::DEBUG,
    }
}

impl Sink {
    pub(crate) fn channel(port: u32, backlog: Backlog) -> (Self, mpsc::Receiver<OwnedFd>) {
        let (tx, rx) = mpsc::channel(backlog.0);
        (
            Self {
                tx,
                port,
                backlog_full_warned: AtomicBool::new(false),
                connection_closed_warned: AtomicBool::new(false),
            },
            rx,
        )
    }

    /// Spends this listener's once-per-reason WARN budget for `refusal` and says whether it
    /// was already spent. Each reason has its own flag, so one cannot quiet another; a failed
    /// `dup` has no budget to spend (it never quiets), so it always reads unspent. Pinned by
    /// `a_refusal_warns_once_per_listener` and `a_descriptor_failure_is_error_every_time`.
    pub(crate) fn warned_before(&self, refusal: Refusal) -> bool {
        match refusal {
            Refusal::BacklogFull => self.backlog_full_warned.swap(true, Ordering::Relaxed),
            Refusal::ConnectionClosed => {
                self.connection_closed_warned.swap(true, Ordering::Relaxed)
            }
            Refusal::DupFailed => false,
        }
    }

    /// The emit for a refusal: the level is [`refusal_level`]'s decision over
    /// [`Sink::warned_before`]'s budget, both pinned; the emit itself is not (rule (A) of
    /// `rr-process-4`: a pin that watched it would need tracing's process-wide callsite
    /// cache). Three macro calls because tracing's level is a constant per callsite.
    fn log_refusal(&self, refusal: Refusal, detail: &str) {
        let level = refusal_level(refusal, self.warned_before(refusal));
        let message = "vsock listener refused a connection (a reason that warned on this \
                       listener logs its later refusals at debug; a failed dup is ERROR every time)";
        if level == tracing::Level::ERROR {
            tracing::error!(port = self.port, reason = ?refusal, detail, message);
        } else if level == tracing::Level::WARN {
            tracing::warn!(port = self.port, reason = ?refusal, detail, message);
        } else {
            tracing::debug!(port = self.port, reason = ?refusal, detail, message);
        }
    }
}

/// The delegate's answer to the framework.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admit {
    /// Queued for the consumer; answer YES.
    Yes,
    /// Not queued, descriptor closed; answer NO (the guest sees `ECONNRESET`).
    Refused,
}

/// The delegate's whole decision once it owns a duplicated descriptor, free of any VM
/// so the pins can drive it. `try_send` never waits: the delegate runs on the VM's
/// queue and must answer fast. A refused descriptor is carried back in the error and
/// closes when that drops.
pub(crate) fn admit(sink: &Sink, fd: OwnedFd) -> Admit {
    match sink.tx.try_send(fd) {
        Ok(()) => Admit::Yes,
        Err(TrySendError::Full(_)) => {
            sink.log_refusal(Refusal::BacklogFull, "backlog full");
            Admit::Refused
        }
        // The receiver only drops in `Listener`'s own drop, after the framework has lost
        // the listener, so this is a race at teardown and not worth a WARN.
        Err(TrySendError::Closed(_)) => {
            tracing::debug!(port = sink.port, "vsock listener refused: receiver dropped");
            Admit::Refused
        }
    }
}

/// The delegate's answer for a connection's raw descriptor. -1 "indicates a closed connection"
/// (`VZVirtioSocketConnection.h`). Whether a guest can cause that by closing at once is not
/// measured, so it logs once per listener at WARN and not at debug, on a budget of its own.
///
/// The connection owns `raw` and closes it when destroyed. The header asks an implementation to
/// keep the connection object to use its descriptor; this takes a duplicate of it instead, so the
/// object can go and the socket stays open through the duplicate, whose single close is the
/// `OwnedFd`'s.
///
/// # Safety
///
/// `raw` is negative or a descriptor open for the length of this call.
pub(crate) unsafe fn admit_raw(sink: &Sink, raw: RawFd) -> Admit {
    if raw < 0 {
        sink.log_refusal(
            Refusal::ConnectionClosed,
            "the connection is already closed",
        );
        return Admit::Refused;
    }
    // SAFETY: the function's contract, and every negative value is excluded above; the borrow
    // ends in this expression.
    admit_dup(
        sink,
        unsafe { BorrowedFd::borrow_raw(raw) }.try_clone_to_owned(),
    )
}

/// The result of duplicating a connection's descriptor. Duplicating a live descriptor fails with
/// `EMFILE` (`fcntl(2)`: the process's descriptor limit): the process is out of descriptors and
/// guest connects are refused while that lasts, the fault an operator must see, so it is ERROR
/// every time ([`refusal_level`]), and no refusal budget can quiet it.
pub(crate) fn admit_dup(sink: &Sink, dup: std::io::Result<OwnedFd>) -> Admit {
    match dup {
        Ok(owned) => admit(sink, owned),
        Err(e) => {
            sink.log_refusal(Refusal::DupFailed, &format!("dup: {e}"));
            Admit::Refused
        }
    }
}

define_class!(
    // SAFETY: `NSObject` has no subclassing requirements, the class implements no `Drop`
    // that touches the framework, and the name is unique to this crate.
    #[unsafe(super(NSObject))]
    #[name = "ProxenosAvfVsockListenerDelegate"]
    #[ivars = Sink]
    struct ListenerDelegate;

    // SAFETY: `NSObjectProtocol` has no requirements beyond `NSObject`, the superclass.
    unsafe impl NSObjectProtocol for ListenerDelegate {}

    // SAFETY: the one method below has the protocol's selector and the types the generated
    // binding declares for it (`listener_shouldAcceptNewConnection_fromSocketDevice`).
    unsafe impl VZVirtioSocketListenerDelegate for ListenerDelegate {
        /// The framework calls this on the VM's queue for every guest connect.
        #[unsafe(method(listener:shouldAcceptNewConnection:fromSocketDevice:))]
        fn should_accept(
            &self,
            _listener: &VZVirtioSocketListener,
            connection: &VZVirtioSocketConnection,
            _device: &VZVirtioSocketDevice,
        ) -> bool {
            // SAFETY: `connection` is live for this call, on the queue the framework calls
            // delegates on, and it owns the descriptor it reports until it is destroyed.
            unsafe { admit_raw(self.ivars(), connection.fileDescriptor()) == Admit::Yes }
        }
    }
);

impl ListenerDelegate {
    fn new(sink: Sink) -> Retained<Self> {
        let this = Self::alloc().set_ivars(sink);
        // SAFETY: `init` is `NSObject`'s designated initializer, on a fresh allocation
        // whose ivars are set.
        unsafe { msg_send![super(this), init] }
    }
}

/// The framework objects a listener keeps alive. `delegate` is the only strong reference to
/// the delegate: `VZVirtioSocketListener.delegate` is `weak`. `vm` keeps the VM behind
/// `device` alive for the removal in `drop`, because a listener's drop can run after the
/// `Vm`'s (the consumer aborts its accept loop, and waits for the loop's end at most for a
/// bounded time). The listener therefore holds back the VM's release, and with it the
/// console's EOF, until it is dropped too.
struct Handles {
    vm: Retained<VZVirtualMachine>,
    device: Retained<VZVirtioSocketDevice>,
    listener: Retained<VZVirtioSocketListener>,
    delegate: Retained<ListenerDelegate>,
}

/// Creates the channel and the delegate and registers a listener on `port`.
///
/// # Safety
///
/// The caller is running on `queue`, which is `vm`'s queue, and `vm` is live.
pub(crate) unsafe fn install(
    vm: &OnQueue<Retained<VZVirtualMachine>>,
    port: u32,
    backlog: Backlog,
    queue: &DispatchRetained<DispatchQueue>,
) -> Result<Listener, AvfError> {
    // SAFETY: the function's contract: on `vm`'s queue.
    let vm = unsafe { vm.get() };
    // SAFETY: as above, with `vm` live.
    let devices = unsafe { vm.socketDevices() };
    let device = devices
        .firstObject()
        .and_then(|first| first.downcast::<VZVirtioSocketDevice>().ok())
        .ok_or(AvfError::NoSocketDevice)?;

    let (sink, rx) = Sink::channel(port, backlog);
    let delegate = ListenerDelegate::new(sink);
    // SAFETY: the function's contract. The delegate is a live object implementing the
    // protocol, and `Handles` keeps the strong reference the weak property needs.
    let listener = unsafe {
        let listener = VZVirtioSocketListener::new();
        listener.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        device.setSocketListener_forPort(&listener, port);
        listener
    };

    Ok(Listener {
        port,
        rx,
        handles: Some(OnQueue::new(Handles {
            vm: vm.clone(),
            device,
            listener,
            delegate,
        })),
        queue: queue.clone(),
    })
}

/// A host-side listener on one port of one VM.
pub struct Listener {
    port: u32,
    rx: mpsc::Receiver<OwnedFd>,
    /// `None` only inside `drop`, after the handles moved onto the queue.
    handles: Option<OnQueue<Handles>>,
    queue: DispatchRetained<DispatchQueue>,
}

impl Listener {
    /// The next admitted connection's descriptor. Cancel-safe: an accepted descriptor
    /// waits in the channel. The delegate holds the channel's sender for as long as this
    /// `Listener` lives, so [`AvfError::ListenerClosed`] is the type's totality and not
    /// an expected exit: a stopped VM's listener stays pending until it is dropped.
    pub async fn accept(&mut self) -> Result<OwnedFd, AvfError> {
        self.rx.recv().await.ok_or(AvfError::ListenerClosed)
    }
}

impl Drop for Listener {
    /// Removes the listener and releases its objects on the queue, so no delegate call
    /// can run after this returns; the channel's receiver then drops with `self`, which
    /// closes every descriptor still queued.
    fn drop(&mut self) {
        let port = self.port;
        let Some(handles) = self.handles.take() else {
            return;
        };
        sync_on(&self.queue, move || {
            // SAFETY: on the VM's queue, and the handles are released right here.
            let Handles {
                vm,
                device,
                listener,
                delegate,
            } = unsafe { handles.into_inner() };
            // SAFETY: on the VM's queue, on the device retained since `install`, whose VM
            // `vm` still holds; the header says this does nothing if the port has no listener.
            unsafe { device.removeSocketListenerForPort(port) };
            drop(listener);
            drop(delegate);
            drop(device);
            drop(vm);
        });
    }
}
