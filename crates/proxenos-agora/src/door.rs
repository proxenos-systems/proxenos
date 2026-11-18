// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The snapshot door, as the FIRST RUN'S VEHICLE (join-ceremony plan 2).
//!
//! **Not the approved door.** Plan 2 is not approved; this type exists so the
//! first run can measure a door that refuses and decides. Only test code
//! constructs it: there is no config table, no key name, and nothing in
//! agora's start-up or `main` reaches it. Its protocol name is a parameter
//! (the run's tests pass a placeholder that is not the protocol name), its
//! wire is a placeholder, and its bounds are the caller's numbers.
//!
//! What it does, in the plan's order:
//!
//! 1. One box-wide bound on live door connections ([`DoorBounds::max_conns`]):
//!    over it, the connection is refused before anything is read. One request
//!    per connection, under one read deadline from accept to a complete
//!    request.
//! 2. The request is capped at [`DoorBounds::request_cap`] bytes before any
//!    of it is parsed.
//! 3. The voucher verifies against the pinned issuers (`tier=paid`).
//! 4. The voucher's root names a slot that EXISTS. The door never creates a
//!    slot. "Filled" is the gate's to decide, at step 5 under the decision
//!    lock and again at step 9, after its "still registered" check, so a
//!    slot pruned after this lookup is counted once, as `SlotDetached`.
//! 5. to 9. The slot's staged intake, [`AgoraState::door_gate`](crate::store::AgoraState).
//!
//! Two answers and ONE refusal: "installed" and "already current" are each
//! one byte on the request's stream; every refusal, at every step, is the
//! connection closed with [`REFUSAL_CODE`] and an empty reason, with no
//! stream bytes. Refusals are counted by step in memory; nothing else about a
//! refused submission is kept by this type. The transport keeps its own state
//! (the run measures it).
//!
//! It admits nobody: its endpoint's handshake accepts any endpoint (that is
//! what lets a machine the relay refuses reach it), and nothing it decides
//! touches relay or coordinator admission.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use proxenos_ipc::{
    ConnSide, IrohTransport, KeylessAnswer, MembershipView, MeshConn, MeshId, MeshTransport,
};
use proxenos_mesh_cert::{decode_token, verify_voucher};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::slots::SlotRegistry;
use crate::store::DoorDecision;

/// The application close code of the one refusal (placeholder wire).
pub const REFUSAL_CODE: u32 = 7;
/// The answer byte for "installed" (placeholder wire).
pub const ANSWER_INSTALLED: u8 = 0x01;
/// The answer byte for "already current" (placeholder wire).
pub const ANSWER_ALREADY_CURRENT: u8 = 0x02;
/// How long the door waits for a submitter to close after an answer before
/// closing itself. The permit is held until then.
const ANSWER_LINGER: Duration = Duration::from_secs(2);

/// The step a refusal came from. Counts only, never returned on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum DoorRefusal {
    /// Step 1: the box-wide connection bound was full.
    OverBound,
    /// Step 1: no complete request before the read deadline, or the stream
    /// failed.
    Unread,
    /// Step 2: the request exceeded the cap.
    Oversize,
    /// Step 2: the request's framing did not parse.
    Malformed,
    /// Step 3: the voucher did not decode or verify.
    Voucher,
    /// Step 4: no registered slot for the voucher's root.
    NoSlot,
    /// Step 5: the slot's membership is empty.
    EmptySlot,
    /// Step 5: the slot was detached.
    SlotDetached,
    /// Step 5: identical bytes whose installed set does not name the
    /// submitter.
    CurrentNotNamed,
    /// Step 6: the snapshot did not decode.
    Decode,
    /// Step 7: the epoch was not strictly above the installed epoch, or was
    /// below the floor.
    EarlyEpoch,
    /// Step 8: the standing verification failed (version, authority, the
    /// root's signature, revocation, bindings).
    Verify,
    /// Step 8: the verified candidate does not name the submitter.
    NotNamed,
    /// Step 9: the slot was detached before the decision.
    FinalDetached,
    /// Step 9: the slot was emptied before the decision.
    FinalEmpty,
    /// Step 9: another install made these bytes current, and its set does not
    /// name the submitter.
    FinalCurrentNotNamed,
    /// Step 9: the candidate no longer clears the installed epoch or floor.
    FinalEpoch,
}

