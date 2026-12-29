# future/0029 — Native KDE file picker via the XDG desktop portal

> **Status:** Resolved
> **Kind:** deferred-refinement
> **Severity:** minor
> **Resolved:** v1.0/0.10.5, Item 5 (2026-06-21, `969dbe6`) — rfd's
> `xdg-portal` backend selected for `tauri-plugin-dialog` on Linux; the one
> residual is a final GUI glance via the running AppImage. (2026-11-04: rfd
> 0.17.2, #807, replaced the verified ashpd client; KDE/GNOME unmeasured since,
> a release-checklist gate, `future/0326`: see "Update (2026-11-04)".)
> **Blocking:** Not blocking; resolved at the v1.0/0.10.5 Linux-app polish pass
> (the trigger the note named). Was: the Linux folder/file picker rendered the
> GTK chooser, not the host-native KDE/portal dialog.
> **Note:** Native-integration polish; the picker works, it's just not the
> host-native one. RESOLVED at v1.0/0.10.5 (Item 5). `app/src-tauri/Cargo.toml`
> now selects rfd's `xdg-portal` backend for `tauri-plugin-dialog` on Linux
> (`[target.'cfg(target_os = "linux")'.dependencies]` → `default-features =
> false, features = ["xdg-portal"]`), so the picker is the host-native KDE/GNOME
> portal dialog instead of the GTK chooser. macOS keeps the crate default (its
> native dialog; rfd's `gtk3`/`xdg-portal` backends are Linux-only). Verified:
> the app builds `--features desktop` with the backend resolving to `rfd →
> xdg-portal → ashpd` (NOT gtk3), and the host carries `xdg-desktop-portal` +
> `xdg-desktop-portal-kde`, so under Plasma the FileChooser portal serves the
> native Breeze dialog. The final visual confirmation is a GUI glance via the
> running AppImage. Client-side only — no daemon/authority/CSP/permission change
> (`dialog:default` unchanged).

## Observation

On Linux the app's folder/file picker (the recipe-launch host-path argument,
v1.0/8.5, via `tauri-plugin-dialog` → `rfd`) renders the **GTK file chooser**, not
the host-native dialog. On KDE Plasma that reads as non-native — the v1.0/phase-10
capstone showed the GTK "Select Folder" chooser instead of the Breeze/Qt one.

## Why it happens

`tauri-plugin-dialog` drives `rfd` with the **GTK backend** (the app is
GTK/webkit2gtk). The host-native dialog on KDE comes from the **XDG desktop
portal** (`xdg-desktop-portal-kde`); `rfd` would have to use its `xdg-portal`
backend instead of `gtk3`. Whether `tauri-plugin-dialog` exposes that choice, or
it needs an `rfd` feature selection / a small fork, is the open question.

## Direction

Point the dialog backend at the XDG portal so the picker is host-native on KDE
(and GNOME): verify `xdg-desktop-portal` + the KDE backend are present, and that
the portal still returns a usable path for the recipe-launch flow. Client-side
only — no daemon/authority impact. Trigger = a Linux-app polish pass, or broader
portal adoption.

## Update (2026-11-04): rfd 0.17 changes the portal client

#807 moved `tauri-plugin-dialog` to 2.8.4 and with it `rfd` to 0.17.2 (lock
only, for RUSTSEC-2026-0370/0371/0372). The `xdg-portal` backend is still
selected, but its client is no longer `rfd → xdg-portal → ashpd` as verified
above: rfd 0.17.2 dlopens `libdbus-1.so.3` itself (`portal/ffi.rs:199`). The
zenity fallback is NOT new: rfd 0.16.0 already ran zenity when the ashpd
request failed (its `xdg_desktop_portal.rs:162-170`, `:248-255`). 0.17.2 keeps
it on a failed portal CALL (no D-Bus connection or libdbus, a send error, no
response path; `portal/mod.rs:30-49`; a cancelled dialog returns empty with no
fallback, `:154-155`), now logged at WARN "Using zenity fallback" instead of
an error line, and zenity failing too still returns no path
(`xdg_desktop_portal.rs`: the panes' folder pickers via `pick_folder`,
165-195; the ceremony composer's Save dialog via `save_file`, 249-280). What
is new is the libdbus client.
The KDE and GNOME behaviour after the bump is UNMEASURED. Operator ruling
(advlane-7, 2026-11-04): a release-checklist gate, not a merge gate. Before any
Linux release, open the Recipes workspace picker in the Linux app on KDE and on
GNOME and confirm the portal dialog with no zenity WARN. The checklist entry is
`future/0326` (Gate RELEASE), which also covers the ceremony composer's Save
dialog.

Update (2026-12-28): #1166 moved `tauri-plugin-dialog` to 2.9.0 and rfd to
0.18.0. `future/0326` says which build its check counts on.
