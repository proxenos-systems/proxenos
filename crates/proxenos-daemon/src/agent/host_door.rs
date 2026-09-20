// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The HOST-side forwarding door (gortyn/4.4): the seat's own
//! `<state_dir>/ssh/agent.sock`, whose keys are another seat's. This module is
//! the door's AUTHORITY — who may ask, and under which two capabilities. The
//! bytes are [`super::forward`]'s, unchanged: the host door is a second ASKER
//! of the one driver, never a second driver.
//!
//! # The config key declares the socket; the OWNER supplies the authority
//!
//! `ssh_agent_forward_seat` names WHICH key-holding seat this door forwards
//! to. It grants nothing. The authority is an ordinary pair of capabilities
//! the owner issues through the ordinary `IssueCapability` door — a User-bound
//! `AgentBrokering` (tag 28) and a User-bound `AgentForward` covering the
//! configured seat (tag 29) — which is why no daemon code path mints a
//! capability and why revocation is the ordinary `cap revoke` (decision 14,
//! ruling 5; the engine requires an issuing session and the store's
//! `issued_by_session` is `NOT NULL`, so daemon minting was never available
//! without a rebuild migration and invented pair semantics).
//!
//! # Chosen per REQUEST, and the engine stays the judge
//!
//! [`HostDoor::armed_pair`] finds CANDIDATES; `check` decides. Nothing is
//! cached across a request, so revoking either half refuses the next request
//! on an already-open connection — which is what P4-49 asks for, and what a
//! per-connection "armed" flag would quietly break. A row revoked between the
//! list and the check fails the check: the race is closed for that request,
//! never retried onto the next candidate.
//!
//! # Where ownership is enforced
//!
//! In exactly ONE place: the `owner_user` bind of the store's query. The
//! engine's `check` deliberately does not compare `owner_user` against
//! anything — binding is its axis, and a User-bound capability satisfies any
//! caller's binding (`check_binding`'s fall-through). So a second Rust-side
//! ownership test here would be a second gate on the same property, and no
//! single splice could then red the "another user's pair" pin.

use std::sync::atomic::{AtomicBool, Ordering};

use proxenos_capabilities::{Capability, CapabilityEngine, CapabilityGrant};
use proxenos_kernel::GrantPlane;
use proxenos_types::{CapabilityId, UserId};
use time::OffsetDateTime;

/// The two `grant_kind` discriminants the selector asks the store for. The
/// filter is applied to the stored column before any payload is decoded, so a
/// row of some OTHER kind that this build cannot decode cannot fail the
/// lookup.
const ARMED_KINDS: &[&str] = &["agent_brokering", "agent_forward"];

/// The operation summary on this door's `capability.checked` rows. The LOCAL
/// and sandbox-forwarding doors write `agent_request`; this one is named
/// apart, because it is the one check site in the tree with no calling
/// session and a human's own capability under it.
pub(crate) const HOST_DOOR_OPERATION: &str = "ssh_agent_forward_door";

/// The `agent.connection_closed` reason when the host door's LISTENER is shut
/// — the host-side twin of a sandbox door's `sandbox_closed`. Reserved in
/// `audit_events.proto` since gortyn/4.2 and first produced here.
pub(crate) const DOOR_CLOSED: &str = "door_closed";

/// What an operator must run to arm this door, rendered into the unarmed
/// WARN so the fix is in the log rather than in a document.
///
/// TODO(gortyn/4.5c): `proxenos-test-client`'s arm verb lands in S5c and its
/// clap spelling MUST stay byte-identical to this. There is no cross-crate
/// scrape precedent in the tree and a CLI string does not belong in
/// `proxenos-types`, so the lockstep is this comment plus S5c's handoff slot.
const ARM_COMMAND: &str = "proxenos-test-client cap arm-agent-forward";

/// The host door's authority, and the state that keeps its log honest.
///
/// It holds no capability id: an armed pair is re-found per request. What it
/// does hold is the seat it was configured for and the WARN latch below.
pub(crate) struct HostDoor {
    /// The key-holding seat, exactly as `ssh_agent_forward_seat` spelled it.
    /// Never canonicalized — the refusal at startup is P4-33b's rule.
    pub(crate) target_device_uuid: String,
    /// Whether the CURRENT unarmed streak has already been WARNed about.
    ///
    /// Edge-latched rather than logged once at startup: a door armed at boot
    /// and disarmed by a `cap revoke` an hour later must still say so, and a
    /// startup-only line cannot. Edge-latched rather than per-request: a
    /// client walking its keys asks several times a second, and an unarmed
    /// door would otherwise fill the log with one operator mistake.
    warned: AtomicBool,
}

/// The pair one request is judged under, with the owner that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ArmedPair {
    /// The seat's owner — this door's rows' actor.
    pub(crate) owner: UserId,
    /// The User-bound tag-28 `AgentBrokering` half.
    pub(crate) presence: CapabilityId,
    /// The User-bound tag-29 `AgentForward` half covering the seat.
    pub(crate) forward: CapabilityId,
}

/// The door has no authority for this request.
///
/// It carries the owner the selector READ while finding that out, rather than
/// leaving the refusal to re-read it: `observe_subject` latches the seat's
/// subject on a first connection, so a re-read could name an owner the
/// verdict never saw. One read, threaded — the row then reports the state the
/// decision was actually made under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unarmed {
    /// `None` on a seat that has never accepted a client, whose `users` table
    /// is still empty. Nothing is created to fill it: resolving the daemon's
    /// own uid through `get_or_create_local_user` would claim the single-user
    /// slot for whoever proxd runs as — root, under a system launcher — and
    /// permanently `AutoCreateRefused` the real operator.
    pub(crate) owner: Option<UserId>,
}

