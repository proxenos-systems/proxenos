// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! node — the serving side of the spike delta protocol (milestone 3).
//!
//! Spike-ALPN handler → RAM transcript/blob stores → reconstruct → render →
//! backend forward → speculative extension + ack. Per the delta-transport
//! contract: the node holds transcript bytes keyed by chain hash (LRU+TTL —
//! the PRD's named NEW at-rest surface, SYNTHETIC conversations only), acks
//! only on successful completion (ack ⇒ reconstructable), serves ANY
//! acked-prefix anchor (parent-pointer store), and accepts anchor + EMPTY
//! suffix (regenerate is an exact replay — both M2-bound).
//!
//! Fault surface (milestone 4, loopback debug HTTP): `/spike/status`,
//! `/spike/flush-store`, `/spike/flush-blobs`, `/spike/arm-fault`
//! (`{"kind":"drop_mid_stream","after_chunks":N}` — a one-shot QUIC stream
//! reset mid-response).
//!
//! Usage:
//!   cargo run --bin node -- [--fixtures mesh-fixtures] [--device node]
//!     [--backend http://127.0.0.1:1234] [--backend-flavor openai|native]
//!     [--addr-file <fixtures>/node.addr] [--debug-listen 127.0.0.1:8951]
//!     [--advertise-ip 127.0.0.1] [--store-cap 100000] [--store-ttl-secs 3600]
//!     [--blob-cap-bytes 268435456] [--blob-ttl-secs 3600] [--idle-ms 5000]
//!     [--stream-rx 65536] [--conn-rx 262144] [--relay-url <url>]
//!     [--force path-selector]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use context_delta_harness::frame::{
    FrameIo, TAG_ALARM, TAG_BLOB_PUSH, TAG_NACK, TAG_REQ_HEADER, TAG_RESP_CHUNK, TAG_RESP_END,
    TAG_RESP_HEADER, TAG_SUFFIX, TAG_VERIFY, decode_blob_push, decompress_suffix, parse_json,
};
use context_delta_harness::mesh::{self, EndpointConfig};
use context_delta_harness::protocol::{
    AckMsg, AlarmMsg, NackMsg, ReqHeader, RespEndMsg, RespHeaderMsg,
};
use context_delta_harness::render::{
    canonical_transcript_value, hex_decode32, parse_canonical_transcript, referenced_blobs,
    render_transcript,
};
use context_delta_harness::sse::{assemble_sse, response_message};
use context_delta_harness::store::{BlobStore, TranscriptStore};
use futures_util::StreamExt;
use proxenos_context_canon::{
    CanonMsg, canonicalize_messages, chain_heads, chain_step, encode_jcs, hex,
};
use serde_json::{Value, json};

/// Request-phase frame-read timeout (the response phase gets its own,
/// generous one — the backend is an LLM).
const REQ_FRAME_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(serde::Deserialize, Clone)]
struct ArmedFault {
    kind: String,
    after_chunks: u64,
}

struct NodeState {
    transcripts: std::sync::Mutex<TranscriptStore>,
    blobs: std::sync::Mutex<BlobStore>,
    http: reqwest::Client,
    backend: String,
    backend_flavor: String, // "openai" | "native"
    armed_fault: std::sync::Mutex<Option<ArmedFault>>,
    turns_served: AtomicU64,
    nacks_sent: AtomicU64,
    alarms: AtomicU64,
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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let fixtures = PathBuf::from(flag(&args, "--fixtures").unwrap_or_else(|| {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../mesh-fixtures")
            .to_string_lossy()
            .into_owned()
    }));
    let device = flag(&args, "--device").unwrap_or_else(|| "node".into());
    let addr_file = flag(&args, "--addr-file")
        .map(PathBuf::from)
        .unwrap_or_else(|| fixtures.join("node.addr"));
    let debug_listen = flag(&args, "--debug-listen").unwrap_or_else(|| "127.0.0.1:8951".into());
    let advertise_ip: std::net::IpAddr = flag(&args, "--advertise-ip")
        .unwrap_or_else(|| "127.0.0.1".into())
        .parse()?;

