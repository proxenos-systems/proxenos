# future/0167 — Security config changes are not direction-gated

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. Whoever can write `<state_dir>/config.toml` can
> loosen the seat's security settings as easily as tighten them: the grant
> posture (`[grants] enforce`, `on` → `audit` or `off`) and, from
> gortyn/phase-6, the runtime-approval keys (`[approval] timeout_secs`,
> `steal_focus`). A loosening needs no approval. The effective grant posture
> is recorded at every boot by `grant.posture_resolved`, including `off`;
> approval settings appear on subsequent applicable approval rows, not on a
> config-change event. Raised by the operator at the
> gortyn/phase-6 planning (2026-09-29), who asked whether changing the
> approval timeout should need admin rights or a human in the loop; the
> ruling was to keep the existing file boundary plus audit for that phase,
> and to record the direction-gated design here.
> **Trigger:** the live factor channel (a trusted display that can answer a
> seat's request), or a second person with write access to one seat's state
> directory, or the first posture downgrade nobody meant to make.
> **Related:** [ADR 0034](../decisions/0034-runtime-human-approval.md)
> (decision 5's asymmetry), `docs/prds/gortyn/phase-6-touch-approval.md`
> (decision 6), `docs/architecture/invariants.md` §Control-plane app +
> distribution (the one sanctioned config file).

## Why the file boundary is enough for now

On a single-user Mac, the account that can edit `config.toml` can also talk to
its own ssh-agent directly and sign without any grant or touch. Gating the
file alone would put a lock on one door of a house whose owner holds every
key. What the gortyn/phase-6 rows buy is legibility when an approval is
evaluated: applicable rows carry the effective timeout and focus setting.
An edit followed by no such request produces no approval-settings record;
posture itself is recorded separately on every boot (`invariants.md`'s
`grant.posture_resolved` rule). Neither record approves a loosening.

## The shape, when it is built

Direction-gated, after ADR 0034 decision 5 ("a screenless factor may set a
suppression; only a trusted display may lift one"):
- a change that TIGHTENS applies locally, as today: arming `on`, a recipe axis
  back to `deny`;
- a change that LOOSENS needs a trusted-display approval (the phone): `on` →
  `audit` or `off`, and anything else that widens what runs without a human.

Open for that design:
- **Which direction a knob points is not always obvious.** A longer approval
  timeout gives an absent human more time to answer but holds the asking
  agent longer; a shorter one refuses faster. Each key needs its direction
  stated, or it is not gated.
- **Where the gate sits.** Posture is read at startup only
  (`daemon/src/ssh.rs:279-280`), so the gate is either at the write (an app or
  CLI path that asks the phone before writing) or at the read (proxd refusing
  to start looser than its last approved state, which needs that state kept
  somewhere a local writer cannot also rewrite).
- **Recovery.** A seat whose phone is lost must still be able to tighten, and
  must have a documented way back from a wedged loosening.
