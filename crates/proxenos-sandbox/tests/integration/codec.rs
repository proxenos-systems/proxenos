// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Codec round-trip tests: every variant of `SandboxSpec` /
//! `Mount` / `EnvValue` / `NetworkingMode` / `SandboxKindRequest`
//! plus the discriminant-string helpers for `SandboxKind` and
//! `TerminationReason`.
//!
//! The proto encoding (`proto/sandbox.proto`) and the
//! discriminant strings are append-only invariants — these tests
//! defend against a regression that would silently re-tag, drop,
//! or rename a variant between milestones.

use proxenos_capabilities::CredentialOperation;
use proxenos_sandbox::codec::{
    decode_features, decode_limits, decode_spec, encode_features, encode_limits, encode_spec,
    kind_from_str, kind_request_str, kind_request_to_proto, kind_str, proto_to_kind_request,
    termination_reason_from_str, termination_reason_str,
};
use proxenos_sandbox::{
    EnvEntry, EnvValue, Mount, NetworkingMode, ResourceLimits, SandboxKind, SandboxKindRequest,
    SandboxSpec, TerminationReason, WasiFeatures,
};
use proxenos_types::{HandleId, WasmModuleId};
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

fn populated_spec() -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::Wasm,
        limits: ResourceLimits {
            memory_bytes: 128 * 1024 * 1024,
            cpu_millicores: 250,
            pids_max: Some(50),
            wall_time: Duration::from_millis(7500),
            wasm_fuel: Some(1_000_000),
            wasm_epoch_deadline_ms: Some(100),
        },
        mounts: vec![
            Mount::Bind {
                host: PathBuf::from("/host/path"),
                guest: PathBuf::from("/guest/path"),
                readonly: true,
            },
            Mount::Tmpfs {
                guest: PathBuf::from("/scratch"),
                size_bytes: 1024 * 1024,
            },
            Mount::DaemonSocket,
            Mount::InferenceSocket,
        ],
        env: vec![
            EnvEntry {
                name: "RUST_LOG".into(),
                value: EnvValue::Literal("debug".into()),
            },
            EnvEntry {
                name: "TOKEN".into(),
                value: EnvValue::Credential {
                    handle_id: HandleId(Uuid::nil()),
                    operation: CredentialOperation::HttpAuthBearer,
                },
            },
            EnvEntry {
                name: "EI".into(),
                value: EnvValue::Credential {
                    handle_id: HandleId(Uuid::new_v4()),
                    operation: CredentialOperation::EnvInject("EI".into()),
                },
            },
        ],
        networking: NetworkingMode::Host,
        wasm_module: Some(WasmModuleId(Uuid::new_v4())),
        wasi_features: WasiFeatures {
            preopened_dirs: vec![(PathBuf::from("/h"), PathBuf::from("/g"))],
            env_vars: vec![("K".into(), "V".into())],
            allow_wasi_threads: true,
            allow_network: false,
            daemon_host_functions: true,
        },
        label: "round-trip".into(),
        recipe_id: "00000000-0000-4000-8000-0000000000aa".into(),
        recipe_content_hash: "ab".repeat(32),
        name_hint: "hint".into(),
    }
}

#[test]
fn spec_round_trip_preserves_every_field() {
    let spec = populated_spec();
    let bytes = encode_spec(&spec);
    let back = decode_spec(&bytes).unwrap();

    assert_eq!(back.kind_requested, spec.kind_requested);
    assert_eq!(back.label, spec.label);
    assert_eq!(back.name_hint, spec.name_hint);
    assert_eq!(back.recipe_content_hash, spec.recipe_content_hash);
    assert_eq!(back.recipe_id, spec.recipe_id);
    assert_eq!(back.networking, spec.networking);
    assert_eq!(back.wasm_module, spec.wasm_module);
    assert_eq!(back.mounts.len(), spec.mounts.len());
    for (a, b) in back.mounts.iter().zip(&spec.mounts) {
        assert_eq!(a, b);
    }
    assert_eq!(back.env.len(), spec.env.len());
    for (a, b) in back.env.iter().zip(&spec.env) {
        assert_eq!(a.name, b.name);
        assert_eq!(a.value, b.value);
    }
    assert_eq!(
        back.wasi_features.preopened_dirs,
        spec.wasi_features.preopened_dirs
    );
    assert_eq!(back.wasi_features.env_vars, spec.wasi_features.env_vars);
    assert_eq!(
        back.wasi_features.allow_wasi_threads,
        spec.wasi_features.allow_wasi_threads
    );
    assert_eq!(
        back.wasi_features.daemon_host_functions,
        spec.wasi_features.daemon_host_functions
    );
}

