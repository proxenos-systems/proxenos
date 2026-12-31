// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! When proxd warns that another machine of the mesh has not confirmed the member list
//! or the grant set that decides here (`future/0102`): a table with a clock, fed from
//! what tag 99 shows. It asks nobody.
//!
//! A machine is warned about only while another file there can still let something in
//! that this seat's refuses. One that has none in force, or a newer one, cannot do that.

use std::collections::HashMap;
use std::time::Duration;

use proxenos_kernel::seat_states::NO_CAPABILITY_KEY;
use proxenos_proto::ipc::MemberSignedStateProto;
use tokio::time::Instant;

/// How long a machine is connected without a break before it is warned about. Its answer
/// normally comes within seconds, also after a night's sleep.
const CONNECTED_FOR: Duration = Duration::from_secs(3600);

/// How long a machine that is not connected has not confirmed before it is warned about.
const AWAY_FOR: Duration = Duration::from_secs(24 * 3600);

/// How long this seat itself can ask nobody before it says so.
const OWN_FAULT_FOR: Duration = Duration::from_secs(3600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum File {
    List,
    Set,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// Not confirmed: connected for [`CONNECTED_FOR`], or away and that for [`AWAY_FOR`].
    NotConfirmed,
    /// It has another file with the same number.
    Conflict,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Warning {
    /// Another machine has not confirmed, or has another file.
    Member {
        device_uuid: String,
        file: File,
        why: Why,
        connected: bool,
        /// The number of this seat's file.
        number: u64,
        last_answer_at_unix: Option<u64>,
    },
    /// This seat can ask nobody.
    OwnFault,
}

impl Warning {
    pub(crate) fn say(&self) {
        match self {
            Self::Member {
                device_uuid,
                file,
                why,
                connected,
                number,
                last_answer_at_unix,
            } => tracing::warn!(
                target: "mesh",
                peer = device_uuid,
                file = match file {
                    File::List => "member_list",
                    File::Set => "grant_set",
                },
                connected,
                number,
                last_answer_at_unix,
                "{}",
                match why {
                    Why::NotConfirmed => {
                        "a machine of the mesh has not confirmed the newest member list or grant \
                         set: what was removed may still work there"
                    }
                    Why::Conflict => {
                        "a machine of the mesh has another member list or grant set with this \
                         number: sign a new one on the phone"
                    }
                }
            ),
            Self::OwnFault => tracing::warn!(
                target: "mesh",
                "this machine cannot ask the others which member list and grant set they have"
            ),
        }
    }
}

/// One machine and one file.
struct Clock {
    /// The number of this seat's file: another one starts everything again.
    number: u64,
    /// Since when the machine has not confirmed it.
    since: Instant,
    /// Since when it has been connected as well, without a break.
    connected: Option<Instant>,
    /// Which warnings were given, by [`Why`].
    said: [bool; 2],
}

#[derive(Default)]
pub(crate) struct Warnings {
    /// The machines of the installed list, by device UUID; the member list's clock and
    /// the grant set's for each.
    clocks: HashMap<String, [Option<Clock>; 2]>,
    /// Since when this seat can ask nobody.
    own_fault: Option<Instant>,
    own_fault_said: bool,
}

impl Warnings {
    /// The warnings that are due now, each once for a machine and a number. `own`: the
    /// numbers of the list and the set that decide here. `members` as tag 99 shows them;
    /// everybody else is forgotten. `own_fault`: this seat can prove nothing, so nobody
    /// can confirm; that is told once, and not about the others.
    pub(crate) fn look(
        &mut self,
        now: Instant,
        own: [Option<u64>; 2],
        members: &[MemberSignedStateProto],
        own_fault: bool,
    ) -> Vec<Warning> {
        self.clocks
            .retain(|uuid, _| members.iter().any(|member| member.device_uuid == *uuid));
        let mut due = Vec::new();
        if own_fault && !members.is_empty() {
            let since = *self.own_fault.get_or_insert(now);
            if now - since >= OWN_FAULT_FOR && !std::mem::replace(&mut self.own_fault_said, true) {
                due.push(Warning::OwnFault);
            }
        } else {
            self.own_fault = None;
        }
        for member in members {
            let clocks = self.clocks.entry(member.device_uuid.clone()).or_default();
            for (n, file, state) in [(0, File::List, &member.list), (1, File::Set, &member.set)] {
                let Some(number) = own[n] else {
                    clocks[n] = None;
                    continue;
                };
                // A member without a capability key can only coordinate. Nobody can ask it,
                // so it never confirms, and there is nothing to do about that.
                let word = state
                    .as_ref()
                    .filter(|state| {
                        state.state != "proof_refused" || state.reason != NO_CAPABILITY_KEY
                    })
                    .map(|state| state.state.as_str());
                let clock = clocks[n].take_if(|clock| clock.number == number);
                let clock = clocks[n].insert(clock.unwrap_or(Clock {
                    number,
                    since: now,
                    connected: None,
                    said: [false; 2],
                }));
                let why = clock.look(now, member.connected, word, own_fault);
                if let Some(why) = why
                    && !std::mem::replace(&mut clock.said[why as usize], true)
                {
                    due.push(Warning::Member {
                        device_uuid: member.device_uuid.clone(),
                        file,
                        why,
                        connected: member.connected,
                        number,
                        last_answer_at_unix: member.last_exchange_at_unix,
                    });
                }
            }
        }
        due
    }
}

impl Clock {
    fn look(
        &mut self,
        now: Instant,
        connected: bool,
        word: Option<&str>,
        own_fault: bool,
    ) -> Option<Why> {
        // The words of an older file that decides there, or may.
        let open = matches!(
            word,
            Some("older" | "too_large" | "not_confirmed" | "proof_refused")
        );
        if !open || own_fault {
            self.since = now;
            self.connected = None;
            return (word == Some("conflict")).then_some(Why::Conflict);
        }
        if !connected {
            self.connected = None;
            return (now - self.since >= AWAY_FOR).then_some(Why::NotConfirmed);
        }
        let since = *self.connected.get_or_insert(now);
        (now - since >= CONNECTED_FOR).then_some(Why::NotConfirmed)
    }
}

#[cfg(test)]
#[path = "seat_warnings_tests.rs"]
mod tests;
