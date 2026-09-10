//! Objective-C delegate implementations.
//!
//! This module provides delegate implementations for Virtualization.framework
//! callbacks using dynamically created Objective-C classes.

use objc2::ffi::{objc_allocateClassPair, objc_registerClassPair};
use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
use std::collections::HashMap;
use std::ffi::{CString, c_char, c_void};
use std::os::fd::{AsRawFd as _, FromRawFd as _, OwnedFd};
use std::sync::{Mutex, OnceLock};
use thiserror::Error;
use tokio::sync::mpsc;

/// Errors that can occur in delegate operations.
#[derive(Debug, Error)]
pub enum DelegateError {
    /// Failed to create the Objective-C delegate class.
    #[error("failed to create delegate class")]
    ClassCreationFailed,
    /// Failed to add instance variable to delegate class.
    #[error("failed to add ivar to delegate class")]
    IvarAddFailed,
    /// Failed to add method to delegate class.
    #[error("failed to add method to delegate class")]
    MethodAddFailed,
    /// Failed to create delegate instance.
    #[error("failed to create delegate instance")]
    InstanceCreationFailed,
    /// Delegate class not initialized.
    #[error("delegate class not initialized")]
    ClassNotInitialized,
}

// ============================================================================
// FFI Declarations
// ============================================================================

// SAFETY: ObjC runtime FFI declarations — these are well-known C functions with stable ABI.
unsafe extern "C" {
    fn class_addMethod(
        cls: *const AnyClass,
        sel: Sel,
        imp: *const c_void,
        types: *const c_char,
    ) -> Bool;
    fn class_addIvar(
        cls: *const AnyClass,
        name: *const c_char,
        size: usize,
        alignment: u8,
        types: *const c_char,
    ) -> Bool;
    fn object_getInstanceVariable(
        obj: *mut AnyObject,
        name: *const c_char,
        outValue: *mut *mut c_void,
    ) -> *mut c_void;
    fn object_setInstanceVariable(
        obj: *mut AnyObject,
        name: *const c_char,
        value: *mut c_void,
    ) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> Sel;
}

// ============================================================================
// Listener Registry
// ============================================================================

/// Handle type for listener callbacks.
pub type ListenerHandle = u64;

/// Connection info sent through the channel.
pub struct IncomingConnection {
    /// The duplicated file descriptor. Owned: an entry the consumer never
    /// takes (a refused send, a listener dropped with entries queued) closes
    /// it on drop instead of leaking the integer.
    pub fd: OwnedFd,
    /// Source port (from guest).
    pub source_port: u32,
    /// Destination port (host port we're listening on).
    pub destination_port: u32,
}

/// Entry in the listener registry.
struct ListenerEntry {
    /// Channel to send incoming connections (bounded: the depth the consumer
    /// passed to [`listener_channel`]).
    sender: mpsc::Sender<IncomingConnection>,
    /// Whether this listener has refused a connection for a full backlog
    /// before: the first refusal is logged loudly, the rest quietly.
    refused_before: bool,
}

/// Global registry mapping listener handles to channels.
static LISTENER_REGISTRY: OnceLock<Mutex<HashMap<ListenerHandle, ListenerEntry>>> = OnceLock::new();

/// Next handle to assign.
static NEXT_HANDLE: OnceLock<Mutex<ListenerHandle>> = OnceLock::new();

fn get_registry() -> &'static Mutex<HashMap<ListenerHandle, ListenerEntry>> {
    LISTENER_REGISTRY.get_or_init(|| Mutex::new(HashMap::new()))
}

fn get_next_handle() -> ListenerHandle {
    let mut handle = NEXT_HANDLE.get_or_init(|| Mutex::new(1)).lock().unwrap();
    let h = *handle;
    *handle += 1;
    h
}

/// The bounded accept channel one listener is served through: the sender is
/// what [`register_listener`] takes, the receiver is what the listener's
/// `accept()` drains. `backlog` (≥ 1) is how many guest connections the
/// listener holds between the framework's accept callback and the consumer's
/// `accept()` (proxenos: listener backpressure): the callback refuses a
/// connection beyond it (`shouldAcceptNewConnection` answers NO, the guest's
/// connect fails) instead of queueing it without bound while the consumer is
/// scheduled — the guest is the untrusted side of every listener, and each
/// queued entry holds a duplicated host descriptor. The consumer chooses the
/// depth PER PORT: proxenos passes a depth chosen from each port's own
/// daemon-side admission constant. This bounds PENDING callbacks only — the
/// transport queue and the consumer's queue admit independently, so the
/// depth neither guarantees equal admission nor a daemon-wide descriptor
/// budget.
pub fn listener_channel(
    backlog: usize,
) -> (
    mpsc::Sender<IncomingConnection>,
    mpsc::Receiver<IncomingConnection>,
) {
    mpsc::channel(backlog)
}

