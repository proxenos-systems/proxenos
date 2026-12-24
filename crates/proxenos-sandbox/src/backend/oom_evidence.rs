// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! What a sandbox's cgroup says about an out-of-memory kill when the sandbox
//! ends. Both Linux tiers' supervisors read it.

use std::io;

/// What the supervisor knows about OOM at exit (future/0085). The
/// three arms are distinct on purpose: "no evidence" used to collapse
/// "nothing happened" and "the evidence was collected before I could
/// read it" into one `0`, and a real ceiling kill was then recorded as
/// a bare signal-9 backend error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OomEvidence {
    /// No cgroup was placed (placement degraded at create) — there was
    /// never anything to sample, and create already WARNed.
    NoCgroup,
    /// A cgroup was placed but its `memory.events` could not be read
    /// at exit — the cgroup was reaped first, or the read failed. The
    /// classification that follows may be wrong and must say so.
    Unavailable,
    /// The `oom_kill` counter, read successfully.
    Observed(u64),
}

/// Fold the exit-time sample into [`OomEvidence`]: `None` when no
/// cgroup was placed, else the read's outcome.
pub(crate) fn exit_evidence(read: Option<io::Result<u64>>) -> OomEvidence {
    match read {
        None => OomEvidence::NoCgroup,
        Some(Err(_)) => OomEvidence::Unavailable,
        Some(Ok(n)) => OomEvidence::Observed(n),
    }
}

/// The legible form of [`OomEvidence::Unavailable`] on the VM tier:
/// appended to the `BackendError` reason so a recorded signal-9 exit is
/// never mistaken for "no OOM happened" (future/0085).
pub(crate) const OOM_EVIDENCE_UNAVAILABLE_SUFFIX: &str =
    "; oom evidence unavailable (cgroup scope already reaped)";

/// Read the cgroup's `memory.events` and parse its `oom_kill` counter.
/// A missing or unreadable file is an `Err` — the caller folds it into
/// [`OomEvidence::Unavailable`], which is NOT the same as a counter of
/// zero (future/0085). A nonzero count at exit means the cgroup OOM
/// killer fired at least once during the sandbox's lifetime — treated
/// as `MemoryLimitExceeded` regardless of which process inside the
/// cgroup was killed (consistent with Docker/k8s semantics).
/// `pub(crate)` since byzantion/8.4: the Firecracker supervisor reads
/// its VMM's evidence through the same parser.
pub(crate) fn read_oom_kill_count(cgroup_path: &std::path::Path) -> io::Result<u64> {
    let contents = std::fs::read_to_string(cgroup_path.join("memory.events"))?;
    Ok(parse_oom_kill(&contents))
}

/// Defensive parser over the file's text: a missing `oom_kill` line or
/// an unparseable count is 0 (the file was readable; the counter is
/// simply not there).
pub(crate) fn parse_oom_kill(contents: &str) -> u64 {
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("oom_kill ") {
            return rest.trim().parse::<u64>().unwrap_or(0);
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T8 (future/0085): the three evidence arms stay distinct.
    #[test]
    fn exit_evidence_table() {
        assert_eq!(exit_evidence(None), OomEvidence::NoCgroup);
        assert_eq!(
            exit_evidence(Some(Err(io::Error::from(io::ErrorKind::NotFound)))),
            OomEvidence::Unavailable,
            "an unreadable file is NOT a count of zero"
        );
        assert_eq!(exit_evidence(Some(Ok(0))), OomEvidence::Observed(0));
        assert_eq!(exit_evidence(Some(Ok(3))), OomEvidence::Observed(3));
    }
}
