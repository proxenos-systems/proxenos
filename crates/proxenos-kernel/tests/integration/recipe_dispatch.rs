// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Wire-level exercise of the harness-recipe dispatch handlers (IPC tags
//! 80–84 + tag-60) over the shared harness — a real `SqliteRecipeRegistry`
//! seam plus `recipe_launch.rs`'s `FakeSandboxRegistry` for the launch
//! door. Mirrors `proxenos-daemon`'s `recipes_e2e.rs`. (`recipe_launch.rs`
//! covers the in-process launch core; here the target is the DISPATCH
//! layer those tests bypass.)

#![cfg(unix)]

use crate::handshake::{
    Harness, HarnessSeams, IssueHold, expect_error, find_seeded_cap, open_session, recv_frame,
};
use crate::recipe_launch::{FakeSandboxRegistry, host_proj, recipe};
use proxenos_kernel::error_codes;
use proxenos_proto::ipc as proto;
use proxenos_recipes::MountRole;
use proxenos_recipes::codec::{mount_role_to_proto, recipe_to_proto};
use std::sync::Arc;
use uuid::Uuid;

fn register_frame(req_id: u64, cap: &str, name: &str) -> proto::ClientFrame {
    register_recipe_frame(req_id, cap, &recipe(name))
}

/// [`recipe`] with agent instructions and no setup, so its launch's first exec
/// is the install command (`future/0214`).
fn with_instructions(name: &str) -> proxenos_recipes::HarnessRecipe {
    proxenos_recipes::HarnessRecipe {
        setup_command: None,
        agent_instructions: Some(proxenos_recipes::AgentInstructions {
            command: "install the text".into(),
            text: None,
            off: false,
        }),
        ..recipe(name)
    }
}

fn register_recipe_frame(
    req_id: u64,
    cap: &str,
    recipe: &proxenos_recipes::HarnessRecipe,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id: cap.into(),
                recipe: Some(recipe_to_proto(recipe)),
            },
        )),
    }
}

fn get_frame(req_id: u64, cap: &str, recipe_id: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::GetRecipe(
            proto::GetRecipeRequest {
                capability_id: cap.into(),
                recipe_id: recipe_id.into(),
            },
        )),
    }
}

fn recipe_seams(fake: Option<Arc<FakeSandboxRegistry>>) -> HarnessSeams {
    HarnessSeams {
        recipe_registry: true,
        sandbox_registry: fake.map(|f| f as Arc<dyn proxenos_sandbox::SandboxRegistry>),
        ..Default::default()
    }
}

/// The registry-absent arm, by name.
#[tokio::test]
async fn recipes_are_unavailable_without_a_registry() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::ListRecipes(
            proto::ListRecipesRequest {
                capability_id: cap,
                include_disabled: false,
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "recipe registry not available");

    drop(conn);
    h.shutdown().await;
}

