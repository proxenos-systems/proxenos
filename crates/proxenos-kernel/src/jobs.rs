// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! In-daemon async-job registry (v1.0/8.2 — `future/0018` resolved).
//!
//! Submit → job id → status poll, built once and generically for the
//! two recorded long RPCs (`recipe_launch`, `calibrate_pool`). The
//! registry stores only bookkeeping: the job *body* is the same
//! connection-free operation the sync door runs (capability gates
//! included — jobs add no authority and no audit kinds), spawned as a
//! tokio task by the dispatch submit handlers, which call
//! [`JobRegistry::complete`] with the result.
//!
//! Recorded limitations (phase-8 design-notes decision 4): in-memory
//! (nothing survives daemon restart), session-scoped visibility
//! (another session's job id reads as absent — the opacity rule), and
//! entries drop at session close: a running launch is stopped as the sync
//! door's launch is (it stops before its first pre-issue, minting nothing,
//! or before its create, revoking what it minted, or its setup command or
//! ready wait ends; a prepared harness folder stays, as after a create
//! refusal, and a create already under way runs to its end,
//! `owed/release-readiness/t13/22`), and the capability engine refuses any
//! grant it would still mint for the closed session
//! (`owed/release-readiness/t13/11`), so an unreachable result is coherent,
//! not a leak.

use proxenos_sandbox::{ExecStop, ExecStopCause};
use proxenos_types::{JobId, SessionId};
use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use time::OffsetDateTime;
use uuid::Uuid;

/// Wire-shaped failure of a job: one of the **eight append-only IPC
/// error codes** plus the same message the sync door would have
/// answered. Jobs introduce no new codes.
#[derive(Debug, Clone)]
pub struct JobFailure {
    /// One of `crate::error_codes::*`.
    pub code: &'static str,
    /// Human-readable detail (the sync door's error message).
    pub message: String,
}

impl From<(&'static str, String)> for JobFailure {
    fn from((code, message): (&'static str, String)) -> Self {
        Self { code, message }
    }
}

/// Job lifecycle states. The wire discriminants
/// ([`job_state_str`]) are append-only. There is no `queued`: the
/// task spawns at submit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    /// The spawned task has not finished.
    Running,
    /// Finished successfully; the snapshot carries the encoded sync
    /// response message.
    Completed,
    /// Finished with the wire error the sync door would have sent.
    Failed,
}

/// Append-only wire discriminants for [`JobState`]
/// (`JobProto.state`).
pub fn job_state_str(state: JobState) -> &'static str {
    match state {
        JobState::Running => "running",
        JobState::Completed => "completed",
        JobState::Failed => "failed",
    }
}

/// One job's status, as `job_status` / `job_list` report it.
#[derive(Debug, Clone)]
pub struct JobSnapshot {
    /// Daemon-allocated id (UUID, the house id family).
    pub id: JobId,
    /// Append-only kind discriminant: `"recipe_launch"` |
    /// `"pool_calibrate"` (matching the credential resolve-consumer
    /// naming).
    pub kind: &'static str,
    /// Current state.
    pub state: JobState,
    /// When the submit was accepted.
    pub submitted_at: OffsetDateTime,
    /// When the task finished; `None` while running.
    pub finished_at: Option<OffsetDateTime>,
    /// The SYNC response message for the kind, prost-encoded. Empty
    /// unless `Completed`.
    pub result_payload: Vec<u8>,
    /// The failure, when `Failed`.
    pub failure: Option<JobFailure>,
}

struct JobRow {
    kind: &'static str,
    state: JobState,
    submitted_at: OffsetDateTime,
    finished_at: Option<OffsetDateTime>,
    result_payload: Vec<u8>,
    failure: Option<JobFailure>,
    /// The job's stop, fired at session close while it runs.
    stop: Option<ExecStop>,
}

/// Per-session ring cap. Finished jobs are evicted oldest-first once
/// a session exceeds it; running jobs are never evicted — a ring full
/// of running jobs refuses new submits (the `unavailable` backstop,
/// not a silent drop).
pub const SESSION_JOB_CAP: usize = 256;

/// A submit refused because the session's ring holds
/// [`SESSION_JOB_CAP`] running jobs.
#[derive(Debug)]
pub struct JobRegistryFull;

#[derive(Default)]
struct SessionJobs {
    /// Submission order (eviction scans oldest-first).
    order: VecDeque<JobId>,
    rows: HashMap<JobId, JobRow>,
}

/// The in-memory registry. One per kernel; lives on
/// [`crate::Kernel::jobs`].
#[derive(Debug, Default)]
pub struct JobRegistry {
    inner: Mutex<HashMap<SessionId, SessionJobs>>,
}

