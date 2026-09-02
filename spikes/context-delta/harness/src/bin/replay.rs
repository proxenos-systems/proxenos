// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! replay — the scripted-conversation driver + fault injector (milestones
//! 3–4; `analyze` is the corpus-analysis half of the PRD's replay bin).
//!
//! Spawns node + initiator as child processes (kill_on_drop — the m15
//! precedent), drives the initiator's loopback listener as a DISCIPLINED
//! echoing client with synthetic conversations only, injects faults via the
//! debug endpoints / process kills, then reads the turn evidence back and
//! computes the milestone criteria at runtime (`results/M3.jsonl` /
//! `results/M4.jsonl`, the RunRecord discipline).
//!
//! Sessions are content-derived (hex prefix of the first message's hash),
//! so each leg gets a unique per-run system message and the evaluator
//! correlates its own turns even in an append-only turns file. Legs run
//! SEQUENTIALLY — the recorded M3 limitation (no session ids ⇒ no
//! per-conversation serialization in the initiator).
//!
//! Usage:
//!   cargo run --bin replay -- m3 [--mock] [--backend http://127.0.0.1:1234]
//!     [--model google/gemma-4-e2b] [--verify-every 3] [--turns 50]
//!     [--zstd on|off]
//!   cargo run --bin replay -- m4 [--trials 20] [--live [--backend url]]
//!
//! m4 runs the fault matrix (G3) + the eviction-cap trial (G4): the PRD's
//! six scenarios plus a node-restart bonus, ≥20 trials each, against the
//! deterministic mock backend under verify-every-1 (the most aggressive
//! oracle cadence). `--live` runs ONE trial per scenario against the real
//! backend instead, recorded to separate live evidence files (never mixed
//! with mock runs).

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use context_delta_harness::evidence::{
    BackendInfo, Evidence, FaultRecord, HeaderRecord, QuinnWindows, TurnRecord, to_line,
};
use context_delta_harness::now_rfc3339;
use context_delta_harness::results::Results;
use context_delta_harness::mesh;
use context_delta_harness::sse::{assemble_sse, response_message};
use proxenos_context_canon::{canonicalize_messages, hex};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

const INITIATOR_LISTEN: &str = "127.0.0.1:8950";
const NODE_DEBUG: &str = "127.0.0.1:8951";

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

fn bin_path(name: &str) -> PathBuf {
    std::env::current_exe()
        .expect("current_exe")
        .parent()
        .expect("bin dir")
        .join(name)
}

fn fixtures_dir() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mesh-fixtures")
}

// Turn evidence goes beside the RunRecords — results_dir() honors
// PROXENOS_SPIKE_RESULTS, so scratch runs never touch recorded evidence.
use context_delta_harness::results::results_dir;

/// A child process that dies with the driver and pumps its output with a
/// prefix (the m15 Daemon::spawn shape).
struct Child {
    inner: tokio::process::Child,
}

impl Child {
    fn spawn(prefix: &'static str, bin: &PathBuf, args: &[String]) -> anyhow::Result<Self> {
        let mut inner = tokio::process::Command::new(bin)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let out = inner.stdout.take().expect("stdout");
        let err = inner.stderr.take().expect("stderr");
        tokio::spawn(async move {
            let mut lines = BufReader::new(out).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                eprintln!("[{prefix}] {l}");
            }
        });
        tokio::spawn(async move {
            let mut lines = BufReader::new(err).lines();
            while let Ok(Some(l)) = lines.next_line().await {
                eprintln!("[{prefix}] {l}");
            }
        });
        Ok(Self { inner })
    }

    async fn kill(&mut self) {
        let _ = self.inner.kill().await;
    }
}

/// Deterministic mock OpenAI-compatible backend: the response content is a
/// pure function of the request-body hash, so fault-matrix divergence
/// checks mean something. `"stream": true` requests get a THREE-chunk SSE
/// body (10 ms apart, so each rides its own transport chunk) — required
/// for a genuine MID-stream fault: a reset before the first byte is
/// transparently retried by the initiator's ladder (the before-first-byte
/// failover window), so only a multi-chunk stream can be truncated
/// client-visibly.
async fn spawn_mock_backend() -> anyhow::Result<String> {
    async fn chat(body: axum::body::Bytes) -> axum::response::Response {
        use axum::response::IntoResponse;
        use futures_util::StreamExt as _;
        let h = hex(blake3::hash(&body).as_bytes());
        let content = format!("mock-{}", &h[..12]);
        let streaming = serde_json::from_slice::<Value>(&body)
            .ok()
            .and_then(|v| v.get("stream").and_then(Value::as_bool))
            .unwrap_or(false);
        if !streaming {
            return axum::Json(json!({
                "id": "mock",
                "object": "chat.completion",
                "choices": [{
                    "index": 0,
                    "message": {"role": "assistant", "content": content},
                    "finish_reason": "stop"
                }],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
            }))
            .into_response();
        }
        let (a, b) = content.split_at(content.len() / 2);
        let events = vec![
            json!({"choices": [{"index": 0, "delta": {"role": "assistant", "content": a}}]}),
            json!({"choices": [{"index": 0, "delta": {"content": b}}]}),
            json!({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}),
        ];
        let stream = futures_util::stream::iter(events.into_iter().map(|e| Ok::<_, std::io::Error>(
            axum::body::Bytes::from(format!("data: {e}\n\n")),
        )))
        .chain(futures_util::stream::once(async {
            Ok(axum::body::Bytes::from("data: [DONE]\n\n"))
        }))
        .then(|item| async {
            tokio::time::sleep(Duration::from_millis(10)).await;
            item
        });
        axum::response::Response::builder()
            .header("content-type", "text/event-stream")
            .body(axum::body::Body::from_stream(stream))
            .expect("mock sse response")
    }
    let app = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(chat),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(format!("http://{addr}"))
}

struct Fleet {
    /// `None` in remote-node mode (milestone 5: the node runs on the other
    /// host; this driver spawns only the initiator).
    node: Option<Child>,
    initiator: Child,
    http: reqwest::Client,
    model: String,
    stream: bool,
    // Respawn configuration (the restart fault scenarios).
    node_args: Vec<String>,
    initiator_args: Vec<String>,
}

impl Fleet {
    /// Provision (if needed) + spawn node & initiator + wait ready.
    async fn up(
        backend: &str,
        model: &str,
        stream: bool,
        verify_every: u64,
        zstd: &str,
        extra_initiator_args: &[String],
        extra_node_args: &[String],
    ) -> anyhow::Result<Self> {
        let fixtures = fixtures_dir();
        if !fixtures.join("node.secret").exists() {
            eprintln!("replay: provisioning spike fixtures…");
            let st = tokio::process::Command::new(bin_path("provision"))
                .status()
                .await?;
            anyhow::ensure!(st.success(), "provision failed");
        }

        let mut node_args: Vec<String> = vec![
            "--backend".into(),
            backend.into(),
            "--debug-listen".into(),
            NODE_DEBUG.into(),
        ];
        node_args.extend_from_slice(extra_node_args);

        let mut initiator_args: Vec<String> = vec![
            "--listen".into(),
            INITIATOR_LISTEN.into(),
            "--verify-every".into(),
            verify_every.to_string(),
            "--zstd".into(),
            zstd.into(),
        ];
        // The initiator's flag parser is first-wins: the default label must
        // not shadow a caller-supplied one (found by the h6 leg).
        if !extra_initiator_args.iter().any(|a| a == "--client-label") {
            initiator_args.push("--client-label".into());
            initiator_args.push("replay".into());
        }
        initiator_args.extend_from_slice(extra_initiator_args);

        let node = Self::spawn_node(&node_args).await?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .build()?;
        let initiator = Self::spawn_initiator(&initiator_args, &http).await?;

        Ok(Self {
            node: Some(node),
            initiator,
            http,
            model: model.to_string(),
            stream,
            node_args,
            initiator_args,
        })
    }

