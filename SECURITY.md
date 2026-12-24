# Security Policy

## Supported versions

Proxenos is pre-1.0 (`0.x`). Security fixes land on `main`; there is no
back-port channel yet. Pin to a commit and update forward.

## Reporting a vulnerability

**Please report security issues privately — do not open a public issue or PR.**

- Preferred: GitHub private vulnerability reporting.
- Email: `security@proxenos.systems`

Include a description, the affected component, reproduction steps, and impact.
We aim to acknowledge within a few business days and to coordinate disclosure
within **90 days** — sooner for actively-exploited issues.

## Scope

Proxenos is a security substrate; the highest-priority surfaces are:

- the daemon trusted computing base (`proxenos-daemon`, `proxenos-kernel`);
- sandbox isolation (`proxenos-sandbox`: seccomp / Landlock / cgroups /
  namespaces, the AVF backend, and the per-sandbox control channel);
- the capability and credential subsystems (`proxenos-capabilities`,
  `proxenos-credentials`).

A sandbox escape, a capability-mediation bypass, a credential-broker leak, or an
audit-chain forgery are the bug classes we most want to hear about.

What Proxenos protects, and what it does not, is described in
[`docs/threat-model.md`](docs/threat-model.md).

Known open security items, other than denial of service and address disclosure,
that are accepted for now are named in
[`docs/security-posture.md`](docs/security-posture.md).