/// Both gate wrappers REFUSE an unknown capability (opacity) — on a read
/// door and a manage door. The gate runs before the registry guard, so the
/// plain harness suffices; an always-authorized gate would answer
/// `unavailable` here instead.
#[tokio::test]
async fn gate_denials_on_read_and_manage_doors() {
    let h = Harness::start().await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let unknown = Uuid::new_v4().to_string();

    conn.send(&proto::ClientFrame {
        request_id: 2,
        body: Some(proto::client_frame::Body::ListRecipes(
            proto::ListRecipesRequest {
                capability_id: unknown.clone(),
                include_disabled: false,
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 2, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");

    conn.send(&register_frame(3, &unknown, "denied"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");

    drop(conn);
    h.shutdown().await;
}

/// Register → get → list → remove, plus the parse/absent/duplicate
/// refusals (the duplicate rides the recipe-error mapper).
#[tokio::test]
async fn recipe_register_get_list_remove_round_trip() {
    let h = Harness::start_with_seams(recipe_seams(None)).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    conn.send(&register_frame(3, &cap, "wire-recipe"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    let recipe_id = match frame.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };

    conn.send(&get_frame(4, &cap, &recipe_id)).await.unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetRecipe(r)) => {
            let rec = r.recipe.expect("recipe present");
            assert_eq!(rec.name, "wire-recipe");
            assert!(rec.enabled);
        }
        other => panic!("expected GetRecipe, got {other:?}"),
    }

    conn.send(&proto::ClientFrame {
        request_id: 5,
        body: Some(proto::client_frame::Body::ListRecipes(
            proto::ListRecipesRequest {
                capability_id: cap.clone(),
                include_disabled: false,
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::ListRecipes(r)) => {
            assert_eq!(r.recipes.len(), 1);
            assert_eq!(r.recipes[0].name, "wire-recipe");
            // future/0214: beside the recipes, what this proxd ships as instructions.
            let defaults = r
                .agent_instructions_defaults
                .expect("the shipped instructions");
            assert_eq!(
                defaults.text,
                proxenos_recipes::DEFAULT_AGENT_INSTRUCTIONS_TEXT
            );
            let sent: Vec<(&str, &str)> = defaults
                .presets
                .iter()
                .map(|p| (p.agent.as_str(), p.command.as_str()))
                .collect();
            let shipped: Vec<(&str, &str)> = proxenos_recipes::AGENT_INSTRUCTIONS_PRESETS
                .iter()
                .map(|p| (p.agent, p.command))
                .collect();
            assert_eq!(sent, shipped);
        }
        other => panic!("expected ListRecipes, got {other:?}"),
    }

    // A second recipe with the SAME name: the registry's conflict rides
    // the recipe-error mapper (a stubbed mapper would answer nothing).
    conn.send(&register_frame(6, &cap, "wire-recipe"))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::BAD_REQUEST).await;
    assert!(
        !msg.is_empty(),
        "the conflict carries the registry's message"
    );

    conn.send(&get_frame(7, &cap, "not-a-uuid")).await.unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "recipe_id is not a UUID");

    conn.send(&proto::ClientFrame {
        request_id: 8,
        body: Some(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id: cap.clone(),
                recipe: None,
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 8, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "recipe is required");

    conn.send(&proto::ClientFrame {
        request_id: 9,
        body: Some(proto::client_frame::Body::RemoveRecipe(
            proto::RemoveRecipeRequest {
                capability_id: cap.clone(),
                recipe_id: recipe_id.clone(),
            },
        )),
    })
    .await
    .unwrap();
    let frame = recv_frame(&mut conn).await;
    assert!(matches!(
        frame.body,
        Some(proto::server_frame::Body::RemoveRecipe(_))
    ));

    conn.send(&get_frame(10, &cap, &recipe_id)).await.unwrap();
    let msg = expect_error(&mut conn, 10, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "recipe not found");

    drop(conn);
    h.shutdown().await;
}

/// Tag-60: the network-policy preview is a strict subset of GetRecipe —
/// the recipe's own policy, and `not_found` for an unknown id.
#[tokio::test]
async fn network_policy_preview_returns_the_recipes_policy() {
    let h = Harness::start_with_seams(recipe_seams(None)).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    conn.send(&register_frame(3, &cap, "policied"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    let recipe_id = match frame.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };

    let preview = |req_id: u64, cap: String, id: String| proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::GetNetworkPolicyForRecipe(
            proto::GetNetworkPolicyForRecipeRequest {
                recipe_id: id,
                capability_id: cap,
            },
        )),
    };
    conn.send(&preview(4, cap.clone(), recipe_id))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::GetNetworkPolicyForRecipe(r)) => {
            let policy = r.policy.expect("policy present");
            assert_eq!(policy.allowed_destinations.len(), 1);
            use proxenos_proto::capabilities::allowed_destination_proto::HostPattern;
            assert_eq!(
                policy.allowed_destinations[0].host_pattern,
                Some(HostPattern::Exact("registry.npmjs.org".into()))
            );
        }
        other => panic!("expected GetNetworkPolicyForRecipe, got {other:?}"),
    }

    conn.send(&preview(5, cap, Uuid::new_v4().to_string()))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "recipe not found");

    drop(conn);
    h.shutdown().await;
}

/// The sync launch door (tag 84): register + launch over the WIRE against
/// the fake sandbox registry — the dispatch twin of `recipe_launch.rs`'s
/// in-process tests. A gate denial with an unknown capability stays
/// opaque.
#[tokio::test]
async fn launch_recipe_over_the_wire() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(recipe_seams(Some(fake.clone()))).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    conn.send(&register_frame(3, &cap, "wire-launch"))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    let recipe_id = match frame.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };

    let launch = |req_id: u64, cap: String, id: String| proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::LaunchRecipe(
            proto::LaunchRecipeRequest {
                capability_id: cap,
                recipe_id: id,
                mounts: vec![proto::RecipeLaunchMount {
                    role: mount_role_to_proto(MountRole::Workspace) as i32,
                    host_path: host_proj().to_string_lossy().into_owned(),
                }],
            },
        )),
    };
    conn.send(&launch(4, cap.clone(), recipe_id.clone()))
        .await
        .unwrap();
    let frame = recv_frame(&mut conn).await;
    match frame.body {
        Some(proto::server_frame::Body::LaunchRecipe(r)) => {
            assert!(!r.sandbox_id.is_empty());
            assert!(!r.lifecycle_capability_id.is_empty());
            assert!(!r.network_policy_capability_id.is_empty());
            assert!(!r.exec_capability_id.is_empty());
            assert_eq!(r.entrypoint, vec!["claude"]);
            assert_eq!(
                r.agent_instructions_report, None,
                "the recipe has no instructions"
            );
        }
        other => panic!("expected LaunchRecipe, got {other:?}"),
    }
    assert_eq!(fake.creates.lock().unwrap().len(), 1);

    // A recipe whose install command fails (future/0214): the launch is answered
    // all the same, and says how that command ended.
    conn.send(&register_recipe_frame(
        6,
        &cap,
        &with_instructions("wire-instructions"),
    ))
    .await
    .unwrap();
    let instructed_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    fake.answer_next_exec(Ok(proxenos_sandbox::ExecutionReport {
        exit_code: Some(4),
        termination: None,
        stdout: Some(Vec::new()),
        stdout_left_out: Some(0),
        stderr: Some(b"File exists".to_vec()),
        stderr_left_out: Some(0),
        wall_time_elapsed: std::time::Duration::ZERO,
        peak_memory_bytes: 0,
    }));
    conn.send(&launch(7, cap.clone(), instructed_id))
        .await
        .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::LaunchRecipe(r)) => assert_eq!(
            r.agent_instructions_report,
            Some(proto::AgentInstructionsReportProto {
                result: "failed".into(),
                exit_code: Some(4),
                detail: String::new(),
                stdout: Vec::new(),
                stderr: b"File exists".to_vec(),
            })
        ),
        other => panic!("expected LaunchRecipe, got {other:?}"),
    }
    assert_eq!(fake.creates.lock().unwrap().len(), 2);

    // Unknown capability: the launch gate is as opaque as every other.
    conn.send(&launch(5, Uuid::new_v4().to_string(), recipe_id))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");
    assert_eq!(fake.creates.lock().unwrap().len(), 2, "no third create");

    drop(conn);
    h.shutdown().await;
}

