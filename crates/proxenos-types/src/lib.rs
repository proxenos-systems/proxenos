// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Cross-phase identifier types shared across every Proxenos crate.
//!
//! Most identifiers are newtype wrappers around [`uuid::Uuid`]: `Display` and
//! `FromStr` come from the crate-internal `id_type!` macro, and `Serialize` /
//! `Deserialize` are derived with `#[serde(transparent)]` so each serializes as
//! a bare UUID string. [`NodeId`] is the exception — it wraps a validated
//! [`String`] (an operator node name, not a UUID) and routes serde through
//! `TryFrom<String>` so its empty-string guard holds on the deserialize path
//! too, not only through `new` / `FromStr`.
//!
//! Forward-declared types (those whose backing tables or subsystems appear in
//! later phases) are intentionally present from foundation/phase-1 so later
//! crates can reference them without circular-dependency churn.

#![deny(missing_docs)]

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;
use uuid::Uuid;

macro_rules! id_type {
    ($t:ident) => {
        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl FromStr for $t {
            type Err = uuid::Error;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s).map(Self)
            }
        }
    };
}

/// Identifier for a user.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UserId(pub Uuid);
id_type!(UserId);

/// Identifier for a client session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionId(pub Uuid);
id_type!(SessionId);

/// Forward-declared. The `tasks` table is introduced in Phase 5, but
/// `TaskId` is referenced from Phase 2 (capabilities bound to tasks) and
/// Phase 3 (credential handles granted to tasks).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub Uuid);
id_type!(TaskId);

/// Forward-declared. Introduced in Phase 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CapabilityId(pub Uuid);
id_type!(CapabilityId);

/// Forward-declared. Introduced in Phase 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CredentialId(pub Uuid);
id_type!(CredentialId);

/// Forward-declared. Introduced in Phase 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct HandleId(pub Uuid);
id_type!(HandleId);

/// Forward-declared. Introduced in Phase 4 (sandboxing). Identifies a
/// running container or VM that hosts an agent or a tool process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SandboxId(pub Uuid);
id_type!(SandboxId);

/// Forward-declared. Introduced in Phase 4. Identifies a WASM module
/// loaded into the daemon's WASM runtime for tool execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WasmModuleId(pub Uuid);
id_type!(WasmModuleId);

/// Forward-declared. Introduced in Phase 6 (MCP). Identifies an MCP
/// server registered with the daemon; appears in `CapabilityGrant::McpTool`
/// from Phase 2 onward so the grant variant can compile and round-trip
/// through the store before MCP itself ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct McpServerId(pub Uuid);
id_type!(McpServerId);

/// Identifier for a capability template. Templates are role-bound,
/// parameter-free descriptions that the engine instantiates into concrete
/// capabilities at session/task creation time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CapabilityTemplateId(pub Uuid);
id_type!(CapabilityTemplateId);

/// Identifier for an operator-configured backend instance — one running
/// inference backend (oMLX / Lemonade / vLLM / a hosted provider) the daemon
/// reaches over an OpenAI-compatible endpoint. Introduced in v1.0/phase-1
/// (pool registry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct BackendInstanceId(pub Uuid);
id_type!(BackendInstanceId);

/// Identifier for a pool — one `(backend instance × model-variant ×
/// serving-variant)` the routing engine can dispatch to. Introduced in
/// v1.0/phase-1 (pool registry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PoolId(pub Uuid);
id_type!(PoolId);

/// Identifier for a harness recipe — one declarative spec for launching an
/// agentic harness in a sandbox (setup command, entrypoint, mounts, network
/// policy, endpoint config). Introduced in v1.0/phase-4 (harness recipes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RecipeId(pub Uuid);
id_type!(RecipeId);

/// Identifier of an in-daemon async job (v1.0/8.2 — the submit →
/// status-poll pattern over the two recorded long RPCs). In-memory
/// only: jobs are session-scoped and never persisted (they do not
/// survive daemon restart — a recorded limitation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub Uuid);
id_type!(JobId);

