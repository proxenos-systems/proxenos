// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! [`CapabilityGrant`] and the helper types each variant uses to express
//! its scope, plus the [`Attenuable`] trait that defines the partial
//! order on grants.
//!
//! Attenuation is the foundation of the capability model: a child grant
//! may authorize strictly fewer operations than its parent, never more.
//! The trait's match-arm-per-variant body is the canonical statement of
//! the lattice; later phases that add variants extend the match.

use crate::policy::NetworkPolicy;
use proxenos_types::{CredentialId, McpServerId};

// =============================================================================
// PathGlob
// =============================================================================

/// A path pattern supporting `*` (any segment), `**` (any path), and `?`
/// (single character).
///
/// Canonicalized on construction: must be absolute (start with `/`),
/// must not contain `..`, must not have a trailing `/` other than the
/// root. Phase 2 uses string-level canonicalization only;
/// platform-specific Unicode normalization (macOS NFD on
/// case-insensitive HFS+/APFS) is deferred to Phase 5 when the glob is
/// actually used to gate filesystem syscalls.
//
// TODO(phase-5): NFD canonicalization on macOS for HFS+/APFS volumes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PathGlob(String);

/// Reasons [`PathGlob::new`] rejects an input.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathGlobError {
    /// The input was empty.
    #[error("path glob cannot be empty")]
    Empty,
    /// The path was relative; only absolute paths (starting with `/`)
    /// are accepted.
    #[error("path glob must be absolute (start with `/`)")]
    NotAbsolute,
    /// The path contains a `..` segment, which is not canonical.
    #[error("path glob must not contain `..` segments")]
    ParentSegment,
}

impl PathGlob {
    /// Construct a canonicalized [`PathGlob`].
    pub fn new(s: impl Into<String>) -> Result<Self, PathGlobError> {
        let s: String = s.into();
        if s.is_empty() {
            return Err(PathGlobError::Empty);
        }
        if !s.starts_with('/') {
            return Err(PathGlobError::NotAbsolute);
        }
        if s.split('/').any(|seg| seg == "..") {
            return Err(PathGlobError::ParentSegment);
        }
        // Strip a trailing slash unless the whole path is just "/".
        let trimmed = if s.len() > 1 && s.ends_with('/') {
            s.trim_end_matches('/').to_string()
        } else {
            s
        };
        Ok(PathGlob(trimmed))
    }

    /// Returns `true` iff every concrete path matched by `self` is also
    /// matched by `other`. The comparison is over the textual glob
    /// patterns, segment by segment, with `**` matching any number of
    /// segments and `*`/`?` matching within a segment.
    pub fn is_subset_of(&self, other: &Self) -> bool {
        glob_pattern_is_subset(&self.0, &other.0)
    }

    /// The canonical glob string.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// =============================================================================
// HostPattern
// =============================================================================

/// A host-name pattern for [`CapabilityGrant::HttpRequest`] (Phase 5).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HostPattern {
    /// Exact-match hostname (e.g. `"api.example.com"`).
    Exact(String),
    /// Suffix match: `".example.com"` matches any subdomain of
    /// `example.com` but not `example.com` itself.
    SuffixMatch(String),
    /// Matches any host. Only useful as a parent for narrowing.
    Any,
}

impl HostPattern {
    /// Returns `true` iff every concrete host matched by `self` is also
    /// matched by `other`.
    pub fn is_subset_of(&self, other: &Self) -> bool {
        match (self, other) {
            (_, HostPattern::Any) => true,
            (HostPattern::Any, _) => false,
            (HostPattern::Exact(c), HostPattern::Exact(p)) => c == p,
            (HostPattern::Exact(c), HostPattern::SuffixMatch(p)) => c.ends_with(p.as_str()),
            (HostPattern::SuffixMatch(c), HostPattern::SuffixMatch(p)) => c.ends_with(p.as_str()),
            (HostPattern::SuffixMatch(_), HostPattern::Exact(_)) => false,
        }
    }
}

// =============================================================================
// HttpMethod / HttpMethodSet
// =============================================================================

/// HTTP methods that [`CapabilityGrant::HttpRequest`] can authorize.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum HttpMethod {
    /// `GET`
    Get = 1 << 0,
    /// `HEAD`
    Head = 1 << 1,
    /// `POST`
    Post = 1 << 2,
    /// `PUT`
    Put = 1 << 3,
    /// `PATCH`
    Patch = 1 << 4,
    /// `DELETE`
    Delete = 1 << 5,
    /// `OPTIONS`
    Options = 1 << 6,
    /// `TRACE`
    Trace = 1 << 7,
    /// `CONNECT`
    Connect = 1 << 8,
}

/// Bitmask set of [`HttpMethod`]. Subset comparison is bitwise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct HttpMethodSet(u16);

impl HttpMethodSet {
    /// An empty set.
    pub const fn empty() -> Self {
        Self(0)
    }

    /// All methods set.
    pub const fn all() -> Self {
        Self(0x01FF)
    }

    /// Construct from a single method.
    pub const fn from_method(m: HttpMethod) -> Self {
        Self(m as u16)
    }

