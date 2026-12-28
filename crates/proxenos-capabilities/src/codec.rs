// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Conversions between [`CapabilityGrant`] and the prost-generated
//! `CapabilityGrantProto` used as the storage and wire encoding.
//!
//! This module also exposes [`grant_kind_str`] (the discriminant string
//! that goes in the `grant_kind` SQL column) and [`binding_kind_str`]
//! (the binding-kind discriminant). Both are append-only forever — they
//! are persisted in row data and changing them would require a migration
//! that rewrites every existing row.

use crate::error::CapabilityError;
use crate::grant::{
    AgentApproval, CapabilityGrant, CredentialOperation, HostPattern, HttpMethodSet, IsolationTier,
    PathGlob, PathGlobError,
};
use crate::policy::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
use crate::{BindingKind, CapabilityBinding};
use prost::Message;
use proxenos_proto::capabilities as proto;
use proxenos_types::{CredentialId, McpServerId};
use uuid::Uuid;

// =============================================================================
// Discriminant strings (append-only; persisted in row data)
// =============================================================================

/// Discriminant string for [`CapabilityGrant`], persisted in
/// `capabilities.grant_kind` and `capability_templates.grant_kind`.
///
/// **Append-only** — never rename a returned value once it ships.
pub fn grant_kind_str(g: &CapabilityGrant) -> &'static str {
    use CapabilityGrant::*;
    match g {
        SystemMetadata => "system_metadata",
        TaskManage => "task_manage",
        CapabilityIssue => "capability_issue",
        CredentialUse { .. } => "credential_use",
        CredentialManage => "credential_manage",
        SandboxLifecycle { .. } => "sandbox_lifecycle",
        SandboxExec { .. } => "sandbox_exec",
        WasmModuleManage => "wasm_module_manage",
        WasmModuleExec { .. } => "wasm_module_exec",
        FilesystemRead { .. } => "filesystem_read",
        FilesystemWrite { .. } => "filesystem_write",
        ContextPin => "context_pin",
        HttpRequest { .. } => "http_request",
        McpTool { .. } => "mcp_tool",
        McpServerManage => "mcp_server_manage",
        A2ATask { .. } => "a2a_task",
        A2APeerManage => "a2a_peer_manage",
        Checkpoint => "checkpoint",
        MemoryRead { .. } => "memory_read",
        MemoryWrite { .. } => "memory_write",
        MemoryAttest { .. } => "memory_attest",
        NetworkPolicy(_) => "network_policy",
        PoolManage => "pool_manage",
        RecipeManage => "recipe_manage",
        MeshInference { .. } => "mesh_inference",
        SshDial { .. } => "ssh_dial",
        AgentBrokering { .. } => "agent_brokering",
        AgentForward { .. } => "agent_forward",
        Keryx => "keryx",
    }
}

/// Every string [`grant_kind_str`] can return, in that function's own order.
///
/// **Append-only**, for the same reason the function is: these are persisted
/// values. The lockstep is mechanical — `the_grant_kind_string_table_is_the
/// _whole_match` scrapes `grant_kind_str`'s body and fails if a variant is
/// added here and not there, or there and not here.
///
/// Added at gortyn/4.4 for the `user:live` list scope, whose one query
/// ([`crate::store::CapabilityStore::list_live_user_bound`]) filters on the
/// stored `grant_kind` column BEFORE it decodes anything. Passing this table
/// means "every kind this build knows", which is not the same as "no filter":
/// a row written by a NEWER daemon, carrying a kind this build has never heard
/// of, is skipped rather than turning the whole listing into a decode error.
pub const GRANT_KIND_STRINGS: &[&str] = &[
    "system_metadata",
    "task_manage",
    "capability_issue",
    "credential_use",
    "credential_manage",
    "sandbox_lifecycle",
    "sandbox_exec",
    "wasm_module_manage",
    "wasm_module_exec",
    "filesystem_read",
    "filesystem_write",
    "context_pin",
    "http_request",
    "mcp_tool",
    "mcp_server_manage",
    "a2a_task",
    "a2a_peer_manage",
    "checkpoint",
    "memory_read",
    "memory_write",
    "memory_attest",
    "network_policy",
    "pool_manage",
    "recipe_manage",
    "mesh_inference",
    "ssh_dial",
    "agent_brokering",
    "agent_forward",
    "keryx",
];

/// Discriminant string for [`BindingKind`], persisted in
/// `capability_templates.binding_kind` and inferred from
/// `capabilities`'s `bound_to_*` columns at fetch time.
///
/// **Append-only** — never rename a returned value once it ships.
pub fn binding_kind_str(b: BindingKind) -> &'static str {
    match b {
        BindingKind::SessionBound => "session",
        BindingKind::TaskBound => "task",
        BindingKind::UserBound => "user",
    }
}

/// Parse a [`BindingKind`] from its persisted string. Returns `None`
/// for unknown values; callers should treat that as a row-corruption
/// signal.
pub fn binding_kind_from_str(s: &str) -> Option<BindingKind> {
    match s {
        "session" => Some(BindingKind::SessionBound),
        "task" => Some(BindingKind::TaskBound),
        "user" => Some(BindingKind::UserBound),
        _ => None,
    }
}

/// Derive the [`BindingKind`] discriminant from a [`CapabilityBinding`].
pub fn binding_kind_of(binding: &CapabilityBinding) -> BindingKind {
    match binding {
        CapabilityBinding::Task(_) => BindingKind::TaskBound,
        CapabilityBinding::Session(_) => BindingKind::SessionBound,
        CapabilityBinding::User(_) => BindingKind::UserBound,
    }
}

// =============================================================================
// CapabilityGrant <-> CapabilityGrantProto
// =============================================================================

/// Encode a [`CapabilityGrant`] into the BLOB form persisted in
/// `grant_payload`.
pub fn encode_grant(grant: &CapabilityGrant) -> Vec<u8> {
    grant_to_proto(grant).encode_to_vec()
}

/// Decode a `grant_payload` BLOB back into a [`CapabilityGrant`].
pub fn decode_grant(bytes: &[u8]) -> Result<CapabilityGrant, CapabilityError> {
    let proto_msg = proto::CapabilityGrantProto::decode(bytes)?;
    proto_to_grant(proto_msg)
}

