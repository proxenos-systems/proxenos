| Id | Date | Decision |
|---|---|---|
| rr-operator-msrv-198-1 | 2026-12-27 | Operator: the oldest supported Rust moves from 1.92 to 1.98, and then stays there until a dependency, a fix or a supported system needs a newer one. [§](#rr-operator-msrv-198-1--rust-198-and-when-the-minimum-moves) |

### rr-operator-msrv-198-1 — Rust 1.98, and when the minimum moves

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The move to sqlx 0.9 needs Rust 1.94. On macOS 27, a library linked by a compiler older than 1.98 can fail to load, so 1.94 does not reliably build our own workspace there. Raise the minimum to 1.94 or to 1.98, and does it follow our pinned compiler afterwards?
- **Decision:** 1.98, wherever `rust-version` is stated, in the same PR as sqlx 0.9. The minimum does not follow the pin: it is raised only when a dependency, a fix or a supported system needs a newer compiler. A security or correctness fix may raise it as far as the pin without asking, shown in its PR; any other raise is asked first. The `msrv` CI job stays.
- **Why:** The reasons shown: 1.98 is the first release with the compiler's fix (rust-lang/rust#157750). Few people are affected, because rustup installs our pinned compiler by itself. Firefox also raises its minimum only when some code needs it.
- **Supersedes:** rr-operator-msrv-192-1 (in part: the Rust version)