    /// Remote-node mode (milestone 5): the node runs on the serving host;
    /// this driver spawns only the initiator (which reads the synced node
    /// addr file / dials the relay per its flags).
    async fn up_remote_node(
        model: &str,
        stream: bool,
        initiator_args: Vec<String>,
    ) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(600))
            .build()?;
        let initiator = Self::spawn_initiator(&initiator_args, &http).await?;
        Ok(Self {
            node: None,
            initiator,
            http,
            model: model.to_string(),
            stream,
            node_args: Vec::new(),
            initiator_args,
        })
    }

    /// Spawn the node and wait for its addr file (deleted first — the
    /// port-0 bind changes every start; stale addrs must not linger).
    async fn spawn_node(node_args: &[String]) -> anyhow::Result<Child> {
        let addr_file = fixtures_dir().join("node.addr");
        let _ = std::fs::remove_file(&addr_file);
        let node = Child::spawn("node", &bin_path("node"), node_args)?;
        for _ in 0..100 {
            if addr_file.exists() {
                return Ok(node);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        anyhow::bail!("node never wrote its addr file");
    }

    async fn spawn_initiator(
        initiator_args: &[String],
        http: &reqwest::Client,
    ) -> anyhow::Result<Child> {
        let initiator = Child::spawn("init", &bin_path("initiator"), initiator_args)?;
        for _ in 0..100 {
            if http
                .get(format!("http://{INITIATOR_LISTEN}/spike/status"))
                .send()
                .await
                .is_ok()
            {
                return Ok(initiator);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        anyhow::bail!("initiator never answered /spike/status");
    }

    /// Kill + respawn the node (fresh RAM stores, NEW port, SAME identity
    /// from `.secret`) — the node-restart fault.
    async fn restart_node(&mut self) -> anyhow::Result<()> {
        let node = self.node.as_mut().ok_or_else(|| {
            anyhow::anyhow!("restart_node in remote-node mode (the node is not ours to kill)")
        })?;
        node.kill().await;
        self.node = Some(Self::spawn_node(&self.node_args).await?);
        Ok(())
    }

    /// Kill + respawn the initiator, optionally with extra flags (the
    /// initiator-restart fault and the G4 eviction-cap leg). The acked
    /// index dies with the process — the droppable-cache law's
    /// process-level test.
    async fn restart_initiator_with(&mut self, extra: &[String]) -> anyhow::Result<()> {
        self.initiator.kill().await;
        // PREPEND: the initiator's flag parser is first-wins, so extras
        // must come first to override a flag already in the base args.
        let mut args = extra.to_vec();
        args.extend_from_slice(&self.initiator_args);
        self.initiator = Self::spawn_initiator(&args, &self.http).await?;
        Ok(())
    }

    /// One turn: POST the transcript, return the assistant's wire message
    /// (the disciplined echo source). `Err` = client-visible failure.
    async fn turn(&self, messages: &[Value]) -> anyhow::Result<Value> {
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "max_tokens": 200,
            "reasoning": "off",
            "stream": self.stream,
        });
        if !self.stream {
            body.as_object_mut().unwrap().remove("stream");
        }
        let resp = self
            .http
            .post(format!("http://{INITIATOR_LISTEN}/v1/chat/completions"))
            .json(&body)
            .send()
            .await?;
        let status = resp.status();
        anyhow::ensure!(status.is_success(), "turn failed: HTTP {status}");
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let bytes = resp.bytes().await?;
        let assembled = if ct.starts_with("text/event-stream") {
            assemble_sse(&bytes)
        } else {
            serde_json::from_slice::<Value>(&bytes)
                .map(|v| json!({"stream": false, "body": v}))
                .map_err(|e| anyhow::anyhow!("non-JSON response: {e}"))?
        };
        let msg = response_message(&assembled)
            .ok_or_else(|| anyhow::anyhow!("no assistant message in response"))?;
        Ok(msg)
    }

    /// The disciplined echo: exactly the content the client received.
    fn echo(msg: &Value) -> Value {
        json!({
            "role": "assistant",
            "content": msg.get("content").cloned().unwrap_or(Value::String(String::new())),
        })
    }

    async fn node_debug(&self, path: &str) -> anyhow::Result<String> {
        Ok(self
            .http
            .post(format!("http://{NODE_DEBUG}{path}"))
            .send()
            .await?
            .text()
            .await?)
    }

    async fn down(mut self) {
        self.initiator.kill().await;
        if let Some(mut node) = self.node.take() {
            node.kill().await;
        }
    }
}

/// The session label the initiator will derive for a transcript starting
/// with this wire message (hex prefix of the canonical first-message hash).
fn session_of(first_msg: &Value) -> String {
    let (msgs, _) = canonicalize_messages(std::slice::from_ref(first_msg)).expect("canon");
    hex(&msgs[0].hash().expect("hash"))[..8].to_string()
}

/// Read the turn records for one session out of the (append-only) turns
/// file, in emission order.
fn turns_for(turns_path: &PathBuf, session: &str) -> Vec<TurnRecord> {
    let Ok(text) = std::fs::read_to_string(turns_path) else {
        return Vec::new();
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<Evidence>(l).ok())
        .filter_map(|e| match e {
            Evidence::Turn(t) if t.session == session => Some(t),
            _ => None,
        })
        .collect()
}

fn png_data_url() -> String {
    use base64::Engine;
    let png = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/synthetic.png"),
    )
    .expect("scripts/synthetic.png (committed)");
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("m3") => m3(&args).await,
        Some("m4") => m4(&args).await,
        Some("m5") => m5(&args).await,
        Some("m5-eval") => m5_eval(&args).await,
        other => {
            eprintln!(
                "usage: replay m3|m4|m5|m5-eval …\n\
                 m5: one measurement series arm per invocation (remote node) —\n\
                   --series paired-32k|paired-100k|attachment|zstd|direct-32k|h6\n\
                   --arm baseline|delta [--zstd on] [--turns 10]\n\
                   [--node-addr-file p] [--relay-url u] [--path-label relay|direct]\n\
                   [--link-profile \"<tc line>\"] [--direct-block udp-firewall]\n\
                   [--attachment <png>] [--backend url (h6 local mode)]\n\
                 m5-eval: compute G2/G5/G6 from results/M5-turns.jsonl [--link-rate-bps 2000000]"
            );
            anyhow::bail!("unknown subcommand {other:?}");
        }
    }
}

// ---------------------------------------------------------------------------
// Milestone 3 — local direct-path correctness through the LIVE protocol.
// ---------------------------------------------------------------------------

