//! Property tests for the [`Attenuable`] lattice on [`CapabilityGrant`].
//!
//! Default case count is 1024 per test (set in code so PR runs are
//! deterministic). The `PROPTEST_CASES` environment variable still
//! takes precedence — the planned nightly CI lane runs with
//! `PROPTEST_CASES=10000`.

use proptest::collection::vec;
use proptest::prelude::*;
use solenoid_capabilities::{
    Attenuable, CapabilityGrant, CredentialOperation, HostPattern, HttpMethodSet, PathGlob,
};
use solenoid_types::{CredentialId, McpServerId};
use uuid::Uuid;

/// Default case count for these property tests. Bumped from proptest's
/// 256 default to give better lattice coverage on PR runs without
/// blowing up wall-clock time. Override via `PROPTEST_CASES=N`.
const CASES: u32 = 1024;

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: CASES,
        ..ProptestConfig::default()
    }
}

// =============================================================================
// Strategies
// =============================================================================

fn cred_id_strategy() -> impl Strategy<Value = CredentialId> {
    prop::array::uniform16(any::<u8>()).prop_map(|b| CredentialId(Uuid::from_bytes(b)))
}

fn server_id_strategy() -> impl Strategy<Value = McpServerId> {
    prop::array::uniform16(any::<u8>()).prop_map(|b| McpServerId(Uuid::from_bytes(b)))
}

fn cred_op_strategy() -> impl Strategy<Value = CredentialOperation> {
    prop_oneof![
        Just(CredentialOperation::HttpAuthBearer),
        Just(CredentialOperation::HttpAuthBasic),
        Just(CredentialOperation::GitHttpsAuth),
        Just(CredentialOperation::GitSshAuth),
        Just(CredentialOperation::McpServerStdio),
        Just(CredentialOperation::Generic),
    ]
}

fn path_segments_strategy() -> impl Strategy<Value = Vec<String>> {
    vec("[a-z]{1,6}", 1..4)
}

fn ns_segment_strategy() -> impl Strategy<Value = String> {
    "[a-z]{1,6}".prop_map(String::from)
}