/// Registers a listener and returns a handle.
pub fn register_listener(sender: mpsc::Sender<IncomingConnection>) -> ListenerHandle {
    let handle = get_next_handle();
    let mut registry = get_registry().lock().unwrap();
    registry.insert(
        handle,
        ListenerEntry {
            sender,
            refused_before: false,
        },
    );
    handle
}

/// Unregisters a listener.
pub fn unregister_listener(handle: ListenerHandle) {
    let mut registry = get_registry().lock().unwrap();
    registry.remove(&handle);
}

/// Why the registry refused a connection; the callback answers NO for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// No listener is registered under the handle (the listener dropped; the
    /// framework's callback can race its teardown).
    Unregistered,
    /// The listener's backlog is full. `first` is set on the FIRST such
    /// refusal of this listener's life: that one is logged loudly, the rest
    /// quietly (a flooding guest must not flood the host's log).
    Full { first: bool },
    /// The listener's receiver is gone (its accept loop ended) but the
    /// registration has not been removed yet.
    Closed,
}

/// Hands `conn` to the registered listener's channel. `Err` refuses it: the
/// listener is gone, its receiver dropped, or its backlog is full — either
/// way `conn` is dropped here and its descriptor closed with it. Holds the
/// registry lock for the non-blocking `try_send` ONLY: nothing that can
/// block (a log sink included) runs under it — the framework invokes the
/// callback per guest connect, per VM, on its own queue, and a callback
/// stalled under the lock would stall every other VM's callbacks,
/// registrations and teardowns.
fn send_connection(handle: ListenerHandle, conn: IncomingConnection) -> Result<(), Refused> {
    let mut registry = get_registry().lock().unwrap();
    let Some(entry) = registry.get_mut(&handle) else {
        return Err(Refused::Unregistered);
    };
    match entry.sender.try_send(conn) {
        Ok(()) => Ok(()),
        Err(mpsc::error::TrySendError::Full(_)) => {
            let first = !entry.refused_before;
            entry.refused_before = true;
            Err(Refused::Full { first })
        }
        Err(mpsc::error::TrySendError::Closed(_)) => Err(Refused::Closed),
    }
}

/// The callback's whole decision once it owns the duplicated descriptor:
/// hand `conn` to its listener, log a refusal OUTSIDE the registry lock, and
/// answer whether the framework should accept the connection (`true` ⇒ YES).
/// Public so the consumer can pin the decision without a VM — above it the
/// ObjC callback body is the descriptor dup and two port reads.
pub fn admit_connection(handle: ListenerHandle, conn: IncomingConnection) -> bool {
    match send_connection(handle, conn) {
        Ok(()) => true,
        Err(Refused::Full { first: true }) => {
            tracing::warn!(
                "Listener handle {} backlog full; refusing the connection (later refusals \
                 on this listener log at debug)",
                handle
            );
            false
        }
        Err(refusal) => {
            tracing::debug!(
                "Listener handle {} refused a connection: {:?}",
                handle,
                refusal
            );
            false
        }
    }
}

/// Whether the listener registry's lock is held right now (`try_lock`
/// fails). A test probe: the proxenos pin asserts, from inside the refusal's
/// log event, that the diagnostics run with the registry unlocked.
pub fn listener_registry_is_locked() -> bool {
    get_registry().try_lock().is_err()
}

// ============================================================================
// VZVirtioSocketListenerDelegate Implementation
// ============================================================================

/// Wrapper for optional class pointer that implements Send + Sync.
struct ClassResult(Result<*const AnyClass, DelegateError>);

// SAFETY: The class is registered once and never modified.
// Objective-C classes are thread-safe for reading.
// The error variant contains no pointers.
unsafe impl Send for ClassResult {}
// SAFETY: See above — the class pointer is immutable after registration.
unsafe impl Sync for ClassResult {}

