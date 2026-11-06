// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Network-policy types carried by
//! [`CapabilityGrant::NetworkPolicy`](crate::CapabilityGrant::NetworkPolicy)
//! and `proxenos_sandbox::NetworkingMode::DnsAllowList`.
//!
//! v1.0/phase-3 (network policy framework) ships the declarative
//! policy shape and the proptest-verified lattice rules here. The
//! runtime (egress proxy, namespace setup, DNS resolver) lands in
//! later milestones; v1.0/3.1 ships the types and types only.
//!
//! # Why these types live in `proxenos-capabilities` rather than
//! `proxenos-sandbox`
//!
//! The dep arrow is `proxenos-sandbox → proxenos-capabilities`. Putting
//! [`NetworkPolicy`] in capabilities keeps the [`crate::Attenuable`]
//! impl coherent (the lattice rule sits next to the [`CapabilityGrant`]
//! enum it operates on) and avoids the reverse cycle.
//!
//! # Why [`DnsHostPattern`] is distinct from the existing
//! [`crate::HostPattern`]
//!
//! [`crate::HostPattern::SuffixMatch`] is used by Phase 5's
//! `HttpRequest` grant with `ends_with` semantics — a pattern of
//! `"github.com"` matches BOTH `"api.github.com"` AND the bare apex
//! `"github.com"`. The phase-3 PRD line 140-143 is normative on the
//! opposite for DNS allow-listing: `SubdomainGlob("github.com")`
//! matches `"api.github.com"` but NOT the bare apex. Declare both
//! `Exact` and `SubdomainGlob` forms if both are needed. The two
//! pattern types coexist because they describe different scopes.
//!
//! [`CapabilityGrant`]: crate::CapabilityGrant

use crate::error::CapabilityError;

// =============================================================================
// DnsHostPattern
// =============================================================================

/// A hostname-pattern used by [`AllowedDestination`] to declare which
/// hosts a sandbox may reach.
///
/// Construction normalizes case (DNS is case-insensitive) and strips
/// the trailing `.` of FQDN form, so two patterns that name the same
/// host compare byte-equal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DnsHostPattern {
    /// A single fully-qualified hostname, e.g. `api.github.com`.
    Exact(String),
    /// A bare suffix domain matching any subdomain but NOT the apex
    /// itself. `SubdomainGlob("github.com")` matches
    /// `"api.github.com"`, `"raw.githubusercontent.com"`, but NOT
    /// `"github.com"`.
    SubdomainGlob(String),
}

impl DnsHostPattern {
    /// Parse from the PRD's textual form:
    /// - `"*.github.com"` → `SubdomainGlob("github.com")`
    /// - `"api.github.com"` → `Exact("api.github.com")`
    ///
    /// Normalizes: lowercase, strip trailing `.`. Rejects empty
    /// strings, double dots, leading `.`, and patterns with
    /// characters DNS cannot represent in a label (anything outside
    /// `[a-z0-9.-]` after normalization, plus the leading `*.`).
    pub fn parse(s: &str) -> Result<Self, CapabilityError> {
        if s.is_empty() {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "host pattern is empty",
            ));
        }

        let normalized = {
            let mut s = s.to_ascii_lowercase();
            if s.ends_with('.') {
                s.pop();
            }
            s
        };

        let (is_glob, body) = if let Some(rest) = normalized.strip_prefix("*.") {
            (true, rest.to_string())
        } else {
            (false, normalized)
        };

        if let Some(reason) = host_grammar_error(&body) {
            return Err(CapabilityError::InvalidNetworkPolicy(reason));
        }

        Ok(if is_glob {
            DnsHostPattern::SubdomainGlob(body)
        } else {
            DnsHostPattern::Exact(body)
        })
    }

    /// Returns `true` iff every concrete hostname matched by `self`
    /// is also matched by `parent`.
    ///
    /// Subsumption rules:
    /// - `Exact(a) ≤ Exact(b)` iff `a == b`.
    /// - `Exact(a) ≤ SubdomainGlob(b)` iff `a` ends with `.b` (i.e.
    ///   `a` is a proper subdomain of `b`).
    /// - `SubdomainGlob(a) ≤ SubdomainGlob(b)` iff `a == b` or `a`
    ///   ends with `.b` (i.e. `a`'s subdomain space is contained in
    ///   `b`'s).
    /// - `SubdomainGlob(_) ≤ Exact(_)` is never true (the glob
    ///   matches infinitely many hosts; the exact matches one).
    pub fn is_subset_of(&self, parent: &Self) -> bool {
        match (self, parent) {
            (DnsHostPattern::Exact(a), DnsHostPattern::Exact(b)) => a == b,
            (DnsHostPattern::Exact(a), DnsHostPattern::SubdomainGlob(b)) => is_subdomain_of(a, b),
            (DnsHostPattern::SubdomainGlob(a), DnsHostPattern::SubdomainGlob(b)) => {
                a == b || is_subdomain_of(a, b)
            }
            (DnsHostPattern::SubdomainGlob(_), DnsHostPattern::Exact(_)) => false,
        }
    }

    /// Returns `true` iff the concrete hostname `host` is matched by
    /// this pattern. Used by the egress proxy (and the v1.0/3.6 DNS
    /// resolver) to decide whether a connection target is in policy.
    ///
    /// `host` is normalized the same way [`Self::parse`] normalizes a
    /// pattern (lowercased, trailing `.` stripped) so a CONNECT line
    /// carrying `"API.GitHub.COM."` matches `Exact("api.github.com")`.
    ///
    /// A normalized `host` outside the grammar [`Self::parse`] enforces
    /// on a pattern body matches nothing (future/0112): the proxy admits
    /// exactly the language the policy is written in, so `.github.com`
    /// and `x..github.com` are not subdomains of `github.com` here.
    ///
    /// Matching mirrors the subsumption rules:
    /// - `Exact(a)` matches `host` iff `host == a`.
    /// - `SubdomainGlob(b)` matches `host` iff `host` is a proper
    ///   subdomain of `b` (apex-excluded — `*.github.com` matches
    ///   `api.github.com` but NOT `github.com`).
    pub fn matches(&self, host: &str) -> bool {
        let host = {
            let mut h = host.to_ascii_lowercase();
            if h.ends_with('.') {
                h.pop();
            }
            h
        };
        if host_grammar_error(&host).is_some() {
            return false;
        }
        match self {
            DnsHostPattern::Exact(a) => *a == host,
            DnsHostPattern::SubdomainGlob(b) => is_subdomain_of(&host, b),
        }
    }
}

/// The scheme-default port for a protocol, or `None` for protocols
/// that have no well-known default (generic `Tcp`). An
/// [`AllowedDestination`] with an empty `ports` list admits only this
/// default; `Tcp` therefore requires an explicit port list.
fn default_port(protocol: Protocol) -> Option<u16> {
    match protocol {
        Protocol::Https => Some(443),
        Protocol::Http => Some(80),
        Protocol::Ssh => Some(22),
        // `Tcp` has no scheme default; a future protocol added to this
        // `#[non_exhaustive]` enum must declare its default here.
        Protocol::Tcp => None,
    }
}

