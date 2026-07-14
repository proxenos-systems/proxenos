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

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use context_delta_harness::evidence::{Evidence, TurnRecord};
use context_delta_harness::results::Results;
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
/// checks mean something. Non-streaming JSON only (the live LM Studio legs
/// exercise the SSE path).
async fn spawn_mock_backend() -> anyhow::Result<String> {
    async fn chat(body: axum::body::Bytes) -> axum::Json<Value> {
        let h = hex(blake3::hash(&body).as_bytes());
        axum::Json(json!({
            "id": "mock",
            "object": "chat.completion",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": format!("mock-{}", &h[..12])},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
        }))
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
    node: Child,
    initiator: Child,
    http: reqwest::Client,
    model: String,
    stream: bool,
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
        let addr_file = fixtures.join("node.addr");
        let _ = std::fs::remove_file(&addr_file);

        let mut node_args: Vec<String> = vec![
            "--backend".into(),
            backend.into(),
            "--debug-listen".into(),
            NODE_DEBUG.into(),
        ];
        node_args.extend_from_slice(extra_node_args);
        let node = Child::spawn("node", &bin_path("node"), &node_args)?;

        // Node ready ⇔ addr file written.
        for _ in 0..100 {
            if addr_file.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        anyhow::ensure!(addr_file.exists(), "node never wrote its addr file");

        let mut init_args: Vec<String> = vec![
            "--listen".into(),
            INITIATOR_LISTEN.into(),
            "--verify-every".into(),
            verify_every.to_string(),
            "--zstd".into(),
            zstd.into(),
            "--client-label".into(),
            "replay".into(),
        ];
        init_args.extend_from_slice(extra_initiator_args);
        let initiator = Child::spawn("init", &bin_path("initiator"), &init_args)?;

        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .build()?;
        for _ in 0..100 {
            if http
                .get(format!("http://{INITIATOR_LISTEN}/spike/status"))
                .send()
                .await
                .is_ok()
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        Ok(Self {
            node,
            initiator,
            http,
            model: model.to_string(),
            stream,
        })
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
        self.node.kill().await;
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
        other => {
            eprintln!("usage: replay m3 [--mock] [--backend url] [--model id] …");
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