fn grant_to_proto(grant: &CapabilityGrant) -> proto::CapabilityGrantProto {
    use proto::capability_grant_proto::Variant as V;
    let unit = || proto::UnitGrant {};
    let variant = match grant {
        CapabilityGrant::SystemMetadata => V::SystemMetadata(unit()),
        CapabilityGrant::TaskManage => V::TaskManage(unit()),
        CapabilityGrant::CapabilityIssue => V::CapabilityIssue(unit()),

        CapabilityGrant::CredentialUse {
            credential_ids,
            operations,
        } => V::CredentialUse(proto::CredentialUseGrant {
            credential_ids: credential_ids.iter().map(|c| c.0.to_string()).collect(),
            operations: operations.iter().map(cred_op_to_proto).collect(),
        }),
        CapabilityGrant::CredentialManage => V::CredentialManage(unit()),

        // Always encode to the tag-26 tiered form (byzantion/phase-8);
        // tag 6 (`UnitGrant`) is retained decode-only for legacy blobs.
        // The writable-binds field is always EMITTED (byzantion/9.11):
        // presence distinguishes a current-era encode from a pre-9.11
        // blob, whose absent field decodes to true below.
        CapabilityGrant::SandboxLifecycle {
            allowed_tiers,
            allow_writable_binds,
        } => V::SandboxLifecycleTiered(proto::SandboxLifecycleGrant {
            allowed_tiers: allowed_tiers
                .iter()
                .map(|t| tier_to_proto(*t) as i32)
                .collect(),
            allow_writable_binds: Some(*allow_writable_binds),
        }),
        CapabilityGrant::SandboxExec { sandbox_patterns } => {
            V::SandboxExec(proto::SandboxExecGrant {
                sandbox_patterns: sandbox_patterns.clone(),
            })
        }
        CapabilityGrant::WasmModuleManage => V::WasmModuleManage(unit()),
        CapabilityGrant::WasmModuleExec { module_patterns } => {
            V::WasmModuleExec(proto::WasmModuleExecGrant {
                module_patterns: module_patterns.clone(),
            })
        }

        CapabilityGrant::FilesystemRead { paths } => {
            V::FilesystemRead(proto::FilesystemPathsGrant {
                paths: paths.iter().map(|p| p.as_str().to_string()).collect(),
            })
        }
        CapabilityGrant::FilesystemWrite { paths } => {
            V::FilesystemWrite(proto::FilesystemPathsGrant {
                paths: paths.iter().map(|p| p.as_str().to_string()).collect(),
            })
        }
        CapabilityGrant::ContextPin => V::ContextPin(unit()),
        CapabilityGrant::HttpRequest { hosts, methods } => {
            V::HttpRequest(proto::HttpRequestGrant {
                hosts: hosts.iter().map(host_to_proto).collect(),
                method_sets: methods.iter().map(|m| m.bits() as u32).collect(),
            })
        }

        CapabilityGrant::McpTool {
            server_id,
            tool_patterns,
        } => V::McpTool(proto::McpToolGrant {
            server_id: server_id.0.to_string(),
            tool_patterns: tool_patterns.clone(),
        }),
        CapabilityGrant::McpServerManage => V::McpServerManage(unit()),

        CapabilityGrant::A2ATask {
            peer_patterns,
            skill_patterns,
        } => V::A2aTask(proto::A2aTaskGrant {
            peer_patterns: peer_patterns.clone(),
            skill_patterns: skill_patterns.clone(),
        }),
        CapabilityGrant::A2APeerManage => V::A2aPeerManage(unit()),

        CapabilityGrant::Checkpoint => V::Checkpoint(unit()),

        CapabilityGrant::MemoryRead { namespace_prefix } => {
            V::MemoryRead(proto::MemoryNamespaceGrant {
                namespace_prefix: namespace_prefix.clone(),
            })
        }
        CapabilityGrant::MemoryWrite { namespace_prefix } => {
            V::MemoryWrite(proto::MemoryNamespaceGrant {
                namespace_prefix: namespace_prefix.clone(),
            })
        }
        CapabilityGrant::MemoryAttest { namespace_prefix } => {
            V::MemoryAttest(proto::MemoryNamespaceGrant {
                namespace_prefix: namespace_prefix.clone(),
            })
        }

        CapabilityGrant::NetworkPolicy(policy) => V::NetworkPolicy(proto::NetworkPolicyGrant {
            policy: Some(network_policy_to_proto(policy)),
        }),
        CapabilityGrant::PoolManage => V::PoolManage(unit()),
        CapabilityGrant::RecipeManage => V::RecipeManage(unit()),
        // `Deny` is the proto zero, so a deny grant encodes to exactly the
        // pre-phase-6 unit bytes (gortyn/phase-6; the proto comment says why).
        CapabilityGrant::AgentBrokering { approval } => {
            V::AgentBrokering(proto::AgentBrokeringGrant {
                approval: agent_approval_to_proto(*approval) as i32,
            })
        }
        CapabilityGrant::MeshInference { model_patterns } => {
            V::MeshInference(proto::MeshInferenceGrant {
                model_patterns: model_patterns.clone(),
            })
        }
        CapabilityGrant::SshDial {
            target_device_uuids,
        } => V::SshDial(proto::SshDialGrant {
            target_device_uuids: target_device_uuids.clone(),
        }),
        CapabilityGrant::AgentForward {
            target_device_uuids,
        } => V::AgentForward(proto::AgentForwardGrant {
            target_device_uuids: target_device_uuids.clone(),
        }),
        CapabilityGrant::Keryx => V::Keryx(unit()),
    };
    proto::CapabilityGrantProto {
        variant: Some(variant),
    }
}

