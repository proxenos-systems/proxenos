//! The corpus capture tap (milestone 1) — an OpenAI-compatible reverse proxy
//! that records EXACTLY the bytes each client sends, for offline
//! canonicalization analysis (milestone 2).
//!
//! Contract (PRD "Token hygiene" + corpus methodology):
//! - `Authorization`/`x-api-key` die here: never written, never forwarded
//!   (the backend is keyless). The only headers recorded are `user-agent`
//!   and `content-type`.
//! - Request bodies are written VERBATIM (the tap never re-serializes what
//!   it captures — canonicalization happens offline).
//! - SSE responses pass through unbuffered while a tee assembles the full
//!   assistant message (needed for the assistant-echo question, open
//!   question 4). If the client disconnects, the tap keeps consuming the
//!   backend stream so the capture stays complete.
//! - Synthetic conversations ONLY ever flow through this tap.
//! - May bind LAN (`--listen 0.0.0.0:8940`) for iOS/remote GUI clients —
//!   spike-local posture, synthetic-only; this bin is not proxd and the
//!   production loopback-only invariant is not in play.
//!
//! Usage:
//!   cargo run --bin capture -- --client openai-python-sdk [--listen 127.0.0.1:8940]
//!     [--backend http://127.0.0.1:1234] [--case long-text] [--client-version 1.x]
//!     [--platform macos] [--backend-version unknown] [--out <dir>]
//!
//! Mid-session case switch (resets the turn counter):
//!   curl -X POST localhost:8940/spike/case -H 'content-type: application/json' \
//!     -d '{"case":"multimodal"}'

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use axum::response::Response;
use axum::routing::{any, get, post};
use context_delta_harness::evidence::{
    BackendInfo, ClientInfo, CorpusRecord, Evidence, HeaderRecord, to_line,
};
use context_delta_harness::now_rfc3339;
use futures_util::StreamExt;
use serde_json::{Map, Value, json};
use tokio_stream::wrappers::ReceiverStream;

struct Tap {
    http: reqwest::Client,
    backend: String,
    out: PathBuf,
    client: String,
    client_version: String,
    platform: String,
    backend_version: String,
    case: std::sync::Mutex<String>,
    turn: AtomicU64,
    jsonl: std::sync::Mutex<Option<std::fs::File>>,
}

impl Tap {
    fn case(&self) -> String {
        self.case.lock().expect("case lock").clone()
    }

    /// Append one evidence line to `<out>/<client>.jsonl`, writing the
    /// reproducibility header first if this is the file's first line.
    fn append(&self, e: &Evidence) {
        let mut guard = self.jsonl.lock().expect("jsonl lock");
        if guard.is_none() {
            let path = self.out.join(format!("{}.jsonl", self.client));
            let fresh = !path.exists();
            let f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .expect("open corpus jsonl");
            *guard = Some(f);
            if fresh {
                let header = Evidence::Header(HeaderRecord {
                    branch_commit: branch_commit(),
                    iroh_version: None, // no mesh hop in the corpus milestones
                    quinn_windows: None,
                    relay: None,
                    link_profile: None, // capture is deliberately unconditioned
                    backend: Some(BackendInfo {
                        kind: "lmstudio".into(),
                        version: self.backend_version.clone(),
                    }),
                    corpus_clients: vec![ClientInfo {
                        client: self.client.clone(),
                        version: self.client_version.clone(),
                    }],
                });
                use std::io::Write;
                let _ = writeln!(guard.as_mut().unwrap(), "{}", to_line(&header));
            }
        }
        use std::io::Write;
        let _ = writeln!(guard.as_mut().unwrap(), "{}", to_line(e));
    }
}