impl DoorRefusal {
    /// Every step, in order (the counters' index).
    pub const ALL: [Self; 17] = [
        Self::OverBound,
        Self::Unread,
        Self::Oversize,
        Self::Malformed,
        Self::Voucher,
        Self::NoSlot,
        Self::EmptySlot,
        Self::SlotDetached,
        Self::CurrentNotNamed,
        Self::Decode,
        Self::EarlyEpoch,
        Self::Verify,
        Self::NotNamed,
        Self::FinalDetached,
        Self::FinalEmpty,
        Self::FinalCurrentNotNamed,
        Self::FinalEpoch,
    ];
}

/// The door's numbers. Every one is the caller's: the run measures them.
#[derive(Debug, Clone)]
pub struct DoorBounds {
    /// Bytes per request, checked before any parse.
    pub request_cap: usize,
    /// From accept to a complete request.
    pub read_deadline: Duration,
    /// Live door connections on the box.
    pub max_conns: usize,
}

/// A clock in unix seconds, sampled ONCE per submission.
pub type DoorClock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Counts, by step and by answer. RAM only; no submitter, address, root or
/// request bytes.
#[derive(Debug, Default)]
pub struct DoorCounters {
    refused: [AtomicU64; DoorRefusal::ALL.len()],
    installed: AtomicU64,
    already_current: AtomicU64,
}

impl DoorCounters {
    fn refuse(&self, step: DoorRefusal) {
        self.refused[step as usize].fetch_add(1, Ordering::Relaxed);
    }

    /// Refusals counted at `step`.
    pub fn refused(&self, step: DoorRefusal) -> u64 {
        self.refused[step as usize].load(Ordering::Relaxed)
    }

    /// Refusals at every step.
    pub fn refused_total(&self) -> u64 {
        self.refused.iter().map(|c| c.load(Ordering::Relaxed)).sum()
    }

    /// "Installed" answers.
    pub fn installed(&self) -> u64 {
        self.installed.load(Ordering::Relaxed)
    }

    /// "Already current" answers.
    pub fn already_current(&self) -> u64 {
        self.already_current.load(Ordering::Relaxed)
    }
}

/// The door endpoint's transport admission: any handshake. A machine the
/// relay refuses must be able to reach the door; the door's own steps carry
/// its security, never who connected. It names its exemption from the keyless
/// rule (coordinator-roles part 1) and answers that question as it answers
/// membership: anyone.
#[derive(Debug)]
pub struct AdmitAny;

impl MembershipView for AdmitAny {
    fn admits(&self, _id: &MeshId) -> bool {
        true
    }

    fn keyless_answer(&self, _: &MeshId, _: &[u8], _: ConnSide, _: &MeshId) -> KeylessAnswer {
        KeylessAnswer::Exempt
    }
}

/// The door. See the module docs.
pub struct SnapshotDoor {
    registry: Arc<SlotRegistry>,
    issuers: Vec<Vec<u8>>,
    bounds: DoorBounds,
    clock: DoorClock,
    permits: Arc<Semaphore>,
    counters: Arc<DoorCounters>,
}

impl SnapshotDoor {
    /// A door over `registry`, verifying vouchers against `issuers`.
    pub fn new(
        registry: Arc<SlotRegistry>,
        issuers: Vec<Vec<u8>>,
        bounds: DoorBounds,
        clock: DoorClock,
    ) -> Arc<Self> {
        Arc::new(Self {
            permits: Arc::new(Semaphore::new(bounds.max_conns)),
            registry,
            issuers,
            bounds,
            clock,
            counters: Arc::new(DoorCounters::default()),
        })
    }

    /// The counters.
    pub fn counters(&self) -> &DoorCounters {
        &self.counters
    }

    /// Free connection permits (`max_conns` when idle).
    pub fn available_permits(&self) -> usize {
        self.permits.available_permits()
    }

