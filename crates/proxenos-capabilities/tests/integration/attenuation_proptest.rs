// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Property tests for the [`Attenuable`] lattice on [`CapabilityGrant`].
//!
//! Default case count is 1024 per test (set in code so PR runs are
//! deterministic). The `PROPTEST_CASES` environment variable still
//! takes precedence — the planned nightly CI lane runs with
//! `PROPTEST_CASES=10000`.

use proptest::collection::vec;
use proptest::prelude::*;
use proxenos_capabilities::{
    AgentApproval, AllowedDestination, Attenuable, CapabilityGrant, CredentialOperation,
    DnsHostPattern, HostPattern, HttpMethodSet, IsolationTier, NetworkPolicy, PathGlob, Protocol,
};
use proxenos_types::{CredentialId, McpServerId};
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

fn agent_approval_strategy() -> impl Strategy<Value = AgentApproval> {
    prop_oneof![Just(AgentApproval::Deny), Just(AgentApproval::Prompt)]
}

fn tier_strategy() -> impl Strategy<Value = IsolationTier> {
    prop_oneof![
        Just(IsolationTier::Container),
        Just(IsolationTier::SeparateKernel),
    ]
}

/// A (possibly empty, deduped) subset of the tier set — the shape of a
/// `SandboxLifecycle` grant's `allowed_tiers`.
fn tier_set_strategy() -> impl Strategy<Value = Vec<IsolationTier>> {
    vec(tier_strategy(), 0..3).prop_map(|mut v| {
        // Canonicalize to a deduped set. `IsolationTier` is
        // `#[non_exhaustive]`, so this external crate needs a wildcard.
        v.sort_by_key(|t| match t {
            IsolationTier::Container => 0u8,
            IsolationTier::SeparateKernel => 1u8,
            _ => u8::MAX,
        });
        v.dedup();
        v
    })
}

/// Three fixed device uuids — the dial-target alphabet (gortyn/2.2).
const DEVICE_UUIDS: [&str; 3] = [
    "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b",
    "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e",
    "9a8b7c6d-5e4f-4a3b-9c2d-1e0f9a8b7c6d",
];