async fn m3(args: &[String]) -> anyhow::Result<()> {
    let mock = has(args, "--mock");
    let backend = if mock {
        spawn_mock_backend().await?
    } else {
        flag(args, "--backend").unwrap_or_else(|| "http://127.0.0.1:1234".into())
    };
    let model = flag(args, "--model").unwrap_or_else(|| "google/gemma-4-e2b".into());
    let verify_every = flag(args, "--verify-every")
        .map(|v| v.parse().expect("--verify-every"))
        .unwrap_or(3u64);
    let long_turns: usize = flag(args, "--turns")
        .map(|v| v.parse().expect("--turns"))
        .unwrap_or(50);
    let zstd = flag(args, "--zstd").unwrap_or_else(|| "off".into());
    let backend_kind = if mock { "mock" } else { "lmstudio" };

    let run_id = format!(
        "{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
        std::process::id()
    );
    let turns_path = results_dir().join("M3-turns.jsonl");

    let fleet = Fleet::up(
        &backend,
        &model,
        !mock, // live = SSE streaming; mock = buffered JSON
        verify_every,
        &zstd,
        &[
            "--turns-out".into(),
            turns_path.to_string_lossy().into_owned(),
            "--backend-kind".into(),
            backend_kind.into(),
            "--backend-version".into(),
            flag(args, "--backend-version").unwrap_or_else(|| "unknown".into()),
        ],
        &[],
    )
    .await?;

    eprintln!(
        "replay m3: backend {backend} ({backend_kind}), model {model}, verify-every \
         {verify_every}, {long_turns}-turn long leg, run {run_id}"
    );

    let mut results = Results::new("M3");
    results.note(&format!(
        "run {run_id}: backend {backend_kind}, verify_every {verify_every}, zstd {zstd}, \
         local direct path (relay = M5)"
    ));

    // --- Leg 1: long-text, the G1-window shape, through the live protocol.
    let sys1 = json!({"role": "system",
        "content": format!("spike-m3 long-text leg run {run_id}. Answer in one short sentence.")});
    let session1 = session_of(&sys1);
    let mut transcript = vec![sys1];
    let mut leg1_client_fail = 0u64;
    for i in 0..long_turns {
        transcript.push(json!({"role": "user",
            "content": format!("Say one short sentence mentioning 'basalt' and the number {i}.")}));
        match fleet.turn(&transcript).await {
            Ok(msg) => transcript.push(Fleet::echo(&msg)),
            Err(e) => {
                eprintln!("replay m3: long-text turn {i} FAILED: {e}");
                leg1_client_fail += 1;
                transcript.pop();
            }
        }
    }

    // --- Leg 2: regenerate = EXACT replay of the previous request.
    let sys2 = json!({"role": "system",
        "content": format!("spike-m3 regenerate leg run {run_id}. Answer briefly.")});
    let session2 = session_of(&sys2);
    let mut t2 = vec![sys2];
    for i in 0..3 {
        t2.push(json!({"role": "user", "content": format!("Name a mineral, attempt {i}.")}));
        let msg = fleet.turn(&t2).await?;
        t2.push(Fleet::echo(&msg));
    }
    t2.pop(); // drop the last assistant echo → the transcript of the last REQUEST
    let regen_msg = fleet.turn(&t2).await?; // exact replay
    let _ = regen_msg;

    // --- Leg 3: edited history = truncate + replay from an earlier point.
    let sys3 = json!({"role": "system",
        "content": format!("spike-m3 edited-history leg run {run_id}. Answer briefly.")});
    let session3 = session_of(&sys3);
    let mut t3 = vec![sys3];
    for i in 0..4 {
        t3.push(json!({"role": "user", "content": format!("Fact number {i}, please.")}));
        let msg = fleet.turn(&t3).await?;
        t3.push(Fleet::echo(&msg));
    }
    // Edit user turn 2 (transcript index 3 = sys,u0,a0,u1 → index 3 is u1):
    // keep [sys, u0, a0] and replay with an EDITED next user message — the
    // anchor is the intermediate head over 3 messages (prefix_msgs == 3).
    let mut t3b: Vec<Value> = t3[..3].to_vec();
    t3b.push(json!({"role": "user", "content": "EDITED: fact number one, but different."}));
    let msg = fleet.turn(&t3b).await?;
    let _ = msg;

    // --- Leg 4: multimodal — repeat attachment collapses to a ref.
    let sys4 = json!({"role": "system",
        "content": format!("spike-m3 multimodal leg run {run_id}. Answer briefly.")});
    let session4 = session_of(&sys4);
    let data_url = png_data_url();
    let mut t4 = vec![sys4];
    t4.push(json!({"role": "user", "content": [
        {"type": "text", "text": "Describe this image in one short sentence."},
        {"type": "image_url", "image_url": {"url": data_url}}
    ]}));
    let msg = fleet.turn(&t4).await?;
    t4.push(Fleet::echo(&msg));
    t4.push(json!({"role": "user", "content": "Thanks. Say 'ok'."}));
    let msg = fleet.turn(&t4).await?;
    t4.push(Fleet::echo(&msg));
    // THE SAME attachment again (repeat-attachment collapse).
    t4.push(json!({"role": "user", "content": [
        {"type": "text", "text": "Look at the same image again; one word."},
        {"type": "image_url", "image_url": {"url": data_url}}
    ]}));
    let msg = fleet.turn(&t4).await?;
    let _ = msg;

    // --- Leg 5: ladder preview — node store flush mid-conversation.
    let sys5 = json!({"role": "system",
        "content": format!("spike-m3 ladder leg run {run_id}. Answer briefly.")});
    let session5 = session_of(&sys5);
    let mut t5 = vec![sys5];
    for i in 0..2 {
        t5.push(json!({"role": "user", "content": format!("Ladder warm-up {i}.")}));
        let msg = fleet.turn(&t5).await?;
        t5.push(Fleet::echo(&msg));
    }
    fleet.node_debug("/spike/flush-store").await?;
    let mut flush_leg_failed = false;
    for i in 0..2 {
        t5.push(json!({"role": "user", "content": format!("Post-flush turn {i}.")}));
        match fleet.turn(&t5).await {
            Ok(msg) => t5.push(Fleet::echo(&msg)),
            Err(e) => {
                eprintln!("replay m3: post-flush turn {i} FAILED: {e}");
                flush_leg_failed = true;
                t5.pop();
            }
        }
    }

    fleet.down().await;

    // --- Evaluate from the recorded turn evidence -----------------------------
    let leg1 = turns_for(&turns_path, &session1);
    let leg2 = turns_for(&turns_path, &session2);
    let leg3 = turns_for(&turns_path, &session3);
    let leg4 = turns_for(&turns_path, &session4);
    let leg5 = turns_for(&turns_path, &session5);
    let all: Vec<&TurnRecord> = [&leg1, &leg2, &leg3, &leg4, &leg5]
        .into_iter()
        .flatten()
        .collect();

    results.assert("long_text_turns_recorded", long_turns as u64, leg1.len() as u64);
    results.assert("long_text_client_failures", 0u64, leg1_client_fail);

    // Steady state = leg-1 turns 2.. (turn 0 has nothing acked; turn 1 is
    // the first anchored turn — the 48/48 window convention from M2).
    let steady: Vec<&TurnRecord> = leg1.iter().skip(2).collect();
    let steady_hits = steady.iter().filter(|t| t.anchor_hit).count();
    results.record(
        "long_text_steady_state_window",
        format!("{steady_hits}/{}", steady.len()),
    );
    results.assert_true(
        "live_steady_state_all_hit",
        steady_hits == steady.len() && !steady.is_empty(),
    );

    // Regenerate: the final leg-2 turn is an exact replay — anchor covers
    // the WHOLE request (empty suffix), and it must have been served.
    let regen = leg2.last().expect("regen turn");
    results.assert("regenerate_suffix_msgs", 0u64, regen.suffix_msgs);
    results.assert_true("regenerate_anchor_hit", regen.anchor_hit);

    // Edited history: the rewind turn anchors at the intermediate head
    // (prefix 3: sys, u0, a0) with the edit as the one-message suffix.
    let rewind = leg3.last().expect("rewind turn");
    results.assert("edited_history_prefix_msgs", 3u64, rewind.prefix_msgs);
    results.assert("edited_history_suffix_msgs", 1u64, rewind.suffix_msgs);
    results.assert_true("edited_history_anchor_hit", rewind.anchor_hit);

    // Multimodal: first turn pushes the blob; the repeat-attachment turn
    // refs it without pushing.
    let first_mm = leg4.first().expect("mm first");
    let repeat_mm = leg4.last().expect("mm repeat");
    results.assert_true("multimodal_first_turn_pushes", first_mm.blobs_sent >= 1);
    results.assert("multimodal_repeat_blobs_sent", 0u64, repeat_mm.blobs_sent);
    results.assert_true("multimodal_repeat_blobs_reffed", repeat_mm.blobs_reffed >= 1);

    // Ladder: the post-flush turn recovers without a client-visible error;
    // the turn after it anchors again.
    results.assert_true("ladder_no_client_error", !flush_leg_failed);
    let post_flush = &leg5[2];
    results.assert_true(
        "ladder_post_flush_nacked_then_recovered",
        post_flush.canon_notes.iter().any(|n| n.starts_with("nack:")),
    );
    let after = &leg5[3];
    results.assert_true("ladder_reanchors_next_turn", after.anchor_hit);

    // Verification turns: aggressive cadence, ZERO divergence anywhere.
    let verify_turns = all
        .iter()
        .filter(|t| t.canon_notes.iter().any(|n| n == "verify"))
        .count();
    let alarms = all
        .iter()
        .filter(|t| t.canon_notes.iter().any(|n| n.starts_with("alarm:")))
        .count();
    results.assert_true("verification_turns_ran", verify_turns >= 10);
    results.assert("verification_divergence", 0u64, alarms as u64);

    // Speculative extension: the echo answer, live (H1's open question 4).
    let spec_hits = all
        .iter()
        .filter(|t| t.canon_notes.iter().any(|n| n == "spec-hit"))
        .count();
    let spec_total = all
        .iter()
        .filter(|t| {
            t.canon_notes
                .iter()
                .any(|n| n == "spec-hit" || n == "spec-miss" || n == "spec-none")
        })
        .count();
    results.record("spec_hit_rate", format!("{spec_hits}/{spec_total}"));

    // Wire-byte sanity on NON-verify steady-state text turns (the ≤5% G2
    // gate itself is M5's relay-path number — this records the local ratio).
    let ratios: Vec<f64> = steady
        .iter()
        .filter(|t| !t.canon_notes.iter().any(|n| n == "verify"))
        .filter(|t| t.bytes_body_stateless_equiv > 0)
        .map(|t| t.bytes_wire_sent as f64 / t.bytes_body_stateless_equiv as f64)
        .collect();
    let median = {
        let mut r = ratios.clone();
        r.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
        r.get(r.len() / 2).copied().unwrap_or(f64::NAN)
    };
    results.record(
        "steady_state_wire_ratio_median",
        format!("{median:.4}"),
    );
    results.assert_true("steady_state_wire_ratio_sane", median < 0.5);

    // The H4 carriers are live from the first record.
    results.assert_true(
        "state_budget_per_msg_le_100",
        all.iter()
            .filter(|t| t.state_msgs_tracked > 0)
            .all(|t| t.state_bytes / t.state_msgs_tracked <= 100),
    );

    let ok = results.finish();
    eprintln!("replay m3: {}", if ok { "clean" } else { "FAIL" });
    anyhow::ensure!(ok, "M3 criteria failed");
    Ok(())
}

