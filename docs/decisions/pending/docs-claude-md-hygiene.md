| Id | Date | Decision |
|---|---|---|
| rr-claude-md-hygiene-1 | 2026-12-07 | Operator: CLAUDE.md's discrimination-proof bullet says Linux-only pins run on a native-Linux devbox instead of naming one seat, part of the pre-public pass that keeps live fleet detail out of CLAUDE.md. [§](#rr-claude-md-hygiene-1--linux-only-pins-run-on-a-native-linux-devbox) |

### rr-claude-md-hygiene-1 — Linux-only pins run on a native-Linux devbox

- **Date:** 2026-12-07
- **Decided by:** operator
- **Status:** in force
- **Question:** The pre-public pass over CLAUDE.md changed the discrimination-proof bullet's "(Linux-only pins: on odin)", text approved under rr-panoptest-process-3, to "(Linux-only pins: on a native-Linux devbox)". Revert to the seat name, or keep the change and record it?
- **Decision:** Keep the change. CLAUDE.md names the kind of box, a native-Linux devbox, not a seat; `tools/fleet/README.md` says which seats that is. The rest of rr-panoptest-process-3 is unchanged.
- **Why:** CLAUDE.md loads into every session and goes public, so it names no fleet seat. The fleet README is where seat detail lives.
- **Supersedes:** rr-panoptest-process-3 (in part: the box named for Linux-only pins)
