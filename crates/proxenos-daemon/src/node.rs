// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Node-identity resolution and pinning for `proxd`.
//!
//! A node's identity is an operator-pinned logical name — never an
//! address, never live-resolved after the first run (see the phase-1
//! design notes, decision 8). The daemon resolves it once at startup and
//! writes it to `<state_dir>/node-name`; thereafter the pin file is
//! authoritative, so renaming a node is a deliberate act (delete the pin
//! and migrate its registry rows), never an accident of a changed hostname.

use anyhow::{Context, Result};
use proxenos_types::NodeId;
use std::path::Path;

/// Name of the single-line pin file under the state directory.
const PIN_FILE: &str = "node-name";

/// Resolve this daemon's node identity and pin it.
///
/// Resolution order:
/// 1. If `<state_dir>/node-name` exists it is **authoritative**. A
///    differing `--node-name` / `PROXENOS_NODE_NAME` is a startup error —
///    renaming a pinned node would orphan the registry rows keyed on it,
///    so we fail closed rather than silently split-brain.
/// 2. First run: take the CLI/env override if supplied; else derive from
///    the sanitized OS hostname; else fall back to `local`. The resolved
///    name is validated through [`NodeId::new`] and written to the pin.
pub fn resolve_and_pin_node_name(state_dir: &Path, cli_node_name: Option<&str>) -> Result<NodeId> {
    let (resolved, pinned) = resolve(state_dir, cli_node_name)?;
    if !pinned {
        let pin_path = state_dir.join(PIN_FILE);
        std::fs::write(&pin_path, format!("{resolved}\n"))
            .with_context(|| format!("write node-name pin {}", pin_path.display()))?;
    }
    Ok(resolved)
}

/// This daemon's node name WITHOUT pinning it: what
/// [`resolve_and_pin_node_name`] would resolve from the same override, which
/// it refuses the same way (a pin and a differing override). For `proxd
/// identity`'s proposed name, which must not write the pin a later daemon
/// start owns.
#[cfg(feature = "mesh")]
pub fn peek_node_name(state_dir: &Path, cli_node_name: Option<&str>) -> Result<NodeId> {
    resolve(state_dir, cli_node_name).map(|(name, _)| name)
}

