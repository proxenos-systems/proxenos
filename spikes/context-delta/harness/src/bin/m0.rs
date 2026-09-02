// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! M0 — the first-hour verifies (PRD build order, milestone 0).
//!
//! 1. LM Studio per-request stats: nothing in the repo captures the native
//!    chat endpoint's stats shape (`phase-9-lmstudio-design-notes.md:59` —
//!    recorded upstream, never captured), so verify against a LIVE instance,
//!    never from memory. Records the endpoint layout actually served and the
//!    observed stats fields; writes a committed fixture when
//!    `PROXENOS_SPIKE_WRITE_FIXTURES=1`.
//! 2. The JCS seam: `serde_jcs` behaves per RFC 8785 on the known hazards
//!    (ES6 number formatting, key ordering, unescaped UTF-8).
//! 3. The iroh 1.x `PathSelector` surface — an offline docs.rs verify
//!    (recorded as such; the iroh dep itself is deferred to milestone 3, so
//!    this is a documentation check, not a compile check — honest labelling).
//!
//! Usage: `cargo run --bin m0` (env: `PROXENOS_SPIKE_LMSTUDIO` overrides the
//! backend origin, default `http://127.0.0.1:1234`).

use anyhow::{Context, Result};
use context_delta_harness::results::Results;
use serde_json::{Value, json};

#[tokio::main]
async fn main() -> Result<()> {
    let mut r = Results::new("M0");
    let base = std::env::var("PROXENOS_SPIKE_LMSTUDIO")
        .unwrap_or_else(|_| "http://127.0.0.1:1234".to_string());
    let http = reqwest::Client::new();

    // --- Verify 3 (offline, recorded first so a dead backend can't hide it) ---
    r.record(
        "iroh_path_selector_surface",
        "docs.rs 2026-07-13: iroh 1.0.2 `Endpoint::builder().path_selector(Arc<dyn PathSelector>)` \
         behind `unstable-custom-transports`; unstable, no semver guarantee",
    );
    r.note(
        "PathSelector verify is docs-level only at M0 (the iroh dep enters at milestone 3, \
         where a compile check pins it); the discharging relay-force mechanism remains the \
         dual-stack UDP firewall block (M1.1 lesson).",
    );

    // --- Verify 2: the JCS seam on the RFC 8785 hazards ---
    let jcs_input = json!({
        "b": 1.0e30_f64,
        "a": [0.1_f64, "é", 10.0_f64],
        "0": null,
        "t": true
    });
    let jcs = proxenos_context_canon::encode_jcs(&jcs_input)
        .map(|v| String::from_utf8_lossy(&v).into_owned())
        .unwrap_or_else(|e| format!("ERROR: {e}"));
    r.assert(
        "jcs_rfc8785_smoke",
        "{\"0\":null,\"a\":[0.1,\"é\",10],\"b\":1e+30,\"t\":true}",
        jcs.as_str(),
    );

    // --- Verify 1: LM Studio native API, live ---
    let models: Value = http
        .get(format!("{base}/api/v1/models"))
        .send()
        .await
        .context("GET /api/v1/models")?
        .json()
        .await
        .context("parse /api/v1/models")?;
    let model_list = models
        .get("models")
        .or_else(|| models.get("data"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    r.assert_true("native_models_reachable", !model_list.is_empty());
    let model_key = model_list
        .iter()
        .find(|m| m.get("type").and_then(Value::as_str) == Some("llm"))
        .and_then(|m| m.get("key").and_then(Value::as_str))
        .unwrap_or("qwen/qwen3.6-35b-a3b")
        .to_string();
    r.record("probe_model", model_key.clone());

    let chat_body = json!({
        "model": model_key,
        "messages": [{"role": "user", "content": "Reply with exactly the word: proxenos"}],
        "max_tokens": 40,
        "stream": false
    });

    // The native chat endpoint layout moved v0->v1 for /models (LM Studio
    // 0.4.0) but chat may still be v0-only — record what THIS instance serves.
    let mut native_chat: Option<(String, Value)> = None;
    for path in ["/api/v1/chat/completions", "/api/v0/chat/completions"] {
        let resp = http
            .post(format!("{base}{path}"))
            .json(&chat_body)
            .send()
            .await
            .with_context(|| format!("POST {path}"))?;
        let body: Value = resp.json().await.with_context(|| format!("parse {path}"))?;
        let served = body.get("error").is_none() && body.get("stats").is_some();
        r.record(format!("native_chat_{path}").as_str(), served);
        if served && native_chat.is_none() {
            native_chat = Some((path.to_string(), body));
        }
    }
    let (native_path, native_body) =
        native_chat.context("no native chat endpoint served a stats object")?;
    r.record("native_chat_endpoint", native_path);

    // The H6 carrier fields, asserted present with the right JSON types.
    let stats = native_body.get("stats").cloned().unwrap_or(Value::Null);
    r.assert_true(
        "stats_tokens_per_second_is_number",
        stats.get("tokens_per_second").map(Value::is_number) == Some(true),
    );
    r.assert_true(
        "stats_time_to_first_token_is_number",
        stats.get("time_to_first_token").map(Value::is_number) == Some(true),
    );
    r.assert_true(
        "stats_generation_time_is_number",
        stats.get("generation_time").map(Value::is_number) == Some(true),
    );
    r.assert_true(
        "stats_stop_reason_is_string",
        stats.get("stop_reason").map(Value::is_string) == Some(true),
    );
    r.record("stats_observed", stats.clone());
    if let Some(mi) = native_body.get("model_info") {
        r.record("model_info_observed", mi.clone());
    }
    if let Some(rt) = native_body.get("runtime") {
        r.record("runtime_observed", rt.clone());
    }

    // The OpenAI-compat surface is what the corpus clients speak through the
    // tap — verify it too, and record whether reasoning leaks into the
    // message shape (canon must EXCLUDE reasoning from the transcript form:
    // clients don't echo it).
    let compat: Value = http
        .post(format!("{base}/v1/chat/completions"))
        .json(&chat_body)
        .send()
        .await
        .context("POST /v1/chat/completions")?
        .json()
        .await
        .context("parse /v1/chat/completions")?;
    let msg = compat
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(Value::Null);
    r.assert_true("openai_compat_chat_reachable", msg.is_object());
    r.record(
        "openai_compat_message_fields",
        msg.as_object()
            .map(|o| o.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default(),
    );

    if std::env::var("PROXENOS_SPIKE_WRITE_FIXTURES").as_deref() == Ok("1") {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("lmstudio-native-chat.json"),
            serde_json::to_string_pretty(&native_body)?,
        )?;
        std::fs::write(
            dir.join("lmstudio-openai-compat-chat.json"),
            serde_json::to_string_pretty(&compat)?,
        )?;
        r.note("fixtures written: lmstudio-native-chat.json, lmstudio-openai-compat-chat.json");
    }

    let ok = r.finish();
    std::process::exit(if ok { 0 } else { 1 });
}
