// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The key-holding seat's per-(peer, reason) refusal-row budget (gortyn/4.2,
//! decision 8 / P4-27).
//!
//! # Why this exists at all
//!
//! Every other refusal on the grant plane is written by something local. The
//! `proxenos/agent/1` tenant is the first where a REMOTE member controls the
//! rate: it can open streams and send requests, and each refusal that spent
//! nothing would otherwise be a permanent row on an append-only hash chain
//! with one process-wide writer. The stale-set suppression's own rationale
//! ("every other reason is worth a row each time") assumed the caller was
//! local, and on this plane it is not.
//!
//! # The unit is an EVENT, not a row
//!
//! A refusal writes either ONE row (`grant.denied` for a grant-plane reason,
//! `agent.request` for a tenant reason) or a PAIR (`grant.denied` +
//! `agent.request` for a verdict denial the tenant then reports). The pair
//! debits one unit and both rows are written or withheld TOGETHER — a budget
//! of B admits B events and therefore at most 2B rows, and `suppressed` counts
//! EVENTS. Splitting the pair would put half a denial on the chain.
//!
//! # Clock-keyed, not tick-refilled
//!
//! Two moulds existed and neither was sufficient alone. The supervisor's
//! `RejectionThrottle` gives the N-per-period rate, the dedup memo and the
//! `suppressed` roll-up, but refills on a tick and starts FULL, so a restart
//! hands a flooder a fresh budget. `GrantPlane::should_audit_stale_denial`
//! gives the property that matters — the bucket index is `now / period`, a
//! function of the clock rather than of process state, so a restart lands in
//! the same window — but is a bare one-per-window latch with no count and no
//! roll-up. This is the hybrid: the throttle's shape over the plane's window.
//!
//! A restart still forgets that the current window already fired, which costs
//! one window's worth of rows per (peer, reason) rather than resetting the
//! rate. A clock stepped backwards re-arms one window the same way. Both are
//! stated rather than defended: the alternative is persisting the budget, which
//! no mould in the tree does and which would put a write on the refusal path.
//!
//! # What is never suppressed
//!
//! An ALLOW row, and any row for a request whose verdict SPENT a use — a spend
//! is durable state the chain must explain. The tracing WARN is unconditional
//! at every refusal; only the durable row is budgeted.
//!
//! # The stated concession (decision 8, the round-1 follow-up)
//!
//! This bounds what a member that is NOT a named requester can write, and what
//! refusal bursts write. A NAMED requester keeps an unbudgeted permanent-append
//! path — every served row (an identities request is served, spends nothing and
//! is never suppressed) and every close row of a stream that carried a request —
//! bounded only by its own stream and request rates, and cut by omission at its
//! very next request (the naming gate runs per request, P4-15). Budgeting close
//! rows would not close that path, so they are not budgeted.

// The module is compiled on EVERY platform so its table tests run on every
// lane, but its only production consumer — the `proxenos/agent/1` key-holding
// seat — is `cfg(unix)` (PRD decision 13: a Windows seat never offers the
// tenant). The constructors are therefore genuinely unreachable there, which
// the Windows lane reports as dead code. The `AgentSocketSource` idiom, and
// the reason is the same one: platform-neutral LOGIC belongs on every lane.
#![cfg_attr(
    not(all(unix, feature = "mesh")),
    allow(
        dead_code,
        reason = "the agent tenant is Unix-only (PRD decision 13) and needs the \
                  mesh feature; the logic and its table tests belong on every lane"
    )
)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The peer a bucket belongs to: a mesh endpoint id, as bytes.
///
/// Deliberately NOT `proxenos_ipc::PeerKey`, although it is the same type. That
/// alias lives behind the mesh feature, and importing it would put this
/// module — whose logic is a rate limiter and needs no transport — behind that
/// feature too, taking its table tests off the `--no-default-features` lane
/// with it. CI's no-mesh opt-out check is what found that.
pub(crate) type PeerKey = [u8; 32];

/// What the budget decided for one refusal event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowVerdict {
    /// Write the event's row (or its pair), carrying the events withheld for
    /// this bucket since the last written one.
    Write {
        /// Refusal EVENTS withheld since the previous written event.
        suppressed: u32,
    },
    /// Log only. The chain keeps what it already has.
    Withhold,
}

/// One bucket's state: a window stamp plus the throttle's counters.
#[derive(Debug)]
struct Bucket {
    /// The window index this bucket's `remaining` was refilled for.
    window: u64,
    /// Events left in this window.
    remaining: u32,
    /// Events withheld since the last written one. Deliberately SURVIVES a
    /// refill: the tally belongs to the next written row, whenever that is.
    suppressed: u32,
}