    /// Add a method to the set.
    pub fn insert(&mut self, m: HttpMethod) {
        self.0 |= m as u16;
    }

    /// Returns `true` iff `m` is in the set.
    pub fn contains(&self, m: HttpMethod) -> bool {
        self.0 & (m as u16) != 0
    }

    /// Returns `true` iff every method in `self` is in `other`.
    pub fn is_subset_of(&self, other: &Self) -> bool {
        (self.0 & other.0) == self.0
    }

    /// Raw bitmask, primarily for proto encoding.
    pub fn bits(&self) -> u16 {
        self.0
    }

    /// Construct from a raw bitmask.
    pub fn from_bits_truncate(bits: u16) -> Self {
        Self(bits & Self::all().0)
    }
}

// =============================================================================
// CredentialOperation
// =============================================================================

/// Operation kinds a credential capability can authorize against a
/// credential. Phase 3 implements the semantics; Phase 2 holds the
/// shape so the variant compiles and round-trips.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum CredentialOperation {
    /// Use as `Authorization: Bearer …`.
    HttpAuthBearer,
    /// Use as HTTP Basic auth.
    HttpAuthBasic,
    /// Use as HTTPS Git authentication.
    GitHttpsAuth,
    /// Use as SSH Git authentication.
    GitSshAuth,
    /// Inject as the named environment variable.
    EnvInject(String),
    /// Attach to an MCP stdio subprocess's environment (Phase 6).
    McpServerStdio,
    /// Generic / unspecified operation.
    Generic,
}

// =============================================================================
// IsolationTier
// =============================================================================

/// The isolation strength a sandbox request may name — the attenuation
/// axis of [`CapabilityGrant::SandboxLifecycle`] (byzantion/phase-8).
///
/// `SeparateKernel` is the micro-VM floor ("at least a separate
/// kernel"); `Container` is the removed Linux container tier (ADR 0039). A
/// `SandboxLifecycle` grant lists the tiers its holder may *create*;
/// attenuation is set-subset, so a grant scoped to `{SeparateKernel}`
/// makes the VM floor MANDATORY for its holder. Kept self-contained
/// here (proxenos-capabilities cannot depend on proxenos-sandbox — the
/// `CredentialOperation` precedent); the kernel's `tier_of` maps the
/// wire `SandboxKindRequest` onto this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum IsolationTier {
    /// The Linux container tier, removed (ADR 0039). Stored grants still hold
    /// it; nothing that names it starts. Does NOT imply a separate kernel.
    Container,
    /// At least a separate kernel — a micro-VM (Linux: Firecracker;
    /// macOS AVF / Windows HCS already meet the floor).
    SeparateKernel,
}

impl IsolationTier {
    /// Every isolation tier — the maximal allowed-tier set. The legacy
    /// (pre-8.3) unit `sandbox_lifecycle` grant decodes to this, and the
    /// owner template carries it. Single source of truth for "all tiers"
    /// so the constructor and the legacy-decode path stay in lockstep if
    /// a tier is ever added.
    pub fn all() -> Vec<IsolationTier> {
        vec![IsolationTier::Container, IsolationTier::SeparateKernel]
    }
}

// =============================================================================
// AgentApproval
// =============================================================================

/// The approval axis of [`CapabilityGrant::AgentBrokering`] (gortyn/phase-6,
/// PRD decision 7): whether a sandbox holding the agent door may ASK its seat's
/// human to approve a signature that only an allowance (a `human_in_loop`
/// grant record) covers.
///
/// The order is `Deny < Prompt`, and `Deny` is the lattice BOTTOM — what every
/// pre-phase-6 tag-28 blob decodes to, and the default everywhere (a recipe
/// that says nothing, a raw grant that says nothing). An appended rung (a later
/// `auto`) extends the order. Deliberately NOT `#[non_exhaustive]`: a consumer
/// that decides on the rung should be made to decide on a new one, not to fall
/// through a wildcard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AgentApproval {
    /// Presence only: the door serves what standing records cover, and a
    /// request only an allowance covers is refused `prompt_unavailable`
    /// ("blocked, and it says so").
    #[default]
    Deny,
    /// The door may ask the seat's human — one sheet per signature, each ask
    /// spending one use of the allowance ("prompt me; I may not be around").
    Prompt,
}

impl AgentApproval {
    /// The append-only discriminant string — the ONE mapping, for a CLI flag,
    /// a recipe's rendering and the app (never `{:?}`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deny => "deny",
            Self::Prompt => "prompt",
        }
    }

    /// The rung a discriminant string names, or `None` for one this build
    /// does not know. The inverse of [`Self::as_str`].
    pub fn from_str_exact(s: &str) -> Option<Self> {
        [Self::Deny, Self::Prompt]
            .into_iter()
            .find(|rung| rung.as_str() == s)
    }

    /// The position on the axis. Explicit, not a derived `Ord`: a security
    /// lattice's order must not follow the declaration order by accident.
    fn rank(self) -> u8 {
        match self {
            Self::Deny => 0,
            Self::Prompt => 1,
        }
    }
}

