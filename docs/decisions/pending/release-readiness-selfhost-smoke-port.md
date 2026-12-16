| Id | Date | Decision |
|---|---|---|
| rr-952-round1-triage-1 | 2026-12-16 | Operator: selfhost's smoke refuses a smoke port that something already answers on, found by an HTTP probe before the candidate boots, never by reading or comparing the port's text. [§](#rr-952-round1-triage-1--the-smoke-refuses-an-occupied-port-by-probing-it) |

### rr-952-round1-triage-1 — the smoke refuses an occupied port by probing it

- **Date:** 2026-12-16
- **Decided by:** operator
- **Status:** in force
- **Question:** A caller's `SELFHOST_SMOKE_PORT` can name a port the seat's own daemon answers on. proxd only warns when its HTTP bind fails, so the smoke would read the seat's 200 and pass a candidate it never reached. Should the smoke compare the port with 8645 and the seat's listen address, or guard another way?
- **Decision:** `smoke()` probes the smoke port with selfhost's existing `http_code` helper before it boots anything, and refuses when anything answers. No port text is read or compared. A layout row holds a listener on the smoke port and expects the refusal.
- **Why:** Comparing the port's text is a hand reader under the parser ban, and it missed spellings such as a leading zero. The probe refuses any occupant, the seat's daemon included.
- **Residual:** While the seat's daemon is down, a smoke on a free :8645 binds it for the seconds the smoke runs. Accepted, as a deviation in the PR, with no owed item.
- **Supersedes:** none