#[test]
fn limits_zero_means_none_for_optional_fields() {
    let unset = ResourceLimits {
        memory_bytes: 0,
        cpu_millicores: 0,
        pids_max: None,
        wall_time: Duration::ZERO,
        wasm_fuel: None,
        wasm_epoch_deadline_ms: None,
    };
    let bytes = encode_limits(&unset);
    let back = decode_limits(&bytes).unwrap();
    assert_eq!(back.pids_max, None);
    assert_eq!(back.wasm_fuel, None);
    assert_eq!(back.wasm_epoch_deadline_ms, None);
}

#[test]
fn limits_some_value_round_trips_through_proto_zero_sentinel() {
    let set = ResourceLimits {
        memory_bytes: 1,
        cpu_millicores: 1,
        pids_max: Some(1),
        wall_time: Duration::from_millis(1),
        wasm_fuel: Some(1),
        wasm_epoch_deadline_ms: Some(1),
    };
    let back = decode_limits(&encode_limits(&set)).unwrap();
    assert_eq!(back.pids_max, Some(1));
    assert_eq!(back.wasm_fuel, Some(1));
    assert_eq!(back.wasm_epoch_deadline_ms, Some(1));
}

#[test]
fn features_round_trip() {
    let f = WasiFeatures {
        preopened_dirs: vec![
            (PathBuf::from("/a"), PathBuf::from("/b")),
            (PathBuf::from("/c"), PathBuf::from("/d")),
        ],
        env_vars: vec![("X".into(), "1".into()), ("Y".into(), "2".into())],
        allow_wasi_threads: true,
        allow_network: true,
        daemon_host_functions: false,
    };
    let back = decode_features(&encode_features(&f)).unwrap();
    assert_eq!(back.preopened_dirs, f.preopened_dirs);
    assert_eq!(back.env_vars, f.env_vars);
    assert!(back.allow_wasi_threads);
    assert!(back.allow_network);
    assert!(!back.daemon_host_functions);
}

#[test]
fn kind_str_round_trips_for_every_variant() {
    for k in [
        SandboxKind::NativeLinux,
        SandboxKind::NativeLinuxVm,
        SandboxKind::NativeMacOsVm,
        SandboxKind::NativeWindowsVm,
        SandboxKind::WasmInstance,
    ] {
        assert_eq!(kind_from_str(kind_str(k)), Some(k), "round-trip {k:?}");
    }
}

#[test]
fn kind_str_known_strings() {
    // Append-only: these strings appear in stored data and audit
    // payloads; reviewers must reject any rename.
    assert_eq!(kind_str(SandboxKind::NativeLinux), "native_linux");
    assert_eq!(kind_str(SandboxKind::NativeLinuxVm), "native_linux_vm");
    assert_eq!(kind_str(SandboxKind::NativeMacOsVm), "native_macos_vm");
    assert_eq!(kind_str(SandboxKind::NativeWindowsVm), "native_windows_vm");
    assert_eq!(kind_str(SandboxKind::WasmInstance), "wasm_instance");
}

#[test]
fn kind_request_str_known_strings() {
    // Append-only: the `spec_kind` audit-payload discriminant
    // (byzantion/8.1); reviewers must reject any rename.
    assert_eq!(kind_request_str(SandboxKindRequest::Native), "native");
    assert_eq!(kind_request_str(SandboxKindRequest::Wasm), "wasm");
    assert_eq!(kind_request_str(SandboxKindRequest::NativeVm), "native_vm");
}