// =============================================================================
// CapabilityGrant
// =============================================================================

/// The lattice of capability grants. Every variant is paired with a rule
/// in [`Attenuable::is_at_most_as_permissive_as`].
///
/// All variants for Phases 2–9 are declared here so the protobuf schema
/// for `CapabilityGrant` is stable from Phase 2 onward; later phases
/// extend the syscall handlers, not this enum. `#[non_exhaustive]`
/// preserves room for variants not anticipated here.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum CapabilityGrant {
    // ---- Phase 2 ----
    /// Bootstrap grant for low-power read operations: query the audit
    /// log, list own sessions, ping. Instantiated for every session.
    SystemMetadata,

    /// Manage tasks: create, pause, resume, cancel.
    TaskManage,

    /// Issue capabilities derived from templates. Held by the owner
    /// role.
    CapabilityIssue,

    // ---- Phase 3 ----
    /// Use a specific credential via a specific operation kind.
    CredentialUse {
        /// Credentials this grant authorizes use of.
        credential_ids: Vec<CredentialId>,
        /// Operation kinds this grant authorizes those credentials to
        /// be used for.
        operations: Vec<CredentialOperation>,
    },

    /// Enroll, rotate, and revoke credentials.
    CredentialManage,

    // ---- Phase 4 ----
    /// Create, signal, and destroy sandboxes. The `allowed_tiers` set
    /// bounds which isolation tiers the holder may CREATE
    /// (byzantion/phase-8): attenuation is set-subset; the empty set is
    /// the lattice bottom (no create authority — destroy/signal are
    /// tier-agnostic and always pass). The legacy pre-8.3 unit grant
    /// decodes to the maximal set (all tiers). `allow_writable_binds`
    /// is the second attenuation axis (byzantion/9.11), AND'd with the
    /// tier bound.
    SandboxLifecycle {
        /// Isolation tiers this grant authorizes creating.
        allowed_tiers: Vec<IsolationTier>,
        /// Whether the grant permits creating a sandbox that carries a
        /// WRITABLE host bind mount — the sandbox→host write window
        /// (byzantion/9.11). Boolean lattice, `true ≥ false`. Gates
        /// only writable binds: tmpfs, read-only binds, and socket
        /// mounts are not host write surfaces and pass regardless. A
        /// blob without the field (pre-9.11) decodes to `true`.
        allow_writable_binds: bool,
    },

    /// Execute commands or write files inside sandboxes whose names
    /// match one of the patterns.
    SandboxExec {
        /// Glob patterns applied to sandbox names.
        sandbox_patterns: Vec<String>,
    },

    /// Load and unload WASM modules into the daemon's runtime.
    WasmModuleManage,

    /// Invoke functions exported by WASM modules whose names match one
    /// of the patterns.
    WasmModuleExec {
        /// Glob patterns applied to module names.
        module_patterns: Vec<String>,
    },

    // ---- Phase 5 ----
    /// Read files within the listed path globs.
    FilesystemRead {
        /// Path globs the grant authorizes reads under.
        paths: Vec<PathGlob>,
    },

    /// Write files within the listed path globs.
    FilesystemWrite {
        /// Path globs the grant authorizes writes under.
        paths: Vec<PathGlob>,
    },

    /// Pin and unpin context blocks for a task.
    ContextPin,

    /// Issue HTTP requests to the listed hosts using the listed methods.
    HttpRequest {
        /// Host patterns the grant authorizes requests to.
        hosts: Vec<HostPattern>,
        /// Method sets allowed at those hosts.
        methods: Vec<HttpMethodSet>,
    },

    // ---- Phase 6 ----
    /// Call MCP tools on a specific server, restricted to the named or
    /// glob-matched tools.
    McpTool {
        /// MCP server the grant authorizes tool calls against.
        server_id: McpServerId,
        /// Glob patterns applied to tool names (e.g. `"github.get_*"`).
        tool_patterns: Vec<String>,
    },

    /// Configure MCP servers (add, remove, enable, disable).
    McpServerManage,

    // ---- Phase 7 ----
    /// Delegate tasks to A2A peers, restricted to the listed peer and
    /// skill patterns.
    A2ATask {
        /// Glob patterns applied to peer identifiers.
        peer_patterns: Vec<String>,
        /// Glob patterns applied to skill identifiers.
        skill_patterns: Vec<String>,
    },

    /// Configure A2A peers (add, remove, trust, distrust).
    A2APeerManage,

    // ---- Phase 8 ----
    /// Create, list, inspect, rewind, hydrate, and delete checkpoints.
    Checkpoint,

    // ---- Phase 9 ----
    /// Read memory entries under a namespace prefix.
    MemoryRead {
        /// Namespace prefix the grant authorizes reads under (no
        /// trailing `/`).
        namespace_prefix: String,
    },

    /// Write memory entries under a namespace prefix.
    MemoryWrite {
        /// Namespace prefix the grant authorizes writes under.
        namespace_prefix: String,
    },

    /// Attest to memory entries under a namespace prefix; requires
    /// session binding.
    MemoryAttest {
        /// Namespace prefix the grant authorizes attestations under.
        namespace_prefix: String,
    },

    // ---- v1.0/phase-3 (network policy framework) ----
    /// Authority to launch a sandbox with the given network policy.
    /// Checked at sandbox-create time AND re-checked by the egress
    /// proxy on every connection; the resulting sandbox's policy
    /// must be at-most-as-permissive-as this grant.
    NetworkPolicy(NetworkPolicy),

    // ---- v1.0/phase-1 (pool registry) ----
    /// Authority over the pool-registry management surface: register and
    /// remove backend instances, enable/disable pools, edit the model-keyed
    /// capability-class overrides — and read the registry over IPC. The pool
    /// registry is global system infrastructure with no per-user scoping, so
    /// reads are gated here too (design-note decision 4), unlike the
    /// owner-scoped sandbox/credential list paths.
    PoolManage,

    // ---- v1.0/phase-4 (harness recipes) ----
    /// Authority over the harness-recipe surface: register, remove, list,
    /// and get recipes — and launch one (`recipe_launch`, which pre-issues
    /// the capabilities the recipe declares). Like the pool registry, the
    /// recipe registry is global system infrastructure with no per-user
    /// scoping, so reads are gated here too. A future `RecipeLaunch` /
    /// `RecipeManage` split (launch-without-manage for delegated
    /// principals) is the `PoolObserve` precedent — the dispatch gates
    /// reads/manage/launch at distinguishable call sites so the split
    /// stays local.
    RecipeManage,

    // ---- byzantion/phase-4 (fleet inference) ----
    /// Authority to be served inference for matching models over the mesh
    /// data plane (`proxenos/inference/1`). Deliberately minimal: the
    /// model pattern is the ONLY attenuation axis — the capability
    /// envelope's audience already scopes the peer, and unused lattice
    /// axes are liability (byzantion/phase-4 ledger entry 5). Never
    /// template-seeded; minted daemon-internal per call (the requester's
    /// authorization source is the operator's `use_fleet_inference`
    /// config opt-in) and enforced by the serving seat's five-clause
    /// gate against the target pool's `model_variant_id`.
    MeshInference {
        /// Glob patterns over `model_variant_id`s this grant admits.
        model_patterns: Vec<String>,
    },

    /// Attach the brokered SSH-agent socket to a sandbox. Presence; the
    /// seat's factor-signed ssh-signing grants authorize signatures. The
    /// `approval` axis (gortyn/phase-6) says whether the sandbox may ASK a
    /// human for a signature only an allowance covers — `Deny` (the bottom,
    /// every pre-phase-6 grant) or `Prompt`. Every presence check requires
    /// [`Self::agent_brokering_presence`], which either rung satisfies.
    AgentBrokering {
        /// Whether a request only an allowance covers may be asked about.
        approval: AgentApproval,
    },

    // ---- gortyn/2.2 (the fleet-SSH dial door) ----
    /// Authority to dial the fleet-SSH bridge (IPC tag 102) to the named
    /// target seats. The target set is the ONLY attenuation axis — the
    /// serving seat's `ssh-admission` grant is the authority that matters
    /// (it names the dialer; it lives on the TARGET), so this engine-plane
    /// grant only scopes which seats a local session may ask the daemon
    /// to dial. Never template-seeded, and minted two ways, each narrow by
    /// construction and leaving a `capability.issued` row naming its
    /// targets:
    /// - the HOST door: `proxenos-ssh` mints a single-target instance per
    ///   dial through the session's `CapabilityIssue` (the app-attach
    ///   pattern);
    /// - a RECIPE (gortyn/5.1 P5-1b): `recipe_launch` pre-issues ONE
    ///   session-bound instance over exactly the recipe's declared
    ///   `<uuid>.mesh` seats, threaded in-process to the sandbox's egress
    ///   entry, which the egress proxy's `.mesh` branch re-checks per
    ///   CONNECT with `calling_sandbox` set.
    ///
    /// ADR 0031's `AgentBound` binding (per-agent dial authority) remains
    /// its deferred successor; the recipe pre-issue is session-bound.
    SshDial {
        /// Canonical lowercase hyphenated device uuids this grant admits
        /// as dial targets. Exact strings, never patterns: a device uuid
        /// is an identity. Empty = the lattice bottom (dials nothing).
        target_device_uuids: Vec<String>,
    },

    // ---- gortyn/4.3 (the mesh agent-forwarding dialing seat) ----
    /// Authority for a forwarding SSH-agent door to reach the named
    /// key-holding seats over `proxenos/ssh-agent/1`. A DIALING-seat control:
    /// it scopes WHICH SEAT a sandbox (or the host door) may forward to,
    /// never which keys — every key the target seat covers for this seat
    /// is reachable under it, and the signature verdict is the target
    /// seat's alone. A separate discriminant from
    /// [`SshDial`](CapabilityGrant::SshDial) because dialing a seat and
    /// using a seat's agent are different operations an organization
    /// ceiling must be able to separate. Never template-seeded:
    /// `recipe_launch` pre-issues a single-target instance from the
    /// recipe's declared target, or an owner issues one User-bound to arm
    /// the config-declared host door.
    AgentForward {
        /// Canonical lowercase hyphenated device uuids this grant admits
        /// as forwarding targets. Exact strings, never patterns: a device
        /// uuid is an identity. Empty = the lattice bottom (forwards
        /// nowhere), which is why a check's *required* value is always
        /// exactly the one target being asked for.
        target_device_uuids: Vec<String>,
    },

    // ---- future/0102 (seats hand each other the list and the set) ----
    /// Opens `proxenos/keryx/1`, the protocol over which seats hand each
    /// other the member list and the grant set, and nothing else. proxd mints
    /// it for itself, inside the envelope that proves to one other seat which
    /// seat is asking. A kind of its own because that envelope is valid from 24
    /// hours before to 24 hours after the clock of the seat that made it: at any
    /// other door it must be worth nothing. Never template-seeded, and no local
    /// door asks for it.
    Keryx,
}

