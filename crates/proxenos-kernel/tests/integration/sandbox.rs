// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the sandbox dispatch handlers (IPC tags 40–45,
//! attach 91, network events 61) over the shared harness with the extended
//! `FakeSandboxRegistry` — the in-crate mirror of `proxenos-daemon`'s
//! `sandbox_e2e.rs`. Every attach refusal at the first check is covered here.
//! An attach that succeeds, and what ends it, is in `sandbox_attach.rs` and in
//! the relay's unit pins (`dispatch::sandbox::tests`), each over a real
//! `LiveControlChannel`.

#![cfg(unix)]

use crate::handshake::{
    Harness, HarnessSeams, expect_error, issue_capability_frame, open_session, recv_frame,
    seed_user_b,
};
use crate::recipe_launch::FakeSandboxRegistry;
use crate::ssh::{await_checked_summaries, denied_reasons};
use prost::Message as _;
use proxenos_capabilities::{CapabilityBinding, CapabilityGrant, IsolationTier};
use proxenos_kernel::error_codes;
use proxenos_proto::ipc as proto;
use proxenos_sandbox::{
    ExecCommand, NetworkConnectionRow, NetworkingMode, ResourceLimits, Sandbox, SandboxKind,
    SandboxKindRequest, SandboxSpec, WasiFeatures, codec as sandbox_codec,
};
use proxenos_types::{CapabilityId, SandboxId, SessionId, TaskId, UserId};
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

fn limits() -> ResourceLimits {
    ResourceLimits {
        memory_bytes: 64 * 1024 * 1024,
        cpu_millicores: 500,
        pids_max: Some(64),
        wall_time: Duration::from_secs(60),
        wasm_fuel: None,
        wasm_epoch_deadline_ms: None,
    }
}

fn spec(name_hint: &str) -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::NativeVm,
        limits: limits(),
        mounts: vec![],
        env: vec![],
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: vec![],
            env_vars: vec![],
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: "wire-sandbox".into(),
        recipe_id: String::new(),
        recipe_content_hash: String::new(),
        name_hint: name_hint.into(),
    }
}

pub(crate) fn create_frame(
    req_id: u64,
    lifecycle_cap: &str,
    np_cap: &str,
    name: &str,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SandboxCreate(
            proto::SandboxCreateRequest {
                spec_payload: sandbox_codec::encode_spec(&spec(name)),
                owning_task: String::new(),
                lifecycle_capability_id: lifecycle_cap.into(),
                network_policy_capability_id: np_cap.into(),
            },
        )),
    }
}

pub(crate) async fn wire_issue(
    conn: &mut proxenos_ipc::Connection,
    req_id: u64,
    grant: &CapabilityGrant,
    label: &str,
) -> String {
    conn.send(&issue_capability_frame(req_id, grant, "session", "", label))
        .await
        .unwrap();
    let frame = recv_frame(conn).await;
    match frame.body {
        Some(proto::server_frame::Body::IssueCapability(r)) => r.capability_id,
        other => panic!("expected IssueCapability, got {other:?}"),
    }
}

pub(crate) fn lifecycle_grant() -> CapabilityGrant {
    CapabilityGrant::SandboxLifecycle {
        allowed_tiers: vec![IsolationTier::SeparateKernel],
        allow_writable_binds: true,
    }
}

pub(crate) fn sandbox_seams(fake: Arc<FakeSandboxRegistry>) -> HarnessSeams {
    HarnessSeams {
        sandbox_registry: Some(fake as Arc<dyn proxenos_sandbox::SandboxRegistry>),
        ..Default::default()
    }
}

/// Every sandbox door on a registry-less kernel answers `unavailable` by
/// name — and, mutation-wise, proves each handler ANSWERS at all (a
/// stubbed body sends nothing and trips the bounded recv).
#[tokio::test]
async fn every_door_is_unavailable_without_a_registry() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    // Create authorizes BEFORE the availability guard (an unauthorized
    // caller must never learn whether this host has a backend), so its
    // entry needs a real lifecycle capability to reach the guard.
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;

    let bodies: Vec<proto::client_frame::Body> = vec![
        proto::client_frame::Body::SandboxCreate(proto::SandboxCreateRequest {
            spec_payload: sandbox_codec::encode_spec(&spec("x")),
            owning_task: String::new(),
            lifecycle_capability_id: lifecycle,
            network_policy_capability_id: String::new(),
        }),
        proto::client_frame::Body::SandboxDestroy(proto::SandboxDestroyRequest {
            sandbox_id: Uuid::new_v4().to_string(),
            reason: "t".into(),
            lifecycle_capability_id: Uuid::new_v4().to_string(),
        }),
        proto::client_frame::Body::SandboxSignal(proto::SandboxSignalRequest {
            sandbox_id: Uuid::new_v4().to_string(),
            signal: "term".into(),
            lifecycle_capability_id: Uuid::new_v4().to_string(),
        }),
        proto::client_frame::Body::SandboxList(proto::SandboxListRequest {
            include_terminated: false,
        }),
        proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
            sandbox_id: Uuid::new_v4().to_string(),
        }),
        proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
            sandbox_id: Uuid::new_v4().to_string(),
            command_payload: vec![],
            exec_capability_id: Uuid::new_v4().to_string(),
        }),
        proto::client_frame::Body::SandboxAttach(proto::SandboxAttachRequest {
            sandbox_id: Uuid::new_v4().to_string(),
            exec_capability_id: Uuid::new_v4().to_string(),
            argv: vec!["sh".into()],
            env: vec![],
            working_dir: String::new(),
            rows: 0,
            cols: 0,
            term: String::new(),
        }),
        proto::client_frame::Body::ListRecentNetworkEvents(proto::ListRecentNetworkEventsRequest {
            sandbox_id: String::new(),
            limit: 0,
            after_event_id: String::new(),
        }),
    ];
    for (i, body) in bodies.into_iter().enumerate() {
        let req_id = 10 + i as u64;
        conn.send(&proto::ClientFrame {
            request_id: req_id,
            body: Some(body),
        })
        .await
        .unwrap();
        let msg = expect_error(&mut conn, req_id, error_codes::UNAVAILABLE).await;
        assert_eq!(msg, "sandbox backend not available on this host");
    }

    drop(conn);
    h.shutdown().await;
}

