# owed/release-readiness/t4/22 — The app opens every agent in `/`

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-12-28 — the terminal test of 2026-12-28 on a Mac
> **Fixed:** dcf8c65661916c409edd93a291f605cd1b427ff8 (2026-12-29) — shipped
> app/src-tauri/src/attach.rs::workspace_folder; deviation a terminal opened while the launch's setup still
> runs, or after that setup failed, still starts in `/`, and so do `proxenos sandbox attach` without `--cwd` and
> `proxenos sandbox exec`; pin
> app/src-tauri/src/attach.rs::a_terminal_starts_in_the_workspace_of_its_own_launch; run
> 20261230-025332Z-26201-000000 MET 0/2; applies when the launch of a recipe with a workspace has completed

## The gap

The app sent an empty start folder with every terminal it opened (`app/src-tauri/src/attach.rs`, `working_dir`), and an
empty one means `/` in the guest (`proto/sandbox_control.proto`). The project is in `/workspace`.

No file can be written in `/`. Pi, opened from the app on Ubuntu and asked for a file, answered
`EROFS: read-only file system, open '/hello.txt'`.

Severity, corrected on 2026-12-29 from "minor". That was set by Claude Code's question alone: opened in `/` at its first
start, 2.1.358 asks "Trust this folder?" with "No, exit" preselected, so a new user who only presses Enter is thrown out.

## Bounds

- The question is the same in `/workspace`, empty or with files: "No, exit" stays preselected (2.1.358 in a macOS
  sandbox, 2026-12-29). The fix does not change it.
- An agent now also reads the settings that a project keeps in its folder.
- The app's tests ran on macOS and, in CI, on Linux. With this fix, recorded on macOS only: a shell in a sandbox that
  writes into the chosen folder when it starts in the recorded one, and on 2026-12-29 the built app: Pi and Claude Code,
  opened from it, started in `/workspace` and wrote a file there.
- Three planted faults, each caught (MET), passed/failed: the app does not read the launches,
  `20261230-025332Z-26201-000000` 0/2; an entry that cannot be read counts as absent, `20261230-025338Z-26913-000000`
  0/1; such an entry also stops a sandbox that has its own, `20261230-025341Z-27345-000000` 0/1.
