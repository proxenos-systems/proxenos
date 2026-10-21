// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P6-24's tables: the one rendering rule; the sheet table (the PRD's draft
//! and its variants, and hostile names in, safe text out); the length bound
//! and its property twin; the `known_hosts` lookup; and Q05's recipe cases
//! and the destination lookup against real records.

use std::os::unix::fs::PermissionsExt as _;

use proptest::prelude::*;
use proxenos_grants::SelfSeatSign;
use proxenos_ssh_agent_broker::generators::{KeyAlgorithm, TestKey};

use super::*;

const SANDBOX: SandboxId = SandboxId(uuid::Uuid::from_bytes([0x3c; 16]));
/// The id prefix every fallback shows for [`SANDBOX`].
const SANDBOX_PREFIX: &str = "3c3c3c3c…";

fn key(seed: u8) -> TestKey {
    TestKey::from_seed(KeyAlgorithm::Ed25519, [seed; 32])
}

fn fp(seed: u8) -> String {
    Fingerprint::of_blob(&key(seed).public_blob()).to_string()
}

/// The draft's short form of a fingerprint, spelled out independently.
fn short(fp: &str) -> String {
    let digest = fp.strip_prefix("SHA256:").unwrap();
    format!("SHA256:{}…{}", &digest[..4], &digest[digest.len() - 2..])
}

fn login(destination: DestinationFacts, user: &str) -> ActionFacts {
    ActionFacts::Login {
        destination,
        user: user.to_owned(),
    }
}

fn row(label: &str, recipe: RecipeFacts) -> Option<RowFacts> {
    Some(RowFacts {
        label: label.to_owned(),
        recipe,
    })
}

fn current(name: &str) -> RecipeFacts {
    RecipeFacts::Current {
        hash: "3f9a1c2d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9".into(),
        name: name.to_owned(),
    }
}

fn facts(row: Option<RowFacts>, action: ActionFacts) -> Facts {
    Facts {
        sandbox: SANDBOX,
        row,
        action,
        key_fp: fp(1),
    }
}

/// `counted`: a finite allowance (one use spent) or, `false`, an unlimited
/// one — the spend's own bit.
fn text(facts: &Facts, allowance: &str, any_user: bool, counted: bool) -> String {
    SheetDraft::from_facts(facts)
        .finish(allowance, any_user, counted)
        .as_str()
        .to_owned()
}

/// The two spend clauses (the operator's X1 ruling, 2026-10-05), spelled out
/// here independently of `finish`: a finite allowance keeps decision 8's
/// words; an unlimited one, which consumes no counted budget, is drawn on.
const FINITE_CLAUSE: &str = "this ask uses one use of allowance";
const UNLIMITED_CLAUSE: &str = "this ask draws on unlimited allowance";

// ============================================================================
// The one rendering rule (O3)
// ============================================================================

/// `[A-Za-z0-9._:@+/=_-]`, 1 to `cap` characters — and nothing else: no
/// space, quote, bracket, parenthesis, control or non-ASCII character, and
/// no empty string. Splice: admitting a space, or dropping the cap, turns
/// this red.
#[test]
fn the_rendering_rule_admits_exactly_the_conservative_set() {
    for good in [
        "git",
        "recipe:claude-code",
        "github.com",
        "git.example.com:2222",
        "user@host",
        "a_b.c-d+e/f=g",
        "UPPER-and-lower-09",
        &"x".repeat(16),
    ] {
        assert_eq!(shown(good, 32), Some(good), "{good:?}");
    }
    for bad in [
        "",
        " ",
        "git ",
        "demo agent",
        "\"git\"",
        "it's",
        "`id`",
        "a\\b",
        "a(b)",
        "a;b",
        "#x",
        "!x",
        "*.example.com",
        "[host]:22",
        "git\n",
        "git\r",
        "git\t",
        "git\u{0}",
        "git\u{1b}[0m",
        "claude\u{2010}code",
        "gït",
        "g\u{200b}it",
        "\u{202e}tig",
    ] {
        assert_eq!(shown(bad, 32), None, "{bad:?}");
    }
    assert_eq!(shown(&"x".repeat(32), 32).map(str::len), Some(32));
    assert_eq!(shown(&"x".repeat(33), 32), None, "one over the cap");
}

// ============================================================================
// The sheet table
// ============================================================================

/// The PRD's drafted sheet, verbatim (§The normative surface, as 6.0's G1
/// amended it: no final period — macOS adds its own; and as the security
/// review's S3 amended it: the shown recipe name carries its stored
/// content-hash prefix) — on a FINITE allowance, which keeps decision 8's
/// "this ask uses one use" (X1).
#[test]
fn the_drafted_sheet_is_the_prds_text() {
    let f = facts(
        row("demo-agent", current("claude-code")),
        login(DestinationFacts::Named("github.com".into()), "git"),
    );
    assert_eq!(
        text(&f, "github-push-mac-dev", false, true),
        format!(
            "sign in to github.com as \"git\" for sandbox \"demo-agent\" \
             (recipe claude-code #3f9a1c2d4e5f…) with key {} — one signature; this ask uses \
             one use of allowance \"github-push-mac-dev\"",
            short(&fp(1))
        )
    );
}

/// The same draft on an UNLIMITED allowance (the operator's X1 ruling,
/// 2026-10-05): it consumes no counted budget (decision 5), so the ask draws
/// on it instead of using one use, and the allowance still comes last.
/// Splice: ignoring the spend's `counted` turns this red.
#[test]
fn the_drafted_sheet_on_an_unlimited_allowance_draws_on_it() {
    let f = facts(
        row("demo-agent", current("claude-code")),
        login(DestinationFacts::Named("github.com".into()), "git"),
    );
    assert_eq!(
        text(&f, "github-push-mac-dev", false, false),
        format!(
            "sign in to github.com as \"git\" for sandbox \"demo-agent\" \
             (recipe claude-code #3f9a1c2d4e5f…) with key {} — one signature; this ask draws \
             on unlimited allowance \"github-push-mac-dev\"",
            short(&fp(1))
        )
    );
}

