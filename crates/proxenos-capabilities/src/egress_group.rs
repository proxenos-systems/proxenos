// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Named egress groups (release-readiness F3, `future/0093`): a closed,
//! compiled-in set of curated destinations — "what a Python toolchain needs",
//! "what GitHub's API needs" — that a person can recognize and a recipe's
//! allow-list can be read against.
//!
//! A group is VOCABULARY, never authority. Nothing here is consulted when a
//! connection is admitted: the egress proxy still reads only the sandbox's
//! [`NetworkPolicy`], whose rows are plain destinations. A group never rides
//! a recipe row or the wire, so a release that changes a group's hosts can
//! never widen a stored recipe. Selecting groups is opt-in (operator ruling,
//! 2026-10-12): the recipe editor adds a group's hosts as plain rows, and
//! reads an allow-list in group terms through [`group_presence`].
//!
//! Every host is exact, HTTPS on 443 — never a `*.` glob, which would admit
//! every name under it, `ssh.github.com:443` included (`future/0148`). Each
//! host belongs to exactly one group, so "the group a host belongs to" is a
//! function — [`EgressGroup::for_target`], the lookup that keys
//! `future/0214`'s egress refusal notice files, alongside `unlisted`, because a
//! sandbox-chosen hostname must never reach that file.
//! The host lists started from nono's curation (Apache-2.0, `NOTICE`) and
//! are measured: a smoke test installs each group's toolchain through egress
//! limited to that group.

use crate::policy::{AllowedDestination, DnsHostPattern, NetworkPolicy, Protocol};

/// A named, curated set of HTTPS:443 destinations. Closed: a group name
/// comes only from this enum, never from a sandbox, an operator string or
/// the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EgressGroup {
    /// The npm registry and Yarn's registries (npm, pnpm, Yarn, Bun).
    Node,
    /// git over HTTPS to github.com.
    Github,
    /// GitHub's REST API.
    GithubApi,
    /// GitHub archive, raw-file and release downloads.
    GithubDownloads,
    /// PyPI and uv's installer and managed Pythons.
    Python,
    /// rustup, the Rust toolchains and crates.io's index and downloads.
    Rust,
    /// The Go toolchain download, the module proxy and the checksum database.
    Go,
}

impl EgressGroup {
    /// Every group, in display order.
    pub const ALL: [EgressGroup; 7] = [
        EgressGroup::Node,
        EgressGroup::Github,
        EgressGroup::GithubApi,
        EgressGroup::GithubDownloads,
        EgressGroup::Python,
        EgressGroup::Rust,
        EgressGroup::Go,
    ];

