// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Stage + critic commands — a dev-only experimentation surface (v1.0/8r
//! follow-on). It shells out to the in-repo `tools/offload/offload
//! stage --json`, reusing that tool's whole orchestration (fan-out,
//! style-lint, the `claude -p` reference + frontier critic), and returns
//! the structured result for the pane to render.
//!
//! No daemon authority and no new audit kind: this is a plain subprocess
//! wrapper (Principle 17 holds — it touches no `DaemonState` and opens no
//! IPC session). The daemon's only involvement is `offload`'s own HTTP
//! call to the loopback endpoint, the same dogfood path the CLI uses; the
//! one daemon-touching action (promote the chosen model to an alias) is
//! the existing audited `route_alias_set`, driven from the pane.
//!
//! Dev-only: the binary is resolved from the repo checkout (or
//! `PROXENOS_OFFLOAD_BIN`); a shipped `.app` has no `tools/offload` tree,
//! so [`offload_path`] returns an error and the pane degrades gracefully.
//! Bundling `offload` is the product seam.

use crate::types::{
    AppError, CriticRanking, CriticRequest, CriticResult, StageLintCheck, StageRequest,
    StageResponse, StageResult,
};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

/// The stage/critic progress Tauri event (payload: the next `offload` stderr
/// progress line, a plain string). The frontend listener name lives in
/// `app/src/lib/panes/CriticPane.svelte` — keep the two in lockstep.
pub const CRITIC_PROGRESS_EVENT: &str = "critic-progress";

/// The staged-response Tauri event (payload: one [`StageResponse`] the
/// moment that model finishes), so the pane fills result boxes as they
/// land. Frontend listener name lives in `CriticPane.svelte`.
pub const CRITIC_RESPONSE_EVENT: &str = "critic-response";

/// Build the `offload stage --json …` argv from the request. Pure, so
/// the omit-empty rules are unit-tested without spawning anything.
fn build_args(req: &StageRequest) -> Vec<String> {
    let mut args = vec![
        "stage".into(),
        "--json".into(),
        "--task".into(),
        req.task.clone(),
        "--input".into(),
        "-".into(),
        "--reference".into(),
        req.reference_mode.clone(),
    ];
    if !req.models.is_empty() {
        args.push("--models".into());
        args.push(req.models.join(","));
    }
    // The reference ladder is a claude-cli-only knob; for other modes the
    // CLI ignores it, so we don't even send it.
    if req.reference_mode == "claude-cli" && !req.reference_models.is_empty() {
        args.push("--reference-model".into());
        args.push(req.reference_models.join(","));
    }
    if req.critic {
        args.push("--critic".into());
        if let Some(m) = req.critic_model.as_deref().filter(|m| !m.is_empty()) {
            args.push("--critic-model".into());
            args.push(m.to_string());
        }
    }
    args
}