    /// Serve `transport` until `shutdown` or the endpoint closes. The caller
    /// binds the endpoint; its form (the coordinator's key or the door's own)
    /// is the caller's.
    pub async fn serve(
        self: Arc<Self>,
        transport: Arc<IrohTransport>,
        shutdown: CancellationToken,
    ) {
        let mut tasks: JoinSet<()> = JoinSet::new();
        loop {
            while tasks.try_join_next().is_some() {}
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => break,
                res = transport.accept() => match res {
                    Ok(conn) => match self.permits.clone().try_acquire_owned() {
                        Ok(permit) => {
                            tasks.spawn(self.clone().handle(Arc::from(conn), permit));
                        }
                        Err(_) => {
                            self.counters.refuse(DoorRefusal::OverBound);
                            conn.close(REFUSAL_CODE, b"");
                        }
                    },
                    Err(_) => break,
                },
            }
        }
        tasks.abort_all();
        while tasks.join_next().await.is_some() {}
    }

    /// One connection. The permit is dropped when this returns, on every
    /// path.
    async fn handle(self: Arc<Self>, conn: Arc<dyn MeshConn>, _permit: OwnedSemaphorePermit) {
        let submitter = conn.peer_id();
        let read = tokio::time::timeout(self.bounds.read_deadline, async {
            let mut stream = conn
                .accept_stream()
                .await
                .map_err(|_| DoorRefusal::Unread)?;
            let mut body = Vec::new();
            (&mut stream)
                .take(self.bounds.request_cap as u64 + 1)
                .read_to_end(&mut body)
                .await
                .map_err(|_| DoorRefusal::Unread)?;
            if body.len() > self.bounds.request_cap {
                return Err(DoorRefusal::Oversize);
            }
            Ok((stream, body))
        })
        .await;
        let (mut stream, body) = match read {
            Ok(Ok(read)) => read,
            Ok(Err(step)) => return self.refuse(&*conn, step),
            Err(_) => return self.refuse(&*conn, DoorRefusal::Unread),
        };
        let answer = match self.decide(submitter, &body) {
            Ok(answer) => answer,
            Err(step) => return self.refuse(&*conn, step),
        };
        let _ = stream.write_all(&[answer]).await;
        let _ = stream.shutdown().await;
        let _ = tokio::time::timeout(ANSWER_LINGER, conn.closed()).await;
        conn.close(0, b"");
    }

    fn refuse(&self, conn: &dyn MeshConn, step: DoorRefusal) {
        self.counters.refuse(step);
        conn.close(REFUSAL_CODE, b"");
    }

    /// Steps 2 to 9 on a complete, capped request; the answer byte or the
    /// refusing step.
    pub fn decide(&self, submitter: [u8; 32], body: &[u8]) -> Result<u8, DoorRefusal> {
        let now = (self.clock)();
        let (voucher, snapshot) = split_request(body).ok_or(DoorRefusal::Malformed)?;
        let voucher = std::str::from_utf8(voucher)
            .ok()
            .and_then(|token| decode_token(token).ok())
            .ok_or(DoorRefusal::Voucher)?;
        let issuers: Vec<&[u8]> = self.issuers.iter().map(Vec::as_slice).collect();
        let verified = verify_voucher(&voucher, &issuers, now).map_err(|_| DoorRefusal::Voucher)?;
        let slot = self
            .registry
            .resolve_by_authority(verified.root_pub_sec1())
            .ok_or(DoorRefusal::NoSlot)?;
        match slot.door_offer(snapshot, submitter, now) {
            DoorDecision::Installed { .. } => {
                self.counters.installed.fetch_add(1, Ordering::Relaxed);
                Ok(ANSWER_INSTALLED)
            }
            DoorDecision::AlreadyCurrent => {
                self.counters
                    .already_current
                    .fetch_add(1, Ordering::Relaxed);
                Ok(ANSWER_ALREADY_CURRENT)
            }
            DoorDecision::Refused(step) => Err(step),
        }
    }
}

/// The placeholder request: a big-endian `u16` voucher length, the voucher
/// token's bytes, then the snapshot's bytes to the end (the submitter's half
/// lives in the run's tests).
fn split_request(body: &[u8]) -> Option<(&[u8], &[u8])> {
    let (len, rest) = body.split_first_chunk::<2>()?;
    let len = usize::from(u16::from_be_bytes(*len));
    (rest.len() >= len).then(|| rest.split_at(len))
}
