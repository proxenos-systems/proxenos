| Id | Date | Decision |
|---|---|---|
| rr-source-archives-gate-1 | 2026-12-22 | Operator: every GitHub Release carries all four source archives itself and never links to an earlier release's, so a version and its source are deleted together; the builds CI makes on demand carry theirs, and those go when the builds do; four packaged Debian and Ubuntu tools may be used on the build machine; three points are added to counsel's review. [§](#rr-source-archives-gate-1--every-release-carries-its-own-source-archives) |

### rr-source-archives-gate-1 — every release carries its own source archives

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/72 publishes the source of the third-party software in the guest images and in the AppImage beside each bundle that carries it. Where do the archives go, and how long do they stay? May the release build use debsnap, pull-lp-source, python3-debian and python3-apt? Do the builds that CI makes on demand, on main and on branches, carry sources too? Are three points added to counsel's review?
- **Decision:** All four archives (the Linux guests, the macOS guest, the runtimes, the AppImage's libraries) are files of every GitHub Release. None is replaced by a link to an earlier release's archive, also when nothing changed, so deleting a release removes a version and its source together. On-demand builds of main and of branches carry their archives as well, from the same run and kept for the same number of days. The four tools may be used; they run only on the build machine, and none is shipped. Three points are added to counsel's review under t13/71.
- **Why:** The operator wanted the source to travel with the package, and not to host an archive on its own for as long as some other release needs it. Shown what comparable projects do and the archives' sizes, they chose a full set per release. Tagged releases are meant to stay up more or less indefinitely. The recommended route had reused an unchanged archive. On the other points they accepted the recommendations.
- **Supersedes:** rr-licence-texts-5 (in part: an archive is no longer reused when the manifest is identical)
