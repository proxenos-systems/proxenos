| Id | Date | Decision |
|---|---|---|
| rr-operator-msrv-192-1 | 2026-12-26 | Operator: the oldest supported Rust moves from 1.91 to 1.92, and the desktop app moves to Tauri 2.13, whose GTK crates take a fixed `glib`. [§](#rr-operator-msrv-192-1--rust-192-and-tauri-213) |

### rr-operator-msrv-192-1 — Rust 1.92 and Tauri 2.13

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-msrv-198-1
- **Question:** `glib` 0.18.5, which the Linux desktop app gets through Tauri, has an unsound iterator (RUSTSEC-2024-0429). Accept the advisory, or take Tauri 2.13, whose crates declare Rust 1.92 where ours declared 1.91?
- **Decision:** Take the update. `rust-version` is 1.92 wherever it is stated, and Tauri moves to 2.13 with the packages that needs. Not a higher Rust version, and no dependency beyond the update's own.
- **Why:** The operator gave no reason. The reasons shown: a stable release with the fix exists, so there is nothing to accept. The release toolchain is far newer than 1.92, so only somebody who builds from source with 1.91 is affected.
- **Supersedes:** none