    /// The group's id — the ONE mapping for any wire, file or display key.
    /// Append-only: a new group adds a string, never renames one, because
    /// `/run/proxenos/egress-refusal` exposes the ids to every sandbox
    /// (`future/0214`). Never `{:?}` a group into a log line or a wire field.
    pub const fn as_str(self) -> &'static str {
        match self {
            EgressGroup::Node => "node",
            EgressGroup::Github => "github",
            EgressGroup::GithubApi => "github_api",
            EgressGroup::GithubDownloads => "github_downloads",
            EgressGroup::Python => "python",
            EgressGroup::Rust => "rust",
            EgressGroup::Go => "go",
        }
    }

    /// The group a CONNECT target belongs to: `Some` iff `port` is 443 and
    /// `host` IS one of a group's hosts under the policy matcher's own
    /// normalization ([`DnsHostPattern::matches`]: lowercase, one trailing dot
    /// dropped, the host grammar) — never a name under, beside or near one.
    ///
    /// Port-qualified because a group is HTTPS on 443: `github.com:22` is not
    /// the `github` group, and adding that group would not admit it. `None`
    /// is the `unlisted` key of the egress refusal notice (`future/0214`),
    /// which carries this group's [`Self::as_str`] and never the host.
    pub fn for_target(host: &str, port: u16) -> Option<EgressGroup> {
        if port != 443 {
            return None;
        }
        // Normalized once (the same lowercase, trailing dot and host grammar
        // `DnsHostPattern::matches` applies); a glob or a malformed host is no
        // group's.
        let Ok(DnsHostPattern::Exact(host)) = DnsHostPattern::parse(host) else {
            return None;
        };
        EgressGroup::ALL
            .into_iter()
            .find(|group| group.hosts().contains(&host.as_str()))
    }

    /// The name a developer recognizes, with the tools it serves.
    pub fn label(self) -> &'static str {
        match self {
            EgressGroup::Node => "Node.js (npm, pnpm, Yarn, Bun)",
            EgressGroup::Github => "GitHub (git over HTTPS)",
            EgressGroup::GithubApi => "GitHub API",
            EgressGroup::GithubDownloads => "GitHub downloads and releases",
            EgressGroup::Python => "Python (pip, uv)",
            EgressGroup::Rust => "Rust (cargo, rustup)",
            EgressGroup::Go => "Go (modules)",
        }
    }

    /// What the group's hosts are for, and what reaching them exposes — shown
    /// beside the hosts so a person can judge the group before opting in.
    pub fn why(self) -> &'static str {
        match self {
            EgressGroup::Node => {
                "Installs JavaScript packages. Anyone can publish there, and with a \
                 token the sandbox can publish too."
            }
            EgressGroup::Github => {
                "Clones, fetches and pushes over HTTPS. Pushing needs a token or \
                 credential the sandbox holds."
            }
            EgressGroup::GithubApi => {
                "GitHub's REST API, which some installers call. It is a write API: \
                 with any token the sandbox holds, it can create repositories, \
                 gists, issues and releases."
            }
            EgressGroup::GithubDownloads => {
                "Archive, raw-file and release downloads from any repository, \
                 including prebuilt binaries the sandbox may then run."
            }
            EgressGroup::Python => {
                "Installs uv, a managed Python and packages from PyPI. Anyone can \
                 publish there, and with a token the sandbox can publish too."
            }
            EgressGroup::Rust => {
                "Installs rustup, a Rust toolchain and crates from crates.io's \
                 index. Publishing is not included."
            }
            EgressGroup::Go => {
                "Installs the Go toolchain and modules. Go's module proxy fetches \
                 an unknown module from whatever site its path names, so the \
                 sandbox can make the proxy contact any website, with no token."
            }
        }
    }

    /// The group's own hosts, each exact, reached as HTTPS on 443.
    pub fn hosts(self) -> &'static [&'static str] {
        match self {
            EgressGroup::Node => &[
                "registry.npmjs.org",
                "registry.yarnpkg.com",
                "repo.yarnpkg.com",
            ],
            EgressGroup::Github => &["github.com"],
            EgressGroup::GithubApi => &["api.github.com"],
            EgressGroup::GithubDownloads => &[
                "codeload.github.com",
                "raw.githubusercontent.com",
                "release-assets.githubusercontent.com",
            ],
            EgressGroup::Python => &[
                "astral.sh",
                "releases.astral.sh",
                "pypi.org",
                "files.pythonhosted.org",
            ],
            EgressGroup::Rust => &[
                "sh.rustup.rs",
                "static.rust-lang.org",
                "index.crates.io",
                "static.crates.io",
            ],
            EgressGroup::Go => &[
                "go.dev",
                "dl.google.com",
                "proxy.golang.org",
                "sum.golang.org",
            ],
        }
    }

    /// The groups this one needs for some of its uses — a release download
    /// starts at `github.com` before it redirects to the downloads host —
    /// shown as "required by" and allowed with it. Acyclic.
    pub fn requires(self) -> &'static [EgressGroup] {
        match self {
            EgressGroup::GithubDownloads => &[EgressGroup::Github],
            EgressGroup::Node
            | EgressGroup::Github
            | EgressGroup::GithubApi
            | EgressGroup::Python
            | EgressGroup::Rust
            | EgressGroup::Go => &[],
        }
    }

    /// This group, then every group it requires, transitively, each once.
    pub fn with_requirements(self) -> Vec<EgressGroup> {
        let mut groups = vec![self];
        let mut i = 0;
        while i < groups.len() {
            for dep in groups[i].requires() {
                if !groups.contains(dep) {
                    groups.push(*dep);
                }
            }
            i += 1;
        }
        groups
    }

    /// The destinations selecting this group allows, HTTPS on 443: its own
    /// hosts, then those of every group it requires, transitively, each once.
    pub fn destinations(self) -> Vec<AllowedDestination> {
        self.with_requirements()
            .iter()
            .flat_map(|g| g.hosts())
            .map(|host| {
                AllowedDestination::new(
                    DnsHostPattern::parse(host).expect("group hosts are valid exact hosts"),
                    vec![443],
                    vec![Protocol::Https],
                )
                .expect("a one-port https destination is valid")
            })
            .collect()
    }
}