/// gortyn/phase-6 (P6-18): the DAEMON refuses a `prompt` rung where no
/// local door could ask — without brokering, or beside a forward target —
/// and an unknown rung at decode, each `bad_request` with the rule's own
/// message and nothing registered; a brokered `prompt` recipe registers and
/// reads back with its rung. The CLI pre-validates with the same rule, so
/// this is the only place the daemon's half is observed over the wire.
#[tokio::test]
async fn register_refuses_an_approval_rung_no_door_could_ask_over_the_wire() {
    use proxenos_capabilities::AgentApproval;
    use proxenos_proto::capabilities::AgentApprovalProto;

    let h = Harness::start_with_seams(recipe_seams(None)).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    let register =
        |req_id: u64, recipe: proxenos_proto::recipes::HarnessRecipeProto| proto::ClientFrame {
            request_id: req_id,
            body: Some(proto::client_frame::Body::RegisterRecipe(
                proto::RegisterRecipeRequest {
                    capability_id: cap.clone(),
                    recipe: Some(recipe),
                },
            )),
        };

    let mut unbrokered = recipe("prompt-unbrokered");
    unbrokered.agent_approval = AgentApproval::Prompt;
    conn.send(&register(3, recipe_to_proto(&unbrokered)))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::BAD_REQUEST).await;
    assert!(
        msg.contains("agent_approval prompt requires agent_brokering"),
        "{msg}"
    );

    let mut forwarding = recipe("prompt-forwarding");
    forwarding.agent_brokering = true;
    forwarding.agent_forward_target = Some("6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b".into());
    forwarding.agent_approval = AgentApproval::Prompt;
    conn.send(&register(4, recipe_to_proto(&forwarding)))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 4, error_codes::BAD_REQUEST).await;
    assert!(
        msg.contains("agent_approval prompt is refused beside agent_forward_target"),
        "{msg}"
    );

    let mut unknown = recipe_to_proto(&recipe("rung-unknown"));
    unknown.agent_approval = 7;
    conn.send(&register(5, unknown)).await.unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::BAD_REQUEST).await;
    assert!(msg.contains("agent_approval is not a known rung"), "{msg}");

    conn.send(&proto::ClientFrame {
        request_id: 6,
        body: Some(proto::client_frame::Body::ListRecipes(
            proto::ListRecipesRequest {
                capability_id: cap.clone(),
                include_disabled: true,
            },
        )),
    })
    .await
    .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::ListRecipes(l)) => {
            assert!(l.recipes.is_empty(), "nothing registered")
        }
        other => panic!("expected ListRecipes, got {other:?}"),
    }

    let mut asking = recipe("prompt-brokered");
    asking.agent_brokering = true;
    asking.agent_approval = AgentApproval::Prompt;
    conn.send(&register(7, recipe_to_proto(&asking)))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    conn.send(&get_frame(8, &cap, &recipe_id)).await.unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::GetRecipe(r)) => {
            let rec = r.recipe.expect("recipe present");
            assert_eq!(
                rec.agent_approval,
                AgentApprovalProto::AgentApprovalPrompt as i32
            );
        }
        other => panic!("expected GetRecipe, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

/// gortyn/5.1 P5-1a: `RegisterRecipe` — the CLI's `recipe register --ssh`
/// and the app's save both land here — refuses a malformed fleet-seat row
/// `bad_request` with the rule's own message, and nothing is registered.
#[tokio::test]
async fn register_refuses_a_malformed_seat_over_the_wire() {
    let h = Harness::start_with_seams(recipe_seams(None)).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    let mut bad = recipe("seat-glob");
    bad.network_policy.allowed_destinations.push(
        proxenos_capabilities::AllowedDestination::new(
            proxenos_capabilities::DnsHostPattern::parse("*.mesh").unwrap(),
            vec![],
            vec![proxenos_capabilities::Protocol::Ssh],
        )
        .unwrap(),
    );
    conn.send(&proto::ClientFrame {
        request_id: 3,
        body: Some(proto::client_frame::Body::RegisterRecipe(
            proto::RegisterRecipeRequest {
                capability_id: cap.clone(),
                recipe: Some(recipe_to_proto(&bad)),
            },
        )),
    })
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 3, error_codes::BAD_REQUEST).await;
    assert!(msg.contains("may not be a glob"), "{msg}");

    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::ListRecipes(
            proto::ListRecipesRequest {
                capability_id: cap,
                include_disabled: true,
            },
        )),
    })
    .await
    .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::ListRecipes(l)) => {
            assert!(l.recipes.is_empty(), "nothing registered")
        }
        other => panic!("expected ListRecipes, got {other:?}"),
    }

    drop(conn);
    h.shutdown().await;
}

