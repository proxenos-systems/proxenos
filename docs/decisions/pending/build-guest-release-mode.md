| Id | Date | Decision |
|---|---|---|
| rr-guest-rebuild-r2-1 | 2026-12-22 | Arbiter: a release build of a guest image uses Docker and refuses podman; in every build, packing stops when the root file system lacks what the last steps of its image make. [§](#rr-guest-rebuild-r2-1--a-release-build-of-a-guest-image-uses-docker) |

### rr-guest-rebuild-r2-1 — a release build of a guest image uses Docker

- **Date:** 2026-12-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** A draft of the rebuildable guest images (owed release-readiness/t9/163) was built with Docker and with podman 5.7.0 on hosted x86_64 runners. podman's images lacked what their last step makes, and podman reported success. May the promise name both engines?
- **Decision:** Docker only. The release mode refuses podman with a plain message, and every release job that builds a guest uses Docker. In both modes, and with any engine, packing stops when a file or link that the last steps of the image make is missing, the guest's init first. Ordinary builds keep the engine they take today.
- **Why:** The plan had set this answer before the reading. The images that came out wrong could not have started. What goes wrong inside podman is not known, and no text may name a cause. The price is that release jobs pull from Docker Hub, since our image copy serves podman only.
- **Supersedes:** none
