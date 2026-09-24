# future/0139 — `enable` writes a relative Include that OpenSSH resolves against the passwd home

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. `proxenos-ssh enable` finds `~/.ssh` from
> `HOME` (`ssh_dir_from`, `crates/proxenos-ssh/src/enable.rs`) and writes
> `Include config.d/proxenos` — a RELATIVE path — into that directory's
> `config`. OpenSSH does not use `HOME`: it reads the default user config from
> the passwd entry's home, and resolves a relative `Include` in a user config
> against `~/.ssh`, again the passwd home. When the two differ, `enable`
> writes a config the client never reads by default, and a config handed over
> with `-F` includes the passwd home's `config.d/proxenos` — which may be a
> DIFFERENT seat's hook, carrying a different daemon's `IdentityAgent` door.
> Observed at gortyn/4.6 (2026-09-23): the scratch seat X ran `enable` under
> `HOME=~/m24/home` on the box whose passwd home belongs to the seat
> `odin-dev`, and X's "private" config named odin-dev's hook
> (`docs/prds/gortyn/results/M4.6-real-fleet.md` §Findings 4). Nothing signed
> through the wrong door there — the leg's agent path was given explicitly —
> but a user would not have been told.
> **Trigger:** the next change to `enable`'s include handling; or any
> supported deployment in which a daemon user's `HOME` is not its passwd home
> (a service manager that sets `HOME`, `sudo --preserve-env`, a container).
> **Related:** [future/0129](0129-a-moved-door-leaves-the-frozen-identityagent-line-pointing-at-nothing.md)
> (the other way the `IdentityAgent` line can point somewhere unintended),
> [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md) (P4-52).

## Remedies, smallest first

- **Refuse, or WARN, when `HOME` and the passwd home disagree**, naming both
  and the file each would reach.
- **Write the `Include` as an absolute path** to the directory `enable`
  actually wrote, so a config passed with `-F` reaches its own hook. This does
  not fix the default read (ssh still reads the passwd home's `config`), which
  is why the check above comes first.