impl CapabilityGrant {
    /// A [`SandboxLifecycle`](CapabilityGrant::SandboxLifecycle) grant
    /// permitting every isolation tier AND writable host binds — the
    /// owner/maximal grant (maximal on both axes), and the target the
    /// legacy unit grant decodes to.
    pub fn sandbox_lifecycle_all() -> Self {
        CapabilityGrant::SandboxLifecycle {
            allowed_tiers: IsolationTier::all(),
            allow_writable_binds: true,
        }
    }

    /// A tier- and mount-AGNOSTIC `SandboxLifecycle` *required* grant
    /// (bottom on both axes: the empty tier set ⊆ any held set, and
    /// `allow_writable_binds: false` ≤ any held value). Used to
    /// authorize destroy/signal, which act on an already-created
    /// sandbox regardless of its tier or mounts and so claim neither.
    /// Never persisted or sent on the wire — built and consumed
    /// in-process as the `required` side of a check.
    pub fn sandbox_lifecycle_any() -> Self {
        CapabilityGrant::SandboxLifecycle {
            allowed_tiers: Vec::new(),
            allow_writable_binds: false,
        }
    }

    /// The tag-28 grant's lattice BOTTOM — agent-door presence with no
    /// prompting (`approval: Deny`, what every pre-phase-6 blob decodes to).
    /// One value, two roles, like [`Self::sandbox_lifecycle_any`]: the grant
    /// an owner issues when a sandbox may use the brokered agent but never ask
    /// a human, and the REQUIRED value of every presence check (the door's
    /// per-request check, raw create, the host door's arming), which either
    /// held rung satisfies since `Deny ≤ Prompt`.
    pub fn agent_brokering_presence() -> Self {
        CapabilityGrant::AgentBrokering {
            approval: AgentApproval::Deny,
        }
    }
}

