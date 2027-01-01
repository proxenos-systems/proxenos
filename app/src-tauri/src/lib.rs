// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Proxenos control-plane app — the Rust core (v1.0/8.3).
//!
//! Two halves with one boundary: [`types`] is the cross-platform
//! command DTO surface (ts-rs single source of truth for the
//! frontend's `src/lib/bindings/`), and the `desktop`-gated `daemon`
//! module holds the Tauri commands that speak the existing IPC frame
//! protocol to `proxd` — the app is a *client* of the daemon like any
//! other; it carries no authority of its own and no daemon code knows
//! it is the caller (Principle 17).

pub mod types;

// The functional modules are platform-neutral IPC-client code; they compile on
// every desktop OS. v1.0/10.2 — the Linux fast-follow: the gate moved from
// `cfg(target_os = "macos")` to the `desktop` feature so Linux builds the same
// half (the platform split is now launchd-vs-systemd below, not the whole app).
#[cfg(feature = "desktop")]
mod attach;
#[cfg(feature = "desktop")]
mod audit;
#[cfg(feature = "desktop")]
mod ceremony;
#[cfg(feature = "desktop")]
mod close_guard;
#[cfg(feature = "desktop")]
mod config_write;
#[cfg(feature = "desktop")]
mod credentials;
#[cfg(feature = "desktop")]
mod critic;
#[cfg(feature = "desktop")]
mod daemon;
#[cfg(feature = "desktop")]
mod endpoint;
#[cfg(feature = "desktop")]
mod endpoint_key;
#[cfg(feature = "desktop")]
mod fleet;
#[cfg(feature = "desktop")]
mod grants;
#[cfg(feature = "desktop")]
#[cfg(feature = "desktop")]
mod jobs;
#[cfg(feature = "desktop")]
mod mesh_config;
#[cfg(feature = "desktop")]
mod onboarding;
#[cfg(feature = "desktop")]
mod pools;
#[cfg(feature = "desktop")]
mod prefs;
// Windows runs its tests, but has no login service for it to refresh yet.
#[cfg(feature = "desktop")]
#[cfg_attr(windows, allow(dead_code))]
mod proxd_refresh;
#[cfg(feature = "desktop")]
mod recipes;
#[cfg(feature = "desktop")]
mod release_age;
#[cfg(feature = "desktop")]
mod routing;
#[cfg(feature = "desktop")]
mod settings;

// The daemon-lifecycle helper is the one platform-specific module: macOS uses a
// launchd LaunchAgent, Linux a systemd user service, and on Windows the app does
// not manage the daemon yet (owed release-readiness/t13/229). All compile only under
// `desktop`, expose the same #[tauri::command] set (launch_agent_status /
// launch_agent_set / proxd_refresh_status / proxd_refresh / proxd_restart),
// and are aliased to `daemon_lifecycle` so the handler list (and the
// frontend's ipc.ts) name a single path regardless of OS (v1.0/10.2).
#[cfg(all(feature = "desktop", target_os = "macos"))]
mod launchd;
#[cfg(all(feature = "desktop", target_os = "macos"))]
use launchd as daemon_lifecycle;

#[cfg(all(feature = "desktop", target_os = "linux"))]
mod systemd;
#[cfg(all(feature = "desktop", target_os = "linux"))]
use systemd as daemon_lifecycle;

#[cfg(all(feature = "desktop", windows))]
mod no_service;
#[cfg(all(feature = "desktop", windows))]
use no_service as daemon_lifecycle;

/// The app's own diagnostics (`run` passes WARN and above unless `RUST_LOG`
/// says otherwise): plain text with no ANSI colour codes — stderr is read from a
/// file (`tools/selfhost`'s `app.out.log`), not a terminal. A Finder-launched
/// bundle's stderr reaches no file (future/0224). The tests log through this
/// same builder, so what they assert is the line the app writes.
#[cfg(feature = "desktop")]
pub(crate) fn log_subscriber<W>(
    writer: W,
    filter: tracing_subscriber::EnvFilter,
) -> impl tracing::Subscriber + Send + Sync
where
    W: for<'w> tracing_subscriber::fmt::MakeWriter<'w> + Send + Sync + 'static,
{
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_env_filter(filter)
        .finish()
}