/// Why an already-normalized host body is outside the policy grammar, or
/// `None` when it is inside: non-empty, no empty label, no leading or
/// trailing `.`, no `*`, and only `[a-z0-9.-]`. The ONE grammar both
/// [`DnsHostPattern::parse`] (a pattern's body) and
/// [`DnsHostPattern::matches`] (a connection target) apply.
fn host_grammar_error(body: &str) -> Option<&'static str> {
    if body.is_empty() {
        return Some("host pattern body is empty");
    }
    if body.contains("..") {
        return Some("host pattern contains empty label");
    }
    if body.starts_with('.') || body.ends_with('.') {
        return Some("host pattern has leading or trailing dot");
    }
    if body.contains('*') {
        return Some("wildcard `*` may only appear at the start as `*.`");
    }
    if !body
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-')
    {
        return Some("host pattern contains invalid character");
    }
    None
}

/// `true` iff `child` is a proper subdomain of `parent` (i.e. `child
/// = "<something>.<parent>"`). Used by [`DnsHostPattern::is_subset_of`].
fn is_subdomain_of(child: &str, parent: &str) -> bool {
    let Some(prefix) = child.strip_suffix(parent) else {
        return false;
    };
    !prefix.is_empty() && prefix.ends_with('.')
}

// =============================================================================
// Fleet-seat (`.mesh`) destinations — gortyn/phase-5 P5-1a
// =============================================================================

/// The label a fleet seat's hostname ends in: `<uuid>.mesh` names the seat
/// whose device uuid it carries. The suffix is RESERVED — a host that is
/// `mesh` or ends in `.mesh` never goes to a resolver (P5-2a).
const MESH_APEX: &str = "mesh";

/// `host` normalized exactly as [`DnsHostPattern::matches`] normalizes a
/// connection target: ASCII-lowercased, ONE trailing `.` stripped.
fn normalize_host(host: &str) -> String {
    let mut h = host.to_ascii_lowercase();
    if h.ends_with('.') {
        h.pop();
    }
    h
}

/// `true` iff the (already normalized) `name` is `mesh` or ends in `.mesh`.
fn in_mesh_suffix(name: &str) -> bool {
    name == MESH_APEX || is_subdomain_of(name, MESH_APEX)
}

/// `true` iff `host`, normalized exactly as [`DnsHostPattern::matches`]
/// normalizes it (ASCII-lowercased, one trailing `.` stripped), is `mesh`
/// or ends in `.mesh` — the whole suffix the egress proxy claims, whatever
/// the port or the admitting label (gortyn/5.1 P5-2a).
pub fn is_mesh_host(host: &str) -> bool {
    in_mesh_suffix(&normalize_host(host))
}

/// The canonical seat uuid `host` names iff, normalized as in
/// [`is_mesh_host`], it is exactly ONE canonical hyphenated uuid label
/// followed by `.mesh`. `None` for any other spelling: the 32-hex form, a
/// braced uuid, a nested label, the bare `mesh`, or a host outside the
/// suffix. Case is normalized first, so an uppercase uuid is canonical.
pub fn mesh_seat_of_host(host: &str) -> Option<String> {
    canonical_seat_label(&normalize_host(host))
}

/// [`mesh_seat_of_host`] over an already-normalized name.
fn canonical_seat_label(name: &str) -> Option<String> {
    let label = name.strip_suffix(MESH_APEX)?.strip_suffix('.')?;
    // `Uuid::parse_str` also accepts the simple, braced and URN forms; the
    // round trip back to the hyphenated lowercase string is what makes the
    // rule "the canonical spelling", not "anything a uuid parser takes".
    let uuid = uuid::Uuid::parse_str(label).ok()?;
    let canonical = uuid.hyphenated().to_string();
    (canonical == label).then_some(canonical)
}

impl DnsHostPattern {
    /// `true` iff this pattern's host — the apex, for a subdomain glob — is
    /// `mesh` or ends in `.mesh`: the scope of the fleet-seat shape rule
    /// ([`NetworkPolicy::check_mesh_shape`]). `*.mesh`, `*.<uuid>.mesh`,
    /// `<anything>.mesh` and the bare `mesh` are all in scope.
    pub fn is_mesh(&self) -> bool {
        match self {
            DnsHostPattern::Exact(host) | DnsHostPattern::SubdomainGlob(host) => {
                in_mesh_suffix(host)
            }
        }
    }
}

impl AllowedDestination {
    /// The fleet-seat shape rule for ONE destination (gortyn/5.1 P5-1a):
    /// `Ok(None)` for a destination outside the `.mesh` suffix, `Ok(Some(uuid))`
    /// for a well-formed seat declaration, `Err` for a malformed one.
    ///
    /// A `.mesh` destination is well-formed iff it is an exact host of ONE
    /// canonical hyphenated uuid label before `.mesh`, its protocols are
    /// exactly `[Ssh]`, and its ports are `[]` or `[22]` — so a well-formed
    /// row admits exactly one (seat, 22, ssh) triple and nothing else.
    ///
    /// Deliberately NOT part of [`AllowedDestination::new`]: every stored row
    /// decodes through `new`, and one row refused there would fail a whole
    /// listing — session-close revocation included. The rule runs at the
    /// doors that WRITE or USE a row (see [`NetworkPolicy::check_mesh_shape`]).
    pub fn check_mesh_shape(&self) -> Result<Option<String>, CapabilityError> {
        if !self.host_pattern.is_mesh() {
            return Ok(None);
        }
        let DnsHostPattern::Exact(host) = &self.host_pattern else {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "a fleet-seat (.mesh) destination may not be a glob — `*.mesh` would reach \
                 every seat; declare each seat as `<uuid>.mesh`",
            ));
        };
        let Some(seat) = canonical_seat_label(host) else {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "a fleet-seat (.mesh) destination must be exactly `<uuid>.mesh`: one \
                 canonical hyphenated device uuid before `.mesh`",
            ));
        };
        if self.protocols != [Protocol::Ssh] {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "a fleet-seat (.mesh) destination must declare exactly the ssh protocol",
            ));
        }
        if !(self.ports.is_empty() || self.ports == [22]) {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "a fleet-seat (.mesh) destination admits only port 22 (declare no ports, \
                 or exactly 22)",
            ));
        }
        Ok(Some(seat))
    }
}

impl AllowedDestination {
    /// The write-door address rule for ONE destination (future/0158,
    /// rr-egress-hardening-8/-11): refused when its host is `localhost` or
    /// any name whose LAST LABEL is `localhost` (RFC 6761: the whole tree
    /// resolves to loopback), for an exact host and a glob's apex alike, or
    /// a literal IPv4 address the egress proxy's floor forbids. The label
    /// test is anchored: `mylocalhost` and `xlocalhost.io` pass. The body is
    /// already normalized by [`DnsHostPattern::parse`].
    ///
    /// Deliberately NOT part of [`AllowedDestination::new`], for the reason
    /// [`Self::check_mesh_shape`] gives: a stored row that violates it still
    /// decodes, lists and revokes, and the proxy's floor refuses it at dial.
    /// A PRIVATE literal (RFC 1918, CGNAT) passes here with or without the
    /// opt-in: the floor judges it at dial, and `recipe allow-private` can set
    /// the opt-in on the stored row (the operator's ruling, 2026-10-29). The
    /// literal test reads only the strict dotted-quad form; a numeric
    /// spelling the system resolver also accepts (`2130706433`, `0x7f.1`)
    /// passes here and is refused at dial.
    pub fn check_write_address(&self) -> Result<(), CapabilityError> {
        let (DnsHostPattern::Exact(body) | DnsHostPattern::SubdomainGlob(body)) =
            &self.host_pattern;
        if body.rsplit('.').next() == Some("localhost") {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "a destination may not name `localhost` or a name under it: it resolves to \
                 this host's loopback, which the egress proxy never dials",
            ));
        }
        if let Ok(literal) = body.parse::<std::net::Ipv4Addr>()
            && crate::address::classify(literal.into()) == crate::address::AddressClass::Forbidden
        {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "a destination may not be a loopback, link-local, this-network, multicast or \
                 broadcast address: the egress proxy never dials one",
            ));
        }
        Ok(())
    }
}

