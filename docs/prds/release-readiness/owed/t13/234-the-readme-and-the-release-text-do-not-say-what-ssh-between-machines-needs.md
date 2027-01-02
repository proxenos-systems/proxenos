# owed/release-readiness/t13/234 — the README and the release text do not say what SSH between machines needs

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE:** before the first public release, the README and the release text say what SSH over
> the mesh and SSH signing with another machine's key need.
> **Filed:** 2027-01-01 — split from `owed/release-readiness/t13/232`, whose Blocking line held this sentence; number assigned by the orchestrator

## The gap

`README.md` says that stock `ssh` reaches a machine through the mesh, that enforcement is off by default, and that with
enforcement turned on each signature is checked against grants that the phone has signed. A reader takes from it that
with the default settings neither needs a grant. Both do:

- **SSH to another machine over the mesh.** The target must have `serve_ssh` turned on. At the default setting (`off`)
  and at `on` it also needs a signed grant; at `audit` a member is let in and the missing grant is recorded.
- **SSH signing with a key that another machine holds.** That machine must have `serve_ssh_agent` turned on, and a
  signed grant is needed at every setting.

Neither the desktop app nor LLM Root can prepare such a grant yet (`owed/release-readiness/t13/232`).

## Bounds

- Not affected: signing with a key that the same machine holds; the use of models on other machines, which needs no
  grant.
- The words for beta testers are in `docs/beta/README.md`.

## Candidate fix

One sentence for each of the two in the README, at "It carries SSH across your fleet" and in "Fleet SSH and approvals",
and the same in the text of the first public release. If t13/232 is built by then, the words say how to make the grant
on the phone.
