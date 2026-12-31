# future/0326 — the Linux folder picker is opened on KDE and GNOME before any Linux release

> **Status:** Open
> **Kind:** limitation
> **Blocking:** **Gate RELEASE** of the release-readiness PRD (Appendix B, so REL-9 covers it).
> Before any Linux release, the Recipes workspace folder picker and the ceremony composer's
> Save dialog are opened in the Linux app on a KDE session and on a GNOME session, and each
> shows the portal dialog with no "Using zenity fallback" WARN in the app log. rfd 0.17.2
> (#807) replaced the portal client verified at v1.0/0.10.5 and is unmeasured on either desktop
> since (`future/0029`, its Update of 2026-11-04). Only a build with rfd 0.18.0 or later counts
> (#1166). A failed portal call falls back to zenity, and if zenity also fails the dialog returns
> no path; there is no typed-path fallback. Filed on the operator's ruling of 2026-11-04
> (advlane-7).

## The gap

At v1.0/0.10.5 the Linux app's dialogs were moved to rfd's `xdg-portal` backend, and the client
was verified as `rfd → xdg-portal → ashpd` (`future/0029`). #807 moved `tauri-plugin-dialog` to
2.8.4 and with it rfd to 0.17.2, for RUSTSEC-2026-0370, -0371 and -0372. The `xdg-portal`
backend is still selected, but rfd 0.17.2 talks to the portal through its own client, which
`dlopen`s `libdbus-1.so.3`. `future/0029`'s Update of 2026-11-04 has the source citations.

What did not change: on a failed portal CALL (no D-Bus connection or libdbus, a send error, no
response path) rfd falls back to zenity, as 0.16.0 already did; a cancelled dialog returns
empty with no fallback. 0.17.2 logs the fallback at WARN ("Using zenity fallback"). If zenity
fails too, the dialog returns no path, and the app has no field to type a path into instead.

Nothing has opened these dialogs on KDE or GNOME since the bump.

Update (2026-12-28): `tauri-plugin-dialog` is at 2.9.0 and rfd at 0.18.0. Its portal client still
`dlopen`s libdbus, and the fallback logs the same WARN, so the check below stays as it is. It counts
only on a build with rfd 0.18.0 or later.

## The check

On a KDE Plasma session and on a GNOME session, in the Linux app (the release candidate's
AppImage, with rfd 0.18.0 or later):

1. Open the Recipes workspace folder picker (the panes' folder pickers, rfd `pick_folder`).
2. Open the ceremony composer's Save dialog (rfd `save_file`).
3. Each shows the desktop's portal dialog, returns the chosen path, and the app log holds no
   "Using zenity fallback" WARN.

Record the desktop, its version and the build for each run. A failure blocks the Linux release
until fixed or carried as an accepted risk under REL-9.