impl NetworkPolicy {
    /// The write-door address rule (future/0158): every destination passes
    /// [`AllowedDestination::check_write_address`]. Called at the doors that
    /// WRITE a new policy row — the recipe store's insert and
    /// `IssueCapability` — never at decode. The recipe store's update and
    /// `AttenuateCapability`'s child (beside its parent) run
    /// [`Self::check_write_addresses_beside`].
    pub fn check_write_addresses(&self) -> Result<(), CapabilityError> {
        self.allowed_destinations
            .iter()
            .try_for_each(AllowedDestination::check_write_address)
    }

    /// [`Self::check_write_addresses`] for an UPDATE of `stored` (a recipe
    /// update, or an attenuation beside its parent): it judges
    /// only the destinations this policy adds or changes. A row `stored`
    /// already holds, identical, is kept: it still lists and is refused at
    /// dial, so an edit elsewhere in a recipe that carries a legacy row is
    /// never refused for it.
    pub fn check_write_addresses_beside(
        &self,
        stored: &NetworkPolicy,
    ) -> Result<(), CapabilityError> {
        self.allowed_destinations
            .iter()
            .filter(|d| !stored.allowed_destinations.contains(d))
            .try_for_each(AllowedDestination::check_write_address)
    }

    /// THE fleet-seat shape check (gortyn/5.1 P5-1a): every `.mesh`
    /// destination in this policy passes
    /// [`AllowedDestination::check_mesh_shape`]. Returns the declared seats —
    /// canonical, deduplicated, sorted — empty for a policy that declares none.
    ///
    /// Called at every door that writes a policy row or uses one: the recipe
    /// store's insert, the app's replace, `IssueCapability` and
    /// `AttenuateCapability`'s child, `recipe_launch` (through
    /// `resolve_launch`), and the egress proxy per `.mesh` CONNECT. Never at
    /// decode: a stored row that violates it still decodes, lists and
    /// revokes, and is refused where it would be used.
    pub fn check_mesh_shape(&self) -> Result<Vec<String>, CapabilityError> {
        let mut seats = std::collections::BTreeSet::new();
        for destination in &self.allowed_destinations {
            if let Some(seat) = destination.check_mesh_shape()? {
                seats.insert(seat);
            }
        }
        Ok(seats.into_iter().collect())
    }

    /// `true` iff any destination is in the `.mesh` suffix, well-formed or
    /// not ([`DnsHostPattern::is_mesh`]) — the scope of the raw-create
    /// refusal, which admits no `.mesh` row of any shape (gortyn/5.1 P5-12).
    pub fn declares_mesh(&self) -> bool {
        self.allowed_destinations
            .iter()
            .any(|d| d.host_pattern.is_mesh())
    }
}

// =============================================================================
// Protocol
// =============================================================================

/// Transport-layer protocols an [`AllowedDestination`] may permit.
///
/// `Tcp` is a generic passthrough; the proxy applies policy by
/// destination host:port but does not inspect bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Protocol {
    /// HTTPS — CONNECT-style proxy by default; MITM is opt-in.
    Https,
    /// Plain HTTP — disallowed unless the policy sets `allow_http`.
    Http,
    /// SSH — rides the CONNECT path under this declared label (ADR 0037);
    /// the proxy enforces host and port, never the stream.
    Ssh,
    /// Generic TCP — the same CONNECT path, on declared ports only.
    Tcp,
}

impl Protocol {
    /// The wire/audit string for this protocol — the ONE mapping for the
    /// `protocol` field of the `network.*` audit payloads and the
    /// `network_connections` column (`'https' | 'http' | 'ssh' | 'tcp'`).
    /// Append-only: a new variant adds a new string, never renames one.
    /// Never `{:?}` a `Protocol` into a log line or a wire field.
    pub fn as_str(self) -> &'static str {
        match self {
            Protocol::Https => "https",
            Protocol::Http => "http",
            Protocol::Ssh => "ssh",
            Protocol::Tcp => "tcp",
        }
    }

    /// The protocol whose scheme default IS `port` (443 → `Https`, 80 →
    /// `Http`, 22 → `Ssh`), or `None`. The inverse of the private
    /// `default_port` — the scheme-default-port macro ADR 0037 names: it
    /// leads the port-affine order in [`NetworkPolicy::admitting_protocol`]
    /// and labels a refused CONNECT that no declaration admits.
    pub fn by_scheme_default(port: u16) -> Option<Protocol> {
        [Protocol::Https, Protocol::Http, Protocol::Ssh]
            .into_iter()
            .find(|p| default_port(*p) == Some(port))
    }
}

// =============================================================================
// AllowedDestination
// =============================================================================

/// One entry in a [`NetworkPolicy`]'s allow list.
///
/// `host_pattern` decides which hostnames are reachable; `ports`
/// narrows the destination port (empty = scheme default per
/// [`Protocol`]); `protocols` restricts which protocols may use this
/// destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowedDestination {
    /// Hostname matcher; constructed via [`DnsHostPattern::parse`].
    pub host_pattern: DnsHostPattern,
    /// Allowed ports. Empty = the protocol's scheme default
    /// (443/80/22). Non-empty must list the exact ports; no ranges
    /// in v1.0.
    pub ports: Vec<u16>,
    /// Protocols the destination supports. At least one entry; the
    /// constructor rejects an empty vec.
    pub protocols: Vec<Protocol>,
    /// The egress proxy may dial a PRIVATE resolved address (RFC 1918,
    /// CGNAT, unique-local) for this destination (future/0158). `false`
    /// from [`Self::new`]; set with [`Self::with_private_addresses`]. The
    /// wider value in the attenuation order.
    pub allow_private_addresses: bool,
}

