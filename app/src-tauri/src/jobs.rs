// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Async-job commands + the job watcher — the app's event layer
//! (v1.0/8.4).
//!
//! Submitting returns a job id (tags 92/93); a per-job watcher task
//! then polls `job_status` (tag 94) and emits a [`JOB_CHANGED_EVENT`]
//! Tauri event on every observed state change, so panes update without
//! polling the daemon themselves. Jobs are session-scoped daemon-side
//! (8.2): a disconnect ends every watch — the poll surfaces the wire
//! error and the watcher exits; the frontend clears its job state with
//! the next session for the same reason. No new authority: the submit
//! doors run the sync internals' gates verbatim, daemon-side.

use crate::daemon::DaemonState;
use crate::types::{AgentInstructionsReportView, AppError, JobResultView, JobView};
use prost::Message;
use proxenos_proto::ipc as proto;
use std::time::Duration;
use tauri::{Emitter, Manager};

/// The job-state Tauri event. The frontend listener name lives in
/// `app/src/lib/jobs.svelte.ts` — keep the two in lockstep (the
/// payload type is the codegen'd `JobView`, so only the name can
/// drift).
pub const JOB_CHANGED_EVENT: &str = "job-changed";

/// How often a watcher polls its job. Sub-second keeps the UI honest
/// without crowding the shared session connection.
const POLL_INTERVAL: Duration = Duration::from_millis(750);

/// The most the app shows of each of an install command's two streams. proxd sends
/// 1 KiB of both together, so this cuts nothing of its own.
const INSTALL_OUTPUT_LIMIT: usize = 1024;

/// What a sandbox's command printed, as text: its end, without the control
/// characters that are neither a line break nor a tab.
fn printed(out: &[u8]) -> String {
    let end = &out[out.len().saturating_sub(INSTALL_OUTPUT_LIMIT)..];
    String::from_utf8_lossy(end)
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\n' | '\t'))
        .collect()
}

fn agent_instructions_report_view(
    r: proto::AgentInstructionsReportProto,
) -> AgentInstructionsReportView {
    AgentInstructionsReportView {
        stdout: printed(&r.stdout),
        stderr: printed(&r.stderr),
        result: r.result,
        exit_code: r.exit_code,
        detail: r.detail,
    }
}

/// Project a wire `JobProto` to the pane DTO, decoding the result
/// payload with the sync response codec for its kind (one codec, both
/// doors — the test-client's convention).
fn job_view(j: &proto::JobProto) -> JobView {
    let result = if j.result_payload.is_empty() {
        None
    } else {
        match j.kind.as_str() {
            "pool_calibrate" => proto::CalibratePoolResponse::decode(j.result_payload.as_slice())
                .ok()
                .and_then(|r| r.sample)
                .map(|s| JobResultView::PoolCalibrate {
                    tok_per_s: s.tok_per_s,
                    measured_at_concurrency: s.measured_at_concurrency,
                }),
            "recipe_launch" => proto::LaunchRecipeResponse::decode(j.result_payload.as_slice())
                .ok()
                .map(|r| JobResultView::RecipeLaunch {
                    sandbox_id: r.sandbox_id,
                    agent_instructions_report: r
                        .agent_instructions_report
                        .map(agent_instructions_report_view),
                }),
            // An unknown kind is a daemon newer than the app: state and
            // timestamps still render; the result stays undecoded.
            _ => None,
        }
    };
    let opt = |s: &str| (!s.is_empty()).then(|| s.to_string());
    JobView {
        id: j.id.clone(),
        kind: j.kind.clone(),
        state: j.state.clone(),
        submitted_at: j.submitted_at.clone(),
        finished_at: opt(&j.finished_at),
        error_code: opt(&j.error_code),
        error_message: opt(&j.error_message),
        result,
    }
}

/// Poll `job_id` until terminal, emitting [`JOB_CHANGED_EVENT`] on
/// every state change. Exits silently on disconnect/not-found — jobs
/// are session-scoped, so a vanished job means the session ended.
pub(crate) fn spawn_watch(app: tauri::AppHandle, job_id: String) {
    tauri::async_runtime::spawn(async move {
        let mut last_state = String::new();
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;
            let state = app.state::<DaemonState>();
            let mut slot = state.lock().await;
            let Some(session) = slot.as_mut() else {
                return;
            };
            let resp = session
                .round_trip(proto::client_frame::Body::JobStatus(
                    proto::JobStatusRequest {
                        job_id: job_id.clone(),
                    },
                ))
                .await;
            drop(slot);
            let Ok(proto::server_frame::Body::JobStatus(r)) = resp else {
                return;
            };
            let Some(j) = r.job else {
                return;
            };
            let view = job_view(&j);
            let terminal = view.state != "running";
            if view.state != last_state {
                last_state = view.state.clone();
                let _ = app.emit(JOB_CHANGED_EVENT, &view);
            }
            if terminal {
                return;
            }
        }
    });
}