#[test]
fn kind_request_proto_round_trips_and_pins_tags() {
    // The wire tags are append-only (proto/sandbox.proto): NATIVE=1,
    // WASM=2, NATIVE_VM=3 (byzantion/8.1). A re-tag would corrupt
    // every persisted spec/recipe blob.
    let cases = [
        (SandboxKindRequest::Native, 1),
        (SandboxKindRequest::Wasm, 2),
        (SandboxKindRequest::NativeVm, 3),
    ];
    for (k, tag) in cases {
        assert_eq!(kind_request_to_proto(k) as i32, tag, "tag pin {k:?}");
        assert_eq!(proto_to_kind_request(tag), k, "round-trip {k:?}");
    }
    // UNSPECIFIED is this host's own sandbox per the proto comment; an
    // unknown future value is Native, never a VM nobody named.
    let own = if cfg!(target_os = "linux") {
        SandboxKindRequest::Native
    } else {
        SandboxKindRequest::NativeVm
    };
    assert_eq!(proto_to_kind_request(0), own);
    assert_eq!(proto_to_kind_request(99), SandboxKindRequest::Native);
}

#[test]
fn kind_from_str_unknown_returns_none() {
    assert_eq!(kind_from_str("native_freebsd"), None);
    assert_eq!(kind_from_str(""), None);
}

#[test]
fn termination_reason_round_trips_for_every_variant() {
    let cases = [
        TerminationReason::Graceful,
        TerminationReason::Killed { signal: 9 },
        TerminationReason::Killed { signal: 15 },
        TerminationReason::MemoryLimitExceeded,
        TerminationReason::CpuLimitExceeded,
        TerminationReason::WallClockExceeded,
        TerminationReason::FuelExhausted,
        TerminationReason::Epoch,
        TerminationReason::BackendError("youki: ENOENT".into()),
        TerminationReason::DaemonShutdown,
        TerminationReason::Orphaned,
    ];
    for r in cases {
        let s = termination_reason_str(&r);
        let back = termination_reason_from_str(&s).expect(&s);
        assert_eq!(back, r, "round-trip {r:?} via {s:?}");
    }
}

#[test]
fn termination_reason_unknown_string_returns_none() {
    assert_eq!(termination_reason_from_str("future_reason"), None);
    assert_eq!(termination_reason_from_str("killed:not-a-number"), None);
    assert_eq!(termination_reason_from_str(""), None);
}

