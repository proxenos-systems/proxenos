# Naming

The project is **Proxenos** (Greek πρόξενος — a citizen of one polis who
voluntarily hosted, represented, and advocated for visitors from another).
The metaphor encodes the platform's structural commitment: the daemon is
trusted by both parties and belongs to neither. See the top-level
[`README.md`](../README.md) for the longer etymology.

## Spelling

Apply these forms consistently. Pull-request reviewers should reject
deviations.

- **`Proxenos`** — prose, headers, titles, product naming. Title-case
  in narrative.
- **`proxenos`** — code identifiers, paths, crate names,
  lower-case contexts. URLs use the lower-case form.
- **`PROXENOS_`** — environment-variable prefix.
- **`proxd`** — daemon binary specifically (Unix-daemon convention,
  matching `sshd` / `dockerd`). Also `proxd-*` for daemon-bootstrap
  helpers — e.g. `/sbin/proxd-init`, the macOS shell trampoline that
  modprobes vsock then execs the agent entrypoint.
- **`proxenos-*`** — every workspace crate; all binaries except `proxd`;
  system components the daemon launches, e.g.
  `/sbin/proxenos-agent-entrypoint`.
- **`πρόξενος`** — acceptable in doc flavor (etymology notes, README
  intro), not in normative spec text.

Spellings explicitly **not** to use: `Proxenus`, `Proxeny`, `Proxenia`,
`Proxen`, or any other variant. The form is fixed.

## Historical name

Originally `project-solenoid` (working title chosen early in
development). Renamed to `proxenos` on **2026-05-24** between v1.0
phase-3 M.2 (architectural decisions) and M.3 (egress proxy
implementation). Old commits and pre-rename audit-log entries still
reference `solenoid-*`; those are historical and intentionally not
rewritten.