/// The per-(peer, reason) refusal-row budget.
///
/// Keyed by the resolved peer's endpoint — the TLS-verified connection peer,
/// never anything the requester asserts — paired with the registered reason
/// string. That key space is the BOUND: membership times the registered reason
/// vocabulary, and only a member can reach this plane at all. A peer cannot
/// grow the map by inventing reasons, because `reason` is a `&'static str`
/// from the registered array.
///
/// A bucket whose window has passed is dropped only once it has NOTHING left
/// to report. The obvious sweep — drop every stale bucket on each admit — was
/// written first and its own table test caught it: it discards the
/// `suppressed` tally, which is exactly the thing the tally exists to carry
/// across a window boundary onto the next written row.
pub(crate) struct RefusalBudget {
    events_per_window: u32,
    window_secs: u64,
    buckets: Mutex<HashMap<(PeerKey, &'static str), Bucket>>,
}

impl RefusalBudget {
    /// A budget of `events_per_window` refusal events per (peer, reason) per
    /// `window_secs`.
    pub(crate) fn new(events_per_window: u32, window_secs: u64) -> Self {
        Self {
            events_per_window,
            // `.max(1)` on the same reasoning as the staleness ceiling's: a
            // zero period would divide by zero, and a zero-length window is
            // never what a number means.
            window_secs: window_secs.max(1),
            buckets: Mutex::new(HashMap::new()),
        }
    }

    /// Decide whether one refusal event earns its row(s).
    ///
    /// `reason` is a `&'static str` deliberately: every value is a registered
    /// vocabulary entry, so the key cannot be remote-authored text and the map
    /// cannot be grown by a peer inventing reasons.
    pub(crate) fn admit(&self, peer: PeerKey, reason: &'static str, now_unix: u64) -> RowVerdict {
        let window = now_unix / self.window_secs;
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Drop the buckets the clock has left behind that have nothing left
        // to say. A stale bucket with a non-zero tally is KEPT: its withheld
        // count belongs to the next row written for that (peer, reason),
        // whenever that is, and dropping it would silently under-report the
        // very suppression this field exists to disclose.
        buckets.retain(|_, bucket| bucket.window >= window || bucket.suppressed > 0);
        let bucket = buckets.entry((peer, reason)).or_insert(Bucket {
            window,
            remaining: self.events_per_window,
            suppressed: 0,
        });
        if bucket.window != window {
            bucket.window = window;
            bucket.remaining = self.events_per_window;
        }
        if bucket.remaining == 0 {
            bucket.suppressed = bucket.suppressed.saturating_add(1);
            return RowVerdict::Withhold;
        }
        bucket.remaining -= 1;
        RowVerdict::Write {
            suppressed: std::mem::take(&mut bucket.suppressed),
        }
    }
}

/// The budget bound to ONE peer, as the verdict seam consumes it.
///
/// The seam judges a request it was handed a resolved peer for and must not be
/// able to debit another peer's bucket; binding the peer here rather than
/// threading it through the signature is what makes that unrepresentable.
///
/// OWNED (`Arc`) rather than borrowed, because the reason a refusal is budgeted
/// under is only known AFTER the verdict — and the verdict runs in the
/// signing seam's detached task, so a borrowed gate could not reach the one
/// place that can consult it.
#[derive(Clone)]
pub(crate) struct PeerRefusalGate {
    budget: Arc<RefusalBudget>,
    peer: PeerKey,
    now_unix: u64,
}

impl PeerRefusalGate {
    pub(crate) fn new(budget: Arc<RefusalBudget>, peer: PeerKey, now_unix: u64) -> Self {
        Self {
            budget,
            peer,
            now_unix,
        }
    }

