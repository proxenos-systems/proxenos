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

        if body.is_empty() {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "host pattern body is empty",
            ));
        }
        if body.contains("..") {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "host pattern contains empty label",
            ));
        }
        if body.starts_with('.') || body.ends_with('.') {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "host pattern has leading or trailing dot",
            ));
        }
        if body.contains('*') {
            return Err(CapabilityError::InvalidNetworkPolicy(
                "wildcard `*` may only appear at the start as `*.`",
            ));
        }
        for ch in body.chars() {
            if !(ch.is_ascii_alphanumeric() || ch == '.' || ch == '-') {
                return Err(CapabilityError::InvalidNetworkPolicy(
                    "host pattern contains invalid character",
                ));
            }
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

/// `true` iff `child` is a proper subdomain of `parent` (i.e. `child
/// = "<something>.<parent>"`). Used by [`DnsHostPattern::is_subset_of`].
fn is_subdomain_of(child: &str, parent: &str) -> bool {
    let Some(prefix) = child.strip_suffix(parent) else {
        return false;
    };
    !prefix.is_empty() && prefix.ends_with('.')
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
    /// SSH — raw TCP passthrough; original destination read via
    /// `SO_ORIGINAL_DST` on Linux or via a framed prefix on macOS.
    Ssh,
    /// Generic TCP — same passthrough as SSH but on declared ports.
    Tcp,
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
        })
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

    /// Returns `true` iff every concrete (host, port, protocol)
    /// triple that `self` admits is also admitted by `parent`.
    fn is_subset_of(&self, parent: &AllowedDestination) -> bool {
        if !self.host_pattern.is_subset_of(&parent.host_pattern) {
            return false;
        }
        // Parent with empty `ports` covers every port; otherwise the
        // child's ports must be a subset of the parent's set.
        if !parent.ports.is_empty() {
            let child_ports_subsumed = self.ports.iter().all(|p| parent.ports.contains(p))
                    // If the child also has empty ports it means "all
                    // ports"; the parent has restricted ports, so the
                    // child cannot be a subset.
                    && !self.ports.is_empty();
            if !child_ports_subsumed {
                return false;
            }
        }
        self.protocols.iter().all(|p| parent.protocols.contains(p))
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
        if protocol == Protocol::Http && !self.allow_http {
            return false;
        }
        self.allowed_destinations
            .iter()
            .any(|d| d.admits(host, port, protocol))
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

    #[test]
    fn parent_empty_ports_subsumes_any_child_ports() {
        let parent = dest(glob("github.com"), &[], &[Protocol::Https]);
        let child = dest(exact("api.github.com"), &[443, 8443], &[Protocol::Https]);
        assert!(child.is_subset_of(&parent));
    }

    #[test]
    fn child_empty_ports_widens_against_restricted_parent() {
        let parent = dest(glob("github.com"), &[443], &[Protocol::Https]);
        let child = dest(exact("api.github.com"), &[], &[Protocol::Https]);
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
}
