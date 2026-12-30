# owed/release-readiness/t4/22 — The app opens every agent in `/`

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-12-28 — the terminal test of 2026-12-28 on a Mac

## The gap

The app sends an empty start folder with every terminal it opens (`app/src-tauri/src/attach.rs`, `working_dir`), and an
empty one means `/` in the guest (`proto/sandbox_control.proto`). The project is in `/workspace`.

Added 2026-12-29: no file can be written there. Pi, opened from the app on Ubuntu and asked for a file, answers
`EROFS: read-only file system, open '/hello.txt'`. "Minor" was too low: it was set by the question below alone.

Claude Code 2.1.358, opened in `/` at its first start, asks "Trust this folder?" with "No, exit" preselected. A new user
who only presses Enter is thrown out.

## Bounds

- The start folder is read in the source. The question was seen in a terminal of the same kind on macOS, not in the app.
- Not known: whether the question, or the preselected "No", is different in `/workspace`.
- Pi and OpenCode start in `/` too and asked nothing about the folder.
