# future/0144 — A guest kernel command line past 2048 bytes silently loses its mount tokens

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** Not blocking today: the recipes that exist fit (the Hermes
> guest's `/proc/cmdline` is 1,233 bytes; S1's probe recipe 1,248). The
> kernel keeps 2048 bytes of command line on x86_64 and arm64, while the
> daemon's budget, `MAX_KERNEL_CMDLINE_BYTES`, is 4096. Between the two an
> over-long line is not refused: the kernel drops its TRAILING tokens, and on
> every backend those are the mount tokens. The sandbox boots without the
> operator's workspace or harness mount and says nothing. Every `extra_env`
> entry rides the command line on the VM tiers, so recipe authoring is what
> grows it.
> **Trigger:** a recipe within ~300 bytes of 2048 (measure `/proc/cmdline`
> in the guest), or any report of a mount that "did not appear".
> **Related:** `crates/proxenos-sandbox/src/backend/mod.rs` — the doc comment
> on `MAX_KERNEL_CMDLINE_BYTES` already records this hazard; this item makes
> it tracked. `harness-recipes.md` §`claude-code-subscription` (keep
> `extra_env` short).

## Why it was not fixed where it was found

The constant's own comment: the 4096 budget bounds attacker-influenced
growth and was deliberately set above the kernel's ceiling so that it could
not refuse a sandbox that boots today; tightening it to 2048 "would be a
behaviour change against working sandboxes rather than a defect fix." That
reasoning holds for the budget. It does not make the truncation acceptable.

Not reproduced: the S0 recon estimated a Claude Code dev recipe at ~1,363
bytes (216 base + ~53 per env entry + ~45 per mount), leaving ~680 bytes, and
the demo measured 1,233. Nobody has built a line past 2048 and watched the
mounts vanish.

## Options, none chosen

1. **Refuse at 2048 per architecture** (`check_kernel_cmdline_budget` with
   the real ceiling), with an error naming the byte count and the env entries
   as the thing to trim. Loud, and a behaviour change only for a sandbox that
   is already silently broken.
2. **Put the mount tokens first**, so truncation eats env entries instead —
   still silent, but the failure moves to something the harness can notice.
3. **Move env off the command line**: deliver `extra_env` over the control
   channel after the handshake (the `CredentialEnv` frame's precedent), so
   the command line carries only fixed-size tokens.

(1) is the minimum and composes with (3).