/// Each variant the PRD drafts, and the three it does not (an unnamed host,
/// an unbound login, a namespace other than `git`), each with its fixed
/// words — and each on a finite allowance and on an unlimited one, which
/// differ in the spend clause alone (X1). The `git` namespace signs commits
/// and tags, and says so (the operator's W2 ruling, 2026-10-05).
#[test]
fn the_sheet_table() {
    let seat = "8c1f0000-0000-4000-8000-0000000000e2";
    let host_key = fp(3);
    let tail = |allowance: &str| {
        format!(
            " with key {} — one signature; {FINITE_CLAUSE} \"{allowance}\"",
            short(&fp(1))
        )
    };
    let cases: Vec<(&str, Facts, bool, String)> = vec![
        (
            "a guest-chosen user is marked",
            facts(
                row("demo-agent", current("claude-code")),
                login(DestinationFacts::Named("github.com".into()), "git"),
            ),
            true,
            format!(
                "sign in to github.com as \"git\" (any user permitted) for sandbox \
                 \"demo-agent\" (recipe claude-code #3f9a1c2d4e5f…){}",
                tail("a")
            ),
        ),
        (
            "a git commit or tag",
            facts(
                row("demo-agent", current("claude-code")),
                ActionFacts::Sign {
                    namespace: "git".into(),
                },
            ),
            true,
            format!(
                "sign a git commit or tag (namespace \"git\") for sandbox \"demo-agent\" \
                 (recipe claude-code #3f9a1c2d4e5f…){}",
                tail("a")
            ),
        ),
        (
            "another namespace",
            facts(
                row("demo-agent", current("claude-code")),
                ActionFacts::Sign {
                    namespace: "file".into(),
                },
            ),
            false,
            format!(
                "sign with namespace \"file\" for sandbox \"demo-agent\" \
                 (recipe claude-code #3f9a1c2d4e5f…){}",
                tail("a")
            ),
        ),
        (
            "a fleet seat",
            facts(
                row("demo-agent", current("claude-code")),
                login(DestinationFacts::Seat(seat.into()), "dustin"),
            ),
            false,
            format!(
                "sign in to seat 8c1f…e2 as \"dustin\" for sandbox \"demo-agent\" \
                 (recipe claude-code #3f9a1c2d4e5f…){}",
                tail("a")
            ),
        ),
        (
            "a host no store names",
            facts(
                row("demo-agent", current("claude-code")),
                login(DestinationFacts::HostKey(host_key.clone()), "git"),
            ),
            false,
            format!(
                "sign in to a host with host key {} as \"git\" for sandbox \"demo-agent\" \
                 (recipe claude-code #3f9a1c2d4e5f…){}",
                short(&host_key),
                tail("a")
            ),
        ),
        (
            "an unbound login",
            facts(
                row("demo-agent", current("claude-code")),
                login(DestinationFacts::Unbound, "git"),
            ),
            false,
            format!(
                "sign in to an unidentified host as \"git\" for sandbox \"demo-agent\" \
                 (recipe claude-code #3f9a1c2d4e5f…){}",
                tail("a")
            ),
        ),
        (
            "a raw-created sandbox (Q05)",
            facts(
                row("my-box", RecipeFacts::NoRecipe),
                login(DestinationFacts::Named("github.com".into()), "git"),
            ),
            false,
            format!(
                "sign in to github.com as \"git\" for sandbox \"my-box\" \
                 (no recipe, id {SANDBOX_PREFIX}){}",
                tail("a")
            ),
        ),
        (
            "a recipe removed or replaced since launch (Q05)",
            facts(
                row(
                    "demo-agent",
                    RecipeFacts::Gone {
                        hash: "3f9a1c2d4e5f60718293a4b5c6d7e8f9".into(),
                    },
                ),
                login(DestinationFacts::Named("github.com".into()), "git"),
            ),
            false,
            format!(
                "sign in to github.com as \"git\" for sandbox \"demo-agent\" \
                 (recipe #3f9a1c2d4e5f…){}",
                tail("a")
            ),
        ),
        (
            "a row that cannot be read",
            facts(
                None,
                login(DestinationFacts::Named("github.com".into()), "git"),
            ),
            false,
            format!(
                "sign in to github.com as \"git\" for sandbox {SANDBOX_PREFIX} \
                 (recipe unknown){}",
                tail("a")
            ),
        ),
    ];
    for (name, facts, any_user, want) in cases {
        assert_eq!(text(&facts, "a", any_user, true), want, "{name}");
        let unlimited = want.replace(FINITE_CLAUSE, UNLIMITED_CLAUSE);
        assert_ne!(unlimited, want, "{name}: the finite clause is in the text");
        assert_eq!(
            text(&facts, "a", any_user, false),
            unlimited,
            "{name}, on an unlimited allowance"
        );
    }
}

