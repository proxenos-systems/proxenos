// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The seat-side relay ceiling (byzantion/5.3, ADR 0019): the effective
//! relay set a seat may home on = the installed snapshot's authorized-relay
//! set ∩ the operator's `relay_selection` (by NAME; absent = all-authorized
//! — the transparency default). Selection is mutable policy BENEATH the
//! ceiling and can never widen it: an unknown selected name adds nothing.
//!
//! Config `relay_urls` is BOOTSTRAP-ONLY as of byzantion/5.3: it names the
//! bind posture at installed epoch 0 (no snapshot yet — the window in which
//! a fresh seat reaches its coordinator); once a snapshot installs, the
//! ceiling governs and out-of-ceiling bootstrap relays are dropped loudly.
//!
//! URL comparison is parsed-[`RelayUrl`] equality, never raw strings (mint
//! signs the exact string; `host.` ≠ `host` even parsed, and mint refuses
//! trailing dots — so a dotted hint simply never matches). Every shrink is
//! fail-closed: an entry that does not parse is dropped with a WARN, never
//! passed through.

use iroh::RelayUrl;
use proxenos_mesh_cert::RelayEntry;

/// One relay of the effective set: the ceremony NAME (the selection/display
/// key), the parsed URL (the enforcement key), and the signed raw string
/// (what binds, self-publishes, and logs — byte-exact as minted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EffectiveRelay {
    pub(crate) name: String,
    pub(crate) url: RelayUrl,
    pub(crate) raw: String,
}

/// The seat's current ceiling state — written only by the ONE install gate
/// (the `AuthorizedSet` discipline), read by the supervisor loop and the
/// coordinator clients (never held across an await).
#[derive(Debug, Default)]
pub(crate) struct RelayCeiling {
    /// The installed epoch; 0 = the bootstrap window (nothing installed —
    /// the ceiling is not yet active and config `relay_urls` governs).
    pub(crate) epoch: u64,
    /// The effective set (authorized ∩ selected). Empty at epoch > 0 is the
    /// signed LAN-only posture: everything relay-shaped strips.
    pub(crate) effective: Vec<EffectiveRelay>,
    /// The bootstrap self-publish URL (config `relay_urls` first entry) —
    /// consulted only in the bootstrap window.
    pub(crate) bootstrap_self: Option<String>,
}

impl RelayCeiling {
    /// The ceiling enforces iff a snapshot installed.
    pub(crate) fn active(&self) -> bool {
        self.epoch > 0
    }

    /// Whether a composed relay hint may survive to the dial. Inactive
    /// ceiling permits everything (the bootstrap window); active, the hint
    /// must parse AND match an effective relay (parse failure = strip —
    /// fail closed).
    pub(crate) fn permits(&self, raw_hint: &str) -> bool {
        if !self.active() {
            return true;
        }
        match raw_hint.parse::<RelayUrl>() {
            Ok(url) => self.effective.iter().any(|r| r.url == url),
            Err(_) => false,
        }
    }

    /// The `relay_url` this seat self-publishes in its directory entry:
    /// the effective set's first entry once installed (none ⇒ absent —
    /// LAN-only publishes no relay), the bootstrap config relay before.
    pub(crate) fn self_relay_url(&self) -> Option<String> {
        if self.active() {
            self.effective.first().map(|r| r.raw.clone())
        } else {
            self.bootstrap_self.clone()
        }
    }

    /// Whether a connection's SELECTED path transits a relay this ceiling
    /// does not permit: the one relay-transit predicate, read by the
    /// registry sweep and by a coordinator client's gate alike.
    pub(crate) fn excludes(&self, path: &proxenos_ipc::PathMetrics) -> bool {
        matches!(
            path.path_kind,
            proxenos_ipc::PathKind::Relay | proxenos_ipc::PathKind::Mixed
        ) && path.relay_url.as_deref().is_some_and(|u| !self.permits(u))
    }
}