impl AllowedDestination {
    /// Construct a validated destination.
    ///
    /// Rejects:
    /// - `protocols.is_empty()`.
    /// - Any port equal to `0` (proto3 default cannot round-trip
    ///   meaningfully and `0` is not a routable port).
    pub fn new(
        host_pattern: DnsHostPattern,
        ports: Vec<u16>,
        protocols: Vec<Protocol>,
    ) -> Result<Self, CapabilityError> {
        if protocols.is_empty() {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "destination must declare at least one protocol",
            ));
        }
        if ports.contains(&0) {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "destination port may not be 0",
            ));
        }
        Ok(AllowedDestination {
            host_pattern,
            ports,
            protocols,
            allow_private_addresses: false,
        })
    }

    /// This destination with its private-address opt-in set to `allow`.
    pub fn with_private_addresses(mut self, allow: bool) -> Self {
        self.allow_private_addresses = allow;
        self
    }

    /// Returns `true` iff this destination admits the concrete
    /// `(host, port, protocol)` triple.
    ///
    /// - `host` must be matched by [`Self::host_pattern`].
    /// - `protocol` must appear in [`Self::protocols`].
    /// - `port`: when [`Self::ports`] is empty the destination admits
    ///   only the protocol's scheme default (443/80/22); a `Tcp`
    ///   destination with no explicit ports admits nothing. When
    ///   `ports` is non-empty, `port` must be listed.
    pub fn admits(&self, host: &str, port: u16, protocol: Protocol) -> bool {
        if !self.protocols.contains(&protocol) {
            return false;
        }
        if !self.host_pattern.matches(host) {
            return false;
        }
        if self.ports.is_empty() {
            default_port(protocol) == Some(port)
        } else {
            self.ports.contains(&port)
        }
    }

    /// The concrete port set this destination admits for `protocol` —
    /// the same resolution [`Self::admits`] performs, lifted out so the
    /// `is_subset_of` lattice can compare the two sides on identical
    /// terms.
    ///
    /// An empty [`Self::ports`] resolves to the protocol's scheme
    /// default (443/80/22); a non-empty list is returned as-is.
    /// An **empty result** therefore means "admits nothing on this
    /// protocol" — the `Tcp`-with-no-explicit-ports case.
    ///
    /// This is the port axis alone: it deliberately does not consult
    /// [`Self::protocols`], so a caller comparing two destinations must
    /// gate on protocol membership itself (as `is_subset_of` does).
    pub fn effective_ports(&self, protocol: Protocol) -> Vec<u16> {
        if self.ports.is_empty() {
            default_port(protocol).into_iter().collect()
        } else {
            self.ports.clone()
        }
    }

    /// Returns `true` iff every concrete (host, port, protocol)
    /// triple that `self` admits is also admitted by `parent`.
    ///
    /// The port comparison runs **per protocol**, over each side's
    /// [`effective_ports`](Self::effective_ports) — the lattice must
    /// agree with [`admits`](Self::admits), which is the function that
    /// decides a live connection, so both sides resolve an empty
    /// `ports` list to the scheme default before they are compared. A
    /// protocol the parent does not carry contributes the empty set,
    /// which is what makes the protocol-subset rule fall out of the
    /// same comparison.
    ///
    /// The relation is sound (it never admits a triple `parent`
    /// refuses) and exact on the port and protocol axes. The one
    /// remaining conservatism is the host axis: a destination that
    /// admits nothing at all (every protocol resolving to an empty
    /// port set) is still refused when its host pattern is not
    /// subsumed, even though a vacuous child is trivially contained.
    fn is_subset_of(&self, parent: &AllowedDestination) -> bool {
        if !self.host_pattern.is_subset_of(&parent.host_pattern) {
            return false;
        }
        // The private-address opt-in is the wider value (future/0158).
        if self.allow_private_addresses && !parent.allow_private_addresses {
            return false;
        }
        self.protocols.iter().all(|&protocol| {
            // A protocol the parent does not declare admits nothing
            // there, so any port the child admits on it is a widening.
            let parent_ports = if parent.protocols.contains(&protocol) {
                parent.effective_ports(protocol)
            } else {
                Vec::new()
            };
            self.effective_ports(protocol)
                .iter()
                .all(|port| parent_ports.contains(port))
        })
    }
}

// =============================================================================
// NetworkPolicy
// =============================================================================

/// A declarative egress policy carried inside
/// [`crate::CapabilityGrant::NetworkPolicy`] and inside
/// `proxenos_sandbox::NetworkingMode::DnsAllowList`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkPolicy {
    /// Allow list. The constructor rejects an empty vec — a "block
    /// everything" policy is just `NetworkingMode::None`, and
    /// keeping the bottom of the lattice empty avoids the ambiguity
    /// in subsumption rules.
    pub allowed_destinations: Vec<AllowedDestination>,
    /// Permit plain HTTP. Default off; recipes must opt in.
    pub allow_http: bool,
    /// Enable optional MITM mode for deeper audit. Default off.
    ///
    /// MUST NOT be `true` when the sandbox also has brokered
    /// credentials (MITM would expose them). The conflict check
    /// lands at sandbox-create time in v1.0/3.3; here the
    /// constructor accepts both flags independently.
    pub mitm_enabled: bool,
    /// Per-connection bandwidth cap in bytes per second. `None`
    /// means "no cap"; `Some(n)` requires `n > 0` (the constructor
    /// rejects `Some(0)` so the canonical "no cap" stays `None` and
    /// the proto-3 zero-as-unset encoding round-trips cleanly).
    pub bandwidth_cap_bps: Option<u64>,
}

