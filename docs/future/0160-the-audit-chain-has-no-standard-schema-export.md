# future/0160 — The audit chain has no standard-schema export

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. The only way to read the hash-chained audit
> log is the CLI (`query-audit`). There is no export in an open schema,
> neither OCSF nor OpenTelemetry logs, so an operator's existing security
> tooling cannot ingest Proxenos events. The export would be a read-only
> view: it changes no hash format, no kind, and no producer.
> **Note:** Recorded 2026-09-28 from a security review of the sandbox and
> egress surfaces, run alongside that month's landscape review
> (`docs/architecture/landscape.md`). The 2026-06-03 landscape pass had
> already called an export "cheap to add as a view".
> **Trigger:** The first user who needs the audit trail in a SIEM, or the
> first enterprise conversation, whichever comes first. If ADR 0033 is
> built first, build this alongside it: an off-box anchor and an off-box
> export share a sink.

## Scope

- **A mapping for each registered kind.** Each of the kinds in
  `REGISTERED_AUDIT_KINDS` (`crates/proxenos-audit/src/lib.rs`) maps to an
  OCSF class:

  | Kinds | OCSF class |
  |---|---|
  | `sandbox.*` | Process Activity |
  | `network.*` | Network Activity |
  | `capability.*` | Authorization or Config State Change |
  | `credential.*` / `handle.*` | Account Change or Authentication |
  | everything else | Base Event |

- **The requestor maps to `actor`.** A `FleetPeer` requestor maps to
  `actor.user` plus `device`.
- **Chain fields travel in `unmapped`.** The chain position and
  `entry_hash` go there, so a consumer can re-verify an exported range
  against `verify_chain`. This is a property a plain log export cannot
  offer.
- **Pull first, push later.** The pull path is
  `query-audit --format ocsf-jsonl`, reading from a cursor. An optional push
  to an OTLP logs endpoint comes afterwards, as a separate step. Pull on its
  own is the cheap first slice.
- **No credential material.** The payloads already carry none.

## Open questions

- Is the kind-to-class mapping table normative? It probably should be, and
  append-only like the kinds themselves.
- If push export is initiated by the daemon, it is daemon egress. Does it
  need a capability of its own?

## References

- ADR 0033 (off-box audit attestation, Draft).
- `future/0104`.
