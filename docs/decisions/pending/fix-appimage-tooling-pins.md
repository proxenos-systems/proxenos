| Id | Date | Decision |
|---|---|---|
| rr-appimage-runtime-1 | 2026-12-21 | Operator: the AppImage ships upstream's dated type-2 runtime 20251108, pinned by sha256, not a copy we publish. [§](#rr-appimage-runtime-1--which-type-2-runtime-the-appimage-ships) |
| rr-packaging-plan-1 | 2026-12-21 | Operator: the AppImage repack invariant names the checked tooling the build fetches, not the copy tauri downloaded. [§](#rr-packaging-plan-1--the-appimage-repacks-tooling-in-the-invariants) |

### rr-appimage-runtime-1 — which type-2 runtime the AppImage ships

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** Every AppImage starts with a type-2 runtime that the build downloaded from upstream's moving `continuous` release. That URL cannot be pinned, because its bytes change. Should the build pin upstream's dated release 20251108, or a copy of today's `continuous` build published in a release of ours?
- **Decision:** Upstream's dated release 20251108, pinned by sha256.
- **Why:** It needs no copy published by us. The cost: it predates upstream's change that unpacks directories at mode 0700, so in extract-and-run mode the app's own files under `/tmp` are readable by that machine's other users.
- **Supersedes:** none

### rr-packaging-plan-1 — the AppImage repack's tooling in the invariants

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants said the AppImage is repacked with the `appimagetool` tauri downloaded. The fix for owed/release-readiness/t13/121 stops using that copy, so the sentence would be false. What should it say?
- **Decision:** That the repack uses the sha256-checked `appimagetool` and type-2 runtime the build fetches. Nothing else in the invariant changes: the repack stays a hard build step, and the build still asserts the type-2 runtime.
- **Why:** The runtime is part of every AppImage shipped, and tauri and its plugin download it and the other tools without a checksum.
- **Supersedes:** none