fn update_frame(
    req_id: u64,
    cap: &str,
    recipe: Option<proxenos_proto::recipes::HarnessRecipeProto>,
    expected: &str,
) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::UpdateRecipe(
            proto::UpdateRecipeRequest {
                capability_id: cap.into(),
                recipe,
                expected_content_hash: expected.into(),
            },
        )),
    }
}

/// release-readiness T13: tag 104 over the wire — the gate, the two
/// required fields, the in-place update (same id, the new revision's hash
/// back), the stale-token refusal through the recipe-error mapper, and an
/// unknown id.
#[tokio::test]
async fn update_recipe_over_the_wire() {
    let h = Harness::start_with_seams(recipe_seams(None)).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    conn.send(&register_frame(3, &cap, "wire-recipe"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    conn.send(&get_frame(4, &cap, &recipe_id)).await.unwrap();
    let loaded = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::GetRecipe(r)) => {
            proxenos_recipes::codec::proto_to_recipe(r.recipe.unwrap()).unwrap()
        }
        other => panic!("expected GetRecipe, got {other:?}"),
    };
    let loaded_hash = proxenos_recipes::content_hash(&loaded).unwrap();
    let mut next = loaded.clone();
    next.recipe_version = "2".into();

    // The gate runs first: an unknown capability is opaque.
    conn.send(&update_frame(
        5,
        &Uuid::new_v4().to_string(),
        Some(recipe_to_proto(&next)),
        &loaded_hash,
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 5, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "capability not found");

    conn.send(&update_frame(6, &cap, None, &loaded_hash))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 6, error_codes::BAD_REQUEST).await;
    assert_eq!(msg, "recipe is required");

    conn.send(&update_frame(7, &cap, Some(recipe_to_proto(&next)), ""))
        .await
        .unwrap();
    let msg = expect_error(&mut conn, 7, error_codes::BAD_REQUEST).await;
    assert!(
        msg.starts_with("expected_content_hash is required"),
        "{msg}"
    );

    conn.send(&update_frame(
        8,
        &cap,
        Some(recipe_to_proto(&next)),
        &loaded_hash,
    ))
    .await
    .unwrap();
    let new_hash = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::UpdateRecipe(r)) => r.recipe_content_hash,
        other => panic!("expected UpdateRecipe, got {other:?}"),
    };
    assert_eq!(new_hash, proxenos_recipes::content_hash(&next).unwrap());
    conn.send(&get_frame(9, &cap, &recipe_id)).await.unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::GetRecipe(r)) => {
            let got = proxenos_recipes::codec::proto_to_recipe(r.recipe.unwrap()).unwrap();
            assert_eq!(got, next, "same id, the new descriptor");
        }
        other => panic!("expected GetRecipe, got {other:?}"),
    }

    // The same save again, from the now-stale token.
    conn.send(&update_frame(
        10,
        &cap,
        Some(recipe_to_proto(&next)),
        &loaded_hash,
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 10, error_codes::BAD_REQUEST).await;
    assert!(
        msg.starts_with("the recipe changed since it was loaded"),
        "{msg}"
    );

    let ghost = proxenos_recipes::HarnessRecipe {
        id: proxenos_recipes::RecipeId(Uuid::new_v4()),
        ..next.clone()
    };
    conn.send(&update_frame(
        11,
        &cap,
        Some(recipe_to_proto(&ghost)),
        &new_hash,
    ))
    .await
    .unwrap();
    let msg = expect_error(&mut conn, 11, error_codes::NOT_FOUND).await;
    assert_eq!(msg, "recipe not found");

    drop(conn);
    h.shutdown().await;
}

