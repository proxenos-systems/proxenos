// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! m74-flagship — the ONE-SESSION brokered-flagship driver for the
//! byzantion/7.4 inference arms.
//!
//! A recipe launch pre-issues SESSION-BOUND capabilities (they cascade-revoke
//! at session close — `recipe_launch.rs`), so launch + exec cannot be chained
//! across `proxenos-test-client` invocations: this driver runs the whole
//! flagship in one IPC session, the `windows_daemon_e2e::run_brokered_flagship`
//! frame sequence lifted verbatim onto the RUNNING seat daemon (never a
//! hermetic spawn):
//!
//!   connect → OpenSession → ListCapabilities(recipe_manage) →
//!   ListRecipes(find --recipe) → LaunchRecipe(workspace+harness mounts) →
//!   gate the setup report (exit 0) → print the in-guest broker env (stderr,
//!   informational) → exec `claude -p` (300 s wall, --debug tail to stderr) →
//!   REPLY ON STDOUT (the only stdout bytes — the m74 runner captures it) →
//!   SandboxDestroy → CloseSession.
//!
//! Transport: `--pipe [name]` (Windows named pipe; default the daemon's fixed
//! name) or `--state-dir <dir>` (unix — the `socket-path` discovery file, the
//! m65 readgate idiom). Arm (a) runs it ON MJOLNIR against the m74 seat; arm
//! (b) runs it on the Mac against the mac seat. The recipe named by
//! `--recipe` is the pre-registered m74 variant (the seeded claude-code shape
//! re-pointed at the serving-seat-only model — the m44 access-arm shape).

use std::path::PathBuf;

use anyhow::{Context, anyhow, bail};
use prost::Message as _;
use proxenos_ipc::Connection;
use proxenos_proto::ipc as proto;
use proxenos_proto::recipes as recipes_proto;
use proxenos_proto::sandbox as sbx;

struct Flags(std::collections::HashMap<String, String>);

impl Flags {
    fn parse(args: &[String]) -> anyhow::Result<Self> {
        let mut map = std::collections::HashMap::new();
        let mut it = args.iter();
        while let Some(k) = it.next() {
            let key = k
                .strip_prefix("--")
                .ok_or_else(|| anyhow!("expected --flag, got {k:?}"))?;
            let v = it
                .next()
                .ok_or_else(|| anyhow!("--{key} needs a value"))?;
            map.insert(key.to_string(), v.clone());
        }
        Ok(Self(map))
    }
    fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
    fn require(&self, key: &str) -> anyhow::Result<&str> {
        self.get(key)
            .ok_or_else(|| anyhow!("missing required --{key}"))
    }
}

async fn round_trip(
    conn: &mut Connection,
    request_id: u64,
    body: proto::client_frame::Body,
) -> anyhow::Result<proto::server_frame::Body> {
    conn.send(&proto::ClientFrame {
        request_id,
        body: Some(body),
    })
    .await
    .map_err(|e| anyhow!("send: {e}"))?;
    let frame: proto::ServerFrame = conn
        .recv()
        .await
        .map_err(|e| anyhow!("recv: {e}"))?
        .ok_or_else(|| anyhow!("daemon closed the connection"))?;
    anyhow::ensure!(
        frame.request_id == request_id,
        "request_id mismatch: expected {request_id}, got {}",
        frame.request_id
    );
    frame.body.ok_or_else(|| anyhow!("empty response body"))
}

fn build_exec_sh_payload(script: &str, wall_ms: u64) -> Vec<u8> {
    sbx::ExecCommandProto {
        argv: vec!["/bin/sh".into(), "-c".into(), script.into()],
        env: vec![],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: wall_ms,
    }
    .encode_to_vec()
}

async fn exec_sh(
    conn: &mut Connection,
    rid: u64,
    script: &str,
    wall: u64,
    cap: &str,
    sid: &str,
) -> anyhow::Result<sbx::ExecutionReportProto> {
    match round_trip(
        conn,
        rid,
        proto::client_frame::Body::SandboxExec(proto::SandboxExecRequest {
            sandbox_id: sid.into(),
            command_payload: build_exec_sh_payload(script, wall),
            exec_capability_id: cap.into(),
        }),
    )
    .await?
    {
        proto::server_frame::Body::SandboxExec(r) => {
            sbx::ExecutionReportProto::decode(r.report_payload.as_slice())
                .context("decode ExecutionReportProto")
        }
        proto::server_frame::Body::Error(e) => bail!("exec error: {e:?}"),
        other => bail!("unexpected exec response: {other:?}"),
    }
}