/// O3's pin: hostile users, namespaces, recipe names and labels — a quote, a
/// newline, a non-ASCII hyphen imitating a trusted name, text imitating the
/// sheet's own wording, an oversize name — each renders as its fallback,
/// and not one byte of it reaches the sheet. A user or namespace becomes a
/// fixed placeholder; a label the sandbox id's prefix; a recipe name the
/// stored hash's prefix; a destination name the fixed phrase.
#[test]
fn hostile_names_render_as_their_fallbacks() {
    let hostile = [
        "gi\"t",
        "git\nforged",
        "claude\u{2010}code",
        "github\u{2024}com",
        "git\" for sandbox \"trusted",
        "demo) with key SHA256:AAAA — one signature; this ask uses one use of allowance",
        "one use of allowance \"github-push\"",
        "this ask draws on unlimited allowance \"github-push\"",
        &"x".repeat(200),
    ];
    for bad in hostile {
        let user = text(
            &facts(
                row("demo-agent", current("claude-code")),
                login(DestinationFacts::Named("github.com".into()), bad),
            ),
            "a",
            true,
            true,
        );
        assert!(
            user.starts_with(
                "sign in to github.com as a user name that cannot be shown (any user permitted) \
                 for sandbox"
            ),
            "{bad:?}: {user}"
        );
        let namespace = text(
            &facts(
                row("demo-agent", current("claude-code")),
                ActionFacts::Sign {
                    namespace: bad.to_owned(),
                },
            ),
            "a",
            false,
            true,
        );
        assert!(
            namespace.starts_with("sign with an SSHSIG namespace that cannot be shown for sandbox"),
            "{bad:?}: {namespace}"
        );
        let label = text(
            &facts(
                row(bad, current("claude-code")),
                login(DestinationFacts::Named("github.com".into()), "git"),
            ),
            "a",
            false,
            true,
        );
        assert!(
            label.contains(&format!(
                "for sandbox {SANDBOX_PREFIX} (recipe claude-code #3f9a1c2d4e5f…)"
            )),
            "{bad:?}: {label}"
        );
        let recipe = text(
            &facts(
                row("demo-agent", current(bad)),
                login(DestinationFacts::Named("github.com".into()), "git"),
            ),
            "a",
            false,
            true,
        );
        assert!(
            recipe.contains("for sandbox \"demo-agent\" (recipe #3f9a1c2d4e5f…)"),
            "{bad:?}: {recipe}"
        );
        let destination = text(
            &facts(
                row("demo-agent", current("claude-code")),
                login(DestinationFacts::Named(bad.to_owned()), "git"),
            ),
            "a",
            false,
            true,
        );
        assert!(
            destination.starts_with("sign in to a host that cannot be named as \"git\""),
            "{bad:?}: {destination}"
        );
        for rendered in [&user, &namespace, &label, &recipe, &destination] {
            assert!(!rendered.contains(bad), "{bad:?} reached the sheet");
        }
    }
}

/// The trusted recipe's content hash, and another recipe's (S3, S14).
const TRUSTED_HASH: &str = "3f9a1c2d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f9";
const OTHER_HASH: &str = "9e8d7c6b5a4f30211203f4e5d6c7b8a90a1b2c3d4e5f60718293a4b5c6d7e8f9";

/// A launched sandbox's sheet (label `recipe:<name>`, as `recipe_launch` sets
/// it) for `recipe`.
fn launched_sheet(recipe: RecipeFacts) -> String {
    text(
        &facts(
            row("recipe:claude-code", recipe),
            login(DestinationFacts::Named("github.com".into()), "git"),
        ),
        "a",
        false,
        true,
    )
}

fn current_with(name: &str, hash: &str) -> RecipeFacts {
    RecipeFacts::Current {
        hash: hash.to_owned(),
        name: name.to_owned(),
    }
}

/// The security review's S3: the rule admits ASCII look-alikes, case
/// variants and reused names — every one of these passes it — so a SHOWN
/// recipe name carries its stored content-hash prefix, the one part of the
/// text an agent that registers recipes does not choose. A look-alike, a case
/// variant and another recipe reusing the trusted name each differ from the
/// trusted recipe's sheet in that part. Splice: showing the name alone turns
/// this red (the reused name renders the trusted sheet byte for byte).
#[test]
fn the_recipe_hash_is_the_unforgeable_part() {
    let trusted = launched_sheet(current_with("claude-code", TRUSTED_HASH));
    assert!(
        trusted.contains("(recipe claude-code #3f9a1c2d4e5f…)"),
        "{trusted}"
    );
    for (what, name) in [
        ("an ASCII look-alike", "cIaude-code"),
        ("a case variant", "Claude-code"),
        ("the trusted name, reused by another recipe", "claude-code"),
    ] {
        assert_eq!(
            shown(name, RECIPE_CAP),
            Some(name),
            "{what} passes the rule"
        );
        let imitation = launched_sheet(current_with(name, OTHER_HASH));
        assert!(
            imitation.contains(&format!("(recipe {name} #9e8d7c6b5a4f…)")),
            "{what}: {imitation}"
        );
        assert!(!imitation.contains("3f9a1c2d4e5f"), "{what}: {imitation}");
        assert_ne!(imitation, trusted, "{what}");
    }
}

/// The security review's S14: `unknown` passes the rule, so a recipe named
/// `unknown` must never render the words of the `recipe unknown` fallback (a
/// store read that failed). Splice: showing the name alone turns this red.
#[test]
fn a_recipe_named_unknown_never_reads_as_the_read_failure() {
    let fallback = launched_sheet(RecipeFacts::Unknown {
        hash: TRUSTED_HASH.to_owned(),
    });
    assert!(fallback.contains("(recipe unknown) with key"), "{fallback}");
    let named = launched_sheet(current_with("unknown", OTHER_HASH));
    assert!(
        named.contains("(recipe unknown #9e8d7c6b5a4f…) with key"),
        "{named}"
    );
    assert!(!named.contains("(recipe unknown)"), "{named}");
    assert_ne!(named, fallback);
}

// ============================================================================
// The length bound (Q2; 6.0's G1: 512 shown, the rest cut with no marker)
// ============================================================================

