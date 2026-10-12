// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The startup WARN for a stored recipe that allows a wildcard egress host.
//!
//! A stored recipe row never changes after it is written (no reseed
//! generation), so an install that kept a `*.<domain>` row — a pre-0.27.1
//! seeded `*.github.com`, or one an operator registered — keeps it. Proxenos
//! still allows it (operator ruling, release-readiness F3); this line is the
//! signal that names what the wildcard admits and how to narrow it.

use std::collections::BTreeSet;

use proxenos_capabilities::{DnsHostPattern, Protocol};
use proxenos_recipes::HarnessRecipe;

/// One WARN per wildcard row of every recipe given, every call.
pub(crate) fn warn_wildcard_egress(recipes: &[HarnessRecipe]) {
    for recipe in recipes {
        for d in &recipe.network_policy.allowed_destinations {
            let DnsHostPattern::SubdomainGlob(apex) = &d.host_pattern else {
                continue;
            };
            let ports: BTreeSet<u16> = [
                Protocol::Https,
                Protocol::Ssh,
                Protocol::Http,
                Protocol::Tcp,
            ]
            .into_iter()
            .filter(|p| d.protocols.contains(p))
            .flat_map(|p| d.effective_ports(p))
            .collect();
            let port_list = ports
                .iter()
                .map(u16::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            // The one known risk measured live (`defaults.rs`, the 0148
            // close): GitHub's SSH-over-443 endpoint. Asked of this row the
            // way the proxy decides it (`NetworkPolicy::permits`: `http`
            // only under `allow_http`), so a broader glob (`*.com`) names it
            // too and a refused `http` row never does.
            let reaches_ssh_443 = [
                Protocol::Https,
                Protocol::Ssh,
                Protocol::Http,
                Protocol::Tcp,
            ]
            .into_iter()
            .any(|p| {
                (p != Protocol::Http || recipe.network_policy.allow_http)
                    && d.admits("ssh.github.com", 443, p)
            });
            let known_risk = if reaches_ssh_443 {
                " This includes ssh.github.com:443, GitHub's SSH-over-443 endpoint: git over \
                 SSH from the sandbox without a declared SSH grant."
            } else {
                ""
            };
            tracing::warn!(
                recipe = %recipe.name,
                recipe_id = %recipe.id.0,
                host = %format!("*.{apex}"),
                ports = %port_list,
                "recipe `{}` allows egress to `*.{apex}` (ports {port_list}): a wildcard admits \
                 every name under {apex}, including hosts this recipe was never meant to reach, \
                 and anything served there can carry data into or out of the sandbox.{known_risk} \
                 Proxenos still allows it. To narrow it, replace the row with the exact hosts \
                 the harness uses, or pick an egress group in the app's recipe editor. For a \
                 seeded recipe, remove it and register it again to get the current default.",
                recipe.name,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use proxenos_capabilities::{AllowedDestination, NetworkPolicy};
    use tracing_subscriber::layer::SubscriberExt;

    use super::*;

    struct Capture(Arc<Mutex<Vec<(tracing::Level, String)>>>);

    struct MessageVisitor(String);

    impl tracing::field::Visit for MessageVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                self.0 = format!("{value:?}");
            }
        }
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _context: tracing_subscriber::layer::Context<'_, S>,
        ) {
            let mut visitor = MessageVisitor(String::new());
            event.record(&mut visitor);
            self.0
                .lock()
                .unwrap()
                .push((*event.metadata().level(), visitor.0));
        }
    }

    fn recipe_with(hosts: &[&str]) -> HarnessRecipe {
        let dests = hosts
            .iter()
            .map(|h| {
                AllowedDestination::new(
                    DnsHostPattern::parse(h).unwrap(),
                    vec![443],
                    vec![Protocol::Https],
                )
                .unwrap()
            })
            .collect();
        let mut recipe = proxenos_recipes::claude_code_broker_recipe();
        recipe.network_policy = NetworkPolicy::new(dests, false, false, None).unwrap();
        recipe
    }

    fn warnings(recipe: &HarnessRecipe) -> Vec<String> {
        let events = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(Capture(events.clone()));
        tracing::subscriber::with_default(subscriber, || {
            warn_wildcard_egress(std::slice::from_ref(recipe))
        });
        let events = events.lock().unwrap();
        events
            .iter()
            .filter(|(level, _)| *level == tracing::Level::WARN)
            .map(|(_, message)| message.clone())
            .collect()
    }

    #[test]
    fn a_github_wildcard_row_warns_and_names_the_ssh_endpoint() {
        let got = warnings(&recipe_with(&["*.github.com", "registry.npmjs.org"]));
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].contains("`*.github.com` (ports 443)"), "{}", got[0]);
        assert!(
            got[0].contains("admits every name under github.com"),
            "{}",
            got[0]
        );
        assert!(got[0].contains("ssh.github.com:443"), "{}", got[0]);
        assert!(
            got[0].contains("remove it and register it again"),
            "{}",
            got[0]
        );
    }

    #[test]
    fn exact_rows_do_not_warn() {
        let got = warnings(&recipe_with(&["github.com", "api.github.com"]));
        assert!(got.is_empty(), "{got:?}");
    }

    /// A broader glob admits the same endpoint, so it names it too.
    #[test]
    fn a_broader_wildcard_also_names_the_ssh_endpoint() {
        let got = warnings(&recipe_with(&["*.com"]));
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].contains("ssh.github.com:443"), "{}", got[0]);
    }

    /// An `http` row the proxy refuses (`allow_http` off) does not reach the
    /// endpoint, so the WARN does not claim it.
    #[test]
    fn a_refused_http_wildcard_does_not_name_the_ssh_endpoint() {
        let row = AllowedDestination::new(
            DnsHostPattern::parse("*.github.com").unwrap(),
            vec![443],
            vec![Protocol::Http],
        )
        .unwrap();
        let mut recipe = recipe_with(&["*.github.com"]);
        recipe.network_policy = NetworkPolicy::new(vec![row], false, false, None).unwrap();
        let got = warnings(&recipe);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(!got[0].contains("ssh.github.com"), "{}", got[0]);
    }

    #[test]
    fn another_wildcard_warns_without_the_github_line() {
        let got = warnings(&recipe_with(&["*.example.com"]));
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(
            got[0].contains("admits every name under example.com"),
            "{}",
            got[0]
        );
        assert!(!got[0].contains("ssh.github.com"), "{}", got[0]);
    }
}