/// Class pointer for our delegate implementation.
static DELEGATE_CLASS: OnceLock<ClassResult> = OnceLock::new();

/// Name of the ivar storing the handle.
const HANDLE_IVAR: &[u8] = b"_listenerHandle\0";

/// Gets or creates the delegate class.
///
/// # Errors
///
/// Returns an error if the delegate class cannot be created.
pub fn get_delegate_class() -> Result<*const AnyClass, DelegateError> {
    // SAFETY: Class creation is done once via OnceLock; `create_delegate_class` is unsafe fn.
    let result = DELEGATE_CLASS.get_or_init(|| ClassResult(unsafe { create_delegate_class() }));
    // Clone the result since we can't move out of OnceLock
    match &result.0 {
        Ok(ptr) => Ok(*ptr),
        Err(e) => Err(match e {
            DelegateError::ClassCreationFailed => DelegateError::ClassCreationFailed,
            DelegateError::IvarAddFailed => DelegateError::IvarAddFailed,
            DelegateError::MethodAddFailed => DelegateError::MethodAddFailed,
            _ => DelegateError::ClassNotInitialized,
        }),
    }
}

/// Creates the `VZSocketListenerDelegate` Objective-C class dynamically.
unsafe fn create_delegate_class() -> Result<*const AnyClass, DelegateError> {
    // SAFETY: All ObjC runtime calls (objc_getClass, objc_allocateClassPair, class_addIvar,
    // class_addMethod, objc_registerClassPair) use valid class/selector names and are called
    // in the correct sequence. The resulting class is registered once and stored globally.
    unsafe {
        // Get NSObject as superclass
        let nsobj_name = CString::new("NSObject").unwrap();
        let superclass = objc2::ffi::objc_getClass(nsobj_name.as_ptr()) as *const AnyClass;

        // Create new class
        let class_name = CString::new("ArcBoxSocketListenerDelegate").unwrap();
        let new_class = objc_allocateClassPair(superclass, class_name.as_ptr(), 0);

        if new_class.is_null() {
            // Class might already exist (from previous run)
            let existing = objc2::ffi::objc_getClass(class_name.as_ptr()) as *const AnyClass;
            if !existing.is_null() {
                tracing::debug!("Delegate class already exists, reusing");
                return Ok(existing);
            }
            tracing::error!("Failed to create delegate class");
            return Err(DelegateError::ClassCreationFailed);
        }

        // Add instance variable to store handle
        let ivar_type = CString::new("Q").unwrap(); // Q = unsigned long long (u64)
        let added = class_addIvar(
            new_class,
            HANDLE_IVAR.as_ptr() as *const c_char,
            std::mem::size_of::<ListenerHandle>(),
            std::mem::align_of::<ListenerHandle>() as u8,
            ivar_type.as_ptr(),
        );
        if !added.as_bool() {
            tracing::error!("Failed to add handle ivar to delegate class");
            return Err(DelegateError::IvarAddFailed);
        }

        // Add the delegate method
        // selector: listener:shouldAcceptNewConnection:fromSocketDevice:
        let sel_name =
            CString::new("listener:shouldAcceptNewConnection:fromSocketDevice:").unwrap();
        let sel = sel_registerName(sel_name.as_ptr());

        // Method signature: BOOL method(id self, SEL _cmd, id listener, id connection, id device)
        // Encoding: B@:@@@ (return BOOL, self, _cmd, 3 object args)
        let method_types = CString::new("B@:@@@").unwrap();
        let added = class_addMethod(
            new_class,
            sel,
            should_accept_connection as *const c_void,
            method_types.as_ptr(),
        );
        if !added.as_bool() {
            tracing::error!("Failed to add delegate method");
            return Err(DelegateError::MethodAddFailed);
        }

        // Register the class
        objc_registerClassPair(new_class);

        tracing::debug!("Created delegate class: ArcBoxSocketListenerDelegate");

        Ok(new_class as *const AnyClass)
    }
}