    let cfg = EndpointConfig {
        stream_rx: flag_u64(&args, "--stream-rx", mesh::STREAM_RX),
        conn_rx: flag_u64(&args, "--conn-rx", mesh::CONN_RX),
        idle_ms: flag_u64(&args, "--idle-ms", mesh::IDLE_MS),
        relay_url: flag(&args, "--relay-url").map(|u| u.parse()).transpose()?,
        path_selector: flag(&args, "--force").as_deref() == Some("path-selector"),
    };

    let state = Arc::new(NodeState {
        transcripts: std::sync::Mutex::new(TranscriptStore::new(
            flag_u64(&args, "--store-cap", 100_000) as usize,
            Duration::from_secs(flag_u64(&args, "--store-ttl-secs", 3600)),
        )),
        blobs: std::sync::Mutex::new(BlobStore::new(
            flag_u64(&args, "--blob-cap-bytes", 256 * 1024 * 1024) as usize,
            Duration::from_secs(flag_u64(&args, "--blob-ttl-secs", 3600)),
        )),
        http: reqwest::Client::new(),
        backend: flag(&args, "--backend").unwrap_or_else(|| "http://127.0.0.1:1234".into()),
        backend_flavor: flag(&args, "--backend-flavor").unwrap_or_else(|| "openai".into()),
        armed_fault: std::sync::Mutex::new(None),
        turns_served: AtomicU64::new(0),
        nacks_sent: AtomicU64::new(0),
        alarms: AtomicU64::new(0),
    });

    let secret = mesh::load_secret(&fixtures, &device)?;
    let authorized = mesh::load_authorized(&fixtures)?;
    let endpoint = mesh::bind_spike_endpoint(secret, authorized, &cfg).await?;
    mesh::write_node_addr(&addr_file, &endpoint, advertise_ip)?;
    eprintln!(
        "node: endpoint {} on {:?} (ALPN {}), backend {} ({}), addr file {}",
        hex(endpoint.id().as_bytes()),
        endpoint.bound_sockets(),
        String::from_utf8_lossy(mesh::SPIKE_ALPN),
        state.backend,
        state.backend_flavor,
        addr_file.display()
    );

    // The loopback debug/fault surface (spike-only; not proxd).
    {
        let state = state.clone();
        let listener = tokio::net::TcpListener::bind(&debug_listen).await?;
        eprintln!("node: debug listener on {debug_listen}");
        tokio::spawn(async move {
            let app = axum::Router::new()
                .route("/spike/status", get(debug_status))
                .route("/spike/flush-store", post(debug_flush_store))
                .route("/spike/flush-blobs", post(debug_flush_blobs))
                .route("/spike/arm-fault", post(debug_arm_fault))
                .with_state(state);
            let _ = axum::serve(listener, app).await;
        });
    }

    while let Some(incoming) = endpoint.accept().await {
        let state = state.clone();
        tokio::spawn(async move {
            let conn = match incoming.await {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("node: incoming failed: {e}");
                    return;
                }
            };
            loop {
                match conn.accept_bi().await {
                    Ok((send, recv)) => {
                        let state = state.clone();
                        tokio::spawn(async move {
                            if let Err(e) = handle_turn(state, send, recv).await {
                                eprintln!("node: turn error: {e}");
                            }
                        });
                    }
                    Err(_) => break, // connection closed/idle — normal
                }
            }
        });
    }
    Ok(())
}

async fn debug_status(State(s): State<Arc<NodeState>>) -> axum::Json<Value> {
    let t = s.transcripts.lock().expect("transcripts");
    let b = s.blobs.lock().expect("blobs");
    axum::Json(json!({
        "transcript_entries": t.len(),
        "transcript_counters": t.counters,
        "blob_entries": b.len(),
        "blob_bytes": b.bytes_held(),
        "blob_counters": b.counters,
        "turns_served": s.turns_served.load(Ordering::SeqCst),
        "nacks_sent": s.nacks_sent.load(Ordering::SeqCst),
        "alarms": s.alarms.load(Ordering::SeqCst),
    }))
}

async fn debug_flush_store(State(s): State<Arc<NodeState>>) -> &'static str {
    s.transcripts.lock().expect("transcripts").flush();
    eprintln!("node: transcript store FLUSHED (fault injector)");
    "flushed\n"
}

