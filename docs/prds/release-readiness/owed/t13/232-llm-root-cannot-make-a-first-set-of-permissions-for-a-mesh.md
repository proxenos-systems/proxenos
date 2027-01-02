# owed/release-readiness/t13/232 — LLM Root cannot make a first set of permissions for a mesh

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** None: grants are no condition of the hold on onboarding (`owed/release-readiness/t13/83`). Until it is
> built, SSH over the mesh needs, at the default setting, a request file that a computer makes (below).
> **Filed:** 2026-12-31 — split from `owed/release-readiness/t13/83`, point 1; number assigned by the orchestrator

## The gap

`t13/83` asked for three things on the phone: adding a member by its public identity, a first mesh, and default
grants. The first two are built. The third is not: every request that LLM Root makes itself leaves the grants as they
are (`grants` is the op `none`, `ios/ProxenosRoot/ProxenosRoot/Renewal.swift`, `prepared`).

So a person who wants to set which machine may do what needs a request file with grants. The desktop app's composer
makes only requests that touch no grants, and `mesh-root`, which can, ships in no download.

## Bounds

- Enforcement is `off` unless a machine's settings turn it on. At `off`, these still need a signed grant, so a mesh
  without a grant set does not have them:
  - SSH to another machine over the mesh (`serve_ssh`). At `audit` a member is let in and the missing grant is recorded.
  - SSH signing with a key that another machine holds (`serve_ssh_agent`), at every setting.
- A recipe that names a machine of the mesh starts only where enforcement is `on`.
- Not affected at `off`: the member list, the coordinator, and the use of models on other machines.
- LLM Root still reads, shows and signs a request file that carries grants.
- In LLM Root Beta such a file may add no machine and change no machine's keys, unless the phone has lost its member
  list (`owed/release-readiness/t14/10`).

## Candidate fix

A design first, then the build: which grants a new machine gets by default, how the phone shows them, and how the signed
set reaches the machines. rr-compose-q9-1 put this into the design for adding a machine. That was built without it.

Related: `owed/release-readiness/t13/83`, adding a member without its private keys; `owed/release-readiness/t13/234`,
what the README and the release text say about SSH; `owed/release-readiness/t13/235`, SSH between a tester's machines;
operator rulings rr-compose-path-1 and rr-compose-q9-1 (the rulings ledger).
