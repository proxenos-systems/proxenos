# T7h — the AppArmor profile for proxd (future/0278), Ubuntu 26.04.1 VM, 2026-10-21

Measurement on a throwaway Hyper-V VM: Ubuntu 26.04.1 LTS, kernel 7.0.0-38-generic, AppArmor 5.0.2,
`kernel.apparmor_restrict_unprivileged_userns=1` and `…_unprivileged_unconfined=1` (stock), nested
virtualization on (`/dev/kvm`). proxd ran rootless as a `systemd-run --user` unit from the AppImage
stable path `~/.local/share/proxenos/bin/proxd` with `PROXENOS_SKIP_BACKEND_DOCTOR=1` (the Server VM
has no Secret Service; no arm uses a credential). The base image was built from the tree (docker);
the Firecracker guest is main run 39573426865's artifact (sha256 `51b30724…c482f2`); the VMM is
v1.16.2 from `assets/firecracker-vmm/fetch.sh`. Debug builds.

- `pre-code/`: main `5d5793ca` binaries. Arms F (default virtualized create, key off, unprofiled),
  C1 (container tier, key on, unprofiled), control (sysctl 0), C2 (a draft profile loaded), the
  in-container capability check, and Q2 (the label survives a temp + rename replace). The draft
  profile there (`method/proxd.apparmor`) predates the shipped one: `abi <abi/5.0>` and `@{HOME}`.
- `head/`: an earlier head of the change (before the review rounds; its hint text predates the
  approved wording). F-h, C1-h, the load with the two printed lines, C2-h,
  Firecracker under the profile, C3 (a libcontainer failure under the profile) and its unprofiled
  pair.

- `final-head/`: the PR's final code head `9ff1983e` (debug, proxd sha256 `9a17eeab…`). The same arms
  as `head/` with the approved texts, plus Q-link: proxd exec'd through a symlinked state dir. With the
  shipped profile (resolved path) it reads `proxd (unconfined)`; with a profile naming ONLY the link
  path it reads `unconfined`. So AppArmor attaches by the resolved path, which is what the app's
  canonical fill relies on.

**Instrument note: the fill was emulated.** In `head/` and `final-head/`, the filled profile at
`~/.local/share/proxenos/apparmor/proxd` was made by one `sed` line (`method/10-head-arms.sh`, `final-head/method/11-final-head-arms.sh`)
applying the app's fill rule (the marker line becomes `@{proxd_paths}+="<stable path>"`) to the
shipped `assets/apparmor/proxd`. The app's own code (`deploy_bundled_copies` /
`apparmor_profile_for`) did not write it: no AppImage was built or launched on the VM (no desktop).
That code is covered by its unit tests and the verifier's splices.

Kernel lines are from `journalctl -k`; a `kern 30` window in `head/` can repeat the previous arm's
lines (C2-h shows C1-h's two lines from seconds earlier; no new line after the load).
