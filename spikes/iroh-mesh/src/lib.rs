// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! iroh mesh transport evaluation spike — see docs/spikes/iroh-mesh-transport.md.
//!
//! Throwaway/quarantined: its own workspace root, `publish = false`, outside
//! the main gate. No SPDX header required (the CI `license` job sweeps only
//! `crates/` + `app/src-tauri`), but kept AGPL by the repo default.
//!
//! This module currently holds only compile-time proofs of the two load-bearing
//! iroh 1.0 facts the harness rests on, confirmed against the real 1.0.1 API
//! before the modules are written. They compile iff the facts hold.

pub mod admission;
pub mod allowance;
pub mod ceremony;
pub mod cert;
pub mod compose_keys;
pub mod coord;
pub mod grants;
pub mod m11;
pub mod m14;
pub mod m15;
pub mod m22;
pub mod m24;
pub mod m34;
pub mod m44;
pub mod m55;
pub mod m65;
pub mod m74;
pub mod metrics;
pub mod publish_diff;
pub mod results;
pub mod snapshot;
pub mod transport;
pub mod wire;

use iroh::endpoint::{RecvStream, SendStream};

/// H5 bridge (type-level): iroh's half-streams satisfy tokio's io traits, so
/// `tokio::io::join` yields one `AsyncRead + AsyncWrite + Unpin + Send` stream
/// that the vendored proxd `LengthDelimitedCodec` / `Framed` can ride verbatim.
/// If this compiles, "proxd's frame model rides iroh" is true at the type level.
#[allow(dead_code)]
fn _assert_h5_stream_bridge(recv: RecvStream, send: SendStream) {
    fn is_read<T: tokio::io::AsyncRead + Unpin + Send>(_: &T) {}
    fn is_write<T: tokio::io::AsyncWrite + Unpin + Send>(_: &T) {}
    is_read(&recv);
    is_write(&send);

    let joined = tokio::io::join(recv, send);
    fn is_framed_capable<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send>(_: &T) {}
    is_framed_capable(&joined);
}

/// H1 keystone (type-level): the `after_handshake` hook can reject a connection
/// *after* the TLS handshake (remote `EndpointId` + ALPN known) and *before* any
/// application stream is accepted — the one-way-door interception point.
#[allow(dead_code)]
fn _assert_h1_reject_shape() -> iroh::endpoint::AfterHandshakeOutcome {
    iroh::endpoint::AfterHandshakeOutcome::Reject {
        error_code: 0u32.into(),
        reason: b"unauthorized".to_vec(),
    }
}

/// The gate's spike-pins step runs this package's integration tests, and cargo
/// builds every bin an integration test could name (CARGO_BIN_EXE_*). So every
/// file under `src/bin/` must be declared, and every bin but the two live
/// ceremony tools must sit behind the `harness` feature (operator ruling
/// grant-plane-25), or a historical harness nobody runs could red every PR. An
/// undeclared file is auto-discovered with no gate at all: m15 was.
#[cfg(test)]
mod gate_scope {
    #[test]
    fn every_bin_but_the_ceremony_tools_needs_the_harness_feature() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let manifest: toml::Value =
            toml::from_str(&std::fs::read_to_string(root.join("Cargo.toml")).unwrap()).unwrap();
        let bins = manifest["bin"].as_array().unwrap();
        let mut files: Vec<String> = std::fs::read_dir(root.join("src/bin"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|f| f.ends_with(".rs"))
            .collect();
        files.sort();
        assert!(!files.is_empty());
        for file in &files {
            let path = format!("src/bin/{file}");
            let bin = bins
                .iter()
                .find(|b| b["path"].as_str() == Some(&path))
                .unwrap_or_else(|| panic!("{path} has no [[bin]] entry, so it builds ungated"));
            let name = bin["name"].as_str().unwrap();
            let features: Vec<&str> = bin
                .get("required-features")
                .and_then(|f| f.as_array())
                .map(|f| f.iter().filter_map(|v| v.as_str()).collect())
                .unwrap_or_default();
            if ["mesh-root", "coord-publish"].contains(&name) {
                assert!(
                    features.is_empty(),
                    "{name} is a live ceremony tool: no gate"
                );
            } else {
                assert_eq!(features, ["harness"], "{name} must need --features harness");
            }
        }
    }
}