// ---------------------------------------------------------------------------
// Milestone 4 — the fault matrix (G3) + the eviction-cap trial (G4).
// ---------------------------------------------------------------------------

/// The PRD's six scenarios + the node-restart bonus (redial + stable
/// identity — a failure mode none of the six exercises).
const SCENARIOS: [&str; 7] = [
    "node_store_flush",
    "initiator_restart",
    "mid_stream_disconnect",
    "edited_history",
    "regenerate_from_turn_n",
    "blob_store_miss",
    "node_restart",
];

/// Append-only fault-evidence writer (header first line, the house shape).
struct FaultLog {
    path: PathBuf,
    file: Option<std::fs::File>,
    backend_kind: String,
}

impl FaultLog {
    fn new(path: PathBuf, backend_kind: &str) -> Self {
        Self {
            path,
            file: None,
            backend_kind: backend_kind.to_string(),
        }
    }

    fn append(&mut self, rec: FaultRecord) {
        use std::io::Write;
        if self.file.is_none() {
            let fresh = !self.path.exists();
            if let Some(dir) = self.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)
                .expect("open faults jsonl");
            if fresh {
                let header = Evidence::Header(HeaderRecord {
                    branch_commit: std::env::var("PROXENOS_SPIKE_COMMIT").unwrap_or_else(|_| {
                        std::process::Command::new("git")
                            .args(["rev-parse", "--short", "HEAD"])
                            .output()
                            .ok()
                            .filter(|o| o.status.success())
                            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                            .unwrap_or_else(|| "unknown".into())
                    }),
                    iroh_version: Some("1.0.2".into()),
                    quinn_windows: Some(QuinnWindows {
                        stream_rx: mesh::STREAM_RX,
                        conn_rx: mesh::CONN_RX,
                    }),
                    relay: None,
                    link_profile: None, // local direct path (relay = M5)
                    backend: Some(BackendInfo {
                        kind: self.backend_kind.clone(),
                        version: "unknown".into(),
                    }),
                    corpus_clients: vec![],
                    direct_block_mechanism: None, // M4 runs local direct
                });
                let _ = writeln!(f, "{}", to_line(&header));
            }
            self.file = Some(f);
        }
        let _ = writeln!(
            self.file.as_mut().expect("faults file"),
            "{}",
            to_line(&Evidence::Fault(rec))
        );
    }
}

/// One driver turn: push the user message, deliver, echo on success (pop
/// the user message on failure so the transcript stays consistent).
async fn step(fleet: &Fleet, t: &mut Vec<Value>, user: &str) -> anyhow::Result<()> {
    t.push(json!({"role": "user", "content": user}));
    match fleet.turn(t).await {
        Ok(msg) => {
            t.push(Fleet::echo(&msg));
            Ok(())
        }
        Err(e) => {
            t.pop();
            Err(e)
        }
    }
}

async fn warm(fleet: &Fleet, t: &mut Vec<Value>, n: usize) -> anyhow::Result<()> {
    for i in 0..n {
        step(fleet, t, &format!("Warm-up turn {i}; one short sentence.")).await?;
    }
    Ok(())
}