/// A mesh-routable node identity. v1.0 constructs exactly one,
/// [`NodeId::local`]; the type is used everywhere a pool or backend is
/// addressed so the v2.0 mesh generalization adds rows (more nodes), not
/// columns (Architecture Amendment 07 §1).
///
/// Unlike the UUID identifier family above, `NodeId` wraps a [`String`]: a
/// node identity is an operator-meaningful name (`local`), not a random
/// UUID, so it intentionally does not use the `id_type!` macro. Its
/// `FromStr` / [`NodeId::new`] normalize case and validate the value as a
/// single DNS label (`[a-z0-9-]`, 1–63 chars, no leading/trailing hyphen),
/// so a blank or structurally-invalid value can never masquerade as a valid
/// node and the name is safe to use unescaped in cgroup/systemd scope names,
/// filesystem paths, and (v2.0) mesh addressing.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
// NOT `transparent`: serde must route the inbound value through
// `TryFrom<String>` so the normalize-and-validate guard holds on the
// deserialize path (a DB row / wire value), not only through `new` /
// `FromStr`. `into = "String"` keeps the serialized form a bare string.
#[serde(into = "String", try_from = "String")]
pub struct NodeId(String);

impl From<NodeId> for String {
    fn from(node: NodeId) -> Self {
        node.0
    }
}

impl TryFrom<String> for NodeId {
    type Error = NodeIdError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        NodeId::new(s)
    }
}

impl NodeId {
    /// The single node in a v1.0 single-machine deployment.
    pub fn local() -> Self {
        NodeId("local".to_string())
    }

    /// Construct from a raw node name, normalizing case and validating
    /// the result as a single DNS label.
    ///
    /// Lowercases ASCII (DNS is case-insensitive), then requires: 1–63
    /// characters, each of `[a-z0-9-]`, with no leading or trailing
    /// hyphen. `"local"` — the v1.0 default — passes unchanged.
    pub fn new(name: impl Into<String>) -> Result<Self, NodeIdError> {
        let name = name.into().to_ascii_lowercase();
        if name.is_empty() {
            return Err(NodeIdError::Empty);
        }
        if name.len() > 63 {
            return Err(NodeIdError::TooLong);
        }
        if name.starts_with('-') || name.ends_with('-') {
            return Err(NodeIdError::HyphenEdge);
        }
        if !name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(NodeIdError::InvalidCharacter);
        }
        Ok(NodeId(name))
    }

    /// The underlying node name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl FromStr for NodeId {
    type Err = NodeIdError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        NodeId::new(s)
    }
}

/// Reason a [`NodeId`] could not be constructed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeIdError {
    /// The node name was the empty string.
    Empty,
    /// The node name exceeded the 63-character DNS-label limit.
    TooLong,
    /// The node name began or ended with a hyphen.
    HyphenEdge,
    /// The node name contained a character outside `[a-z0-9-]`.
    InvalidCharacter,
}

impl fmt::Display for NodeIdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            NodeIdError::Empty => "node id cannot be empty",
            NodeIdError::TooLong => "node id exceeds 63 characters",
            NodeIdError::HyphenEdge => "node id cannot start or end with a hyphen",
            NodeIdError::InvalidCharacter => "node id must contain only [a-z0-9-]",
        })
    }
}

impl std::error::Error for NodeIdError {}

/// The immediate requestor of a consequential operation — Amendment 03's
/// Principle 14 made a type (byzantion/3.2; `future/0040` trigger 1).
///
/// Where the identity tuple says "this user is doing X", the requestor says
/// "this specific entity, acting on that authority, is making this call right
/// now". It WRAPS the existing threading seam additively: the
/// `(actor_user, actor_session, actor_task, actor_sandbox)` audit columns stay
/// first-class and stay reserved for **local** principals; a foreign
/// principal's enrichment rides append-only audit *payload* fields, never the
/// actor columns (the `future/0040` shape — the superseded
/// `requestor_kind`/`requestor_id` columns are not resurrected).
///
/// `Task` / `Sandbox` variants stay v3+ (agent-OS work); the enum is
/// `#[non_exhaustive]` so their arrival is non-breaking.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requestor {
    /// A direct call from a connected local client session. The session-less
    /// HTTP inference path uses `Session(SessionId(Uuid::nil()))` — the
    /// documented single-user convenience, not a licence to attribute
    /// without a principal.
    Session(SessionId),
    /// A kernel-initiated operation (no external principal); `reason` names
    /// the initiating subsystem/trigger for the audit trail.
    Kernel {
        /// What kernel work initiated the operation (e.g. a periodic task
        /// name) — an audit datum, never branched on.
        reason: String,
    },
    /// A verified fleet peer calling over the mesh ingress (`proxenos/stoa/1`),
    /// its authority carried by a signed capability envelope — the v1.0/8r
    /// seat boundary. No session is ever minted for a fleet peer; this
    /// variant IS the attribution.
    ///
    /// Field shape deviation from Amendment 03's sketch
    /// (`node_id: NodeId`), recorded at byzantion/3.2: the amendment predates
    /// ADR 0015's dissolution of overlay addressing — the stable cross-node
    /// identity is the device UUID (ADR 0011) and the transport ground truth
    /// is the TLS-verified `EndpointId`, so the variant carries both;
    /// [`NodeId`] remains the pool-registry name type.
    FleetPeer {
        /// The issuer's device UUID, resolved by envelope verification
        /// against the serving seat's installed `AuthorizedSet`.
        device_uuid: String,
        /// The presenting peer's TLS-verified Ed25519 `EndpointId` bytes.
        endpoint_id: [u8; 32],
        /// The originating session on the issuer seat — a foreign UUID here,
        /// an attribution datum never resolved locally. Inside the signed
        /// envelope payload, so the attribution is non-forgeable end to end.
        on_behalf_of: SessionId,
    },
}