/// release-readiness T13 (R-8): a remove names the harness folder it leaves
/// behind — by this daemon's collection, and only when one exists.
#[tokio::test]
async fn remove_names_the_kept_harness_folder() {
    let h = Harness::start_with_seams(recipe_seams(None)).await;
    let home = tempfile::TempDir::new().unwrap();
    let collection = home.path().join(".proxenos").join("recipes");
    h.kernel
        .harness_collection
        .set(Ok(collection.clone()))
        .unwrap();
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;

    let mut kept = Vec::new();
    for (i, name) in ["with-folder", "without-folder"].into_iter().enumerate() {
        let req = 3 + 2 * i as u64;
        conn.send(&register_frame(req, &cap, name)).await.unwrap();
        let recipe_id = match recv_frame(&mut conn).await.body {
            Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
            other => panic!("expected RegisterRecipe, got {other:?}"),
        };
        let folder = collection.join(&recipe_id).join("harness");
        if i == 0 {
            std::fs::create_dir_all(&folder).unwrap();
        }
        conn.send(&proto::ClientFrame {
            request_id: req + 1,
            body: Some(proto::client_frame::Body::RemoveRecipe(
                proto::RemoveRecipeRequest {
                    capability_id: cap.clone(),
                    recipe_id,
                },
            )),
        })
        .await
        .unwrap();
        match recv_frame(&mut conn).await.body {
            Some(proto::server_frame::Body::RemoveRecipe(r)) => {
                kept.push((r.kept_harness_folder, folder));
            }
            other => panic!("expected RemoveRecipe, got {other:?}"),
        }
    }
    assert_eq!(kept[0].0, kept[0].1.display().to_string());
    assert!(kept[0].1.is_dir(), "never deleted");
    assert_eq!(kept[1].0, "", "no folder, nothing named");

    drop(conn);
    h.shutdown().await;
}

/// owed/release-readiness/t13/03, the sync launch door: a client that
/// disconnects while the recipe's setup command runs stops it, writes
/// nothing, and the session closes `client_disconnect` once the setup has
/// ended, with the launch's pre-issued grants revoked.
#[tokio::test]
async fn a_client_gone_during_the_setup_command_stops_it_and_closes_the_session() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(recipe_seams(Some(fake.clone()))).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_frame(3, &cap, "held-launch"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    let hold = crate::recipe_launch::ExecHold::default();
    fake.hold_next_exec(hold.clone());
    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::LaunchRecipe(
            proto::LaunchRecipeRequest {
                capability_id: cap,
                recipe_id,
                mounts: vec![proto::RecipeLaunchMount {
                    role: mount_role_to_proto(MountRole::Workspace) as i32,
                    host_path: host_proj().to_string_lossy().into_owned(),
                }],
            },
        )),
    })
    .await
    .unwrap();
    let wait = std::time::Duration::from_secs(5);
    tokio::time::timeout(wait, hold.entered.notified())
        .await
        .expect("the setup command started");
    drop(conn);
    tokio::time::timeout(wait, hold.stopped.notified())
        .await
        .expect("the setup command's stop fired");
    assert_eq!(
        *hold.cause.lock().unwrap(),
        Some(proxenos_sandbox::ExecStopCause::ClientDisconnected)
    );

    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    let session_row = || async {
        sqlx::query_as::<_, (Option<String>, Option<String>)>(
            "SELECT closed_at, close_reason FROM sessions",
        )
        .fetch_one(pool)
        .await
        .unwrap()
    };
    assert_eq!(
        session_row().await,
        (None, None),
        "closed before the setup ended"
    );
    hold.release.notify_one();
    let row = tokio::time::timeout(wait, async {
        loop {
            let row = session_row().await;
            if row.0.is_some() {
                return row;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the session closed after the setup ended");
    assert_eq!(row.1.as_deref(), Some("client_disconnect"));
    assert_eq!(hold.finished.load(std::sync::atomic::Ordering::SeqCst), 1);
    let live: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM capabilities WHERE bound_to_session IS NOT NULL AND revoked_at IS NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(live, 0, "no launch grant outlives the client");
    h.shutdown().await;
}

/// owed/release-readiness/t13/03, the sync launch door while the sandbox is
/// not yet ready: a client gone during the setup-ready wait ends that wait
/// at once and never tries the exec again (no command started, no row).
/// A wait that polled on would try once more after the stop.
#[tokio::test]
async fn a_client_gone_during_the_setup_ready_wait_ends_it() {
    let fake = Arc::new(FakeSandboxRegistry::new(0).not_ready_for_first(u32::MAX));
    let h = Harness::start_with_seams(recipe_seams(Some(fake.clone()))).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_frame(3, &cap, "never-ready"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::LaunchRecipe(
            proto::LaunchRecipeRequest {
                capability_id: cap,
                recipe_id,
                mounts: vec![proto::RecipeLaunchMount {
                    role: mount_role_to_proto(MountRole::Workspace) as i32,
                    host_path: host_proj().to_string_lossy().into_owned(),
                }],
            },
        )),
    })
    .await
    .unwrap();
    // Let the create land and the ready-wait begin.
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert_eq!(fake.creates.lock().unwrap().len(), 1);
    drop(conn);
    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    let reason = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let row: (Option<String>, Option<String>) =
                sqlx::query_as("SELECT closed_at, close_reason FROM sessions")
                    .fetch_one(pool)
                    .await
                    .unwrap();
            if row.0.is_some() {
                return row.1;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the session closed within 5 s, not after the 30 s ready-wait");
    assert_eq!(reason.as_deref(), Some("client_disconnect"));
    assert_eq!(
        fake.execs_after_stop
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "the stop ended the wait without trying the exec again"
    );
    h.shutdown().await;
}

/// Shutdown during a launch's setup command. With `finish_ok` the setup
/// finishes anyway (its exit won the race against the stop): the
/// still-connected client gets its launch's own answer for its request id,
/// which this returns. Without it the stop ends the setup and nothing
/// answers the request. Either way the loop's `unavailable` (request id 0)
/// follows.
async fn shutdown_mid_setup(setup_exit_code: i32, finish_ok: bool) -> Option<proto::ServerFrame> {
    shutdown_mid_exec(&recipe("shutdown-launch"), setup_exit_code, finish_ok).await
}

/// Shut proxd down while the launch's first exec runs.
async fn shutdown_mid_exec(
    recipe: &proxenos_recipes::HarnessRecipe,
    setup_exit_code: i32,
    finish_ok: bool,
) -> Option<proto::ServerFrame> {
    let fake = Arc::new(FakeSandboxRegistry::new(setup_exit_code));
    let h = Harness::start_with_seams(recipe_seams(Some(fake.clone()))).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_recipe_frame(3, &cap, recipe))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    let hold = crate::recipe_launch::ExecHold {
        finish_ok,
        ..Default::default()
    };
    fake.hold_next_exec(hold.clone());
    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::LaunchRecipe(
            proto::LaunchRecipeRequest {
                capability_id: cap,
                recipe_id,
                mounts: vec![proto::RecipeLaunchMount {
                    role: mount_role_to_proto(MountRole::Workspace) as i32,
                    host_path: host_proj().to_string_lossy().into_owned(),
                }],
            },
        )),
    })
    .await
    .unwrap();
    let wait = std::time::Duration::from_secs(5);
    tokio::time::timeout(wait, hold.entered.notified())
        .await
        .expect("the setup command started");
    h.shutdown.cancel();
    tokio::time::timeout(wait, hold.stopped.notified())
        .await
        .expect("the setup command's stop fired");
    hold.release.notify_one();
    let answer = if finish_ok {
        let answer = recv_frame(&mut conn).await;
        assert_eq!(answer.request_id, 4, "the launch's own request id");
        Some(answer)
    } else {
        None
    };
    let msg = expect_error(&mut conn, 0, error_codes::UNAVAILABLE).await;
    assert_eq!(msg, "daemon shutting down");
    h.shutdown().await;
    answer
}