/// One fault trial. Returns the fault record + whether it converged
/// (divergence — an alarm note in the trial's session — always fails it).
async fn run_scenario(
    fleet: &mut Fleet,
    scenario: &str,
    trial: u64,
    run_id: &str,
    turns_path: &PathBuf,
    png: &str,
) -> anyhow::Result<(FaultRecord, bool)> {
    let sys = json!({"role": "system",
        "content": format!("m4 {scenario} run {run_id} trial {trial}. Answer in one short sentence.")});
    let session = session_of(&sys);
    let mut t = vec![sys];
    let ts = now_rfc3339();
    let mut notes = String::new();

    let (injected_at_turn, recovery_path, turns_to_converge, mut converged): (u64, &str, u64, bool) =
        match scenario {
            "node_store_flush" => {
                warm(fleet, &mut t, 3).await?;
                fleet.node_debug("/spike/flush-store").await?;
                let ok1 = step(fleet, &mut t, "Post-flush turn 0.").await.is_ok();
                let ok2 = step(fleet, &mut t, "Post-flush turn 1.").await.is_ok();
                (3, "nack_full_resend", 1, ok1 && ok2)
            }
            "initiator_restart" => {
                warm(fleet, &mut t, 3).await?;
                fleet.restart_initiator_with(&[]).await?;
                let ok1 = step(fleet, &mut t, "Post-restart turn 0.").await.is_ok();
                let ok2 = step(fleet, &mut t, "Post-restart turn 1.").await.is_ok();
                (3, "index_lost_full_resend", 1, ok1 && ok2)
            }
            "mid_stream_disconnect" => {
                warm(fleet, &mut t, 2).await?;
                // after_chunks: 1 — bytes must have FLOWED for a genuine
                // mid-stream fault. (A reset before the first byte lands in
                // the before-first-byte failover window and the initiator's
                // ladder retries it transparently — verified while building
                // this scenario; the mock streams three chunks so chunk 1
                // truncates a body the client already started receiving.)
                fleet
                    .http
                    .post(format!("http://{NODE_DEBUG}/spike/arm-fault"))
                    .json(&json!({"kind": "drop_mid_stream", "after_chunks": 1}))
                    .send()
                    .await?;
                // The faulted turn MUST fail client-visibly (a truncated
                // stream can't be transparently retried once bytes flowed);
                // the client's retry — an exact replay — is the recovery.
                let faulted = step(fleet, &mut t, "Mid-stream fault turn.").await;
                if faulted.is_ok() {
                    notes.push_str("fault_did_not_fire;");
                    (2, "stream_reset_client_retry", 0, false)
                } else {
                    let retry = step(fleet, &mut t, "Mid-stream fault turn.").await.is_ok();
                    let next = step(fleet, &mut t, "Post-recovery turn.").await.is_ok();
                    (2, "stream_reset_client_retry", 1, retry && next)
                }
            }
            "edited_history" => {
                warm(fleet, &mut t, 4).await?;
                // Truncate + replay with an edit at user turn j (the M2 GUI
                // pattern) — keep [sys + j*(u,a)] and send an edited user.
                let j = 1 + (trial as usize % 3);
                let mut edited: Vec<Value> = t[..1 + 2 * j].to_vec();
                edited.push(json!({"role": "user",
                    "content": format!("EDITED turn {j}: something different.")}));
                let ok = fleet.turn(&edited).await.is_ok();
                (4, "rewind_anchor", 1, ok)
            }
            "regenerate_from_turn_n" => {
                warm(fleet, &mut t, 4).await?;
                // Re-send EXACTLY the request of an earlier turn j (anchor
                // covers the whole request — empty suffix).
                let j = 1 + (trial as usize % 3);
                let replayed: Vec<Value> = t[..2 * j].to_vec();
                let ok = fleet.turn(&replayed).await.is_ok();
                (4, "exact_replay_empty_suffix", 1, ok)
            }
            "blob_store_miss" => {
                t.push(json!({"role": "user", "content": [
                    {"type": "text", "text": "Describe this image in one short sentence."},
                    {"type": "image_url", "image_url": {"url": png}}
                ]}));
                let msg = fleet.turn(&t).await?;
                t.push(Fleet::echo(&msg));
                step(fleet, &mut t, "A text turn between attachments.").await?;
                fleet.node_debug("/spike/flush-blobs").await?;
                t.push(json!({"role": "user", "content": [
                    {"type": "text", "text": "The same image again; one word."},
                    {"type": "image_url", "image_url": {"url": png}}
                ]}));
                let ok = match fleet.turn(&t).await {
                    Ok(msg) => {
                        t.push(Fleet::echo(&msg));
                        true
                    }
                    Err(_) => {
                        t.pop();
                        false
                    }
                };
                (2, "nack_blob_push", 1, ok)
            }
            "node_restart" => {
                warm(fleet, &mut t, 3).await?;
                fleet.restart_node().await?;
                // The initiator's cached connection is dead (detected within
                // the low max_idle_timeout) and the node's port changed —
                // redial via the re-read addr file, fresh store ⇒ full
                // resend.
                let ok1 = step(fleet, &mut t, "Post-node-restart turn 0.").await.is_ok();
                let ok2 = step(fleet, &mut t, "Post-node-restart turn 1.").await.is_ok();
                (3, "redial_full_resend", 1, ok1 && ok2)
            }
            other => anyhow::bail!("unknown scenario {other}"),
        };

    // The oracle: verify-every-1 ran on every turn of this trial — any
    // alarm note in the session is a divergence and fails the trial.
    let trial_turns = turns_for(turns_path, &session);
    let divergence = trial_turns
        .iter()
        .any(|tr| tr.canon_notes.iter().any(|n| n.starts_with("alarm:")));
    // Sanity: the recovery actually exercised the ladder where expected.
    let nacked = trial_turns
        .iter()
        .any(|tr| tr.canon_notes.iter().any(|n| n.starts_with("nack:")));
    match scenario {
        "node_store_flush" | "blob_store_miss" | "node_restart" if !nacked => {
            notes.push_str("expected_nack_missing;");
            converged = false;
        }
        _ => {}
    }
    if divergence {
        converged = false;
    }

    Ok((
        FaultRecord {
            ts,
            scenario: scenario.to_string(),
            injected_at_turn,
            recovery_path: recovery_path.to_string(),
            turns_to_converge,
            divergence,
            notes,
        },
        converged,
    ))
}