/// The one resolution rule both callers share: the name, and whether it came
/// from an existing pin. Only NotFound means no pin; any other failure to
/// read it is an error.
fn resolve(state_dir: &Path, cli_node_name: Option<&str>) -> Result<(NodeId, bool)> {
    let pin_path = state_dir.join(PIN_FILE);
    let pinned = match std::fs::read_to_string(&pin_path) {
        Ok(raw) => Some(NodeId::new(raw.trim()).with_context(|| {
            format!("node-name pin {} holds an invalid name", pin_path.display())
        })?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => {
            return Err(e).with_context(|| format!("read node-name pin {}", pin_path.display()));
        }
    };
    let requested = cli_node_name.map(requested_name).transpose()?;
    match (pinned, requested) {
        (Some(pinned), Some(requested)) if requested != pinned => {
            Err(pin_conflict(&pinned, &requested, &pin_path))
        }
        (Some(pinned), _) => Ok((pinned, true)),
        (None, Some(requested)) => Ok((requested, false)),
        (None, None) => Ok((derive_from_hostname(), false)),
    }
}

/// The `--node-name` / `PROXENOS_NODE_NAME` override, validated.
fn requested_name(name: &str) -> Result<NodeId> {
    NodeId::new(name).context("--node-name / PROXENOS_NODE_NAME is not a valid node name")
}

/// The refusal for a pinned name and a differing override: the daemon's
/// start and `proxd identity` give the same sentence.
fn pin_conflict(pinned: &NodeId, requested: &NodeId, pin_path: &Path) -> anyhow::Error {
    anyhow::anyhow!(
        "node identity is pinned as `{pinned}`, but `{requested}` was supplied; \
         renaming a node requires migrating its registry rows — remove {} to re-pin",
        pin_path.display()
    )
}

/// Derive a [`NodeId`] from the OS hostname, falling back to `local` if
/// the hostname yields nothing usable.
fn derive_from_hostname() -> NodeId {
    let raw = gethostname::gethostname().to_string_lossy().into_owned();
    sanitize_hostname(&raw)
        .and_then(|s| NodeId::new(s).ok())
        .unwrap_or_else(NodeId::local)
}

/// Sanitize an OS hostname into a candidate DNS label, or `None` if
/// nothing usable remains.
///
/// Strips a trailing `.` and a trailing `.local` (macOS mDNS),
/// lowercases, maps any character outside `[a-z0-9-]` to `-`, collapses
/// runs of `-`, trims leading/trailing `-`, and truncates to 63 chars.
fn sanitize_hostname(raw: &str) -> Option<String> {
    let mut s = raw.trim().to_ascii_lowercase();
    if let Some(stripped) = s.strip_suffix('.') {
        s = stripped.to_string();
    }
    if let Some(stripped) = s.strip_suffix(".local") {
        s = stripped.to_string();
    }
    let mapped: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            }
        })
        .collect();
    // Collapse runs of '-' (and drop leading/trailing empties).
    let collapsed = mapped
        .split('-')
        .filter(|seg| !seg.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let truncated: String = collapsed.chars().take(63).collect();
    let trimmed = truncated.trim_matches('-');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn sanitize_strips_local_and_lowercases() {
        assert_eq!(
            sanitize_hostname("Dustins-MacBook-Pro.local").as_deref(),
            Some("dustins-macbook-pro")
        );
        assert_eq!(sanitize_hostname("HOST.").as_deref(), Some("host"));
        assert_eq!(
            sanitize_hostname("weird__name!!").as_deref(),
            Some("weird-name")
        );
    }

    #[test]
    fn sanitize_returns_none_when_nothing_usable() {
        assert_eq!(sanitize_hostname(""), None);
        assert_eq!(sanitize_hostname("..."), None);
        assert_eq!(sanitize_hostname("---"), None);
    }

    #[test]
    fn sanitize_truncates_to_63() {
        let out = sanitize_hostname(&"a".repeat(100)).unwrap();
        assert_eq!(out.len(), 63);
    }

    #[test]
    fn first_run_pins_cli_name_then_reads_it_back() {
        let tmp = TempDir::new().unwrap();
        let n1 = resolve_and_pin_node_name(tmp.path(), Some("node-a")).unwrap();
        assert_eq!(n1.as_str(), "node-a");
        assert!(tmp.path().join("node-name").exists());
        // Second run, no override: the pin is authoritative.
        let n2 = resolve_and_pin_node_name(tmp.path(), None).unwrap();
        assert_eq!(n2.as_str(), "node-a");
    }

    #[test]
    fn matching_override_is_accepted() {
        let tmp = TempDir::new().unwrap();
        resolve_and_pin_node_name(tmp.path(), Some("node-a")).unwrap();
        // Case-insensitive: the override normalizes to the pinned value.
        let again = resolve_and_pin_node_name(tmp.path(), Some("Node-A")).unwrap();
        assert_eq!(again.as_str(), "node-a");
    }

    #[test]
    fn conflicting_override_is_a_startup_error() {
        let tmp = TempDir::new().unwrap();
        resolve_and_pin_node_name(tmp.path(), Some("node-a")).unwrap();
        let err = resolve_and_pin_node_name(tmp.path(), Some("node-b")).unwrap_err();
        assert!(err.to_string().contains("pinned"));
    }

    /// An existing pin is read, never rewritten: its bytes stay exactly as
    /// they were, here a spelling the write would not produce (other case,
    /// no newline), with no override and with a matching one.
    #[test]
    fn an_existing_pin_is_never_rewritten() {
        let tmp = TempDir::new().unwrap();
        let pin = tmp.path().join("node-name");
        std::fs::write(&pin, "Node-A").unwrap();
        for cli in [None, Some("node-a")] {
            let name = resolve_and_pin_node_name(tmp.path(), cli).unwrap();
            assert_eq!(name.as_str(), "node-a", "{cli:?}");
            assert_eq!(
                std::fs::read(&pin).unwrap(),
                b"Node-A",
                "{cli:?}: the pin was rewritten"
            );
        }
    }

    #[test]
    fn first_run_without_override_derives_and_is_stable() {
        let tmp = TempDir::new().unwrap();
        let n = resolve_and_pin_node_name(tmp.path(), None).unwrap();
        assert!(!n.as_str().is_empty());
        assert!(tmp.path().join("node-name").exists());
        // Pinned, so a second resolution returns the same value.
        let n2 = resolve_and_pin_node_name(tmp.path(), None).unwrap();
        assert_eq!(n, n2);
    }
}