/// Resolve the `offload` launcher: an explicit `PROXENOS_OFFLOAD_BIN`
/// override (when it exists), else the in-repo `tools/offload/offload`
/// under `repo_root`. `None` if neither is present — the dev-only /
/// product seam. Pure, so it is tested without touching the environment.
fn resolve_offload(override_bin: Option<PathBuf>, repo_root: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = override_bin {
        if p.exists() {
            return Some(p);
        }
    }
    if let Some(root) = repo_root {
        let candidate = root.join("tools/offload/offload");
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// The `offload` binary for this build. `CARGO_MANIFEST_DIR` is
/// `app/src-tauri`; the repo root is two levels up. A bundled `.app`
/// build has neither the env override nor that source tree, so this
/// errors — the critic pane is dev-only until `offload` is bundled.
fn offload_path() -> Result<PathBuf, AppError> {
    let override_bin = std::env::var_os("PROXENOS_OFFLOAD_BIN").map(PathBuf::from);
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent);
    resolve_offload(override_bin, repo_root).ok_or_else(|| {
        AppError::local(
            "io",
            "offload tool not found — the critic pane is dev-only; set PROXENOS_OFFLOAD_BIN or run from a repo checkout",
        )
    })
}

/// Keep an error message bounded (char-safe) — show the tail, where the
/// real failure usually is.
fn tail(s: &str) -> String {
    const MAX: usize = 400;
    let s = s.trim();
    let count = s.chars().count();
    if count > MAX {
        format!("…{}", s.chars().skip(count - MAX).collect::<String>())
    } else {
        s.to_string()
    }
}

/// `tools/offload/git-context` — the canonical stage-input generator,
/// always a sibling of the `offload` launcher (same dev-only seam).
fn git_context_path() -> Result<PathBuf, AppError> {
    let sibling = offload_path()?.with_file_name("git-context");
    if sibling.exists() {
        Ok(sibling)
    } else {
        Err(AppError::local(
            "io",
            "git-context not found next to offload (dev-only stage input helper)",
        ))
    }
}

/// Fill the stage input from a git repo: run `git-context` in `dir` (the
/// staged diff + recent-commit style examples; `base` switches it to
/// `HEAD vs base` for a PR draft). `dir` empty/None → the Proxenos repo
/// (the dev default). It only reads git, runs nothing else. Returns the
/// context text for the pane's input box.
#[tauri::command]
pub async fn stage_git_context(
    dir: Option<String>,
    base: Option<String>,
) -> Result<String, AppError> {
    let bin = git_context_path()?;
    let cwd = match dir.as_deref().map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .ok_or_else(|| AppError::local("io", "no default working directory"))?,
    };
    if !cwd.is_dir() {
        return Err(AppError::local(
            "io",
            format!("not a directory: {}", cwd.display()),
        ));
    }
    let mut cmd = Command::new(&bin);
    cmd.current_dir(&cwd);
    if let Some(b) = base.as_deref().map(str::trim).filter(|b| !b.is_empty()) {
        cmd.arg(b);
    }
    let out = cmd
        .output()
        .await
        .map_err(|e| AppError::local("io", format!("run git-context: {e}")))?;
    if !out.status.success() {
        return Err(AppError::local(
            "io",
            format!(
                "git-context failed in {}: {}",
                cwd.display(),
                tail(&String::from_utf8_lossy(&out.stderr))
            ),
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Stage responses: spawn `offload stage --json …`, pipe the input on
/// stdin, stream `offload`'s stderr progress as [`CRITIC_PROGRESS_EVENT`]
/// events, collect stdout, and decode the JSON result. Per-response
/// errors are NOT failures (offload exits 0; the response carries
/// `error: true`); only a non-zero exit / unparseable output fails.
#[tauri::command]
pub async fn stage_responses(
    app: tauri::AppHandle,
    req: StageRequest,
) -> Result<StageResult, AppError> {
    let bin = offload_path()?;
    let args = build_args(&req);
    let input = req.input;

    let mut child = Command::new(&bin)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            AppError::local(
                "io",
                format!("could not run offload at {}: {e}", bin.display()),
            )
        })?;

    // Take the pipes before the concurrent drain so `child` is free for
    // `wait()`. Writing stdin while reading stdout AND stderr at once is
    // required — a full stage report overflows the OS pipe buffer, and a
    // naive write-then-read would deadlock.
    let mut stdin = child.stdin.take().expect("stdin piped");
    let stdout_pipe = child.stdout.take().expect("stdout piped");
    let stderr_pipe = child.stderr.take().expect("stderr piped");

    let write_fut = async move {
        // Closing stdin (drop at scope end) signals EOF so offload's
        // `--input -` read completes.
        let _ = stdin.write_all(input.as_bytes()).await;
        let _ = stdin.shutdown().await;
    };
    // stdout is NDJSON: a `response` line per model as it completes, then a
    // final `result` line. Emit each response as an event (the pane fills
    // boxes live); keep the result line as the return value.
    let response_app = app.clone();
    let read_stdout = async move {
        let mut lines = BufReader::new(stdout_pipe).lines();
        let mut final_result: Option<StageResult> = None;
        let mut raw = String::new();
        while let Ok(Some(line)) = lines.next_line().await {
            raw.push_str(&line);
            raw.push('\n');
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            match serde_json::from_str::<StageLine>(trimmed) {
                Ok(StageLine::Response { response }) => {
                    let _ = response_app.emit(CRITIC_RESPONSE_EVENT, StageResponse::from(response));
                }
                Ok(StageLine::Result(r)) => final_result = Some(r.into()),
                // Tolerate any stray non-NDJSON line (progress is on stderr).
                Err(_) => {}
            }
        }
        (final_result, raw)
    };
    let progress_app = app.clone();
    let read_stderr = async move {
        let mut collected = String::new();
        let mut lines = BufReader::new(stderr_pipe).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = progress_app.emit(CRITIC_PROGRESS_EVENT, &line);
            collected.push_str(&line);
            collected.push('\n');
        }
        collected
    };

    let (_, (final_result, raw_stdout), stderr) = tokio::join!(write_fut, read_stdout, read_stderr);
    let status = child
        .wait()
        .await
        .map_err(|e| AppError::local("io", format!("offload wait failed: {e}")))?;

    if !status.success() {
        let code = status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".into());
        // offload prints its own readable errors (e.g. "cannot reach
        // Proxenos … Is proxd running?") to stderr, so surface its tail.
        return Err(AppError::local(
            "io",
            format!("offload exited {code}: {}", tail(&stderr)),
        ));
    }

    final_result.ok_or_else(|| {
        AppError::local(
            "io",
            format!(
                "offload --json produced no result line (tail: {})",
                tail(&raw_stdout)
            ),
        )
    })
}

/// Phase-2 critic: rank already-generated candidates without regenerating them,
/// so the critic model/source can be swapped and re-run freely. Spawns `offload
/// critic`, feeds `{input, candidates}` on stdin, decodes the structured verdict
/// (winner + per-candidate scores; raw text retained for the parse-failure
/// fallback). Streams `offload` stderr as [`CRITIC_PROGRESS_EVENT`] events.
#[tauri::command]
pub async fn run_critic(
    app: tauri::AppHandle,
    req: CriticRequest,
) -> Result<CriticResult, AppError> {
    let bin = offload_path()?;
    let mut args = vec![
        "critic".to_string(),
        "--task".to_string(),
        req.task.clone(),
        "--critic-via".to_string(),
        req.critic_via.clone(),
    ];
    if let Some(m) = req.critic_model.as_deref().filter(|m| !m.is_empty()) {
        args.push("--critic-model".to_string());
        args.push(m.to_string());
    }
    let stdin_json = serde_json::json!({
        "input": req.input,
        "candidates": req
            .candidates
            .iter()
            .map(|c| serde_json::json!({ "label": c.label, "text": c.text }))
            .collect::<Vec<_>>(),
    })
    .to_string();

    let mut child = Command::new(&bin)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            AppError::local(
                "io",
                format!("could not run offload at {}: {e}", bin.display()),
            )
        })?;

    let mut stdin = child.stdin.take().expect("stdin piped");
    let mut stdout_pipe = child.stdout.take().expect("stdout piped");
    let stderr_pipe = child.stderr.take().expect("stderr piped");

    let write_fut = async move {
        let _ = stdin.write_all(stdin_json.as_bytes()).await;
        let _ = stdin.shutdown().await;
    };
    let read_stdout = async move {
        let mut out = String::new();
        let _ = stdout_pipe.read_to_string(&mut out).await;
        out
    };
    let progress_app = app.clone();
    let read_stderr = async move {
        let mut collected = String::new();
        let mut lines = BufReader::new(stderr_pipe).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let _ = progress_app.emit(CRITIC_PROGRESS_EVENT, &line);
            collected.push_str(&line);
            collected.push('\n');
        }
        collected
    };

    let (_, stdout, stderr) = tokio::join!(write_fut, read_stdout, read_stderr);
    let status = child
        .wait()
        .await
        .map_err(|e| AppError::local("io", format!("offload wait failed: {e}")))?;
    if !status.success() {
        let code = status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".into());
        return Err(AppError::local(
            "io",
            format!("offload critic exited {code}: {}", tail(&stderr)),
        ));
    }
    let raw: RawCritic = serde_json::from_str(stdout.trim()).map_err(|e| {
        AppError::local(
            "io",
            format!(
                "offload critic produced unparseable output: {e} (tail: {})",
                tail(&stdout)
            ),
        )
    })?;
    Ok(raw.into())
}