/// owed/release-readiness/t13/03: shutdown stops a launch's setup command
/// at once; the stopped launch is not answered, only the loop's
/// `unavailable`.
#[tokio::test]
async fn a_shutdown_mid_setup_stops_it_and_answers_only_unavailable() {
    assert!(shutdown_mid_setup(0, false).await.is_none());
}

/// The same for the agent instructions (`future/0214`): a stop is no failed command,
/// so it ends the launch.
#[tokio::test]
async fn a_shutdown_mid_install_command_stops_it_and_answers_only_unavailable() {
    let recipe = with_instructions("shutdown-instructions");
    assert!(shutdown_mid_exec(&recipe, 0, false).await.is_none());
}

/// owed/release-readiness/t13/03: a launch whose setup finished during
/// shutdown is answered, so a retry never launches twice.
#[tokio::test]
async fn a_shutdown_mid_setup_still_answers_a_launch_that_finished() {
    let answer = shutdown_mid_setup(0, true).await.expect("answered");
    assert!(
        matches!(
            answer.body,
            Some(proto::server_frame::Body::LaunchRecipe(_))
        ),
        "the finished launch's response: {answer:?}"
    );
}

/// owed/release-readiness/t13/03: a setup that failed on its own during
/// shutdown is answered with its refusal, which names the sandbox it left.
#[tokio::test]
async fn a_shutdown_mid_setup_still_answers_a_setup_that_failed() {
    let answer = shutdown_mid_setup(3, true).await.expect("answered");
    match answer.body {
        Some(proto::server_frame::Body::Error(e)) => {
            assert!(
                e.message.contains("is still running: destroy it before"),
                "{e:?}"
            );
        }
        other => panic!("expected the setup's refusal, got {other:?}"),
    }
}

/// `tag 92` with the workspace mount the fakes accept.
fn submit_launch_frame(req_id: u64, cap: &str, recipe_id: &str) -> proto::ClientFrame {
    proto::ClientFrame {
        request_id: req_id,
        body: Some(proto::client_frame::Body::SubmitLaunchRecipe(
            proto::SubmitLaunchRecipeRequest {
                request: Some(proto::LaunchRecipeRequest {
                    capability_id: cap.to_owned(),
                    recipe_id: recipe_id.to_owned(),
                    mounts: vec![proto::RecipeLaunchMount {
                        role: mount_role_to_proto(MountRole::Workspace) as i32,
                        host_path: host_proj().to_string_lossy().into_owned(),
                    }],
                }),
            },
        )),
    }
}

