// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! initiator — the client-facing side of the spike delta protocol
//! (milestone 3): a loopback OpenAI-compatible listener whose delta layer is
//! TRANSPARENT to the client (the client sends full bodies as always; the
//! wire to the node carries anchor + suffix).
//!
//! State between turns is [`AckedState`] ONLY — acked chain-head and blob
//! hashes, LRU, capped (`--state-cap-msgs`, the G4 knob). A droppable cache:
//! killing this process costs one full resend, never correctness.
//!
//! Retry ladder (≤3 attempts, then the guaranteed-terminal rung — full
//! suffix + every transcript blob pushed; full-body is never self-contained
//! because canonical form carries blob HASHES): NACK with a known candidate
//! → re-split there; NACK with missing blobs → push those; anything else →
//! terminal rung. Protocol degradation is never a client-visible error.
//!
//! Evidence: one pinned-schema `turn` record per request from the FIRST
//! request, bytes counted at the frame layer across ALL attempts. The
//! client's HTTP response completes only AFTER the ack is processed, so the
//! next turn can never race the acked-set update.
//!
//! Usage:
//!   cargo run --bin initiator -- [--fixtures mesh-fixtures]
//!     [--device initiator] [--node-addr-file <fixtures>/node.addr]
//!     [--listen 127.0.0.1:8950] [--delta on|off] [--zstd on|off]
//!     [--verify-every 0] [--state-cap-msgs 100000]
//!     [--turns-out ../results/M3-turns.jsonl] [--client-label scripted]
//!     [--path-label direct] [--link-profile none] [--backend-kind lmstudio]
//!     [--backend-version unknown] [--frame-timeout-secs 180]
//!     [--idle-ms 5000] [--stream-rx 65536] [--conn-rx 262144]
//!     [--relay-url <url>] [--force path-selector]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::Response;
use axum::routing::{get, post};
use context_delta_harness::evidence::{
    BackendInfo, Evidence, HeaderRecord, QuinnWindows, TurnRecord, to_line,
};
use context_delta_harness::frame::{
    Frame, FrameIo, TAG_ALARM, TAG_BLOB_PUSH, TAG_NACK, TAG_REQ_HEADER, TAG_RESP_CHUNK,
    TAG_RESP_END, TAG_RESP_HEADER, TAG_SUFFIX, TAG_VERIFY, compress_suffix, encode_blob_push,
    parse_json,
};
use context_delta_harness::mesh::{self, EndpointConfig};
use context_delta_harness::now_rfc3339;
use context_delta_harness::protocol::{
    AckedState, AlarmMsg, NackMsg, ReqHeader, RespEndMsg, RespHeaderMsg, hex_vec,
    plan_after_nack,
};
use context_delta_harness::render::{
    canonical_transcript_value, collect_blobs, hex_decode32, referenced_blobs,
};
use context_delta_harness::sse::{assemble_sse, response_message};
use iroh::endpoint::Connection;
use proxenos_context_canon::{
    CanonMsg, canonicalize_request, chain_heads, chain_step, encode_jcs, hex,
};
use serde_json::{Value, json};
use tokio_stream::wrappers::ReceiverStream;

/// Lockstep with this workspace's Cargo.lock resolution (checked at M3
/// kickoff); the evidence header's reproducibility pin.
const IROH_VERSION: &str = "1.0.2";

const MAX_ATTEMPTS: u32 = 3;

struct InitState {
    endpoint: iroh::Endpoint,
    node_addr_file: PathBuf,
    relay_url: Option<iroh::RelayUrl>,
    conn: tokio::sync::Mutex<Option<Connection>>,
    acked: std::sync::Mutex<AckedState>,
    turn: AtomicU64,
    delta: bool,
    zstd: bool,
    verify_every: u64,
    frame_timeout: Duration,
    client_label: String,
    path_label: String,
    link_profile: String,
    // Evidence.
    turns_out: PathBuf,
    jsonl: std::sync::Mutex<Option<std::fs::File>>,
    header: HeaderRecord,
}