/// The create door: a happy create, then the sandbox_create.rs
/// non-egress refusal pair (a supplied network-policy capability id on a
/// None-mode spec is an evidently-confused client), and both decode
/// refusals.
#[tokio::test]
async fn create_happy_path_and_refusals() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;

    conn.send(&create_frame(3, &lifecycle, "", "happy"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => {
            assert!(!r.sandbox_id.is_empty());
            assert_eq!(r.effective_cpu_millicores, 500);
        }
        other => panic!("expected SandboxCreate, got {other:?}"),
    }
    assert_eq!(fake.creates.lock().unwrap().len(), 1);

    // sandbox_create.rs's non-egress arm: a supplied np-cap id refuses…
    conn.send(&create_frame(
        4,
        &lifecycle,
        &Uuid::new_v4().to_string(),
        "confused",
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::BAD_REQUEST).await;
    assert_eq!(
        msg,
        "network_policy_capability_id is only valid for a DnsAllowList sandbox"
    );
    assert_eq!(fake.creates.lock().unwrap().len(), 1, "nothing created");

    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::SandboxCreate(
            proto::SandboxCreateRequest {
                spec_payload: b"garbage".to_vec(),
                owning_task: String::new(),
                lifecycle_capability_id: lifecycle.clone(),
                network_policy_capability_id: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "spec_payload could not be decoded");

    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::SandboxCreate(
            proto::SandboxCreateRequest {
                spec_payload: sandbox_codec::encode_spec(&spec("bad-task")),
                owning_task: "not-a-uuid".into(),
                lifecycle_capability_id: lifecycle,
                network_policy_capability_id: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "owning_task must be a task UUID or empty");

    drop(conn);
    h.shutdown().await;
}

/// Plant user B's sandbox in the fake (a `CapabilityCheckPass` cannot be
/// built outside the engine, so it cannot arrive through `create`).
fn plant_b_sandbox(fake: &FakeSandboxRegistry, b_user: UserId, b_session: SessionId) -> SandboxId {
    let id = SandboxId(Uuid::new_v4());
    fake.insert_sandbox(Sandbox {
        recipe_content_hash: String::new(),
        id,
        kind: SandboxKind::NativeLinuxVm,
        name: "b-box-0".into(),
        owner_user: b_user,
        owning_task: None::<TaskId>,
        created_by_session: b_session,
        authorizing_capability: CapabilityId(Uuid::new_v4()),
        created_at: time::OffsetDateTime::now_utc(),
        terminated_at: None,
        termination_reason: None,
        limits: limits(),
    });
    id
}

/// gortyn/3.2 (PRD decision 9, P3-14b): `SandboxSummary.recipe_content_hash`
/// (tag 13) answers the launch hash on BOTH Get and List — projected by
/// `sandbox_to_summary` from the registry's lifecycle view — and a raw
/// create reads empty. The launched sandbox is planted in the fake with
/// its hash exactly as a backend copies it from the spec at create.
#[tokio::test]
async fn sandbox_summary_carries_the_recipe_hash_on_get_and_list() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;

    conn.send(&create_frame(3, &lifecycle, "", "raw"))
        .await
        .unwrap();
    let raw_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => r.sandbox_id,
        other => panic!("expected SandboxCreate, got {other:?}"),
    };
    let (owner, session) = {
        let planted = fake.sandboxes.lock().unwrap();
        (planted[0].owner_user, planted[0].created_by_session)
    };
    let hash = "b".repeat(64);
    let launched_id = SandboxId(Uuid::new_v4());
    fake.insert_sandbox(Sandbox {
        id: launched_id,
        kind: SandboxKind::NativeLinuxVm,
        name: "launched-0".into(),
        owner_user: owner,
        owning_task: None::<TaskId>,
        created_by_session: session,
        authorizing_capability: CapabilityId(Uuid::new_v4()),
        created_at: time::OffsetDateTime::now_utc(),
        terminated_at: None,
        termination_reason: None,
        limits: limits(),
        recipe_content_hash: hash.clone(),
    });

    for (request_id, sandbox_id, expected) in [
        (4u64, launched_id.to_string(), hash.clone()),
        (5u64, raw_id.clone(), String::new()),
    ] {
        conn.send(&proto::ClientFrame {
            request_id,
            body: Some(proto::client_frame::Body::SandboxGet(
                proto::SandboxGetRequest {
                    sandbox_id: sandbox_id.clone(),
                },
            )),
        })
        .await
        .unwrap();
        match recv_frame(&mut conn).await.body {
            Some(proto::server_frame::Body::SandboxGet(r)) => {
                let s = r.sandbox.expect("summary present");
                assert_eq!(s.id, sandbox_id);
                assert_eq!(s.recipe_content_hash, expected, "Get {sandbox_id}");
            }
            other => panic!("expected SandboxGet, got {other:?}"),
        }
    }

    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::SandboxList(
            proto::SandboxListRequest {
                include_terminated: false,
            },
        )),
    })
    .await
    .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::SandboxList(r)) => {
            let by_id: std::collections::BTreeMap<String, String> = r
                .sandboxes
                .iter()
                .map(|s| (s.id.clone(), s.recipe_content_hash.clone()))
                .collect();
            assert_eq!(by_id.len(), 2);
            assert_eq!(by_id[&launched_id.to_string()], hash);
            assert_eq!(by_id[&raw_id], "");
        }
        other => panic!("expected SandboxList, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// get/list/destroy/signal/exec on an OWN sandbox, and the ownership
/// opacity on every one of those doors for user B's EXISTING sandbox.
#[tokio::test]
async fn lifecycle_doors_work_for_the_owner_and_stay_opaque_across_users() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;

    conn.send(&create_frame(3, &lifecycle, "", "mine"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    let my_id = match frame.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => r.sandbox_id,
        other => panic!("expected SandboxCreate, got {other:?}"),
    };

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::SandboxGet(
            proto::SandboxGetRequest {
                sandbox_id: my_id.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::SandboxGet(r)) => {
            let s = r.sandbox.expect("summary present");
            assert_eq!(s.id, my_id);
            assert_eq!(s.name, "mine-0");
            assert!(!s.owner_user.is_empty());
            assert!(!s.created_at.is_empty());
            assert_eq!(s.memory_bytes, 64 * 1024 * 1024);
            assert_eq!(s.cpu_millicores, 500);
        }
        other => panic!("expected SandboxGet, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::SandboxList(
            proto::SandboxListRequest {
                include_terminated: false,
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::SandboxList(r)) => {
            assert_eq!(r.sandboxes.len(), 1);
            assert_eq!(r.sandboxes[0].id, my_id);
        }
        other => panic!("expected SandboxList, got {other:?}"),
    }

    // Signal: happy + the six-name grammar refusal.
    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::SandboxSignal(
            proto::SandboxSignalRequest {
                sandbox_id: my_id.clone(),
                signal: "term".into(),
                lifecycle_capability_id: lifecycle.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::SandboxSignal(_))
    ));
    assert_eq!(fake.signals.lock().unwrap().len(), 1);

    conn.send(&proto::ClientFrame {
        request_id: 7,
        body: Some(proto::client_frame::Body::SandboxSignal(
            proto::SandboxSignalRequest {
                sandbox_id: my_id.clone(),
                signal: "sigterm".into(),
                lifecycle_capability_id: lifecycle.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::BAD_REQUEST).await;
    assert_eq!(
        msg,
        "signal must be one of: term | kill | int | hup | usr1 | usr2"
    );

    // Exec on the own sandbox (SandboxExec scoped to its name).
    let exec_cap = wire_issue(
        &mut conn,
        8,
        &CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["mine-0".into()],
        },
        "exec",
    )
    .await;
    let command = ExecCommand {
        argv: vec!["/bin/true".into()],
        env: vec![],
        cwd: None,
        stdin: None,
        capture_stdout: true,
        capture_stderr: false,
        wall_time: Duration::from_secs(5),
    };
    conn.send(&proto::ClientFrame {
        request_id: 9,
        body: Some(proto::client_frame::Body::SandboxExec(
            proto::SandboxExecRequest {
                sandbox_id: my_id.clone(),
                command_payload: sandbox_codec::encode_exec_command(&command),
                exec_capability_id: exec_cap.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::SandboxExec(r)) => {
            let report =
                proxenos_proto::sandbox::ExecutionReportProto::decode(r.report_payload.as_slice())
                    .expect("report decodes");
            assert_eq!(report.exit_code, 0);
        }
        other => panic!("expected SandboxExec, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 10,
        body: Some(proto::client_frame::Body::SandboxExec(
            proto::SandboxExecRequest {
                sandbox_id: my_id.clone(),
                command_payload: b"garbage".to_vec(),
                exec_capability_id: exec_cap,
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 10, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "command_payload could not be decoded");

    // Destroy last (happy), recorded with its reason.
    conn.send(&proto::ClientFrame {
        request_id: 11,
        body: Some(proto::client_frame::Body::SandboxDestroy(
            proto::SandboxDestroyRequest {
                sandbox_id: my_id.clone(),
                reason: "done".into(),
                lifecycle_capability_id: lifecycle.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::SandboxDestroy(_))
    ));
    assert_eq!(
        fake.destroys.lock().unwrap()[0].1,
        "done",
        "the reason rode through"
    );

    // ---- ownership opacity: B's EXISTING sandbox on every door ----------
    let (b_user, b_session) = seed_user_b(h.store.as_ref().unwrap().pool()).await;
    let b_id = plant_b_sandbox(&fake, b_user, b_session).0.to_string();

    for (req_id, body) in [
        (
            20u64,
            proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
                sandbox_id: b_id.clone(),
            }),
        ),
        (
            21,
            proto::client_frame::Body::SandboxDestroy(proto::SandboxDestroyRequest {
                sandbox_id: b_id.clone(),
                reason: "steal".into(),
                lifecycle_capability_id: lifecycle.clone(),
            }),
        ),
        (
            22,
            proto::client_frame::Body::SandboxSignal(proto::SandboxSignalRequest {
                sandbox_id: b_id.clone(),
                signal: "kill".into(),
                lifecycle_capability_id: lifecycle.clone(),
            }),
        ),
        (
            23,
            proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
                sandbox_id: b_id.clone(),
                command_payload: sandbox_codec::encode_exec_command(&ExecCommand {
                    argv: vec!["id".into()],
                    env: vec![],
                    cwd: None,
                    stdin: None,
                    capture_stdout: false,
                    capture_stderr: false,
                    wall_time: Duration::from_secs(5),
                }),
                exec_capability_id: Uuid::new_v4().to_string(),
            }),
        ),
        (
            24,
            proto::client_frame::Body::SandboxAttach(proto::SandboxAttachRequest {
                sandbox_id: b_id.clone(),
                exec_capability_id: Uuid::new_v4().to_string(),
                argv: vec!["sh".into()],
                env: vec![],
                working_dir: String::new(),
                rows: 0,
                cols: 0,
                term: String::new(),
            }),
        ),
    ] {
        conn.send(&proto::ClientFrame {
            request_id: req_id,
            body: Some(body),
        })
        .await
        .unwrap();
        let msg = expect_error(&mut conn, req_id, error_codes::NOT_FOUND).await;
        assert_eq!(msg, "sandbox not found", "door {req_id} stays opaque");
    }
    assert_eq!(fake.destroys.lock().unwrap().len(), 1, "B's box untouched");
    assert_eq!(fake.signals.lock().unwrap().len(), 1, "B's box unsignalled");

    // And B's sandbox never appears in A's list.
    conn.send(&proto::ClientFrame {
        request_id: 30,
        body: Some(proto::client_frame::Body::SandboxList(
            proto::SandboxListRequest {
                include_terminated: false,
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::SandboxList(r)) => {
            assert!(r.sandboxes.iter().all(|s| s.id != b_id));
        }
        other => panic!("expected SandboxList, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// future/0073's orphan (release-readiness T13): a sandbox whose creating
/// session has closed is ended by a LATER session of the same owner with
/// that session's own seeded `owner.sandbox_lifecycle.session.*` capability,
/// found through `ListCapabilities{scope: "session"}` — the app's path and,
/// since T13, the CLI's. The dead session's lifecycle capability is refused
/// `revoked` (the hermes-daily §S1b shape). Destroy is gated on the owner
/// plus SOME held lifecycle capability, never on the creator's.
#[tokio::test]
async fn a_later_owner_session_destroys_an_orphan_with_its_own_lifecycle_capability() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let pool = h.store.as_ref().unwrap().pool().clone();

    // Session A launches and goes away, as a one-shot CLI does.
    let mut a = h.connect().await;
    open_session(&mut a).await;
    let a_lifecycle = wire_issue(&mut a, 2, &lifecycle_grant(), "launch-lc").await;
    a.send(&create_frame(3, &a_lifecycle, "", "orphan"))
        .await
        .unwrap();
    let orphan_id = match recv_frame(&mut a).await.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => r.sandbox_id,
        other => panic!("expected SandboxCreate, got {other:?}"),
    };
    drop(a);

    // A's cleanup runs after its connection ends; wait for its cascade so
    // the refusal below is the revoked one, not a binding mismatch.
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        let revoked: Option<String> =
            sqlx::query_scalar("SELECT revoked_at FROM capabilities WHERE id = ?")
                .bind(&a_lifecycle)
                .fetch_one(&pool)
                .await
                .unwrap();
        if revoked.is_some() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "session A's capabilities were never revoked"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let mut b = h.connect().await;
    open_session(&mut b).await;
    let destroy = |req_id: u64, cap: &str| proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SandboxDestroy(
            proto::SandboxDestroyRequest {
                sandbox_id: orphan_id.clone(),
                reason: "orphan".into(),
                lifecycle_capability_id: cap.into(),
            },
        )),
    };

    b.send(&destroy(10, &a_lifecycle)).await.unwrap();
    expect_error(&mut b, 10, error_codes::REVOKED).await;
    assert!(fake.destroys.lock().unwrap().is_empty());

    b.send(&proto::ClientFrame {
        request_id: 11,
        body: Some(proto::client_frame::Body::ListCapabilities(
            proto::ListCapabilitiesRequest {
                scope: "session".into(),
            },
        )),
    })
    .await
    .unwrap();
    let b_lifecycle = match recv_frame(&mut b).await.body {
        Some(proto::server_frame::Body::ListCapabilities(r)) => {
            r.capabilities
                .into_iter()
                .find(|c| {
                    c.grant_kind == "sandbox_lifecycle"
                        && c.label.starts_with("owner.sandbox_lifecycle.session.")
                        && !c.revoked
                })
                .expect("an owner session holds its seeded lifecycle capability")
                .id
        }
        other => panic!("expected ListCapabilities, got {other:?}"),
    };
    assert_ne!(b_lifecycle, a_lifecycle);

    b.send(&destroy(12, &b_lifecycle)).await.unwrap();
    assert!(matches!(
        recv_frame(&mut b).await.body,
        Some(proto::server_frame::Body::SandboxDestroy(_))
    ));
    let destroys = fake.destroys.lock().unwrap().clone();
    assert_eq!(destroys.len(), 1);
    assert_eq!(destroys[0].0.0.to_string(), orphan_id);

    drop(b);
    h.shutdown().await;
}

/// The attach refusals — every one answers an Error frame BEFORE any mode
/// switch, and the connection stays in RPC mode afterwards (the follow-up
/// request still answers).
#[tokio::test]
async fn attach_refusals_come_before_any_mode_switch() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    conn.send(&create_frame(3, &lifecycle, "", "tty"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    let my_id = match frame.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => r.sandbox_id,
        other => panic!("expected SandboxCreate, got {other:?}"),
    };
    let exec_cap = wire_issue(
        &mut conn,
        4,
        &CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["tty-0".into()],
        },
        "exec",
    )
    .await;

    let attach = |req_id: u64, id: String, cap: String, argv: Vec<String>| proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SandboxAttach(
            proto::SandboxAttachRequest {
                sandbox_id: id,
                exec_capability_id: cap,
                argv,
                env: vec![],
                working_dir: String::new(),
                rows: 24,
                cols: 80,
                term: String::new(),
            },
        )),
    };

    conn.send(&attach(
        5,
        "not-a-uuid".into(),
        exec_cap.clone(),
        vec!["sh".into()],
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "sandbox_id is not a UUID");

    conn.send(&attach(6, my_id.clone(), exec_cap.clone(), vec![]))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "argv must not be empty");

    // The modeled transport failure: the gate chain passes, attach_in
    // errs, the refusal maps BEFORE the mode switch.
    conn.send(&attach(
        7,
        my_id.clone(),
        exec_cap.clone(),
        vec!["sh".into()],
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::BAD_REQUEST).await;
    assert_eq!(
        msg,
        "feature not supported: attach success is not modeled by the fake"
    );

    // Still in RPC mode: an ordinary request answers normally.
    conn.send(&proto::ClientFrame {
        request_id: 8,
        body: Some(proto::client_frame::Body::Ping(proto::PingRequest {})),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(
        matches!(frame.body, Some(proto::server_frame::Body::Ping(_))),
        "every refusal returns Ok(false) with the connection still dispatching"
    );

    drop(conn);
    h.shutdown().await;
}

/// The network-events read renders every row field (the NULL → empty-string
/// conventions included) and refuses a non-UUID filter.
#[tokio::test]
async fn network_events_render_rows_and_refuse_bad_filters() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let sandbox_id = SandboxId(Uuid::new_v4());
    *fake.network_events.lock().unwrap() = vec![
        NetworkConnectionRow {
            event_id: "ev-1".into(),
            sandbox_id,
            recipe_id: Some("recipe-a".into()),
            destination_host: "api.anthropic.com".into(),
            destination_port: 443,
            protocol: "https".into(),
            decision: "allowed".into(),
            reason: None,
            bytes_uploaded: 10,
            bytes_downloaded: 20,
            started_at: "2026-08-17T00:00:00Z".into(),
            ended_at: Some("2026-08-17T00:00:01Z".into()),
        },
        NetworkConnectionRow {
            event_id: "ev-2".into(),
            sandbox_id,
            recipe_id: None,
            destination_host: "denied.example".into(),
            destination_port: 443,
            protocol: "https".into(),
            decision: "denied".into(),
            reason: Some("not in allow-list".into()),
            bytes_uploaded: 0,
            bytes_downloaded: 0,
            started_at: "2026-08-17T00:00:02Z".into(),
            ended_at: None,
        },
    ];
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;

    conn.send(&proto::ClientFrame {
        request_id: 2,
        body: Some(proto::client_frame::Body::ListRecentNetworkEvents(
            proto::ListRecentNetworkEventsRequest {
                sandbox_id: String::new(),
                limit: 0,
                after_event_id: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListRecentNetworkEvents(r)) => {
            assert_eq!(r.events.len(), 2);
            let e1 = &r.events[0];
            assert_eq!(e1.event_id, "ev-1");
            assert_eq!(e1.sandbox_id, sandbox_id.0.to_string());
            assert_eq!(e1.recipe_id, "recipe-a");
            assert_eq!(e1.destination_host, "api.anthropic.com");
            assert_eq!(e1.destination_port, 443);
            assert_eq!(e1.decision, "allowed");
            assert_eq!(e1.reason, "", "NULL reason renders empty");
            assert_eq!(e1.bytes_uploaded, 10);
            assert_eq!(e1.bytes_downloaded, 20);
            assert_eq!(e1.ended_at, "2026-08-17T00:00:01Z");
            let e2 = &r.events[1];
            assert_eq!(e2.recipe_id, "", "NULL recipe renders empty");
            assert_eq!(e2.reason, "not in allow-list");
            assert_eq!(e2.ended_at, "", "NULL ended_at renders empty");
        }
        other => panic!("expected ListRecentNetworkEvents, got {other:?}"),
    }

    // The limit sentinel: 0 means the server cap (both rows above came
    // back); an explicit 1 truncates. A flipped sentinel comparison would
    // pass 0 through (nothing) or blow 1 up to the cap (both).
    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::ListRecentNetworkEvents(
            proto::ListRecentNetworkEventsRequest {
                sandbox_id: String::new(),
                limit: 1,
                after_event_id: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListRecentNetworkEvents(r)) => {
            assert_eq!(r.events.len(), 1, "limit = 1 caps the page");
        }
        other => panic!("expected ListRecentNetworkEvents, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::ListRecentNetworkEvents(
            proto::ListRecentNetworkEventsRequest {
                sandbox_id: "not-a-uuid".into(),
                limit: 0,
                after_event_id: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "sandbox_id is not a UUID");

    drop(conn);
    h.shutdown().await;
}

#[tokio::test]
async fn agent_create_requires_its_capability_and_cannot_assert_recipe_provenance() {
    use proxenos_sandbox::{EnvEntry, EnvValue, Mount};
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    let agent = wire_issue(
        &mut conn,
        3,
        &CapabilityGrant::agent_brokering_presence(),
        "agent",
    )
    .await;
    let agent_id = proxenos_types::CapabilityId(agent.parse().unwrap());
    for (index, expected) in [
        Some(error_codes::BAD_REQUEST),
        Some(error_codes::PERMISSION_DENIED),
        Some(error_codes::BAD_REQUEST),
        Some(error_codes::BAD_REQUEST),
        None,
    ]
    .into_iter()
    .enumerate()
    {
        let mut spec = spec("agent");
        spec.recipe_content_hash = "untrusted-recipe-claim".into();
        // release-readiness T13: nor by id (the sheet names a sandbox's
        // recipe by it).
        spec.recipe_id = "00000000-0000-0000-0000-00000000c1a1".into();
        let capability_id = match index {
            0 => None,
            1 => Some(proxenos_types::CapabilityId(lifecycle.parse().unwrap())),
            _ => Some(agent_id),
        };
        let directive = Mount::AgentSocket {
            capability_id,
            forward_target_device_uuid: None,
            forward_capability_id: None,
        };
        spec.mounts = vec![Mount::DaemonSocket, directive.clone()];
        if index == 2 {
            spec.mounts.push(directive);
        }
        if index == 3 {
            spec.env.push(EnvEntry {
                name: "SSH_AUTH_SOCK".into(),
                value: EnvValue::Literal("/other.sock".into()),
            });
        }
        let id = 4 + index as u64;
        conn.send(&proto::ClientFrame {
            request_id: id,
            body: Some(proto::client_frame::Body::SandboxCreate(
                proto::SandboxCreateRequest {
                    spec_payload: sandbox_codec::encode_spec(&spec),
                    owning_task: String::new(),
                    lifecycle_capability_id: lifecycle.clone(),
                    network_policy_capability_id: String::new(),
                },
            )),
        })
        .await
        .unwrap();
        if let Some(code) = expected {
            expect_error(&mut conn, id, code).await;
            assert!(fake.creates.lock().unwrap().is_empty());
        } else {
            let created = match recv_frame(&mut conn).await.body {
                Some(proto::server_frame::Body::SandboxCreate(r)) => r.sandbox_id,
                other => panic!("expected SandboxCreate, got {other:?}"),
            };
            {
                let creates = fake.creates.lock().unwrap();
                assert_eq!(creates.len(), 1);
                assert!(creates[0].recipe_content_hash.is_empty());
                assert!(creates[0].recipe_id.is_empty());
            }
            // gortyn/3.2 (tag 13): the metadata read agrees — a raw create
            // has no provenance to answer.
            conn.send(&proto::ClientFrame {
                request_id: id + 100,
                body: Some(proto::client_frame::Body::SandboxGet(
                    proto::SandboxGetRequest {
                        sandbox_id: created,
                    },
                )),
            })
            .await
            .unwrap();
            match recv_frame(&mut conn).await.body {
                Some(proto::server_frame::Body::SandboxGet(r)) => {
                    assert!(r.sandbox.expect("summary").recipe_content_hash.is_empty());
                }
                other => panic!("expected SandboxGet, got {other:?}"),
            }
        }
    }
    drop(conn);
    h.shutdown().await;
}

/// release-readiness harness image: the raw create door cannot name a
/// harness image. The spec encodes one (tag 6, for the persisted spec), and
/// the decoder refuses it, so a raw caller never attaches a host file as a
/// writable block device; nothing reaches the registry.
#[tokio::test]
async fn a_raw_create_cannot_name_a_harness_image() {
    use proxenos_sandbox::Mount;
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    let mut spec = spec("image");
    spec.mounts = vec![
        Mount::DaemonSocket,
        Mount::HarnessImage {
            image: "/tmp/elsewhere/harness_image".into(),
            guest: "/harness".into(),
        },
    ];
    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::SandboxCreate(
            proto::SandboxCreateRequest {
                spec_payload: sandbox_codec::encode_spec(&spec),
                owning_task: String::new(),
                lifecycle_capability_id: lifecycle,
                network_policy_capability_id: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    expect_error(&mut conn, 3, error_codes::BAD_REQUEST).await;
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");
}

/// A raw create shares a folder by a path without links: a link of the user's
/// on it is refused, read-only included, with the link and its target named,
/// and nothing reaches the registry. A link of the system is followed, and the
/// registry gets the path behind it. A caller without the capability learns
/// nothing about the link.
#[tokio::test]
async fn a_raw_create_shares_nothing_through_a_link() {
    use proxenos_sandbox::Mount;
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    let tmp = tempfile::TempDir::new().unwrap();
    let base = std::fs::canonicalize(tmp.path()).unwrap();
    std::fs::create_dir_all(base.join("real/sub")).unwrap();
    std::os::unix::fs::symlink("real", base.join("link")).unwrap();
    let frame = |id: u64, host: std::path::PathBuf, readonly: bool, capability: &str| {
        let mut spec = spec("shared");
        spec.mounts = vec![Mount::Bind {
            host,
            guest: "/workspace".into(),
            readonly,
        }];
        proto::ClientFrame {
            request_id: id,
            body: Some(proto::client_frame::Body::SandboxCreate(
                proto::SandboxCreateRequest {
                    spec_payload: sandbox_codec::encode_spec(&spec),
                    owning_task: String::new(),
                    lifecycle_capability_id: capability.into(),
                    network_policy_capability_id: String::new(),
                },
            )),
        }
    };

    for (id, path, readonly) in [
        (10, base.join("link"), false),
        (11, base.join("link"), true),
        (12, base.join("link/sub"), false),
        (13, base.join("link/../real"), false),
    ] {
        conn.send(&frame(id, path.clone(), readonly, &lifecycle))
            .await
            .unwrap();
        match recv_frame(&mut conn).await.body {
            Some(proto::server_frame::Body::Error(e)) => {
                assert_eq!(e.code, error_codes::BAD_REQUEST, "{}", e.message);
                for named in [&path, &base.join("link"), &base.join("real")] {
                    let named = format!("\"{}\"", named.display());
                    assert!(e.message.contains(&named), "{named}: {}", e.message);
                }
            }
            other => panic!("{}: expected a refusal, got {other:?}", path.display()),
        }
    }
    let nobodys = Uuid::new_v4().to_string();
    conn.send(&frame(20, base.join("link"), false, &nobodys))
        .await
        .unwrap();
    expect_error(&mut conn, 20, error_codes::NOT_FOUND).await;
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");

    // The scratch folder's own spelling goes through `/var` on macOS.
    conn.send(&frame(30, tmp.path().join("real"), false, &lifecycle))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(
        matches!(
            frame.body,
            Some(proto::server_frame::Body::SandboxCreate(_))
        ),
        "{frame:?}"
    );
    assert!(
        matches!(
            &fake.creates.lock().unwrap()[0].spec_mounts[0],
            Mount::Bind { host, .. } if *host == base.join("real")
        ),
        "the registry gets the resolved path"
    );
}

/// The look at a folder may take its time. The capability is asked for after it,
/// so one that was revoked meanwhile creates nothing.
#[tokio::test]
async fn a_capability_revoked_during_the_look_creates_nothing() {
    use proxenos_sandbox::Mount;
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    let tmp = tempfile::TempDir::new().unwrap();
    let mut spec = spec("slow-look");
    spec.mounts = vec![Mount::Bind {
        host: std::fs::canonicalize(tmp.path()).unwrap(),
        guest: "/workspace".into(),
        readonly: false,
    }];
    let looks = &h.kernel.shared_path_looks;
    let every_place = u32::try_from(looks.available_permits()).unwrap();
    let places = looks.acquire_many(every_place).await.unwrap();
    conn.send(&proto::ClientFrame {
        request_id: 10,
        body: Some(proto::client_frame::Body::SandboxCreate(
            proto::SandboxCreateRequest {
                spec_payload: sandbox_codec::encode_spec(&spec),
                owning_task: String::new(),
                lifecycle_capability_id: lifecycle.clone(),
                network_policy_capability_id: String::new(),
            },
        )),
    })
    .await
    .unwrap();
    // The create waits for its look by then.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let id = CapabilityId(Uuid::parse_str(&lifecycle).unwrap());
    let held = h.kernel.capabilities.get(id).await.unwrap().unwrap();
    h.kernel
        .capabilities
        .revoke(id, "test".into(), held.issued_by_session)
        .await
        .unwrap();
    // It was let through to the look on a plain read.
    let checked = await_checked_summaries(&h, &lifecycle, 0).await;
    assert!(checked.is_empty(), "{checked:?}");
    drop(places);
    expect_error(&mut conn, 10, error_codes::REVOKED).await;
    assert_eq!(denied_reasons(&h, &lifecycle).await, ["revoked"]);
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");
}

/// A create without a capability for it is refused before its host path is looked
/// at: a look may take its time and one of the daemon's places for it. Every place
/// is taken here, so a create that looks first gets no answer.
#[tokio::test]
async fn a_create_without_its_capability_is_refused_before_the_look() {
    use proxenos_sandbox::Mount;
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut other = h.connect().await;
    open_session(&mut other).await;
    let another_sessions = wire_issue(&mut other, 2, &lifecycle_grant(), "lc").await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let read_only = CapabilityGrant::SandboxLifecycle {
        allowed_tiers: vec![IsolationTier::Container, IsolationTier::SeparateKernel],
        allow_writable_binds: false,
    };
    let read_only = wire_issue(&mut conn, 2, &read_only, "ro").await;
    let revoked = wire_issue(&mut conn, 3, &lifecycle_grant(), "gone").await;
    let id = CapabilityId(Uuid::parse_str(&revoked).unwrap());
    let held = h.kernel.capabilities.get(id).await.unwrap().unwrap();
    let (me, my_session) = (held.owner_user, held.issued_by_session);
    h.kernel
        .capabilities
        .revoke(id, "test".into(), my_session)
        .await
        .unwrap();
    // The wire issues none of these three.
    let issue = async |binding, owner, session, expires_at| {
        let grant = lifecycle_grant();
        let label = "direct".to_string();
        let caps = &h.kernel.capabilities;
        let cap = caps.issue(grant, binding, owner, session, expires_at, label);
        cap.await.unwrap().id.0.to_string()
    };
    let past = time::OffsetDateTime::now_utc() - Duration::from_secs(60);
    let mine = CapabilityBinding::Session(my_session);
    let expired = issue(mine, me, my_session, Some(past)).await;
    let task = CapabilityBinding::Task(TaskId(Uuid::new_v4()));
    let a_tasks = issue(task, me, my_session, None).await;
    let (b_user, b_session) = seed_user_b(h.store.as_ref().unwrap().pool()).await;
    let bs = CapabilityBinding::User(b_user);
    let another_users = issue(bs, b_user, b_session, None).await;

    let tmp = tempfile::TempDir::new().unwrap();
    let mut spec = spec("no-look");
    spec.mounts = vec![Mount::Bind {
        host: std::fs::canonicalize(tmp.path()).unwrap(),
        guest: "/workspace".into(),
        readonly: false,
    }];
    let looks = &h.kernel.shared_path_looks;
    let every_place = u32::try_from(looks.available_permits()).unwrap();
    let _places = looks.acquire_many(every_place).await.unwrap();
    let unknown = Uuid::new_v4().to_string();
    let denied = error_codes::PERMISSION_DENIED;
    let rows: [(&str, &str, &[&str]); 8] = [
        ("none", error_codes::BAD_REQUEST, &[]),
        (&unknown, error_codes::NOT_FOUND, &[]),
        (&another_users, error_codes::NOT_FOUND, &[]),
        (&revoked, error_codes::REVOKED, &["revoked"]),
        (&expired, error_codes::REVOKED, &["expired"]),
        (&another_sessions, denied, &["binding_mismatch"]),
        (&a_tasks, denied, &["binding_mismatch"]),
        (&read_only, denied, &["grant_exceeded"]),
    ];
    for (request_id, (capability, code, reasons)) in (10..).zip(rows) {
        conn.send(&proto::ClientFrame {
            request_id,
            body: Some(proto::client_frame::Body::SandboxCreate(
                proto::SandboxCreateRequest {
                    spec_payload: sandbox_codec::encode_spec(&spec),
                    owning_task: String::new(),
                    lifecycle_capability_id: capability.to_string(),
                    network_policy_capability_id: String::new(),
                },
            )),
        })
        .await
        .unwrap();
        tokio::time::timeout(
            Duration::from_secs(10),
            expect_error(&mut conn, request_id, code),
        )
        .await
        .unwrap_or_else(|_| panic!("{code} {reasons:?}: the create waits for a look"));
        assert_eq!(denied_reasons(&h, capability).await, reasons, "{code}");
    }
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");
}

/// gortyn/phase-6 (P6-18): raw create PRESERVES the supplied tag-28
/// capability's rung. The mount carries a capability ID, never a second
/// approval value (`sandbox.proto`'s `AgentSocketMountProto`): create requires
/// presence — the bottom, which either rung satisfies — and the sandbox then
/// references the very capability its caller supplied. Create never substitutes
/// a default rung and never upgrades a `deny`; the door reads the held rung per
/// request from its one check (O2).
#[tokio::test]
async fn a_raw_create_preserves_the_supplied_approval_rung() {
    use proxenos_capabilities::AgentApproval;
    use proxenos_sandbox::Mount;
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    for (n, rung) in [AgentApproval::Deny, AgentApproval::Prompt]
        .into_iter()
        .enumerate()
    {
        let n = n as u64;
        let agent = wire_issue(
            &mut conn,
            10 + n,
            &CapabilityGrant::AgentBrokering { approval: rung },
            "agent",
        )
        .await;
        let agent_id = CapabilityId(agent.parse().unwrap());
        let mut spec = spec("agent");
        spec.mounts = vec![
            Mount::DaemonSocket,
            Mount::AgentSocket {
                capability_id: Some(agent_id),
                forward_target_device_uuid: None,
                forward_capability_id: None,
            },
        ];
        conn.send(&proto::ClientFrame {
            request_id: 20 + n,
            body: Some(proto::client_frame::Body::SandboxCreate(
                proto::SandboxCreateRequest {
                    spec_payload: sandbox_codec::encode_spec(&spec),
                    owning_task: String::new(),
                    lifecycle_capability_id: lifecycle.clone(),
                    network_policy_capability_id: String::new(),
                },
            )),
        })
        .await
        .unwrap();
        match recv_frame(&mut conn).await.body {
            Some(proto::server_frame::Body::SandboxCreate(_)) => {}
            other => panic!("a {rung:?} capability is presence enough to create: {other:?}"),
        }
        let mounted = fake
            .creates
            .lock()
            .unwrap()
            .last()
            .expect("the create reached the registry")
            .spec_mounts
            .iter()
            .find_map(|mount| match mount {
                Mount::AgentSocket { capability_id, .. } => *capability_id,
                _ => None,
            })
            .expect("the agent directive");
        assert_eq!(
            mounted, agent_id,
            "the sandbox references the SUPPLIED capability, not a re-mint"
        );
        assert_eq!(
            h.kernel
                .capabilities
                .get(agent_id)
                .await
                .unwrap()
                .expect("the capability")
                .grant,
            CapabilityGrant::AgentBrokering { approval: rung },
            "its rung is preserved"
        );
    }
    drop(conn);
    h.shutdown().await;
}

/// gortyn/4.3 (P4-34): the raw door's FORWARDING half. Written as a sibling
/// table rather than more index branches in the test above: these rows differ
/// in three inputs (the two spec fields and which capability is offered), and
/// the one that matters most — a capability minted for K1 behind a spec naming
/// K2 — cannot be expressed by an index at all.
///
/// The value check's `required` is `AgentForward{[the spec's target]}`, never
/// an empty set: the empty set is the lattice bottom and would pass against
/// any held forward capability, so K1-behind-K2 would silently be admitted.
#[tokio::test]
async fn agent_forward_create_checks_the_tag_29_capability_against_its_own_target() {
    use proxenos_sandbox::Mount;
    const K1: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    const K2: &str = "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e";

    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    let agent = wire_issue(
        &mut conn,
        3,
        &CapabilityGrant::agent_brokering_presence(),
        "agent",
    )
    .await;
    let agent_id = proxenos_types::CapabilityId(agent.parse().unwrap());
    // A tag-29 capability for K1 — and, deliberately, a tag-27 `SshDial` for
    // the SAME seat: dialing K1 and using K1's agent are different operations,
    // so the dial capability must not satisfy the forward requirement.
    let forward_k1 = wire_issue(
        &mut conn,
        4,
        &CapabilityGrant::AgentForward {
            target_device_uuids: vec![K1.into()],
        },
        "forward-k1",
    )
    .await;
    let forward_k1_id = proxenos_types::CapabilityId(forward_k1.parse().unwrap());
    let dial_k1 = wire_issue(
        &mut conn,
        5,
        &CapabilityGrant::SshDial {
            target_device_uuids: vec![K1.into()],
        },
        "dial-k1",
    )
    .await;
    let dial_k1_id = proxenos_types::CapabilityId(dial_k1.parse().unwrap());

    struct Row {
        label: &'static str,
        target: Option<&'static str>,
        forward: Option<proxenos_types::CapabilityId>,
        expected: Option<&'static str>,
    }

    let rows = [
        Row {
            label: "a K1 capability behind a K2 spec refuses",
            target: Some(K2),
            forward: Some(forward_k1_id),
            expected: Some(error_codes::PERMISSION_DENIED),
        },
        Row {
            label: "a tag-27 dial capability is not a forward capability",
            target: Some(K1),
            forward: Some(dial_k1_id),
            expected: Some(error_codes::PERMISSION_DENIED),
        },
        Row {
            label: "a target with no capability is a bad request",
            target: Some(K1),
            forward: None,
            expected: Some(error_codes::BAD_REQUEST),
        },
        Row {
            label: "a capability with no target is a bad request",
            target: None,
            forward: Some(forward_k1_id),
            expected: Some(error_codes::BAD_REQUEST),
        },
        Row {
            label: "K1 behind a K1 spec is admitted",
            target: Some(K1),
            forward: Some(forward_k1_id),
            expected: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let mut spec = spec("agent-forward");
        spec.recipe_content_hash = "untrusted-recipe-claim".into();
        spec.mounts = vec![
            Mount::DaemonSocket,
            Mount::AgentSocket {
                capability_id: Some(agent_id),
                forward_target_device_uuid: row.target.map(str::to_string),
                forward_capability_id: row.forward,
            },
        ];
        let id = 10 + index as u64;
        conn.send(&proto::ClientFrame {
            request_id: id,
            body: Some(proto::client_frame::Body::SandboxCreate(
                proto::SandboxCreateRequest {
                    spec_payload: sandbox_codec::encode_spec(&spec),
                    owning_task: String::new(),
                    lifecycle_capability_id: lifecycle.clone(),
                    network_policy_capability_id: String::new(),
                },
            )),
        })
        .await
        .unwrap();
        match row.expected {
            Some(code) => {
                expect_error(&mut conn, id, code).await;
                assert!(
                    fake.creates.lock().unwrap().is_empty(),
                    "{}: the refusal precedes the create",
                    row.label
                );
            }
            None => {
                match recv_frame(&mut conn).await.body {
                    Some(proto::server_frame::Body::SandboxCreate(_)) => {}
                    other => panic!("{}: expected SandboxCreate, got {other:?}", row.label),
                }
                let creates = fake.creates.lock().unwrap();
                assert_eq!(creates.len(), 1, "{}", row.label);
                assert!(
                    creates[0].recipe_content_hash.is_empty(),
                    "{}: a raw caller cannot assert recipe provenance",
                    row.label
                );
            }
        }
    }
    drop(conn);
    h.shutdown().await;
}

/// gortyn/5.1 P5-12 (decision 3): fleet seats are recipe-only. A raw create
/// whose policy carries a `.mesh` row is refused `bad_request` before any
/// backend work — even a WELL-FORMED seat, under a `NetworkPolicy`
/// capability that `IssueCapability` minted for exactly that policy — and a
/// raw create of the same policy without the row is unchanged. (The same
/// seat through `recipe_launch` at `on`:
/// `recipe_launch::a_seat_declaring_recipe_preissues_exactly_one_ssh_dial_for_its_seats`.)
#[tokio::test]
async fn raw_create_refuses_a_fleet_seat_destination() {
    use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;

    let github = AllowedDestination::new(
        DnsHostPattern::parse("github.com").unwrap(),
        vec![],
        vec![Protocol::Ssh],
    )
    .unwrap();
    let seat = AllowedDestination::new(
        DnsHostPattern::parse("c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh").unwrap(),
        vec![],
        vec![Protocol::Ssh],
    )
    .unwrap();
    let raw =
        |dests: Vec<AllowedDestination>| NetworkPolicy::new(dests, false, false, None).unwrap();
    let frame = |req_id: u64, np_cap: &str, policy: NetworkPolicy| {
        let mut spec = spec("raw");
        spec.networking = NetworkingMode::DnsAllowList(policy);
        proto::ClientFrame {
            request_id: req_id,
            body: Some(proto::client_frame::Body::SandboxCreate(
                proto::SandboxCreateRequest {
                    spec_payload: sandbox_codec::encode_spec(&spec),
                    owning_task: String::new(),
                    lifecycle_capability_id: lifecycle.clone(),
                    network_policy_capability_id: np_cap.into(),
                },
            )),
        }
    };

    let with_seat = raw(vec![github.clone(), seat]);
    let np_cap = wire_issue(
        &mut conn,
        3,
        &CapabilityGrant::NetworkPolicy(with_seat.clone()),
        "np-with-seat",
    )
    .await;
    conn.send(&frame(4, &np_cap, with_seat)).await.unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::BAD_REQUEST).await;
    assert_eq!(
        msg,
        "fleet-seat (.mesh) destinations are recipe-only: declare the seat in a recipe and \
         launch it with recipe_launch"
    );
    assert!(fake.creates.lock().unwrap().is_empty(), "nothing created");

    let without = raw(vec![github]);
    let np_cap = wire_issue(
        &mut conn,
        5,
        &CapabilityGrant::NetworkPolicy(without.clone()),
        "np-plain",
    )
    .await;
    conn.send(&frame(6, &np_cap, without)).await.unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::SandboxCreate(_)) => {}
        other => panic!("a raw create without a seat is unchanged, got {other:?}"),
    }
    assert_eq!(fake.creates.lock().unwrap().len(), 1);

    drop(conn);
    h.shutdown().await;
}

// ============================================================
// owed/release-readiness/t13/03: a sync exec's client goes away. The
// fake holds the exec until its stop fires, then until the test releases
// it, so each pin sees (1) the stop fire, (2) the session still open while
// the stopped exec winds down (the door awaited it, never dropped it),
// (3) the teardown after it, with the right close reason.
// ============================================================

/// Open a session, create a sandbox, issue its exec grant, and send a
/// `SandboxExec` the fake holds; returns once the exec is running.
async fn start_held_exec(
    h: &Harness,
    fake: &FakeSandboxRegistry,
    finish_ok: bool,
) -> (proxenos_ipc::Connection, crate::recipe_launch::ExecHold) {
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let lifecycle = wire_issue(&mut conn, 2, &lifecycle_grant(), "lc").await;
    conn.send(&create_frame(3, &lifecycle, "", "held"))
        .await
        .unwrap();
    let sandbox_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::SandboxCreate(r)) => r.sandbox_id,
        other => panic!("expected SandboxCreate, got {other:?}"),
    };
    let exec_cap = wire_issue(
        &mut conn,
        4,
        &CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["held-0".into()],
        },
        "exec",
    )
    .await;
    let hold = crate::recipe_launch::ExecHold {
        finish_ok,
        ..Default::default()
    };
    fake.hold_next_exec(hold.clone());
    let command = ExecCommand {
        argv: vec!["sleep".into(), "120".into()],
        env: vec![],
        cwd: None,
        stdin: None,
        capture_stdout: true,
        capture_stderr: false,
        wall_time: Duration::ZERO,
    };
    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::SandboxExec(
            proto::SandboxExecRequest {
                sandbox_id,
                command_payload: sandbox_codec::encode_exec_command(&command),
                exec_capability_id: exec_cap,
            },
        )),
    })
    .await
    .unwrap();
    tokio::time::timeout(Duration::from_secs(5), hold.entered.notified())
        .await
        .expect("the exec started");
    (conn, hold)
}

/// The one session's `(closed_at, close_reason)`.
async fn session_row(h: &Harness) -> (Option<String>, Option<String>) {
    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    sqlx::query_as("SELECT closed_at, close_reason FROM sessions")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn revoked_rows(h: &Harness) -> usize {
    h.kernel
        .audit
        .query(proxenos_audit::AuditQuery {
            event_kind: Some("capability.revoked".into()),
            ..Default::default()
        })
        .await
        .unwrap()
        .len()
}

/// Steps (1)-(3) above, after the test's trigger: the stop fires, the
/// session waits for the stopped exec, then closes with `reason` and no
/// session grant left live.
async fn assert_stopped_then_closed(
    h: &Harness,
    hold: &crate::recipe_launch::ExecHold,
    cause: proxenos_sandbox::ExecStopCause,
    reason: &str,
) {
    tokio::time::timeout(Duration::from_secs(5), hold.stopped.notified())
        .await
        .expect("the exec's stop fired");
    assert_eq!(*hold.cause.lock().unwrap(), Some(cause), "the stop's cause");
    // Still winding down: nothing revoked, the session still open.
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        session_row(h).await,
        (None, None),
        "closed before the exec ended"
    );
    assert_eq!(revoked_rows(h).await, 0);

    hold.release.notify_one();
    let row = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let row = session_row(h).await;
            if row.0.is_some() {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the session closed after the exec ended");
    assert_eq!(row.1.as_deref(), Some(reason));
    assert_eq!(
        hold.finished.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "the exec was awaited to its end, not dropped"
    );
    assert!(
        revoked_rows(h).await > 0,
        "the session's grants were revoked"
    );
    let pool = h.store.as_ref().unwrap().pool();
    let live: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM capabilities WHERE bound_to_session IS NOT NULL AND revoked_at IS NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(live, 0, "no session grant outlives the client");
}

/// A client that disconnects mid-exec: the exec is stopped and the session
/// closes `client_disconnect` once it has ended.
#[tokio::test]
async fn a_client_gone_mid_exec_stops_it_and_closes_the_session() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let (conn, hold) = start_held_exec(&h, &fake, false).await;
    drop(conn);
    assert_stopped_then_closed(
        &h,
        &hold,
        proxenos_sandbox::ExecStopCause::ClientDisconnected,
        "client_disconnect",
    )
    .await;
    h.shutdown().await;
}

/// A request frame mid-exec is a protocol violation: the exec is stopped,
/// nothing is written for either request, and the session closes
/// `request_during_exec`.
#[tokio::test]
async fn a_request_mid_exec_stops_it_and_closes_the_session() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let (mut conn, hold) = start_held_exec(&h, &fake, false).await;
    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::Ping(proto::PingRequest {})),
    })
    .await
    .unwrap();
    assert_stopped_then_closed(
        &h,
        &hold,
        proxenos_sandbox::ExecStopCause::RequestDuringExec,
        "request_during_exec",
    )
    .await;
    let next = tokio::time::timeout(Duration::from_secs(5), conn.recv::<proto::ServerFrame>())
        .await
        .expect("the connection ended");
    assert!(
        matches!(next, Ok(None) | Err(_)),
        "no answer to either request: {next:?}"
    );
    h.shutdown().await;
}

/// Daemon shutdown mid-exec: the exec is stopped, the client is told
/// `unavailable` (request id 0, the loop's own shutdown answer), and the
/// session closes `daemon_shutdown` inside the drain.
#[tokio::test]
async fn a_shutdown_mid_exec_stops_it_and_closes_the_session() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let (mut conn, hold) = start_held_exec(&h, &fake, false).await;
    h.shutdown.cancel();
    assert_stopped_then_closed(
        &h,
        &hold,
        proxenos_sandbox::ExecStopCause::DaemonShutdown,
        "daemon_shutdown",
    )
    .await;
    let msg = expect_error(&mut conn, 0, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "daemon shutting down");
    h.shutdown().await;
}

/// Shutdown mid-exec, but the exec finishes anyway (its exit won the race
/// against the stop): the still-connected client gets its report for its
/// own request id, then the loop's `unavailable` (request id 0), so a retry
/// never runs a finished command twice.
#[tokio::test]
async fn a_shutdown_mid_exec_still_answers_an_exec_that_finished() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(sandbox_seams(fake.clone())).await;
    let (mut conn, hold) = start_held_exec(&h, &fake, true).await;
    h.shutdown.cancel();
    tokio::time::timeout(Duration::from_secs(5), hold.stopped.notified())
        .await
        .expect("the exec's stop fired");
    hold.release.notify_one();
    let frame = recv_frame(&mut conn).await;
    assert_eq!(frame.request_id, 5, "the exec's own request id");
    assert!(
        matches!(frame.body, Some(proto::server_frame::Body::SandboxExec(_))),
        "the finished exec's report: {frame:?}"
    );
    let msg = expect_error(&mut conn, 0, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "daemon shutting down");
    h.shutdown().await;
}
