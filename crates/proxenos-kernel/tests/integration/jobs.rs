// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the async-job dispatch (IPC tags 92–95) over the
//! shared harness — the in-crate mirror of `proxenos-daemon`'s
//! `jobs_e2e.rs`: the submit doors run the SAME connection-free operations
//! as the sync doors, results land in the session-scoped registry, and the
//! status/list reads render them.

#![cfg(unix)]

use crate::handshake::{
    Harness, HarnessSeams, expect_error, find_seeded_cap, open_session, recv_frame,
};
use crate::recipe_launch::{FakeSandboxRegistry, host_proj, recipe};
use prost::Message as _;
use proxenos_kernel::error_codes;
use proxenos_proto::ipc as proto;
use proxenos_recipes::MountRole;
use proxenos_recipes::codec::{mount_role_to_proto, recipe_to_proto};
use std::sync::Arc;
use uuid::Uuid;

/// Poll `job_status` (bounded — the fake-backed operations resolve in
/// milliseconds) until the job leaves `running`, and return its proto.
async fn wait_for_job(
    conn: &mut proxenos_ipc::Connection,
    mut req_id: u64,
    job_id: &str,
) -> proto::JobProto {
    for _ in 0..100 {
        conn.send(&proto::ClientFrame {
            request_id: req_id,
            body: Some(proto::client_frame::Body::JobStatus(
                proto::JobStatusRequest {
                    job_id: job_id.into(),
                },
            )),
        })
        .await
        .unwrap();
        let frame = recv_frame(conn).await;
        let job = match frame.body {
            Some(proto::server_frame::Body::JobStatus(r)) => r.job.expect("job present"),
            other => panic!("expected JobStatus, got {other:?}"),
        };
        if job.state != "running" {
            return job;
        }
        req_id += 1;
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("the job never left running");
}

/// Submit-launch (tag 92) round trip: the job completes, the payload
/// decodes as the sync door's response, and the snapshot carries every
/// field; a second submit against an unknown recipe FAILS with the sync
/// door's exact wire pair; job_list shows both in submission order.
#[tokio::test]
async fn submit_launch_jobs_complete_fail_and_list_in_order() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(HarnessSeams {
        recipe_registry: true,
        sandbox_registry: Some(fake.clone() as Arc<dyn proxenos_sandbox::SandboxRegistry>),
        ..Default::default()
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id: cap.clone(),
                recipe: Some(recipe_to_proto(&recipe("job-recipe"))),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    let recipe_id = match frame.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };

    let submit = |req_id: u64, cap: String, id: String| proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SubmitLaunchRecipe(
            proto::SubmitLaunchRecipeRequest {
                request: Some(proto::LaunchRecipeRequest {
                    capability_id: cap,
                    recipe_id: id,
                    mounts: vec![proto::RecipeLaunchMount {
                        role: mount_role_to_proto(MountRole::Workspace) as i32,
                        host_path: host_proj().to_string_lossy().into_owned(),
                    }],
                }),
            },
        )),
    };

    conn.send(&submit(4, cap.clone(), recipe_id)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    let job_ok = match frame.body {
        Some(proto::server_frame::Body::SubmitLaunchRecipe(r)) => r.job_id,
        other => panic!("expected SubmitLaunchRecipe, got {other:?}"),
    };
    let done = wait_for_job(&mut conn, 10, &job_ok).await;
    assert_eq!(done.state, "completed");
    assert_eq!(done.kind, "recipe_launch");
    assert!(
        !done.submitted_at.is_empty(),
        "snapshot carries submitted_at"
    );
    assert!(!done.finished_at.is_empty(), "snapshot carries finished_at");
    assert!(done.error_code.is_empty());
    let resp = proto::LaunchRecipeResponse::decode(done.result_payload.as_slice())
        .expect("the payload is the sync door's response");
    assert!(!resp.sandbox_id.is_empty());
    assert_eq!(fake.creates.lock().unwrap().len(), 1);

    // Gate-at-execution: the unknown recipe fails INSIDE the job with the
    // sync door's exact wire pair.
    conn.send(&submit(120, cap, Uuid::new_v4().to_string()))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    let job_bad = match frame.body {
        Some(proto::server_frame::Body::SubmitLaunchRecipe(r)) => r.job_id,
        other => panic!("expected SubmitLaunchRecipe, got {other:?}"),
    };
    let failed = wait_for_job(&mut conn, 130, &job_bad).await;
    assert_eq!(failed.state, "failed");
    assert_eq!(failed.error_code, "not_found");
    assert_eq!(failed.error_message, "recipe not found");
    assert!(failed.result_payload.is_empty());

    // job_list: both jobs, submission order.
    conn.send(&proto::ClientFrame {
        request_id: 240,
        body: Some(proto::client_frame::Body::JobList(proto::JobListRequest {})),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::JobList(r)) => {
            assert_eq!(r.jobs.len(), 2);
            assert_eq!(r.jobs[0].id, job_ok, "submission order");
            assert_eq!(r.jobs[1].id, job_bad);
        }
        other => panic!("expected JobList, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// A full session of finished launches, each with a setup command and an
/// install command that printed 1 MiB each: `job_list` sends them all, results
/// included, in one frame. Uncut that is 512 MiB, and the answer would be a
/// closed connection. Each report keeps the end of the output, and the setup's
/// says how much is missing.
#[tokio::test]
async fn a_full_list_of_launches_with_long_setup_output_still_fits_one_frame() {
    const KEPT: usize = 48 * 1024;
    const PRINTED: usize = 1024 * 1024;
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let mut stdout = vec![b'.'; PRINTED];
    stdout.extend_from_slice(b"last line");
    *fake.exec_output.lock().unwrap() = (stdout, b"a warning".to_vec());
    let h = Harness::start_with_seams(HarnessSeams {
        recipe_registry: true,
        sandbox_registry: Some(fake.clone() as Arc<dyn proxenos_sandbox::SandboxRegistry>),
        ..Default::default()
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    let mut chatty = recipe("chatty-setup");
    chatty.agent_instructions = Some(proxenos_recipes::AgentInstructions {
        command: "a chatty install".into(),
        text: None,
        off: false,
    });
    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id: cap.clone(),
                recipe: Some(recipe_to_proto(&chatty)),
            },
        )),
    })
    .await
    .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };

    for index in 0..proxenos_kernel::jobs::SESSION_JOB_CAP as u64 {
        let request_id = 1_000 * (index + 1);
        conn.send(&proto::ClientFrame {
            request_id,
            body: Some(proto::client_frame::Body::SubmitLaunchRecipe(
                proto::SubmitLaunchRecipeRequest {
                    request: Some(proto::LaunchRecipeRequest {
                        capability_id: cap.clone(),
                        recipe_id: recipe_id.clone(),
                        mounts: vec![proto::RecipeLaunchMount {
                            role: mount_role_to_proto(MountRole::Workspace) as i32,
                            host_path: host_proj().to_string_lossy().into_owned(),
                        }],
                    }),
                },
            )),
        })
        .await
        .unwrap();
        let job_id = match recv_frame(&mut conn).await.body {
            Some(proto::server_frame::Body::SubmitLaunchRecipe(r)) => r.job_id,
            other => panic!("expected SubmitLaunchRecipe, got {other:?}"),
        };
        let done = wait_for_job(&mut conn, request_id + 1, &job_id).await;
        assert_eq!(done.state, "completed", "{}", done.error_message);
    }

    conn.send(&proto::ClientFrame {
        request_id: 900_000,
        body: Some(proto::client_frame::Body::JobList(proto::JobListRequest {})),
    })
    .await
    .unwrap();
    let jobs = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::JobList(r)) => r.jobs,
        other => panic!("expected JobList, got {other:?}"),
    };
    assert_eq!(jobs.len(), proxenos_kernel::jobs::SESSION_JOB_CAP);
    for job in &jobs {
        let launched = proto::LaunchRecipeResponse::decode(job.result_payload.as_slice()).unwrap();
        let report =
            proxenos_sandbox::codec::decode_execution_report(&launched.setup_report_payload)
                .unwrap();
        let (stdout, stderr) = (report.stdout.unwrap(), report.stderr.unwrap());
        assert_eq!(stderr, b"a warning");
        assert_eq!(report.stderr_left_out, Some(0));
        assert_eq!(stdout.len() + stderr.len(), KEPT);
        assert!(stdout.ends_with(b"last line"));
        assert_eq!(
            report.stdout_left_out,
            Some((PRINTED + b"last line".len() - stdout.len()) as u64)
        );
        let report = launched.agent_instructions_report.unwrap();
        assert_eq!(report.result, "ran");
        assert_eq!(report.stdout.len() + report.stderr.len(), 1024);
        assert!(report.stdout.ends_with(b"last line"));
    }

    drop(conn);
    h.shutdown().await;
}

