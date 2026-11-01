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
use std::os::fd::{BorrowedFd, OwnedFd};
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
/// whether this listener has already said loudly that it refuses.
pub(crate) struct Sink {
    tx: mpsc::Sender<OwnedFd>,
    port: u32,
    refusal_warned: AtomicBool,
}

impl Sink {
    pub(crate) fn channel(port: u32, backlog: Backlog) -> (Self, mpsc::Receiver<OwnedFd>) {
        let (tx, rx) = mpsc::channel(backlog.0);
        (
            Self {
                tx,
                port,
                refusal_warned: AtomicBool::new(false),
            },
            rx,
        )
    }

    /// One refusal's diagnostic. The framework runs the delegate per guest connect, so a
    /// WARN per refusal would let a flooding guest flood the host's log: the first
    /// is WARN, the rest debug, per listener.
    fn log_refusal(&self, why: &str) {
        if self.refusal_warned.swap(true, Ordering::Relaxed) {
            tracing::debug!(
                port = self.port,
                "vsock listener refused a connection: {why}"
            );
        } else {
            tracing::warn!(
                port = self.port,
                "vsock listener refusing a connection: {why} (later refusals on this listener \
                 log at debug)"
            );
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
            sink.log_refusal("backlog full");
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
            self.should_accept_connection(connection)
        }
    }
);

impl ListenerDelegate {
    /// The delegate's body, outside `define_class!`, which rewrites the method's own
    /// `bool` returns.
    fn should_accept_connection(&self, connection: &VZVirtioSocketConnection) -> bool {
        // SAFETY: `connection` is live for this call, on the queue the framework
        // calls delegates on.
        let raw = unsafe { connection.fileDescriptor() };
        if raw < 0 {
            self.ivars().log_refusal("the connection has no descriptor");
            return false;
        }
        // The connection owns `raw` and closes it when destroyed. The header asks an
        // implementation to keep the connection object to use its descriptor; this
        // takes a duplicate of it instead, so the object can go and the socket stays
        // open through the duplicate, whose single close is the `OwnedFd`'s.
        // SAFETY: `raw` is open for the borrow: `connection` is live until this
        // method returns, and the borrow ends in the next expression.
        let owned = match unsafe { BorrowedFd::borrow_raw(raw) }.try_clone_to_owned() {
            Ok(owned) => owned,
            Err(e) => {
                self.ivars().log_refusal(&format!("dup: {e}"));
                return false;
            }
        };
        admit(self.ivars(), owned) == Admit::Yes
    }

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
/// `Vm`'s (the consumer's accept loop is aborted, not joined). The listener therefore holds
/// back the VM's release, and with it the console's EOF, until it is dropped too.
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