/// Submit an async pool calibration (tag 93) and watch it. Returns the
/// job id; progress arrives as `job-changed` events.
#[tauri::command]
pub async fn calibrate_submit(
    app: tauri::AppHandle,
    state: tauri::State<'_, DaemonState>,
    pool_id: String,
) -> Result<String, AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let capability_id = session.session_cap("pool_manage").await?;
    let resp = session
        .round_trip(proto::client_frame::Body::SubmitCalibratePool(
            proto::SubmitCalibratePoolRequest {
                request: Some(proto::CalibratePoolRequest {
                    capability_id,
                    pool_id,
                }),
            },
        ))
        .await?;
    let proto::server_frame::Body::SubmitCalibratePool(r) = resp else {
        return Err(AppError::local(
            "io",
            "unexpected response to SubmitCalibratePool",
        ));
    };
    drop(slot);
    spawn_watch(app, r.job_id.clone());
    Ok(r.job_id)
}

/// This session's jobs, submission-ordered (tag 95).
#[tauri::command]
pub async fn jobs_list(state: tauri::State<'_, DaemonState>) -> Result<Vec<JobView>, AppError> {
    let mut slot = state.lock().await;
    let session = slot
        .as_mut()
        .ok_or_else(|| AppError::local("disconnected", "not connected to a daemon"))?;
    let resp = session
        .round_trip(proto::client_frame::Body::JobList(proto::JobListRequest {}))
        .await?;
    let proto::server_frame::Body::JobList(r) = resp else {
        return Err(AppError::local("io", "unexpected response to JobList"));
    };
    Ok(r.jobs.iter().map(job_view).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_job() -> proto::JobProto {
        proto::JobProto {
            id: "j1".into(),
            kind: "pool_calibrate".into(),
            state: "running".into(),
            submitted_at: "2026-06-12T00:00:00Z".into(),
            finished_at: String::new(),
            result_payload: vec![],
            error_code: String::new(),
            error_message: String::new(),
        }
    }

    #[test]
    fn running_job_has_no_result_and_empty_strings_map_to_none() {
        let v = job_view(&base_job());
        assert_eq!(v.state, "running");
        assert!(v.finished_at.is_none());
        assert!(v.error_code.is_none());
        assert!(v.result.is_none());
    }

    #[test]
    fn completed_calibrate_decodes_the_sample() {
        let mut j = base_job();
        j.state = "completed".into();
        j.finished_at = "2026-06-12T00:00:05Z".into();
        j.result_payload = proto::CalibratePoolResponse {
            sample: Some(proxenos_proto::pools::ThroughputSampleProto {
                tok_per_s: 42.5,
                measured_at_concurrency: 1,
            }),
        }
        .encode_to_vec();
        let v = job_view(&j);
        match v.result {
            Some(JobResultView::PoolCalibrate {
                tok_per_s,
                measured_at_concurrency,
            }) => {
                assert_eq!(tok_per_s, 42.5);
                assert_eq!(measured_at_concurrency, 1);
            }
            other => panic!("expected PoolCalibrate result, got {other:?}"),
        }
    }

    fn launch_report(
        report: Option<proto::AgentInstructionsReportProto>,
    ) -> Option<AgentInstructionsReportView> {
        let mut j = base_job();
        j.kind = "recipe_launch".into();
        j.state = "completed".into();
        j.result_payload = proto::LaunchRecipeResponse {
            sandbox_id: "s1".into(),
            agent_instructions_report: report,
            ..Default::default()
        }
        .encode_to_vec();
        match job_view(&j).result {
            Some(JobResultView::RecipeLaunch {
                sandbox_id,
                agent_instructions_report,
            }) => {
                assert_eq!(sandbox_id, "s1");
                agent_instructions_report
            }
            other => panic!("expected RecipeLaunch result, got {other:?}"),
        }
    }

    #[test]
    fn completed_launch_brings_the_instructions_report() {
        assert_eq!(launch_report(None), None);
        let report = proto::AgentInstructionsReportProto {
            result: "failed".into(),
            exit_code: Some(3),
            detail: "why".into(),
            stdout: b"one\n\ttwo".to_vec(),
            stderr: b"three".to_vec(),
        };
        let view = AgentInstructionsReportView {
            result: "failed".into(),
            exit_code: Some(3),
            detail: "why".into(),
            stdout: "one\n\ttwo".into(),
            stderr: "three".into(),
        };
        assert_eq!(launch_report(Some(report)), Some(view));
    }

    /// The sandbox chooses these bytes: the app shows no more than the end, and
    /// nothing in it that is not text.
    #[test]
    fn an_install_commands_output_is_bounded_plain_text() {
        let mut out = vec![b'x'; 5000];
        out.extend_from_slice(b"\x1b[31mred\x07\r\n\xffend");
        let view = launch_report(Some(proto::AgentInstructionsReportProto {
            stdout: out.clone(),
            stderr: out,
            ..Default::default()
        }))
        .unwrap();
        for shown in [view.stdout, view.stderr] {
            assert!(shown.ends_with("x[31mred\n\u{fffd}end"), "{shown:?}");
            assert_eq!(shown.matches('x').count(), 1024 - 15);
        }
    }

    #[test]
    fn failed_job_carries_the_wire_code() {
        let mut j = base_job();
        j.state = "failed".into();
        j.error_code = "not_found".into();
        j.error_message = "no such pool".into();
        let v = job_view(&j);
        assert_eq!(v.error_code.as_deref(), Some("not_found"));
        assert!(v.result.is_none());
    }
}