impl InitState {
    fn append_turn(&self, rec: TurnRecord) {
        let mut guard = self.jsonl.lock().expect("jsonl lock");
        if guard.is_none() {
            let fresh = !self.turns_out.exists();
            if let Some(dir) = self.turns_out.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let f = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.turns_out)
                .expect("open turns jsonl");
            *guard = Some(f);
            if fresh {
                use std::io::Write;
                let header = Evidence::Header(HeaderRecord {
                    branch_commit: self.header.branch_commit.clone(),
                    iroh_version: self.header.iroh_version.clone(),
                    quinn_windows: self
                        .header
                        .quinn_windows
                        .as_ref()
                        .map(|q| QuinnWindows { stream_rx: q.stream_rx, conn_rx: q.conn_rx }),
                    relay: self.header.relay.clone(),
                    link_profile: self.header.link_profile.clone(),
                    backend: self.header.backend.as_ref().map(|b| BackendInfo {
                        kind: b.kind.clone(),
                        version: b.version.clone(),
                    }),
                    corpus_clients: vec![],
                    direct_block_mechanism: self.header.direct_block_mechanism.clone(),
                });
                let _ = writeln!(guard.as_mut().unwrap(), "{}", to_line(&header));
            }
        }
        use std::io::Write;
        let _ = writeln!(guard.as_mut().unwrap(), "{}", to_line(&Evidence::Turn(rec)));
    }

    /// Get (or re-dial) the node connection. Re-reads the addr file on
    /// every dial — the node's port-0 bind changes across restarts.
    async fn stream(
        &self,
    ) -> anyhow::Result<(iroh::endpoint::SendStream, iroh::endpoint::RecvStream)> {
        let mut guard = self.conn.lock().await;
        if let Some(conn) = guard.as_ref() {
            if let Ok(pair) = conn.open_bi().await {
                return Ok(pair);
            }
            *guard = None; // dead — re-dial below
        }
        let (peer, addrs) = mesh::read_node_addr(&self.node_addr_file)?;
        let conn = mesh::dial(&self.endpoint, peer, &addrs, self.relay_url.as_ref()).await?;
        let pair = conn.open_bi().await?;
        *guard = Some(conn);
        Ok(pair)
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn flag_u64(args: &[String], name: &str, default: u64) -> u64 {
    flag(args, name)
        .map(|v| v.parse().unwrap_or_else(|_| panic!("{name}: not a number")))
        .unwrap_or(default)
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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let fixtures = PathBuf::from(flag(&args, "--fixtures").unwrap_or_else(|| {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../mesh-fixtures")
            .to_string_lossy()
            .into_owned()
    }));
    let device = flag(&args, "--device").unwrap_or_else(|| "initiator".into());
    let listen = flag(&args, "--listen").unwrap_or_else(|| "127.0.0.1:8950".into());

    let cfg = EndpointConfig {
        stream_rx: flag_u64(&args, "--stream-rx", mesh::STREAM_RX),
        conn_rx: flag_u64(&args, "--conn-rx", mesh::CONN_RX),
        idle_ms: flag_u64(&args, "--idle-ms", mesh::IDLE_MS),
        relay_url: flag(&args, "--relay-url").map(|u| u.parse()).transpose()?,
        path_selector: flag(&args, "--force").as_deref() == Some("path-selector"),
    };

    let secret = mesh::load_secret(&fixtures, &device)?;
    let authorized = mesh::load_authorized(&fixtures)?;
    let endpoint = mesh::bind_spike_endpoint(secret, authorized, &cfg).await?;

    let state = Arc::new(InitState {
        node_addr_file: flag(&args, "--node-addr-file")
            .map(PathBuf::from)
            .unwrap_or_else(|| fixtures.join("node.addr")),
        relay_url: cfg.relay_url.clone(),
        conn: tokio::sync::Mutex::new(None),
        acked: std::sync::Mutex::new(AckedState::new(
            flag_u64(&args, "--state-cap-msgs", 100_000) as usize,
        )),
        turn: AtomicU64::new(0),
        delta: flag(&args, "--delta").as_deref() != Some("off"),
        zstd: flag(&args, "--zstd").as_deref() == Some("on"),
        verify_every: flag_u64(&args, "--verify-every", 0),
        frame_timeout: Duration::from_secs(flag_u64(&args, "--frame-timeout-secs", 180)),
        client_label: flag(&args, "--client-label").unwrap_or_else(|| "scripted".into()),
        path_label: flag(&args, "--path-label").unwrap_or_else(|| "direct".into()),
        link_profile: flag(&args, "--link-profile").unwrap_or_else(|| "none".into()),
        turns_out: flag(&args, "--turns-out").map(PathBuf::from).unwrap_or_else(|| {
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../results/M3-turns.jsonl")
                .to_path_buf()
        }),
        jsonl: std::sync::Mutex::new(None),
        header: HeaderRecord {
            branch_commit: branch_commit(),
            iroh_version: Some(IROH_VERSION.into()),
            quinn_windows: Some(QuinnWindows {
                stream_rx: cfg.stream_rx,
                conn_rx: cfg.conn_rx,
            }),
            relay: flag(&args, "--relay-url"),
            link_profile: flag(&args, "--link-profile"),
            backend: Some(BackendInfo {
                kind: flag(&args, "--backend-kind").unwrap_or_else(|| "lmstudio".into()),
                version: flag(&args, "--backend-version").unwrap_or_else(|| "unknown".into()),
            }),
            corpus_clients: vec![],
            // "udp-firewall" on the M5 relay-forced runs (the M1.1 field
            // precedent); absent on local/direct runs.
            direct_block_mechanism: flag(&args, "--direct-block"),
        },
        endpoint,
    });

    eprintln!(
        "initiator: endpoint {}, listening on {listen}, delta {}, zstd {}, verify-every {}, \
         turns -> {}",
        hex(state.endpoint.id().as_bytes()),
        if state.delta { "on" } else { "off" },
        if state.zstd { "on" } else { "off" },
        state.verify_every,
        state.turns_out.display()
    );

    let app = axum::Router::new()
        .route("/v1/chat/completions", post(chat))
        .route("/spike/status", get(status))
        .route("/spike/flush-index", post(flush_index))
        // Multimodal transcripts carry base64-inflated attachments; axum's
        // default 2 MiB body cap 413s a two-image history (found by the M5
        // rehearsal — the repeat-attachment turn carries the image twice).
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(&listen).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn status(State(st): State<Arc<InitState>>) -> axum::Json<Value> {
    let acked = st.acked.lock().expect("acked");
    axum::Json(json!({
        "turns": st.turn.load(Ordering::SeqCst),
        "state_msgs_tracked": acked.state_msgs_tracked(),
        "state_bytes": acked.state_bytes(),
        "head_evictions": acked.head_evictions(),
        "delta": st.delta,
    }))
}

async fn flush_index(State(st): State<Arc<InitState>>) -> &'static str {
    st.acked.lock().expect("acked").flush();
    eprintln!("initiator: acked index FLUSHED (fault injector)");
    "flushed\n"
}

/// Everything one turn accumulates for its evidence record.
struct TurnCtx {
    t0: Instant,
    turn_idx: u64,
    session: String,
    stateless_equiv: u64,
    heads: Vec<[u8; 32]>,
    notes: Vec<String>,
    bytes_sent: u64,
    bytes_recvd: u64,
    blobs_sent: u64,
    blobs_reffed: u64,
    anchor_sent: bool,
    anchor_hit: bool,
    prefix_msgs: u64,
    suffix_msgs: u64,
    ttft_ms: u64,
}

/// The client-facing chat route: canonicalize → split → deliver over the
/// mesh with the retry ladder → stream back → process ack → record.
/// Never reads Authorization/x-api-key (the standing strip).
async fn chat(
    State(st): State<Arc<InitState>>,
    body: Bytes,
) -> Result<Response, StatusCode> {
    let t0 = Instant::now();
    let body_val: Value = serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let canon = canonicalize_request(&body_val).map_err(|_| StatusCode::BAD_REQUEST)?;
    if canon.messages.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let heads = chain_heads(&canon.messages).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let request_head = *heads.last().expect("non-empty");
    let wire_msgs: Vec<Value> = body_val
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    // Blob bytes live for exactly this turn (droppable — the stateless
    // client re-sends them next turn).
    let blob_map = collect_blobs(&wire_msgs);
    let referenced = referenced_blobs(&canon.messages);

    let turn_idx = st.turn.fetch_add(1, Ordering::SeqCst);
    let verify = st.verify_every > 0 && turn_idx % st.verify_every == 0;
    let mut ctx = TurnCtx {
        t0,
        turn_idx,
        session: hex(&canon.messages[0].hash().map_err(|_| StatusCode::BAD_REQUEST)?)[..8]
            .to_string(),
        stateless_equiv: stateless_equiv(&canon.messages, &canon.envelope, &referenced, &blob_map),
        heads: heads.clone(),
        notes: canon.notes.clone(),
        bytes_sent: 0,
        bytes_recvd: 0,
        blobs_sent: 0,
        blobs_reffed: 0,
        anchor_sent: false,
        anchor_hit: false,
        prefix_msgs: 0,
        suffix_msgs: 0,
        ttft_ms: 0,
    };
    if verify {
        ctx.notes.push("verify".into());
    }

    // First-attempt plan.
    let (mut anchor_idx, mut candidates) = if st.delta {
        let split = st.acked.lock().expect("acked").split(&heads);
        (split.anchor_idx, split.candidates)
    } else {
        (None, Vec::new())
    };
    // Blobs to push this attempt: unacked referenced blobs (delta), or all
    // referenced (stateless / terminal rung).
    let mut push: Vec<[u8; 32]> = if st.delta {
        let acked = st.acked.lock().expect("acked");
        referenced
            .iter()
            .filter(|h| !acked.blob_acked(h))
            .copied()
            .collect()
    } else {
        referenced.clone()
    };

    let mut attempt: u32 = 0;
    let mut redialed = false;
    let (mut io, resp_hdr) = loop {
        attempt += 1;
        if attempt > MAX_ATTEMPTS {
            // The guaranteed-terminal rung.
            ctx.notes.push("terminal-rung".into());
            anchor_idx = None;
            candidates.clear();
            push = referenced.clone();
        }
        if attempt > MAX_ATTEMPTS + 1 {
            eprintln!("initiator: turn {turn_idx} failed after terminal rung");
            ctx.notes.push("client-error:502".into());
            record_turn(&st, ctx, None);
            return Err(StatusCode::BAD_GATEWAY);
        }
        if attempt > 1 {
            ctx.notes.push(format!("attempt:{attempt}"));
        }

        let pair = match st.stream().await {
            Ok(p) => p,
            Err(e) => {
                if !redialed {
                    redialed = true;
                    ctx.notes.push(format!("redial: {e}"));
                    attempt -= 1; // a dead connection doesn't consume a rung
                    st.conn.lock().await.take();
                    continue;
                }
                eprintln!("initiator: node unreachable: {e}");
                ctx.notes.push("client-error:502".into());
                record_turn(&st, ctx, None);
                return Err(StatusCode::BAD_GATEWAY);
            }
        };
        let mut io = FrameIo::new(pair.0, pair.1);

        let suffix: &[CanonMsg] = match anchor_idx {
            Some(i) => &canon.messages[i + 1..],
            None => &canon.messages[..],
        };
        let anchor_hex = anchor_idx.map(|i| hex(&heads[i]));
        let push_now: Vec<&[u8; 32]> = push.iter().filter(|h| blob_map.contains_key(*h)).collect();
        let hdr = ReqHeader {
            anchor: anchor_hex,
            request_head: hex(&request_head),
            candidate_anchors: hex_vec(&candidates),
            suffix_count: suffix.len() as u64,
            blob_pushes: push_now.len() as u64,
            zstd: st.zstd && !suffix.is_empty(),
            verify,
            envelope: canon.envelope.clone(),
        };
        if attempt == 1 {
            ctx.anchor_sent = hdr.anchor.is_some();
        }

        let write_result: anyhow::Result<()> = async {
            io.write_json(TAG_REQ_HEADER, &hdr).await?;
            let suffix_jcs = encode_jcs(&canonical_transcript_value(suffix))?;
            let payload = if hdr.zstd {
                compress_suffix(&suffix_jcs)?
            } else {
                suffix_jcs
            };
            io.write_frame(TAG_SUFFIX, &payload).await?;
            for h in &push_now {
                let (media_type, bytes) = &blob_map[*h];
                io.write_frame(TAG_BLOB_PUSH, &encode_blob_push(h, media_type, bytes))
                    .await?;
            }
            if verify {
                io.write_frame(
                    TAG_VERIFY,
                    &encode_jcs(&canonical_transcript_value(&canon.messages))?,
                )
                .await?;
            }
            Ok(())
        }
        .await;
        if let Err(e) = write_result {
            ctx.notes.push(format!("write-failed: {e}"));
            ctx.bytes_sent += io.sent;
            ctx.bytes_recvd += io.recvd;
            st.conn.lock().await.take();
            continue;
        }
        ctx.blobs_sent += push_now.len() as u64;

        // Pre-response phase: RespHeader | Nack | Alarm.
        match tokio::time::timeout(st.frame_timeout, io.read_frame()).await {
            Ok(Ok(Some(Frame { tag: TAG_RESP_HEADER, payload }))) => {
                let rh: RespHeaderMsg = parse_json(&Frame {
                    tag: TAG_RESP_HEADER,
                    payload,
                })
                .map_err(|_| StatusCode::BAD_GATEWAY)?;
                if attempt == 1 && ctx.anchor_sent {
                    ctx.anchor_hit = true;
                }
                ctx.prefix_msgs = anchor_idx.map(|i| i as u64 + 1).unwrap_or(0);
                ctx.suffix_msgs = heads.len() as u64 - ctx.prefix_msgs;
                ctx.blobs_reffed = referenced
                    .iter()
                    .filter(|h| !push.iter().any(|p| p == *h))
                    .count() as u64;
                break (io, rh);
            }
            Ok(Ok(Some(Frame { tag: TAG_NACK, payload }))) => {
                let nack: NackMsg =
                    parse_json(&Frame { tag: TAG_NACK, payload }).map_err(|_| StatusCode::BAD_GATEWAY)?;
                ctx.notes.push(format!(
                    "nack: known={} missing_blobs={}",
                    nack.known_anchor.as_deref().unwrap_or("none"),
                    nack.missing_blobs.len()
                ));
                if !nack.missing_blobs.is_empty() {
                    // Same split, push what the node names.
                    for mb in &nack.missing_blobs {
                        if let Some(h) = hex_decode32(mb) {
                            if !push.contains(&h) {
                                push.push(h);
                            }
                        }
                    }
                } else {
                    match plan_after_nack(&nack, &heads) {
                        Some(idx) => {
                            anchor_idx = Some(idx);
                            candidates.clear();
                        }
                        None => {
                            anchor_idx = None;
                            candidates.clear();
                            push = referenced.clone();
                        }
                    }
                }
                ctx.bytes_sent += io.sent;
                ctx.bytes_recvd += io.recvd;
                continue;
            }
            Ok(Ok(Some(Frame { tag: TAG_ALARM, payload }))) => {
                let alarm: AlarmMsg =
                    parse_json(&Frame { tag: TAG_ALARM, payload }).map_err(|_| StatusCode::BAD_GATEWAY)?;
                eprintln!(
                    "initiator: ALARM from node: {} — {}",
                    alarm.reason, alarm.detail
                );
                ctx.notes.push(format!("alarm: {}", alarm.reason));
                anchor_idx = None;
                candidates.clear();
                push = referenced.clone();
                ctx.bytes_sent += io.sent;
                ctx.bytes_recvd += io.recvd;
                continue;
            }
            other => {
                ctx.notes.push(format!(
                    "pre-response stream failure (attempt {attempt}): {other:?}"
                ));
                ctx.bytes_sent += io.sent;
                ctx.bytes_recvd += io.recvd;
                st.conn.lock().await.take();
                continue;
            }
        }
    };

    // Response phase: forward chunks as they arrive; the client's stream
    // ends only after the ack is processed (evidence-order guarantee).
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(32);
    let status = resp_hdr.status;
    let content_type = resp_hdr.content_type.clone();
    let st2 = st.clone();
    tokio::spawn(async move {
        let mut buf: Vec<u8> = Vec::new();
        let mut end: Option<RespEndMsg> = None;
        loop {
            match tokio::time::timeout(st2.frame_timeout, io.read_frame()).await {
                Ok(Ok(Some(f))) if f.tag == TAG_RESP_CHUNK => {
                    if ctx.ttft_ms == 0 {
                        ctx.ttft_ms = ctx.t0.elapsed().as_millis() as u64;
                    }
                    buf.extend_from_slice(&f.payload);
                    let _ = tx.send(Ok(Bytes::from(f.payload))).await;
                }
                Ok(Ok(Some(f))) if f.tag == TAG_RESP_END => {
                    end = parse_json(&f).ok();
                    break;
                }
                Ok(Ok(Some(f))) => {
                    ctx.notes.push(format!("unexpected tag {} in response", f.tag));
                    break;
                }
                other => {
                    ctx.notes
                        .push(format!("response stream failure: {other:?}"));
                    let _ = tx
                        .send(Err(std::io::Error::other("upstream stream failed")))
                        .await;
                    break;
                }
            }
        }
        ctx.bytes_sent += io.sent;
        ctx.bytes_recvd += io.recvd;

        let mut backend_prefill_ms: Option<u64> = None;
        if let Some(RespEndMsg { ack: Some(ack) }) = &end {
            // Speculative self-check: recompute the expected head from OUR
            // copy of the response.
            let assembled = if content_type.starts_with("text/event-stream") {
                assemble_sse(&buf)
            } else {
                serde_json::from_slice::<Value>(&buf)
                    .map(|v| json!({"stream": false, "body": v}))
                    .unwrap_or_else(|_| json!({"stream": false}))
            };
            let expected_spec = response_message(&assembled)
                .and_then(|m| {
                    proxenos_context_canon::canonicalize_messages(std::slice::from_ref(&m)).ok()
                })
                .and_then(|(msgs, _)| msgs.into_iter().next())
                .and_then(|m| m.hash().ok())
                .map(|h| chain_step(&request_head, &h));
            match (&expected_spec, &ack.speculative_head) {
                (Some(e), Some(a)) if &hex(e) == a => ctx.notes.push("spec-hit".into()),
                (_, None) => ctx.notes.push("spec-none".into()),
                _ => ctx.notes.push("spec-miss".into()),
            }
            backend_prefill_ms = ack
                .backend_stats
                .as_ref()
                .and_then(|s| s.get("time_to_first_token"))
                .and_then(Value::as_f64)
                .map(|s| (s * 1000.0) as u64);

            if st2.delta {
                let spec = ack.speculative_head.as_deref().and_then(hex_decode32);
                let stored: Vec<[u8; 32]> = ack
                    .stored_blobs
                    .iter()
                    .filter_map(|s| hex_decode32(s))
                    .collect();
                let mut acked = st2.acked.lock().expect("acked");
                acked.mark_request_acked(&ctx.heads, spec);
                acked.mark_blobs(&stored);
            }
        } else {
            ctx.notes.push("no-ack".into());
        }

        record_turn(&st2, ctx, backend_prefill_ms);
        drop(tx); // NOW the client's stream ends.
    });

    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, resp_hdr.content_type)
        .body(Body::from_stream(ReceiverStream::new(rx)))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

/// The exact wire cost of this turn at anchor=None (full suffix + every
/// referenced blob pushed), computed without sending — the per-turn
/// stateless-equivalent baseline the wire-savings ratios divide by. NOT the
/// client's HTTP body length (base64/JSON overhead would flatter delta).
fn stateless_equiv(
    msgs: &[CanonMsg],
    envelope: &Value,
    referenced: &[[u8; 32]],
    blob_map: &std::collections::HashMap<[u8; 32], (String, Vec<u8>)>,
) -> u64 {
    let hdr = ReqHeader {
        anchor: None,
        request_head: hex(&[0u8; 32]),
        candidate_anchors: vec![],
        suffix_count: msgs.len() as u64,
        blob_pushes: referenced.len() as u64,
        zstd: false,
        verify: false,
        envelope: envelope.clone(),
    };
    let hdr_len = serde_json::to_vec(&hdr).map(|v| v.len()).unwrap_or(0) as u64;
    let suffix_len = encode_jcs(&canonical_transcript_value(msgs))
        .map(|v| v.len())
        .unwrap_or(0) as u64;
    let blobs_len: u64 = referenced
        .iter()
        .filter_map(|h| blob_map.get(h))
        .map(|(mt, b)| 5 + 32 + 2 + mt.len() as u64 + b.len() as u64)
        .sum();
    (5 + hdr_len) + (5 + suffix_len) + blobs_len
}

fn record_turn(st: &InitState, ctx: TurnCtx, backend_prefill_ms: Option<u64>) {
    let (state_bytes, state_msgs_tracked) = {
        let acked = st.acked.lock().expect("acked");
        (acked.state_bytes(), acked.state_msgs_tracked())
    };
    st.append_turn(TurnRecord {
        ts: now_rfc3339(),
        session: ctx.session,
        turn_idx: ctx.turn_idx,
        client: st.client_label.clone(),
        path: st.path_label.clone(),
        link_profile: st.link_profile.clone(),
        delta_enabled: st.delta,
        anchor_sent: ctx.anchor_sent,
        anchor_hit: ctx.anchor_hit,
        prefix_msgs: ctx.prefix_msgs,
        suffix_msgs: ctx.suffix_msgs,
        bytes_body_stateless_equiv: ctx.stateless_equiv,
        bytes_wire_sent: ctx.bytes_sent,
        bytes_wire_recv: ctx.bytes_recvd,
        blobs_sent: ctx.blobs_sent,
        blobs_reffed: ctx.blobs_reffed,
        zstd: if st.zstd { "on".into() } else { "off".into() },
        state_bytes,
        state_msgs_tracked,
        ttft_ms: ctx.ttft_ms,
        e2e_ms: ctx.t0.elapsed().as_millis() as u64,
        backend_prefill_ms,
        canon_notes: ctx.notes,
    });
}