impl NetworkPolicy {
    /// Construct a validated policy.
    ///
    /// Rejects:
    /// - `allowed_destinations.is_empty()`.
    /// - `bandwidth_cap_bps == Some(0)`.
    pub fn new(
        allowed_destinations: Vec<AllowedDestination>,
        allow_http: bool,
        mitm_enabled: bool,
        bandwidth_cap_bps: Option<u64>,
    ) -> Result<Self, CapabilityError> {
        if allowed_destinations.is_empty() {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "policy must allow at least one destination",
            ));
        }
        if bandwidth_cap_bps == Some(0) {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "bandwidth_cap_bps Some(0) is invalid; use None for unlimited",
            ));
        }
        Ok(NetworkPolicy {
            allowed_destinations,
            allow_http,
            mitm_enabled,
            bandwidth_cap_bps,
        })
    }

    /// Returns `true` iff every concrete (destination, protocol,
    /// flag) combination authorized by `self` is also authorized by
    /// `parent`.
    ///
    /// Rules (matching the lattice in
    /// [`crate::Attenuable::is_at_most_as_permissive_as`]):
    /// - Every entry in `self.allowed_destinations` is subsumed by
    ///   some entry in `parent.allowed_destinations`.
    /// - `self.allow_http` only true if `parent.allow_http` is.
    /// - `self.mitm_enabled` only true if `parent.mitm_enabled` is.
    /// - `self.bandwidth_cap_bps` is `≤` `parent.bandwidth_cap_bps`
    ///   (a `None` parent means unlimited; a `None` child is the
    ///   widest possible setting and is only allowed when the
    ///   parent is also `None`).
    pub fn is_subset_of(&self, parent: &NetworkPolicy) -> bool {
        if !self.allowed_destinations.iter().all(|c| {
            parent
                .allowed_destinations
                .iter()
                .any(|p| c.is_subset_of(p))
        }) {
            return false;
        }
        if self.allow_http && !parent.allow_http {
            return false;
        }
        if self.mitm_enabled && !parent.mitm_enabled {
            return false;
        }
        match (self.bandwidth_cap_bps, parent.bandwidth_cap_bps) {
            // Parent unlimited subsumes every child.
            (_, None) => true,
            // Parent has a cap, child must declare one and it must
            // be no larger.
            (None, Some(_)) => false,
            (Some(c), Some(p)) => c <= p,
        }
    }

    /// Returns `true` iff this policy admits a connection to the
    /// concrete `(host, port, protocol)` triple — i.e. some
    /// [`AllowedDestination`] [`admits`](AllowedDestination::admits)
    /// it. A `Protocol::Http` connection additionally requires
    /// [`Self::allow_http`].
    ///
    /// This is the per-connection gate the egress proxy applies after
    /// parsing a `CONNECT` line; it is the matching counterpart to the
    /// [`Self::is_subset_of`] lattice rule.
    pub fn permits(&self, host: &str, port: u16, protocol: Protocol) -> bool {
        self.admitting_destinations(host, port, protocol)
            .next()
            .is_some()
    }

    /// The destinations that admit `(host, port, protocol)` under this
    /// policy's own gates (`allow_http` for `Http`): THE admission rule,
    /// shared by [`Self::permits`] and [`Self::admits_private`] so a gate
    /// added here reaches both (the #786 review's F7).
    fn admitting_destinations<'a>(
        &'a self,
        host: &'a str,
        port: u16,
        protocol: Protocol,
    ) -> impl Iterator<Item = &'a AllowedDestination> + 'a {
        let gated = protocol == Protocol::Http && !self.allow_http;
        self.allowed_destinations
            .iter()
            .filter(move |d| !gated && d.admits(host, port, protocol))
    }

    /// The declared protocol under which this policy admits `(host, port)`,
    /// or `None` when no destination does — the egress proxy's one policy
    /// read (ADR 0037 clauses 1–2).
    ///
    /// The proxy cannot see the tunnelled stream (CONNECT-passthrough) and
    /// never classifies it: the label is the recipe author's DECLARATION
    /// plus the scheme-default-port macro. Candidates are tried in
    /// port-affine order — the protocol whose scheme default equals `port`
    /// first ([`Protocol::by_scheme_default`]), then `Https`, `Ssh`, `Http`,
    /// `Tcp` — and the first for which [`Self::permits`] holds wins, so
    /// `allow_http` still gates `Http` and `Tcp` still needs explicit
    /// ports. A destination declaring several protocols over one explicit
    /// port list is admitted under the port-affine one (`[Https, Ssh]` on
    /// 22 → `Ssh`); a bare `Https` destination admits nothing on 22, while
    /// `Https` with explicit `ports: [22]` is admitted AS `Https` — visible
    /// in the audit row, never relabeled.
    pub fn admitting_protocol(&self, host: &str, port: u16) -> Option<Protocol> {
        const CANONICAL: [Protocol; 4] = [
            Protocol::Https,
            Protocol::Ssh,
            Protocol::Http,
            Protocol::Tcp,
        ];
        Protocol::by_scheme_default(port)
            .into_iter()
            .chain(CANONICAL)
            .find(|&p| self.permits(host, port, p))
    }

    /// `true` iff some destination that admits `(host, port, protocol)`
    /// carries `allow_private_addresses` — the egress proxy's read for a
    /// PRIVATE resolved address (future/0158), asked under the protocol
    /// [`Self::admitting_protocol`] chose. The policy as a whole grants the
    /// reach: an opted-in `*.lan.example` covers `nas.lan.example` even
    /// beside an exact row for it that does not opt in. Judged under the
    /// admitting protocol only, so a destination opting in under another
    /// protocol on the same port lends nothing (the strict reading).
    pub fn admits_private(&self, host: &str, port: u16, protocol: Protocol) -> bool {
        self.admitting_destinations(host, port, protocol)
            .any(|d| d.allow_private_addresses)
    }
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(s: &str) -> DnsHostPattern {
        DnsHostPattern::parse(s).expect("parse exact")
    }

    fn glob(s: &str) -> DnsHostPattern {
        DnsHostPattern::parse(&format!("*.{s}")).expect("parse glob")
    }

    fn dest(host: DnsHostPattern, ports: &[u16], protocols: &[Protocol]) -> AllowedDestination {
        AllowedDestination::new(host, ports.to_vec(), protocols.to_vec())
            .expect("destination construction")
    }

    fn policy(dests: Vec<AllowedDestination>) -> NetworkPolicy {
        NetworkPolicy::new(dests, false, false, None).expect("policy construction")
    }

    // ---- DnsHostPattern::parse normalization (R2) ----

    #[test]
    fn parse_lowercases_and_strips_trailing_dot() {
        let a = DnsHostPattern::parse("API.GitHub.COM.").unwrap();
        let b = DnsHostPattern::parse("api.github.com").unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn parse_handles_wildcard_prefix() {
        match DnsHostPattern::parse("*.GitHub.com").unwrap() {
            DnsHostPattern::SubdomainGlob(s) => assert_eq!(s, "github.com"),
            _ => panic!("expected SubdomainGlob"),
        }
    }

    #[test]
    fn parse_rejects_empty() {
        assert!(DnsHostPattern::parse("").is_err());
    }

    #[test]
    fn parse_rejects_internal_wildcard() {
        assert!(DnsHostPattern::parse("foo.*.github.com").is_err());
    }

    #[test]
    fn parse_rejects_empty_label() {
        assert!(DnsHostPattern::parse("foo..github.com").is_err());
    }

    #[test]
    fn parse_rejects_leading_dot() {
        assert!(DnsHostPattern::parse(".github.com").is_err());
    }

    #[test]
    fn parse_rejects_invalid_character() {
        assert!(DnsHostPattern::parse("foo_bar.com").is_err());
    }

    // ---- DnsHostPattern::is_subset_of subsumption ----

    #[test]
    fn exact_subsumes_self() {
        assert!(exact("api.github.com").is_subset_of(&exact("api.github.com")));
    }

    #[test]
    fn glob_subsumes_subdomain_exact() {
        assert!(exact("api.github.com").is_subset_of(&glob("github.com")));
        assert!(exact("raw.githubusercontent.com").is_subset_of(&glob("githubusercontent.com")));
    }

    #[test]
    fn glob_does_not_subsume_apex_exact() {
        // PRD lines 140-143: *.github.com does NOT match github.com.
        assert!(!exact("github.com").is_subset_of(&glob("github.com")));
    }

    #[test]
    fn glob_subsumes_nested_glob() {
        assert!(glob("api.github.com").is_subset_of(&glob("github.com")));
        assert!(glob("github.com").is_subset_of(&glob("github.com")));
    }

    #[test]
    fn exact_does_not_subsume_glob() {
        assert!(!glob("github.com").is_subset_of(&exact("github.com")));
        assert!(!glob("github.com").is_subset_of(&exact("api.github.com")));
    }

    #[test]
    fn unrelated_hosts_not_comparable() {
        assert!(!exact("api.github.com").is_subset_of(&exact("api.gitlab.com")));
        assert!(!exact("api.github.com").is_subset_of(&glob("gitlab.com")));
    }

    // ---- AllowedDestination construction (R1, R3) ----

    #[test]
    fn destination_rejects_empty_protocols() {
        let err = AllowedDestination::new(exact("api.github.com"), vec![443], vec![]).unwrap_err();
        assert!(matches!(err, CapabilityError::InvalidNetworkPolicy(_)));
    }

    #[test]
    fn destination_rejects_zero_port() {
        let err = AllowedDestination::new(exact("api.github.com"), vec![0], vec![Protocol::Https])
            .unwrap_err();
        assert!(matches!(err, CapabilityError::InvalidNetworkPolicy(_)));
    }

    // ---- AllowedDestination subsumption ----

    #[test]
    fn destination_subsumes_self() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        assert!(d.is_subset_of(&d));
    }

    // The two mirror cases of the empty-`ports` rule. Both assertions
    // were inverted before the lattice was made to agree with `admits`
    // (M4 / `docs/future/0060`): an empty parent list used to skip the
    // port comparison entirely, and an empty child list used to be
    // refused outright.

    #[test]
    fn parent_empty_ports_is_the_scheme_default_not_every_port() {
        let parent = dest(glob("github.com"), &[], &[Protocol::Https]);
        // The parent admits 443 and nothing else, so a child naming
        // 8443 is a widening even though the parent's list is empty.
        assert!(!parent.admits("api.github.com", 8443, Protocol::Https));
        let child = dest(exact("api.github.com"), &[443, 8443], &[Protocol::Https]);
        assert!(!child.is_subset_of(&parent));
        // The same child restricted to the parent's effective set is
        // admitted.
        let narrowed = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        assert!(narrowed.is_subset_of(&parent));
    }

    #[test]
    fn child_empty_ports_is_the_scheme_default_under_a_restricted_parent() {
        let parent = dest(glob("github.com"), &[443], &[Protocol::Https]);
        let child = dest(exact("api.github.com"), &[], &[Protocol::Https]);
        // The child admits 443 and nothing else, which the parent
        // already allows — refusing it was over-restrictive.
        assert!(child.is_subset_of(&parent));
        // A parent that does not carry the scheme default still
        // refuses the same child.
        let narrower = dest(glob("github.com"), &[8443], &[Protocol::Https]);
        assert!(!child.is_subset_of(&narrower));
    }

    #[test]
    fn effective_ports_resolves_the_scheme_default_per_protocol() {
        let empty = dest(
            exact("api.github.com"),
            &[],
            &[Protocol::Https, Protocol::Ssh, Protocol::Tcp],
        );
        assert_eq!(empty.effective_ports(Protocol::Https), vec![443]);
        assert_eq!(empty.effective_ports(Protocol::Http), vec![80]);
        assert_eq!(empty.effective_ports(Protocol::Ssh), vec![22]);
        // `Tcp` has no scheme default: the destination admits nothing.
        assert!(empty.effective_ports(Protocol::Tcp).is_empty());

        let explicit = dest(exact("api.github.com"), &[8443], &[Protocol::Https]);
        assert_eq!(explicit.effective_ports(Protocol::Https), vec![8443]);
        // An explicit list is protocol-independent.
        assert_eq!(explicit.effective_ports(Protocol::Ssh), vec![8443]);
    }

    #[test]
    fn per_protocol_expansion_refuses_a_port_borrowed_from_another_protocol() {
        // The case a naive union expansion gets wrong: expanding the
        // parent to {443} ∪ {22} would admit this child. Per protocol
        // the parent resolves Https to 443 only, so it must not.
        let parent = dest(glob("github.com"), &[], &[Protocol::Https, Protocol::Ssh]);
        let child = dest(exact("api.github.com"), &[22], &[Protocol::Https]);
        assert!(!parent.admits("api.github.com", 22, Protocol::Https));
        assert!(child.admits("api.github.com", 22, Protocol::Https));
        assert!(!child.is_subset_of(&parent));
    }

    #[test]
    fn protocol_subset_required() {
        let parent = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        let child = dest(
            exact("api.github.com"),
            &[443],
            &[Protocol::Https, Protocol::Ssh],
        );
        assert!(!child.is_subset_of(&parent));
    }

    /// One shared table over which `is_subset_of` (the lattice) and
    /// `admits` (the enforcement function the egress proxy runs) must
    /// agree. The oracle is exhaustive: for every (host, port,
    /// protocol) triple in a fixed universe, containment under `admits`
    /// is computed directly and compared against the lattice verdict.
    ///
    /// The two readings of an empty `ports` list disagreeing on exactly
    /// this table is what M4 / `docs/future/0060` recorded.
    #[test]
    fn lattice_and_enforcement_agree_on_a_shared_table() {
        /// How the lattice verdict is expected to relate to exhaustive
        /// containment under `admits`.
        enum Agreement {
            /// The lattice verdict equals containment.
            Exact,
            /// The lattice refuses a pair containment allows — the
            /// documented host-axis conservatism for a destination that
            /// admits nothing at all.
            ConservativeRefusal,
        }
        use Agreement::{ConservativeRefusal, Exact};

        const HOSTS: &[&str] = &[
            "api.github.com",
            "deep.api.github.com",
            "github.com",
            "gitlab.com",
            "registry.npmjs.org",
        ];
        const PORTS: &[u16] = &[22, 80, 443, 8443, 9418];
        const PROTOCOLS: &[Protocol] = &[
            Protocol::Https,
            Protocol::Http,
            Protocol::Ssh,
            Protocol::Tcp,
        ];

        let cases: Vec<(&str, AllowedDestination, AllowedDestination, Agreement)> = vec![
            (
                "reflexive, explicit ports",
                dest(exact("api.github.com"), &[443], &[Protocol::Https]),
                dest(exact("api.github.com"), &[443], &[Protocol::Https]),
                Exact,
            ),
            (
                "reflexive, empty ports",
                dest(glob("github.com"), &[], &[Protocol::Https]),
                dest(glob("github.com"), &[], &[Protocol::Https]),
                Exact,
            ),
            (
                "host and port narrowing",
                dest(exact("api.github.com"), &[443], &[Protocol::Https]),
                dest(glob("github.com"), &[443, 8443], &[Protocol::Https]),
                Exact,
            ),
            (
                "M4: empty parent, child names an extra port",
                dest(exact("api.github.com"), &[443, 8443], &[Protocol::Https]),
                dest(glob("github.com"), &[], &[Protocol::Https]),
                Exact,
            ),
            (
                "M4: empty parent, child names only the default",
                dest(exact("api.github.com"), &[443], &[Protocol::Https]),
                dest(glob("github.com"), &[], &[Protocol::Https]),
                Exact,
            ),
            (
                "M4 mirror: empty child under a parent carrying the default",
                dest(exact("api.github.com"), &[], &[Protocol::Https]),
                dest(glob("github.com"), &[443], &[Protocol::Https]),
                Exact,
            ),
            (
                "M4 mirror: empty child under a parent missing the default",
                dest(exact("api.github.com"), &[], &[Protocol::Https]),
                dest(glob("github.com"), &[8443], &[Protocol::Https]),
                Exact,
            ),
            (
                "no union: child borrows the parent's other protocol default",
                dest(exact("api.github.com"), &[22], &[Protocol::Https]),
                dest(glob("github.com"), &[], &[Protocol::Https, Protocol::Ssh]),
                Exact,
            ),
            (
                "protocol widening",
                dest(
                    exact("api.github.com"),
                    &[443],
                    &[Protocol::Https, Protocol::Ssh],
                ),
                dest(exact("api.github.com"), &[443], &[Protocol::Https]),
                Exact,
            ),
            (
                "protocol widening via the scheme default",
                dest(exact("api.github.com"), &[], &[Protocol::Ssh]),
                dest(glob("github.com"), &[], &[Protocol::Https]),
                Exact,
            ),
            (
                "http default",
                dest(exact("api.github.com"), &[], &[Protocol::Http]),
                dest(glob("github.com"), &[80], &[Protocol::Http]),
                Exact,
            ),
            (
                "ssh default",
                dest(exact("api.github.com"), &[22], &[Protocol::Ssh]),
                dest(glob("github.com"), &[], &[Protocol::Ssh]),
                Exact,
            ),
            (
                "tcp: empty parent admits nothing, explicit child is a widening",
                dest(exact("api.github.com"), &[9418], &[Protocol::Tcp]),
                dest(glob("github.com"), &[], &[Protocol::Tcp]),
                Exact,
            ),
            (
                "tcp: a vacuous protocol rides along a real one",
                dest(
                    exact("api.github.com"),
                    &[],
                    &[Protocol::Https, Protocol::Tcp],
                ),
                dest(glob("github.com"), &[], &[Protocol::Https]),
                Exact,
            ),
            (
                "vacuous child, unrelated host — refused on the host axis",
                dest(exact("gitlab.com"), &[], &[Protocol::Tcp]),
                dest(glob("github.com"), &[443], &[Protocol::Https]),
                ConservativeRefusal,
            ),
            // ADR 0037 (gortyn/3.2): the proxy admits under
            // `admitting_protocol`, so these rows exist to drive the
            // admitting-protocol soundness check below through both a
            // port-affine tie (22 under `[Https, Ssh]` → `Ssh`) and a
            // declared-label case (`Https` on 22).
            (
                "port-affine tie: both sides declare [Https, Ssh] over 22",
                dest(
                    exact("api.github.com"),
                    &[22],
                    &[Protocol::Https, Protocol::Ssh],
                ),
                dest(glob("github.com"), &[22], &[Protocol::Https, Protocol::Ssh]),
                Exact,
            ),
            (
                "declared label: Https on 22 admitted as https at both levels",
                dest(exact("api.github.com"), &[22], &[Protocol::Https]),
                dest(glob("github.com"), &[22, 443], &[Protocol::Https]),
                Exact,
            ),
        ];

        for (name, child, parent, agreement) in cases {
            let lattice = child.is_subset_of(&parent);
            let contained = HOSTS.iter().all(|h| {
                PORTS.iter().all(|&port| {
                    PROTOCOLS.iter().all(|&proto| {
                        !child.admits(h, port, proto) || parent.admits(h, port, proto)
                    })
                })
            });

            // Soundness holds unconditionally: the lattice never admits
            // a child that widens what `admits` lets past the parent.
            assert!(
                !lattice || contained,
                "{name}: is_subset_of admitted a child that widens `admits`"
            );
            // ADR 0037: the proxy's read is `admitting_protocol`, not a
            // per-protocol `admits`. Whatever label the child admits a
            // `(host, port)` under, the parent must permit that same label —
            // otherwise a child could be admitted under a protocol its
            // parent never granted.
            let child_policy = policy(vec![child.clone()]);
            let parent_policy = policy(vec![parent.clone()]);
            for h in HOSTS {
                for &port in PORTS {
                    if let Some(proto) = child_policy.admitting_protocol(h, port) {
                        assert!(
                            !lattice || parent_policy.permits(h, port, proto),
                            "{name}: child admits {h}:{port} as {} but the parent does not",
                            proto.as_str()
                        );
                    }
                }
            }
            match agreement {
                Exact => assert_eq!(
                    lattice, contained,
                    "{name}: lattice={lattice} but exhaustive containment={contained}"
                ),
                ConservativeRefusal => assert!(
                    !lattice && contained,
                    "{name}: expected a conservative refusal (lattice=false, \
                     containment=true), got lattice={lattice} containment={contained}"
                ),
            }
        }
    }

    // ---- NetworkPolicy construction (R1, R3) ----

    #[test]
    fn policy_rejects_empty_destinations() {
        let err = NetworkPolicy::new(vec![], false, false, None).unwrap_err();
        assert!(matches!(err, CapabilityError::InvalidNetworkPolicy(_)));
    }

    #[test]
    fn policy_rejects_some_zero_bandwidth_cap() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        let err = NetworkPolicy::new(vec![d], false, false, Some(0)).unwrap_err();
        assert!(matches!(err, CapabilityError::InvalidNetworkPolicy(_)));
    }

    // ---- NetworkPolicy subsumption (flag direction, bandwidth ordering) ----

    #[test]
    fn flag_direction_allow_http() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        let restrictive = policy(vec![d.clone()]);
        let permissive = NetworkPolicy::new(vec![d], true, false, None).expect("permissive policy");
        assert!(restrictive.is_subset_of(&permissive));
        assert!(!permissive.is_subset_of(&restrictive));
    }

    #[test]
    fn flag_direction_mitm() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        let off = policy(vec![d.clone()]);
        let on = NetworkPolicy::new(vec![d], false, true, None).expect("mitm-on policy");
        assert!(off.is_subset_of(&on));
        assert!(!on.is_subset_of(&off));
    }

    #[test]
    fn bandwidth_unlimited_parent_subsumes_capped_child() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        let parent = policy(vec![d.clone()]); // bandwidth = None
        let child = NetworkPolicy::new(vec![d], false, false, Some(1_000_000)).unwrap();
        assert!(child.is_subset_of(&parent));
    }

    #[test]
    fn bandwidth_capped_parent_rejects_unlimited_child() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        let parent = NetworkPolicy::new(vec![d.clone()], false, false, Some(1_000_000)).unwrap();
        let child = policy(vec![d]); // bandwidth = None
        assert!(!child.is_subset_of(&parent));
    }

    #[test]
    fn bandwidth_child_cap_must_not_exceed_parent_cap() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        let parent = NetworkPolicy::new(vec![d.clone()], false, false, Some(1_000)).unwrap();
        let smaller = NetworkPolicy::new(vec![d.clone()], false, false, Some(500)).unwrap();
        let larger = NetworkPolicy::new(vec![d], false, false, Some(2_000)).unwrap();
        assert!(smaller.is_subset_of(&parent));
        assert!(!larger.is_subset_of(&parent));
    }

    // ---- DnsHostPattern::matches concrete-host matching ----

    #[test]
    fn matches_exact_is_case_and_trailing_dot_insensitive() {
        let p = exact("api.github.com");
        assert!(p.matches("api.github.com"));
        assert!(p.matches("API.GitHub.COM"));
        assert!(p.matches("api.github.com."));
        assert!(!p.matches("www.github.com"));
    }

    #[test]
    fn matches_glob_excludes_apex_includes_subdomain() {
        let p = glob("github.com");
        assert!(p.matches("api.github.com"));
        assert!(p.matches("raw.api.github.com"));
        // Apex is excluded (PRD lines 140-143).
        assert!(!p.matches("github.com"));
        // A different domain that merely ends in the same letters is
        // not a subdomain.
        assert!(!p.matches("notgithub.com"));
    }

    // ---- AllowedDestination::admits / NetworkPolicy::permits ----

    #[test]
    fn admits_empty_ports_uses_scheme_default() {
        let d = dest(exact("api.github.com"), &[], &[Protocol::Https]);
        assert!(d.admits("api.github.com", 443, Protocol::Https));
        assert!(!d.admits("api.github.com", 8443, Protocol::Https));
    }

    #[test]
    fn admits_explicit_ports_only() {
        let d = dest(exact("api.github.com"), &[8443], &[Protocol::Https]);
        assert!(d.admits("api.github.com", 8443, Protocol::Https));
        // 443 is the default but not in the explicit list.
        assert!(!d.admits("api.github.com", 443, Protocol::Https));
    }

    #[test]
    fn admits_requires_protocol_membership() {
        let d = dest(exact("api.github.com"), &[443], &[Protocol::Https]);
        assert!(!d.admits("api.github.com", 443, Protocol::Ssh));
    }

    #[test]
    fn admits_tcp_with_empty_ports_admits_nothing() {
        // Tcp has no scheme default; an empty port list cannot resolve.
        let d = dest(exact("git.example.com"), &[], &[Protocol::Tcp]);
        assert!(!d.admits("git.example.com", 9418, Protocol::Tcp));
        let explicit = dest(exact("git.example.com"), &[9418], &[Protocol::Tcp]);
        assert!(explicit.admits("git.example.com", 9418, Protocol::Tcp));
    }

    #[test]
    fn permits_matches_any_allowed_destination() {
        let policy = NetworkPolicy::new(
            vec![
                dest(glob("github.com"), &[443], &[Protocol::Https]),
                dest(exact("registry.npmjs.org"), &[], &[Protocol::Https]),
            ],
            false,
            false,
            None,
        )
        .unwrap();
        assert!(policy.permits("api.github.com", 443, Protocol::Https));
        assert!(policy.permits("registry.npmjs.org", 443, Protocol::Https));
        assert!(!policy.permits("gitlab.com", 443, Protocol::Https));
        // Apex of the glob is not a subdomain.
        assert!(!policy.permits("github.com", 443, Protocol::Https));
    }

    #[test]
    fn permits_gates_http_on_allow_http_flag() {
        let d = dest(exact("plain.example.com"), &[80], &[Protocol::Http]);
        let off = NetworkPolicy::new(vec![d.clone()], false, false, None).unwrap();
        let on = NetworkPolicy::new(vec![d], true, false, None).unwrap();
        assert!(!off.permits("plain.example.com", 80, Protocol::Http));
        assert!(on.permits("plain.example.com", 80, Protocol::Http));
    }

    // ---- Protocol::as_str / by_scheme_default / admitting_protocol (ADR 0037) ----

    /// `as_str` is the ONE enum→string mapping the audit payloads and the
    /// `network_connections` column share; `by_scheme_default` is the
    /// macro that leads the port-affine order. Both are append-only.
    #[test]
    fn protocol_as_str_is_the_one_mapping() {
        let all = [
            Protocol::Https,
            Protocol::Http,
            Protocol::Ssh,
            Protocol::Tcp,
        ];
        let strings: Vec<&str> = all.iter().map(|p| p.as_str()).collect();
        assert_eq!(strings, ["https", "http", "ssh", "tcp"]);
        let distinct: std::collections::HashSet<&str> = strings.iter().copied().collect();
        assert_eq!(distinct.len(), all.len(), "labels must be distinct");
        for label in &strings {
            assert_eq!(*label, label.to_ascii_lowercase());
        }
        assert_eq!(Protocol::by_scheme_default(443), Some(Protocol::Https));
        assert_eq!(Protocol::by_scheme_default(80), Some(Protocol::Http));
        assert_eq!(Protocol::by_scheme_default(22), Some(Protocol::Ssh));
        assert_eq!(Protocol::by_scheme_default(8443), None);
        assert_eq!(Protocol::by_scheme_default(9418), None);
        for p in all {
            assert_eq!(
                default_port(p).and_then(Protocol::by_scheme_default),
                default_port(p).map(|_| p),
                "by_scheme_default must invert default_port for {}",
                p.as_str()
            );
        }
    }

    /// The egress proxy's one policy read (ADR 0037 clauses 1–2): which
    /// declared protocol admits `(host, port)`, in port-affine order. Every
    /// `Some(p)` row is cross-checked against `permits`; every `None` row
    /// against all four protocols, so the table cannot drift from the
    /// per-triple gate.
    #[test]
    fn admitting_protocol_table() {
        use Protocol::{Http, Https, Ssh, Tcp};
        type Row<'a> = (
            &'a str,
            Vec<AllowedDestination>,
            bool,
            &'a str,
            u16,
            Option<Protocol>,
        );
        let cases: Vec<Row<'_>> = vec![
            (
                "bare Https admits nothing on 22 (effective ports {443})",
                vec![dest(exact("github.com"), &[], &[Https])],
                false,
                "github.com",
                22,
                None,
            ),
            (
                "bare Https admits its scheme default",
                vec![dest(exact("github.com"), &[], &[Https])],
                false,
                "github.com",
                443,
                Some(Https),
            ),
            (
                "Https with explicit port 22 is admitted AS https, never relabeled",
                vec![dest(exact("github.com"), &[22], &[Https])],
                false,
                "github.com",
                22,
                Some(Https),
            ),
            (
                "declared Ssh admits 22 as ssh",
                vec![dest(exact("github.com"), &[], &[Ssh])],
                false,
                "github.com",
                22,
                Some(Ssh),
            ),
            (
                "Ssh on a nonstandard port is declared truthfully",
                vec![dest(exact("ssh.github.com"), &[443], &[Ssh])],
                false,
                "ssh.github.com",
                443,
                Some(Ssh),
            ),
            (
                "port-affine beats declaration order: [Https, Ssh] on 22 → Ssh",
                vec![dest(exact("github.com"), &[22, 443], &[Https, Ssh])],
                false,
                "github.com",
                22,
                Some(Ssh),
            ),
            (
                "port-affine beats declaration order: [Ssh, Https] on 443 → Https",
                vec![dest(exact("github.com"), &[22, 443], &[Ssh, Https])],
                false,
                "github.com",
                443,
                Some(Https),
            ),
            (
                "no port-affine candidate: canonical order puts Https before Tcp",
                vec![dest(exact("github.com"), &[8443], &[Tcp, Https])],
                false,
                "github.com",
                8443,
                Some(Https),
            ),
            (
                "non-affine canonical order puts Ssh before Http",
                vec![dest(exact("github.com"), &[8443], &[Http, Ssh])],
                true,
                "github.com",
                8443,
                Some(Ssh),
            ),
            (
                "non-affine canonical order puts Http before Tcp",
                vec![dest(exact("github.com"), &[8443], &[Tcp, Http])],
                true,
                "github.com",
                8443,
                Some(Http),
            ),
            (
                "port-affine Http on 80 beats canonical Https",
                vec![dest(exact("github.com"), &[80], &[Https, Ssh, Http, Tcp])],
                true,
                "github.com",
                80,
                Some(Http),
            ),
            (
                "blocked port-affine Http falls through to a permitted declaration",
                vec![dest(exact("github.com"), &[80], &[Http, Https])],
                false,
                "github.com",
                80,
                Some(Https),
            ),
            (
                "canonical order applies across overlapping destinations",
                vec![
                    dest(exact("github.com"), &[8443], &[Http]),
                    dest(exact("github.com"), &[8443], &[Ssh]),
                ],
                true,
                "github.com",
                8443,
                Some(Ssh),
            ),
            (
                "Tcp without ports admits nothing",
                vec![dest(exact("git.example"), &[], &[Tcp])],
                false,
                "git.example",
                9418,
                None,
            ),
            (
                "Tcp with explicit ports admits as tcp",
                vec![dest(exact("git.example"), &[9418], &[Tcp])],
                false,
                "git.example",
                9418,
                Some(Tcp),
            ),
            (
                "Http stays gated by allow_http = false",
                vec![dest(exact("plain.example"), &[], &[Http])],
                false,
                "plain.example",
                80,
                None,
            ),
            (
                "Http is admitted under allow_http = true",
                vec![dest(exact("plain.example"), &[], &[Http])],
                true,
                "plain.example",
                80,
                Some(Http),
            ),
            (
                "subdomain glob excludes the apex",
                vec![dest(glob("github.com"), &[], &[Ssh])],
                false,
                "github.com",
                22,
                None,
            ),
            (
                "subdomain glob admits a subdomain",
                vec![dest(glob("github.com"), &[], &[Ssh])],
                false,
                "api.github.com",
                22,
                Some(Ssh),
            ),
            (
                "the admitting destination may be any in the list",
                vec![
                    dest(exact("a.example"), &[], &[Https]),
                    dest(exact("b.example"), &[], &[Ssh]),
                ],
                false,
                "b.example",
                22,
                Some(Ssh),
            ),
            (
                "an undeclared host admits nothing under any protocol",
                vec![dest(
                    exact("a.example"),
                    &[22, 80, 443],
                    &[Https, Ssh, Http, Tcp],
                )],
                true,
                "c.example",
                443,
                None,
            ),
        ];
        for (name, dests, allow_http, host, port, expected) in cases {
            let p = NetworkPolicy::new(dests, allow_http, false, None).unwrap();
            assert_eq!(p.admitting_protocol(host, port), expected, "{name}");
            match expected {
                Some(proto) => assert!(
                    p.permits(host, port, proto),
                    "{name}: the admitting protocol is not permitted"
                ),
                None => assert!(
                    [Https, Http, Ssh, Tcp]
                        .iter()
                        .all(|&proto| !p.permits(host, port, proto)),
                    "{name}: some protocol permits but admitting_protocol is None"
                ),
            }
        }
    }
}
