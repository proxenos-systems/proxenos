// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Case 4: a key pair made on the joining machine with NO root installed,
//! carried through a certificate and an envelope, works exactly as a
//! provisioned one. Case 5's Rust half: the eight key-binding words for that
//! pair, from the library and from the daemon's own log line, against the
//! committed vectors.
//!
//! The joining machine's keys are made in a state directory that holds no
//! root and no snapshot: the transport key through the loader proxd itself
//! uses (`load_or_create_transport_key`), the capability key by the spike's
//! stand-in for J2's generator (32 bytes from the OS, written in proxd's own
//! keyfile format: 64 hex characters, mode 0600, created exclusively). Only
//! then is a root generated, the certificate minted over the two public keys,
//! and the snapshot signed.
//!
//! Two real proxd runs (each binds its mesh UDP socket on ALL interfaces,
//! gated only by admission, for the run; every set names throwaway keys
//! only): the joining machine's own daemon, which must LOAD the seat-made key
//! and print its words; and a serving seat that must SERVE an envelope the
//! seat-made key signed, beside a provisioned member's envelope (control) and
//! a refusal (an unattested key naming the same issuer).
//!
//! `vectors/join-pair.json` is the pair this test made on its recorded run
//! (`JOIN_SPIKE_WRITE_PAIR=1` writes it); the Swift half reads it.

mod common;

use std::io::{Read as _, Write as _};
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use common::*;
use prost::Message as _;
use proxenos_capabilities::CapabilityGrant;
use proxenos_ipc::MeshTransport as _;
use proxenos_mesh::a2a::{A2aRequest, A2aResponse, a2a_request, a2a_response};
use proxenos_mesh::coord::{read_frame, write_frame};
use proxenos_mesh::{A2A_ALPN, load_or_create_transport_key};
use proxenos_mesh_cert::{
    CapabilityEnvelope, CapabilityEnvelopePayload, CapabilityKey, MeshRoot,
    key_binding_confirmation_words, mint_envelope,
};
use proxenos_proto::ipc::QueryAuditLogRequest;

const SEAT: &str = "00000000-0000-4000-8000-0000000000b0";
const JOINER: &str = "00000000-0000-4000-8000-0000000000f1";
const PROVISIONED: &str = "00000000-0000-4000-8000-0000000000a1";
const SEAT_SEED: [u8; 32] = [0xb0; 32];
const PROVISIONED_SEED: [u8; 32] = [0xa1; 32];

fn vectors_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("vectors")
}

/// The spike's stand-in for J2's generator: a fresh seed from the OS, in
/// proxd's keyfile format, created exclusively at 0600.
fn generate_capability_keyfile(path: &Path) -> CapabilityKey {
    let mut seed = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut seed))
        .expect("read the OS's randomness");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .expect("create the keyfile");
    file.write_all(hex(&seed).as_bytes()).expect("write");
    CapabilityKey::from_seed(&seed)
}

fn write_seed_keyfile(path: &Path, seed: &[u8; 32]) {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .expect("create");
    file.write_all(hex(seed).as_bytes()).expect("write");
}

fn envelope(key: &CapabilityKey, issuer: &str) -> CapabilityEnvelope {
    mint_envelope(
        key,
        CapabilityEnvelopePayload {
            format_version: 0,
            grant_payload: proxenos_capabilities::encode_grant(&CapabilityGrant::SystemMetadata),
            issuer_device_uuid: issuer.to_string(),
            audience_device_uuid: SEAT.to_string(),
            issued_at_unix: now_unix() - 60,
            expires_at_unix: now_unix() + 3600,
            on_behalf_of_session: "00000000-0000-4000-8000-00000000002a".to_string(),
        },
    )
    .expect("mint the envelope")
}

async fn present(
    conn: &dyn proxenos_ipc::MeshConn,
    env: CapabilityEnvelope,
) -> anyhow::Result<A2aResponse> {
    let mut stream = conn.open_stream().await?;
    write_frame(
        &mut stream,
        &A2aRequest {
            envelope: Some(env),
            op: Some(a2a_request::Op::QueryAudit(QueryAuditLogRequest {
                since_sequence: None,
                limit: 50,
                event_kind_filter: String::new(),
            })),
        },
    )
    .await?;
    Ok(tokio::time::timeout(PATIENCE, read_frame(&mut stream)).await??)
}

fn verdict(r: &A2aResponse) -> String {
    match &r.body {
        Some(a2a_response::Body::QueryAudit(q)) => format!(
            "SERVED ({} entries from {})",
            q.response.as_ref().map(|x| x.entries.len()).unwrap_or(0),
            q.origin_device_uuid
        ),
        Some(a2a_response::Body::Refused(x)) => format!("refused: {}", x.reason),
        other => format!("other: {other:?}"),
    }
}