/// gortyn/3.3: `SshClientFiles` is `SandboxControlFrame.body` tag 17
/// (append-only; 8–11 stay reserved). Pins the number on the wire — a
/// prost field key is `(tag << 3) | wire_type`, so a length-delimited
/// message at tag 17 starts `0x8a 0x01` — and the two fields' order.
#[test]
fn ssh_client_files_frame_round_trips_and_pins_tag_17() {
    use prost::Message as _;
    use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
    use proxenos_proto::sandbox_control::{SandboxControlFrame, SshClientFiles};

    let frame = SandboxControlFrame {
        body: Some(ScfBody::SshClientFiles(SshClientFiles {
            ssh_config: b"Host *\n  IdentityAgent /run/proxenos/agent.sock\n".to_vec(),
            known_hosts: b"[git.example]:2222 ssh-ed25519 AAAA\n".to_vec(),
        })),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(&bytes[..2], &[0x8a, 0x01], "body tag 17, wire type 2");
    let back = SandboxControlFrame::decode(&bytes[..]).unwrap();
    assert_eq!(back, frame);

    // The inner fields: ssh_config = 1, known_hosts = 2 — the guest's
    // write order (known_hosts first) is a rule about the FILES, not a
    // property of the encoding, so the numbers are pinned on their own.
    let inner = SshClientFiles {
        ssh_config: b"a".to_vec(),
        known_hosts: b"b".to_vec(),
    }
    .encode_to_vec();
    assert_eq!(inner, [0x0a, 0x01, b'a', 0x12, 0x01, b'b']);

    // Empty files are still a delivery: an empty derivation crosses as
    // an empty `known_hosts`, never as an absent field the guest could
    // mistake for "no plumbing".
    let empty = SandboxControlFrame {
        body: Some(ScfBody::SshClientFiles(SshClientFiles::default())),
    };
    let back = SandboxControlFrame::decode(&empty.encode_to_vec()[..]).unwrap();
    assert!(matches!(back.body, Some(ScfBody::SshClientFiles(f)) if f.known_hosts.is_empty()));
}

/// gortyn/6.2: `AgentRefusalNotice` is `SandboxControlFrame.body` tag 18
/// (append-only). Pins the number on the wire — tag 18, wire type 2, is the
/// key `0x92 0x01` — and its one field, `line = 1` (`bytes`, so a guest
/// decoder can never fault on its UTF-8).
#[test]
fn agent_refusal_notice_frame_round_trips_and_pins_tag_18() {
    use prost::Message as _;
    use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
    use proxenos_proto::sandbox_control::{AgentRefusalNotice, SandboxControlFrame};

    let line = b"proxenos-agent-refusal/1 at=2026-09-29T17:04:31Z reason=key_not_covered \
                 key=- timeout_secs=- meaning=\"no grant lets this sandbox use this key; ask your \
                 user\"\n";
    let frame = SandboxControlFrame {
        body: Some(ScfBody::AgentRefusalNotice(AgentRefusalNotice {
            line: line.to_vec(),
        })),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(&bytes[..2], &[0x92, 0x01], "body tag 18, wire type 2");
    assert_eq!(SandboxControlFrame::decode(&bytes[..]).unwrap(), frame);
    let inner = AgentRefusalNotice {
        line: b"x\n".to_vec(),
    }
    .encode_to_vec();
    assert_eq!(
        inner,
        [0x0a, 0x02, b'x', b'\n'],
        "line = 1, length-delimited"
    );
}

/// `future/0214`: `EgressRefusalNotice` is `SandboxControlFrame.body` tag 21
/// (append-only; 19-20 are the harness image's flush pair). Pins the number
/// on the wire — tag 21, wire type 2, is the key `0xaa 0x01` — and its one
/// field, `content = 1` (`bytes`).
#[test]
fn egress_refusal_notice_frame_round_trips_and_pins_tag_21() {
    use prost::Message as _;
    use proxenos_proto::sandbox_control::sandbox_control_frame::Body as ScfBody;
    use proxenos_proto::sandbox_control::{EgressRefusalNotice, SandboxControlFrame};

    let content = b"proxenos-egress-refusal/1 at=2026-11-04T21:00:00Z group=python \
                    reason=destination_not_in_policy meaning=\"a gloss\"\n";
    let frame = SandboxControlFrame {
        body: Some(ScfBody::EgressRefusalNotice(EgressRefusalNotice {
            content: content.to_vec(),
        })),
    };
    let bytes = frame.encode_to_vec();
    assert_eq!(&bytes[..2], &[0xaa, 0x01], "body tag 21, wire type 2");
    assert_eq!(SandboxControlFrame::decode(&bytes[..]).unwrap(), frame);
    let inner = EgressRefusalNotice {
        content: b"x\n".to_vec(),
    }
    .encode_to_vec();
    assert_eq!(
        inner,
        [0x0a, 0x02, b'x', b'\n'],
        "content = 1, length-delimited"
    );
}

/// The egress refusal notice's ONE file name on every tier, and never the SSH
/// notice's (`future/0214`: one file per plane).
#[test]
fn the_egress_refusal_notice_has_one_file_name_on_every_tier() {
    assert_eq!(
        proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME,
        proxenos_agent_entrypoint::EGRESS_REFUSAL_FILENAME
    );
    assert_ne!(
        proxenos_sandbox::egress::EGRESS_REFUSAL_FILENAME,
        proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME
    );
}

/// The refusal notice's ONE file name on every tier: the daemon's (the
/// container tier's control directory) and the entrypoint's (a VM guest's
/// `/run/proxenos`).
#[test]
fn the_refusal_notice_has_one_file_name_on_every_tier() {
    assert_eq!(
        proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME,
        proxenos_agent_entrypoint::AGENT_REFUSAL_FILENAME
    );
    assert_eq!(
        proxenos_sandbox::agent::AGENT_REFUSAL_FILENAME,
        "agent-refusal"
    );
}

// ---- gortyn/4.3 (P4-33): the agent mount's forwarding fields --------------

/// A canonical device uuid, the only spelling the wire carries.
const FORWARD_TARGET: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";

/// `AgentSocketMountProto` fields 2 and 3 survive a spec round trip, and each
/// of the three `""`-is-`None` slots is independently pinned — an encoder that
/// dropped one would otherwise hide behind the others.
#[test]
fn agent_socket_mount_round_trips_its_forwarding_fields() {
    let capability = proxenos_types::CapabilityId(Uuid::new_v4());
    let forward_capability = proxenos_types::CapabilityId(Uuid::new_v4());
    for mount in [
        // A LOCAL mount: every pre-4.3 spec's shape, absent both fields.
        Mount::AgentSocket {
            capability_id: Some(capability),
            forward_target_device_uuid: None,
            forward_capability_id: None,
        },
        // A FORWARDING mount: both present.
        Mount::AgentSocket {
            capability_id: Some(capability),
            forward_target_device_uuid: Some(FORWARD_TARGET.into()),
            forward_capability_id: Some(forward_capability),
        },
        // The resolver's intermediate shape, before recipe_launch fills the
        // ids in: a target with neither capability resolved.
        Mount::AgentSocket {
            capability_id: None,
            forward_target_device_uuid: Some(FORWARD_TARGET.into()),
            forward_capability_id: None,
        },
    ] {
        let mut spec = populated_spec();
        spec.mounts.push(mount.clone());
        let back = decode_spec(&encode_spec(&spec)).unwrap();
        assert_eq!(
            back.mounts.last(),
            Some(&mount),
            "the agent mount did not survive the round trip"
        );
    }
}

/// A non-uuid in either new field is refused at decode, each under its own
/// message, so a malformed target is never reported as a malformed id; a
/// parseable but non-canonical target is refused too. The non-uuid cases are
/// spliced on the WIRE: the domain types cannot express them.
#[test]
fn agent_socket_mount_refuses_a_non_uuid_in_either_new_field() {
    let mut spec = populated_spec();
    spec.mounts.push(Mount::AgentSocket {
        capability_id: None,
        forward_target_device_uuid: Some(FORWARD_TARGET.into()),
        forward_capability_id: Some(proxenos_types::CapabilityId(Uuid::new_v4())),
    });
    let good = encode_spec(&spec);
    decode_spec(&good).expect("the well-formed mount decodes");

    for (needle, splice) in [
        (
            "forward target is not a UUID",
            splice_agent_socket(&good, Some("odin-dev"), None),
        ),
        (
            "forward capability id is not a UUID",
            splice_agent_socket(&good, None, Some("not-a-uuid")),
        ),
        // gortyn/4.6 review F-43: every parseable NON-canonical spelling is
        // refused, not rewritten (P4-33b; `sandbox.proto`'s "a canonical
        // device uuid") — the create gate compares against exactly this
        // string, so a rewrite would silently widen what it admits.
        (
            "forward target is not a canonical UUID",
            splice_agent_socket(&good, Some(&FORWARD_TARGET.to_uppercase()), None),
        ),
        (
            "forward target is not a canonical UUID",
            splice_agent_socket(&good, Some(&format!("{{{FORWARD_TARGET}}}")), None),
        ),
        (
            "forward target is not a canonical UUID",
            splice_agent_socket(&good, Some(&format!("urn:uuid:{FORWARD_TARGET}")), None),
        ),
        (
            "forward target is not a canonical UUID",
            splice_agent_socket(&good, Some(&FORWARD_TARGET.replace('-', "")), None),
        ),
    ] {
        let err = decode_spec(&splice).expect_err("expected a decode refusal");
        assert!(
            err.to_string().contains(needle),
            "expected {needle:?}, got: {err}"
        );
    }
}

/// Rewrite the agent mount's two forwarding fields on the wire — neither
/// domain type can express a non-uuid, so building the bytes is the only
/// honest way to pin the decoder's refusals.
fn splice_agent_socket(encoded: &[u8], target: Option<&str>, capability: Option<&str>) -> Vec<u8> {
    use prost::Message as _;
    let mut proto = proxenos_proto::sandbox::SandboxSpecProto::decode(encoded).unwrap();
    for mount in &mut proto.mounts {
        if let Some(proxenos_proto::sandbox::mount_proto::Mount::AgentSocket(agent)) =
            mount.mount.as_mut()
        {
            if let Some(target) = target {
                agent.forward_target_device_uuid = target.into();
            }
            if let Some(capability) = capability {
                agent.forward_capability_id = capability.into();
            }
        }
    }
    proto.encode_to_vec()
}