impl HostDoor {
    #[allow(
        dead_code,
        reason = "C4 is the host door's AUTHORITY; the startup wiring that builds one \
                  from `ssh_agent_forward_seat` is P4-51, the next commit. Its tests \
                  build it today."
    )]
    pub(crate) fn new(target_device_uuid: String) -> Self {
        Self {
            target_device_uuid,
            warned: AtomicBool::new(false),
        }
    }

    /// The owner's live armed pair for this door's seat, chosen fresh.
    ///
    /// A list error is an `Unarmed`, not a pass: the door fails CLOSED on a
    /// store it cannot read.
    pub(crate) async fn armed_pair(
        &self,
        capabilities: &dyn CapabilityEngine,
        plane: &GrantPlane,
    ) -> Result<ArmedPair, Unarmed> {
        let owner = plane
            .subject_user()
            .as_deref()
            .and_then(|subject| uuid::Uuid::parse_str(subject).ok())
            .map(UserId);
        let Some(owner) = owner else {
            self.warn_unarmed("this seat has no owner user yet");
            return Err(Unarmed { owner: None });
        };
        let rows = match capabilities.list_live_user_bound(owner, ARMED_KINDS).await {
            Ok(rows) => rows,
            Err(error) => {
                self.warn_unarmed("the capability store could not be read");
                tracing::debug!(target: "agent", %error, "host door capability lookup failed");
                return Err(Unarmed { owner: Some(owner) });
            }
        };
        match pick_pair(&rows, &self.target_device_uuid, OffsetDateTime::now_utc()) {
            Some((presence, forward)) => {
                // A full pair resets the latch, so the NEXT disarming warns.
                self.warned.store(false, Ordering::Relaxed);
                Ok(ArmedPair {
                    owner,
                    presence,
                    forward,
                })
            }
            None => {
                self.warn_unarmed("no live owner-issued pair covers this seat");
                Err(Unarmed { owner: Some(owner) })
            }
        }
    }

    /// The first refusal of a streak at WARN, the rest at debug.
    fn warn_unarmed(&self, why: &'static str) {
        let arm = format!("{ARM_COMMAND} {}", self.target_device_uuid);
        if self.warned.swap(true, Ordering::Relaxed) {
            tracing::debug!(
                target: "agent",
                seat = %self.target_device_uuid,
                why,
                "the host agent door is not armed"
            );
        } else {
            tracing::warn!(
                target: "agent",
                seat = %self.target_device_uuid,
                why,
                arm = %arm,
                "the host agent door is configured but NOT ARMED — every request is \
                 refused until the owner issues the pair; run the arm command"
            );
        }
    }
}

/// The two halves, chosen INDEPENDENTLY, over rows the store has already
/// narrowed to this owner's live User-bound capabilities of the two kinds.
///
/// PURE, so its twins can table-drive and property-drive it on every lane.
///
/// # Independently, and why that is the point
///
/// Tag 28 carries no seat, so one live `AgentBrokering` qualifies for every
/// seat the operator ever arms; tag 29 is per-seat. Requiring the two to have
/// been issued together would make "arm seat B" force "disarm seat A", which
/// is exactly the A→B→A story decision 14 is phrased in halves to support.
///
/// # Coverage is the ENGINE's own lattice
///
/// `is_at_most_as_permissive_as` with a required value of exactly
/// `{the seat}` — never a hand-rolled containment test, and never the empty
/// set. An empty `target_device_uuids` is the lattice BOTTOM and is vacuously
/// covered by every `AgentForward` capability, including one minted for a
/// completely different seat. Asking the engine the same question the
/// subsequent `check` will ask is also what makes a selected capability
/// unable to fail that check for coverage.
///
/// # Expiry before the pick, never after
///
/// An expired row is dropped FIRST. Filtering afterwards would let an expired
/// oldest half shadow a live newer one for as long as the expired row exists
/// — the door would refuse while a perfectly good pair sat behind it.
///
/// # Oldest, deterministically, in Rust
///
/// `(issued_at, id)`, compared as a timestamp and a uuid rather than as text:
/// `format_rfc3339` emits variable-width fractional seconds, so the column's
/// lexical order is not its time order. The pick is deterministic so that two
/// requests a millisecond apart name the same pair on their rows.
pub(crate) fn pick_pair(
    rows: &[Capability],
    target: &str,
    now: OffsetDateTime,
) -> Option<(CapabilityId, CapabilityId)> {
    let required = CapabilityGrant::AgentForward {
        target_device_uuids: vec![target.to_owned()],
    };
    let live = || {
        rows.iter()
            .filter(|cap| cap.expires_at.is_none_or(|expiry| expiry > now))
    };
    let presence = oldest(live().filter(|cap| {
        use proxenos_capabilities::Attenuable as _;
        CapabilityGrant::AgentBrokering.is_at_most_as_permissive_as(&cap.grant)
    }))?;
    let forward = oldest(live().filter(|cap| {
        use proxenos_capabilities::Attenuable as _;
        required.is_at_most_as_permissive_as(&cap.grant)
    }))?;
    Some((presence, forward))
}

/// The oldest capability by `(issued_at, id)`; `None` on an empty iterator.
fn oldest<'a>(mut candidates: impl Iterator<Item = &'a Capability>) -> Option<CapabilityId> {
    let mut best = candidates.next()?;
    for cap in candidates {
        if (cap.issued_at, cap.id.0) < (best.issued_at, best.id.0) {
            best = cap;
        }
    }
    Some(best.id)
}