async fn m4(args: &[String]) -> anyhow::Result<()> {
    let live = has(args, "--live");
    let trials: u64 = flag(args, "--trials")
        .map(|v| v.parse().expect("--trials"))
        .unwrap_or(if live { 1 } else { 20 });
    let backend = if live {
        flag(args, "--backend").unwrap_or_else(|| "http://127.0.0.1:1234".into())
    } else {
        spawn_mock_backend().await?
    };
    let backend_kind = if live { "lmstudio" } else { "mock" };
    let model = flag(args, "--model").unwrap_or_else(|| "google/gemma-4-e2b".into());
    let suffix = if live { "-live" } else { "" };
    let turns_path = results_dir().join(format!("M4{suffix}-turns.jsonl"));
    let faults_path = results_dir().join(format!("M4{suffix}-faults.jsonl"));

    let run_id = format!(
        "{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
        std::process::id()
    );

    let mut fleet = Fleet::up(
        &backend,
        &model,
        true, // SSE both ways — the mock streams too (mid-stream needs chunks)
        1,    // verify EVERY turn — the most aggressive G3 oracle cadence
        "off",
        &[
            "--turns-out".into(),
            turns_path.to_string_lossy().into_owned(),
            "--backend-kind".into(),
            backend_kind.into(),
        ],
        &[],
    )
    .await?;
    let mut faults = FaultLog::new(faults_path, backend_kind);
    let png = png_data_url();

    eprintln!(
        "replay m4: backend {backend} ({backend_kind}), {} scenario(s) x {trials} trial(s), \
         verify-every-1, run {run_id}",
        SCENARIOS.len()
    );

    let mut results = Results::new("M4");
    results.note(&format!(
        "run {run_id}: backend {backend_kind}, {} scenarios x {trials} trials + the G4 \
         eviction-cap leg, verify-every-1 oracle, local direct path (relay = M5); \
         node_restart is the plan's bonus 7th scenario",
        SCENARIOS.len()
    ));

    for scenario in SCENARIOS {
        let mut converged = 0u64;
        let mut diverged = 0u64;
        for trial in 0..trials {
            let (rec, ok) =
                run_scenario(&mut fleet, scenario, trial, &run_id, &turns_path, &png).await?;
            if rec.divergence {
                diverged += 1;
            }
            if ok {
                converged += 1;
            } else {
                eprintln!("replay m4: {scenario} trial {trial} DID NOT CONVERGE ({rec:?})");
            }
            faults.append(rec);
        }
        results.assert(&format!("{scenario}_converged"), trials, converged);
        results.assert(&format!("{scenario}_divergence"), 0u64, diverged);
        eprintln!("replay m4: {scenario}: {converged}/{trials} converged, {diverged} diverged");
    }

    // --- G4: the eviction-cap trial — a tiny acked-index cap over a long
    // conversation degrades to fuller resends, never to an error.
    fleet
        .restart_initiator_with(&["--state-cap-msgs".into(), "8".into()])
        .await?;
    let sys = json!({"role": "system",
        "content": format!("m4 eviction-cap run {run_id}. Answer in one short sentence.")});
    let g4_session = session_of(&sys);
    let mut t = vec![sys];
    let mut g4_all_ok = true;
    for i in 0..24 {
        g4_all_ok &= step(&fleet, &mut t, &format!("Capped-index turn {i}.")).await.is_ok();
    }
    // Rewind to a long-evicted prefix: the anchor is gone from the capped
    // index — degrade to full resend, never error.
    let mut rewound: Vec<Value> = t[..3].to_vec();
    rewound.push(json!({"role": "user", "content": "EDITED early turn after eviction."}));
    let g4_rewind_ok = fleet.turn(&rewound).await.is_ok();

    let status: Value = fleet
        .http
        .get(format!("http://{INITIATOR_LISTEN}/spike/status"))
        .send()
        .await?
        .json()
        .await?;
    let evictions = status
        .get("head_evictions")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let tracked = status
        .get("state_msgs_tracked")
        .and_then(Value::as_u64)
        .unwrap_or(u64::MAX);
    let g4_turns = turns_for(&turns_path, &g4_session);
    let g4_per_msg_ok = g4_turns
        .iter()
        .filter(|tr| tr.state_msgs_tracked > 0)
        .all(|tr| tr.state_bytes / tr.state_msgs_tracked <= 100);
    let g4_diverged = g4_turns
        .iter()
        .any(|tr| tr.canon_notes.iter().any(|n| n.starts_with("alarm:")));

    results.assert_true("g4_all_capped_turns_served", g4_all_ok);
    results.assert_true("g4_evictions_occurred", evictions > 0);
    results.assert_true("g4_tracked_le_cap", tracked <= 8);
    results.assert_true("g4_state_bytes_per_msg_le_100", g4_per_msg_ok);
    results.assert_true("g4_rewind_degrades_never_errors", g4_rewind_ok);
    results.assert("g4_divergence", false, g4_diverged);
    results.record("g4_head_evictions", evictions);

    fleet.down().await;

    let ok = results.finish();
    eprintln!("replay m4: {}", if ok { "clean" } else { "FAIL" });
    anyhow::ensure!(ok, "M4 criteria failed");
    Ok(())
}

// ---------------------------------------------------------------------------
// Milestone 5 — the gated measurement series (G2/G5/G6). One series ARM per
// invocation (the privileged link conditions — netem, the UDP block — are
// operator-toggled between invocations); `m5-eval` computes the gates from
// the accumulated turn evidence.
// ---------------------------------------------------------------------------

/// Deterministic filler text (no RNG — replays must be byte-identical
/// across arms so the pairing and the backend prefixes line up).
fn filler(seed: usize, len: usize) -> String {
    const WORDS: [&str; 16] = [
        "basalt", "granite", "quartz", "feldspar", "olivine", "gypsum", "mica", "slate",
        "pumice", "obsidian", "shale", "marble", "flint", "chalk", "gneiss", "dolomite",
    ];
    let mut out = String::with_capacity(len + 16);
    let mut x = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    while out.len() < len {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        out.push_str(WORDS[(x >> 33) as usize % WORDS.len()]);
        out.push(' ');
    }
    out.truncate(len);
    out
}

/// A synthetic client-side conversation history of ~`target_bytes` of
/// message text. Sizing is MODEL-side: ~4 chars/token of text (the wire's
/// JSON framing rides on top naturally, landing in the PRD's 150–250 KB @
/// 32K estimate); the backend context load must clear tokens + response
/// headroom. Content is a pure function of `label`, so both arms of a
/// series replay the identical conversation (same content-derived session).
fn seed_transcript(label: &str, target_bytes: usize) -> Vec<Value> {
    let mut msgs = vec![json!({"role": "system",
        "content": format!("m5 {label}. Answer in one short sentence.")})];
    let mut bytes = 0usize;
    let mut i = 0usize;
    while bytes < target_bytes {
        let u = format!("Synthetic history user turn {i}: {}", filler(i * 2 + 1, 480));
        let a = format!("Synthetic history assistant turn {i}: {}", filler(i * 2 + 2, 480));
        bytes += u.len() + a.len();
        msgs.push(json!({"role": "user", "content": u}));
        msgs.push(json!({"role": "assistant", "content": a}));
        i += 1;
    }
    msgs
}

