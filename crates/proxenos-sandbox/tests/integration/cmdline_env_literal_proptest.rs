// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! R24 as a property: a literal env entry the shared line builder admits rides
//! the guest kernel command line as exactly ONE token to BOTH readers — the
//! entrypoint's `split_whitespace` (Unicode) and the guest kernel's own
//! `next_arg` (byte-wise Latin-1 `isspace`, `"` quoting). The table twin is
//! `backend::tests::a_value_that_could_forge_a_cmdline_token_is_refused`; the
//! discriminating test is
//! `backend::cmdline::tests::a_literal_the_guest_kernel_would_split_or_quote_is_refused`.
//! This checks token safety, not live VMM acceptance of the assembled line.

use proptest::prelude::*;
use proxenos_sandbox::backend::cmdline::{GuestChannels, GuestCmdlineShape, guest_kernel_cmdline};
use proxenos_sandbox::{
    EnvEntry, EnvValue, NetworkingMode, ResourceLimits, SandboxKindRequest, SandboxSpec,
    WasiFeatures,
};
use std::time::Duration;

/// Token boundaries from the guest kernel's `next_arg` (`lib/cmdline.c`):
/// skip `isspace` bytes, then read to the next one outside quotes. This
/// does not model quote stripping or name/value splitting; admitted literals
/// have no quotes, and this test compares whole-token boundaries.
fn kernel_next_args(line: &str) -> Vec<String> {
    let space = |byte: u8| matches!(byte, 0x09..=0x0d | 0x20 | 0xa0);
    let bytes = line.as_bytes();
    let mut args = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && space(bytes[i]) {
            i += 1;
        }
        if i == bytes.len() {
            break;
        }
        let start = i;
        let mut in_quote = false;
        while i < bytes.len() && (in_quote || !space(bytes[i])) {
            if bytes[i] == b'"' {
                in_quote = !in_quote;
            }
            i += 1;
        }
        args.push(String::from_utf8_lossy(&bytes[start..i]).into_owned());
    }
    args
}

/// One character, weighted toward the classes either reader splits on.
fn value_char() -> impl Strategy<Value = char> {
    prop_oneof![
        8 => prop::sample::select(vec!['a', 'z', '0', '/', ':', '=', '.', ',', '-', '\'']),
        2 => prop::sample::select(vec!['é', 'ï', '日', 'à', 'Ġ', '\u{8a0}']),
        1 => Just('"'),
        1 => prop::sample::select(vec![' ', '\t', '\n', '\u{85}', '\u{a0}', '\u{2028}']),
        1 => prop::sample::select(vec!['\0', '\u{1}', '\u{7f}']),
        1 => any::<char>(),
    ]
}

fn spec(value: String) -> SandboxSpec {
    SandboxSpec {
        kind_requested: SandboxKindRequest::NativeVm,
        limits: ResourceLimits {
            memory_bytes: 1 << 30,
            cpu_millicores: 1000,
            pids_max: Some(64),
            wall_time: Duration::from_secs(60),
            wasm_fuel: None,
            wasm_epoch_deadline_ms: None,
        },
        mounts: Vec::new(),
        env: vec![EnvEntry {
            name: "X".into(),
            value: EnvValue::Literal(value),
        }],
        networking: NetworkingMode::None,
        wasm_module: None,
        wasi_features: WasiFeatures {
            preopened_dirs: Vec::new(),
            env_vars: Vec::new(),
            allow_wasi_threads: false,
            allow_network: false,
            daemon_host_functions: false,
        },
        label: String::new(),
        recipe_content_hash: String::new(),
        name_hint: String::new(),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2048))]

    /// Admitted ⇒ both readers see the same tokens, and the literal is one of
    /// them, whole. Refused ⇒ the value violates the whitespace, control,
    /// quote or kernel-space-byte rule, or (Firecracker only) is not ASCII.
    /// Controls need not split either reader.
    #[test]
    fn an_admitted_literal_is_one_token_to_both_readers(
        chars in prop::collection::vec(value_char(), 0..16),
        shape in prop::sample::select(vec![
            GuestCmdlineShape::Firecracker,
            GuestCmdlineShape::MacOsVm,
            GuestCmdlineShape::WindowsVm,
        ]),
    ) {
        let value: String = chars.into_iter().collect();
        match guest_kernel_cmdline(shape, &spec(value.clone()), GuestChannels::default()) {
            Ok(line) => {
                if shape == GuestCmdlineShape::Firecracker {
                    prop_assert!(value.is_ascii(), "Firecracker admitted {:?}", value);
                }
                let ours: Vec<&str> = line.split_whitespace().collect();
                let kernels = kernel_next_args(&line);
                prop_assert_eq!(&ours, &kernels.iter().map(String::as_str).collect::<Vec<_>>());
                let token = format!("proxenos.env.0=X={value}");
                prop_assert_eq!(ours.iter().filter(|t| **t == token).count(), 1, "{:?}", line);
            }
            Err(refusal) => {
                let mut utf8 = [0u8; 4];
                prop_assert!(
                    value.chars().any(|c| {
                        c.is_whitespace()
                            || c.is_control()
                            || c == '"'
                            || c.encode_utf8(&mut utf8).bytes().any(|b| b == 0xa0)
                            || (shape == GuestCmdlineShape::Firecracker && !c.is_ascii())
                    }),
                    "{:?} refused for no rule: {}", value, refusal
                );
            }
        }
    }
}