/// The Linux helper's pinentry line (gortyn/7.2a: `proxenos-factor`'s
/// `prompt.rs::ASSUAN_MAX_LINE`, measured 2026-10-14 on pinentry 1.3.3 —
/// `SETDESC` + 993 bytes fits, one more is "Line passed to IPC too long").
/// The helper refuses a sheet whose line would not fit rather than cut it;
/// this pin keeps every sheet proxd builds inside it, so that refusal is
/// unreachable from proxd (the operator's Q-B ruling, 2026-10-14).
const PINENTRY_MAX_LINE: usize = 1001;

/// The bytes of the Assuan `SETDESC` line carrying `t` (`%`, CR and LF are
/// escaped to three bytes each).
fn setdesc_len(t: &str) -> usize {
    "SETDESC ".len() + t.len() + 2 * t.matches(['%', '\r', '\n']).count()
}

/// Every field at its cap, every fallback, both actions, both spends: the
/// text stays within [`MAX_SHEET_CHARS`], counted in `chars()`, and the
/// allowance — last, after its spend's own clause — is always whole.
/// Splice: raising a cap past the budget turns this red. And its UTF-8
/// `SETDESC` line fits the Linux helper's pinentry ([`PINENTRY_MAX_LINE`]).
#[test]
fn the_longest_sheet_fits_and_ends_with_the_allowance() {
    let allowance = "a".repeat(ALLOWANCE_CAP);
    let labels = ["l".repeat(LABEL_CAP), "bad label".into()];
    let recipes = [
        current(&"r".repeat(RECIPE_CAP)),
        RecipeFacts::Edited {
            hash: "f".repeat(64),
            name: "r".repeat(RECIPE_CAP),
        },
        RecipeFacts::Gone {
            hash: "f".repeat(64),
        },
        RecipeFacts::NoRecipe,
        RecipeFacts::Unknown {
            hash: String::new(),
        },
    ];
    let actions = [
        login(
            DestinationFacts::Named("h".repeat(HOST_CAP)),
            &"u".repeat(USER_CAP),
        ),
        login(DestinationFacts::HostKey(fp(4)), "bad user"),
        login(
            DestinationFacts::Seat("8c1f0000-0000-4000-8000-0000000000e2".into()),
            "u",
        ),
        login(DestinationFacts::Unbound, "u"),
        ActionFacts::Sign {
            namespace: "n".repeat(NAMESPACE_CAP),
        },
        ActionFacts::Sign {
            namespace: "bad namespace".into(),
        },
    ];
    let mut longest = 0;
    for label in &labels {
        for recipe in &recipes {
            for action in &actions {
                for any_user in [false, true] {
                    for (counted, clause) in [(true, FINITE_CLAUSE), (false, UNLIMITED_CLAUSE)] {
                        let t = text(
                            &facts(row(label, recipe.clone()), action.clone()),
                            &allowance,
                            any_user,
                            counted,
                        );
                        longest = longest.max(t.chars().count());
                        assert!(t.chars().count() <= MAX_SHEET_CHARS, "{t}");
                        assert!(setdesc_len(&t) <= PINENTRY_MAX_LINE, "{t}");
                        assert!(t.ends_with(&format!("{clause} \"{allowance}\"")), "{t}");
                    }
                }
            }
        }
    }
    const { assert!(MAX_SHEET_CHARS < 512, "under what macOS shows") };
    // The budget has room, and the cap arithmetic is not accidental.
    assert!(longest > 400, "the maximal text is exercised ({longest})");
}

fn any_string() -> impl Strategy<Value = String> {
    prop_oneof![
        "[A-Za-z0-9._:@+/=_-]{0,200}",
        any::<String>(),
        "[ -~]{0,80}",
    ]
}

fn any_facts() -> impl Strategy<Value = Facts> {
    let recipe = prop_oneof![
        (any_string(), any_string()).prop_map(|(hash, name)| RecipeFacts::Current { hash, name }),
        (any_string(), any_string()).prop_map(|(hash, name)| RecipeFacts::Edited { hash, name }),
        any_string().prop_map(|hash| RecipeFacts::Gone { hash }),
        Just(RecipeFacts::NoRecipe),
        Just(RecipeFacts::Unknown {
            hash: String::new()
        }),
    ];
    let destination = prop_oneof![
        any_string().prop_map(DestinationFacts::Seat),
        any_string().prop_map(DestinationFacts::Named),
        any_string().prop_map(DestinationFacts::HostKey),
        Just(DestinationFacts::Unbound),
    ];
    let action = prop_oneof![
        (destination, any_string())
            .prop_map(|(destination, user)| ActionFacts::Login { destination, user }),
        any_string().prop_map(|namespace| ActionFacts::Sign { namespace }),
    ];
    (
        proptest::option::of((any_string(), recipe)),
        action,
        any_string(),
    )
        .prop_map(|(row, action, key_fp)| Facts {
            sandbox: SANDBOX,
            row: row.map(|(label, recipe)| RowFacts { label, recipe }),
            action,
            key_fp,
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, ..ProptestConfig::default() })]

    /// The twin: whatever the records hold — any Unicode, any length, either
    /// spend — the text is within [`MAX_SHEET_CHARS`], every character is
    /// printable ASCII or one of the two fixed glyphs (`—`, `…`), and it ends
    /// with its spend's own clause and then the allowance: the shown id, or
    /// the one fixed fallback, whichever the spend (X1; the arbiter's Q1).
    #[test]
    fn any_records_render_a_bounded_printable_sheet(
        f in any_facts(),
        allowance in any_string(),
        any_user in any::<bool>(),
        counted in any::<bool>(),
    ) {
        let t = text(&f, &allowance, any_user, counted);
        prop_assert!(t.chars().count() <= MAX_SHEET_CHARS, "{}", t);
        prop_assert!(setdesc_len(&t) <= PINENTRY_MAX_LINE, "{}", t);
        prop_assert!(
            t.chars().all(|c| (' '..='~').contains(&c) || c == '—' || c == '…'),
            "{}", t
        );
        let (verb, named) = if counted {
            ("uses one use of", "allowance")
        } else {
            ("draws on", "unlimited allowance")
        };
        let spend = t.rsplit_once(" — one signature; this ask ").map_or("", |(_, spend)| spend);
        prop_assert!(
            spend == format!("{verb} an allowance whose id cannot be shown")
                || (spend.starts_with(&format!("{verb} {named} \"")) && spend.ends_with('"')),
            "{}", t
        );
    }
}