/// Build and run the Tauri app. Behind the `desktop` feature (macOS + Linux as
/// of v1.0/10.2) — a no-feature build compiles only the cross-platform `types`
/// half so the webkit2gtk-less `--workspace` gate stays green.
#[cfg(feature = "desktop")]
pub fn run() {
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into());
    // `try_init`, not `set_global_default`: it also bridges the `log` crate
    // (tracing-subscriber's default `tracing-log` feature), so Tauri's and
    // the plugins' own `log::warn!`s reach the same stderr.
    let _ = tracing_subscriber::util::SubscriberInitExt::try_init(log_subscriber(
        std::io::stderr,
        filter,
    ));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // v1.0/8.6: in-app updates (download + verify in the Rust core)
        // and the relaunch-into-the-new-version that follows. The
        // updater is inert until the production endpoint + pinned pubkey
        // are configured (plugins.updater in tauri.conf.json — the
        // founder's keygen-bound release step); the Settings "Check for
        // updates" control reports that state gracefully.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(daemon::DaemonState::default())
        .manage(attach::AttachRegistry::default())
        .manage(prefs::PrefsState::default())
        .manage(close_guard::CloseGuard::default())
        .setup(|app| {
            use tauri::Manager;
            // The session slot tells the frontend when it drops a session
            // whose connection died (future/0197).
            app.state::<daemon::DaemonState>()
                .set_app_handle(app.handle().clone());
            Ok(())
        })
        // The relay draft's close prompt (release-readiness T4 E).
        .on_window_event(close_guard::on_window_event)
        .invoke_handler(tauri::generate_handler![
            daemon::daemon_connect,
            daemon::daemon_socket_taken,
            daemon::daemon_status,
            daemon::daemon_disconnect,
            daemon::daemon_capabilities,
            pools::backends_list,
            pools::pools_list,
            pools::pool_set_enablement,
            pools::class_override_set,
            pools::omlx_detect,
            pools::omlx_open,
            pools::host_memory_total,
            onboarding::model_server_look,
            onboarding::local_engine_register,
            onboarding::hosted_register,
            jobs::calibrate_submit,
            jobs::jobs_list,
            audit::route_decisions_recent,
            credentials::credentials_list,
            credentials::credential_enroll,
            credentials::credential_rotate,
            credentials::credential_revoke,
            credentials::credential_usage,
            recipes::recipes_list,
            recipes::recipe_save,
            recipes::recipe_set_enabled,
            recipes::recipe_write_check,
            recipes::recipe_remove,
            recipes::recipe_launch_submit,
            recipes::recipe_launch_plan,
            prefs::prefs_get,
            prefs::prefs_set_label,
            prefs::prefs_set_show_uuids,
            prefs::prefs_set_workspace,
            prefs::prefs_start_fresh,
            recipes::host_os,
            recipes::recipe_cpu_ladder,
            recipes::recipe_memory_ladder,
            recipes::egress_groups,
            recipes::egress_group_presence,
            recipes::egress_group_toggle,
            recipes::recipe_launch_memory_check,
            recipes::sandboxes_list,
            recipes::sandbox_destroy,
            recipes::recipe_launches_recent,
            attach::attach_open,
            attach::attach_stdin,
            attach::attach_resize,
            attach::attach_close,
            routing::route_aliases_list,
            routing::route_alias_set,
            routing::route_alias_remove,
            routing::route_dry_run,
            fleet::fleet_status,
            fleet::fleet_merge_refusals,
            grants::installed_grants,
            mesh_config::fleet_selection_status,
            mesh_config::fleet_selection_set,
            ceremony::ceremony_preview,
            ceremony::compose_ceiling_request,
            settings::app_version,
            settings::default_state_dir,
            release_age::release_age_notice,
            daemon_lifecycle::launch_agent_status,
            daemon_lifecycle::launch_agent_set,
            daemon_lifecycle::proxd_refresh_status,
            daemon_lifecycle::proxd_refresh,
            daemon_lifecycle::proxd_restart,
            endpoint::endpoint_listen_status,
            endpoint::endpoint_listen_set,
            endpoint::endpoint_require_key_set,
            endpoint_key::endpoint_key_show,
            endpoint_key::endpoint_key_copy,
            endpoint_key::endpoint_key_renew,
            critic::stage_responses,
            critic::stage_git_context,
            critic::run_critic,
            close_guard::close_guard_set,
            close_guard::close_guard_release,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the Proxenos app");
}

/// Scrapes over the Svelte frontend that need no JS toolchain, so they run in
/// the plain workspace test build (no `desktop`, no bun).
#[cfg(test)]
mod frontend_tests {
    use std::path::{Path, PathBuf};

    fn frontend_src() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../src")
    }

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                // Generated DTO types: no prose.
                if path.file_name().is_some_and(|name| name != "bindings") {
                    sources(&path, out);
                }
            } else if path
                .extension()
                .is_some_and(|ext| ext == "svelte" || ext == "ts")
            {
                out.push(path);
            }
        }
    }

    /// `ALL_PANES` as `ui.svelte.ts` declares it.
    fn all_panes() -> Vec<String> {
        let ui = std::fs::read_to_string(frontend_src().join("lib/ui.svelte.ts")).unwrap();
        let start = ui.find("const ALL_PANES = [").expect("ALL_PANES moved");
        let end = start + ui[start..].find("] as const").expect("ALL_PANES moved");
        ui[start..end]
            .split('"')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect()
    }

    /// `text` with element tags (`<strong>`, `</span>`, `<a href=..>`) removed
    /// in place, so markup inside a phrase does not hide it. A `<` followed
    /// by anything else (`a < b`, `<!-- comment -->`) is kept.
    fn without_tags(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '<'
                && chars
                    .peek()
                    .is_some_and(|n| n.is_ascii_alphabetic() || *n == '/')
            {
                for skipped in chars.by_ref() {
                    if skipped == '>' {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    /// Every "the <Capitalized Words> pane" in `text`, as the words. Markup
    /// and quoting inside the phrase are transparent (`the "Mesh" pane`,
    /// `the <strong>Mesh</strong> pane`, `the Mesh Pane`), and "the"/"pane"
    /// match in any case. The pane NAME must be capitalized, as every pane
    /// name is: lower-case prose ("the active pane", "the recipes pane" in a
    /// header comment) is not read as a name.
    fn named_panes(text: &str) -> Vec<String> {
        let text = without_tags(text);
        // Words only: quotes, backticks, punctuation and entities split.
        let words: Vec<&str> = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        let mut named = Vec::new();
        for (at, word) in words.iter().enumerate() {
            if !word.eq_ignore_ascii_case("pane") {
                continue; // "panel", "panes" are other words
            }
            let mut name = Vec::new();
            let mut led_by_the = false;
            for word in words[..at].iter().rev() {
                if word.eq_ignore_ascii_case("the") {
                    led_by_the = true;
                    break;
                }
                if word.chars().next().is_some_and(char::is_uppercase)
                    && word.chars().all(char::is_alphabetic)
                {
                    name.push(*word);
                } else {
                    break;
                }
            }
            if led_by_the && !name.is_empty() {
                name.reverse();
                named.push(name.join(" "));
            }
        }
        named
    }

    /// gortyn/4.6 review F-44, round 2: the recipe hint sends the operator to
    /// the Fleet pane for a device's FULL id — a prefix is refused at save —
    /// so each peer row must render the whole uuid, selectable in one click.
    #[test]
    fn fleet_peer_rows_render_the_full_selectable_device_id() {
        let fleet =
            std::fs::read_to_string(frontend_src().join("lib/panes/FleetPane.svelte")).unwrap();
        let peers = &fleet[fleet
            .find("{#each status.peers as p")
            .expect("the peer rows moved")..];
        let peers = &peers[..peers.find("{/each}").expect("the peer rows moved")];
        assert!(
            !peers.contains("shortId(p.device_uuid)"),
            "a peer row shows a PREFIX of the device id again: {peers}"
        );
        let span = peers
            .find("class=\"mono device-id\"")
            .expect("the peer row's device-id element is gone");
        let element = &peers[span..peers[span..]
            .find("</span>")
            .map_or(peers.len(), |e| span + e)];
        assert!(
            element.contains("{p.device_uuid}"),
            "the device-id element must render the full uuid: {element}"
        );
        // D7 (words by default): the full id stays one click away in words
        // mode too, on the row's Copy UUID.
        assert!(
            peers.contains("<CopyButton value={p.device_uuid}"),
            "words mode lost the full-uuid copy: {peers}"
        );
        let style = &fleet[fleet.find("<style").expect("no style block")..];
        let rule = &style[style.find(".device-id {").expect("no .device-id rule")..];
        let rule = &rule[..rule.find('}').unwrap()];
        assert!(rule.contains("user-select: all"), "{rule}");
    }

    /// PRD ux.md D5 (ruled 2026-10-13, its words 2026-12-27): the 109-word
    /// enforcement caveat (gortyn/6.3, P6-14, the operator's 2026-10-05
    /// sentence) became a matrix, "Is a grant needed?". Every claim the string made lives in a cell or in a
    /// cell's (i): the twelve point × posture words, the human-in-the-loop row,
    /// and the audit ask still spending a use (P6-23) — so the vocabulary
    /// module is pinned cell by cell. Factor-neutral by ruling: no Grants
    /// source names a factor or platform.
    #[test]
    fn the_grants_matrix_carries_the_ruled_cells_and_names_no_factor() {
        let policy = std::fs::read_to_string(frontend_src().join("lib/grantPolicy.ts")).unwrap();
        let row = |label: &str| -> String {
            let at = policy
                .find(&format!("label: \"{label}\""))
                .unwrap_or_else(|| panic!("no matrix row {label:?}"));
            let rest = &policy[at..];
            // The row object ends at its own two-space-indented close.
            rest[..rest.find("\n  },").expect("unclosed matrix row")].to_string()
        };
        for (label, cells) in [
            (
                "Use of hosted models",
                "off: ALLOWED, audit: LOGGED, on: REQUIRED",
            ),
            (
                "SSH logins from other machines",
                "off: REQUIRED, audit: LOGGED, on: REQUIRED",
            ),
            (
                "SSH signing for sandboxes on the machine",
                "off: ALLOWED, audit: LOGGED, on: REQUIRED",
            ),
            (
                "SSH signing for other machines",
                "off: REQUIRED, audit: REQUIRED, on: REQUIRED",
            ),
        ] {
            assert!(row(label).contains(cells), "{label}: {}", row(label));
        }
        assert!(row("Asks you for approval").contains("cells: HIL_CELLS"));
        for word in [
            "word: \"Not needed\"",
            "word: \"Recorded only\"",
            "word: \"Needed\"",
            "word: \"no ask\"",
            "word: \"logged, no ask\"",
            "word: \"ask\"",
            "spends one allowance use",
            "asks the person at this seat",
            "A covering standing record needs no ask",
        ] {
            assert!(policy.contains(word), "the matrix lost {word:?}");
        }
        let pane =
            std::fs::read_to_string(frontend_src().join("lib/panes/GrantsPane.svelte")).unwrap();
        assert!(pane.contains(
            "Where a grant is needed, a machine checks the grant set that is installed on it."
        ));
        for (name, text) in [("grantPolicy.ts", &policy), ("GrantsPane.svelte", &pane)] {
            for factor in [
                "Touch ID",
                "YubiKey",
                "Windows Hello",
                "macOS",
                "this Mac",
                "approval unavailable",
                "needs a person",
            ] {
                // Comments may cite history; rendered copy may not. The
                // sources keep the forbidden words out of both, which is the
                // stricter and simpler rule.
                assert!(!text.contains(factor), "{name} names {factor:?}");
            }
        }
    }

    /// gortyn/4.6 review F-44: a hint that sends the operator to a pane names
    /// one that exists ("the Mesh pane" did not — the device ids are on the
    /// Fleet pane).
    #[test]
    fn every_pane_the_frontend_names_is_a_pane() {
        let panes = all_panes();
        assert!(panes.iter().any(|p| p == "Fleet"), "{panes:?}");
        assert_eq!(
            named_panes("from the Sandbox Recipes pane. The Critic pane, this pane, panels"),
            ["Sandbox Recipes", "Critic"]
        );
        // Review round 2: the spellings the first reader missed.
        for (spelling, name) in [
            ("see the Mesh Pane", "Mesh"),
            ("see the \"Mesh\" pane", "Mesh"),
            ("see the <strong>Mesh</strong> pane", "Mesh"),
            ("see THE Mesh PANE", "Mesh"),
            ("see the `Mesh` pane's list", "Mesh"),
            (
                "see the <em class=\"x\">Sandbox</em> Recipes pane",
                "Sandbox Recipes",
            ),
        ] {
            assert_eq!(named_panes(spelling), [name], "{spelling}");
        }
        assert!(named_panes("the active pane, the recipes pane, if a < b the pane").is_empty());
        let mut files = Vec::new();
        sources(&frontend_src(), &mut files);
        assert!(
            files.len() > 10,
            "the scrape found almost no sources: {files:?}"
        );
        let mut unknown = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for name in named_panes(&text) {
                if !panes.contains(&name) {
                    unknown.push(format!("{}: the {name} pane", file.display()));
                }
            }
        }
        assert!(
            unknown.is_empty(),
            "no such pane (ALL_PANES = {panes:?}): {unknown:#?}"
        );
    }
}