async fn connect(flags: &Flags) -> anyhow::Result<Connection> {
    #[cfg(windows)]
    {
        if flags.get("state-dir").is_none() {
            let default = proxenos_ipc::default_pipe_name();
            let name = flags
                .get("pipe")
                .map(str::to_string)
                .unwrap_or_else(|| default.to_string_lossy().to_string());
            return Connection::connect_pipe(&name)
                .await
                .map_err(|e| anyhow!("connect pipe {name}: {e}"));
        }
    }
    let state_dir = PathBuf::from(flags.require("state-dir")?);
    let discovery = state_dir.join("socket-path");
    let socket = PathBuf::from(
        std::fs::read_to_string(&discovery)
            .with_context(|| format!("read discovery file {}", discovery.display()))?
            .trim(),
    );
    Connection::connect(&socket)
        .await
        .map_err(|e| anyhow!("connect {}: {e}", socket.display()))
}

async fn run(flags: &Flags) -> anyhow::Result<()> {
    let recipe_name = flags.require("recipe")?;
    let workspace = PathBuf::from(flags.require("workspace")?);
    let harness = PathBuf::from(flags.require("harness")?);
    std::fs::create_dir_all(&workspace)?;
    std::fs::create_dir_all(&harness)?;
    let wall_ms: u64 = flags
        .get("wall-ms")
        .and_then(|v| v.parse().ok())
        .unwrap_or(300_000);
    let prompt = flags
        .get("prompt")
        .unwrap_or("Reply with exactly the single word: proxenos");
    let keep = flags.get("keep").is_some();

    let mut conn = connect(flags).await?;
    let mut id = 0u64;
    let mut next = || {
        id += 1;
        id
    };

    let opened = match round_trip(
        &mut conn,
        next(),
        proto::client_frame::Body::OpenSession(proto::OpenSessionRequest {
            client_name: "m74-flagship".into(),
            client_version: env!("CARGO_PKG_VERSION").into(),
            client_host: String::new(),
        }),
    )
    .await?
    {
        proto::server_frame::Body::OpenSession(r) => r,
        other => bail!("unexpected OpenSession response: {other:?}"),
    };
    eprintln!("m74-flagship: session {} open", opened.session_id);

    let caps = match round_trip(
        &mut conn,
        next(),
        proto::client_frame::Body::ListCapabilities(proto::ListCapabilitiesRequest {
            scope: "session".into(),
        }),
    )
    .await?
    {
        proto::server_frame::Body::ListCapabilities(r) => r.capabilities,
        other => bail!("unexpected ListCapabilities response: {other:?}"),
    };
    let recipe_cap = caps
        .iter()
        .find(|c| c.grant_kind == "recipe_manage" && !c.revoked)
        .map(|c| c.id.clone())
        .ok_or_else(|| anyhow!("session holds no live recipe_manage capability"))?;

    let recipe_id = match round_trip(
        &mut conn,
        next(),
        proto::client_frame::Body::ListRecipes(proto::ListRecipesRequest {
            capability_id: recipe_cap.clone(),
            include_disabled: false,
        }),
    )
    .await?
    {
        proto::server_frame::Body::ListRecipes(r) => r
            .recipes
            .iter()
            .find(|x| x.name == recipe_name)
            .map(|x| x.id.clone())
            .ok_or_else(|| {
                anyhow!(
                    "recipe {recipe_name:?} not found among {:?}",
                    r.recipes.iter().map(|x| &x.name).collect::<Vec<_>>()
                )
            })?,
        proto::server_frame::Body::Error(e) => bail!("list recipes failed: {e:?}"),
        other => bail!("unexpected ListRecipes response: {other:?}"),
    };
    eprintln!("m74-flagship: launching {recipe_name} ({recipe_id})");

    let launched = match round_trip(
        &mut conn,
        next(),
        proto::client_frame::Body::LaunchRecipe(proto::LaunchRecipeRequest {
            capability_id: recipe_cap,
            recipe_id,
            mounts: vec![
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleWorkspace as i32,
                    host_path: workspace.display().to_string(),
                },
                proto::RecipeLaunchMount {
                    role: recipes_proto::MountRoleProto::MountRoleHarness as i32,
                    host_path: harness.display().to_string(),
                },
            ],
        }),
    )
    .await?
    {
        proto::server_frame::Body::LaunchRecipe(r) => r,
        proto::server_frame::Body::Error(e) => {
            bail!("launch recipe failed: {} {}", e.code, e.message)
        }
        other => bail!("unexpected LaunchRecipe response: {other:?}"),
    };
    let sandbox_id = launched.sandbox_id.clone();
    anyhow::ensure!(!sandbox_id.is_empty(), "launch returned no sandbox id");
    anyhow::ensure!(
        !launched.exec_capability_id.is_empty() && !launched.lifecycle_capability_id.is_empty(),
        "launch did not pre-issue the exec + lifecycle capabilities"
    );
    eprintln!("m74-flagship: sandbox {sandbox_id} (kind {})", launched.kind);

    if !launched.setup_report_payload.is_empty() {
        let setup = sbx::ExecutionReportProto::decode(&launched.setup_report_payload[..])
            .context("decode setup ExecutionReportProto")?;
        anyhow::ensure!(
            setup.has_exit_code && setup.exit_code == 0,
            "the recipe setup command failed (exit {}): {}",
            setup.exit_code,
            String::from_utf8_lossy(&setup.stderr)
        );
        eprintln!("m74-flagship: setup command completed (exit 0)");
    }

    // The broker env, informational (the m74 variant's model override lands in
    // ANTHROPIC_MODEL — printed, not asserted; the arm's model claim is the
    // route.decided/served-variant chain evidence).
    let env_report = exec_sh(
        &mut conn,
        next(),
        "echo base=$ANTHROPIC_BASE_URL model=$ANTHROPIC_MODEL key=$ANTHROPIC_API_KEY",
        15_000,
        &launched.exec_capability_id,
        &sandbox_id,
    )
    .await?;
    eprintln!(
        "m74-flagship: broker env in-guest: {}",
        String::from_utf8_lossy(&env_report.stdout).trim()
    );

    // The flagship `claude -p` (the e2e script, verbatim shape).
    let claude_script = format!(
        "claude --debug -p '{prompt}' --output-format text \
         >/harness/claude-stdout.txt 2>/harness/claude-stderr.txt; rc=$?; \
         cat /harness/claude-stdout.txt; \
         {{ echo \"claude_exit=$rc\"; echo '--- stderr tail ---'; tail -30 /harness/claude-stderr.txt; \
           echo '--- debug tail ---'; \
           tail -40 \"$(ls -t /harness/.claude/debug/*.txt 2>/dev/null | head -1)\" 2>/dev/null; }} >&2; \
         exit $rc"
    );
    let claude = exec_sh(
        &mut conn,
        next(),
        &claude_script,
        wall_ms,
        &launched.exec_capability_id,
        &sandbox_id,
    )
    .await?;
    let reply = String::from_utf8_lossy(&claude.stdout).trim().to_string();
    eprintln!(
        "m74-flagship: claude --debug stream ---------------------------------\n{}\n\
         ----------------------------------------------------------------------",
        String::from_utf8_lossy(&claude.stderr).trim_end()
    );
    let claude_ok = claude.has_exit_code && claude.exit_code == 0 && !reply.is_empty();

    if !keep {
        let destroy = round_trip(
            &mut conn,
            next(),
            proto::client_frame::Body::SandboxDestroy(proto::SandboxDestroyRequest {
                sandbox_id: sandbox_id.clone(),
                reason: "m74-flagship done".into(),
                lifecycle_capability_id: launched.lifecycle_capability_id.clone(),
            }),
        )
        .await;
        match destroy {
            Ok(proto::server_frame::Body::SandboxDestroy(_)) => {
                eprintln!("m74-flagship: sandbox destroyed")
            }
            other => eprintln!("m74-flagship: destroy response: {other:?}"),
        }
    }
    let _ = round_trip(
        &mut conn,
        next(),
        proto::client_frame::Body::CloseSession(proto::CloseSessionRequest {}),
    )
    .await;

    anyhow::ensure!(
        claude_ok,
        "claude -p failed (exit {}, reply {reply:?})",
        claude.exit_code
    );
    // THE stdout contract: the reply, alone.
    println!("{reply}");
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flags = Flags::parse(&args)?;
    tokio::runtime::Runtime::new()?.block_on(run(&flags))
}