/// A 128-bit globally-unique identifier in canonical (RFC 4122 / string)
/// byte order.
///
/// Introduced in v1.0/phase-12 (the native-Windows HCS sandbox backend). A
/// per-sandbox Hyper-V **compute-system GUID** doubles as the **HvSocket
/// `VmId`** the hypervisor stamps onto an inbound control connection, so the
/// Windows backend attributes a connecting utility VM by this value: it is
/// what [`proxenos_ipc::PeerInfo::vm_id`](../proxenos_ipc/struct.PeerInfo.html)
/// carries and the key of the backend-local `Guid -> SandboxId` map. The
/// 128-bit GUID does not fit the frozen
/// `SandboxRegistry::attribute_connection_vsock(cid: u32)` slot, which is
/// exactly why attribution rides that backend-local map and the trait stays
/// frozen. The field exists on every platform (only the Windows backend ever
/// sets a `Some` value), so no cross-platform type changes.
///
/// # Byte order (read before converting to/from a Windows `GUID`)
///
/// The inner `[u8; 16]` is stored in **canonical string order**: byte `[0]`
/// is the first hex pair of the `8-4-4-4-12` rendering (RFC-4122 /
/// "big-endian" order). [`Display`](fmt::Display) and [`FromStr`] use that
/// order verbatim (delegating to [`uuid::Uuid`] purely as a
/// formatter/parser, never for identity semantics). A Microsoft `GUID` struct
/// (`windows_sys::core::GUID`) instead stores `Data1`/`Data2`/`Data3`
/// **little-endian** in memory; the `GUID <-> Guid` conversion that bridges the
/// FFI boundary lives in `proxenos-hcs` (v1.0/phase-12 M12.2) and performs that
/// field byte-swap explicitly. Keeping `Guid` canonical localizes the one
/// endianness hazard to that single conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Guid([u8; 16]);

impl Guid {
    /// Construct from 16 raw bytes in canonical (string / big-endian) order.
    /// A Windows `GUID`'s little-endian `Data1`/`Data2`/`Data3` must be
    /// byte-swapped into this order first (done at the FFI boundary in
    /// `proxenos-hcs`).
    pub const fn from_bytes(bytes: [u8; 16]) -> Self {
        Guid(bytes)
    }

    /// The 16 raw bytes in canonical (string / big-endian) order.
    pub const fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    /// Consume into the 16 raw bytes in canonical (string / big-endian) order.
    pub const fn into_bytes(self) -> [u8; 16] {
        self.0
    }
}

impl fmt::Display for Guid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Render via uuid for the canonical lowercase 8-4-4-4-12 form; the byte
        // order is identical (both canonical/big-endian). uuid is used only as
        // a formatter here, not for identity semantics.
        fmt::Display::fmt(&Uuid::from_bytes(self.0), f)
    }
}

impl FromStr for Guid {
    type Err = uuid::Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::parse_str(s).map(|u| Guid(u.into_bytes()))
    }
}

