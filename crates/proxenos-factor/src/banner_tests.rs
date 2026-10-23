// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! P7-12: the banner with a fake `notify-send` (a shell script that records
//! its arguments and environment).

use std::time::{Duration, Instant};

use super::*;
use crate::rig::script;

const SHEET: &str =
    "sign in to github.com as \"git\" for sandbox <m72b> & \"demo\" — one signature";

fn display(bus: Option<&str>) -> Display {
    let mut vars = vec![
        ("WAYLAND_DISPLAY", "wayland-0".to_owned()),
        ("XDG_RUNTIME_DIR", "/run/user/1000".to_owned()),
    ];
    vars.extend(bus.map(|bus| ("DBUS_SESSION_BUS_ADDRESS", bus.to_owned())));
    Display { step: 1, vars }
}

/// A fake `notify-send` that writes each argument on its own line, then its
/// whole environment, to `<dir>/seen`, and exits `rc`.
fn recorder(dir: &Path, rc: u8) -> std::path::PathBuf {
    let seen = dir.join("seen");
    script(
        dir,
        "notify-send",
        &format!(
            "for a in \"$@\"; do printf 'arg %s\\n' \"$a\"; done > '{}'; env | sort | sed 's/^/env /' >> '{}'; exit {rc}",
            seen.display(),
            seen.display()
        ),
    )
}

// Linux only, where the banner runs (`desktop.rs` posts it on Linux alone):
// `Posted` needs the fake to exit inside `POST_WAIT`, the product's 1 s
// bound, and the self-hosted macOS runner spends longer than that starting a
// freshly written script (CI run 38862113736: killed at 1.016 s, every try).
// The other two tests hold on any runner: a slow fake fails the same way.
#[cfg(target_os = "linux")]
#[test]
fn the_sheet_and_the_cue_post_on_the_resolved_bus_with_only_its_names() {
    let dir = tempfile::tempdir().unwrap();
    let program = recorder(dir.path(), 0);
    let bus = "unix:path=/run/user/1000/bus";
    assert_eq!(post(&program, &display(Some(bus)), SHEET), Banner::Posted);
    let seen = std::fs::read_to_string(dir.path().join("seen")).unwrap();
    let args: Vec<&str> = seen
        .lines()
        .filter_map(|l| l.strip_prefix("arg "))
        .collect();
    // The body's second line arrives as the next printf line.
    assert_eq!(
        args,
        [
            "--app-name",
            "Proxenos",
            "--",
            "Proxenos",
            "sign in to github.com as \"git\" for sandbox &lt;m72b&gt; &amp; \"demo\" — one signature",
        ]
    );
    assert!(seen.contains(&format!("\n{TOUCH_CUE}\n")), "{seen}");
    let env: Vec<&str> = seen
        .lines()
        .filter_map(|l| l.strip_prefix("env "))
        .collect();
    for want in [
        &format!("DBUS_SESSION_BUS_ADDRESS={bus}")[..],
        "WAYLAND_DISPLAY=wayland-0",
        "XDG_RUNTIME_DIR=/run/user/1000",
        "LC_ALL=C.UTF-8",
    ] {
        assert!(env.contains(&want), "{want} in {env:?}");
    }
    // Nothing of the helper's own environment (its HOME, say) rides along.
    let names: Vec<&str> = env.iter().filter_map(|e| e.split('=').next()).collect();
    for name in names {
        assert!(
            [
                "DBUS_SESSION_BUS_ADDRESS",
                "WAYLAND_DISPLAY",
                "XDG_RUNTIME_DIR",
                "LC_ALL",
                "PATH",
                "PWD",
                "SHLVL",
                "_",
            ]
            .contains(&name),
            "unexpected {name}"
        );
    }
}

#[test]
fn no_bus_address_is_skipped_unrun() {
    let dir = tempfile::tempdir().unwrap();
    let program = recorder(dir.path(), 0);
    for d in [display(None), display(Some(""))] {
        assert_eq!(post(&program, &d, SHEET), Banner::NoBus);
    }
    assert!(!dir.path().join("seen").exists(), "never run");
}

#[test]
fn a_failure_is_let_go_and_a_hang_is_killed_at_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let bus = display(Some("unix:path=/run/user/1000/bus"));
    assert_eq!(post(&recorder(dir.path(), 1), &bus, SHEET), Banner::Failed);
    assert_eq!(
        post(&dir.path().join("absent"), &bus, SHEET),
        Banner::Failed
    );
    let hang = script(dir.path(), "hang", "exec sleep 30");
    let started = Instant::now();
    assert_eq!(post(&hang, &bus, SHEET), Banner::Failed);
    let took = started.elapsed();
    assert!(
        took >= Duration::from_secs(1) && took < Duration::from_secs(5),
        "{took:?}"
    );
}