/// Submit-calibrate (tag 93): the job runs the calibrate operation at
/// execution — on a registry-less kernel it FAILS with the sync door's
/// `unavailable` pair. Plus the two request refusals shared by the doors.
#[tokio::test]
async fn submit_calibrate_job_fails_like_the_sync_door() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "pool_manage").await;

    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::SubmitCalibratePool(
            proto::SubmitCalibratePoolRequest {
                request: Some(proto::CalibratePoolRequest {
                    capability_id: cap,
                    pool_id: Uuid::new_v4().to_string(),
                }),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    let job_id = match frame.body {
        Some(proto::server_frame::Body::SubmitCalibratePool(r)) => r.job_id,
        other => panic!("expected SubmitCalibratePool, got {other:?}"),
    };
    let failed = wait_for_job(&mut conn, 10, &job_id).await;
    assert_eq!(failed.state, "failed");
    assert_eq!(failed.error_code, "unavailable");
    assert_eq!(failed.error_message, "pool registry not available");

    // The missing embedded request refuses synchronously.
    conn.send(&proto::ClientFrame {
        request_id: 120,
        body: Some(proto::client_frame::Body::SubmitCalibratePool(
            proto::SubmitCalibratePoolRequest { request: None },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 120, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "missing embedded CalibratePoolRequest");

    // Status reads: an unknown job id is not_found; garbage is bad_request.
    conn.send(&proto::ClientFrame {
        request_id: 121,
        body: Some(proto::client_frame::Body::JobStatus(
            proto::JobStatusRequest {
                job_id: Uuid::new_v4().to_string(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 121, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "job not found");

    conn.send(&proto::ClientFrame {
        request_id: 122,
        body: Some(proto::client_frame::Body::JobStatus(
            proto::JobStatusRequest {
                job_id: "nope".into(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 122, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "job_id is not a UUID");

    drop(conn);
    h.shutdown().await;
}