/// The delegate method implementation.
///
/// Called when a guest connection comes in.
/// Signature: BOOL listener:shouldAcceptNewConnection:fromSocketDevice:
unsafe extern "C" fn should_accept_connection(
    this: *mut AnyObject,
    _cmd: Sel,
    _listener: *mut AnyObject,
    connection: *mut AnyObject,
    _device: *mut AnyObject,
) -> Bool {
    // SAFETY: ObjC delegate callback invoked by Virtualization.framework. `this` is a valid
    // delegate instance created by `create_delegate_instance`. `connection` is validated
    // non-null before use. `libc::dup` is safe to call on a valid fd.
    unsafe {
        tracing::debug!("should_accept_connection called");

        // Get the handle from instance variable
        let mut handle_ptr: *mut c_void = std::ptr::null_mut();
        object_getInstanceVariable(this, HANDLE_IVAR.as_ptr() as *const c_char, &mut handle_ptr);
        let handle = handle_ptr as ListenerHandle;

        if handle == 0 {
            tracing::error!("Delegate has no handle set");
            return Bool::NO;
        }

        // Extract connection info
        if connection.is_null() {
            tracing::error!("Connection is null");
            return Bool::NO;
        }

        // Get file descriptor - MUST dup() it!
        let original_fd: i32 = crate::msg_send_i32!(connection, fileDescriptor);
        let fd = libc::dup(original_fd);
        if fd < 0 {
            tracing::error!("Failed to dup fd: {}", std::io::Error::last_os_error());
            return Bool::NO;
        }
        // SAFETY: `fd` is the freshly dup()'d descriptor this callback owns
        // exclusively; nothing else closes it.
        let fd = OwnedFd::from_raw_fd(fd);

        // Get ports
        let src_port: u32 = {
            let sel = objc2::sel!(sourcePort);
            let func: unsafe extern "C" fn(*const AnyObject, Sel) -> u32 =
                std::mem::transmute(crate::ffi::runtime::objc_msgSend as *const c_void);
            func(connection as *const AnyObject, sel)
        };
        let dst_port: u32 = {
            let sel = objc2::sel!(destinationPort);
            let func: unsafe extern "C" fn(*const AnyObject, Sel) -> u32 =
                std::mem::transmute(crate::ffi::runtime::objc_msgSend as *const c_void);
            func(connection as *const AnyObject, sel)
        };

        tracing::debug!(
            "Incoming connection: fd={} (dup from {}), src_port={}, dst_port={}",
            fd.as_raw_fd(),
            original_fd,
            src_port,
            dst_port
        );

        // Send to channel
        let conn = IncomingConnection {
            fd,
            source_port: src_port,
            destination_port: dst_port,
        };

        // `admit_connection` is the rest of the decision (the pin's entry
        // point): a refusal (listener gone, its backlog full) dropped `conn`
        // and closed the duplicated descriptor with it; answer NO so the
        // framework refuses the guest's connect instead of admitting a
        // connection nothing will ever read.
        if admit_connection(handle, conn) {
            Bool::YES
        } else {
            Bool::NO
        }
    }
}

// ============================================================================
// Delegate Instance Creation
// ============================================================================

/// Creates a new delegate instance with the given handle.
///
/// # Errors
///
/// Returns an error if the delegate class cannot be created or if
/// instance allocation fails.
pub fn create_delegate_instance(handle: ListenerHandle) -> Result<*mut AnyObject, DelegateError> {
    // SAFETY: `cls` is a valid registered ObjC class from `get_delegate_class`. alloc/init
    // follow standard ObjC two-phase initialization. `object_setInstanceVariable` stores a
    // u64 handle value in the ivar added during class creation.
    unsafe {
        let cls = get_delegate_class()?;

        // Alloc and init
        let alloc_sel = objc2::sel!(alloc);
        let init_sel = objc2::sel!(init);

        let alloc_fn: unsafe extern "C" fn(*const AnyClass, Sel) -> *mut AnyObject =
            std::mem::transmute(crate::ffi::runtime::objc_msgSend as *const c_void);
        let instance = alloc_fn(cls, alloc_sel);

        let init_fn: unsafe extern "C" fn(*mut AnyObject, Sel) -> *mut AnyObject =
            std::mem::transmute(crate::ffi::runtime::objc_msgSend as *const c_void);
        let instance = init_fn(instance, init_sel);

        if instance.is_null() {
            tracing::error!("Failed to create delegate instance");
            return Err(DelegateError::InstanceCreationFailed);
        }

        // Set the handle ivar
        object_setInstanceVariable(
            instance,
            HANDLE_IVAR.as_ptr() as *const c_char,
            handle as *mut c_void,
        );

        tracing::debug!(
            "Created delegate instance {:?} with handle {}",
            instance,
            handle
        );

        Ok(instance)
    }
}
