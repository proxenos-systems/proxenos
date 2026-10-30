// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! v1.0/phase-4 milestone 4.6 end-to-end test: drive the `proxenos-test-client`
//! `recipe` subcommands as a real subprocess against a live `proxd`.
//!
//! Where `recipes_e2e.rs` exercises the RPCs at the IPC frame level, this suite
//! exercises the operator-facing CLI on top of them: argument parsing, the
//! per-invocation `recipe_manage` cap auto-discovery, and the JSON rendering. It
//! also confirms the daemon **seeds the Claude Code default recipe** (the CLI
//! `recipe list` sees it). The CLI binary is located as a sibling of `proxd`;
//! under a narrow `-p proxenos-daemon` run it may be unbuilt, so the test
//! self-skips (CI runs `--workspace`, where it is present).
//!
//! `recipe launch` is NOT exercised here — it needs a real sandbox backend
//! (the device-tier 4.7 e2e); the launch RPC's gate + resolution are covered by
//! `recipes_e2e.rs` and the kernel `recipe_launch` integration tests.

use crate::common::*;
use anyhow::Result;
use serde_json::Value;
use std::process::Output;

fn cli_err(out: &Output) -> String {
    assert!(
        !out.status.success(),
        "expected failure; stdout={}",
        String::from_utf8_lossy(&out.stdout)
    );
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[tokio::test]
async fn recipe_management_through_cli() -> Result<()> {
    let _serial = serial_guard().await;
    if locate_test_client_bin().is_none() {
        eprintln!(
            "skipping recipe_management_through_cli: proxenos-test-client binary not found \
             (run via `cargo test --workspace`)"
        );
        return Ok(());
    }
    let d = LiveDaemon::spawn().await?;
    let state_dir = d.state_dir.path().to_path_buf();

    // --- the daemon seeded the brokered claude-code default; the CLI lists it.
    let seeded = cli_ok(&run_cli(
        &state_dir,
        &["recipe", "list", "--include-disabled"],
    ));
    let claude = seeded
        .as_array()
        .expect("recipe list is a JSON array")
        .iter()
        .find(|r| r["name"] == "claude-code")
        .expect("the daemon should seed the brokered claude-code default recipe");
    assert_eq!(claude["enabled"], Value::Bool(true));
    assert_eq!(claude["lifetime"], "session");
    // The endpoint defaults are surfaced (operator-tunable): the brokered seed
    // targets the daemon endpoint with the `proxenos/default` alias model.
    assert_eq!(claude["endpoint"]["base_url"], "proxenos://broker");
    assert_eq!(claude["endpoint"]["api_flavor"], "anthropic");
    assert_eq!(claude["endpoint"]["model_override"], "proxenos/default");

    // --- register the built-in default under a fresh name; the daemon assigns
    //     a server-side id and the output is the realized descriptor.
    let reg = cli_ok(&run_cli(
        &state_dir,
        &["recipe", "register", "--name", "cli-test"],
    ));
    let recipe_id = reg["id"]
        .as_str()
        .expect("register prints the id")
        .to_string();
    assert_eq!(reg["name"], "cli-test");
    assert_eq!(reg["entrypoint"][0], "claude");

    // --- get round-trips under the server id.
    let got = cli_ok(&run_cli(&state_dir, &["recipe", "get", &recipe_id]));
    assert_eq!(got["id"], recipe_id);
    assert_eq!(got["name"], "cli-test");

    // --- policy (tag-60) resolves the recipe's egress allow-list.
    let policy = cli_ok(&run_cli(&state_dir, &["recipe", "policy", &recipe_id]));
    let dests = policy["allowed_destinations"]
        .as_array()
        .expect("policy carries allowed_destinations");
    assert!(
        dests.iter().any(|d| d["host"] == "registry.npmjs.org"),
        "the seeded policy must permit the npm registry: {policy}"
    );

    // --- gortyn/3.4: `--ssh HOST[:PORT]` (repeatable) appends `Ssh` rows
    //     beside the harness Https rows, and `--agent-brokering` is now
    //     readable from the printed descriptor. A bare host carries no port
    //     (the policy admits the scheme default 22); a nonstandard port is
    //     explicit — the ADR 0037 shape.
    let ssh = cli_ok(&run_cli(
        &state_dir,
        &[
            "recipe",
            "register",
            "--name",
            "cli-test-ssh",
            "--agent-brokering",
            "--ssh",
            "github.com",
            "--ssh",
            "git.example.com:2222",
        ],
    ));
    assert_eq!(ssh["agent_brokering"], true, "{ssh}");
    let ssh_dests = ssh["network_policy"]["allowed_destinations"]
        .as_array()
        .expect("the registered descriptor carries allowed_destinations");
    let has = |host: &str, ports: &[u16], protocol: &str| {
        ssh_dests.iter().any(|d| {
            d["host"] == host
                && d["ports"] == serde_json::json!(ports)
                && d["protocols"] == serde_json::json!([protocol])
        })
    };
    assert!(has("github.com", &[], "ssh"), "{ssh}");
    assert!(has("git.example.com", &[2222], "ssh"), "{ssh}");
    assert!(
        has("github.com", &[443], "https"),
        "the seeded row stays: {ssh}"
    );
    assert!(has("registry.npmjs.org", &[443], "https"), "{ssh}");
    cli_ok(&run_cli(
        &state_dir,
        &["recipe", "remove", ssh["id"].as_str().unwrap()],
    ));

    // --- future/0158 (rr-egress-hardening-5/-8): a `localhost` destination
    //     is refused at the write door, typed, through the real daemon —
    //     the egress proxy would never dial what it resolves to.
    let refused = cli_err(&run_cli(
        &state_dir,
        &[
            "recipe",
            "register",
            "--name",
            "cli-test-localhost",
            "--ssh",
            "localhost:2222",
        ],
    ));
    assert!(
        refused.contains("bad_request") && refused.contains("localhost"),
        "a localhost destination is refused typed: {refused}"
    );

    // --- future/0158 (rr-egress-hardening-6/-13 (ii)): a stored recipe gets
    //     the private-address opt-in IN PLACE, keeping its id, and `--off`
    //     clears it; `--ssh-private` registers a row that already carries it.
    let lan = cli_ok(&run_cli(
        &state_dir,
        &[
            "recipe",
            "register",
            "--name",
            "cli-test-lan",
            "--ssh",
            "nas.lan.example:2222",
            "--ssh-private",
            "git.lan.example",
        ],
    ));
    let lan_id = lan["id"].as_str().unwrap().to_owned();
    let opt_in = |recipe: &serde_json::Value, host: &str| {
        recipe["network_policy"]["allowed_destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["host"] == host)
            .map(|d| d["allow_private_addresses"].clone())
    };
    assert_eq!(
        opt_in(&lan, "nas.lan.example"),
        Some(serde_json::json!(false)),
        "{lan}"
    );
    assert_eq!(
        opt_in(&lan, "git.lan.example"),
        Some(serde_json::json!(true)),
        "{lan}"
    );
    for (args, want) in [(vec![], true), (vec!["--off"], false)] {
        let mut argv = vec![
            "recipe",
            "allow-private",
            lan_id.as_str(),
            "nas.lan.example",
        ];
        argv.extend(args);
        let set = cli_ok(&run_cli(&state_dir, &argv));
        assert_eq!(set["destinations_changed"], 1, "{set}");
        let got = cli_ok(&run_cli(&state_dir, &["recipe", "get", lan_id.as_str()]));
        assert_eq!(got["id"], lan_id.as_str(), "the id is kept: {got}");
        assert_eq!(
            opt_in(&got, "nas.lan.example"),
            Some(serde_json::json!(want)),
            "{got}"
        );
    }
    let none = cli_err(&run_cli(
        &state_dir,
        &["recipe", "allow-private", lan_id.as_str(), "other.example"],
    ));
    assert!(none.contains("no destination"), "{none}");
    cli_ok(&run_cli(&state_dir, &["recipe", "remove", lan_id.as_str()]));

    // --- gortyn/4.3 (P4-47): `--agent-forward DEVICE_UUID` rides the same
    //     register verb and survives the round trip through the store's
    //     descriptor blob (proto field 26). The recipe just registered above
    //     is the control: brokering ON and no target projects `null`, so an
    //     omitted field cannot satisfy the positive assertion below.
    assert_eq!(
        ssh["agent_forward_target"],
        serde_json::Value::Null,
        "brokering without a target stays on this seat's upstream: {ssh}"
    );
    let forward_target = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    let forward = cli_ok(&run_cli(
        &state_dir,
        &[
            "recipe",
            "register",
            "--name",
            "cli-test-agent-forward",
            "--agent-brokering",
            "--agent-forward",
            forward_target,
        ],
    ));
    assert_eq!(forward["agent_brokering"], true, "{forward}");
    assert_eq!(forward["agent_forward_target"], forward_target, "{forward}");
    // Read it back through `get`: the projection above could be printing the
    // descriptor the CLI built rather than the one the daemon stored.
    let fetched = cli_ok(&run_cli(
        &state_dir,
        &["recipe", "get", forward["id"].as_str().unwrap()],
    ));
    assert_eq!(fetched["agent_forward_target"], forward_target, "{fetched}");
    cli_ok(&run_cli(
        &state_dir,
        &["recipe", "remove", forward["id"].as_str().unwrap()],
    ));

    // --- register the api variant (the documented claude-code-api shape):
    //     base-url override + derived egress destination + the credential
    //     slot. The credential id is an arbitrary UUID — register stores the
    //     REF; existence is checked at launch, not here.
    let cred_id = "00000000-0000-4000-8000-00000000c0de";
    let api = cli_ok(&run_cli(
        &state_dir,
        &[
            "recipe",
            "register",
            "--name",
            "cli-test-api",
            "--base-url",
            "https://api.anthropic.com",
            "--model",
            "claude-haiku-4-5",
            "--credential",
            cred_id,
        ],
    ));
    assert_eq!(api["endpoint"]["base_url"], "https://api.anthropic.com");
    assert_eq!(api["endpoint"]["model_override"], "claude-haiku-4-5");
    assert_eq!(api["credential_handles"][0]["credential_id"], cred_id);
    assert_eq!(
        api["credential_handles"][0]["env_name"],
        "ANTHROPIC_API_KEY"
    );
    let api_dests = api["network_policy"]["allowed_destinations"]
        .as_array()
        .expect("descriptor carries the policy");
    assert!(
        api_dests
            .iter()
            .any(|d| d["host"] == "api.anthropic.com" && d["ports"][0] == 443),
        "the derived api.anthropic.com:443 destination must be present: {api}"
    );
    let api_id = api["id"].as_str().expect("id").to_string();
    cli_ok(&run_cli(&state_dir, &["recipe", "remove", &api_id]));

    // --- v1.0/phase-11: register the built-in `pi` and `opencode` harnesses
    //     via `--harness`. Both are brokered (proxenos://broker), keyless, and
    //     OpenAI-compatible (vs claude-code's Anthropic flavor); the daemon
    //     assigns a server id and the output is the realized descriptor.
    for harness in ["pi", "opencode"] {
        let name = format!("{harness}-cli-test");
        let reg = cli_ok(&run_cli(
            &state_dir,
            &["recipe", "register", "--harness", harness, "--name", &name],
        ));
        assert_eq!(reg["name"], name);
        assert_eq!(
            reg["entrypoint"][0], harness,
            "entrypoint is the harness bin"
        );
        assert_eq!(reg["endpoint"]["base_url"], "proxenos://broker");
        assert_eq!(reg["endpoint"]["api_flavor"], "openai_compatible");
        assert_eq!(reg["endpoint"]["model_override"], "proxenos/default");
        assert!(
            reg["credential_handles"]
                .as_array()
                .is_none_or(|a| a.is_empty()),
            "brokered {harness} is keyless: {reg}"
        );
        // Its egress permits npm but carries no inference destination (the
        // brokered channel is not egress).
        let dests = reg["network_policy"]["allowed_destinations"]
            .as_array()
            .expect("descriptor carries the policy");
        assert!(
            dests.iter().any(|d| d["host"] == "registry.npmjs.org"),
            "{harness} keeps npm setup egress: {reg}"
        );
        let id = reg["id"].as_str().expect("id").to_string();
        cli_ok(&run_cli(&state_dir, &["recipe", "remove", &id]));
    }
    // `--harness pi`/`opencode` are broker-only: `--base-url` is rejected (those
    // recipes do not take Claude Code's direct-to-backend / credential knobs).
    let rejected = cli_err(&run_cli(
        &state_dir,
        &[
            "recipe",
            "register",
            "--harness",
            "pi",
            "--name",
            "pi-bad",
            "--base-url",
            "https://x.example",
        ],
    ));
    assert!(
        rejected.contains("broker-only"),
        "pi rejects --base-url: {rejected}"
    );
    // The phase-11 seeded defaults `pi` + `opencode` are listed alongside
    // `claude-code` (OpenCode seeded once its tool-calling validated live).
    let listed = cli_ok(&run_cli(&state_dir, &["recipe", "list"]));
    let names: Vec<&str> = listed
        .as_array()
        .expect("recipe list is an array")
        .iter()
        .filter_map(|r| r["name"].as_str())
        .collect();
    assert!(
        names.contains(&"pi"),
        "the seeded pi default is listed: {names:?}"
    );
    assert!(
        names.contains(&"opencode"),
        "the seeded opencode default is listed (seeded at phase-11 once validated): {names:?}"
    );
    assert!(
        names.contains(&"claude-code"),
        "claude-code stays seeded: {names:?}"
    );

    // --- a duplicate enabled name conflicts (bad_request).
    let dup = cli_err(&run_cli(
        &state_dir,
        &["recipe", "register", "--name", "cli-test"],
    ));
    assert!(
        dup.contains("bad_request"),
        "duplicate enabled name should be bad_request: {dup}"
    );

    // --- remove, then get -> not_found.
    cli_ok(&run_cli(&state_dir, &["recipe", "remove", &recipe_id]));
    let gone = cli_err(&run_cli(&state_dir, &["recipe", "get", &recipe_id]));
    assert!(
        gone.contains("not_found"),
        "get after remove should be not_found: {gone}"
    );

    Ok(())
}
