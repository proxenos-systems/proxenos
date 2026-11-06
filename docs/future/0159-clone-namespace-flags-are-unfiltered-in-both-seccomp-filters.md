# future/0159 — `clone` namespace flags are unfiltered in both seccomp filters

> **Status:** Resolved
> **Kind:** defect
> **Severity:** minor
> **Resolved:** release-readiness/T13j (2026-11-03) — both Linux seccomp filters allow `clone`
> only without a `CLONE_NEW*` flag (mask `0x7E020000`), so a namespace request gets the `EPERM`
> `unshare` gets; fork and threads are unchanged. Container tier: moby's shape (a conditional
> `ALLOW`, not the `EPERM` rule proposed below, which libcontainer 0.6.0 would drop at load);
> in-guest: one rule on Filter A. Proved by a live probe in a container sandbox and splices on
> odin; the close text is the release-readiness PRD's T13j block.
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The
> container-tier profile's module doc says `unshare` and `setns` are denied as
> "namespace manipulation". But `clone` is allow-listed with no argument filter,
> so `clone(CLONE_NEWUSER | …)` reaches the same surface `unshare` would. The
> in-guest filter works the same way. `clone3`'s namespace-flag surface was
> deliberately closed with `ENOSYS`; `clone`'s was not. In the rootless
> container tier this lets a workload create nested user namespaces. That widens
> the kernel attack surface available to it, and the widely used default
> profiles filter it out.
> **Note:** Recorded 2026-09-28 from a security review of the sandbox and
> egress surfaces, run alongside that month's landscape review
> (`docs/architecture/landscape.md`). Severity is `minor` because a nested
> user namespace widens kernel surface without, by itself, granting host
> authority. Re-rank it if a reviewer reads the container tier's threat
> model differently.
> **Trigger:** The next change to either seccomp filter, and before the first
> public release.

## What is there

- **The module doc.** `crates/proxenos-sandbox/src/backend/seccomp.rs:17-20`
  reads: "`unshare`, `setns` — namespace manipulation; omitted (denied,
  EPERM) since Proxenos uses a flat allow-list rather than clone/unshare
  namespace-flag filtering."
- **`clone` has no argument filter.** At `:116`, `"clone"` appears in the
  allow-list with no argument condition, and the profile builds none anywhere.
- **`clone3` shows the intent.** `:80-88` gives it an explicit `ENOSYS` rule
  "keeping the clone3 namespace-flag surface closed". Closing that surface is
  already the stated intent; `clone` is the gap.
- **The in-guest filter is the same.**
  `crates/proxenos-agent-entrypoint/src/seccomp_filter.rs:441-448` inserts
  every present syscall with an empty rule vector, which "matches regardless
  of arguments".
- **The test does not cover it.** `default_profile_does_not_allow_keyctl`
  (`seccomp.rs:474`) asserts that `unshare` and `setns` are denied. No test
  asserts that `clone` with a `CLONE_NEW*` flag is refused.

## Shape of the fix

1. **Container tier (the OCI profile).** Keep `clone` allowed, and add an
   `EPERM` rule for a first argument with any `CLONE_NEW*` bit set: `NEWNS`,
   `NEWUTS`, `NEWIPC`, `NEWUSER`, `NEWPID`, `NEWNET` and `NEWCGROUP`. That is
   the mask `0x7E020000`, matched with `SCMP_CMP_MASKED_EQ`. This is the same
   condition moby's default profile (`profiles/seccomp/default.json`) applies
   to `clone` for callers without `CAP_SYS_ADMIN`. The argument-order swap on
   s390x is moot here, because the supported arches are x86_64 and aarch64.
2. **In-guest Filter A.** Build the same condition as a `SeccompRule` on
   `clone`.
3. **The doc.** Correct the module doc so it no longer implies that the flat
   list denies namespace creation.

This narrows the allow-list and adds no syscall. That still falls under
"adding a syscall is security-sensitive" (invariants §Sandboxing), so review
it as a seccomp change.

## Tests

- **Profile shape.** A table over each `CLONE_NEW*` bit, asserting an
  `EPERM` argument rule on `clone`.
- **Behaviour, privileged Linux lane.** Inside a sandbox,
  `clone(CLONE_NEWUSER)` returns `EPERM`, while a plain `fork` and
  `pthread_create` still succeed. `live_glibc_fork_pipeline_clone3` is the
  sibling watch-item.
- **Discrimination proof.** Drop the argument rule and the behavioural test
  fails.

## References

- ADR 0008: rootless by default.
- invariants §Sandboxing: the seccomp profile is an allow-list.
