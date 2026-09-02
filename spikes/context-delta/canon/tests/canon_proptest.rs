// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//! Property tests for the canonical form's invariances (table-test siblings
//! in `canon_table.rs`). Case count follows the house convention
//! (`ProptestConfig::cases` in code; `PROPTEST_CASES` overrides).

use base64::Engine;
use proptest::prelude::*;
use proxenos_context_canon::{
    CanonMsg, ContentPart, canonicalize_messages, chain_heads, decode_data_url,
};
use serde_json::Value;

fn config() -> ProptestConfig {
    ProptestConfig {
        cases: 1024,
        ..ProptestConfig::default()
    }
}

/// Render a JSON object from key/value pairs (values already rendered) in a
/// caller-chosen order with caller-chosen inter-token whitespace — the thing
/// `serde_json::Value` cannot express (it normalizes key order on parse), so
/// the invariance must be tested from raw text.
fn render_obj(pairs: &[(String, String)], order: &[usize], ws: &str) -> String {
    let body: Vec<String> = order
        .iter()
        .map(|&i| format!("{ws}\"{}\"{ws}:{ws}{}{ws}", pairs[i].0, pairs[i].1))
        .collect();
    format!("{{{}}}", body.join(","))
}

fn text_strategy() -> impl Strategy<Value = String> {
    // Printable-ish text incl. unicode and JSON-hostile characters.
    proptest::collection::vec(
        prop_oneof![
            proptest::char::range('a', 'z').prop_map(|c| c.to_string()),
            Just("é".to_string()),
            Just("\"".to_string()),
            Just("\\".to_string()),
            Just("\n".to_string()),
            Just("π".to_string()),
            Just(" ".to_string()),
        ],
        0..40,
    )
    .prop_map(|v| v.concat())
}

proptest! {
    #![proptest_config(config())]

    /// Key order and inter-token whitespace are non-semantic: any rendering
    /// of the same message object canonicalizes to the same hash.
    #[test]
    fn key_order_and_whitespace_invariance(
        role in prop_oneof![Just("system"), Just("user"), Just("assistant")],
        content in text_strategy(),
        name in proptest::option::of(text_strategy()),
        perm_seed in 0usize..24,
        ws in prop_oneof![Just(""), Just(" "), Just("\n  "), Just("\t")],
    ) {
        let mut pairs = vec![
            ("role".to_string(), serde_json::to_string(role).unwrap()),
            ("content".to_string(), serde_json::to_string(&content).unwrap()),
        ];
        if let Some(n) = &name {
            pairs.push(("name".to_string(), serde_json::to_string(n).unwrap()));
        }
        // Deterministic permutation from the seed (up to 3! = 6 orders for 3
        // keys; seed sweeps them all across cases).
        let mut order: Vec<usize> = (0..pairs.len()).collect();
        let k = pairs.len();
        order.rotate_left(perm_seed % k);
        if k > 1 && (perm_seed / k) % 2 == 1 {
            order.swap(0, 1);
        }

        let baseline: Value = serde_json::from_str(&render_obj(&pairs, &(0..k).collect::<Vec<_>>(), "")).unwrap();
        let variant: Value = serde_json::from_str(&render_obj(&pairs, &order, ws)).unwrap();

        let (a, _) = canonicalize_messages(std::slice::from_ref(&baseline)).unwrap();
        let (b, _) = canonicalize_messages(std::slice::from_ref(&variant)).unwrap();
        prop_assert_eq!(a[0].hash().unwrap(), b[0].hash().unwrap());
    }

    /// Chain heads are prefix-stable: appending messages never changes an
    /// earlier head (the property anchors depend on).
    #[test]
    fn chain_prefix_stability(
        texts in proptest::collection::vec(text_strategy(), 1..12),
        cut in 0usize..12,
    ) {
        let msgs: Vec<CanonMsg> = texts
            .iter()
            .enumerate()
            .map(|(i, t)| CanonMsg {
                role: if i % 2 == 0 { "user".into() } else { "assistant".into() },
                parts: if t.is_empty() { vec![] } else { vec![ContentPart::Text(t.clone())] },
                tool_calls: vec![],
                tool_ref: None,
                name: None,
            })
            .collect();
        let cut = cut.min(msgs.len());
        let full = chain_heads(&msgs).unwrap();
        let prefix = chain_heads(&msgs[..cut]).unwrap();
        prop_assert_eq!(&full[..cut], &prefix[..]);
    }

    /// Base64 framing variants (padding, line wraps, embedded whitespace)
    /// collapse to one blob hash — blobs commit to DECODED bytes.
    #[test]
    fn base64_variant_collapse(
        bytes in proptest::collection::vec(any::<u8>(), 1..512),
        wrap in 4usize..76,
        pad in any::<bool>(),
        media in prop_oneof![Just("image/png"), Just("image/jpeg"), Just("application/octet-stream")],
    ) {
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let variant = {
            let s = if pad { b64.clone() } else { b64.trim_end_matches('=').to_string() };
            s.as_bytes()
                .chunks(wrap)
                .map(|c| std::str::from_utf8(c).unwrap())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let a = decode_data_url(&format!("data:{media};base64,{b64}")).unwrap();
        let b = decode_data_url(&format!("data:{media};base64,{variant}")).unwrap();
        prop_assert_eq!(a.0, b.0);
        prop_assert_eq!(blake3::hash(&a.1), blake3::hash(&b.1));
        prop_assert_eq!(a.1, bytes);
    }

    /// Tool-call id spellings are non-semantic: renaming every id (any
    /// injective renaming) leaves the chain unchanged, because linkage is
    /// positional.
    #[test]
    fn tool_call_id_rename_invariance(
        n_calls in 1usize..5,
        salt_a in "[a-z0-9]{6}",
        salt_b in "[A-Z0-9]{10}",
        answer_order in proptest::sample::select(vec![false, true]),
    ) {
        let build = |salt: &str| -> Vec<Value> {
            let calls: Vec<Value> = (0..n_calls)
                .map(|i| serde_json::json!({
                    "id": format!("call_{i}_{salt}"),
                    "type": "function",
                    "function": {"name": format!("tool{i}"), "arguments": format!("{{\"i\":{i}}}")}
                }))
                .collect();
            let mut msgs = vec![
                serde_json::json!({"role": "user", "content": "go"}),
                serde_json::json!({"role": "assistant", "content": null, "tool_calls": calls}),
            ];
            let mut idxs: Vec<usize> = (0..n_calls).collect();
            if answer_order {
                idxs.reverse();
            }
            for i in idxs {
                msgs.push(serde_json::json!({
                    "role": "tool",
                    "tool_call_id": format!("call_{i}_{salt}"),
                    "content": format!("result {i}")
                }));
            }
            msgs
        };
        let (a, _) = canonicalize_messages(&build(&salt_a)).unwrap();
        let (b, _) = canonicalize_messages(&build(&salt_b)).unwrap();
        prop_assert_eq!(chain_heads(&a).unwrap(), chain_heads(&b).unwrap());
    }
}