// =============================================================================
// Reflexivity: every grant generated is ≤ itself.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn cred_use_reflexive(
        ids in vec(cred_id_strategy(), 1..5),
        ops in vec(cred_op_strategy(), 1..4),
    ) {
        let g = CapabilityGrant::CredentialUse {
            credential_ids: ids,
            operations: ops,
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn fs_read_reflexive(segs in path_segments_strategy()) {
        let path = format!("/{}", segs.join("/"));
        let g = CapabilityGrant::FilesystemRead {
            paths: vec![PathGlob::new(path).unwrap()],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn fs_write_reflexive(segs in path_segments_strategy()) {
        let path = format!("/{}", segs.join("/"));
        let g = CapabilityGrant::FilesystemWrite {
            paths: vec![PathGlob::new(path).unwrap()],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn http_request_reflexive(host in "[a-z]{2,8}", method_bits in any::<u16>()) {
        let methods = HttpMethodSet::from_bits_truncate(method_bits);
        let g = CapabilityGrant::HttpRequest {
            hosts: vec![HostPattern::Exact(format!("api.{host}.com"))],
            methods: vec![methods],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn mcp_tool_reflexive(s in server_id_strategy(), tool in "[a-z]{1,8}") {
        let g = CapabilityGrant::McpTool {
            server_id: s,
            tool_patterns: vec![tool.to_string()],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn a2a_task_reflexive(peer in "[a-z]{1,8}", skill in "[a-z]{1,8}") {
        let g = CapabilityGrant::A2ATask {
            peer_patterns: vec![peer.to_string()],
            skill_patterns: vec![skill.to_string()],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn sandbox_exec_reflexive(name in "[a-z]{1,8}") {
        let g = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![name.to_string()],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn wasm_module_exec_reflexive(name in "[a-z]{1,8}") {
        let g = CapabilityGrant::WasmModuleExec {
            module_patterns: vec![name.to_string()],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn memory_grants_reflexive(prefix in ns_segment_strategy()) {
        for g in [
            CapabilityGrant::MemoryRead {
                namespace_prefix: prefix.clone(),
            },
            CapabilityGrant::MemoryWrite {
                namespace_prefix: prefix.clone(),
            },
            CapabilityGrant::MemoryAttest {
                namespace_prefix: prefix.clone(),
            },
        ] {
            prop_assert!(g.is_at_most_as_permissive_as(&g));
        }
    }
}

// =============================================================================
// Narrowing: structurally-narrower child ≤ parent.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn cred_use_narrows_to_subset(
        parent_ids in vec(cred_id_strategy(), 1..5),
        parent_ops in vec(cred_op_strategy(), 1..4),
    ) {
        let parent = CapabilityGrant::CredentialUse {
            credential_ids: parent_ids.clone(),
            operations: parent_ops.clone(),
        };
        // Child takes the first id and the first op (always a subset).
        let child = CapabilityGrant::CredentialUse {
            credential_ids: vec![parent_ids[0]],
            operations: vec![parent_ops[0].clone()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn fs_read_narrows_under_doublestar(
        root in "[a-z]{1,6}",
        leaf in "[a-z]{1,6}",
    ) {
        let parent = CapabilityGrant::FilesystemRead {
            paths: vec![PathGlob::new(format!("/{root}/**")).unwrap()],
        };
        let child = CapabilityGrant::FilesystemRead {
            paths: vec![PathGlob::new(format!("/{root}/{leaf}")).unwrap()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn fs_write_narrows_under_doublestar(
        root in "[a-z]{1,6}",
        leaf in "[a-z]{1,6}",
    ) {
        let parent = CapabilityGrant::FilesystemWrite {
            paths: vec![PathGlob::new(format!("/{root}/**")).unwrap()],
        };
        let child = CapabilityGrant::FilesystemWrite {
            paths: vec![PathGlob::new(format!("/{root}/{leaf}")).unwrap()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn http_request_narrows_exact_under_suffix(
        suffix in "[a-z]{2,6}",
        method_bits in any::<u16>(),
    ) {
        let methods = HttpMethodSet::from_bits_truncate(method_bits);
        let parent = CapabilityGrant::HttpRequest {
            hosts: vec![HostPattern::SuffixMatch(format!(".{suffix}.com"))],
            methods: vec![methods],
        };
        let child = CapabilityGrant::HttpRequest {
            hosts: vec![HostPattern::Exact(format!("api.{suffix}.com"))],
            methods: vec![methods],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn mcp_tool_narrows_under_doublestar(
        s in server_id_strategy(),
        tool in "[a-z._]{1,12}",
    ) {
        let parent = CapabilityGrant::McpTool {
            server_id: s,
            tool_patterns: vec!["**".into()],
        };
        let child = CapabilityGrant::McpTool {
            server_id: s,
            tool_patterns: vec![tool.to_string()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn sandbox_exec_narrows_under_doublestar(name in "[a-z._-]{1,12}") {
        let parent = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["**".into()],
        };
        let child = CapabilityGrant::SandboxExec {
            sandbox_patterns: vec![name.to_string()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn wasm_exec_narrows_under_doublestar(name in "[a-z._-]{1,12}") {
        let parent = CapabilityGrant::WasmModuleExec {
            module_patterns: vec!["**".into()],
        };
        let child = CapabilityGrant::WasmModuleExec {
            module_patterns: vec![name.to_string()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn a2a_task_narrows_under_doublestar(
        peer in "[a-z._-]{1,12}",
        skill in "[a-z._-]{1,12}",
    ) {
        let parent = CapabilityGrant::A2ATask {
            peer_patterns: vec!["**".into()],
            skill_patterns: vec!["**".into()],
        };
        let child = CapabilityGrant::A2ATask {
            peer_patterns: vec![peer.to_string()],
            skill_patterns: vec![skill.to_string()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn memory_read_narrows_with_extra_segment(
        parent_prefix in ns_segment_strategy(),
        extra in ns_segment_strategy(),
    ) {
        let parent = CapabilityGrant::MemoryRead {
            namespace_prefix: parent_prefix.clone(),
        };
        let child = CapabilityGrant::MemoryRead {
            namespace_prefix: format!("{parent_prefix}/{extra}"),
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn memory_write_narrows_with_extra_segment(
        parent_prefix in ns_segment_strategy(),
        extra in ns_segment_strategy(),
    ) {
        let parent = CapabilityGrant::MemoryWrite {
            namespace_prefix: parent_prefix.clone(),
        };
        let child = CapabilityGrant::MemoryWrite {
            namespace_prefix: format!("{parent_prefix}/{extra}"),
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn memory_attest_narrows_with_extra_segment(
        parent_prefix in ns_segment_strategy(),
        extra in ns_segment_strategy(),
    ) {
        let parent = CapabilityGrant::MemoryAttest {
            namespace_prefix: parent_prefix.clone(),
        };
        let child = CapabilityGrant::MemoryAttest {
            namespace_prefix: format!("{parent_prefix}/{extra}"),
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }
}

// =============================================================================
// Widening: a sibling that adds elements outside the parent must NOT be ≤.
// =============================================================================

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn cred_use_widening_extra_id_is_not_subset(
        parent_byte in any::<u8>(),
        extra_byte in any::<u8>(),
    ) {
        prop_assume!(parent_byte != extra_byte);
        let mut p_bytes = [0u8; 16];
        p_bytes[0] = parent_byte;
        let mut e_bytes = [0u8; 16];
        e_bytes[0] = extra_byte;
        let parent_id = CredentialId(Uuid::from_bytes(p_bytes));
        let extra_id = CredentialId(Uuid::from_bytes(e_bytes));
        let parent = CapabilityGrant::CredentialUse {
            credential_ids: vec![parent_id],
            operations: vec![CredentialOperation::HttpAuthBearer],
        };
        let widened = CapabilityGrant::CredentialUse {
            credential_ids: vec![parent_id, extra_id],
            operations: vec![CredentialOperation::HttpAuthBearer],
        };
        prop_assert!(!widened.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn cred_use_widening_extra_op_is_not_subset(
        parent_id_byte in any::<u8>(),
    ) {
        let mut p_bytes = [0u8; 16];
        p_bytes[0] = parent_id_byte;
        let parent_id = CredentialId(Uuid::from_bytes(p_bytes));
        let parent = CapabilityGrant::CredentialUse {
            credential_ids: vec![parent_id],
            operations: vec![CredentialOperation::HttpAuthBearer],
        };
        let widened = CapabilityGrant::CredentialUse {
            credential_ids: vec![parent_id],
            operations: vec![
                CredentialOperation::HttpAuthBearer,
                CredentialOperation::GitSshAuth,
            ],
        };
        prop_assert!(!widened.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn memory_read_disjoint_namespaces_are_not_subset(
        a in ns_segment_strategy(),
        b in ns_segment_strategy(),
    ) {
        // Reject overlapping prefixes; the boundary check at `/` already
        // covers the lookalike case (`"al"` vs `"alice"`).
        prop_assume!(!a.starts_with(b.as_str()) && !b.starts_with(a.as_str()));
        let parent = CapabilityGrant::MemoryRead {
            namespace_prefix: a,
        };
        let child = CapabilityGrant::MemoryRead {
            namespace_prefix: b,
        };
        prop_assert!(!child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn memory_read_lookalike_prefix_is_not_subset(
        base in "[a-z]{2,5}",
        extra in "[a-z]{1,3}",
    ) {
        // "user/al" should NOT be a parent of "user/alice"; the
        // boundary check at `/` is what makes this fail.
        let parent = CapabilityGrant::MemoryRead {
            namespace_prefix: format!("user/{base}"),
        };
        let child = CapabilityGrant::MemoryRead {
            namespace_prefix: format!("user/{base}{extra}"),
        };
        prop_assert!(!child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn mcp_tool_different_server_is_not_subset(
        sa in server_id_strategy(),
        sb in server_id_strategy(),
    ) {
        prop_assume!(sa != sb);
        let parent = CapabilityGrant::McpTool {
            server_id: sa,
            tool_patterns: vec!["**".into()],
        };
        let child = CapabilityGrant::McpTool {
            server_id: sb,
            tool_patterns: vec!["x".into()],
        };
        prop_assert!(!child.is_at_most_as_permissive_as(&parent));
    }
}

// =============================================================================
// Cross-variant: different grant kinds are never comparable.
// =============================================================================

fn anchor_set() -> Vec<CapabilityGrant> {
    vec![
        CapabilityGrant::SystemMetadata,
        CapabilityGrant::TaskManage,
        CapabilityGrant::CapabilityIssue,
        CapabilityGrant::CredentialManage,
        CapabilityGrant::SandboxLifecycle,
        CapabilityGrant::WasmModuleManage,
        CapabilityGrant::ContextPin,
        CapabilityGrant::McpServerManage,
        CapabilityGrant::A2APeerManage,
        CapabilityGrant::Checkpoint,
        CapabilityGrant::FilesystemRead {
            paths: vec![PathGlob::new("/**").unwrap()],
        },
        CapabilityGrant::FilesystemWrite {
            paths: vec![PathGlob::new("/**").unwrap()],
        },
        CapabilityGrant::MemoryRead {
            namespace_prefix: "user".into(),
        },
        CapabilityGrant::MemoryWrite {
            namespace_prefix: "user".into(),
        },
        CapabilityGrant::MemoryAttest {
            namespace_prefix: "user".into(),
        },
    ]
}

#[test]
fn cross_variant_pairs_never_comparable() {
    let anchors = anchor_set();
    for (i, a) in anchors.iter().enumerate() {
        for (j, b) in anchors.iter().enumerate() {
            if i == j {
                continue;
            }
            assert!(
                !a.is_at_most_as_permissive_as(b),
                "cross-variant {a:?} <= {b:?} unexpectedly true"
            );
        }
    }
}

// =============================================================================
// Transitivity (spot-check on MemoryRead — easy to reason about).
// =============================================================================

#[test]
fn memory_read_transitive_known_chain() {
    let c = CapabilityGrant::MemoryRead {
        namespace_prefix: "user".into(),
    };
    let b = CapabilityGrant::MemoryRead {
        namespace_prefix: "user/alice".into(),
    };
    let a = CapabilityGrant::MemoryRead {
        namespace_prefix: "user/alice/notes".into(),
    };
    assert!(a.is_at_most_as_permissive_as(&b));
    assert!(b.is_at_most_as_permissive_as(&c));
    assert!(a.is_at_most_as_permissive_as(&c));
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn memory_read_transitive_random_chain(
        seg1 in ns_segment_strategy(),
        seg2 in ns_segment_strategy(),
        seg3 in ns_segment_strategy(),
    ) {
        let c = CapabilityGrant::MemoryRead {
            namespace_prefix: seg1.clone(),
        };
        let b = CapabilityGrant::MemoryRead {
            namespace_prefix: format!("{seg1}/{seg2}"),
        };
        let a = CapabilityGrant::MemoryRead {
            namespace_prefix: format!("{seg1}/{seg2}/{seg3}"),
        };
        prop_assert!(a.is_at_most_as_permissive_as(&b));
        prop_assert!(b.is_at_most_as_permissive_as(&c));
        prop_assert!(a.is_at_most_as_permissive_as(&c));
    }
}
