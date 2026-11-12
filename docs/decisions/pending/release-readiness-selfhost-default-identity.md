| Id | Date | Decision |
|---|---|---|
| rr-selfhost-default-identity-2 | 2026-11-10 | Spent. Arbiter: a Mac without the default identity gets no new identity check before the sign step; selfhost's existing sign failure is reworded instead, to say nothing was swapped and to give the three fixes (import the identity, name one the Mac holds, or `-` with its cost). It never falls back to ad-hoc. |
| rr-selfhost-default-identity-1 | 2026-11-10 | Spent. Arbiter: selfhost's default signing identity names the company's Developer ID without its team ID, keeping the `Developer ID Application:` prefix, so no team ID enters the repo. |
| rr-seat-versions-6 | 2026-11-10 | Spent. Operator: selfhost's macOS default becomes the company Developer ID, in a small PR into main, once the Mac seat in W2's scope has moved to it. Until it merges, every Mac update names `PROXD_SIGN_ID`; the day's bundle is not rebuilt. |
