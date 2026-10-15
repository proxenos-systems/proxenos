// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The test rig: the second implementer of each seam. The card's is
//! `proxenos-piv-card`'s replay rig (feature `rig`: the PC/SC exchanges the
//! 7.0 spike recorded, each command checked against the script, a fake clock
//! advanced by each exchange's recorded time), re-exported here; the
//! desktop's and the prompt programs' are below.

// A glob: the cfg(unix) tests (`enroll`'s) name items no other test does.
pub(crate) use proxenos_piv_card::rig::*;
use zeroize::Zeroizing;

use crate::protocol::Failure;
use crate::sign::{Desktop, PinEntry};

/// The fake desktop: a scripted readiness answer and PIN entry, and what it
/// was asked.
pub(crate) struct FakeDesktop {
    pub(crate) in_reach: Result<(), Failure>,
    pub(crate) entry: Option<PinEntry>,
    pub(crate) asked: Option<String>,
    /// Each call after `ready`, in order: `banner <sheet>`, `pin <sheet>`.
    pub(crate) calls: Vec<String>,
}

impl FakeDesktop {
    pub(crate) fn entering(pin: &[u8]) -> Self {
        Self {
            in_reach: Ok(()),
            entry: Some(PinEntry::Entered(Zeroizing::new(pin.to_vec()))),
            asked: None,
            calls: Vec::new(),
        }
    }
}

impl Desktop for FakeDesktop {
    fn prompt_in_reach(&mut self) -> Result<(), Failure> {
        self.in_reach
    }

    fn banner(&mut self, sheet: &str) {
        self.calls.push(format!("banner {sheet}"));
    }

    fn ask_pin(&mut self, sheet: &str) -> PinEntry {
        self.calls.push(format!("pin {sheet}"));
        self.asked = Some(sheet.to_owned());
        self.entry.take().expect("asked once")
    }
}

/// A fake program for the prompt and session tests: a `#!/bin/sh` script at
/// `dir/name`, executable.
#[cfg(unix)]
pub(crate) fn script(dir: &std::path::Path, name: &str, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;

    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}