/// How much of one group a policy reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupPresence {
    /// The group.
    pub group: EgressGroup,
    /// How many of the group's own hosts the policy admits on port 443.
    pub included: usize,
    /// How many hosts the group has in this build.
    pub total: usize,
}

/// Every group, with how many of its own hosts `policy` admits on port 443,
/// under any declared protocol — the read-only view of an allow-list in group
/// terms. "Admits" is the egress proxy's own read
/// ([`NetworkPolicy::admitting_protocol`]): the proxy enforces host and port,
/// never the protocol inside the tunnel (ADR 0037), so a glob row, an `ssh`
/// or `tcp` row on 443, or an `http` row on 443 under `allow_http` each count
/// the group hosts it really lets through. A count below the total is a
/// partial group: some hosts were never chosen, or were added to the group
/// after the recipe was written.
pub fn group_presence(policy: &NetworkPolicy) -> Vec<GroupPresence> {
    EgressGroup::ALL
        .into_iter()
        .map(|group| GroupPresence {
            group,
            included: group
                .hosts()
                .iter()
                .filter(|h| policy.admitting_protocol(h, 443).is_some())
                .count(),
            total: group.hosts().len(),
        })
        .collect()
}

/// What a wildcard (`*.<domain>`) row admits, worded once for both proxd's
/// startup WARN and the app's recipe editor (operator ruling, 2026-10-12:
/// allowed, never refused, but explained).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WildcardNote {
    /// The row as written, `*.<domain>`.
    pub pattern: String,
    /// The ports the proxy admits through this row under the policy's
    /// `allow_http`, ascending: an `http` entry's ports only while it is on.
    pub ports: Vec<u16>,
    /// What the wildcard admits, and the remedy.
    pub text: String,
}

/// The note for `dest` under its policy's `allow_http`, or `None` for an
/// exact row.
///
/// Every question goes to the egress proxy's own reader,
/// [`NetworkPolicy::admitting_protocol`], on a policy holding only this row,
/// so the note follows the proxy rather than a copy of its rules: the ports
/// are the ones it admits for a name under the wildcard, and the text names
/// GitHub's SSH-over-443 endpoint, the one risk measured live (the
/// `future/0148` close), exactly when this row lets `ssh.github.com:443`
/// through. So a broader glob (`*.com`) names it too, and a refused `http`
/// row never does.
pub fn wildcard_note(dest: &AllowedDestination, allow_http: bool) -> Option<WildcardNote> {
    let DnsHostPattern::SubdomainGlob(apex) = &dest.host_pattern else {
        return None;
    };
    let only = NetworkPolicy::new(vec![dest.clone()], allow_http, false, None)
        .expect("a one-row policy is valid");
    // Any name under the wildcard reads the same through this one row.
    let under = format!("x.{apex}");
    let declared: std::collections::BTreeSet<u16> = dest
        .protocols
        .iter()
        .flat_map(|p| dest.effective_ports(*p))
        .collect();
    let ports = declared
        .into_iter()
        .filter(|port| only.admitting_protocol(&under, *port).is_some())
        .collect();
    let known_risk = if only.admitting_protocol("ssh.github.com", 443).is_some() {
        " This includes ssh.github.com:443, GitHub's SSH-over-443 endpoint: git over SSH \
         from the sandbox without a declared SSH grant."
    } else {
        ""
    };
    Some(WildcardNote {
        pattern: format!("*.{apex}"),
        ports,
        text: format!(
            "`*.{apex}` admits every name under {apex}, including hosts this recipe was never \
             meant to reach, and anything served there can carry data into or out of the \
             sandbox.{known_risk} Proxenos still allows it. To narrow it, replace the row with \
             the exact hosts the harness uses, or pick an egress group in the app's recipe \
             editor. For a seeded recipe, remove it and register it again to get the current \
             default."
        ),
    })
}