fn attachment_data_url(path: &str) -> anyhow::Result<String> {
    use base64::Engine;
    let bytes = std::fs::read(path)?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

async fn m5(args: &[String]) -> anyhow::Result<()> {
    let series = flag(args, "--series").expect("--series is required");
    let arm = flag(args, "--arm").unwrap_or_else(|| "delta".into());
    let turns: usize = flag(args, "--turns")
        .map(|v| v.parse().expect("--turns"))
        .unwrap_or(10);
    let model = flag(args, "--model").unwrap_or_else(|| "google/gemma-4-e2b".into());
    let zstd = flag(args, "--zstd").unwrap_or_else(|| "off".into());
    let turns_path = results_dir().join("M5-turns.jsonl");
    let client_label = format!("m5:{series}:{arm}");

    // h6 runs the LOCAL topology (backend-side measurement, path-independent):
    // node spawned here with the stats-bearing native flavor, non-stream.
    if series == "h6" {
        return m5_h6(args, &model, &turns_path).await;
    }

    let delta = arm != "baseline";
    let mut init_args: Vec<String> = vec![
        "--listen".into(),
        INITIATOR_LISTEN.into(),
        "--verify-every".into(),
        "0".into(), // measurement runs — correctness was gated at M3/M4
        "--delta".into(),
        if delta { "on".into() } else { "off".into() },
        "--zstd".into(),
        zstd.clone(),
        "--client-label".into(),
        client_label.clone(),
        "--turns-out".into(),
        turns_path.to_string_lossy().into_owned(),
        "--frame-timeout-secs".into(),
        "600".into(), // 100K prefill + shaped links
        "--idle-ms".into(),
        "30000".into(), // stability over fault-detection speed
        "--path-label".into(),
        flag(args, "--path-label").unwrap_or_else(|| "relay".into()),
        "--link-profile".into(),
        flag(args, "--link-profile").unwrap_or_else(|| "none".into()),
        "--backend-kind".into(),
        flag(args, "--backend-kind").unwrap_or_else(|| "lmstudio".into()),
        "--backend-version".into(),
        flag(args, "--backend-version").unwrap_or_else(|| "unknown".into()),
    ];
    for k in ["--node-addr-file", "--relay-url", "--direct-block", "--fixtures", "--device"] {
        if let Some(v) = flag(args, k) {
            init_args.push(k.into());
            init_args.push(v);
        }
    }

    let fleet = Fleet::up_remote_node(&model, true, init_args).await?;
    eprintln!("replay m5: series {series} arm {arm} ({turns} measured turns, zstd {zstd})");

    // The seed label deliberately EXCLUDES the arm — both arms replay the
    // identical conversation (same session, pairable by turn_idx). The zstd
    // A/B series replays the paired-32k conversation verbatim (open
    // question 6: identical replays).
    let (seed_label, seed_bytes): (String, usize) = match series.as_str() {
        "paired-32k" | "direct-32k" => (format!("{series}"), 32_000 * 4),
        "zstd" => ("paired-32k".into(), 32_000 * 4),
        "paired-100k" => ("paired-100k".into(), 100_000 * 4),
        "attachment" => ("attachment".into(), 2_000 * 4),
        other => anyhow::bail!("unknown series {other}"),
    };
    let mut t = seed_transcript(&seed_label, seed_bytes);

    let attach_url = if series == "attachment" {
        Some(attachment_data_url(&flag(args, "--attachment").expect("--attachment <png>"))?)
    } else {
        None
    };

    let mut wire_sent: Vec<u64> = Vec::new();
    for i in 0..turns {
        // Attachment series: attach at turn 0, RE-attach the same file at
        // turns 3 and 6 (the repeat-attachment G2 arm).
        let ok = if let (Some(url), true) = (&attach_url, matches!(i, 0 | 3 | 6)) {
            t.push(json!({"role": "user", "content": [
                {"type": "text", "text": format!(
                    "{} this image in one short sentence.",
                    if i == 0 { "Describe" } else { "Reconsider" })},
                {"type": "image_url", "image_url": {"url": url}}
            ]}));
            match fleet.turn(&t).await {
                Ok(msg) => {
                    t.push(Fleet::echo(&msg));
                    true
                }
                Err(e) => {
                    eprintln!("replay m5: turn {i} FAILED: {e}");
                    t.pop();
                    false
                }
            }
        } else {
            step(&fleet, &mut t, &format!("Measured turn {i}; one short sentence.")).await.is_ok()
        };
        anyhow::ensure!(ok, "m5 {series}:{arm} turn {i} failed — aborting the arm");
        let _ = &mut wire_sent;
    }
    fleet.down().await;

    // Quick per-arm feedback (the gates are m5-eval's job).
    let recorded = turns_for(&turns_path, &session_of(&seed_transcript(&seed_label, seed_bytes)[0]));
    let arm_turns: Vec<&TurnRecord> =
        recorded.iter().filter(|r| r.client == client_label).collect();
    let mut ratios: Vec<f64> = arm_turns
        .iter()
        .skip(2)
        .filter(|r| r.bytes_body_stateless_equiv > 0)
        .map(|r| r.bytes_wire_sent as f64 / r.bytes_body_stateless_equiv as f64)
        .collect();
    ratios.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
    let mut ttfts: Vec<u64> = arm_turns.iter().skip(2).map(|r| r.ttft_ms).collect();
    ttfts.sort_unstable();
    eprintln!(
        "replay m5: {client_label}: {} turns recorded; steady median wire ratio {:.4}, \
         steady median ttft {} ms",
        arm_turns.len(),
        ratios.get(ratios.len() / 2).copied().unwrap_or(f64::NAN),
        ttfts.get(ttfts.len() / 2).copied().unwrap_or(0),
    );
    Ok(())
}

/// The H6 warm-cache series (G6, observational): local topology, native
/// backend flavor (per-request stats), non-stream. Cold pass = fresh
/// conversation after an EXTERNAL backend reset (`lms unload`); warm pass =
/// exact replays of the cold pass's requests (identical rendered prefixes —
/// whatever prefill reduction the backend's cache gives is the datum).
async fn m5_h6(args: &[String], model: &str, turns_path: &PathBuf) -> anyhow::Result<()> {
    let backend =
        flag(args, "--backend").unwrap_or_else(|| "http://127.0.0.1:1234".into());
    let turns: usize = flag(args, "--turns")
        .map(|v| v.parse().expect("--turns"))
        .unwrap_or(6);
    let mut fleet = Fleet::up(
        &backend,
        model,
        false, // non-stream: the native flavor's stats ride the buffered body
        0,
        "off",
        &[
            "--turns-out".into(),
            turns_path.to_string_lossy().into_owned(),
            "--client-label".into(),
            "m5:h6:cold".into(),
            "--backend-kind".into(),
            "lmstudio".into(),
            "--backend-version".into(),
            flag(args, "--backend-version").unwrap_or_else(|| "unknown".into()),
            "--frame-timeout-secs".into(),
            "600".into(),
        ],
        &["--backend-flavor".into(), "native".into()],
    )
    .await?;

    // Cold pass: a ~8K-token seed makes prefill measurable.
    let mut t = seed_transcript("h6", 8_000 * 4);
    let mut requests: Vec<Vec<Value>> = Vec::new();
    for i in 0..turns {
        t.push(json!({"role": "user",
            "content": format!("H6 measured turn {i}; one short sentence.")}));
        requests.push(t.clone());
        let msg = fleet.turn(&t).await?;
        t.push(Fleet::echo(&msg));
    }

    // Warm pass: the initiator restarts under the warm label; the backend
    // keeps whatever cache it built — the requests are byte-identical.
    fleet
        .restart_initiator_with(&["--client-label".into(), "m5:h6:warm".into()])
        .await?;
    for req in &requests {
        fleet.turn(req).await?;
    }
    fleet.down().await;
    eprintln!("replay m5: h6 cold+warm passes recorded ({turns} turns each)");
    Ok(())
}

/// Compute the M5 gates from the accumulated turn evidence.
async fn m5_eval(args: &[String]) -> anyhow::Result<()> {
    let link_rate_bps: f64 = flag(args, "--link-rate-bps")
        .map(|v| v.parse().expect("--link-rate-bps"))
        .unwrap_or(2_000_000.0);
    let turns_path = results_dir().join("M5-turns.jsonl");
    let text = std::fs::read_to_string(&turns_path)
        .map_err(|e| anyhow::anyhow!("read {}: {e}", turns_path.display()))?;
    let all: Vec<TurnRecord> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Evidence>(l).ok())
        .filter_map(|e| match e {
            Evidence::Turn(t) => Some(t),
            _ => None,
        })
        .collect();

    let arm = |label: &str| -> Vec<&TurnRecord> {
        let mut v: Vec<&TurnRecord> = all.iter().filter(|t| t.client == label).collect();
        v.sort_by_key(|t| t.turn_idx);
        v
    };
    fn median(mut v: Vec<f64>) -> f64 {
        if v.is_empty() {
            return f64::NAN;
        }
        v.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
        v[v.len() / 2]
    }

    let mut results = Results::new("M5");
    results.note(&format!(
        "m5-eval over {} turn records; link_rate {link_rate_bps} bps; gates: G2 (wire \
         ratio, relay path), G5 (TTFT gain @32K + the one-sided prediction floor — \
         as-built recast, operator-ratified 2026-07-14; the staged two-sided ±25% \
         band mis-fires when slow-start rounds make delta OVER-deliver, and the \
         prior RunRecord retains that FAIL), G6 observational. Relay-tax caveat: \
         the spike relay is EU/fsn1-region with both seats US-LAN — worst-case-ish.",
        all.len()
    ));

    // --- G2 + G5: the paired series -----------------------------------------
    for series in ["paired-32k", "paired-100k"] {
        let base = arm(&format!("m5:{series}:baseline"));
        let delta = arm(&format!("m5:{series}:delta"));
        if base.len() < 5 || delta.len() < 5 {
            results.defer(
                &format!("g2_{series}_wire_ratio_le_5pct"),
                &format!("{series} arms not (fully) run"),
            );
            if series == "paired-32k" {
                results.defer("g5_ttft_gain_ge_500ms", "paired-32k arms not (fully) run");
                results.defer("g5_prediction_within_25pct", "paired-32k arms not (fully) run");
            }
            continue;
        }
        // Gated turns must be the forced-relay path.
        results.assert_true(
            &format!("{series}_on_relay_path"),
            delta.iter().skip(2).all(|t| t.path == "relay")
                && base.iter().skip(2).all(|t| t.path == "relay"),
        );
        let ratio = median(
            delta
                .iter()
                .skip(2)
                .filter(|t| t.bytes_body_stateless_equiv > 0)
                .map(|t| t.bytes_wire_sent as f64 / t.bytes_body_stateless_equiv as f64)
                .collect(),
        );
        results.record(&format!("g2_{series}_wire_ratio_median"), format!("{ratio:.4}"));
        results.assert_true(&format!("g2_{series}_wire_ratio_le_5pct"), ratio <= 0.05);

        // Pair by per-arm turn index (fresh initiator per arm → idx restarts).
        let by_idx: std::collections::HashMap<u64, &TurnRecord> =
            base.iter().map(|t| (t.turn_idx, *t)).collect();
        let mut gains = Vec::new();
        let mut preds = Vec::new();
        for d in delta.iter().skip(2) {
            let Some(b) = by_idx.get(&d.turn_idx) else { continue };
            gains.push(b.ttft_ms as f64 - d.ttft_ms as f64);
            preds.push((b.bytes_wire_sent as f64 - d.bytes_wire_sent as f64) * 8.0
                / link_rate_bps
                * 1000.0);
        }
        let gain = median(gains);
        let pred = median(preds);
        results.record(&format!("g5_{series}_ttft_gain_median_ms"), format!("{gain:.0}"));
        results.record(&format!("g5_{series}_predicted_gain_ms"), format!("{pred:.0}"));
        if series == "paired-32k" {
            results.assert_true("g5_ttft_gain_ge_500ms", gain >= 500.0);
            // As-built recast (operator-ratified 2026-07-14): ONE-SIDED —
            // the check guards UNDER-realization (the PRD's stated intent:
            // "if bytes drop but TTFT doesn't, the bottleneck is
            // elsewhere"). The staged two-sided ±25% band fails when delta
            // OVER-delivers: a ~150 KB baseline upload over a 70 ms-RTT
            // path pays TCP slow-start rounds the naive bytes/rate model
            // doesn't count (~+300 ms at 32K), so measured gains EXCEED
            // prediction. The first M5 RunRecord retains the two-sided
            // FAIL as recorded history.
            results.assert_true(
                "g5_gain_ge_prediction_minus_25pct",
                pred.is_finite() && pred > 0.0 && gain >= 0.75 * pred,
            );
        }
    }

    // --- G2: the repeat-attachment arm ---------------------------------------
    let att = arm("m5:attachment:delta");
    if att.len() >= 7 {
        let repeats: Vec<&&TurnRecord> =
            att.iter().filter(|t| matches!(t.turn_idx, 3 | 6)).collect();
        let worst = repeats
            .iter()
            .filter(|t| t.bytes_body_stateless_equiv > 0)
            .map(|t| t.bytes_wire_sent as f64 / t.bytes_body_stateless_equiv as f64)
            .fold(0.0f64, f64::max);
        results.record("g2_repeat_attachment_worst_ratio", format!("{worst:.5}"));
        results.assert_true("g2_repeat_attachment_le_1pct", worst > 0.0 && worst <= 0.01);
        results.assert_true(
            "repeat_attachment_no_repush",
            repeats.iter().all(|t| t.blobs_sent == 0 && t.blobs_reffed >= 1),
        );
    } else {
        results.defer("g2_repeat_attachment_le_1pct", "attachment series not run");
    }

    // --- Open question 6: zstd A/B (recorded, no gate) ------------------------
    let z_on = arm("m5:zstd:delta");
    let z_off = arm("m5:paired-32k:delta");
    if !z_on.is_empty() && !z_off.is_empty() {
        let m_on = median(z_on.iter().skip(2).map(|t| t.bytes_wire_sent as f64).collect());
        let m_off = median(z_off.iter().skip(2).map(|t| t.bytes_wire_sent as f64).collect());
        results.record(
            "zstd_ab_steady_wire_bytes_on_vs_off",
            format!("{m_on:.0} vs {m_off:.0} ({:.3}x)", m_on / m_off),
        );
    } else {
        results.defer("zstd_ab_steady_wire_bytes_on_vs_off", "zstd series not run");
    }

    // --- The direct-path comparison (recorded, no gate) -----------------------
    let direct = arm("m5:direct-32k:delta");
    let relayed = arm("m5:paired-32k:delta");
    if !direct.is_empty() && !relayed.is_empty() {
        let m_d = median(direct.iter().skip(2).map(|t| t.ttft_ms as f64).collect());
        let m_r = median(relayed.iter().skip(2).map(|t| t.ttft_ms as f64).collect());
        results.record(
            "direct_vs_relay_steady_ttft_ms",
            format!(
                "direct {m_d:.0} vs relay {m_r:.0} (relay tax is somewhat WORST-CASE: \
                 the spike relay is EU/fsn1-region while both seats are US-LAN — a \
                 region-local relay would shrink the gap)"
            ),
        );
    } else {
        results.defer("direct_vs_relay_steady_ttft_ms", "direct-32k series not run");
    }

    // --- G6 / H6 (observational) ----------------------------------------------
    let cold = arm("m5:h6:cold");
    let warm = arm("m5:h6:warm");
    if !cold.is_empty() && !warm.is_empty() {
        // FIRST-turn prefill is the datum: within a pass, turns 1+ are warm
        // by construction (each request extends the previous prefix), so a
        // pass median washes the cold prefill out. Turn 0 cold = the full
        // seed prefill; turn 0 warm = the identical request replayed
        // against the cache the cold pass built.
        let first = |v: &[&TurnRecord]| {
            v.iter()
                .find(|t| t.turn_idx == 0)
                .and_then(|t| t.backend_prefill_ms)
        };
        let c0 = first(&cold);
        let w0 = first(&warm);
        results.record(
            "g6_first_turn_prefill_ms_cold_vs_warm",
            format!(
                "cold {} vs warm {} (within-pass turns are warm by construction; \
                 cold-pass turns 1+ median {:.0})",
                c0.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
                w0.map(|v| v.to_string()).unwrap_or_else(|| "?".into()),
                median(
                    cold.iter()
                        .filter(|t| t.turn_idx > 0)
                        .filter_map(|t| t.backend_prefill_ms)
                        .map(|v| v as f64)
                        .collect()
                ),
            ),
        );
    } else {
        results.defer("g6_first_turn_prefill_ms_cold_vs_warm", "h6 series not run");
    }

    let ok = results.finish();
    eprintln!("replay m5-eval: {}", if ok { "clean" } else { "FAIL" });
    anyhow::ensure!(ok, "M5 criteria failed");
    Ok(())
}