/// Cap on ONE inference request or response body, in bytes — the workspace's
/// single inference body-size bound.
///
/// It lives here, in the identifier crate every other crate already depends on,
/// because the three planes that must agree on it cannot see each other:
/// `proxenos-endpoint` is CI-forbidden from depending on `proxenos-mesh` (the
/// grant-plane dependency guard), and `proxenos-mesh` is feature-gated off in
/// the default build. Three enforcement points:
///
/// - the mesh serving plane's `InfChunk` accumulator (the request direction,
///   where this bound started life);
/// - the endpoint router's `DefaultBodyLimit` — the loopback host listener AND
///   every per-sandbox `ChannelListener`, both of which had axum's 2 MiB
///   default and so refused ~32× smaller than the plane beside them, with a
///   plain-text 413 emitted by the extractor before any handler ran;
/// - the requester-side buffer for a mesh peer's non-streamed RESPONSE, which
///   had no cumulative bound at all (only the 4 MiB per-frame `MAX_FRAME_LEN`).
///
/// The peer or client is an admitted fleet member or a loopback caller, so this
/// is a sanity bound against a runaway writer, not an authorization surface;
/// vision payloads sit comfortably inside it.
pub const MAX_REQUEST_BODY_BYTES: usize = 64 * 1024 * 1024;

/// The fleet-SSH relay's post-switch chunk bound, in bytes — ONE constant for
/// BOTH directions at BOTH ends (gortyn/2.2): the daemon door's read size and
/// its inbound `StdinChunk` check, and the `proxenos-ssh` client's read size
/// and its inbound `OutputChunk` check.
///
/// An oversize chunk is a non-conforming peer and ends the relay, so the two
/// ends MUST agree. As two `64 * 1024` literals they could drift — a
/// daemon-side bump would have made every deployed client kill every sizeable
/// transfer. It lives here for the reason [`MAX_REQUEST_BODY_BYTES`] does: the
/// identifier crate is the one place the kernel and the client both already
/// see. 64 KiB sits above the mesh splice's 32 KiB reads and far below the
/// 16 MiB IPC frame cap.
pub const SSH_CHUNK_MAX: usize = 64 * 1024;