// =============================================================================
// Attenuable
// =============================================================================

/// Partial order on grants: `child.is_at_most_as_permissive_as(&parent)`
/// is `true` iff every operation `child` authorizes is also authorized
/// by `parent`. Reflexive (`g ≤ g`); cross-variant pairs are never
/// comparable.
pub trait Attenuable {
    /// Returns `true` iff `self` authorizes a subset of `parent`'s
    /// operations.
    fn is_at_most_as_permissive_as(&self, parent: &Self) -> bool;
}

impl Attenuable for CapabilityGrant {
    fn is_at_most_as_permissive_as(&self, parent: &Self) -> bool {
        use CapabilityGrant::*;
        match (self, parent) {
            // ---- Phase 2 ----
            (SystemMetadata, SystemMetadata) => true,
            (TaskManage, TaskManage) => true,
            (CapabilityIssue, CapabilityIssue) => true,

            // ---- Phase 3 ----
            (
                CredentialUse {
                    credential_ids: ci,
                    operations: co,
                },
                CredentialUse {
                    credential_ids: pi,
                    operations: po,
                },
            ) => ci.iter().all(|id| pi.contains(id)) && co.iter().all(|op| po.contains(op)),
            (CredentialManage, CredentialManage) => true,

            // ---- Phase 4 ----
            // Set-subset on allowed tiers (byzantion/phase-8) AND'd with
            // the boolean writable-binds axis (byzantion/9.11, true ≥
            // false). An empty-tier, non-writable child authorizes
            // creating nothing ⇒ ≤ any parent (the destroy/signal
            // agnostic required transient rides this arm); a
            // strict-superset child is not ≤ a narrower parent on
            // either axis.
            (
                SandboxLifecycle {
                    allowed_tiers: c,
                    allow_writable_binds: cw,
                },
                SandboxLifecycle {
                    allowed_tiers: p,
                    allow_writable_binds: pw,
                },
            ) => c.iter().all(|t| p.contains(t)) && (!cw || *pw),
            (
                SandboxExec {
                    sandbox_patterns: c,
                },
                SandboxExec {
                    sandbox_patterns: p,
                },
            ) => c
                .iter()
                .all(|cp| p.iter().any(|pp| pattern_is_subset(cp, pp))),
            (WasmModuleManage, WasmModuleManage) => true,
            (WasmModuleExec { module_patterns: c }, WasmModuleExec { module_patterns: p }) => c
                .iter()
                .all(|cp| p.iter().any(|pp| pattern_is_subset(cp, pp))),

            // ---- Phase 5 ----
            (FilesystemRead { paths: c }, FilesystemRead { paths: p }) => {
                c.iter().all(|cp| p.iter().any(|pp| cp.is_subset_of(pp)))
            }
            (FilesystemWrite { paths: c }, FilesystemWrite { paths: p }) => {
                c.iter().all(|cp| p.iter().any(|pp| cp.is_subset_of(pp)))
            }
            (ContextPin, ContextPin) => true,
            (
                HttpRequest {
                    hosts: ch,
                    methods: cm,
                },
                HttpRequest {
                    hosts: ph,
                    methods: pm,
                },
            ) => {
                ch.iter().all(|c| ph.iter().any(|p| c.is_subset_of(p)))
                    && cm.iter().all(|m| pm.iter().any(|pm| m.is_subset_of(pm)))
            }

            // ---- Phase 6 ----
            (
                McpTool {
                    server_id: cs,
                    tool_patterns: ct,
                },
                McpTool {
                    server_id: ps,
                    tool_patterns: pt,
                },
            ) => {
                cs == ps
                    && ct
                        .iter()
                        .all(|cp| pt.iter().any(|pp| pattern_is_subset(cp, pp)))
            }
            (McpServerManage, McpServerManage) => true,

            // ---- Phase 7 ----
            (
                A2ATask {
                    peer_patterns: cpp,
                    skill_patterns: csp,
                },
                A2ATask {
                    peer_patterns: ppp,
                    skill_patterns: psp,
                },
            ) => {
                cpp.iter()
                    .all(|c| ppp.iter().any(|p| pattern_is_subset(c, p)))
                    && csp
                        .iter()
                        .all(|c| psp.iter().any(|p| pattern_is_subset(c, p)))
            }
            (A2APeerManage, A2APeerManage) => true,

            // ---- Phase 8 ----
            (Checkpoint, Checkpoint) => true,

            // ---- Phase 9 ----
            (
                MemoryRead {
                    namespace_prefix: c,
                },
                MemoryRead {
                    namespace_prefix: p,
                },
            ) => ns_is_subset(c, p),
            (
                MemoryWrite {
                    namespace_prefix: c,
                },
                MemoryWrite {
                    namespace_prefix: p,
                },
            ) => ns_is_subset(c, p),
            (
                MemoryAttest {
                    namespace_prefix: c,
                },
                MemoryAttest {
                    namespace_prefix: p,
                },
            ) => ns_is_subset(c, p),

            // ---- v1.0/phase-3 (network policy framework) ----
            (NetworkPolicy(c), NetworkPolicy(p)) => c.is_subset_of(p),

            // ---- v1.0/phase-1 (pool registry) ----
            (PoolManage, PoolManage) => true,

            // ---- v1.0/phase-4 (harness recipes) ----
            (RecipeManage, RecipeManage) => true,
            // gortyn/phase-6: the approval axis, `Deny < Prompt`. A `Deny`
            // grant can neither satisfy a `Prompt` requirement nor attenuate
            // to one; presence (`Deny` required) is satisfied by either.
            (AgentBrokering { approval: c }, AgentBrokering { approval: p }) => {
                c.rank() <= p.rank()
            }

            // ---- byzantion/phase-4 (fleet inference) ----
            (MeshInference { model_patterns: c }, MeshInference { model_patterns: p }) => c
                .iter()
                .all(|cp| p.iter().any(|pp| pattern_is_subset(cp, pp))),

            // ---- gortyn/2.2 (the fleet-SSH dial door) ----
            // Exact set-subset (the `CredentialUse` shape): a uuid is an
            // identity, never a pattern, so `["*"]` is a literal that
            // admits nothing real.
            (
                SshDial {
                    target_device_uuids: c,
                },
                SshDial {
                    target_device_uuids: p,
                },
            ) => c.iter().all(|id| p.contains(id)),

            // ---- gortyn/4.3 (the mesh agent-forwarding dialing seat) ----
            // `SshDial`'s shape, a separate discriminant: forwarding to a
            // seat and dialing it are different operations.
            (
                AgentForward {
                    target_device_uuids: c,
                },
                AgentForward {
                    target_device_uuids: p,
                },
            ) => c.iter().all(|id| p.contains(id)),

            // ---- future/0102 (seats hand each other the list and the set) ----
            (Keryx, Keryx) => true,

            // Cross-variant pairs are never comparable.
            _ => false,
        }
    }
}