impl std::fmt::Debug for SessionJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionJobs")
            .field("jobs", &self.rows.len())
            .finish()
    }
}

impl JobRegistry {
    /// Fresh, empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a new `Running` job for `session`. Evicts the oldest
    /// finished job if the session is at cap; refuses if every slot
    /// is still running. [`Self::drop_session`] fires `stop` if the job
    /// is still running then.
    pub fn submit(
        &self,
        session: SessionId,
        kind: &'static str,
        stop: Option<ExecStop>,
    ) -> Result<JobId, JobRegistryFull> {
        let mut inner = self.inner.lock().expect("job registry mutex poisoned");
        let jobs = inner.entry(session).or_default();
        if jobs.rows.len() >= SESSION_JOB_CAP {
            let evictable = jobs
                .order
                .iter()
                .position(|id| {
                    jobs.rows
                        .get(id)
                        .is_some_and(|r| r.state != JobState::Running)
                })
                .ok_or(JobRegistryFull)?;
            if let Some(id) = jobs.order.remove(evictable) {
                jobs.rows.remove(&id);
            }
        }
        let id = JobId(Uuid::new_v4());
        jobs.order.push_back(id);
        jobs.rows.insert(
            id,
            JobRow {
                kind,
                state: JobState::Running,
                submitted_at: OffsetDateTime::now_utc(),
                finished_at: None,
                result_payload: Vec::new(),
                failure: None,
                stop,
            },
        );
        Ok(id)
    }

    /// Record a job's outcome. A no-op if the session's jobs were
    /// already dropped (session closed while the task ran — the
    /// result is unreachable by design).
    pub fn complete(&self, session: SessionId, id: JobId, outcome: Result<Vec<u8>, JobFailure>) {
        let mut inner = self.inner.lock().expect("job registry mutex poisoned");
        let Some(jobs) = inner.get_mut(&session) else {
            return;
        };
        let Some(row) = jobs.rows.get_mut(&id) else {
            return;
        };
        row.finished_at = Some(OffsetDateTime::now_utc());
        // A finished job has nothing left to stop.
        row.stop = None;
        match outcome {
            Ok(payload) => {
                row.state = JobState::Completed;
                row.result_payload = payload;
            }
            Err(failure) => {
                row.state = JobState::Failed;
                row.failure = Some(failure);
            }
        }
    }

    /// Session-scoped lookup: `None` for unknown ids AND for other
    /// sessions' jobs (indistinguishable — the opacity rule).
    pub fn get(&self, session: SessionId, id: JobId) -> Option<JobSnapshot> {
        let inner = self.inner.lock().expect("job registry mutex poisoned");
        let row = inner.get(&session)?.rows.get(&id)?;
        Some(snapshot(id, row))
    }

    /// The session's jobs, submission order.
    pub fn list(&self, session: SessionId) -> Vec<JobSnapshot> {
        let inner = self.inner.lock().expect("job registry mutex poisoned");
        let Some(jobs) = inner.get(&session) else {
            return Vec::new();
        };
        jobs.order
            .iter()
            .filter_map(|id| jobs.rows.get(id).map(|r| snapshot(*id, r)))
            .collect()
    }

    /// Drop every job of `session` (called at session close, before the
    /// session's revoke). A running job's stop fires with `cause`, the one
    /// the teardown chose for the close; the task finishes on its own and its
    /// eventual [`Self::complete`] no-ops.
    pub fn drop_session(&self, session: SessionId, cause: ExecStopCause) {
        let dropped = self
            .inner
            .lock()
            .expect("job registry mutex poisoned")
            .remove(&session);
        // Only a running job still holds its stop (`complete` clears it).
        for stop in dropped
            .into_iter()
            .flat_map(|jobs| jobs.rows.into_values())
            .filter_map(|row| row.stop)
        {
            stop.stop(cause);
        }
    }
}