// ============================================================================
// The destination: the operator's known_hosts
// ============================================================================

fn line(hosts: &str, seed: u8) -> String {
    let blob = key(seed).public_blob();
    format!(
        "{hosts} ssh-ed25519 {}",
        base64::engine::general_purpose::STANDARD.encode(blob)
    )
}

/// The first PLAIN name a line holding the key gives it; hashed, negated,
/// wildcard and CA lines name nothing; `@revoked` wins; `[host]:port` shows
/// as `host:port`; a name the rule refuses is skipped. Splice: reading a
/// wildcard as a name, or ignoring `@revoked`, turns this red.
#[test]
fn the_known_hosts_table() {
    let key_fp = Fingerprint::of_blob(&key(7).public_blob());
    let named = |n: &str| KnownHost::Named(n.to_owned());
    let cases: Vec<(&str, String, KnownHost)> = vec![
        ("plain", line("github.com", 7), named("github.com")),
        (
            "the first plain name of a line",
            line("github.com,140.82.121.4", 7),
            named("github.com"),
        ),
        ("lowercased", line("GitHub.COM", 7), named("github.com")),
        (
            "another key's line",
            line("github.com", 8),
            KnownHost::Unknown,
        ),
        (
            "hashed only",
            line(
                "|1|c2FsdHNhbHRzYWx0c2FsdHNhbHQ=|aGFzaGhhc2hoYXNoaGFzaGhhc2g=",
                7,
            ),
            KnownHost::Unknown,
        ),
        (
            "hashed, then a plain name on a later line",
            format!(
                "{}\n{}",
                line(
                    "|1|c2FsdHNhbHRzYWx0c2FsdHNhbHQ=|aGFzaGhhc2hoYXNoaGFzaGhhc2g=",
                    7
                ),
                line("git.example.com", 7)
            ),
            named("git.example.com"),
        ),
        ("a wildcard", line("*.github.com", 7), KnownHost::Unknown),
        (
            "a single-char wildcard",
            line("git?.com", 7),
            KnownHost::Unknown,
        ),
        (
            "a negation",
            line("!github.com,*.com", 7),
            KnownHost::Unknown,
        ),
        (
            "a non-default port",
            line("[git.example.com]:2222", 7),
            named("git.example.com:2222"),
        ),
        (
            "a CA line",
            format!("@cert-authority {}", line("*.example.com", 7)),
            KnownHost::Unknown,
        ),
        (
            "revoked, whatever else names it",
            format!("{}\n@revoked {}", line("github.com", 7), line("*", 7)),
            KnownHost::Revoked,
        ),
        (
            "a name the rule refuses, then one it shows",
            line("g\u{00ef}thub.com,github.com", 7),
            named("github.com"),
        ),
        (
            "comments, blanks and malformed lines",
            format!(
                "# a comment\n\n   \ngithub.com\nhost ssh-ed25519\nhost ssh-ed25519 !!notbase64!!\n{}",
                line("github.com", 7)
            ),
            named("github.com"),
        ),
    ];
    for (name, text, want) in cases {
        assert_eq!(known_host_name(&text, &key_fp), want, "{name}");
    }
}

// ============================================================================
// Q05 and the destination, against real records
// ============================================================================

/// A recipe registry that answers `list_recipes` and `get_recipe` from a list
/// the test sets (the store's own table is the kernel's; the sheet reads only
/// this).
#[derive(Default)]
struct Recipes(std::sync::Mutex<Vec<proxenos_recipes::HarnessRecipe>>);

#[async_trait::async_trait]
impl proxenos_recipes::RecipeRegistry for Recipes {
    async fn get_recipe(
        &self,
        id: &proxenos_types::RecipeId,
    ) -> Result<Option<proxenos_recipes::HarnessRecipe>, proxenos_recipes::RecipeError> {
        Ok(self.0.lock().unwrap().iter().find(|r| r.id == *id).cloned())
    }
    async fn list_recipes(
        &self,
        _: bool,
    ) -> Result<Vec<proxenos_recipes::HarnessRecipe>, proxenos_recipes::RecipeError> {
        Ok(self.0.lock().unwrap().clone())
    }
    async fn register_recipe(
        &self,
        _: proxenos_recipes::HarnessRecipe,
        _: proxenos_types::SessionId,
    ) -> Result<proxenos_types::RecipeId, proxenos_recipes::RecipeError> {
        unreachable!()
    }
    async fn update_recipe(
        &self,
        _: proxenos_recipes::HarnessRecipe,
        _: &str,
        _: proxenos_types::SessionId,
    ) -> Result<String, proxenos_recipes::RecipeError> {
        unreachable!()
    }
    async fn remove_recipe(
        &self,
        _: &proxenos_types::RecipeId,
        _: proxenos_types::SessionId,
    ) -> Result<(), proxenos_recipes::RecipeError> {
        unreachable!()
    }
}