// --- camelCase decode mirror -------------------------------------------------
// offload emits camelCase JSON; the public DTOs are snake_case (the ts-rs
// idiom). Decode into these private shapes, then convert — the wire casing
// never leaks into the TS surface. Unknown fields (e.g. `schema`) are
// ignored by default.

/// One NDJSON line from `offload stage --json`: a `response` as it
/// completes, or the final canonical `result`.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum StageLine {
    Response { response: RawResponse },
    Result(RawStage),
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawStage {
    task: String,
    lint_commit: bool,
    models: Vec<String>,
    reference: RawReference,
    responses: Vec<RawResponse>,
    critic: Option<RawCritic>,
}

#[derive(Deserialize)]
struct RawReference {
    mode: String,
    models: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawResponse {
    label: String,
    kind: String,
    resolved_model: Option<String>,
    text: String,
    latency_ms: Option<u64>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    truncated: bool,
    error: bool,
    lint: Option<Vec<RawLint>>,
}

#[derive(Deserialize)]
struct RawLint {
    name: String,
    ok: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCritic {
    model: Option<String>,
    resolved_model: Option<String>,
    // winner + rankings are present on the `critic` command's output and absent
    // on the `stage --json` markdown-critic path — default both.
    #[serde(default)]
    winner: Option<String>,
    #[serde(default)]
    rankings: Vec<RawRanking>,
    text: String,
    error: bool,
}

#[derive(Deserialize)]
struct RawRanking {
    model: String,
    #[serde(default)]
    score: f64,
    #[serde(default)]
    rationale: String,
}

impl From<RawStage> for StageResult {
    fn from(r: RawStage) -> Self {
        StageResult {
            task: r.task,
            lint_commit: r.lint_commit,
            models: r.models,
            reference_mode: r.reference.mode,
            reference_models: r.reference.models,
            responses: r.responses.into_iter().map(Into::into).collect(),
            critic: r.critic.map(Into::into),
        }
    }
}

impl From<RawResponse> for StageResponse {
    fn from(c: RawResponse) -> Self {
        StageResponse {
            label: c.label,
            kind: c.kind,
            resolved_model: c.resolved_model,
            text: c.text,
            latency_ms: c.latency_ms,
            input_tokens: c.input_tokens,
            output_tokens: c.output_tokens,
            truncated: c.truncated,
            error: c.error,
            lint: c.lint.map(|v| v.into_iter().map(Into::into).collect()),
        }
    }
}

impl From<RawLint> for StageLintCheck {
    fn from(l: RawLint) -> Self {
        StageLintCheck {
            name: l.name,
            ok: l.ok,
        }
    }
}

impl From<RawCritic> for CriticResult {
    fn from(c: RawCritic) -> Self {
        CriticResult {
            model: c.model,
            resolved_model: c.resolved_model,
            winner: c.winner,
            rankings: c.rankings.into_iter().map(Into::into).collect(),
            text: c.text,
            error: c.error,
        }
    }
}

impl From<RawRanking> for CriticRanking {
    fn from(r: RawRanking) -> Self {
        CriticRanking {
            model: r.model,
            score: r.score,
            rationale: r.rationale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> StageRequest {
        StageRequest {
            task: "draft-commit".into(),
            models: vec![],
            reference_mode: "none".into(),
            reference_models: vec![],
            critic: false,
            critic_model: None,
            input: "a diff".into(),
        }
    }

    #[test]
    fn args_always_carry_json_task_input_and_reference() {
        let a = build_args(&req());
        assert!(a.windows(2).any(|w| w == ["--task", "draft-commit"]));
        assert!(a.contains(&"--json".to_string()));
        assert!(a.windows(2).any(|w| w == ["--input", "-"]));
        assert!(a.windows(2).any(|w| w == ["--reference", "none"]));
    }

    #[test]
    fn args_omit_empty_models_and_critic() {
        let a = build_args(&req());
        assert!(!a.contains(&"--models".to_string()));
        assert!(!a.contains(&"--critic".to_string()));
        assert!(!a.contains(&"--critic-model".to_string()));
        assert!(!a.contains(&"--reference-model".to_string()));
    }

    #[test]
    fn args_include_models_ladder_and_critic_when_set() {
        let r = StageRequest {
            models: vec!["a".into(), "b".into()],
            reference_mode: "claude-cli".into(),
            reference_models: vec!["opus".into(), "haiku".into()],
            critic: true,
            critic_model: Some("opus".into()),
            ..req()
        };
        let a = build_args(&r);
        assert!(a.windows(2).any(|w| w == ["--models", "a,b"]));
        assert!(
            a.windows(2)
                .any(|w| w == ["--reference-model", "opus,haiku"])
        );
        assert!(a.windows(2).any(|w| w == ["--critic-model", "opus"]));
        assert!(a.contains(&"--critic".to_string()));
    }

    #[test]
    fn ladder_dropped_for_non_claude_reference() {
        let r = StageRequest {
            reference_mode: "proxenos/frontier".into(),
            reference_models: vec!["opus".into()],
            ..req()
        };
        let a = build_args(&r);
        assert!(!a.contains(&"--reference-model".to_string()));
    }

    #[test]
    fn decodes_a_full_payload() {
        let json = r#"{
            "schema": 1,
            "task": "draft-commit",
            "lintCommit": true,
            "models": ["Qwen3.5-9B-OptiQ-4bit"],
            "reference": { "mode": "claude-cli", "models": ["haiku"] },
            "responses": [
                { "label": "Qwen3.5-9B-OptiQ-4bit", "kind": "local",
                  "resolvedModel": "Qwen3.5-9B-OptiQ-4bit", "text": "feat: x",
                  "latencyMs": 4253, "inputTokens": 596, "outputTokens": 74,
                  "truncated": false, "error": false,
                  "lint": [{ "name": "conventional prefix", "ok": true }] },
                { "label": "claude (subscription · haiku)", "kind": "reference",
                  "resolvedModel": null, "text": "feat: y", "latencyMs": 17798,
                  "inputTokens": null, "outputTokens": null, "truncated": false,
                  "error": false, "lint": [{ "name": "conventional prefix", "ok": true }] }
            ],
            "critic": { "model": "haiku", "text": "Winner: claude", "error": false }
        }"#;
        let r: StageResult = serde_json::from_str::<RawStage>(json).unwrap().into();
        assert_eq!(r.task, "draft-commit");
        assert!(r.lint_commit);
        assert_eq!(r.reference_mode, "claude-cli");
        assert_eq!(r.reference_models, vec!["haiku".to_string()]);
        assert_eq!(r.responses.len(), 2);
        let local = &r.responses[0];
        assert_eq!(local.kind, "local");
        assert_eq!(
            local.resolved_model.as_deref(),
            Some("Qwen3.5-9B-OptiQ-4bit")
        );
        assert_eq!(local.latency_ms, Some(4253));
        assert_eq!(local.input_tokens, Some(596));
        assert_eq!(local.lint.as_ref().unwrap()[0].name, "conventional prefix");
        let reference = &r.responses[1];
        assert_eq!(reference.kind, "reference");
        assert_eq!(reference.resolved_model, None);
        assert_eq!(reference.input_tokens, None);
        let critic = r.critic.unwrap();
        assert_eq!(critic.model.as_deref(), Some("haiku"));
        assert!(critic.text.contains("Winner"));
    }

    #[test]
    fn decodes_a_minimal_payload() {
        let json = r#"{
            "schema": 1, "task": "summarize", "lintCommit": false,
            "models": ["m"], "reference": { "mode": "none", "models": [] },
            "responses": [
                { "label": "m", "kind": "local", "resolvedModel": "m", "text": "ok",
                  "latencyMs": 10, "inputTokens": null, "outputTokens": null,
                  "truncated": false, "error": false, "lint": null }
            ],
            "critic": null
        }"#;
        let r: StageResult = serde_json::from_str::<RawStage>(json).unwrap().into();
        assert!(!r.lint_commit);
        assert!(r.critic.is_none());
        assert!(r.responses[0].lint.is_none());
        assert!(r.reference_models.is_empty());
    }

