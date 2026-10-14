// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The Linux desktop the PIN prompt draws on: readiness steps 7 (P7-13, the
//! live-session check) and 8 (P7-11, the prompt program), and the PIN entry.
//!
//! **Not yet in reach.** Steps 7 and 8 land in this milestone's second
//! sub-PR; until then every ask refuses `pin_required` at step 7's position,
//! BEFORE `ready` — decision 15's own state for a seat with no prompt in
//! reach — so nothing is spent and no PIN is ever asked for.

use crate::protocol::Failure;
use crate::sign::{Desktop, PinEntry};

pub(crate) struct LinuxDesktop;

impl Desktop for LinuxDesktop {
    fn prompt_in_reach(&mut self) -> Result<(), Failure> {
        Err(Failure::PinRequired)
    }

    fn ask_pin(&mut self, _sheet: &str) -> PinEntry {
        PinEntry::NoAnswer
    }
}