/// Compute the effective set: `authorized` (the verify-side already dropped
/// malformed/role-less/duplicate entries) filtered by `selection` NAMEs.
/// `None` = all-authorized; a selected name with no authorized entry WARNs
/// and adds nothing (never widens); an authorized URL iroh refuses to parse
/// drops with a WARN (fail-closed shrink — mint enforced canonical https,
/// so this arm is belt-and-suspenders).
pub(crate) fn effective_relays(
    authorized: &[RelayEntry],
    selection: Option<&[String]>,
) -> Vec<EffectiveRelay> {
    if let Some(names) = selection {
        for name in names {
            if !authorized.iter().any(|e| &e.name == name) {
                tracing::warn!(
                    target: "mesh",
                    name = %name,
                    "relay_selection names an unauthorized relay; skipped \
                     (selection never widens the ceiling)"
                );
            }
        }
    }
    authorized
        .iter()
        .filter(|e| selection.is_none_or(|names| names.iter().any(|n| n == &e.name)))
        .filter_map(|e| match e.url.parse::<RelayUrl>() {
            Ok(url) => Some(EffectiveRelay {
                name: e.name.clone(),
                url,
                raw: e.url.clone(),
            }),
            Err(err) => {
                tracing::warn!(
                    target: "mesh",
                    name = %e.name,
                    url = %e.url,
                    error = %err,
                    "authorized relay URL does not parse as a RelayUrl; \
                     dropped (fail-closed shrink)"
                );
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, url: &str) -> RelayEntry {
        RelayEntry {
            name: name.into(),
            url: url.into(),
            roles: proxenos_mesh_cert::RELAY_ROLE_RELAY,
            region: String::new(),
        }
    }

    fn names(set: &[EffectiveRelay]) -> Vec<&str> {
        set.iter().map(|r| r.name.as_str()).collect()
    }

    #[test]
    fn selection_absent_takes_all_authorized() {
        let authorized = [
            entry("fsn1", "https://fsn1.relay.proxenos.systems"),
            entry("hel1", "https://hel1.relay.proxenos.systems"),
        ];
        let set = effective_relays(&authorized, None);
        assert_eq!(names(&set), ["fsn1", "hel1"]);
        assert_eq!(set[0].raw, "https://fsn1.relay.proxenos.systems");
    }

    #[test]
    fn selection_narrows_and_never_widens() {
        let authorized = [
            entry("fsn1", "https://fsn1.relay.proxenos.systems"),
            entry("hel1", "https://hel1.relay.proxenos.systems"),
        ];
        // Partial: the subset, in authorized order.
        let sel = vec!["hel1".to_string()];
        assert_eq!(names(&effective_relays(&authorized, Some(&sel))), ["hel1"]);
        // Unknown names are skipped — never invented into the set.
        let sel = vec!["hel1".to_string(), "phantom".to_string()];
        assert_eq!(names(&effective_relays(&authorized, Some(&sel))), ["hel1"]);
        // Fully-unknown selection: empty, not all-authorized.
        let sel = vec!["phantom".to_string()];
        assert!(effective_relays(&authorized, Some(&sel)).is_empty());
        // Empty selection: the operator opted out of every relay.
        assert!(effective_relays(&authorized, Some(&[])).is_empty());
    }

    #[test]
    fn unparseable_authorized_url_drops_fail_closed() {
        // Mint refuses these, but the verify side is deliberately
        // drop-with-WARN — the seat must shrink, never pass through.
        let authorized = [
            entry("bad", "https://exa mple.com"),
            entry("good", "https://fsn1.relay.proxenos.systems"),
        ];
        assert_eq!(names(&effective_relays(&authorized, None)), ["good"]);
    }

    #[test]
    fn permits_is_parsed_equality_and_bootstrap_permits_everything() {
        let ceiling = RelayCeiling {
            epoch: 3,
            effective: effective_relays(
                &[entry("fsn1", "https://fsn1.relay.proxenos.systems")],
                None,
            ),
            bootstrap_self: None,
        };
        assert!(ceiling.permits("https://fsn1.relay.proxenos.systems"));
        // Parsed equality: case-normalized host and a trailing slash match…
        assert!(ceiling.permits("HTTPS://FSN1.RELAY.PROXENOS.SYSTEMS/"));
        // …a trailing-dot host does NOT (mint refuses dots; `host.` ≠ `host`).
        assert!(!ceiling.permits("https://fsn1.relay.proxenos.systems./"));
        assert!(!ceiling.permits("https://other.example"));
        // Unparseable hints strip (fail closed).
        assert!(!ceiling.permits("not a url"));

        // The signed LAN-only posture: installed + empty permits nothing.
        let lan_only = RelayCeiling {
            epoch: 3,
            effective: vec![],
            bootstrap_self: Some("https://boot.example".into()),
        };
        assert!(!lan_only.permits("https://fsn1.relay.proxenos.systems"));

        // The bootstrap window (epoch 0) permits everything — the ceiling
        // is not yet active.
        let bootstrap = RelayCeiling {
            epoch: 0,
            effective: vec![],
            bootstrap_self: None,
        };
        assert!(bootstrap.permits("https://anything.example"));
    }

    #[test]
    fn self_relay_url_derives_from_ceiling_then_bootstrap() {
        let installed = RelayCeiling {
            epoch: 2,
            effective: effective_relays(
                &[
                    entry("fsn1", "https://fsn1.relay.proxenos.systems"),
                    entry("hel1", "https://hel1.relay.proxenos.systems"),
                ],
                None,
            ),
            bootstrap_self: Some("https://boot.example".into()),
        };
        assert_eq!(
            installed.self_relay_url().as_deref(),
            Some("https://fsn1.relay.proxenos.systems"),
            "installed: the effective set's first entry, never the bootstrap"
        );

        let lan_only = RelayCeiling {
            epoch: 2,
            effective: vec![],
            bootstrap_self: Some("https://boot.example".into()),
        };
        assert_eq!(
            lan_only.self_relay_url(),
            None,
            "LAN-only publishes no relay"
        );

        let bootstrap = RelayCeiling {
            epoch: 0,
            effective: vec![],
            bootstrap_self: Some("https://boot.example".into()),
        };
        assert_eq!(
            bootstrap.self_relay_url().as_deref(),
            Some("https://boot.example")
        );
    }
}
