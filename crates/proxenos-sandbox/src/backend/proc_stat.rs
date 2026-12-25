// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! One process's `/proc/<pid>/stat`: is it alive, and is it the one that
//! was started. Both Linux tiers read it.

use std::io;

/// The fields needed to observe a process without treating unreadable evidence
/// as death. Linux permits arbitrary bytes in `comm`, including `)` and bytes
/// that are not UTF-8; only the fields after its last `)` are ASCII.
pub(super) struct ProcStat {
    pub(super) state: u8,
    pub(super) starttime: u64,
}

fn parse_proc_stat(stat: &[u8]) -> io::Result<ProcStat> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "malformed /proc stat");
    let end = stat.iter().rposition(|b| *b == b')').ok_or_else(invalid)?;
    let mut fields = stat[end + 1..]
        .split(|b| b.is_ascii_whitespace())
        .filter(|s| !s.is_empty());
    let state = fields.next().filter(|s| s.len() == 1).ok_or_else(invalid)?[0];
    // Having consumed field 3 (state), field 22 (starttime) is index 18.
    let starttime = fields
        .nth(18)
        .and_then(|s| std::str::from_utf8(s).ok())
        .and_then(|s| s.parse().ok())
        .ok_or_else(invalid)?;
    Ok(ProcStat { state, starttime })
}

/// Only ENOENT establishes absence. EMFILE, permission failures and malformed
/// contents leave the observation unavailable, never "already dead".
pub(super) fn read_proc_stat(pid: i32) -> io::Result<Option<ProcStat>> {
    match std::fs::read(format!("/proc/{pid}/stat")) {
        Ok(stat) => parse_proc_stat(&stat).map(Some),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Zombies are dead even though their reaper has not removed `/proc/<pid>`.
/// Other read failures are unavailable evidence and must not authorize cleanup.
pub(super) fn pid_alive(pid: i32) -> io::Result<bool> {
    Ok(read_proc_stat(pid)?.is_some_and(|stat| !matches!(stat.state, b'Z' | b'X')))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_stat_accepts_non_utf8_process_names_and_rejects_malformed_fields() {
        use std::io::BufRead as _;
        use std::process::{Command, Stdio};

        // The shell remains alive in `read`; closing stdin below lets it exit
        // even if an assertion fails. No external sleep process is left behind.
        let mut child = Command::new("sh")
            .args([
                "-c",
                "printf '\\377 ) x' > /proc/$$/comm; printf 'ready\\n'; read reply",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        std::io::BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        let pid = child.id() as i32;
        let bytes = std::fs::read(format!("/proc/{pid}/stat")).unwrap();
        let alive = pid_alive(pid);
        let starttime = super::super::firecracker::read_proc_starttime(pid);
        drop(child.stdin.take());
        child.wait().unwrap();
        assert_eq!(ready, "ready\n");
        assert!(std::str::from_utf8(&bytes).is_err(), "real non-UTF-8 comm");
        assert!(
            alive.unwrap(),
            "a live process with an arbitrary name stays live"
        );
        assert!(
            starttime.is_some(),
            "the same bytes preserve the VMM identity"
        );
        assert!(parse_proc_stat(b"123 (x) R").is_err());
        assert!(parse_proc_stat(b"garbage").is_err());
    }
}
