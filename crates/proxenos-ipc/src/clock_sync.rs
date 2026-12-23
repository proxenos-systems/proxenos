// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Whether a time service has synchronised the system clock (owed
//! release-readiness/t8/05): the read behind agora's start-up check, here
//! because that crate is `unsafe`-free.
//!
//! The kernel keeps an estimate of the clock's largest error. A time service
//! sets it; on its own it grows by 500 microseconds a second, up to 16 s,
//! which is also its value at boot. Under 16 s reads as synchronised: the
//! rule behind systemd's `NTPSynchronized`. So a clock whose time service has
//! stopped reads as unsynchronised after 32,000 s (just under 9 hours) or
//! sooner, even while it is still right. The kernel's `STA_UNSYNC` flag is
//! not asked: chrony leaves it set, unless told to keep the hardware clock
//! too, on a clock it has synchronised.

use std::ffi::c_long;
use std::io;

/// The kernel's ceiling for the estimate, in microseconds (its
/// `NTP_PHASE_LIMIT`).
const MAX_ERROR_LIMIT_USEC: c_long = 16_000_000;

/// What the kernel says about the system clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockSync {
    /// A time service has set the clock, recently enough.
    Synced,
    /// None has, or its last word is too old.
    Unsynced,
    /// The read was refused, or this platform has none.
    Unknown,
}

/// Reads whether the system clock is synchronised; it never sets anything.
/// Only Linux has the read; every other platform answers
/// [`ClockSync::Unknown`].
///
/// **The call can kill the calling process.** A service unit's system-call
/// filter that leaves the call out ends the process with `SIGSYS` unless the
/// unit asks for an error instead, and systemd's `@system-service` group
/// leaves it out. So only a probe child that has nothing to lose calls this,
/// never a service itself.
pub fn clock_sync() -> ClockSync {
    judge(max_error_usec())
}

fn judge(max_error_usec: io::Result<c_long>) -> ClockSync {
    match max_error_usec {
        Ok(usec) if usec < MAX_ERROR_LIMIT_USEC => ClockSync::Synced,
        Ok(_) => ClockSync::Unsynced,
        Err(_) => ClockSync::Unknown,
    }
}

#[cfg(target_os = "linux")]
fn max_error_usec() -> io::Result<c_long> {
    // SAFETY: `timex` is a C struct of integers, so all zeroes is a valid
    // value of it.
    let mut timex: libc::timex = unsafe { std::mem::zeroed() };
    // SAFETY: `timex` is a live, exclusively borrowed struct of the type the
    // call fills in. Its `modes` is 0, so the call only reads the clock.
    let state = unsafe { libc::adjtimex(&mut timex) };
    // Any other value is a clock state, `TIME_ERROR` (unsynchronised) too.
    if state == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(timex.maxerror)
}

#[cfg(not(target_os = "linux"))]
fn max_error_usec() -> io::Result<c_long> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clock_is_synced_below_the_kernels_error_ceiling_only() {
        let refused = || Err(io::ErrorKind::PermissionDenied.into());
        for (read, want) in [
            (Ok(0), ClockSync::Synced),
            (Ok(15_999_999), ClockSync::Synced),
            (Ok(16_000_000), ClockSync::Unsynced),
            (Ok(16_000_001), ClockSync::Unsynced),
            (refused(), ClockSync::Unknown),
        ] {
            let row = format!("{read:?}");
            assert_eq!(judge(read), want, "{row}");
        }
    }

    /// The real read. Which of the two answers it gives is the machine's
    /// affair; a machine whose filter refuses the call fails here.
    #[cfg(target_os = "linux")]
    #[test]
    fn linux_answers_whether_its_clock_is_synced() {
        assert_ne!(clock_sync(), ClockSync::Unknown);
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn a_platform_without_the_read_cannot_tell() {
        assert_eq!(clock_sync(), ClockSync::Unknown);
    }
}
