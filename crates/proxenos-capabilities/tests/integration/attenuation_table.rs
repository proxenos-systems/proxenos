// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Table-driven attenuation tests, one per `CapabilityGrant` variant.
//!
//! These exercise reflexivity (`g ≤ g`), one narrowing case per variant
//! (where the variant has structure to narrow), and confirm that
//! cross-variant pairs are never comparable.

use proxenos_capabilities::{
    AgentApproval, AllowedDestination, Attenuable, CapabilityGrant, CredentialOperation,
    DnsHostPattern, GRANT_KIND_STRINGS, HostPattern, HttpMethod, HttpMethodSet, IsolationTier,
    NetworkPolicy, PathGlob, Protocol, grant_kind_str,
};
use proxenos_types::{CredentialId, McpServerId};
use uuid::Uuid;

fn cred_id(byte: u8) -> CredentialId {
    let mut bytes = [0u8; 16];
    bytes[15] = byte;
    CredentialId(Uuid::from_bytes(bytes))
}

fn server_id(byte: u8) -> McpServerId {
    let mut bytes = [0u8; 16];
    bytes[15] = byte;
    McpServerId(Uuid::from_bytes(bytes))
}

// =============================================================================
// Reflexivity: every grant is ≤ itself.
// =============================================================================

#[test]
fn reflexive_phase_2_variants() {
    for g in [
        CapabilityGrant::SystemMetadata,
        CapabilityGrant::TaskManage,
        CapabilityGrant::CapabilityIssue,
    ] {
        assert!(
            g.is_at_most_as_permissive_as(&g),
            "reflexive failed: {:?}",
            g
        );
    }
}

#[test]
fn reflexive_phase_3_variants() {
    let g = CapabilityGrant::CredentialUse {
        credential_ids: vec![cred_id(1)],
        operations: vec![CredentialOperation::HttpAuthBearer],
    };
    assert!(g.is_at_most_as_permissive_as(&g));
    assert!(
        CapabilityGrant::CredentialManage
            .is_at_most_as_permissive_as(&CapabilityGrant::CredentialManage)
    );
}

#[test]
fn reflexive_phase_4_variants() {
    let sl = CapabilityGrant::sandbox_lifecycle_all();
    assert!(sl.is_at_most_as_permissive_as(&sl));
    let g = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec!["builder-*".into()],
    };
    assert!(g.is_at_most_as_permissive_as(&g));
    assert!(
        CapabilityGrant::WasmModuleManage
            .is_at_most_as_permissive_as(&CapabilityGrant::WasmModuleManage)
    );
    let g = CapabilityGrant::WasmModuleExec {
        module_patterns: vec!["math.*".into()],
    };
    assert!(g.is_at_most_as_permissive_as(&g));
}