async fn debug_flush_blobs(State(s): State<Arc<NodeState>>) -> &'static str {
    s.blobs.lock().expect("blobs").flush();
    eprintln!("node: blob store FLUSHED (fault injector)");
    "flushed\n"
}

async fn debug_arm_fault(
    State(s): State<Arc<NodeState>>,
    body: axum::body::Bytes,
) -> Result<&'static str, StatusCode> {
    let fault: ArmedFault =
        serde_json::from_slice(&body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if fault.kind != "drop_mid_stream" {
        return Err(StatusCode::BAD_REQUEST);
    }
    eprintln!(
        "node: fault ARMED: {} after {} chunks (one-shot)",
        fault.kind, fault.after_chunks
    );
    *s.armed_fault.lock().expect("fault") = Some(fault);
    Ok("armed\n")
}

async fn timed<T, F: std::future::Future<Output = std::io::Result<T>>>(
    dur: Duration,
    fut: F,
) -> anyhow::Result<T> {
    Ok(tokio::time::timeout(dur, fut)
        .await
        .map_err(|_| anyhow::anyhow!("frame read timed out"))??)
}

/// One turn on one bi-stream: request frames → resolve → forward → respond.
async fn handle_turn(
    state: Arc<NodeState>,
    send: iroh::endpoint::SendStream,
    recv: iroh::endpoint::RecvStream,
) -> anyhow::Result<()> {
    let mut io = FrameIo::new(send, recv);

    // --- Request phase -----------------------------------------------------
    let hdr_frame = timed(REQ_FRAME_TIMEOUT, io.expect_frame(TAG_REQ_HEADER)).await?;
    let hdr: ReqHeader = parse_json(&hdr_frame)?;

    let suffix_frame = timed(REQ_FRAME_TIMEOUT, io.expect_frame(TAG_SUFFIX)).await?;
    let suffix_bytes = if hdr.zstd {
        decompress_suffix(&suffix_frame.payload)?
    } else {
        suffix_frame.payload
    };
    let suffix_val: Value = serde_json::from_slice(&suffix_bytes)?;
    let suffix = parse_canonical_transcript(&suffix_val)
        .ok_or_else(|| anyhow::anyhow!("malformed canonical suffix"))?;
    if suffix.len() as u64 != hdr.suffix_count {
        anyhow::bail!(
            "suffix_count mismatch: header {} vs payload {}",
            hdr.suffix_count,
            suffix.len()
        );
    }

    let mut pushed: Vec<[u8; 32]> = Vec::new();
    for _ in 0..hdr.blob_pushes {
        let f = timed(REQ_FRAME_TIMEOUT, io.expect_frame(TAG_BLOB_PUSH)).await?;
        let (hash, media_type, bytes) = decode_blob_push(&f.payload)?;
        // Content addressing is verified at ingest — a corrupt push must
        // not poison the store.
        if *blake3::hash(&bytes).as_bytes() != hash {
            anyhow::bail!("blob push hash mismatch");
        }
        state
            .blobs
            .lock()
            .expect("blobs")
            .insert(hash, media_type, bytes);
        pushed.push(hash);
    }

    let verify_payload = if hdr.verify {
        Some(timed(REQ_FRAME_TIMEOUT, io.expect_frame(TAG_VERIFY)).await?.payload)
    } else {
        None
    };

    // --- Anchor resolution --------------------------------------------------
    let prefix: Vec<CanonMsg> = match &hdr.anchor {
        None => Vec::new(),
        Some(anchor_hex) => {
            let anchor = hex_decode32(anchor_hex)
                .ok_or_else(|| anyhow::anyhow!("malformed anchor hex"))?;
            let reconstructed = state
                .transcripts
                .lock()
                .expect("transcripts")
                .reconstruct(&anchor);
            match reconstructed {
                Some(msgs) => msgs,
                None => {
                    // Anchor miss: name the newest candidate we can still
                    // fully reconstruct — the initiator re-splits there.
                    let known = {
                        let mut t = state.transcripts.lock().expect("transcripts");
                        hdr.candidate_anchors
                            .iter()
                            .filter_map(|c| hex_decode32(c))
                            .find(|c| t.reconstruct(c).is_some())
                    };
                    state.nacks_sent.fetch_add(1, Ordering::SeqCst);
                    io.write_json(
                        TAG_NACK,
                        &NackMsg {
                            known_anchor: known.as_ref().map(hex),
                            missing_blobs: vec![],
                        },
                    )
                    .await?;
                    io.finish().await?;
                    return Ok(());
                }
            }
        }
    };

    let full: Vec<CanonMsg> = prefix.iter().cloned().chain(suffix.iter().cloned()).collect();
    if full.is_empty() {
        anyhow::bail!("empty transcript (no anchor, no suffix)");
    }

    // --- Per-turn integrity check (every turn, 32 bytes of header) ----------
    let heads = chain_heads(&full)?;
    let request_head = hex_decode32(&hdr.request_head)
        .ok_or_else(|| anyhow::anyhow!("malformed request_head hex"))?;
    if *heads.last().expect("non-empty") != request_head {
        state.alarms.fetch_add(1, Ordering::SeqCst);
        io.write_json(
            TAG_ALARM,
            &AlarmMsg {
                reason: "request_head_mismatch".into(),
                detail: format!(
                    "spliced head {} != header {}",
                    hex(heads.last().expect("non-empty")),
                    hdr.request_head
                ),
            },
        )
        .await?;
        io.finish().await?;
        return Ok(());
    }

    // --- Verification turn (the G3 oracle) — fail loud, never ack -----------
    if let Some(vp) = &verify_payload {
        let ours = encode_jcs(&canonical_transcript_value(&full))?;
        if &ours != vp {
            state.alarms.fetch_add(1, Ordering::SeqCst);
            io.write_json(
                TAG_ALARM,
                &AlarmMsg {
                    reason: "verification_divergence".into(),
                    detail: format!(
                        "reconstruction {} bytes vs verify payload {} bytes",
                        ours.len(),
                        vp.len()
                    ),
                },
            )
            .await?;
            io.finish().await?;
            return Ok(());
        }
    }

    // --- Blob availability over the WHOLE transcript (an anchor hit can
    // still miss an evicted prefix blob) ------------------------------------
    let referenced = referenced_blobs(&full);
    let missing = state.blobs.lock().expect("blobs").missing_of(&referenced);
    if !missing.is_empty() {
        state.nacks_sent.fetch_add(1, Ordering::SeqCst);
        io.write_json(
            TAG_NACK,
            &NackMsg {
                known_anchor: hdr.anchor.clone(),
                missing_blobs: missing.iter().map(hex).collect(),
            },
        )
        .await?;
        io.finish().await?;
        return Ok(());
    }

    // --- Render + forward ----------------------------------------------------
    let render_result = {
        let mut blobs = state.blobs.lock().expect("blobs");
        render_transcript(&full, |h| blobs.get(h))
    };
    let rendered = match render_result {
        Ok(r) => r,
        Err(missing) => {
            // Evicted between scan and render — same degradation path.
            state.nacks_sent.fetch_add(1, Ordering::SeqCst);
            io.write_json(
                TAG_NACK,
                &NackMsg {
                    known_anchor: hdr.anchor.clone(),
                    missing_blobs: missing.iter().map(hex).collect(),
                },
            )
            .await?;
            io.finish().await?;
            return Ok(());
        }
    };

    let mut body = hdr.envelope.clone();
    body.as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("envelope not an object"))?
        .insert("messages".into(), Value::Array(rendered));

    let backend_path = match state.backend_flavor.as_str() {
        "native" => "/api/v0/chat/completions",
        _ => "/v1/chat/completions",
    };
    let upstream = state
        .http
        .post(format!("{}{backend_path}", state.backend))
        .json(&body)
        .send()
        .await;

    let upstream = match upstream {
        Ok(u) => u,
        Err(e) => {
            io.write_json(
                TAG_RESP_HEADER,
                &RespHeaderMsg {
                    status: 502,
                    content_type: "application/json".into(),
                },
            )
            .await?;
            io.write_frame(
                TAG_RESP_CHUNK,
                json!({"error": format!("backend: {e}")}).to_string().as_bytes(),
            )
            .await?;
            io.write_json(TAG_RESP_END, &RespEndMsg { ack: None }).await?;
            io.finish().await?;
            return Ok(());
        }
    };

    let status = upstream.status().as_u16();
    let content_type = upstream
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/json")
        .to_string();
    io.write_json(TAG_RESP_HEADER, &RespHeaderMsg { status, content_type: content_type.clone() })
        .await?;

    // Stream the body through as RespChunks, teeing for assembly. The armed
    // mid-stream fault fires here: a LOUD stream reset, never a silent stop.
    let armed = state.armed_fault.lock().expect("fault").take();
    let mut buf: Vec<u8> = Vec::new();
    let mut chunks_sent: u64 = 0;
    let mut stream = upstream.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                eprintln!("node: backend stream error: {e}");
                // Backend died mid-stream: reset our side too — the
                // initiator's failover semantics are its own problem.
                let _ = io.send_mut().reset(iroh::endpoint::VarInt::from_u32(66));
                return Ok(());
            }
        };
        if let Some(f) = &armed {
            if chunks_sent >= f.after_chunks {
                eprintln!(
                    "node: FAULT firing: drop_mid_stream after {chunks_sent} chunks (reset 77)"
                );
                let _ = io.send_mut().reset(iroh::endpoint::VarInt::from_u32(77));
                return Ok(()); // no store insert, no ack
            }
        }
        buf.extend_from_slice(&chunk);
        if io.write_frame(TAG_RESP_CHUNK, &chunk).await.is_err() {
            // Client went away mid-response: abort the backend read; the
            // turn was never completed, so nothing is stored or acked.
            return Ok(());
        }
        chunks_sent += 1;
    }

    // --- Success path: store + speculative extension + ack -------------------
    let ack = if (200..300).contains(&status) {
        {
            let mut t = state.transcripts.lock().expect("transcripts");
            let start = full.len() - suffix.len();
            for g in start..full.len() {
                let parent = if g == 0 { None } else { Some(heads[g - 1]) };
                t.insert(heads[g], full[g].clone(), parent);
            }
        }

        // Speculative extension: canonicalize our own completed response
        // and extend the chain. Standalone canonicalization matches
        // in-context (assistant tool_calls carry no ordinals in canonical
        // form) — the echo question is whether the CLIENT sends back what
        // canonicalizes to this same message (H1, answered per-turn by the
        // initiator's spec-hit marker).
        let assembled = if content_type.starts_with("text/event-stream") {
            assemble_sse(&buf)
        } else {
            serde_json::from_slice::<Value>(&buf)
                .map(|v| json!({"stream": false, "body": v}))
                .unwrap_or_else(|_| json!({"stream": false}))
        };
        let backend_stats = assembled
            .pointer("/body/stats")
            .cloned()
            .filter(|s| !s.is_null());
        let speculative_head = response_message(&assembled).and_then(|wire_msg| {
            let (msgs, _) = canonicalize_messages(std::slice::from_ref(&wire_msg)).ok()?;
            let assistant = msgs.into_iter().next()?;
            let spec = chain_step(&request_head, &assistant.hash().ok()?);
            state.transcripts.lock().expect("transcripts").insert(
                spec,
                assistant,
                Some(request_head),
            );
            Some(spec)
        });

        let stored_blobs: Vec<String> = {
            let b = state.blobs.lock().expect("blobs");
            let missing = b.missing_of(&referenced);
            referenced
                .iter()
                .filter(|h| !missing.contains(h))
                .map(|h| hex(h))
                .collect()
        };

        state.turns_served.fetch_add(1, Ordering::SeqCst);
        let _ = pushed; // pushed hashes are a subset of stored_blobs
        Some(AckMsg {
            request_head: hdr.request_head.clone(),
            speculative_head: speculative_head.as_ref().map(hex),
            stored_blobs,
            backend_stats,
        })
    } else {
        None
    };

    io.write_json(TAG_RESP_END, &RespEndMsg { ack }).await?;
    io.finish().await?;
    Ok(())
}