    #[test]
    fn resolve_prefers_existing_env_override() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("offload");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        // override exists → used even when a repo root is also given
        let got = resolve_offload(Some(bin.clone()), Some(dir.path()));
        assert_eq!(got, Some(bin));
    }

    #[test]
    fn resolve_falls_back_to_repo_tree() {
        let dir = tempfile::tempdir().unwrap();
        let offload = dir.path().join("tools/offload");
        std::fs::create_dir_all(&offload).unwrap();
        let bin = offload.join("offload");
        std::fs::write(&bin, "#!/bin/sh\n").unwrap();
        // a non-existent override is skipped; the repo tree wins
        let got = resolve_offload(Some(dir.path().join("nope")), Some(dir.path()));
        assert_eq!(got, Some(bin));
    }

    #[test]
    fn resolve_none_when_nothing_present() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(resolve_offload(None, Some(dir.path())), None);
    }

    #[test]
    fn decodes_ndjson_response_then_result_lines() {
        let resp = r#"{"type":"response","response":{"label":"claude (subscription · opus)",
            "kind":"reference","resolvedModel":"claude-opus-4-8-x","text":"feat: y",
            "latencyMs":900,"inputTokens":null,"outputTokens":null,"truncated":false,
            "error":false,"lint":null}}"#;
        match serde_json::from_str::<StageLine>(resp).unwrap() {
            StageLine::Response { response } => {
                let c = StageResponse::from(response);
                assert_eq!(c.kind, "reference");
                assert_eq!(c.resolved_model.as_deref(), Some("claude-opus-4-8-x"));
            }
            StageLine::Result(_) => panic!("expected a response line"),
        }

        let res = r#"{"type":"result","schema":1,"task":"draft-commit","lintCommit":true,
            "models":["m"],"reference":{"mode":"none","models":[]},"responses":[],
            "critic":{"model":"opus","resolvedModel":"claude-opus-4-8-x","text":"Winner: m",
            "error":false}}"#;
        match serde_json::from_str::<StageLine>(res).unwrap() {
            StageLine::Result(r) => {
                let out = StageResult::from(r);
                assert_eq!(out.task, "draft-commit");
                let critic = out.critic.unwrap();
                assert_eq!(critic.model.as_deref(), Some("opus"));
                assert_eq!(critic.resolved_model.as_deref(), Some("claude-opus-4-8-x"));
            }
            StageLine::Response { .. } => panic!("expected a result line"),
        }
    }
}