fn branch_commit() -> String {
    std::env::var("PROXENOS_SPIKE_COMMIT").ok().unwrap_or_else(|| {
        std::process::Command::new("git")
            .args(["rev-parse", "--short", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|| "unknown".into())
    })
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let listen = flag(&args, "--listen").unwrap_or_else(|| "127.0.0.1:8940".into());
    let backend = flag(&args, "--backend").unwrap_or_else(|| "http://127.0.0.1:1234".into());
    let client = flag(&args, "--client").expect("--client <label> is required");
    let out = flag(&args, "--out").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("results")
            .join("corpus")
    });

    let tap = Arc::new(Tap {
        http: reqwest::Client::new(),
        backend,
        out,
        client,
        client_version: flag(&args, "--client-version").unwrap_or_else(|| "unknown".into()),
        platform: flag(&args, "--platform").unwrap_or_else(|| std::env::consts::OS.into()),
        backend_version: flag(&args, "--backend-version").unwrap_or_else(|| "unknown".into()),
        case: std::sync::Mutex::new(flag(&args, "--case").unwrap_or_else(|| "adhoc".into())),
        turn: AtomicU64::new(0),
        jsonl: std::sync::Mutex::new(None),
    });

    std::fs::create_dir_all(&tap.out).expect("create corpus out dir");

    let app = axum::Router::new()
        .route("/v1/chat/completions", post(capture_chat))
        .route("/spike/case", post(set_case))
        .route("/spike/status", get(status))
        .fallback(any(proxy_passthrough))
        .with_state(tap.clone());

    let listener = tokio::net::TcpListener::bind(&listen)
        .await
        .expect("bind tap listener");
    eprintln!(
        "capture tap: listening on {listen}, backend {}, client {}, case {}, out {}",
        tap.backend,
        tap.client,
        tap.case(),
        tap.out.display()
    );
    axum::serve(listener, app).await.expect("serve");
}

async fn status(State(tap): State<Arc<Tap>>) -> axum::Json<Value> {
    axum::Json(json!({
        "client": tap.client,
        "case": tap.case(),
        "turns_captured": tap.turn.load(Ordering::SeqCst),
        "backend": tap.backend,
    }))
}

async fn set_case(State(tap): State<Arc<Tap>>, body: Bytes) -> Result<axum::Json<Value>, StatusCode> {
    let v: Value = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let case = v
        .get("case")
        .and_then(Value::as_str)
        .ok_or(StatusCode::BAD_REQUEST)?
        .to_string();
    *tap.case.lock().expect("case lock") = case.clone();
    tap.turn.store(0, Ordering::SeqCst);
    eprintln!("capture tap: case -> {case} (turn counter reset)");
    Ok(axum::Json(json!({"case": case})))
}

/// The capture route: record the raw request verbatim, forward keyless,
/// pass the response through while assembling it for the corpus.
async fn capture_chat(
    State(tap): State<Arc<Tap>>,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
) -> Result<Response, StatusCode> {
    let case = tap.case();
    let turn = tap.turn.fetch_add(1, Ordering::SeqCst);
    let ts = now_rfc3339();

    // Never touch Authorization/x-api-key: not read, not logged, not forwarded.
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();

    let case_dir = tap.out.join(&tap.client).join(&case);
    std::fs::create_dir_all(&case_dir).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let req_rel = format!("{}/{}/turn-{:04}.req.json", tap.client, case, turn);
    let resp_rel = format!("{}/{}/turn-{:04}.resp.json", tap.client, case, turn);
    std::fs::write(tap.out.join(&req_rel), &body).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    let upstream = tap
        .http
        .post(format!("{}/v1/chat/completions{query}", tap.backend))
        .header(header::CONTENT_TYPE, &content_type)
        .body(body.to_vec())
        .send()
        .await
        .map_err(|e| {
            eprintln!("capture tap: backend error: {e}");
            StatusCode::BAD_GATEWAY
        })?;

    let status = upstream.status();
    let resp_ct = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();

    let record = CorpusRecord {
        client: tap.client.clone(),
        client_version: tap.client_version.clone(),
        platform: tap.platform.clone(),
        turn_idx: turn,
        mutation_classes: Vec::new(), // filled by the offline analysis
        raw_ref: req_rel,
        case: case.clone(),
        ts,
        response_ref: Some(resp_rel.clone()),
        user_agent,
    };

    if resp_ct.starts_with("text/event-stream") {
        // Tee: forward chunks as they arrive; assemble at stream end.
        let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(32);
        let tap2 = tap.clone();
        let resp_path = tap.out.join(&resp_rel);
        tokio::spawn(async move {
            let mut buf: Vec<u8> = Vec::new();
            let mut stream = upstream.bytes_stream();
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(c) => {
                        buf.extend_from_slice(&c);
                        // A dead client must not stop the capture.
                        let _ = tx.send(Ok(c)).await;
                    }
                    Err(e) => {
                        let _ = tx
                            .send(Err(std::io::Error::other(e.to_string())))
                            .await;
                        break;
                    }
                }
            }
            let assembled = assemble_sse(&buf);
            let _ = std::fs::write(
                &resp_path,
                serde_json::to_string_pretty(&assembled).unwrap_or_default(),
            );
            tap2.append(&Evidence::Corpus(record));
            eprintln!(
                "capture tap: [{}] turn {} captured (stream)",
                tap2.case(),
                turn
            );
        });
        Response::builder()
            .status(status.as_u16())
            .header(header::CONTENT_TYPE, resp_ct)
            .body(Body::from_stream(ReceiverStream::new(rx)))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
    } else {
        let bytes = upstream
            .bytes()
            .await
            .map_err(|_| StatusCode::BAD_GATEWAY)?;
        let stored = serde_json::from_slice::<Value>(&bytes)
            .map(|v| json!({"stream": false, "body": v}))
            .unwrap_or_else(|_| json!({"stream": false, "body_raw": String::from_utf8_lossy(&bytes)}));
        let _ = std::fs::write(
            tap.out.join(&resp_rel),
            serde_json::to_string_pretty(&stored).unwrap_or_default(),
        );
        tap.append(&Evidence::Corpus(record));
        eprintln!("capture tap: [{case}] turn {turn} captured");
        Response::builder()
            .status(status.as_u16())
            .header(header::CONTENT_TYPE, resp_ct)
            .body(Body::from(bytes))
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
    }
}

