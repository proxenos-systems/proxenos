# 0029 — Native KDE file picker via the XDG desktop portal

**Severity:** Minor (native-integration polish; the picker works, it's just not
the host-native one).

**Status:** documented; out of v1.0/phase-10 scope (phase-10 makes no
Linux-specific UI change — only the `desktop` cfg-flip + the systemd lifecycle).
No fix intended in phase-10.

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
