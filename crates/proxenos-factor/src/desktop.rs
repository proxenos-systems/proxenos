// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Linux desktop the PIN prompt draws on: readiness step 7 (P7-13,
//! [`crate::session`]) then step 8 (P7-11, [`crate::prompt`]), both BEFORE
//! `ready`; then, after it, the banner (P7-12, [`crate::banner`]) and the one
//! PIN entry, both on the display step 7 found.

use std::path::{Path, PathBuf};

use crate::banner;
use crate::prompt::{self, Prompt};
use crate::protocol::Failure;
use crate::session::{self, Display, Probe};
use crate::sign::{Desktop, PinEntry};

pub(crate) struct LinuxDesktop {
    probe: Probe,
    prompts: Vec<PathBuf>,
    /// What steps 7 and 8 found, for the entry after `ready`.
    found: Option<(Display, Prompt)>,
}

impl LinuxDesktop {
    /// This user's desktop, through the system's `loginctl` and the shipped
    /// prompt paths.
    pub(crate) fn system() -> Self {
        Self {
            probe: Probe::system(rustix::process::geteuid().as_raw()),
            prompts: prompt::PROMPT_PATHS.iter().map(PathBuf::from).collect(),
            found: None,
        }
    }
}

impl Desktop for LinuxDesktop {
    fn prompt_in_reach(&mut self) -> Result<(), Failure> {
        let display = session::check(&self.probe)?;
        let prompt = prompt::resolve(&self.prompts).ok_or(Failure::PinRequired)?;
        self.found = Some((display, prompt));
        Ok(())
    }

    fn banner(&mut self, sheet: &str) {
        if let Some((display, _)) = &self.found {
            // Never a refusal, and nothing to report it on (banner.rs).
            let _ = banner::post(Path::new(banner::NOTIFY_SEND), display, sheet);
        }
    }

    fn ask_pin(&mut self, sheet: &str) -> PinEntry {
        match &self.found {
            Some((display, prompt)) => prompt.ask(display, sheet),
            None => PinEntry::NoAnswer,
        }
    }
}