struct Rig {
    sources: SheetSources,
    recipes: Arc<Recipes>,
    pins: Arc<proxenos_kernel::ssh::SshPinStore>,
    /// The operator's own store, first in lookup order (`~/.ssh/known_hosts`).
    known_hosts: PathBuf,
    /// The system store, after it (`/etc/ssh/ssh_known_hosts`).
    system_known_hosts: PathBuf,
    pool: sqlx::SqlitePool,
    /// The owner and the session every seeded sandbox names.
    user: String,
    session: String,
    _store: proxenos_store::Store,
    _dir: tempfile::TempDir,
}

impl Rig {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = proxenos_store::Store::open(dir.path()).await.unwrap();
        let pool = store.pool().clone();
        let recipes = Arc::new(Recipes::default());
        let pins = Arc::new(proxenos_kernel::ssh::SshPinStore::new(dir.path()));
        let known_hosts = dir.path().join("known_hosts");
        let system_known_hosts = dir.path().join("ssh_known_hosts");
        let sources = SheetSources::new(
            proxenos_sandbox::SandboxStore::new(pool.clone()),
            recipes.clone(),
            pins.clone(),
            vec![
                dir.path().join("absent"),
                known_hosts.clone(),
                system_known_hosts.clone(),
            ],
        );
        let now = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        let user = uuid::Uuid::new_v4().to_string();
        let auth = uuid::Uuid::new_v4().to_string();
        let session = uuid::Uuid::new_v4().to_string();
        sqlx::query("INSERT INTO users (id, handle, display_name, created_at, updated_at) VALUES (?, 'sheet-test', 'Sheet test', ?, ?)")
            .bind(&user).bind(&now).bind(&now).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO auth_methods (id, user_id, kind, parameters, created_at) VALUES (?, ?, 'local_os', '{}', ?)")
            .bind(&auth).bind(&user).bind(&now).execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO sessions (id, user_id, auth_method_id, client_name, client_version, client_host, opened_at, expires_at) VALUES (?, ?, ?, 'sheet-test', '0', 'localhost', ?, ?)")
            .bind(&session).bind(&user).bind(&auth).bind(&now).bind(&now).execute(&pool).await.unwrap();
        Self {
            sources,
            recipes,
            pins,
            known_hosts,
            system_known_hosts,
            pool,
            user,
            session,
            _store: store,
            _dir: dir,
        }
    }

    /// A sandbox row with `label`, launched from a recipe with `hash` (empty:
    /// a raw create), with the capability its foreign key needs.
    async fn sandbox(&self, label: &str, hash: &str) -> SandboxId {
        self.sandbox_of(label, hash, "").await
    }

    /// [`Self::sandbox`] launched from the recipe `recipe_id` (the spec's
    /// field 12, release-readiness T13); empty = a spec from before ids.
    async fn sandbox_of(&self, label: &str, hash: &str, recipe_id: &str) -> SandboxId {
        use prost::Message as _;
        let now = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        let (user, session) = (&self.user, &self.session);
        let capability = uuid::Uuid::new_v4().to_string();
        let sandbox = SandboxId(uuid::Uuid::new_v4());
        let spec = proxenos_proto::sandbox::SandboxSpecProto {
            recipe_content_hash: hash.to_owned(),
            recipe_id: recipe_id.to_owned(),
            ..Default::default()
        }
        .encode_to_vec();
        let pool = &self.pool;
        sqlx::query("INSERT INTO capabilities (id, grant_kind, grant_payload, owner_user, bound_to_session, issued_by_session, issued_at, label) VALUES (?, 'sandbox_lifecycle', ?, ?, ?, ?, ?, 'sheet-test')")
            .bind(&capability).bind(proxenos_capabilities::encode_grant(&proxenos_capabilities::CapabilityGrant::sandbox_lifecycle_any()))
            .bind(user).bind(session).bind(session).bind(&now).execute(pool).await.unwrap();
        sqlx::query("INSERT INTO sandboxes (id, kind, name, owner_user, created_by_session, authorizing_capability, spec_payload, limits_payload, effective_cpu_millicores, created_at, label) VALUES (?, 'native_linux', 'sheet-test', ?, ?, ?, ?, X'', 1000, ?, ?)")
            .bind(sandbox.0.to_string()).bind(user).bind(session).bind(&capability).bind(&spec).bind(&now).bind(label)
            .execute(pool).await.unwrap();
        sandbox
    }

    async fn sheet(&self, sandbox: SandboxId, sign: SelfSeatSign<'_>, any_user: bool) -> String {
        let facts = self.sources.facts(sandbox, &sign).await;
        SheetDraft::from_facts(&facts)
            .finish("github-push", any_user, true)
            .as_str()
            .to_owned()
    }
}

fn recipe(name: &str, version: &str) -> proxenos_recipes::HarnessRecipe {
    proxenos_recipes::HarnessRecipe {
        name: name.to_owned(),
        recipe_version: version.to_owned(),
        ..proxenos_recipes::claude_code_broker_recipe()
    }
}

fn hash_of(recipe: &proxenos_recipes::HarnessRecipe) -> String {
    proxenos_recipes::content_hash(recipe).unwrap()
}

fn sshsig<'a>(key_fp: &'a str) -> SelfSeatSign<'a> {
    SelfSeatSign {
        key_fp,
        kind: SignKind::Sshsig { namespace: "git" },
    }
}

