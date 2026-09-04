# future/0103 — devcontainer.json as a harness-recipe input

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. The salvageable half of an execution split the
> gortyn/phase-3 planning session rejected (2026-09-04, the PRD's
> §Considered alternatives): a harness sandbox does its own git, build and
> test — the daemon never models "a development operation" (Principle 17),
> and the credential question is answered per signature by the phase-3
> agent socket, not by moving execution one hop. What the split was reaching
> for is project-specific toolchain images. That is a RECIPE concern
> (v1.0/phase-4's harness recipes): a repo's `.devcontainer/devcontainer.json`
> — image, features, mounts, post-create — read as a recipe input so the
> sandbox's image matches the project instead of the base image, with the
> rest of the recipe (grants, network policy, the brokered sockets)
> unchanged and still daemon-owned. Image provenance follows the base-image
> rules (digest-pinned, SHA-256-validated where a VM tier unpacks it);
> `runArgs`, `privileged`, host-socket mounts and the like are refused, not
> honoured — a devcontainer file is an image description here, never an
> authority grant. Industry evidence that the harness belongs INSIDE the
> devcontainer, not beside it: Anthropic's own Claude Code reference
> devcontainer and GitHub Codespaces both run the agent as the container's
> tenant.
> **Trigger:** the first project whose toolchain the base image cannot carry,
> or an operator asking for a per-repo sandbox image.
