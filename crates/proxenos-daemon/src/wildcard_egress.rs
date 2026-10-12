// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The startup WARN for a stored recipe that allows a wildcard egress host.
//!
//! A stored recipe row never changes after it is written (no reseed
//! generation), so an install that kept a `*.<domain>` row — a pre-0.27.1
//! seeded `*.github.com`, or one an operator registered — keeps it. Proxenos
//! still allows it (operator ruling, release-readiness F3); this line is the
//! signal that names what the wildcard admits and how to narrow it.

use std::collections::HashSet;

use proxenos_capabilities::wildcard_note;
use proxenos_recipes::HarnessRecipe;
use proxenos_types::RecipeId;

/// One WARN per wildcard row of every recipe given, every call; `enabled`
/// holds the ids of the enabled ones. A disabled recipe warns too, worded as
/// what it would allow: it can be re-enabled without registering again. The
/// pattern, ports and text are [`wildcard_note`]'s, the same the app's recipe
/// editor shows.
pub(crate) fn warn_wildcard_egress(recipes: &[HarnessRecipe], enabled: &HashSet<RecipeId>) {
    for recipe in recipes {
        for d in &recipe.network_policy.allowed_destinations {
            let Some(note) = wildcard_note(d, recipe.network_policy.allow_http) else {
                continue;
            };
            let http_off = !recipe.network_policy.allow_http
                && d.protocols.contains(&proxenos_capabilities::Protocol::Http);
            let ports = if note.ports.is_empty() && http_off {
                "no port while plain HTTP is off".to_string()
            } else if note.ports.is_empty() {
                "no port".to_string()
            } else {
                let list: Vec<String> = note.ports.iter().map(u16::to_string).collect();
                format!("ports {}", list.join(", "))
            };
            let (pattern, text) = (&note.pattern, &note.text);
            if enabled.contains(&recipe.id) {
                tracing::warn!(
                    recipe = %recipe.name,
                    recipe_id = %recipe.id.0,
                    host = %pattern,
                    ports = %ports,
                    "recipe `{}` allows egress to `{pattern}` ({ports}). {text}",
                    recipe.name,
                );
            } else {
                tracing::warn!(
                    recipe = %recipe.name,
                    recipe_id = %recipe.id.0,
                    host = %pattern,
                    ports = %ports,
                    "recipe `{}` (disabled) would allow egress to `{pattern}` ({ports}) if \
                     re-enabled. {text}",
                    recipe.name,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use proxenos_capabilities::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};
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
        warnings_as(recipe, true)
    }

    fn warnings_as(recipe: &HarnessRecipe, is_enabled: bool) -> Vec<String> {
        let enabled: HashSet<RecipeId> = if is_enabled {
            HashSet::from([recipe.id])
        } else {
            HashSet::new()
        };
        let events = Arc::new(Mutex::new(Vec::new()));
        let subscriber = tracing_subscriber::registry().with(Capture(events.clone()));
        tracing::subscriber::with_default(subscriber, || {
            warn_wildcard_egress(std::slice::from_ref(recipe), &enabled)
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

    /// The ports listed are the ones the proxy admits: an `http` entry's
    /// only while allow_http is on.
    #[test]
    fn the_ports_are_the_ones_the_proxy_admits() {
        let row = AllowedDestination::new(
            DnsHostPattern::parse("*.example.com").unwrap(),
            vec![],
            vec![Protocol::Https, Protocol::Http],
        )
        .unwrap();
        let mut recipe = recipe_with(&["*.example.com"]);
        for (allow_http, want) in [(false, "(ports 443)"), (true, "(ports 80, 443)")] {
            recipe.network_policy =
                NetworkPolicy::new(vec![row.clone()], allow_http, false, None).unwrap();
            let got = warnings(&recipe);
            assert_eq!(got.len(), 1, "{got:?}");
            assert!(got[0].contains(want), "allow_http {allow_http}: {}", got[0]);
        }
    }

    /// A row the proxy admits on no port says why only when the reason is
    /// plain HTTP being off.
    #[test]
    fn a_row_admitting_no_port_says_why_only_when_it_is_plain_http() {
        let row = |protocol| {
            AllowedDestination::new(
                DnsHostPattern::parse("*.example.com").unwrap(),
                vec![],
                vec![protocol],
            )
            .unwrap()
        };
        let mut recipe = recipe_with(&["*.example.com"]);
        for (protocol, allow_http, want) in [
            (Protocol::Http, false, "(no port while plain HTTP is off)"),
            (Protocol::Tcp, true, "(no port)"),
        ] {
            recipe.network_policy =
                NetworkPolicy::new(vec![row(protocol)], allow_http, false, None).unwrap();
            let got = warnings(&recipe);
            assert_eq!(got.len(), 1, "{got:?}");
            assert!(got[0].contains(want), "{protocol:?}: {}", got[0]);
        }
    }

    /// A disabled recipe still warns, as what it would allow once re-enabled.
    #[test]
    fn a_disabled_recipe_warns_as_what_it_would_allow() {
        let recipe = recipe_with(&["*.github.com"]);
        let got = warnings_as(&recipe, false);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(
            got[0].contains(
                "(disabled) would allow egress to `*.github.com` (ports 443) if re-enabled"
            ),
            "{}",
            got[0]
        );
        let enabled = warnings_as(&recipe, true);
        assert!(!enabled[0].contains("disabled"), "{}", enabled[0]);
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