fn proto_to_grant(msg: proto::CapabilityGrantProto) -> Result<CapabilityGrant, CapabilityError> {
    use proto::capability_grant_proto::Variant as V;
    let v = msg
        .variant
        .ok_or(CapabilityError::InvalidBinding("grant missing variant"))?;
    Ok(match v {
        V::SystemMetadata(_) => CapabilityGrant::SystemMetadata,
        V::TaskManage(_) => CapabilityGrant::TaskManage,
        V::CapabilityIssue(_) => CapabilityGrant::CapabilityIssue,

        V::CredentialUse(g) => {
            let credential_ids = g
                .credential_ids
                .into_iter()
                .map(|s| {
                    Uuid::parse_str(&s)
                        .map(CredentialId)
                        .map_err(|_| CapabilityError::InvalidBinding("credential id is not a UUID"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            let operations = g
                .operations
                .into_iter()
                .map(proto_to_cred_op)
                .collect::<Result<Vec<_>, _>>()?;
            CapabilityGrant::CredentialUse {
                credential_ids,
                operations,
            }
        }
        V::CredentialManage(_) => CapabilityGrant::CredentialManage,

        // Legacy pre-8.3 unit grant → MAXIMAL on both axes (the old
        // unit grant was unrestricted). Distinguishable from an
        // explicit empty (bottom) set by tag: legacy is tag 6, the
        // explicit form is tag 26.
        V::SandboxLifecycle(_) => CapabilityGrant::sandbox_lifecycle_all(),
        V::SandboxLifecycleTiered(g) => CapabilityGrant::SandboxLifecycle {
            allowed_tiers: g
                .allowed_tiers
                .into_iter()
                .map(proto_to_tier)
                .collect::<Result<_, _>>()?,
            // Absent ⇒ true (byzantion/9.11): a pre-9.11 tag-26 blob
            // carried no writable-binds field and was unrestricted on
            // the axis — never bottom, mirroring the tag-6 rule.
            allow_writable_binds: g.allow_writable_binds.unwrap_or(true),
        },
        V::SandboxExec(g) => CapabilityGrant::SandboxExec {
            sandbox_patterns: g.sandbox_patterns,
        },
        V::WasmModuleManage(_) => CapabilityGrant::WasmModuleManage,
        V::WasmModuleExec(g) => CapabilityGrant::WasmModuleExec {
            module_patterns: g.module_patterns,
        },

        V::FilesystemRead(g) => CapabilityGrant::FilesystemRead {
            paths: g
                .paths
                .into_iter()
                .map(decode_path_glob)
                .collect::<Result<_, _>>()?,
        },
        V::FilesystemWrite(g) => CapabilityGrant::FilesystemWrite {
            paths: g
                .paths
                .into_iter()
                .map(decode_path_glob)
                .collect::<Result<_, _>>()?,
        },
        V::ContextPin(_) => CapabilityGrant::ContextPin,
        V::HttpRequest(g) => CapabilityGrant::HttpRequest {
            hosts: g
                .hosts
                .into_iter()
                .map(proto_to_host)
                .collect::<Result<_, _>>()?,
            methods: g
                .method_sets
                .into_iter()
                .map(|bits| HttpMethodSet::from_bits_truncate(bits as u16))
                .collect(),
        },

        V::McpTool(g) => CapabilityGrant::McpTool {
            server_id: McpServerId(
                Uuid::parse_str(&g.server_id)
                    .map_err(|_| CapabilityError::InvalidBinding("mcp server id is not a UUID"))?,
            ),
            tool_patterns: g.tool_patterns,
        },
        V::McpServerManage(_) => CapabilityGrant::McpServerManage,

        V::A2aTask(g) => CapabilityGrant::A2ATask {
            peer_patterns: g.peer_patterns,
            skill_patterns: g.skill_patterns,
        },
        V::A2aPeerManage(_) => CapabilityGrant::A2APeerManage,

        V::Checkpoint(_) => CapabilityGrant::Checkpoint,

        V::MemoryRead(g) => CapabilityGrant::MemoryRead {
            namespace_prefix: g.namespace_prefix,
        },
        V::MemoryWrite(g) => CapabilityGrant::MemoryWrite {
            namespace_prefix: g.namespace_prefix,
        },
        V::MemoryAttest(g) => CapabilityGrant::MemoryAttest {
            namespace_prefix: g.namespace_prefix,
        },

        V::NetworkPolicy(g) => {
            let policy = g
                .policy
                .ok_or(CapabilityError::InvalidBinding("network policy missing"))?;
            CapabilityGrant::NetworkPolicy(proto_to_network_policy(policy)?)
        }
        V::PoolManage(_) => CapabilityGrant::PoolManage,
        V::RecipeManage(_) => CapabilityGrant::RecipeManage,
        // A pre-phase-6 blob carries an empty message here: `approval` absent,
        // the zero, `Deny` — the bottom it always meant.
        V::AgentBrokering(g) => CapabilityGrant::AgentBrokering {
            approval: proto_to_agent_approval(g.approval)?,
        },
        V::MeshInference(g) => CapabilityGrant::MeshInference {
            model_patterns: g.model_patterns,
        },
        V::SshDial(g) => CapabilityGrant::SshDial {
            target_device_uuids: g
                .target_device_uuids
                .into_iter()
                .map(|s| decode_device_uuid(s, SSH_DIAL_TARGET_NOT_A_UUID))
                .collect::<Result<_, _>>()?,
        },
        V::AgentForward(g) => CapabilityGrant::AgentForward {
            target_device_uuids: g
                .target_device_uuids
                .into_iter()
                .map(|s| decode_device_uuid(s, AGENT_FORWARD_TARGET_NOT_A_UUID))
                .collect::<Result<_, _>>()?,
        },
        V::Keryx(_) => CapabilityGrant::Keryx,
    })
}

/// [`CapabilityError::InvalidBinding`] reasons are static and append-only,
/// so each target-set variant carries its own.
const SSH_DIAL_TARGET_NOT_A_UUID: &str = "ssh_dial target_device_uuid is not a uuid";
const AGENT_FORWARD_TARGET_NOT_A_UUID: &str = "agent_forward target_device_uuid is not a uuid";

/// A target seat must be a uuid, and is stored CANONICAL (lowercase,
/// hyphenated) so the door's canonicalized target compares equal to a
/// grant minted with any accepted spelling — validate-at-decode, the
/// `decode_path_glob` precedent. `reason` is the caller's variant-specific
/// static, never a formatted string.
fn decode_device_uuid(s: String, reason: &'static str) -> Result<String, CapabilityError> {
    Uuid::parse_str(&s)
        .map(|u| u.to_string())
        .map_err(|_| CapabilityError::InvalidBinding(reason))
}

fn decode_path_glob(s: String) -> Result<PathGlob, CapabilityError> {
    PathGlob::new(s).map_err(|e: PathGlobError| match e {
        PathGlobError::Empty => CapabilityError::InvalidBinding("path glob empty"),
        PathGlobError::NotAbsolute => CapabilityError::InvalidBinding("path glob not absolute"),
        PathGlobError::ParentSegment => CapabilityError::InvalidBinding("path glob contains `..`"),
    })
}

fn host_to_proto(host: &HostPattern) -> proto::HostPatternProto {
    use proto::host_pattern_proto::Pattern as P;
    let pattern = match host {
        HostPattern::Exact(s) => P::Exact(s.clone()),
        HostPattern::SuffixMatch(s) => P::SuffixMatch(s.clone()),
        HostPattern::Any => P::Any(proto::UnitGrant {}),
    };
    proto::HostPatternProto {
        pattern: Some(pattern),
    }
}

fn proto_to_host(p: proto::HostPatternProto) -> Result<HostPattern, CapabilityError> {
    use proto::host_pattern_proto::Pattern as P;
    match p.pattern {
        Some(P::Exact(s)) => Ok(HostPattern::Exact(s)),
        Some(P::SuffixMatch(s)) => Ok(HostPattern::SuffixMatch(s)),
        Some(P::Any(_)) => Ok(HostPattern::Any),
        None => Err(CapabilityError::InvalidBinding("host pattern missing")),
    }
}

/// Encode a [`CredentialOperation`] to its stable proto form. Public
/// so other crates that embed this enum in their own encoded
/// payloads (notably `proxenos-sandbox`'s `EnvCredentialProto`)
/// can reuse the encoding rather than duplicating the discriminant
/// table. The proto tags are append-only per the capabilities proto.
pub fn cred_op_to_proto(op: &CredentialOperation) -> proto::CredentialOperationProto {
    use proto::credential_operation_proto::Op as O;
    let unit = || proto::UnitGrant {};
    let op = match op {
        CredentialOperation::HttpAuthBearer => O::HttpAuthBearer(unit()),
        CredentialOperation::HttpAuthBasic => O::HttpAuthBasic(unit()),
        CredentialOperation::GitHttpsAuth => O::GitHttpsAuth(unit()),
        CredentialOperation::GitSshAuth => O::GitSshAuth(unit()),
        CredentialOperation::EnvInject(s) => O::EnvInject(s.clone()),
        CredentialOperation::McpServerStdio => O::McpServerStdio(unit()),
        CredentialOperation::Generic => O::Generic(unit()),
    };
    proto::CredentialOperationProto { op: Some(op) }
}

/// Decode a [`CredentialOperation`] from its stable proto form.
/// Returns [`CapabilityError::InvalidBinding`] when the `op` oneof
/// is missing, which proto3 allows when a peer omits the field.
pub fn proto_to_cred_op(
    p: proto::CredentialOperationProto,
) -> Result<CredentialOperation, CapabilityError> {
    use proto::credential_operation_proto::Op as O;
    match p.op {
        Some(O::HttpAuthBearer(_)) => Ok(CredentialOperation::HttpAuthBearer),
        Some(O::HttpAuthBasic(_)) => Ok(CredentialOperation::HttpAuthBasic),
        Some(O::GitHttpsAuth(_)) => Ok(CredentialOperation::GitHttpsAuth),
        Some(O::GitSshAuth(_)) => Ok(CredentialOperation::GitSshAuth),
        Some(O::EnvInject(s)) => Ok(CredentialOperation::EnvInject(s)),
        Some(O::McpServerStdio(_)) => Ok(CredentialOperation::McpServerStdio),
        Some(O::Generic(_)) => Ok(CredentialOperation::Generic),
        None => Err(CapabilityError::InvalidBinding(
            "credential operation missing",
        )),
    }
}

// =============================================================================
// IsolationTier codec (byzantion/phase-8)
// =============================================================================

/// The approval rung onto its wire enum — shared with the recipe codec, whose
/// field 27 reuses this enum so a recipe's declared rung is byte-identical to
/// the grant `recipe_launch` issues from it (the `network_policy` precedent).
pub fn agent_approval_to_proto(a: AgentApproval) -> proto::AgentApprovalProto {
    match a {
        AgentApproval::Deny => proto::AgentApprovalProto::AgentApprovalDeny,
        AgentApproval::Prompt => proto::AgentApprovalProto::AgentApprovalPrompt,
    }
}

/// The wire enum back onto the rung. An unknown value — a rung a newer daemon
/// appended — fails CLOSED (the isolation-tier precedent), never narrowing
/// silently to `Deny`: this build cannot say what the grant meant.
pub fn proto_to_agent_approval(i: i32) -> Result<AgentApproval, CapabilityError> {
    match proto::AgentApprovalProto::try_from(i) {
        Ok(proto::AgentApprovalProto::AgentApprovalDeny) => Ok(AgentApproval::Deny),
        Ok(proto::AgentApprovalProto::AgentApprovalPrompt) => Ok(AgentApproval::Prompt),
        Err(_) => Err(CapabilityError::InvalidBinding(
            "agent_brokering approval is not a known rung",
        )),
    }
}

fn tier_to_proto(t: IsolationTier) -> proto::IsolationTierProto {
    match t {
        IsolationTier::Container => proto::IsolationTierProto::IsolationTierContainer,
        IsolationTier::SeparateKernel => proto::IsolationTierProto::IsolationTierSeparateKernel,
    }
}

fn proto_to_tier(i: i32) -> Result<IsolationTier, CapabilityError> {
    match proto::IsolationTierProto::try_from(i)
        .unwrap_or(proto::IsolationTierProto::IsolationTierUnspecified)
    {
        proto::IsolationTierProto::IsolationTierContainer => Ok(IsolationTier::Container),
        proto::IsolationTierProto::IsolationTierSeparateKernel => Ok(IsolationTier::SeparateKernel),
        proto::IsolationTierProto::IsolationTierUnspecified => {
            Err(CapabilityError::InvalidBinding(
                "isolation tier UNSPECIFIED (or unknown) is not a valid value",
            ))
        }
    }
}

// =============================================================================
// NetworkPolicy codec (v1.0/phase-3)
// =============================================================================
//
// Public so `proxenos-sandbox`'s codec can reuse them when encoding
// the sidecar `SandboxSpecProto.policy` field. The wire shape lives
// in `proto/capabilities.proto` (single source of truth) — both
// `NetworkPolicyGrant` and `SandboxSpecProto.policy` carry the same
// `NetworkPolicyProto`.

/// Encode a [`NetworkPolicy`] to its stable proto form.
pub fn network_policy_to_proto(policy: &NetworkPolicy) -> proto::NetworkPolicyProto {
    proto::NetworkPolicyProto {
        allowed_destinations: policy
            .allowed_destinations
            .iter()
            .map(allowed_destination_to_proto)
            .collect(),
        allow_http: policy.allow_http,
        mitm_enabled: policy.mitm_enabled,
        // None is encoded as the proto3 default (0); see policy.rs's
        // construction-time rejection of `Some(0)` for why this is
        // safe.
        bandwidth_cap_bps: policy.bandwidth_cap_bps.unwrap_or(0),
    }
}

/// Decode a [`NetworkPolicy`] from its stable proto form. Validation
/// runs via [`NetworkPolicy::new`] so the same construction-time
/// invariants (non-empty destinations, `Some(0)` rejection) apply on
/// the inbound side.
pub fn proto_to_network_policy(
    p: proto::NetworkPolicyProto,
) -> Result<NetworkPolicy, CapabilityError> {
    let allowed_destinations = p
        .allowed_destinations
        .into_iter()
        .map(proto_to_allowed_destination)
        .collect::<Result<Vec<_>, _>>()?;
    let bandwidth_cap_bps = match p.bandwidth_cap_bps {
        0 => None,
        n => Some(n),
    };
    NetworkPolicy::new(
        allowed_destinations,
        p.allow_http,
        p.mitm_enabled,
        bandwidth_cap_bps,
    )
}

fn allowed_destination_to_proto(d: &AllowedDestination) -> proto::AllowedDestinationProto {
    use proto::allowed_destination_proto::HostPattern as H;
    let host_pattern = match &d.host_pattern {
        DnsHostPattern::Exact(s) => H::Exact(s.clone()),
        DnsHostPattern::SubdomainGlob(s) => H::SubdomainGlob(s.clone()),
    };
    proto::AllowedDestinationProto {
        host_pattern: Some(host_pattern),
        ports: d.ports.iter().map(|p| *p as u32).collect(),
        protocols: d
            .protocols
            .iter()
            .map(|p| protocol_to_proto(*p) as i32)
            .collect(),
        // Written only when true: a row without the opt-in encodes exactly
        // as it did before the field existed (future/0158).
        allow_private_addresses: d.allow_private_addresses.then_some(true),
    }
}

fn proto_to_allowed_destination(
    p: proto::AllowedDestinationProto,
) -> Result<AllowedDestination, CapabilityError> {
    use proto::allowed_destination_proto::HostPattern as H;
    let host_pattern = match p.host_pattern {
        Some(H::Exact(s)) => DnsHostPattern::parse(&s)?,
        Some(H::SubdomainGlob(s)) => DnsHostPattern::parse(&format!("*.{s}"))?,
        None => {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "destination missing host pattern",
            ));
        }
    };
    let ports = p
        .ports
        .into_iter()
        .map(|p| {
            u16::try_from(p).map_err(|_| {
                CapabilityError::InvalidNetworkPolicy("port value does not fit in u16")
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let protocols = p
        .protocols
        .into_iter()
        .map(proto_to_protocol)
        .collect::<Result<Vec<_>, _>>()?;
    // Absent and an explicit `false` both decode as the deny default.
    Ok(AllowedDestination::new(host_pattern, ports, protocols)?
        .with_private_addresses(p.allow_private_addresses.unwrap_or(false)))
}

fn protocol_to_proto(p: Protocol) -> proto::ProtocolProto {
    match p {
        Protocol::Https => proto::ProtocolProto::ProtocolHttps,
        Protocol::Http => proto::ProtocolProto::ProtocolHttp,
        Protocol::Ssh => proto::ProtocolProto::ProtocolSsh,
        Protocol::Tcp => proto::ProtocolProto::ProtocolTcp,
    }
}

fn proto_to_protocol(i: i32) -> Result<Protocol, CapabilityError> {
    match proto::ProtocolProto::try_from(i).unwrap_or(proto::ProtocolProto::ProtocolUnspecified) {
        proto::ProtocolProto::ProtocolHttps => Ok(Protocol::Https),
        proto::ProtocolProto::ProtocolHttp => Ok(Protocol::Http),
        proto::ProtocolProto::ProtocolSsh => Ok(Protocol::Ssh),
        proto::ProtocolProto::ProtocolTcp => Ok(Protocol::Tcp),
        proto::ProtocolProto::ProtocolUnspecified => Err(CapabilityError::InvalidNetworkPolicy(
            "protocol UNSPECIFIED is not a valid value",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn cred(b: u8) -> CredentialId {
        let mut bytes = [0u8; 16];
        bytes[15] = b;
        CredentialId(Uuid::from_bytes(bytes))
    }

    fn server(b: u8) -> McpServerId {
        let mut bytes = [0u8; 16];
        bytes[15] = b;
        McpServerId(Uuid::from_bytes(bytes))
    }

    fn roundtrip(g: CapabilityGrant) {
        let bytes = encode_grant(&g);
        let decoded = decode_grant(&bytes).unwrap();
        assert_eq!(decoded, g, "round-trip diverged for {g:?}");
        // grant_kind_str should be stable across the round-trip.
        assert_eq!(grant_kind_str(&g), grant_kind_str(&decoded));
    }

    #[test]
    fn roundtrip_unit_variants() {
        for g in [
            CapabilityGrant::SystemMetadata,
            CapabilityGrant::TaskManage,
            CapabilityGrant::CapabilityIssue,
            CapabilityGrant::CredentialManage,
            CapabilityGrant::WasmModuleManage,
            CapabilityGrant::ContextPin,
            CapabilityGrant::McpServerManage,
            CapabilityGrant::A2APeerManage,
            CapabilityGrant::Checkpoint,
            CapabilityGrant::PoolManage,
            CapabilityGrant::RecipeManage,
        ] {
            roundtrip(g);
        }
    }

    #[test]
    fn agent_presence_uses_tag_28_and_cannot_replace_other_grants() {
        use crate::Attenuable as _;
        let agent = CapabilityGrant::agent_brokering_presence();
        assert_eq!(encode_grant(&agent), [0xe2, 0x01, 0]);
        assert_eq!(grant_kind_str(&agent), "agent_brokering");
        assert!(agent.is_at_most_as_permissive_as(&agent));
        for other in [
            CapabilityGrant::SystemMetadata,
            CapabilityGrant::RecipeManage,
        ] {
            assert!(!agent.is_at_most_as_permissive_as(&other));
            assert!(!other.is_at_most_as_permissive_as(&agent));
        }
    }

    /// gortyn/phase-6 (P6-18): tag 28's approval axis is IN PLACE, and every
    /// old reading narrows. A pre-phase-6 blob (the empty unit message) decodes
    /// to `Deny`; a `Deny` grant encodes to exactly those bytes; a `Prompt`
    /// grant round-trips, and an OLD decoder — whose tag 28 was the empty
    /// `UnitGrant` — reads its message as presence-only, the axis an unknown
    /// field it skips; a rung this build does not know fails CLOSED.
    #[test]
    fn the_tag_28_axis_is_in_place_and_every_old_reading_narrows() {
        use prost::Message as _;
        let legacy = [0xe2, 0x01, 0];
        assert_eq!(
            decode_grant(&legacy).unwrap(),
            CapabilityGrant::AgentBrokering {
                approval: AgentApproval::Deny
            },
            "an old blob decodes to the bottom rung it always meant"
        );
        assert_eq!(
            encode_grant(&CapabilityGrant::AgentBrokering {
                approval: AgentApproval::Deny
            }),
            legacy,
            "a deny grant is byte-identical to the legacy unit grant"
        );

        let prompt = CapabilityGrant::AgentBrokering {
            approval: AgentApproval::Prompt,
        };
        let bytes = encode_grant(&prompt);
        // Tag 28 (0xe2 0x01), a 2-byte message, field 1 = 1 (PROMPT).
        assert_eq!(bytes, [0xe2, 0x01, 0x02, 0x08, 0x01]);
        roundtrip(prompt);
        assert_eq!(
            proto::UnitGrant::decode(&bytes[3..]).unwrap(),
            proto::UnitGrant {},
            "an old decoder reads a prompt grant as presence only"
        );

        let unknown_rung = [0xe2, 0x01, 0x02, 0x08, 0x02];
        assert!(
            matches!(
                decode_grant(&unknown_rung),
                Err(CapabilityError::InvalidBinding(_))
            ),
            "a rung this build does not know fails closed, never narrows to deny"
        );
        assert_eq!(
            proto_to_agent_approval(7).unwrap_err().to_string(),
            "invalid binding: agent_brokering approval is not a known rung"
        );
    }

    /// The rung's ONE string mapping, both ways (the `path_kind_str` rule).
    #[test]
    fn the_approval_rung_strings_are_one_mapping() {
        for rung in [AgentApproval::Deny, AgentApproval::Prompt] {
            let expected = match rung {
                AgentApproval::Deny => "deny",
                AgentApproval::Prompt => "prompt",
            };
            assert_eq!(rung.as_str(), expected);
            assert_eq!(AgentApproval::from_str_exact(expected), Some(rung));
        }
        for unknown in ["", "Deny", "PROMPT", "auto", " prompt"] {
            assert_eq!(AgentApproval::from_str_exact(unknown), None, "{unknown:?}");
        }
        assert_eq!(AgentApproval::default(), AgentApproval::Deny);
    }

    /// [`GRANT_KIND_STRINGS`] is exactly the set of strings
    /// [`grant_kind_str`] can return — scraped from that function's own body,
    /// so a variant appended to one and not the other reds here rather than
    /// silently narrowing the `user:live` list scope by one kind.
    ///
    /// A scrape rather than an exhaustive `match`: several variants carry
    /// payloads with non-trivial constructors, and the thing worth pinning is
    /// the TABLE's completeness, not another round-trip.
    #[test]
    fn the_grant_kind_string_table_is_the_whole_match() {
        // Read from DISK, so a Windows checkout hands this CRLF: normalise, or
        // the `"\n}\n"` that closes the function below is never found.
        let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/codec.rs"))
            .expect("read this module's own source")
            .replace("\r\n", "\n");
        let start = src
            .find("pub fn grant_kind_str(")
            .expect("grant_kind_str is declared in this file");
        let body = &src[start..];
        let end = body
            .find("\n}\n")
            .expect("grant_kind_str has a closing brace");
        let body = &body[..end];
        let scraped: Vec<&str> = body
            .lines()
            .filter_map(|line| line.split_once("=> \""))
            .map(|(_, rest)| rest.split('"').next().expect("a closed string literal"))
            .collect();
        assert_eq!(
            scraped, GRANT_KIND_STRINGS,
            "GRANT_KIND_STRINGS must list grant_kind_str's arms, in order"
        );
        // The scrape has to have seen something, or an empty body would make
        // an empty table pass.
        assert_eq!(scraped.len(), 29, "29 grant kinds at future/0102");
    }

    #[test]
    fn roundtrip_credential_use() {
        roundtrip(CapabilityGrant::CredentialUse {
            credential_ids: vec![cred(1), cred(2)],
            operations: vec![
                CredentialOperation::HttpAuthBearer,
                CredentialOperation::EnvInject("FOO_TOKEN".into()),
                CredentialOperation::Generic,
            ],
        });
    }

    #[test]
    fn roundtrip_filesystem_grants() {
        roundtrip(CapabilityGrant::FilesystemRead {
            paths: vec![
                PathGlob::new("/etc/**").unwrap(),
                PathGlob::new("/usr/lib/main.so").unwrap(),
            ],
        });
        roundtrip(CapabilityGrant::FilesystemWrite {
            paths: vec![PathGlob::new("/tmp/**").unwrap()],
        });
    }

    #[test]
    fn roundtrip_http_request() {
        use crate::grant::HttpMethod;
        let mut methods = HttpMethodSet::empty();
        methods.insert(HttpMethod::Get);
        methods.insert(HttpMethod::Post);
        roundtrip(CapabilityGrant::HttpRequest {
            hosts: vec![
                HostPattern::Exact("api.example.com".into()),
                HostPattern::SuffixMatch(".internal".into()),
                HostPattern::Any,
            ],
            methods: vec![methods],
        });
    }

    #[test]
    fn roundtrip_mcp_tool_and_a2a() {
        roundtrip(CapabilityGrant::McpTool {
            server_id: server(7),
            tool_patterns: vec!["github.*".into(), "stripe.list_charges".into()],
        });
        roundtrip(CapabilityGrant::A2ATask {
            peer_patterns: vec!["peer-*".into()],
            skill_patterns: vec!["plan".into(), "review".into()],
        });
    }

    #[test]
    fn roundtrip_network_policy() {
        use crate::policy::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
        // Cover the destination matrix in one round-trip: exact +
        // subdomain glob; explicit ports + empty ports (R4); the
        // four protocols; both flags; bandwidth cap None and Some.
        let exact = AllowedDestination::new(
            DnsHostPattern::Exact("api.github.com".into()),
            vec![443],
            vec![Protocol::Https],
        )
        .unwrap();
        let glob_no_ports = AllowedDestination::new(
            DnsHostPattern::SubdomainGlob("github.com".into()),
            vec![],
            vec![Protocol::Https, Protocol::Ssh],
        )
        .unwrap();
        let multi_proto = AllowedDestination::new(
            DnsHostPattern::Exact("api.example.com".into()),
            vec![80, 8080],
            vec![Protocol::Http, Protocol::Tcp],
        )
        .unwrap();
        for (allow_http, mitm_enabled, bandwidth) in [
            (false, false, None),
            (true, false, Some(1_000_000)),
            (true, true, Some(u64::MAX)),
        ] {
            let policy = NetworkPolicy::new(
                vec![exact.clone(), glob_no_ports.clone(), multi_proto.clone()],
                allow_http,
                mitm_enabled,
                bandwidth,
            )
            .unwrap();
            roundtrip(CapabilityGrant::NetworkPolicy(policy));
        }
    }

    #[test]
    fn roundtrip_memory_grants() {
        for g in [
            CapabilityGrant::MemoryRead {
                namespace_prefix: "user/alice".into(),
            },
            CapabilityGrant::MemoryWrite {
                namespace_prefix: "user/alice/notes".into(),
            },
            CapabilityGrant::MemoryAttest {
                namespace_prefix: "user/alice".into(),
            },
        ] {
            roundtrip(g);
        }
    }

    #[test]
    fn roundtrip_sandbox_and_wasm_exec() {
        roundtrip(CapabilityGrant::SandboxExec {
            sandbox_patterns: vec!["builder-*".into()],
        });
        roundtrip(CapabilityGrant::WasmModuleExec {
            module_patterns: vec!["math.*".into()],
        });
    }

    #[test]
    fn roundtrip_sandbox_lifecycle_tiered() {
        // Full set, each single-tier set, and the empty (bottom) set all
        // round-trip through the tag-26 form — on both values of the
        // writable-binds axis (byzantion/9.11).
        roundtrip(CapabilityGrant::sandbox_lifecycle_all());
        for allow_writable_binds in [true, false] {
            roundtrip(CapabilityGrant::SandboxLifecycle {
                allowed_tiers: vec![IsolationTier::Container],
                allow_writable_binds,
            });
            roundtrip(CapabilityGrant::SandboxLifecycle {
                allowed_tiers: vec![IsolationTier::SeparateKernel],
                allow_writable_binds,
            });
            roundtrip(CapabilityGrant::SandboxLifecycle {
                allowed_tiers: vec![],
                allow_writable_binds,
            });
        }
    }

    #[test]
    fn legacy_unit_sandbox_lifecycle_decodes_to_all_tiers() {
        // A pre-8.3 blob encoded the empty `UnitGrant` at tag 6. That
        // exact wire form must decode MAXIMAL on both axes (all tiers +
        // writable binds) so the persisted owner template keeps full
        // authority across the upgrade — never to a bottom value, which
        // tag 26 expresses explicitly.
        let legacy = proto::CapabilityGrantProto {
            variant: Some(proto::capability_grant_proto::Variant::SandboxLifecycle(
                proto::UnitGrant {},
            )),
        };
        let decoded = decode_grant(&legacy.encode_to_vec()).unwrap();
        assert_eq!(decoded, CapabilityGrant::sandbox_lifecycle_all());
        // And it is NOT the bottom element.
        assert_ne!(
            decoded,
            CapabilityGrant::SandboxLifecycle {
                allowed_tiers: vec![],
                allow_writable_binds: false,
            }
        );
    }

    #[test]
    fn tiered_blob_without_writable_field_decodes_to_allowed() {
        // A pre-9.11 tag-26 blob carries NO writable-binds field; the
        // absent field must decode to TRUE (that era's grant was
        // unrestricted on the axis) — never to false, which would read
        // a historical grant as narrower than it was. An explicit false
        // stays distinguishable because the encoder always emits the
        // field (`roundtrip_sandbox_lifecycle_tiered` pins that leg).
        let pre = proto::CapabilityGrantProto {
            variant: Some(
                proto::capability_grant_proto::Variant::SandboxLifecycleTiered(
                    proto::SandboxLifecycleGrant {
                        allowed_tiers: vec![
                            proto::IsolationTierProto::IsolationTierSeparateKernel as i32,
                        ],
                        allow_writable_binds: None,
                    },
                ),
            ),
        };
        let decoded = decode_grant(&pre.encode_to_vec()).unwrap();
        assert_eq!(
            decoded,
            CapabilityGrant::SandboxLifecycle {
                allowed_tiers: vec![IsolationTier::SeparateKernel],
                allow_writable_binds: true,
            }
        );
    }

    #[test]
    fn sandbox_lifecycle_discriminant_is_stable() {
        assert_eq!(
            grant_kind_str(&CapabilityGrant::sandbox_lifecycle_all()),
            "sandbox_lifecycle"
        );
        assert_eq!(
            grant_kind_str(&CapabilityGrant::sandbox_lifecycle_any()),
            "sandbox_lifecycle"
        );
    }

    #[test]
    fn unknown_isolation_tier_fails_closed() {
        // A repeated-enum value outside the known set must be a decode
        // error, not silently dropped or mapped to a default tier.
        let msg = proto::CapabilityGrantProto {
            variant: Some(
                proto::capability_grant_proto::Variant::SandboxLifecycleTiered(
                    proto::SandboxLifecycleGrant {
                        allowed_tiers: vec![999],
                        allow_writable_binds: None,
                    },
                ),
            ),
        };
        assert!(decode_grant(&msg.encode_to_vec()).is_err());
    }

    #[test]
    fn roundtrip_mesh_inference() {
        roundtrip(CapabilityGrant::MeshInference {
            model_patterns: vec!["qwen/*".into(), "openai/gpt-oss-120b".into()],
        });
        roundtrip(CapabilityGrant::MeshInference {
            model_patterns: vec![],
        });
    }

    #[test]
    fn binding_kind_strs_roundtrip() {
        for k in [
            BindingKind::SessionBound,
            BindingKind::TaskBound,
            BindingKind::UserBound,
        ] {
            let s = binding_kind_str(k);
            assert_eq!(binding_kind_from_str(s), Some(k));
        }
        assert!(binding_kind_from_str("garbage").is_none());
    }

    #[test]
    fn pool_manage_discriminant_is_stable() {
        assert_eq!(grant_kind_str(&CapabilityGrant::PoolManage), "pool_manage");
    }

    #[test]
    fn recipe_manage_discriminant_is_stable() {
        assert_eq!(
            grant_kind_str(&CapabilityGrant::RecipeManage),
            "recipe_manage"
        );
    }

    #[test]
    fn mesh_inference_discriminant_is_stable() {
        assert_eq!(
            grant_kind_str(&CapabilityGrant::MeshInference {
                model_patterns: vec![]
            }),
            "mesh_inference"
        );
    }

    // ---- gortyn/2.2 (the fleet-SSH dial door) ----

    const UUID_A: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
    const UUID_B: &str = "0b1c2d3e-4f5a-4b6c-8d7e-9f0a1b2c3d4e";

    #[test]
    fn roundtrip_ssh_dial() {
        roundtrip(CapabilityGrant::SshDial {
            target_device_uuids: vec![UUID_A.into(), UUID_B.into()],
        });
        roundtrip(CapabilityGrant::SshDial {
            target_device_uuids: vec![],
        });
    }

    #[test]
    fn ssh_dial_discriminant_is_stable() {
        assert_eq!(
            grant_kind_str(&CapabilityGrant::SshDial {
                target_device_uuids: vec![]
            }),
            "ssh_dial"
        );
    }

    /// The oneof tag is the wire contract: field 27, wire type 2 encodes
    /// as the varint `0xDA 0x01`. A renumbered `.proto` fails here even
    /// though every round-trip still passes.
    #[test]
    fn ssh_dial_encodes_at_oneof_tag_27() {
        let bytes = encode_grant(&CapabilityGrant::SshDial {
            target_device_uuids: vec![UUID_A.into()],
        });
        assert_eq!(&bytes[..2], &[0xDA, 0x01], "oneof tag 27, wire type 2");
    }

    #[test]
    fn ssh_dial_rejects_non_uuid_targets() {
        for bad in [
            "mac-dev",
            "",
            "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh",
            "*",
        ] {
            let msg = proto::CapabilityGrantProto {
                variant: Some(proto::capability_grant_proto::Variant::SshDial(
                    proto::SshDialGrant {
                        target_device_uuids: vec![UUID_A.into(), bad.into()],
                    },
                )),
            };
            assert!(
                decode_grant(&msg.encode_to_vec()).is_err(),
                "{bad:?} must not decode as a dial target"
            );
        }
    }

    /// Any accepted uuid spelling decodes to the canonical lowercase
    /// hyphenated form, so a client-minted grant compares equal to the
    /// door's canonical target.
    #[test]
    fn ssh_dial_canonicalizes_targets_at_decode() {
        let upper = UUID_A.to_uppercase();
        let braced = format!("{{{UUID_A}}}");
        let simple = UUID_A.replace('-', "");
        let msg = proto::CapabilityGrantProto {
            variant: Some(proto::capability_grant_proto::Variant::SshDial(
                proto::SshDialGrant {
                    target_device_uuids: vec![upper, braced, simple],
                },
            )),
        };
        let decoded = decode_grant(&msg.encode_to_vec()).unwrap();
        assert_eq!(
            decoded,
            CapabilityGrant::SshDial {
                target_device_uuids: vec![UUID_A.into(), UUID_A.into(), UUID_A.into()],
            }
        );
    }

    // ---- gortyn/4.3 (the mesh agent-forwarding dialing seat) ----

    #[test]
    fn roundtrip_agent_forward() {
        roundtrip(CapabilityGrant::AgentForward {
            target_device_uuids: vec![UUID_A.into(), UUID_B.into()],
        });
        roundtrip(CapabilityGrant::AgentForward {
            target_device_uuids: vec![],
        });
    }

    #[test]
    fn agent_forward_discriminant_is_stable() {
        assert_eq!(
            grant_kind_str(&CapabilityGrant::AgentForward {
                target_device_uuids: vec![]
            }),
            "agent_forward"
        );
    }

    /// The oneof tag is the wire contract: field 29, wire type 2 encodes
    /// as the varint `0xEA 0x01`. A renumbered `.proto` fails here even
    /// though every round-trip still passes.
    #[test]
    fn agent_forward_encodes_at_oneof_tag_29() {
        let bytes = encode_grant(&CapabilityGrant::AgentForward {
            target_device_uuids: vec![UUID_A.into()],
        });
        assert_eq!(&bytes[..2], &[0xEA, 0x01], "oneof tag 29, wire type 2");
    }

    /// future/0102: tag 30 is the wire contract, and the grant has no payload.
    #[test]
    fn keryx_encodes_at_oneof_tag_30() {
        assert_eq!(encode_grant(&CapabilityGrant::Keryx), [0xF2, 0x01, 0]);
        assert_eq!(grant_kind_str(&CapabilityGrant::Keryx), "keryx");
        roundtrip(CapabilityGrant::Keryx);
    }

    /// The forward target set decodes under its OWN static reason, so a
    /// malformed tag-29 target is not reported as a dial target.
    #[test]
    fn agent_forward_rejects_non_uuid_targets() {
        for bad in [
            "mac-dev",
            "",
            "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh",
            "*",
        ] {
            let msg = proto::CapabilityGrantProto {
                variant: Some(proto::capability_grant_proto::Variant::AgentForward(
                    proto::AgentForwardGrant {
                        target_device_uuids: vec![UUID_A.into(), bad.into()],
                    },
                )),
            };
            let err = decode_grant(&msg.encode_to_vec())
                .expect_err(&format!("{bad:?} must not decode as a forward target"));
            assert!(
                matches!(
                    err,
                    CapabilityError::InvalidBinding(
                        "agent_forward target_device_uuid is not a uuid"
                    )
                ),
                "unexpected error for {bad:?}: {err:?}"
            );
        }
    }

    /// Any accepted uuid spelling decodes to the canonical lowercase
    /// hyphenated form, so a pre-issued grant compares equal to the
    /// door's canonical target.
    #[test]
    fn agent_forward_canonicalizes_targets_at_decode() {
        let upper = UUID_A.to_uppercase();
        let braced = format!("{{{UUID_A}}}");
        let simple = UUID_A.replace('-', "");
        let msg = proto::CapabilityGrantProto {
            variant: Some(proto::capability_grant_proto::Variant::AgentForward(
                proto::AgentForwardGrant {
                    target_device_uuids: vec![upper, braced, simple],
                },
            )),
        };
        let decoded = decode_grant(&msg.encode_to_vec()).unwrap();
        assert_eq!(
            decoded,
            CapabilityGrant::AgentForward {
                target_device_uuids: vec![UUID_A.into(), UUID_A.into(), UUID_A.into()],
            }
        );
    }
}