/// Generic passthrough for everything else a client probes (`/v1/models`,
/// health checks…). Buffered — the only streaming surface is chat.
async fn proxy_passthrough(
    State(tap): State<Arc<Tap>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, StatusCode> {
    let path_q = uri
        .path_and_query()
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "/".into());
    let mut req = tap
        .http
        .request(
            reqwest::Method::from_bytes(method.as_str().as_bytes())
                .map_err(|_| StatusCode::BAD_REQUEST)?,
            format!("{}{}", tap.backend, path_q),
        )
        .body(body.to_vec());
    if let Some(ct) = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) {
        req = req.header(header::CONTENT_TYPE, ct);
    }
    let resp = req.send().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let status = resp.status().as_u16();
    let ct = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    let bytes = resp.bytes().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, ct)
        .body(Body::from(bytes))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// Assemble the full assistant message from a buffered SSE stream. Keeps
/// wire ids and reasoning IN — this is raw what-the-backend-sent evidence
/// (the analysis compares it against what the client echoes back).
fn assemble_sse(buf: &[u8]) -> Value {
    let text = String::from_utf8_lossy(buf);
    let mut content = String::new();
    let mut reasoning = String::new();
    let mut role = "assistant".to_string();
    let mut finish: Option<String> = None;
    let mut usage: Option<Value> = None;
    let mut calls: std::collections::BTreeMap<u64, (Option<String>, Option<String>, String)> =
        std::collections::BTreeMap::new();

    for line in text.lines() {
        let Some(data) = line.strip_prefix("data:").map(str::trim_start) else {
            continue;
        };
        if data == "[DONE]" {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(data) else {
            continue;
        };
        if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
            usage = Some(u.clone());
        }
        let Some(choice) = v.pointer("/choices/0") else {
            continue;
        };
        if let Some(f) = choice.get("finish_reason").and_then(Value::as_str) {
            finish = Some(f.to_string());
        }
        let Some(delta) = choice.get("delta") else {
            continue;
        };
        if let Some(r) = delta.get("role").and_then(Value::as_str) {
            role = r.to_string();
        }
        if let Some(c) = delta.get("content").and_then(Value::as_str) {
            content.push_str(c);
        }
        if let Some(r) = delta.get("reasoning_content").and_then(Value::as_str) {
            reasoning.push_str(r);
        }
        if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
            for tc in tcs {
                let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0);
                let entry = calls.entry(idx).or_default();
                if let Some(id) = tc.get("id").and_then(Value::as_str) {
                    entry.0 = Some(id.to_string());
                }
                if let Some(n) = tc.pointer("/function/name").and_then(Value::as_str) {
                    entry.1 = Some(n.to_string());
                }
                if let Some(a) = tc.pointer("/function/arguments").and_then(Value::as_str) {
                    entry.2.push_str(a);
                }
            }
        }
    }

    let mut msg = Map::new();
    msg.insert("role".into(), Value::String(role));
    msg.insert("content".into(), Value::String(content));
    if !reasoning.is_empty() {
        msg.insert("reasoning_content".into(), Value::String(reasoning));
    }
    if !calls.is_empty() {
        let tcs: Vec<Value> = calls
            .into_values()
            .map(|(id, name, args)| {
                json!({
                    "id": id,
                    "type": "function",
                    "function": {"name": name, "arguments": args}
                })
            })
            .collect();
        msg.insert("tool_calls".into(), Value::Array(tcs));
    }

    json!({
        "stream": true,
        "message": Value::Object(msg),
        "finish_reason": finish,
        "usage": usage,
    })
}