/// A (possibly empty, deduped) subset of the device-uuid alphabet — the
/// shape of an `SshDial` or `AgentForward` grant's `target_device_uuids`.
fn device_uuid_set_strategy() -> impl Strategy<Value = Vec<String>> {
    vec(0usize..DEVICE_UUIDS.len(), 0..4).prop_map(|mut idx| {
        idx.sort_unstable();
        idx.dedup();
        idx.into_iter()
            .map(|i| DEVICE_UUIDS[i].to_string())
            .collect()
    })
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
    fn mesh_inference_reflexive(model in "[a-z0-9/._-]{1,16}") {
        let g = CapabilityGrant::MeshInference {
            model_patterns: vec![model.to_string()],
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn ssh_dial_reflexive(targets in device_uuid_set_strategy()) {
        let g = CapabilityGrant::SshDial {
            target_device_uuids: targets,
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn agent_forward_reflexive(targets in device_uuid_set_strategy()) {
        let g = CapabilityGrant::AgentForward {
            target_device_uuids: targets,
        };
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    #[test]
    fn sandbox_lifecycle_reflexive(
        tiers in tier_set_strategy(),
        allow_writable_binds in any::<bool>(),
    ) {
        let g = CapabilityGrant::SandboxLifecycle {
            allowed_tiers: tiers,
            allow_writable_binds,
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
    fn mesh_inference_narrows_under_doublestar(model in "[a-z0-9/._-]{1,16}") {
        let parent = CapabilityGrant::MeshInference {
            model_patterns: vec!["**".into()],
        };
        let child = CapabilityGrant::MeshInference {
            model_patterns: vec![model.to_string()],
        };
        prop_assert!(child.is_at_most_as_permissive_as(&parent));
    }

    #[test]
    fn sandbox_lifecycle_subset_is_at_most(
        parent in tier_set_strategy(),
        child in tier_set_strategy(),
        parent_writable in any::<bool>(),
        child_writable in any::<bool>(),
    ) {
        // The lattice's defining property: child ≤ parent IFF the child's
        // tiers are a subset of the parent's AND the writable-binds axis
        // narrows (true ≥ false, byzantion/9.11 — a writable child needs
        // a writable parent). This holds both directions (narrowing
        // accepted, widening rejected) for every generated pair.
        let child_is_subset = child.iter().all(|t| parent.contains(t))
            && (!child_writable || parent_writable);
        let cg = CapabilityGrant::SandboxLifecycle {
            allowed_tiers: child,
            allow_writable_binds: child_writable,
        };
        let pg = CapabilityGrant::SandboxLifecycle {
            allowed_tiers: parent,
            allow_writable_binds: parent_writable,
        };
        prop_assert_eq!(cg.is_at_most_as_permissive_as(&pg), child_is_subset);
    }

    #[test]
    fn ssh_dial_subset_is_at_most(
        parent in device_uuid_set_strategy(),
        child in device_uuid_set_strategy(),
    ) {
        // gortyn/2.2: child ≤ parent IFF the child's target set is a subset
        // of the parent's — exact strings, both directions (narrowing
        // accepted, widening rejected) for every generated pair.
        let child_is_subset = child.iter().all(|t| parent.contains(t));
        let cg = CapabilityGrant::SshDial {
            target_device_uuids: child,
        };
        let pg = CapabilityGrant::SshDial {
            target_device_uuids: parent,
        };
        prop_assert_eq!(cg.is_at_most_as_permissive_as(&pg), child_is_subset);
    }

    #[test]
    fn agent_approval_axis_is_a_total_order_with_deny_at_the_bottom(
        a in agent_approval_strategy(),
        b in agent_approval_strategy(),
        c in agent_approval_strategy(),
    ) {
        // gortyn/phase-6 (P6-18): `Deny < Prompt` is a total order —
        // reflexive, antisymmetric, transitive, total — and the presence
        // grant (`Deny`, every door check's requirement) is below every rung.
        let g = |r: AgentApproval| CapabilityGrant::AgentBrokering { approval: r };
        let le = |x: AgentApproval, y: AgentApproval| g(x).is_at_most_as_permissive_as(&g(y));
        prop_assert!(le(a, a));
        prop_assert!(le(a, b) || le(b, a), "total");
        if le(a, b) && le(b, a) {
            prop_assert_eq!(a, b, "antisymmetric");
        }
        if le(a, b) && le(b, c) {
            prop_assert!(le(a, c), "transitive");
        }
        prop_assert!(CapabilityGrant::agent_brokering_presence().is_at_most_as_permissive_as(&g(a)));
        prop_assert_eq!(le(AgentApproval::Prompt, a), a == AgentApproval::Prompt);
    }

    #[test]
    fn agent_forward_subset_is_at_most(
        parent in device_uuid_set_strategy(),
        child in device_uuid_set_strategy(),
    ) {
        // gortyn/4.3: child ≤ parent IFF the child's target set is a subset
        // of the parent's — exact strings, both directions (narrowing
        // accepted, widening rejected) for every generated pair. The
        // empty-child case is the lattice bottom, generated here.
        let child_is_subset = child.iter().all(|t| parent.contains(t));
        let cg = CapabilityGrant::AgentForward {
            target_device_uuids: child,
        };
        let pg = CapabilityGrant::AgentForward {
            target_device_uuids: parent,
        };
        prop_assert_eq!(cg.is_at_most_as_permissive_as(&pg), child_is_subset);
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
        CapabilityGrant::sandbox_lifecycle_all(),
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
        CapabilityGrant::NetworkPolicy(
            NetworkPolicy::new(
                vec![
                    AllowedDestination::new(
                        DnsHostPattern::parse("api.github.com").unwrap(),
                        vec![443],
                        vec![Protocol::Https],
                    )
                    .unwrap(),
                ],
                false,
                false,
                None,
            )
            .unwrap(),
        ),
        // v1.0/phase-1 (pool registry) — unit grant; keeps the proptest's
        // cross-variant sweep in lockstep with the table test.
        CapabilityGrant::PoolManage,
        // v1.0/phase-4 (harness recipes) — unit grant; same lockstep.
        CapabilityGrant::RecipeManage,
        // byzantion/phase-4 (fleet inference) — same lockstep; the
        // PoolManage pairing is the clause-5 refusal arm.
        CapabilityGrant::MeshInference {
            model_patterns: vec!["**".into()],
        },
        // gortyn/2.2 (the fleet-SSH dial door) — same lockstep.
        CapabilityGrant::SshDial {
            target_device_uuids: vec![DEVICE_UUIDS[0].into()],
        },
        // gortyn/4.3 (the mesh agent-forwarding dialing seat) — the SAME
        // uuid set as the dial anchor on purpose: the all-pairs sweep then
        // proves the two discriminants are incomparable on identical
        // targets, the conflation a mistake would make.
        CapabilityGrant::AgentForward {
            target_device_uuids: vec![DEVICE_UUIDS[0].into()],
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

// =============================================================================
// NetworkPolicy lattice (v1.0/3.1)
// =============================================================================

fn dns_host_strategy() -> impl Strategy<Value = DnsHostPattern> {
    // Small fixed alphabet so the search space is tractable while
    // still covering the apex-vs-glob asymmetry and unrelated-host
    // non-comparability.
    prop_oneof![
        Just(DnsHostPattern::parse("github.com").unwrap()),
        Just(DnsHostPattern::parse("api.github.com").unwrap()),
        Just(DnsHostPattern::parse("raw.githubusercontent.com").unwrap()),
        Just(DnsHostPattern::parse("gitlab.com").unwrap()),
        Just(DnsHostPattern::parse("api.openai.com").unwrap()),
        Just(DnsHostPattern::parse("*.github.com").unwrap()),
        Just(DnsHostPattern::parse("*.openai.com").unwrap()),
    ]
}

fn protocol_strategy() -> impl Strategy<Value = Protocol> {
    prop_oneof![
        Just(Protocol::Https),
        Just(Protocol::Http),
        Just(Protocol::Ssh),
        Just(Protocol::Tcp),
    ]
}

fn protocol_key(p: Protocol) -> u8 {
    // Stable ordering for sort/dedup. Protocol is `non_exhaustive`,
    // so future variants get a new key; the wildcard arm is the
    // tripwire for "did we update this when adding a variant?".
    match p {
        Protocol::Https => 0,
        Protocol::Http => 1,
        Protocol::Ssh => 2,
        Protocol::Tcp => 3,
        _ => 99,
    }
}

fn protocols_strategy() -> impl Strategy<Value = Vec<Protocol>> {
    // 1-4 protocols. Duplicates would be fine semantically (subset
    // checks use `contains`) but dedup is friendlier to read.
    vec(protocol_strategy(), 1..5).prop_map(|mut v| {
        v.sort_by_key(|p| protocol_key(*p));
        v.dedup();
        v
    })
}

fn ports_strategy() -> impl Strategy<Value = Vec<u16>> {
    // Empty (= scheme default) is the common case; otherwise 1-3
    // ports from a small set.
    prop_oneof![
        Just(Vec::<u16>::new()),
        vec(
            prop_oneof![Just(443u16), Just(80), Just(22), Just(8443)],
            1..4,
        )
        .prop_map(|mut v| {
            v.sort();
            v.dedup();
            v
        }),
    ]
}

fn destination_strategy() -> impl Strategy<Value = AllowedDestination> {
    (dns_host_strategy(), ports_strategy(), protocols_strategy()).prop_map(|(h, p, pr)| {
        AllowedDestination::new(h, p, pr).expect("destination from strategy is valid")
    })
}

fn policy_strategy() -> impl Strategy<Value = NetworkPolicy> {
    (
        vec(destination_strategy(), 1..4),
        any::<bool>(),
        any::<bool>(),
        // bandwidth: None or Some(n) where n > 0. Use a small-ish
        // range so cap ordering is exercised on both sides.
        prop_oneof![Just(None), (1u64..=10_000_000u64).prop_map(Some)],
    )
        .prop_map(|(d, allow_http, mitm_enabled, bw)| {
            NetworkPolicy::new(d, allow_http, mitm_enabled, bw)
                .expect("policy from strategy is valid")
        })
}

proptest! {
    #![proptest_config(cfg())]

    /// Reflexivity: every policy generated is ≤ itself.
    #[test]
    fn network_policy_reflexive(p in policy_strategy()) {
        let g = CapabilityGrant::NetworkPolicy(p);
        prop_assert!(g.is_at_most_as_permissive_as(&g));
    }

    /// Narrowing: a policy that strictly removes a destination is
    /// still ≤ the wider parent. Construct child = parent minus one
    /// destination (preserving at least one entry); assert subset.
    #[test]
    fn network_policy_narrowing_drops_destination(
        parent in policy_strategy().prop_filter(
            "needs at least 2 destinations to drop one",
            |p| p.allowed_destinations.len() >= 2,
        ),
        drop_idx in any::<u8>(),
    ) {
        let drop = (drop_idx as usize) % parent.allowed_destinations.len();
        let mut child_dests = parent.allowed_destinations.clone();
        child_dests.remove(drop);
        let child = NetworkPolicy::new(
            child_dests,
            parent.allow_http,
            parent.mitm_enabled,
            parent.bandwidth_cap_bps,
        ).unwrap();
        let cp = CapabilityGrant::NetworkPolicy(parent);
        let cc = CapabilityGrant::NetworkPolicy(child);
        prop_assert!(cc.is_at_most_as_permissive_as(&cp));
    }

    /// Widening rejection: adding a brand-new destination that the
    /// parent doesn't subsume rejects the subset relation.
    #[test]
    fn network_policy_widening_rejected(parent in policy_strategy()) {
        // Pick an "obviously unrelated" destination — the parent
        // strategy doesn't generate `example.invalid`.
        let widened_dest = AllowedDestination::new(
            DnsHostPattern::parse("example.invalid").unwrap(),
            vec![443],
            vec![Protocol::Https],
        ).unwrap();

        // If the parent already happens to allow this destination
        // (it shouldn't given the strategy alphabet), the property is
        // vacuously satisfied — skip.
        let already_subsumes = parent.allowed_destinations.iter().any(|d| {
            // Reuse the AllowedDestination subset semantics via
            // policy-level subset on a one-element child.
            let child = NetworkPolicy::new(
                vec![widened_dest.clone()],
                parent.allow_http,
                parent.mitm_enabled,
                parent.bandwidth_cap_bps,
            ).unwrap();
            let one_parent = NetworkPolicy::new(
                vec![d.clone()],
                parent.allow_http,
                parent.mitm_enabled,
                parent.bandwidth_cap_bps,
            ).unwrap();
            child.is_subset_of(&one_parent)
        });
        prop_assume!(!already_subsumes);

        let mut child_dests = parent.allowed_destinations.clone();
        child_dests.push(widened_dest);
        let child = NetworkPolicy::new(
            child_dests,
            parent.allow_http,
            parent.mitm_enabled,
            parent.bandwidth_cap_bps,
        ).unwrap();
        let cp = CapabilityGrant::NetworkPolicy(parent);
        let cc = CapabilityGrant::NetworkPolicy(child);
        prop_assert!(!cc.is_at_most_as_permissive_as(&cp));
    }
}