    /// Debit one event for `reason`.
    pub(crate) fn admit(&self, reason: &'static str) -> RowVerdict {
        self.budget.admit(self.peer, reason, self.now_unix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: PeerKey = [7u8; 32];
    const OTHER: PeerKey = [9u8; 32];

    /// The table the shape rests on: a bucket admits its budget in EVENTS,
    /// withholds the rest, rolls the withheld count onto the next written
    /// event, and refills on the clock rather than on a call.
    #[test]
    fn the_budget_admits_withholds_and_rolls_up_per_bucket_and_window() {
        let budget = RefusalBudget::new(2, 60);
        // Two admitted, the first carrying nothing withheld.
        assert_eq!(
            budget.admit(PEER, "self_dial", 0),
            RowVerdict::Write { suppressed: 0 }
        );
        assert_eq!(
            budget.admit(PEER, "self_dial", 1),
            RowVerdict::Write { suppressed: 0 }
        );
        // Then withheld, and the tally accrues.
        assert_eq!(budget.admit(PEER, "self_dial", 2), RowVerdict::Withhold);
        assert_eq!(budget.admit(PEER, "self_dial", 3), RowVerdict::Withhold);

        // A DIFFERENT reason has its own bucket, not a share of a peer-wide
        // total — the half a single per-peer counter would get wrong.
        assert_eq!(
            budget.admit(PEER, "no_matching_grant", 4),
            RowVerdict::Write { suppressed: 0 }
        );
        // And so does a different PEER, with the same reason.
        assert_eq!(
            budget.admit(OTHER, "self_dial", 5),
            RowVerdict::Write { suppressed: 0 }
        );

        // The next window refills, and the withheld tally rides the first row
        // written in it rather than vanishing.
        assert_eq!(
            budget.admit(PEER, "self_dial", 60),
            RowVerdict::Write { suppressed: 2 }
        );
        // Taken, not merely read.
        assert_eq!(
            budget.admit(PEER, "self_dial", 61),
            RowVerdict::Write { suppressed: 0 }
        );
    }

    /// The property the tick-refilled mould does not have: the window is a
    /// function of the CLOCK, so a fresh budget mid-window cannot be used to
    /// reset the rate by restarting — it lands in the same bucket index.
    #[test]
    fn the_window_is_keyed_on_the_clock_not_on_process_state() {
        let before = RefusalBudget::new(1, 60);
        assert_eq!(
            before.admit(PEER, "self_dial", 119),
            RowVerdict::Write { suppressed: 0 }
        );
        assert_eq!(before.admit(PEER, "self_dial", 119), RowVerdict::Withhold);
        // A restart forgets this window already fired, which costs ONE window's
        // budget rather than resetting the rate — the stated residual. What it
        // cannot do is advance the window: the same clock reading lands in the
        // same index.
        let after = RefusalBudget::new(1, 60);
        assert_eq!(
            100 / 60,
            119 / 60,
            "the two readings must share a window for this test to mean anything"
        );
        assert_eq!(
            after.admit(PEER, "self_dial", 100),
            RowVerdict::Write { suppressed: 0 }
        );
        assert_eq!(after.admit(PEER, "self_dial", 119), RowVerdict::Withhold);
    }

    /// A stale bucket with nothing to report is dropped; one with a withheld
    /// tally is KEPT until that tally has been reported.
    ///
    /// Asserted through behaviour rather than by reaching into the map, and
    /// the pair is the claim: the first half alone is satisfied by never
    /// dropping anything, the second by dropping everything.
    #[test]
    fn a_stale_bucket_is_dropped_only_once_it_has_nothing_left_to_report() {
        let budget = RefusalBudget::new(1, 10);
        // A bucket that spent its budget and withheld one refusal.
        assert_eq!(
            budget.admit(PEER, "self_dial", 0),
            RowVerdict::Write { suppressed: 0 }
        );
        assert_eq!(budget.admit(PEER, "self_dial", 1), RowVerdict::Withhold);
        // Two windows of unrelated traffic later, the tally is still owed.
        assert_eq!(
            budget.admit(OTHER, "self_dial", 25),
            RowVerdict::Write { suppressed: 0 }
        );
        assert_eq!(
            budget.admit(PEER, "self_dial", 26),
            RowVerdict::Write { suppressed: 1 },
            "the withheld refusal must be disclosed on the next row for its \
             own bucket, however much later that is"
        );
        // Now that it has been reported the bucket owes nothing, so a later
        // window may forget it — and forgetting is observable as a fresh
        // budget with a zero tally.
        assert_eq!(
            budget.admit(PEER, "self_dial", 100),
            RowVerdict::Write { suppressed: 0 }
        );
    }

    #[test]
    fn a_zero_window_is_clamped_rather_than_dividing_by_zero() {
        let budget = RefusalBudget::new(1, 0);
        assert_eq!(
            budget.admit(PEER, "self_dial", 0),
            RowVerdict::Write { suppressed: 0 }
        );
        // One-second windows: the next second refills.
        assert_eq!(budget.admit(PEER, "self_dial", 0), RowVerdict::Withhold);
        assert_eq!(
            budget.admit(PEER, "self_dial", 1),
            RowVerdict::Write { suppressed: 1 }
        );
    }

    /// The gate cannot debit a peer it was not bound to — the property that
    /// makes a cross-peer debit unrepresentable rather than merely unwritten.
    #[test]
    fn a_peer_gate_debits_only_its_own_bucket() {
        let budget = Arc::new(RefusalBudget::new(1, 60));
        let gate = PeerRefusalGate::new(budget.clone(), PEER, 0);
        assert_eq!(gate.admit("self_dial"), RowVerdict::Write { suppressed: 0 });
        assert_eq!(gate.admit("self_dial"), RowVerdict::Withhold);
        // OTHER's bucket is untouched by anything the gate did.
        assert_eq!(
            budget.admit(OTHER, "self_dial", 0),
            RowVerdict::Write { suppressed: 0 }
        );
    }
}
