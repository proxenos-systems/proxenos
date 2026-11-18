# owed/release-readiness/t13/41 — A panic on the delegate's path unwinds through Apple's frames

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: With proxd's stdout and stderr both failed (the operator's
> environment), a guest that fills the listener backlog can make a log line panic inside Apple's
> callback, and the daemon aborts. It needs the host precondition. The guard is about six lines
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-31 — the option-D port (#796, S2 commit 3), ruled by rr-avf-port-s1-2 C(a); number reserved by proxenos-cf

## The gap

`proxenos-avf` runs Rust inside two framework callbacks on the VM's queue: the socket listener delegate
(`listener:shouldAcceptNewConnection:fromSocketDevice:`, `listener.rs`) and each call's completion block
(`completion_block`, `vm.rs`). The delegate logs on the refusal path (`Sink::log_refusal`: a full backlog,
a closed channel, a failed `dup`). tracing's fmt layer writes those lines to stderr; when proxd's stdout
AND stderr have both failed, the layer's fallback `eprintln!` panics. A panic raised there unwinds through
Apple's frames (the queue's dispatch, the framework's delegate call), which is undefined behaviour for
a non-Rust frame; the process aborts at best.

A guest can reach the refusal path (connect past the backlog), but not the precondition: both standard
streams failing is the operator's environment (a closed pipe, a full disk behind a redirect), not the
guest's. The vendored `arcbox-vz` logged on the same path, so this is not a regression of the port.

## Bounds

- **Both stdout and stderr must fail** before any log line panics; a launchd-run proxd has both open to
  its log sink.
- **Every block on the queue runs under an `extern "C"` edge** (dispatch2's `function_wrapper`): the
  `sync_on` bodies of `new`, `state`, `can_stop`, `listen`, `drop` and the listener install, and the
  `exec_async` blocks (`start`, `read_state`, `StopHandle::drop`). A Rust panic in any of them is an abort
  at that edge, not a Rust-only unwind; the delegate and the completion block differ only in that Apple's
  frames CALL them (the unwind crosses framework code before the edge). `catch(AssertUnwindSafe(..))`
  wraps `stopWithCompletionHandler:` alone and catches an `NSException`, not a Rust panic (objc2's
  `exception::catch` lets a panic pass).
- **The refusal path is the one such body that logs,** so it is the one a guest can steer toward the
  failing stream; the others log nothing on their queue blocks.

## Candidate fixes (unverified)

- **`std::panic::catch_unwind` around the delegate body and the completion block's body** (~6 lines),
  turning a panic into a refusal (the delegate) or a `CompletionLost` (the block); the `sync_on` and
  `exec_async` bodies would take the same guard to turn their abort into `AvfError::Threw`. Proved by an
  injected-panic splice in the delegate observed through the live listener pins.
- **Make the log sink non-panicking** for the whole daemon (a `MakeWriter` that drops on error); wider,
  and the refusal path still deserves its own guard.
