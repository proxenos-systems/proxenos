| Id | Date | Decision |
|---|---|---|
| rr-lens-hook-pin-1 | 2026-12-16 | Spent. Arbiter: corrected rr-windows-package-unzip-1 to four steps, the toolchain canary's included, and set the version, v2.90.19: the first release with the `7z` path, while v2.91.1 would also move protoc to 37.0. The Linux steps and the cargo-nextest step keep their pins. |
| rr-windows-package-unzip-1 | 2026-12-16 | Spent. Arbiter: the Windows package job failed because GitHub's hosted Windows image no longer has `unzip` on its PATH, so a rerun would fail the same way. The pin of `taiki-e/install-action` moves where a hosted Windows job installs protoc, to a release at least three days old that falls back to `7z`, with the action's own diff read first. |