// =============================================================================
// Pattern subset helpers
// =============================================================================

/// Glob subset for non-path string patterns (sandbox names, tool names,
/// peer identifiers). Supports `*` (any chars within a segment) and
/// `**` (any chars including separators). The empty pattern matches
/// only the empty string.
pub(crate) fn pattern_is_subset(child: &str, parent: &str) -> bool {
    glob_pattern_is_subset(child, parent)
}

/// Namespace prefix subset: `child` is a subset of `parent` iff `child`
/// starts with `parent` and the next character is either end-of-string
/// or `/`. Prevents `"user/al"` from being treated as a parent of
/// `"user/alice"`.
pub(crate) fn ns_is_subset(child: &str, parent: &str) -> bool {
    if !child.starts_with(parent) {
        return false;
    }
    let suffix = &child[parent.len()..];
    suffix.is_empty() || suffix.starts_with('/')
}

/// Conservative glob subset checker.
///
/// Returns `true` when `parent` definitely covers every string `child`
/// matches. Equal patterns are a subset of each other; `**` (and a bare
/// `*` parent) covers anything; otherwise the patterns must match
/// literally. The conservative answer for unrecognised forms is
/// `false`, which is the safe default — the engine should refuse rather
/// than over-grant.
fn glob_pattern_is_subset(child: &str, parent: &str) -> bool {
    if child == parent {
        return true;
    }
    if parent == "**" || parent == "/**" || parent == "*" {
        return true;
    }
    // Suffix-style "/foo/**" parent: any path under /foo/ is a subset.
    if let Some(prefix) = parent.strip_suffix("/**")
        && !prefix.is_empty()
        && child.starts_with(prefix)
    {
        // The next character must be `/` (so child is strictly
        // under `prefix`) and `child` itself must be longer.
        let suffix = &child[prefix.len()..];
        return suffix.starts_with('/') && suffix.len() > 1;
    }
    // Otherwise: be conservative, refuse subset.
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_contains_every_isolation_tier() {
        // The legacy-maximal tag-6 decode (codec.rs) and the owner
        // template's create authority (seed.rs) both route through
        // `IsolationTier::all()`; if a future tier were omitted from it,
        // a pre-8.3 blob would decode NON-maximal and the owner would
        // silently lose that tier — fail-safe, but a broken invariant.
        // Rust cannot enumerate an enum's variants without a derive, so
        // the wildcard-free `match` below is the compile tripwire: adding
        // a variant fails to compile HERE, a reminder to extend `all()`
        // (and this list) in lockstep. `tier_to_proto`/`proto_to_tier`
        // are the other two compile-forced reminders.
        let all = IsolationTier::all();
        for &t in &[IsolationTier::Container, IsolationTier::SeparateKernel] {
            match t {
                IsolationTier::Container | IsolationTier::SeparateKernel => {}
            }
            assert!(all.contains(&t), "IsolationTier::all() omits {t:?}");
        }
    }

    #[test]
    fn pathglob_canonicalization_rejects_relative() {
        assert!(matches!(
            PathGlob::new("foo/bar"),
            Err(PathGlobError::NotAbsolute)
        ));
    }

    #[test]
    fn pathglob_canonicalization_rejects_parent_segment() {
        assert!(matches!(
            PathGlob::new("/foo/../bar"),
            Err(PathGlobError::ParentSegment)
        ));
    }

    #[test]
    fn pathglob_canonicalization_strips_trailing_slash() {
        assert_eq!(PathGlob::new("/foo/").unwrap().as_str(), "/foo");
        assert_eq!(PathGlob::new("/").unwrap().as_str(), "/");
    }

    #[test]
    fn pathglob_subset_doublestar_parent() {
        let child = PathGlob::new("/etc/passwd").unwrap();
        let parent = PathGlob::new("/etc/**").unwrap();
        assert!(child.is_subset_of(&parent));
    }

    #[test]
    fn pathglob_subset_disjoint_returns_false() {
        let child = PathGlob::new("/etc/passwd").unwrap();
        let parent = PathGlob::new("/usr/**").unwrap();
        assert!(!child.is_subset_of(&parent));
    }

    #[test]
    fn host_subset_exact_under_suffix() {
        let child = HostPattern::Exact("api.example.com".into());
        let parent = HostPattern::SuffixMatch(".example.com".into());
        assert!(child.is_subset_of(&parent));
    }

    #[test]
    fn host_subset_any_is_top() {
        let child = HostPattern::Exact("api.example.com".into());
        assert!(child.is_subset_of(&HostPattern::Any));
        assert!(!HostPattern::Any.is_subset_of(&child));
    }

    #[test]
    fn http_method_set_subset() {
        let mut child = HttpMethodSet::empty();
        child.insert(HttpMethod::Get);
        let mut parent = HttpMethodSet::empty();
        parent.insert(HttpMethod::Get);
        parent.insert(HttpMethod::Post);
        assert!(child.is_subset_of(&parent));
        assert!(!parent.is_subset_of(&child));
    }

    #[test]
    fn ns_subset_boundary_check() {
        // The boundary at `/` is load-bearing: `user/al` must NOT be
        // treated as a parent of `user/alice`.
        assert!(ns_is_subset("user/alice", "user"));
        assert!(ns_is_subset("user/alice", "user/alice"));
        assert!(!ns_is_subset("user/alice", "user/al"));
    }

    #[test]
    fn http_method_discriminants_are_a_one_hot_bitmask() {
        // `Get = 1 << 0` is the ONE bit position a `<<`->`>>` mutation
        // cannot be distinguished from: 1 << 0 == 1 >> 0 == 1, a genuine
        // mathematical identity, not merely an untested path — see
        // docs/future/0074. Every other bit position differs (shifted
        // right by N>=1 collapses to 0), so this pins those seven and
        // documents Get's equivalence by NOT asserting anything Get-mutant
        // -sensitive about it beyond its value being 1 (true either way).
        let methods = [
            (HttpMethod::Get, 0u32),
            (HttpMethod::Head, 1),
            (HttpMethod::Post, 2),
            (HttpMethod::Put, 3),
            (HttpMethod::Patch, 4),
            (HttpMethod::Delete, 5),
            (HttpMethod::Options, 6),
            (HttpMethod::Trace, 7),
            (HttpMethod::Connect, 8),
        ];
        for (m, bit) in methods {
            assert_eq!(m as u16, 1u16 << bit, "{m:?} must occupy bit {bit}");
        }
    }

    #[test]
    fn http_method_set_contains_pins_membership_precisely() {
        let mut set = HttpMethodSet::empty();
        set.insert(HttpMethod::Get);
        assert!(set.contains(HttpMethod::Get));
        assert!(!set.contains(HttpMethod::Post));
    }

    #[test]
    fn a2a_task_narrowing_requires_both_peer_and_skill_patterns_to_narrow() {
        // The two subset checks are AND'd; a grant narrowing on peers alone
        // while WIDENING on skills (or vice versa) must not read as an
        // overall narrowing.
        let child = CapabilityGrant::A2ATask {
            peer_patterns: vec!["peer-a".into()],
            skill_patterns: vec!["skill-x".into()],
        };
        let parent = CapabilityGrant::A2ATask {
            peer_patterns: vec!["peer-a".into()],
            skill_patterns: vec!["skill-y".into()], // does NOT cover skill-x
        };
        assert!(
            !child.is_at_most_as_permissive_as(&parent),
            "peer patterns narrow but skill patterns do not — the whole \
             grant must not narrow"
        );
    }

    #[test]
    fn glob_pattern_treats_doublestar_and_bare_star_parents_as_top_independently() {
        // Each of the three `parent == …` disjuncts isolated: a single-true
        // case per disjunct, so an `||`->`&&` collapse (which would demand
        // ALL three) reads as a refusal on each in turn.
        assert!(pattern_is_subset("anything", "**"));
        assert!(pattern_is_subset("anything", "/**"));
        assert!(pattern_is_subset("anything", "*"));
        assert!(!pattern_is_subset("anything", "something-else"));
    }

    #[test]
    fn glob_pattern_suffix_star_boundary_requires_a_strictly_longer_child() {
        // parent = "/foo/**", child = "/foo/" exactly: the suffix after
        // stripping the prefix is "/" alone (len 1) — starts_with('/') is
        // true but len() > 1 is false, so this must REFUSE. An `&&`->`||`
        // collapse would accept on starts_with alone; a `>`->`>=` collapse
        // would accept at the len==1 boundary. Both read the same wrong
        // answer here.
        assert!(!pattern_is_subset("/foo/", "/foo/**"));
        // The legal case one character longer, for contrast.
        assert!(pattern_is_subset("/foo/x", "/foo/**"));
    }

    /// A `SandboxExec` minted over one sandbox's exact name must cover that
    /// name and no other. Two minting sites rely on this lattice reading
    /// every glob form except the wildcards literally: the test client's
    /// `sandbox attach` (`name_is_wildcard` in
    /// `crates/proxenos-test-client/src/main.rs` refuses to mint for `*`,
    /// `**`, `/**` and a `…/**` suffix) and the app's terminal pane
    /// (`app/src-tauri/src/attach.rs`, which mints over the name with no
    /// check at all). If `glob_pattern_is_subset` ever learns `*` inside a
    /// name, `?` or `[…]`, both sites must learn it in the same change; this
    /// test fails first.
    #[test]
    fn sandbox_exec_names_are_literal_except_the_wildcards() {
        let covers = |held: &str, name: &str| {
            CapabilityGrant::SandboxExec {
                sandbox_patterns: vec![name.into()],
            }
            .is_at_most_as_permissive_as(&CapabilityGrant::SandboxExec {
                sandbox_patterns: vec![held.into()],
            })
        };
        for (held, other) in [
            ("a*b", "axb"),
            ("a*b", "ab"),
            ("builder-*x", "builder-1x"),
            ("hermes-*", "hermes-fn-8f314de0"),
            ("?", "x"),
            ("h?rmes", "hermes"),
            ("[ab]", "a"),
            ("[a-z]x", "bx"),
            ("{a,b}", "a"),
        ] {
            assert!(covers(held, held), "{held:?} must cover itself");
            assert!(
                !covers(held, other),
                "{held:?} covers {other:?}: the lattice now reads it as a glob"
            );
        }
        // The forms the test client refuses to mint for DO cover others.
        for (held, other) in [("*", "x"), ("**", "x"), ("/**", "x"), ("a/**", "a/b")] {
            assert!(covers(held, other), "{held:?} no longer covers {other:?}");
        }
    }
}