/// Wait (bounded) for the one session row to close; its close reason.
async fn session_closed(pool: &sqlx::SqlitePool) -> Option<String> {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let (closed, reason) = sqlx::query_as::<_, (Option<String>, Option<String>)>(
                "SELECT closed_at, close_reason FROM sessions",
            )
            .fetch_one(pool)
            .await
            .unwrap();
            if closed.is_some() {
                return reason;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the session closed")
}

async fn live_session_caps(pool: &sqlx::SqlitePool) -> i64 {
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM capabilities WHERE bound_to_session IS NOT NULL AND revoked_at IS NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// owed/release-readiness/t13/11, the owed item's window: the async launch
/// door's job has passed its `RecipeManage` check and reached its first
/// pre-issue when the client goes. The session closes (revoke, then
/// `session.closed`) while that mint is parked; released, the mint is refused
/// and the launch stops there: nothing bound to the closed session is live,
/// and no sandbox is created. Before the fix the mint landed live after the
/// close, and the launch went on to create the sandbox.
#[tokio::test]
async fn an_async_launch_mints_nothing_after_its_client_is_gone() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let hold = IssueHold::default();
    let h = Harness::start_with_seams(HarnessSeams {
        hold_first_issue: Some(hold.clone()),
        ..recipe_seams(Some(fake.clone()))
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_frame(3, &cap, "late-launch"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    conn.send(&submit_launch_frame(4, &cap, &recipe_id))
        .await
        .unwrap();
    match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::SubmitLaunchRecipe(r)) => assert!(!r.job_id.is_empty()),
        other => panic!("expected SubmitLaunchRecipe, got {other:?}"),
    }
    let wait = std::time::Duration::from_secs(5);
    tokio::time::timeout(wait, hold.entered.notified())
        .await
        .expect("the job reached its first pre-issue");

    drop(conn);
    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    assert_eq!(
        session_closed(pool).await.as_deref(),
        Some("client_disconnect")
    );

    hold.release.notify_one();
    tokio::time::timeout(wait, hold.returned.notified())
        .await
        .expect("the parked mint was answered");
    let outcome = hold.outcome.lock().unwrap().clone();
    assert_eq!(
        outcome,
        Some(Err("NotAuthorized".to_owned())),
        "the closed session's mint is refused"
    );
    assert_eq!(
        live_session_caps(pool).await,
        0,
        "nothing outlives the client"
    );
    assert!(
        fake.creates.lock().unwrap().is_empty(),
        "the launch stopped at its refused pre-issue"
    );
    h.shutdown().await;
}

/// owed/release-readiness/t13/11, the async door's setup command: a client
/// gone while it runs stops it with `client_disconnected`, as the sync door's
/// (t13/03). Unlike the sync door, the session does not wait for the job: it
/// closes at once, its grants revoked, while the stopped exec winds down.
#[tokio::test]
async fn an_async_launch_setup_command_stops_when_its_client_is_gone() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(recipe_seams(Some(fake.clone()))).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_frame(3, &cap, "held-async-launch"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    let hold = crate::recipe_launch::ExecHold::default();
    fake.hold_next_exec(hold.clone());
    conn.send(&submit_launch_frame(4, &cap, &recipe_id))
        .await
        .unwrap();
    let wait = std::time::Duration::from_secs(5);
    tokio::time::timeout(wait, hold.entered.notified())
        .await
        .expect("the setup command started");

    drop(conn);
    tokio::time::timeout(wait, hold.stopped.notified())
        .await
        .expect("the setup command's stop fired");
    assert_eq!(
        *hold.cause.lock().unwrap(),
        Some(proxenos_sandbox::ExecStopCause::ClientDisconnected)
    );
    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    assert_eq!(
        session_closed(pool).await.as_deref(),
        Some("client_disconnect")
    );
    assert_eq!(
        live_session_caps(pool).await,
        0,
        "no launch grant outlives the client"
    );

    hold.release.notify_one();
    tokio::time::timeout(wait, async {
        while hold.finished.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the stopped exec wound down");
    assert_eq!(live_session_caps(pool).await, 0);
    h.shutdown().await;
}

/// owed/release-readiness/t13/11, a shutdown: the async job's setup command is
/// stopped with `DaemonShutdown`, the cause the sync door's stop carries,
/// not as if its client had gone.
#[tokio::test]
async fn an_async_launch_setup_command_stops_with_daemon_shutdown_on_shutdown() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let h = Harness::start_with_seams(recipe_seams(Some(fake.clone()))).await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_frame(3, &cap, "shutdown-async-launch"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    let hold = crate::recipe_launch::ExecHold::default();
    fake.hold_next_exec(hold.clone());
    conn.send(&submit_launch_frame(4, &cap, &recipe_id))
        .await
        .unwrap();
    let wait = std::time::Duration::from_secs(5);
    tokio::time::timeout(wait, hold.entered.notified())
        .await
        .expect("the setup command started");

    h.shutdown.cancel();
    tokio::time::timeout(wait, hold.stopped.notified())
        .await
        .expect("the setup command's stop fired");
    assert_eq!(
        *hold.cause.lock().unwrap(),
        Some(proxenos_sandbox::ExecStopCause::DaemonShutdown)
    );
    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    assert_eq!(
        session_closed(pool).await.as_deref(),
        Some("daemon_shutdown")
    );
    hold.release.notify_one();
    drop(conn);
    h.shutdown().await;
}

/// The launch's own grants (labelled `recipe_launch.*`): (total, revoked by
/// the launch itself because its caller went away).
async fn launch_caps(pool: &sqlx::SqlitePool) -> (i64, i64) {
    sqlx::query_as(
        "SELECT COUNT(*), \
         COALESCE(SUM(revoke_reason = 'recipe_launch: its caller is gone'), 0) \
         FROM capabilities WHERE label LIKE 'recipe_launch.%'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// owed/release-readiness/t13/22, the sync door (tag 84): a client gone while
/// its launch mints its pre-issues never gets a create. The launch's check
/// before the create sees the fired stop, revokes the pre-issues itself and
/// stops; the session then closes `client_disconnect`. Before, the create ran
/// and left a sandbox no one held.
#[tokio::test]
async fn a_sync_launch_whose_client_goes_during_its_pre_issues_never_creates() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let hold = IssueHold::default();
    let h = Harness::start_with_seams(HarnessSeams {
        hold_first_issue: Some(hold.clone()),
        ..recipe_seams(Some(fake.clone()))
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_frame(3, &cap, "sync-stopped-launch"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    conn.send(&proto::ClientFrame {
        request_id: 4,
        body: Some(proto::client_frame::Body::LaunchRecipe(
            proto::LaunchRecipeRequest {
                capability_id: cap,
                recipe_id,
                mounts: vec![proto::RecipeLaunchMount {
                    role: mount_role_to_proto(MountRole::Workspace) as i32,
                    host_path: host_proj().to_string_lossy().into_owned(),
                }],
            },
        )),
    })
    .await
    .unwrap();
    let wait = std::time::Duration::from_secs(5);
    tokio::time::timeout(wait, hold.entered.notified())
        .await
        .expect("the launch reached its first pre-issue");
    drop(conn);
    // The door's watcher sees the EOF and fires the stop while the launch is
    // parked; nothing outside the door can observe that, so give the local
    // socket's EOF a moment to land before releasing.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    hold.release.notify_one();

    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    assert_eq!(
        session_closed(pool).await.as_deref(),
        Some("client_disconnect")
    );
    assert!(
        fake.creates.lock().unwrap().is_empty(),
        "no create after the client went"
    );
    let (total, revoked_by_launch) = launch_caps(pool).await;
    assert!(total > 0, "the pre-issues were minted");
    assert_eq!(
        revoked_by_launch, total,
        "the launch revoked its own pre-issues"
    );
    h.shutdown().await;
}

/// owed/release-readiness/t13/22, the async door (tag 92), the gap before the
/// seal: the teardown has fired the job's stop (step 8a) but its revoke has
/// not sealed the session yet, so the job's pre-issues still mint. The check
/// before the create sees the stop, revokes them itself and stops: no create,
/// and nothing of the launch is live even before the close's revoke runs.
#[tokio::test]
async fn an_async_launch_minting_before_its_seal_never_creates() {
    let fake = Arc::new(FakeSandboxRegistry::new(0));
    let issue_hold = IssueHold::default();
    let revoke_hold = IssueHold::default();
    let h = Harness::start_with_seams(HarnessSeams {
        hold_first_issue: Some(issue_hold.clone()),
        hold_session_revoke: Some(revoke_hold.clone()),
        ..recipe_seams(Some(fake.clone()))
    })
    .await;
    let mut conn = h.connect().await;
    open_session(&mut conn).await;
    let cap = find_seeded_cap(&mut conn, 2, "recipe_manage").await;
    conn.send(&register_frame(3, &cap, "async-stopped-launch"))
        .await
        .unwrap();
    let recipe_id = match recv_frame(&mut conn).await.body {
        Some(proto::server_frame::Body::RegisterRecipe(r)) => r.recipe_id,
        other => panic!("expected RegisterRecipe, got {other:?}"),
    };
    conn.send(&submit_launch_frame(4, &cap, &recipe_id))
        .await
        .unwrap();
    let wait = std::time::Duration::from_secs(5);
    tokio::time::timeout(wait, issue_hold.entered.notified())
        .await
        .expect("the job reached its first pre-issue");
    drop(conn);
    tokio::time::timeout(wait, revoke_hold.entered.notified())
        .await
        .expect("the teardown fired the stop and reached its revoke");

    issue_hold.release.notify_one();
    let pool = h.store.as_ref().expect("harness keeps its store").pool();
    let settled = tokio::time::timeout(wait, async {
        loop {
            let (total, revoked_by_launch) = launch_caps(pool).await;
            if total > 0 && revoked_by_launch == total {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        settled.is_ok(),
        "the job revoked its own pre-issues before the close's revoke ran"
    );
    assert!(
        fake.creates.lock().unwrap().is_empty(),
        "no create after the client went"
    );

    revoke_hold.release.notify_one();
    assert_eq!(
        session_closed(pool).await.as_deref(),
        Some("client_disconnect")
    );
    h.shutdown().await;
}