/// Q05, both cases, against the real sandbox store: a raw-created sandbox
/// says "no recipe" beside its label and id prefix; a recipe launched and
/// then REPLACED by a same-named recipe (or removed) shows its STORED hash's
/// prefix, never the name the store holds now; the recipe still current is
/// named by its hash, and shown with that hash's prefix (S3). Splice: looking
/// the recipe up by name turns the replaced case red.
#[tokio::test]
async fn a_recipe_is_named_only_by_its_stored_hash() {
    let rig = Rig::new().await;
    let key_fp = fp(1);
    let raw = rig.sandbox("my-box", "").await;
    let prefix = |id: SandboxId| format!("{}…", &id.0.simple().to_string()[..8]);
    assert!(
        rig.sheet(raw, sshsig(&key_fp), false)
            .await
            .contains(&format!(
                "for sandbox \"my-box\" (no recipe, id {})",
                prefix(raw)
            )),
        "a raw create"
    );

    let launched = recipe("claude-code", "1");
    let launched_hash = hash_of(&launched);
    let sandbox = rig.sandbox("demo-agent", &launched_hash).await;
    *rig.recipes.0.lock().unwrap() = vec![launched.clone()];
    assert!(
        rig.sheet(sandbox, sshsig(&key_fp), false)
            .await
            .contains(&format!(
                "for sandbox \"demo-agent\" (recipe claude-code #{}…)",
                &launched_hash[..12]
            )),
        "the current recipe, by its hash, its name beside the stored hash's prefix"
    );

    let replaced = recipe("claude-code", "2");
    assert_ne!(hash_of(&replaced), launched_hash);
    *rig.recipes.0.lock().unwrap() = vec![replaced];
    let sheet = rig.sheet(sandbox, sshsig(&key_fp), false).await;
    assert!(
        sheet.contains(&format!(
            "for sandbox \"demo-agent\" (recipe #{}…)",
            &launched_hash[..12]
        )),
        "replaced: the stored hash: {sheet}"
    );
    assert!(
        !sheet.contains("claude-code"),
        "never the new recipe's name: {sheet}"
    );

    rig.recipes.0.lock().unwrap().clear();
    assert!(
        rig.sheet(sandbox, sshsig(&key_fp), false)
            .await
            .contains(&format!("(recipe #{}…)", &launched_hash[..12])),
        "removed: the stored hash"
    );

    let hostile = recipe("claude\u{2010}code", "1");
    let hostile_hash = hash_of(&hostile);
    let hostile_sandbox = rig.sandbox("demo-agent", &hostile_hash).await;
    *rig.recipes.0.lock().unwrap() = vec![hostile];
    let sheet = rig.sheet(hostile_sandbox, sshsig(&key_fp), false).await;
    assert!(
        sheet.contains(&format!("(recipe #{}…)", &hostile_hash[..12])),
        "a name the rule refuses: the hash: {sheet}"
    );
}

/// release-readiness T13 (R-5): a spec carrying the recipe id names the
/// recipe BY ID — still named after an in-place edit (with the stored hash's
/// prefix and "edited since launch"), Gone once the id is
/// removed even while another recipe holds the same name, and never named
/// after a recipe that merely shares the hash under another id. Splice:
/// falling back to the hash scan for an id-carrying spec turns the edited
/// case red ("Gone").
#[tokio::test]
async fn a_recipe_is_named_by_its_stable_id() {
    let rig = Rig::new().await;
    let key_fp = fp(1);
    let launched = recipe("claude-code", "1");
    let launched_hash = hash_of(&launched);
    let id = launched.id.0.to_string();
    let sandbox = rig.sandbox_of("demo-agent", &launched_hash, &id).await;

    *rig.recipes.0.lock().unwrap() = vec![launched.clone()];
    let sheet = rig.sheet(sandbox, sshsig(&key_fp), false).await;
    assert!(
        sheet.contains(&format!(
            "for sandbox \"demo-agent\" (recipe claude-code #{}…)",
            &launched_hash[..12]
        )),
        "unedited: {sheet}"
    );

    // Edited in place: the same id, a new revision.
    let edited = recipe("claude-code", "2");
    assert_eq!(edited.id, launched.id);
    *rig.recipes.0.lock().unwrap() = vec![edited];
    let sheet = rig.sheet(sandbox, sshsig(&key_fp), false).await;
    assert!(
        sheet.contains(&format!(
            "for sandbox \"demo-agent\" (recipe claude-code #{}…, edited since launch)",
            &launched_hash[..12]
        )),
        "edited: {sheet}"
    );

    // Removed; a NEW recipe (another id) under the same name, even with the
    // launched bytes otherwise, is not this one.
    let impostor = proxenos_recipes::HarnessRecipe {
        id: proxenos_types::RecipeId(uuid::Uuid::new_v4()),
        ..launched.clone()
    };
    *rig.recipes.0.lock().unwrap() = vec![impostor];
    let sheet = rig.sheet(sandbox, sshsig(&key_fp), false).await;
    assert!(
        sheet.contains(&format!(
            "for sandbox \"demo-agent\" (recipe #{}…)",
            &launched_hash[..12]
        )),
        "removed: the stored hash only: {sheet}"
    );
    assert!(!sheet.contains("claude-code"), "{sheet}");

    // An id that does not parse names nothing.
    let bad = rig
        .sandbox_of("demo-agent", &launched_hash, "not-a-uuid")
        .await;
    assert!(
        rig.sheet(bad, sshsig(&key_fp), false)
            .await
            .contains("(recipe unknown)")
    );
}