fn snapshot(id: JobId, row: &JobRow) -> JobSnapshot {
    JobSnapshot {
        id,
        kind: row.kind,
        state: row.state,
        submitted_at: row.submitted_at,
        finished_at: row.finished_at,
        result_payload: row.result_payload.clone(),
        failure: row.failure.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> SessionId {
        SessionId(Uuid::new_v4())
    }

    #[test]
    fn job_state_strs_are_the_append_only_discriminants() {
        assert_eq!(job_state_str(JobState::Running), "running");
        assert_eq!(job_state_str(JobState::Completed), "completed");
        assert_eq!(job_state_str(JobState::Failed), "failed");
    }

    #[test]
    fn submit_get_list_round_trip() {
        let reg = JobRegistry::new();
        let s = session();
        let id = reg.submit(s, "pool_calibrate", None).unwrap();

        let snap = reg.get(s, id).expect("own job visible");
        assert_eq!(snap.state, JobState::Running);
        assert_eq!(snap.kind, "pool_calibrate");
        assert!(snap.finished_at.is_none());

        reg.complete(s, id, Ok(vec![1, 2, 3]));
        let snap = reg.get(s, id).unwrap();
        assert_eq!(snap.state, JobState::Completed);
        assert_eq!(snap.result_payload, vec![1, 2, 3]);
        assert!(snap.finished_at.is_some());

        let listed = reg.list(s);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, id);
    }

    #[test]
    fn failure_carries_the_wire_code() {
        let reg = JobRegistry::new();
        let s = session();
        let id = reg.submit(s, "recipe_launch", None).unwrap();
        reg.complete(
            s,
            id,
            Err(("not_found", "recipe not found".to_string()).into()),
        );
        let snap = reg.get(s, id).unwrap();
        assert_eq!(snap.state, JobState::Failed);
        let failure = snap.failure.expect("failure recorded");
        assert_eq!(failure.code, "not_found");
        assert_eq!(failure.message, "recipe not found");
        assert!(snap.result_payload.is_empty());
    }

    #[test]
    fn other_sessions_jobs_are_invisible() {
        let reg = JobRegistry::new();
        let (a, b) = (session(), session());
        let id = reg.submit(a, "pool_calibrate", None).unwrap();
        // The opacity rule: b sees neither status nor listing.
        assert!(reg.get(b, id).is_none());
        assert!(reg.list(b).is_empty());
    }

    #[test]
    fn eviction_drops_oldest_finished_never_running() {
        let reg = JobRegistry::new();
        let s = session();
        // Fill to cap: one running job first, the rest completed.
        let running = reg.submit(s, "pool_calibrate", None).unwrap();
        let mut finished = Vec::new();
        for _ in 1..SESSION_JOB_CAP {
            let id = reg.submit(s, "pool_calibrate", None).unwrap();
            reg.complete(s, id, Ok(vec![]));
            finished.push(id);
        }
        assert_eq!(reg.list(s).len(), SESSION_JOB_CAP);

        // One over cap: the OLDEST FINISHED job is evicted; the older
        // running job survives.
        let extra = reg.submit(s, "pool_calibrate", None).unwrap();
        assert_eq!(reg.list(s).len(), SESSION_JOB_CAP);
        assert!(reg.get(s, running).is_some(), "running never evicted");
        assert!(reg.get(s, finished[0]).is_none(), "oldest finished evicted");
        assert!(reg.get(s, extra).is_some());
    }

    #[test]
    fn full_of_running_refuses_submit() {
        let reg = JobRegistry::new();
        let s = session();
        for _ in 0..SESSION_JOB_CAP {
            reg.submit(s, "pool_calibrate", None).unwrap();
        }
        assert!(
            reg.submit(s, "pool_calibrate", None).is_err(),
            "a ring full of running jobs must refuse, not evict"
        );
    }

    #[test]
    fn drop_session_clears_and_late_complete_noops() {
        let reg = JobRegistry::new();
        let s = session();
        let id = reg.submit(s, "recipe_launch", None).unwrap();
        reg.drop_session(s, ExecStopCause::ClientDisconnected);
        assert!(reg.get(s, id).is_none());
        // The detached task's completion lands nowhere — and must not
        // resurrect the session's table.
        reg.complete(s, id, Ok(vec![9]));
        assert!(reg.get(s, id).is_none());
        assert!(reg.list(s).is_empty());
    }

    /// `owed/release-readiness/t13/11`: the close fires every running job's
    /// stop with `ClientDisconnected`; a finished job's and another
    /// session's stay unfired.
    #[tokio::test]
    async fn drop_session_stops_only_its_running_jobs() {
        let reg = JobRegistry::new();
        let (s, other) = (session(), session());
        let running = ExecStop::new();
        let finished = ExecStop::new();
        let elsewhere = ExecStop::new();
        reg.submit(s, "recipe_launch", Some(running.clone()))
            .unwrap();
        let done = reg
            .submit(s, "recipe_launch", Some(finished.clone()))
            .unwrap();
        reg.complete(s, done, Ok(Vec::new()));
        reg.submit(s, "pool_calibrate", None).unwrap();
        reg.submit(other, "recipe_launch", Some(elsewhere.clone()))
            .unwrap();

        reg.drop_session(s, ExecStopCause::ClientDisconnected);
        assert!(running.is_stopped());
        assert_eq!(running.stopped().await, ExecStopCause::ClientDisconnected);
        assert!(!finished.is_stopped(), "a finished job is left alone");
        assert!(!elsewhere.is_stopped(), "another session's job runs on");
    }
}