#[test]
fn reflexive_phase_5_variants() {
    let read = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/etc/**").unwrap()],
    };
    assert!(read.is_at_most_as_permissive_as(&read));
    let write = CapabilityGrant::FilesystemWrite {
        paths: vec![PathGlob::new("/tmp/**").unwrap()],
    };
    assert!(write.is_at_most_as_permissive_as(&write));
    assert!(CapabilityGrant::ContextPin.is_at_most_as_permissive_as(&CapabilityGrant::ContextPin));
    let http = CapabilityGrant::HttpRequest {
        hosts: vec![HostPattern::SuffixMatch(".example.com".into())],
        methods: vec![HttpMethodSet::from_method(HttpMethod::Get)],
    };
    assert!(http.is_at_most_as_permissive_as(&http));
}

#[test]
fn reflexive_phase_6_variants() {
    let g = CapabilityGrant::McpTool {
        server_id: server_id(1),
        tool_patterns: vec!["github.*".into()],
    };
    assert!(g.is_at_most_as_permissive_as(&g));
    assert!(
        CapabilityGrant::McpServerManage
            .is_at_most_as_permissive_as(&CapabilityGrant::McpServerManage)
    );
}

#[test]
fn reflexive_phase_7_variants() {
    let g = CapabilityGrant::A2ATask {
        peer_patterns: vec!["peer-*".into()],
        skill_patterns: vec!["plan".into()],
    };
    assert!(g.is_at_most_as_permissive_as(&g));
    assert!(
        CapabilityGrant::A2APeerManage.is_at_most_as_permissive_as(&CapabilityGrant::A2APeerManage)
    );
}

#[test]
fn reflexive_phase_8_variants() {
    assert!(CapabilityGrant::Checkpoint.is_at_most_as_permissive_as(&CapabilityGrant::Checkpoint));
}

#[test]
fn reflexive_phase_9_variants() {
    let r = CapabilityGrant::MemoryRead {
        namespace_prefix: "user/alice".into(),
    };
    assert!(r.is_at_most_as_permissive_as(&r));
    let w = CapabilityGrant::MemoryWrite {
        namespace_prefix: "user/alice".into(),
    };
    assert!(w.is_at_most_as_permissive_as(&w));
    let a = CapabilityGrant::MemoryAttest {
        namespace_prefix: "user/alice".into(),
    };
    assert!(a.is_at_most_as_permissive_as(&a));
}

#[test]
fn reflexive_v1_phase_1_variants() {
    // PoolManage is a unit grant: reflexive, not comparable to any other
    // variant. Without the explicit (PoolManage, PoolManage) arm in
    // `Attenuable`, this falls through `_ => false` and fails closed.
    assert!(CapabilityGrant::PoolManage.is_at_most_as_permissive_as(&CapabilityGrant::PoolManage));
}

#[test]
fn reflexive_v1_phase_4_variants() {
    // RecipeManage is a unit grant: reflexive, not comparable to any
    // other variant. Without the explicit (RecipeManage, RecipeManage)
    // arm in `Attenuable`, this falls through `_ => false` and fails
    // closed.
    assert!(
        CapabilityGrant::RecipeManage.is_at_most_as_permissive_as(&CapabilityGrant::RecipeManage)
    );
}

#[test]
fn reflexive_byzantion_phase_4_variants() {
    let g = CapabilityGrant::MeshInference {
        model_patterns: vec!["qwen/*".into()],
    };
    assert!(g.is_at_most_as_permissive_as(&g));
}

const UUID_A: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
const UUID_B: &str = "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e";

#[test]
fn reflexive_gortyn_phase_2_variants() {
    for g in [
        CapabilityGrant::SshDial {
            target_device_uuids: vec![UUID_A.into()],
        },
        CapabilityGrant::SshDial {
            target_device_uuids: vec![],
        },
    ] {
        assert!(g.is_at_most_as_permissive_as(&g), "{g:?} must be ≤ itself");
    }
}

// =============================================================================
// Narrowing: a structurally smaller child should be ≤ parent;
// a strict superset sibling should not.
// =============================================================================

#[test]
fn credential_use_narrows_on_ids_and_ops() {
    let parent = CapabilityGrant::CredentialUse {
        credential_ids: vec![cred_id(1), cred_id(2)],
        operations: vec![
            CredentialOperation::HttpAuthBearer,
            CredentialOperation::GitHttpsAuth,
        ],
    };
    let child = CapabilityGrant::CredentialUse {
        credential_ids: vec![cred_id(1)],
        operations: vec![CredentialOperation::HttpAuthBearer],
    };
    assert!(child.is_at_most_as_permissive_as(&parent));
    assert!(!parent.is_at_most_as_permissive_as(&child));
}

#[test]
fn sandbox_exec_narrows_on_patterns() {
    let parent = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec!["builder-**".into()],
    };
    let child = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec!["builder-rust".into()],
    };
    // Only literal-equality and `**` parents are recognized; the
    // string `"builder-**"` is a `**`-suffix pattern that covers
    // anything starting with `"builder-"`.
    let parent_starstar = CapabilityGrant::SandboxExec {
        sandbox_patterns: vec!["**".into()],
    };
    assert!(child.is_at_most_as_permissive_as(&parent_starstar));
    // Equality case still works:
    assert!(parent.is_at_most_as_permissive_as(&parent));
}

#[test]
fn filesystem_read_narrows_on_paths() {
    let parent = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/projects/**").unwrap()],
    };
    let child = CapabilityGrant::FilesystemRead {
        paths: vec![PathGlob::new("/projects/foo/main.rs").unwrap()],
    };
    assert!(child.is_at_most_as_permissive_as(&parent));

    let widened = CapabilityGrant::FilesystemRead {
        paths: vec![
            PathGlob::new("/projects/**").unwrap(),
            PathGlob::new("/etc/**").unwrap(),
        ],
    };
    assert!(!widened.is_at_most_as_permissive_as(&parent));
}

#[test]
fn http_request_narrows_on_hosts_and_methods() {
    let parent = CapabilityGrant::HttpRequest {
        hosts: vec![HostPattern::SuffixMatch(".example.com".into())],
        methods: vec![HttpMethodSet::from_method(HttpMethod::Get)],
    };
    let child = CapabilityGrant::HttpRequest {
        hosts: vec![HostPattern::Exact("api.example.com".into())],
        methods: vec![HttpMethodSet::from_method(HttpMethod::Get)],
    };
    assert!(child.is_at_most_as_permissive_as(&parent));

    let mut both = HttpMethodSet::empty();
    both.insert(HttpMethod::Get);
    both.insert(HttpMethod::Post);
    let widened = CapabilityGrant::HttpRequest {
        hosts: vec![HostPattern::Exact("api.example.com".into())],
        methods: vec![both],
    };
    assert!(!widened.is_at_most_as_permissive_as(&parent));
}

#[test]
fn memory_read_narrows_on_namespace() {
    let parent = CapabilityGrant::MemoryRead {
        namespace_prefix: "user".into(),
    };
    let child = CapabilityGrant::MemoryRead {
        namespace_prefix: "user/alice".into(),
    };
    assert!(child.is_at_most_as_permissive_as(&parent));

    // The boundary check at `/`: "user/al" is NOT a parent of
    // "user/alice".
    let confusable = CapabilityGrant::MemoryRead {
        namespace_prefix: "user/al".into(),
    };
    assert!(!child.is_at_most_as_permissive_as(&confusable));
}

#[test]
fn mcp_tool_narrows_on_server_id_and_tools() {
    let s = server_id(7);
    let parent = CapabilityGrant::McpTool {
        server_id: s,
        tool_patterns: vec!["**".into()],
    };
    let child = CapabilityGrant::McpTool {
        server_id: s,
        tool_patterns: vec!["github.list_issues".into()],
    };
    assert!(child.is_at_most_as_permissive_as(&parent));

    // Different server: never comparable.
    let other_server = CapabilityGrant::McpTool {
        server_id: server_id(8),
        tool_patterns: vec!["github.list_issues".into()],
    };
    assert!(!other_server.is_at_most_as_permissive_as(&parent));
}

#[test]
fn mesh_inference_narrows_on_model_patterns() {
    let parent = CapabilityGrant::MeshInference {
        model_patterns: vec!["**".into()],
    };
    let child = CapabilityGrant::MeshInference {
        model_patterns: vec!["openai/gpt-oss-120b".into()],
    };
    assert!(child.is_at_most_as_permissive_as(&parent));
    assert!(!parent.is_at_most_as_permissive_as(&child));

    // A widened sibling (extra pattern) is not ≤ a single-pattern parent.
    let widened = CapabilityGrant::MeshInference {
        model_patterns: vec!["openai/gpt-oss-120b".into(), "qwen/**".into()],
    };
    let narrow_parent = CapabilityGrant::MeshInference {
        model_patterns: vec!["openai/gpt-oss-120b".into()],
    };
    assert!(!widened.is_at_most_as_permissive_as(&narrow_parent));

    // The empty child authorizes nothing — ≤ any parent.
    let empty = CapabilityGrant::MeshInference {
        model_patterns: vec![],
    };
    assert!(empty.is_at_most_as_permissive_as(&narrow_parent));
}

#[test]
fn ssh_dial_narrows_on_target_set() {
    let parent = CapabilityGrant::SshDial {
        target_device_uuids: vec![UUID_A.into(), UUID_B.into()],
    };
    let child = CapabilityGrant::SshDial {
        target_device_uuids: vec![UUID_A.into()],
    };
    assert!(child.is_at_most_as_permissive_as(&parent));
    assert!(!parent.is_at_most_as_permissive_as(&child));

    // A widened sibling (extra target) is not ≤ a single-target parent.
    let widened = CapabilityGrant::SshDial {
        target_device_uuids: vec![UUID_A.into(), UUID_B.into()],
    };
    let narrow_parent = CapabilityGrant::SshDial {
        target_device_uuids: vec![UUID_A.into()],
    };
    assert!(!widened.is_at_most_as_permissive_as(&narrow_parent));

    // The empty child authorizes nothing — ≤ any parent.
    let empty = CapabilityGrant::SshDial {
        target_device_uuids: vec![],
    };
    assert!(empty.is_at_most_as_permissive_as(&narrow_parent));

    // A uuid is an identity, never a pattern: `"*"` is a literal that
    // admits no real target, so a real target is NOT ≤ it.
    let star = CapabilityGrant::SshDial {
        target_device_uuids: vec!["*".into()],
    };
    assert!(!narrow_parent.is_at_most_as_permissive_as(&star));
    assert!(!star.is_at_most_as_permissive_as(&narrow_parent));
}

#[test]
fn agent_forward_narrows_on_target_set() {
    let parent = CapabilityGrant::AgentForward {
        target_device_uuids: vec![UUID_A.into(), UUID_B.into()],
    };
    let child = CapabilityGrant::AgentForward {
        target_device_uuids: vec![UUID_A.into()],
    };
    assert!(child.is_at_most_as_permissive_as(&parent));
    assert!(!parent.is_at_most_as_permissive_as(&child));

    // A widened sibling (extra target) is not ≤ a single-target parent.
    let narrow_parent = CapabilityGrant::AgentForward {
        target_device_uuids: vec![UUID_A.into()],
    };
    assert!(!parent.is_at_most_as_permissive_as(&narrow_parent));

    // The empty child authorizes nothing — ≤ any parent. This is why a
    // door's *required* value is always exactly `{the one target}`: an
    // empty requested set is the bottom and passes against anything.
    let empty = CapabilityGrant::AgentForward {
        target_device_uuids: vec![],
    };
    assert!(empty.is_at_most_as_permissive_as(&narrow_parent));

    // A uuid is an identity, never a pattern: `"*"` is a literal that
    // admits no real target, so a real target is NOT ≤ it.
    let star = CapabilityGrant::AgentForward {
        target_device_uuids: vec!["*".into()],
    };
    assert!(!narrow_parent.is_at_most_as_permissive_as(&star));
    assert!(!star.is_at_most_as_permissive_as(&narrow_parent));
}

#[test]
fn sandbox_lifecycle_narrows_on_tiers() {
    let all = CapabilityGrant::sandbox_lifecycle_all();
    let container = CapabilityGrant::SandboxLifecycle {
        allowed_tiers: vec![IsolationTier::Container],
        allow_writable_binds: true,
    };
    let vm = CapabilityGrant::SandboxLifecycle {
        allowed_tiers: vec![IsolationTier::SeparateKernel],
        allow_writable_binds: true,
    };
    // A single-tier child ⊆ the all-tiers parent; the reverse is not.
    assert!(container.is_at_most_as_permissive_as(&all));
    assert!(vm.is_at_most_as_permissive_as(&all));
    assert!(!all.is_at_most_as_permissive_as(&container));

    // The two single-tier grants are incomparable (neither ⊆ the other)
    // — this is the under-floor refusal: a VM-request (`required = {vm}`)
    // against a container-only grant is denied.
    assert!(!vm.is_at_most_as_permissive_as(&container));
    assert!(!container.is_at_most_as_permissive_as(&vm));

    // The empty (bottom) set — the destroy/signal tier-agnostic required
    // transient — authorizes creating nothing, so ≤ every grant; and
    // attenuating any parent down to empty yields a child ≤ that parent.
    let any = CapabilityGrant::sandbox_lifecycle_any();
    assert!(any.is_at_most_as_permissive_as(&all));
    assert!(any.is_at_most_as_permissive_as(&container));
    assert!(any.is_at_most_as_permissive_as(&vm));
    // ...but the bottom set does NOT authorize creating any tier: a
    // create `required = {container}` is not ≤ the empty grant.
    assert!(!container.is_at_most_as_permissive_as(&any));
    assert!(!vm.is_at_most_as_permissive_as(&any));

    // The writable-binds axis (byzantion/9.11): an independent boolean
    // lattice (true ≥ false) AND'd with the tier subset.
    let vm_no_writable = CapabilityGrant::SandboxLifecycle {
        allowed_tiers: vec![IsolationTier::SeparateKernel],
        allow_writable_binds: false,
    };
    // Narrowing the axis alone is a valid attenuation...
    assert!(vm_no_writable.is_at_most_as_permissive_as(&vm));
    assert!(vm_no_writable.is_at_most_as_permissive_as(&all));
    // ...and the reverse is the denial that keeps a writable-Bind
    // create (`required = {tier, writable}`) off an attenuated grant.
    assert!(!vm.is_at_most_as_permissive_as(&vm_no_writable));
    // The axes are independent: giving up writable binds does not buy
    // back an off-set tier.
    assert!(!vm_no_writable.is_at_most_as_permissive_as(&container));
    // The bottom transient claims neither axis: ≤ even a non-writable
    // grant (destroy/signal never carry writable-bind authority).
    assert!(any.is_at_most_as_permissive_as(&vm_no_writable));
}

// =============================================================================
// Cross-variant pairs are never comparable.
// =============================================================================

#[test]
fn cross_variant_pairs_are_never_comparable() {
    let pairs: Vec<(CapabilityGrant, CapabilityGrant)> = vec![
        (CapabilityGrant::SystemMetadata, CapabilityGrant::TaskManage),
        (
            CapabilityGrant::TaskManage,
            CapabilityGrant::FilesystemRead {
                paths: vec![PathGlob::new("/**").unwrap()],
            },
        ),
        (
            CapabilityGrant::Checkpoint,
            CapabilityGrant::MemoryRead {
                namespace_prefix: "user".into(),
            },
        ),
        (
            CapabilityGrant::CredentialManage,
            CapabilityGrant::sandbox_lifecycle_all(),
        ),
        (
            CapabilityGrant::CredentialManage,
            CapabilityGrant::NetworkPolicy(simple_policy()),
        ),
        (
            CapabilityGrant::NetworkPolicy(simple_policy()),
            CapabilityGrant::sandbox_lifecycle_all(),
        ),
        (
            CapabilityGrant::PoolManage,
            CapabilityGrant::CredentialManage,
        ),
        (CapabilityGrant::RecipeManage, CapabilityGrant::PoolManage),
        // The byzantion/4.3 clause-5 refusal arm: a PoolManage wrap must
        // never satisfy a MeshInference requirement, nor the reverse.
        (
            CapabilityGrant::MeshInference {
                model_patterns: vec!["**".into()],
            },
            CapabilityGrant::PoolManage,
        ),
        (
            CapabilityGrant::MeshInference {
                model_patterns: vec!["**".into()],
            },
            CapabilityGrant::SandboxExec {
                sandbox_patterns: vec!["**".into()],
            },
        ),
        // gortyn/2.2: an SshDial never satisfies another kind's requirement
        // (nor a wildcard MeshInference the dial door's), and the reverse.
        (
            CapabilityGrant::SshDial {
                target_device_uuids: vec![UUID_A.into()],
            },
            CapabilityGrant::MeshInference {
                model_patterns: vec!["**".into()],
            },
        ),
        (
            CapabilityGrant::SshDial {
                target_device_uuids: vec![UUID_A.into()],
            },
            CapabilityGrant::SystemMetadata,
        ),
        // gortyn/4.3: the two a mistake would conflate. Dialing a seat and
        // forwarding to its agent are different operations, so an identical
        // uuid set under the other discriminant satisfies neither — and a
        // bare presence grant never satisfies a forward requirement.
        (
            CapabilityGrant::AgentForward {
                target_device_uuids: vec![UUID_A.into()],
            },
            CapabilityGrant::SshDial {
                target_device_uuids: vec![UUID_A.into()],
            },
        ),
        (
            CapabilityGrant::AgentForward {
                target_device_uuids: vec![UUID_A.into()],
            },
            CapabilityGrant::agent_brokering_presence(),
        ),
    ];

    for (a, b) in pairs {
        assert!(
            !a.is_at_most_as_permissive_as(&b),
            "cross-variant pair {:?} ≤ {:?} unexpectedly returned true",
            a,
            b
        );
        assert!(
            !b.is_at_most_as_permissive_as(&a),
            "cross-variant pair {:?} ≤ {:?} unexpectedly returned true",
            b,
            a
        );
    }
}

/// One grant of every kind this build knows, each as wide as its kind goes
/// where the kind has a width. The kinds are checked against the codec's own
/// list, so a new kind fails here until it is added.
fn one_of_every_kind() -> Vec<CapabilityGrant> {
    let everything = || vec!["**".to_string()];
    let paths = || vec![PathGlob::new("/**").unwrap()];
    let grants = vec![
        CapabilityGrant::SystemMetadata,
        CapabilityGrant::TaskManage,
        CapabilityGrant::CapabilityIssue,
        CapabilityGrant::CredentialUse {
            credential_ids: vec![cred_id(1)],
            operations: vec![CredentialOperation::Generic],
        },
        CapabilityGrant::CredentialManage,
        CapabilityGrant::sandbox_lifecycle_all(),
        CapabilityGrant::SandboxExec {
            sandbox_patterns: everything(),
        },
        CapabilityGrant::WasmModuleManage,
        CapabilityGrant::WasmModuleExec {
            module_patterns: everything(),
        },
        CapabilityGrant::FilesystemRead { paths: paths() },
        CapabilityGrant::FilesystemWrite { paths: paths() },
        CapabilityGrant::ContextPin,
        CapabilityGrant::HttpRequest {
            hosts: vec![HostPattern::Any],
            methods: vec![HttpMethodSet::from_method(HttpMethod::Get)],
        },
        CapabilityGrant::McpTool {
            server_id: server_id(1),
            tool_patterns: everything(),
        },
        CapabilityGrant::McpServerManage,
        CapabilityGrant::A2ATask {
            peer_patterns: everything(),
            skill_patterns: everything(),
        },
        CapabilityGrant::A2APeerManage,
        CapabilityGrant::Checkpoint,
        CapabilityGrant::MemoryRead {
            namespace_prefix: "user".into(),
        },
        CapabilityGrant::MemoryWrite {
            namespace_prefix: "user".into(),
        },
        CapabilityGrant::MemoryAttest {
            namespace_prefix: "user".into(),
        },
        CapabilityGrant::NetworkPolicy(simple_policy()),
        CapabilityGrant::PoolManage,
        CapabilityGrant::RecipeManage,
        CapabilityGrant::MeshInference {
            model_patterns: everything(),
        },
        CapabilityGrant::SshDial {
            target_device_uuids: vec![UUID_A.into()],
        },
        CapabilityGrant::AgentBrokering {
            approval: AgentApproval::Prompt,
        },
        CapabilityGrant::AgentForward {
            target_device_uuids: vec![UUID_A.into()],
        },
        CapabilityGrant::Keryx,
    ];
    let kinds: Vec<_> = grants.iter().map(grant_kind_str).collect();
    assert_eq!(kinds, GRANT_KIND_STRINGS, "one of every kind, in order");
    grants
}

/// future/0102: the envelope that carries `Keryx` is valid from 24 hours before
/// to 24 hours after the clock of the seat that made it. So it must be worth
/// nothing at every other door that takes an envelope, and no other grant may
/// open the hand-over.
#[test]
fn keryx_covers_only_itself_and_only_itself_covers_it() {
    let keryx = CapabilityGrant::Keryx;
    for other in one_of_every_kind() {
        let same = other == keryx;
        assert_eq!(other.is_at_most_as_permissive_as(&keryx), same, "{other:?}");
        assert_eq!(keryx.is_at_most_as_permissive_as(&other), same, "{other:?}");
    }
}

// =============================================================================
// v1.0/phase-3 (network policy) — table-driven lattice cases
// =============================================================================

fn dest(host: &str, ports: Vec<u16>, protocols: Vec<Protocol>) -> AllowedDestination {
    AllowedDestination::new(DnsHostPattern::parse(host).unwrap(), ports, protocols)
        .expect("destination construction")
}

fn simple_policy() -> NetworkPolicy {
    NetworkPolicy::new(
        vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
        false,
        false,
        None,
    )
    .expect("policy construction")
}

#[test]
fn reflexive_network_policy() {
    let g = CapabilityGrant::NetworkPolicy(simple_policy());
    assert!(g.is_at_most_as_permissive_as(&g));
}

#[test]
fn apex_does_not_subset_glob() {
    // PRD lines 140-143: `*.github.com` does not match the apex
    // `github.com`. Encoded by `DnsHostPattern::is_subset_of` and
    // surfaced at the policy level.
    let parent = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("*.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    let child = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    assert!(!child.is_at_most_as_permissive_as(&parent));
}

#[test]
fn glob_subsumes_subdomain_exact() {
    let parent = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("*.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    let child = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    assert!(child.is_at_most_as_permissive_as(&parent));
}

// The grant-level twins of the two empty-`ports` mirror cases pinned in
// `policy.rs`. Both assertions were inverted before the lattice was made
// to agree with `admits` (M4 / `docs/future/0060`): an empty `ports` list
// is the protocol's scheme default on BOTH sides of the comparison, not
// "every port" on the parent's side and "every port" on the child's.

#[test]
fn parent_empty_ports_does_not_subsume_a_child_naming_extra_ports() {
    let parent = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("*.github.com", vec![], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    let child = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest(
                "api.github.com",
                vec![443, 8443],
                vec![Protocol::Https],
            )],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    // The parent's egress proxy would 403 port 8443 on this host, so
    // attenuating to it is a widening.
    assert!(!child.is_at_most_as_permissive_as(&parent));

    let narrowed = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    assert!(narrowed.is_at_most_as_permissive_as(&parent));
}

#[test]
fn child_empty_ports_subsets_a_parent_carrying_the_scheme_default() {
    let parent = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("*.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    let child = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    // The child admits 443 and nothing else, which the parent allows.
    assert!(child.is_at_most_as_permissive_as(&parent));

    let narrower = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("*.github.com", vec![8443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    // A parent that does not carry the scheme default still refuses it.
    assert!(!child.is_at_most_as_permissive_as(&narrower));
}

#[test]
fn protocol_must_be_subset() {
    let parent = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    let child = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest(
                "api.github.com",
                vec![443],
                vec![Protocol::Https, Protocol::Ssh],
            )],
            false,
            false,
            None,
        )
        .unwrap(),
    );
    assert!(!child.is_at_most_as_permissive_as(&parent));
}

#[test]
fn allow_http_direction() {
    let permissive = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
            true,
            false,
            None,
        )
        .unwrap(),
    );
    let restrictive = CapabilityGrant::NetworkPolicy(simple_policy());
    assert!(restrictive.is_at_most_as_permissive_as(&permissive));
    assert!(!permissive.is_at_most_as_permissive_as(&restrictive));
}

#[test]
fn mitm_enabled_direction() {
    let mitm_on = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
            false,
            true,
            None,
        )
        .unwrap(),
    );
    let mitm_off = CapabilityGrant::NetworkPolicy(simple_policy());
    assert!(mitm_off.is_at_most_as_permissive_as(&mitm_on));
    assert!(!mitm_on.is_at_most_as_permissive_as(&mitm_off));
}

#[test]
fn bandwidth_cap_ordering() {
    let unlimited = CapabilityGrant::NetworkPolicy(simple_policy());
    let one_mb_s = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            Some(1_000_000),
        )
        .unwrap(),
    );
    let five_hundred_kb_s = CapabilityGrant::NetworkPolicy(
        NetworkPolicy::new(
            vec![dest("api.github.com", vec![443], vec![Protocol::Https])],
            false,
            false,
            Some(500_000),
        )
        .unwrap(),
    );
    // Unlimited parent subsumes both capped children.
    assert!(one_mb_s.is_at_most_as_permissive_as(&unlimited));
    assert!(five_hundred_kb_s.is_at_most_as_permissive_as(&unlimited));
    // Capped parent rejects unlimited child.
    assert!(!unlimited.is_at_most_as_permissive_as(&one_mb_s));
    // Smaller cap is a subset of larger cap.
    assert!(five_hundred_kb_s.is_at_most_as_permissive_as(&one_mb_s));
    // Larger cap is not a subset of smaller cap.
    assert!(!one_mb_s.is_at_most_as_permissive_as(&five_hundred_kb_s));
}

// =============================================================================
// gortyn/phase-6: tag 28's approval axis (P6-18)
// =============================================================================

fn agent(approval: AgentApproval) -> CapabilityGrant {
    CapabilityGrant::AgentBrokering { approval }
}

/// `Deny < Prompt`, every pair spelled out: a `Deny` grant can neither
/// satisfy a `Prompt` requirement nor attenuate to one, while PRESENCE — the
/// bottom, `agent_brokering_presence()`, what every door check requires — is
/// satisfied by either held rung.
#[test]
fn the_agent_approval_axis_orders_deny_below_prompt() {
    use AgentApproval::{Deny, Prompt};
    for (child, parent, at_most) in [
        (Deny, Deny, true),
        (Deny, Prompt, true),
        (Prompt, Prompt, true),
        (Prompt, Deny, false),
    ] {
        assert_eq!(
            agent(child).is_at_most_as_permissive_as(&agent(parent)),
            at_most,
            "{child:?} ≤ {parent:?}"
        );
    }
    let presence = CapabilityGrant::agent_brokering_presence();
    assert_eq!(presence, agent(Deny), "presence IS the bottom rung");
    for held in [Deny, Prompt] {
        assert!(presence.is_at_most_as_permissive_as(&agent(held)));
    }
}

/// Either rung stays incomparable with every other variant — the axis adds an
/// order WITHIN tag 28, never a bridge out of it.
#[test]
fn either_agent_approval_rung_is_incomparable_across_variants() {
    for rung in [AgentApproval::Deny, AgentApproval::Prompt] {
        for other in [
            CapabilityGrant::SystemMetadata,
            CapabilityGrant::RecipeManage,
            CapabilityGrant::AgentForward {
                target_device_uuids: vec![],
            },
            CapabilityGrant::SshDial {
                target_device_uuids: vec![],
            },
        ] {
            assert!(
                !agent(rung).is_at_most_as_permissive_as(&other),
                "{rung:?} ≤ {other:?}"
            );
            assert!(
                !other.is_at_most_as_permissive_as(&agent(rung)),
                "{other:?} ≤ {rung:?}"
            );
        }
    }
}