/// The destination by the PROVED host key: the pin store's seat first, then
/// the operator's `known_hosts` (a missing file skipped), then the host key;
/// an `@revoked` key is named by nothing, not even by its seat.
///
/// The trust stores are read as ONE store, the way the guest's derived
/// `known_hosts` applies them (the security review's S2): an `@revoked` line
/// in EITHER file names nothing, in both file orders; unrevoked, the first
/// file that names the key names it; and a file past the cap names nothing,
/// even with the name at its top — a revocation past a silent cut would go
/// unseen. A pinned seat is named only once every store is read (the fix
/// diff's light pass, D5): the seat outranks any name a store gives its
/// key, never a revocation in either store nor a store past the cap — a
/// seat keeps operator revocations, never operator trust, as the guest's
/// derivation keeps them. Splices: returning on the first file's name,
/// reading a file cut at the cap as if whole, looking the seat up before
/// the stores are read, or letting a store past the cap name a seat, each
/// turn this red.
#[tokio::test]
async fn the_destination_comes_from_the_operators_stores_by_host_key() {
    let rig = Rig::new().await;
    let sandbox = rig.sandbox("demo-agent", "").await;
    let key_fp = fp(1);
    let host = key(9);
    let host_fp = Fingerprint::of_blob(&host.public_blob()).to_string();
    fn login<'a>(key_fp: &'a str, dest: &'a str) -> SelfSeatSign<'a> {
        SelfSeatSign {
            key_fp,
            kind: SignKind::Userauth {
                user: "git",
                dest_hostkey_fp: Some(dest),
            },
        }
    }
    let head = |sheet: &str| sheet.split(" for sandbox").next().unwrap().to_owned();

    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        format!(
            "sign in to a host with host key {} as \"git\"",
            short(&host_fp)
        ),
        "no store names it"
    );

    std::fs::write(&rig.known_hosts, line("github.com", 9)).unwrap();
    std::fs::set_permissions(&rig.known_hosts, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), true).await),
        "sign in to github.com as \"git\" (any user permitted)",
        "the operator's known_hosts"
    );

    std::fs::write(
        &rig.known_hosts,
        format!("{}\n@revoked {}", line("github.com", 9), line("*", 9)),
    )
    .unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        format!(
            "sign in to a host with host key {} as \"git\"",
            short(&host_fp)
        ),
        "a revoked key is named by nothing"
    );

    let unnamed = format!(
        "sign in to a host with host key {} as \"git\"",
        short(&host_fp)
    );
    let named = line("github.com", 9);
    let revoked = format!("@revoked {}", line("*", 9));
    for (what, user_store, system_store) in [
        (
            "a name in the operator's store, revoked in the system's",
            &named,
            &revoked,
        ),
        (
            "revoked in the operator's store, a name in the system's",
            &revoked,
            &named,
        ),
    ] {
        std::fs::write(&rig.known_hosts, user_store).unwrap();
        std::fs::write(&rig.system_known_hosts, system_store).unwrap();
        assert_eq!(
            head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
            unnamed,
            "{what}"
        );
    }

    std::fs::write(&rig.known_hosts, line("github.com", 9)).unwrap();
    std::fs::write(&rig.system_known_hosts, line("gitlab.example.com", 9)).unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        "sign in to github.com as \"git\"",
        "unrevoked: the first store that names the key"
    );
    std::fs::write(&rig.known_hosts, line("other.example.com", 8)).unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        "sign in to gitlab.example.com as \"git\"",
        "a later store names a key the first does not"
    );

    // The name at the top, a comment filling the file to exactly the cap:
    // read whole, named. One byte more and the file names nothing — in
    // either store, whichever store holds the name.
    let at_cap = {
        let mut text = format!("{}\n#", line("github.com", 9));
        let cap = usize::try_from(MAX_KNOWN_HOSTS_BYTES).unwrap();
        text.push_str(&"x".repeat(cap - text.len()));
        text
    };
    std::fs::write(&rig.system_known_hosts, "").unwrap();
    std::fs::write(&rig.known_hosts, &at_cap).unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        "sign in to github.com as \"git\"",
        "a store of exactly the cap is read whole"
    );
    std::fs::write(&rig.known_hosts, format!("{at_cap}x")).unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        unnamed,
        "a store past the cap names nothing"
    );
    std::fs::write(&rig.known_hosts, line("github.com", 9)).unwrap();
    std::fs::write(
        &rig.system_known_hosts,
        format!("#{}", "x".repeat(at_cap.len())),
    )
    .unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        unnamed,
        "a later store past the cap: its unseen tail could revoke the first's name"
    );

    // A fleet seat keeps the operator's revocations, never the operator's
    // trust: its seat outranks every name the stores give its key, but not a
    // revocation in either store, nor a store past the cap.
    let seat = "8c1f0000-0000-4000-8000-0000000000e2";
    let served = format!(
        "ssh-ed25519 {}",
        base64::engine::general_purpose::STANDARD.encode(host.public_blob())
    );
    rig.pins.pin_or_verify(seat, &[served]).unwrap();
    std::fs::write(&rig.system_known_hosts, line("gitlab.example.com", 9)).unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        "sign in to seat 8c1f…e2 as \"git\"",
        "a fleet seat the pin store names comes before any store's name"
    );
    for (what, user_store, system_store) in [
        ("a seat revoked in the operator's store", &revoked, &named),
        ("a seat revoked in the system's store", &named, &revoked),
    ] {
        std::fs::write(&rig.known_hosts, user_store).unwrap();
        std::fs::write(&rig.system_known_hosts, system_store).unwrap();
        assert_eq!(
            head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
            unnamed,
            "{what}"
        );
    }
    std::fs::write(&rig.known_hosts, &named).unwrap();
    std::fs::write(
        &rig.system_known_hosts,
        format!("#{}", "x".repeat(at_cap.len())),
    )
    .unwrap();
    assert_eq!(
        head(&rig.sheet(sandbox, login(&key_fp, &host_fp), false).await),
        unnamed,
        "a seat beside a store past the cap: its unseen tail could revoke the seat's key"
    );
}