/// The words the daemon printed on its `capability key loaded` line.
fn logged_words(log: &str) -> Option<(String, String)> {
    let line = log.lines().find(|l| l.contains("capability key loaded"))?;
    let field = |k: &str| {
        line.split_whitespace()
            .find_map(|t| t.strip_prefix(&format!("{k}=")))
            .map(str::to_owned)
    };
    Some((field("capability_pub")?, field("key_binding_words")?))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pair_made_with_no_root_installed_loads_certifies_and_signs_like_a_provisioned_one() {
    capture_logs();
    // --- The joining machine makes its keys: no root, no snapshot. ---
    let joiner_state = private_dir();
    let mesh = joiner_state.path().join("mesh");
    std::fs::create_dir(&mesh).unwrap();
    std::fs::set_permissions(&mesh, std::fs::Permissions::from_mode(0o700)).unwrap();
    let no_root_before =
        !mesh.join("root-pub.sec1").exists() && !mesh.join("snapshot.bin").exists();
    let joiner_transport = load_or_create_transport_key(&mesh.join("transport.key")).unwrap();
    let joiner_cap = generate_capability_keyfile(&mesh.join("capability.key"));
    let joiner_id = joiner_transport.endpoint_id();
    let joiner_cap_pub = joiner_cap.public_bytes();
    let modes = (
        std::fs::metadata(mesh.join("transport.key"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        std::fs::metadata(mesh.join("capability.key"))
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
    );
    assert!(no_root_before, "the keys were made with no root installed");
    let words = key_binding_confirmation_words(&joiner_id, &joiner_cap_pub);

    // The keyfile as written (proxd's loader is not exported; run 1 below is
    // proxd itself loading it). Read back, it is the same key.
    let text = std::fs::read_to_string(mesh.join("capability.key")).unwrap();
    let seed: [u8; 32] = (0..32)
        .map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap())
        .collect::<Vec<u8>>()
        .try_into()
        .unwrap();
    let reloaded = CapabilityKey::from_seed(&seed);
    assert_eq!(reloaded.public_bytes(), joiner_cap_pub);
    assert_eq!(text.len(), 64, "64 hex characters, no newline");

    // --- Only now: a root, the certificates, the snapshot. ---
    let root = MeshRoot::generate();
    let seat_state = private_dir();
    let seat_mesh = seat_state.path().join("mesh");
    std::fs::create_dir(&seat_mesh).unwrap();
    std::fs::set_permissions(&seat_mesh, std::fs::Permissions::from_mode(0o700)).unwrap();
    let seat_id = load_or_create_transport_key(&seat_mesh.join("transport.key"))
        .unwrap()
        .endpoint_id();
    write_seed_keyfile(&seat_mesh.join("capability.key"), &SEAT_SEED);
    let prov_dir = tempfile::TempDir::new().unwrap();
    let prov_key = load_or_create_transport_key(&prov_dir.path().join("transport.key")).unwrap();
    let prov_cap = CapabilityKey::from_seed(&PROVISIONED_SEED);
    let certs: Vec<_> = [
        member(
            seat_id,
            SEAT,
            CapabilityKey::from_seed(&SEAT_SEED).public_bytes().to_vec(),
        ),
        member(joiner_id, JOINER, joiner_cap_pub.to_vec()),
        member(
            prov_key.endpoint_id(),
            PROVISIONED,
            prov_cap.public_bytes().to_vec(),
        ),
    ]
    .into_iter()
    .map(|p| root.mint(p).expect("mint"))
    .collect();
    let snapshot = root.sign_snapshot(1, &certs, &[]).unwrap().encode_to_vec();
    let set = set_from(&snapshot, &root.root_public_sec1());

    // --- Run 1: the joining machine's own daemon loads the seat-made key. ---
    std::fs::write(mesh.join("root-pub.sec1"), root.root_public_sec1()).unwrap();
    std::fs::write(mesh.join("snapshot.bin"), &snapshot).unwrap();
    std::fs::write(joiner_state.path().join("config.toml"), MESH_BASE).unwrap();
    let mut joiner_proxd = spawn_proxd(joiner_state, &[]);
    assert!(
        joiner_proxd
            .wait_for("mesh_started", Duration::from_secs(60))
            .await
            .unwrap()
    );
    let joiner_log = joiner_proxd.printed();
    let (logged_pub, logged) = logged_words(&joiner_log).expect("a capability key loaded line");
    let started = joiner_log
        .lines()
        .find(|l| l.contains("mesh_started"))
        .unwrap_or("")
        .chars()
        .take(260)
        .collect::<String>();
    joiner_proxd.stop().await;

    // --- Run 2: a serving seat; the seat-made key's envelope is served. ---
    std::fs::write(seat_mesh.join("root-pub.sec1"), root.root_public_sec1()).unwrap();
    std::fs::write(seat_mesh.join("snapshot.bin"), &snapshot).unwrap();
    std::fs::write(seat_state.path().join("config.toml"), MESH_BASE).unwrap();
    let mut seat_proxd = spawn_proxd(seat_state, &[]);
    assert!(
        seat_proxd
            .wait_for("mesh_started", Duration::from_secs(60))
            .await
            .unwrap()
    );
    let seat_addr = std::net::SocketAddr::from(([127, 0, 0, 1], seat_proxd.udp_port().unwrap()));

    let joiner_t = proxenos_mesh::endpoint::bind_endpoint_local(
        &joiner_transport,
        vec![A2A_ALPN.to_vec()],
        Arc::new(RwLock::new(set.clone())),
    )
    .await
    .unwrap();
    let prov_t = proxenos_mesh::endpoint::bind_endpoint_local(
        &prov_key,
        vec![A2A_ALPN.to_vec()],
        Arc::new(RwLock::new(set.clone())),
    )
    .await
    .unwrap();
    let jc = joiner_t
        .dial(seat_id, &[seat_addr], A2A_ALPN)
        .await
        .unwrap();
    let pc = prov_t.dial(seat_id, &[seat_addr], A2A_ALPN).await.unwrap();
    let r_joiner = present(jc.as_ref(), envelope(&reloaded, JOINER))
        .await
        .unwrap();
    let r_prov = present(pc.as_ref(), envelope(&prov_cap, PROVISIONED))
        .await
        .unwrap();
    let r_forged = present(jc.as_ref(), envelope(&CapabilityKey::generate(), JOINER))
        .await
        .unwrap();
    seat_proxd.stop().await;

    let pair_json = serde_json::json!({
        "note": "A pair made by the join-ceremony spike's case 4 with no root installed (transport key via proxd's loader; capability seed from the OS). Public keys only.",
        "endpoint_id_hex": hex(&joiner_id),
        "capability_pubkey_hex": hex(&joiner_cap_pub),
        "words": words,
    });
    show(
        "case 4/5 the seat-made pair",
        &format!(
            "made with no root installed={no_root_before}\nkeyfile modes transport={:o} capability={:o}\n\
             endpoint_id={}\ncapability_pub={}\nlibrary words={words}\n\
             daemon line: capability_pub={logged_pub} key_binding_words={logged}\n{started}\n\
             served, seat-made key (issuer {JOINER})={}\nserved, provisioned key (issuer {PROVISIONED}, control)={}\n\
             an unattested key naming {JOINER}={}",
            modes.0,
            modes.1,
            hex(&joiner_id),
            hex(&joiner_cap_pub),
            verdict(&r_joiner),
            verdict(&r_prov),
            verdict(&r_forged)
        ),
    );
    if std::env::var_os("JOIN_SPIKE_WRITE_PAIR").is_some() {
        std::fs::create_dir_all(vectors_dir()).unwrap();
        std::fs::write(
            vectors_dir().join("join-pair.json"),
            serde_json::to_string_pretty(&pair_json).unwrap() + "\n",
        )
        .unwrap();
    }

    assert_eq!(modes, (0o600, 0o600));
    assert_eq!(
        logged_pub,
        hex(&joiner_cap_pub),
        "the daemon loaded THIS key"
    );
    assert_eq!(logged, words, "the daemon's words are the library's");
    assert!(started.contains("members=3"));
    assert!(
        verdict(&r_joiner).starts_with("SERVED"),
        "the seat-made key's envelope is served"
    );
    assert!(
        verdict(&r_prov).starts_with("SERVED"),
        "control: the provisioned key's"
    );
    assert!(
        verdict(&r_forged).starts_with("refused"),
        "a key the cert does not attest is refused"
    );
}

/// Case 5's Rust half: the committed pair's words, and every committed
/// key-binding vector, from the library.
#[test]
fn the_committed_pair_and_vectors_render_their_words() {
    let pair: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(vectors_dir().join("join-pair.json"))
            .expect("vectors/join-pair.json (written by the recorded case-4 run)"),
    )
    .unwrap();
    let arr = |k: &str, v: &serde_json::Value| -> [u8; 32] {
        let s = v[k].as_str().unwrap();
        let bytes: Vec<u8> = (0..32)
            .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        bytes.try_into().unwrap()
    };
    let got = key_binding_confirmation_words(
        &arr("endpoint_id_hex", &pair),
        &arr("capability_pubkey_hex", &pair),
    );
    assert_eq!(
        got,
        pair["words"].as_str().unwrap(),
        "the pair file's words"
    );

    let vectors: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../crates/proxenos-mesh-cert/tests/vectors/confirmation-words-keybinding-v1.json",
        ))
        .unwrap(),
    )
    .unwrap();
    let mut n = 0;
    for v in vectors["vectors"].as_array().unwrap() {
        let w = key_binding_confirmation_words(
            &arr("endpoint_id_hex", v),
            &arr("capability_pubkey_hex", v),
        );
        assert_eq!(w, v["words"].as_str().unwrap());
        n += 1;
    }
    println!("pair words {got}; {n} committed key-binding vectors equal");
    assert_eq!(n, 5, "the committed file holds five vectors");
}