/// Lowercase hex encoding of `bytes` — the workspace's ONE implementation of
/// the `{b:02x}` render (hash digests, nonces, endpoint ids, fingerprints).
/// Writing to a `String` is infallible, so this never errors.
pub fn hex(bytes: &[u8]) -> String {
    use fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[cfg(test)]
mod tests {
    macro_rules! test_id_type {
        ($mod_name:ident, $t:ident) => {
            mod $mod_name {
                use crate::$t;
                use std::str::FromStr;

                const SAMPLE: &str = "00000000-0000-4000-8000-000000000001";

                #[test]
                fn display_roundtrip() {
                    let original = $t::from_str(SAMPLE).unwrap();
                    let rendered = original.to_string();
                    let parsed = $t::from_str(&rendered).unwrap();
                    assert_eq!(original, parsed);
                }

                #[test]
                fn json_roundtrip() {
                    let original = $t::from_str(SAMPLE).unwrap();
                    let json = serde_json::to_string(&original).unwrap();
                    // `#[serde(transparent)]` must serialize as a bare quoted UUID string.
                    assert_eq!(json, format!("\"{SAMPLE}\""));
                    let parsed: $t = serde_json::from_str(&json).unwrap();
                    assert_eq!(original, parsed);
                }
            }
        };
    }

    test_id_type!(user_id, UserId);
    test_id_type!(session_id, SessionId);
    test_id_type!(task_id, TaskId);
    test_id_type!(capability_id, CapabilityId);
    test_id_type!(credential_id, CredentialId);
    test_id_type!(handle_id, HandleId);
    test_id_type!(sandbox_id, SandboxId);
    test_id_type!(wasm_module_id, WasmModuleId);
    test_id_type!(mcp_server_id, McpServerId);
    test_id_type!(capability_template_id, CapabilityTemplateId);
    test_id_type!(backend_instance_id, BackendInstanceId);
    test_id_type!(pool_id, PoolId);
    test_id_type!(recipe_id, RecipeId);

    mod node_id {
        use crate::{NodeId, NodeIdError};
        use std::str::FromStr;

        #[test]
        fn local_is_local() {
            assert_eq!(NodeId::local().as_str(), "local");
        }

        #[test]
        fn display_roundtrip() {
            let original = NodeId::new("local").unwrap();
            let parsed = NodeId::from_str(&original.to_string()).unwrap();
            assert_eq!(original, parsed);
        }

        #[test]
        fn json_roundtrip_is_bare_string() {
            let original = NodeId::local();
            let json = serde_json::to_string(&original).unwrap();
            // NodeId serializes as a bare quoted string — via #[serde(into =
            // "String")], deliberately NOT #[serde(transparent)] (see the type).
            assert_eq!(json, "\"local\"");
            let parsed: NodeId = serde_json::from_str(&json).unwrap();
            assert_eq!(original, parsed);
        }

        #[test]
        fn rejects_empty() {
            assert_eq!(NodeId::new(""), Err(NodeIdError::Empty));
            assert!(NodeId::from_str("").is_err());
        }

        #[test]
        fn accepts_valid_dns_labels() {
            assert!(NodeId::new("local").is_ok());
            assert!(NodeId::new("node-1").is_ok());
            assert!(NodeId::new("a").is_ok());
            assert!(NodeId::new("host-name-2").is_ok());
            assert!(NodeId::new("a".repeat(63)).is_ok()); // 63 = the label max
        }

        #[test]
        fn normalizes_case() {
            assert_eq!(NodeId::new("Node-A").unwrap().as_str(), "node-a");
            // The serde deserialize path routes through `TryFrom<String>` ->
            // `new`, so it normalizes identically.
            assert_eq!(
                NodeId::try_from("LOCAL".to_string()).unwrap().as_str(),
                "local"
            );
        }

        #[test]
        fn rejects_invalid_dns_labels() {
            use NodeIdError::*;
            assert_eq!(NodeId::new("a".repeat(64)), Err(TooLong));
            assert_eq!(NodeId::new("-x"), Err(HyphenEdge));
            assert_eq!(NodeId::new("x-"), Err(HyphenEdge));
            assert_eq!(NodeId::new("a.b"), Err(InvalidCharacter));
            assert_eq!(NodeId::new("under_score"), Err(InvalidCharacter));
            assert_eq!(NodeId::new("two words"), Err(InvalidCharacter));
        }

        #[test]
        fn deserialize_rejects_empty() {
            // The serde path must enforce the same guard as `new` / `from_str`
            // (`#[serde(try_from = "String")]`), else a blank DB/wire value in
            // 1.3 would deserialize into an invalid NodeId.
            assert!(serde_json::from_str::<crate::NodeId>("\"\"").is_err());
        }
    }

    mod guid {
        use crate::Guid;
        use std::collections::HashMap;
        use std::str::FromStr;

        // Port 52000's VSOCK-template service GUID (ADR 0013) — a fixed,
        // human-checkable value that guards the canonical byte->string mapping
        // (the one real endianness trap when bridging a Windows `GUID`).
        const BYTES: [u8; 16] = [
            0x00, 0x00, 0xcb, 0x20, 0xfa, 0xcb, 0x11, 0xe6, 0xbd, 0x58, 0x64, 0x00, 0x6a, 0x79,
            0x86, 0xd3,
        ];
        const CANONICAL: &str = "0000cb20-facb-11e6-bd58-64006a7986d3";

        #[test]
        fn fixed_bytes_render_canonical() {
            assert_eq!(Guid::from_bytes(BYTES).to_string(), CANONICAL);
        }

        #[test]
        fn from_str_roundtrip() {
            let g = Guid::from_str(CANONICAL).unwrap();
            assert_eq!(g.as_bytes(), &BYTES);
            assert_eq!(g.into_bytes(), BYTES);
            assert_eq!(g.to_string(), CANONICAL);
        }

        #[test]
        fn parse_is_case_insensitive_and_renders_lowercase() {
            let g = Guid::from_str("0000CB20-FACB-11E6-BD58-64006A7986D3").unwrap();
            assert_eq!(g.to_string(), CANONICAL);
        }

        #[test]
        fn usable_as_hashmap_key() {
            let mut m: HashMap<Guid, u32> = HashMap::new();
            m.insert(Guid::from_bytes(BYTES), 7);
            assert_eq!(m.get(&Guid::from_str(CANONICAL).unwrap()), Some(&7));
        }

        #[test]
        fn rejects_garbage() {
            assert!(Guid::from_str("not-a-guid").is_err());
        }
    }

    #[test]
    fn hex_renders_lowercase_pairs() {
        assert_eq!(super::hex(&[0x00, 0x0f, 0xa5, 0xff]), "000fa5ff");
        assert_eq!(super::hex(&[]), "");
    }
}
