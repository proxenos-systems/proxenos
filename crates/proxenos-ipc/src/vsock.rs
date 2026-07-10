// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Async wrappers around the sync `vsock` crate.
//!
//! The upstream `vsock` crate (0.5.x) is sync-only and supports
//! both Linux and macOS via cfg-conditional internals. The
//! `tokio-vsock` crate offers an async API but is gated to
//! `target_os = "linux"`, so we can't use it for the macOS
//! daemon's listener.
//!
//! This module wraps `VsockListener` and `VsockStream` with
//! `tokio::io::unix::AsyncFd` to provide tokio-async accept and
//! AsyncRead/AsyncWrite. The pattern mirrors what `tokio-vsock`
//! does internally (try_io against poll_read_ready /
//! poll_write_ready loops) but cross-platform.
//!
//! Used by [`crate::listener::Listener::bind_vsock`] and
//! [`crate::connection::Connection::connect_vsock`]. Internal
//! to the crate; callers see `Connection` / `Listener`.

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use tokio::io::unix::AsyncFd;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use vsock::{VsockAddr, VsockListener, VsockStream};

/// Async wrapper around `vsock::VsockListener`. Handles tokio
/// readiness on the listening socket; the actual `accept(2)` is
/// invoked through `try_io` so the kernel does the work.
pub(crate) struct AsyncVsockListener {
    inner: AsyncFd<VsockListener>,
}

impl AsyncVsockListener {
    /// Bind to (cid, port). Sets the listening socket nonblocking
    /// before handing it to AsyncFd.
    pub fn bind(cid: u32, port: u32) -> io::Result<Self> {
        let listener = VsockListener::bind_with_cid_port(cid, port)?;
        set_nonblocking(listener.as_raw_fd())?;
        Ok(Self {
            inner: AsyncFd::new(listener)?,
        })
    }

    /// Accept one verified connection. The returned stream is
    /// nonblocking; the returned address carries the peer CID +
    /// port for attribution lookups.
    pub async fn accept(&self) -> io::Result<(AsyncVsockStream, VsockAddr)> {
        loop {
            let mut guard = self.inner.readable().await?;
            match guard.try_io(|inner| inner.get_ref().accept()) {
                Ok(Ok((stream, addr))) => {
                    set_nonblocking(stream.as_raw_fd())?;
                    return Ok((
                        AsyncVsockStream {
                            inner: AsyncFd::new(stream)?,
                        },
                        addr,
                    ));
                }
                Ok(Err(e)) => return Err(e),
                Err(_would_block) => continue,
            }
        }
    }
}

/// Async wrapper around `vsock::VsockStream`. Implements
/// `AsyncRead + AsyncWrite + Unpin + Send`, so it can drop straight
/// into a [`crate::connection::Connection`] — or, on the macOS AVF
/// egress path (v1.0/3.5), feed a tokio `copy_bidirectional` tunnel
/// directly after [`Self::from_owned_raw_fd`] adopts a host vsock fd.
pub struct AsyncVsockStream {
    inner: AsyncFd<VsockStream>,
}

impl AsyncVsockStream {
    /// Connect to a vsock peer at (cid, port). The connect
    /// syscall is sync; this method runs it on the calling tokio
    /// task. v1 acceptable — connect setup is fast and only the
    /// test path uses it.
    pub fn connect(cid: u32, port: u32) -> io::Result<Self> {
        let stream = VsockStream::connect_with_cid_port(cid, port)?;
        set_nonblocking(stream.as_raw_fd())?;
        Ok(Self {
            inner: AsyncFd::new(stream)?,
        })
    }

    /// Adopt an already-open vsock file descriptor (e.g., one
    /// produced by `arcbox-vz`'s `VirtioSocketConnection`'s
    /// `into_raw_fd`). Takes ownership: the underlying socket is
    /// closed when the returned stream is dropped.
    ///
    /// # Safety
    ///
    /// The caller MUST guarantee that `fd` is a valid, owned vsock
    /// stream socket and that no other code holds a reference to
    /// it. Violating either condition leaks fds or causes
    /// double-close on drop.
    pub unsafe fn from_owned_raw_fd(fd: std::os::fd::RawFd) -> io::Result<Self> {
        use std::os::unix::io::FromRawFd;
        // SAFETY: caller guarantees `fd` is a valid, owned vsock fd
        // (see method's safety doc).
        let stream = unsafe { VsockStream::from_raw_fd(fd) };
        set_nonblocking(stream.as_raw_fd())?;
        Ok(Self {
            inner: AsyncFd::new(stream)?,
        })
    }
}

impl AsyncRead for AsyncVsockStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        // SAFETY: tokio's ReadBuf API guarantees `unfilled_mut()`
        // returns a slice we can write to; mirror tokio-vsock's
        // pattern (lines 192-213 of tokio-vsock-0.7.2/src/stream.rs).
        let unfilled =
            unsafe { &mut *(buf.unfilled_mut() as *mut [std::mem::MaybeUninit<u8>] as *mut [u8]) };
        loop {
            let mut guard = ready!(this.inner.poll_read_ready(cx))?;
            // `&VsockStream` impls Read via the `recv` syscall;
            // call through the shared-reference impl so we don't
            // need `&mut` access through AsyncFd::get_ref.
            match guard.try_io(|inner| inner.get_ref().read(unfilled)) {
                Ok(Ok(n)) => {
                    // SAFETY: vsock's read returned `n` bytes
                    // written into `unfilled`; mark them
                    // initialized.
                    unsafe {
                        buf.assume_init(n);
                    }
                    buf.advance(n);
                    return Poll::Ready(Ok(()));
                }
                Ok(Err(ref e)) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(Err(e)) => return Poll::Ready(Err(e)),
                Err(_would_block) => continue,
            }
        }
    }
}

impl AsyncWrite for AsyncVsockStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        loop {
            let mut guard = ready!(this.inner.poll_write_ready(cx))?;
            match guard.try_io(|inner| inner.get_ref().write(buf)) {
                Ok(Ok(n)) => return Poll::Ready(Ok(n)),
                Ok(Err(ref e)) if e.kind() == io::ErrorKind::Interrupted => continue,
                Ok(Err(e)) => return Poll::Ready(Err(e)),
                Err(_would_block) => continue,
            }
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        // Sockets don't buffer; flush is a no-op.
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        match this.inner.get_ref().shutdown(std::net::Shutdown::Write) {
            Ok(()) => Poll::Ready(Ok(())),
            Err(e) => Poll::Ready(Err(e)),
        }
    }
}

/// Set the FD nonblocking via `fcntl(F_SETFL, O_NONBLOCK)`.
fn set_nonblocking(fd: i32) -> io::Result<()> {
    // SAFETY: `fd` is the raw file descriptor of an OwnedFd we
    // hold elsewhere; both fcntl calls are pure syscall wrappers
    // taking a single fd + integer args.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    let rc = unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) };
    if rc < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
