# future/0144 — A guest kernel command line past 2048 bytes silently loses its mount tokens

> **Status:** Resolved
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
> **Resolved:** 0.27.1 (2026-09-24) — option 1: a guest command line longer
> than the kernel keeps (2,047 bytes, measured; 1,952 on Firecracker, which
> appends 95) is refused at create, typed `bad_request`, naming the byte
> count and `extra_env`; every recipe this crate builds is pinned to fit.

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

## Resolved (2026-09-24, `0.27.1`)

**What shipped.** Option 1, at the three existing call sites.
- `KERNEL_COMMAND_LINE_BYTES = 2048 - 1` sits beside the unchanged
  `MAX_KERNEL_CMDLINE_BYTES = 4096`. Its doc comment explains why there are
  two, and a const assertion keeps the kernel's the tighter.
- `check_kernel_cmdline_budget` refuses above the kernel's ceiling with
  `InvalidLimits` (→ `bad_request`; `InvalidSpec` since release-readiness T7c,
  2026-10-15, the same wire code), naming the byte count, the ceiling, and
  `extra_env` as the thing to trim.
- To measure a line on any host, the three backends' inline assembly moved
  into one cfg-free module, `backend/cmdline.rs`. Each `create` calls it, and
  `guest_kernel_cmdline()` composes the same calls for tests. No behaviour
  change: the AVF line it builds equals a live guest's `/proc/cmdline` byte
  for byte (`the_macos_vm_line_is_the_one_a_live_guest_booted`).

**Deviation: the ceiling is 2,047, not 2,048.** `COMMAND_LINE_SIZE` is the
kernel's buffer, and it includes the NUL. Measured on mac-dev (AVF, arm64)
with probe recipes padded to exact lengths:

| line sent | `/proc/cmdline` | trailing token |
|---|---|---|
| 1,120 B (baseline) | 1,120 B | `proxenos.tmpfs.0=/run/proxenos:16785408` |
| 2,047 B | 2,047 B | intact; tmpfs mounted at 16,392 KiB |
| 2,048 B | 2,047 B | `…:1678540`; tmpfs mounted at 1,640 KiB, no error |

So the hazard was reproduced: a 2,048-byte line silently shrank the guest's
run-dir tmpfs, and a longer one drops whole mount tokens.

**Firecracker, measured** on odin (x86_64, Firecracker v1.16.1, this
backend's device set: a read-only root drive + vsock), by booting the guest
kernel directly with `boot_args` of exact lengths and reading its
`Command line:` print. Firecracker appends 95 bytes of its own —
` pci=off root=/dev/vda ro virtio_mmio.device=4K@0xc0001000:5
virtio_mmio.device=4K@0xc0002000:6` — into a buffer of the same 2,047 bytes,
and on overflow refuses the VM rather than truncating:

| `boot_args` sent | result |
|---|---|
| 1,952 B | boots (1,952 + 95 = 2,047) |
| 1,953 B | `Cmdline(TooLarge)`, Firecracker exits 1 |
| 2,048 B | `Invalid cmdline capacity provided`, exits 1 |

So Firecracker never truncated silently, but a line between 1,953 and 2,047
bytes passed the daemon and failed later as an opaque VMM start error. The
Firecracker shape's ceiling is therefore 1,952
(`FIRECRACKER_APPENDED_CMDLINE_BYTES`, `GuestCmdlineShape::cmdline_ceiling`),
and every backend now refuses the same way, at create. HCS (x86_64) follows
from the boot protocol (`cmdline_size = COMMAND_LINE_SIZE - 1`); **it was
not measured live.**

**Headroom.** Across every built recipe — the three seeds, `hermes`, the
registered and interactive variants, each also with `--agent-brokering`, on
every backend shape and role realization with every channel wired — the
tightest line is the `claude-code` seed on Firecracker, 508 bytes under its
1,952-byte ceiling.

**2026-12-23, the harness image's drive.** The reserve of 95 bytes left out the
drive that a harness image adds (PR #701): Firecracker appends 35 bytes more for
it, so a line of 1,918 to 1,952 bytes passed the daemon and failed at the VMM
start. With an image the ceiling is now 1,917
(`FIRECRACKER_APPENDED_DRIVE_BYTES`). The headroom test counts
the image too: the tightest line is still that seed on Firecracker, 239 bytes under
1,917 (2026-12-24). Without the image it is 332 under 1,952, not 508: the lines have
grown since. Since the launch adds Claude Code's placeholder token, 179 bytes are
left with the image (2026-12-28), and by the same 60 bytes 272 without it (a sum,
not printed by a test). Since the `claude-code` recipe names its context window, 125
are left with the image (2026-12-29), and by the same 54 bytes 218 without it (a sum).

**Pins, each proved to discriminate:**
- `a_harness_images_drive_lowers_the_firecracker_ceiling` (on Firecracker 1,952
  passes and 1,953 is refused; with a harness image 1,917 and 1,918). Three
  changes fail it, 0 passed and 1 failed each: the 95 bytes dropped
  (`20261224-074911Z-3597761-000000`), the drive's 35 dropped
  (`20261224-074844Z-3591888-000000`), and the spec's image not seen
  (`20261224-074852Z-3593595-000000`).
- `create_counts_the_harness_images_drive_in_the_command_line_budget` (a create
  names those two ceilings in its refusal; Linux only). Three changes fail it,
  0/1 each: the 95 bytes dropped (`20261224-074920Z-3600312-000000`), the 35
  dropped (`20261224-074852Z-3593388-000000`), and the backend not passing the
  image on (`20261224-074901Z-3596152-000000`). The control for both pins:
  `20261224-074817Z-3583332-000000`, 4/0.
- `the_firecracker_ceiling_reserves_what_it_appends` (the two reserves are as long
  as the strings that Firecracker was measured to append). Until PR #1060 it also
  held the 1,952 and 1,953 cases. Two changes fail what is left of it, 0/1 each: the 95
  made 94 (`20261224-091236Z-6764-000000`) and the 35 made 34
  (`20261224-091242Z-7199-000000`). The control: `20261224-091206Z-5368-000000`, 1/0.
- `the_cmdline_ceiling_is_what_the_kernel_keeps` (2,047 passes, 2,048
  refused, the message names the count and `extra_env`): restoring the
  pre-fix 4,096 check fails it ("2048 is truncated").
- `every_built_recipe_fits_the_guest_kernel_command_line`: adding a 700-byte
  `extra_env` entry to the `claude-code` seed failed it ("guest kernel command
  line is 2054 bytes, over the kernel's 2047-byte ceiling"). Since PR #1060 it
  counts the harness image and its lower ceiling too. An entry 300 bytes longer fails only
  that part, 0/1 (`20261224-091247Z-7478-000000`): it is more than the 239
  bytes to spare with an image, and less than the 332 without one. The control:
  `20261224-091225Z-6262-000000`, 1/0. That run is older than the placeholder
  token: with it 300 bytes are too many for both, and only an entry of 180 to 272
  bytes fails the image part alone (126 to 218 since 2026-12-29, with the context
  window's entry). Proved again with an entry of 220 bytes
  (2026-12-28): it fails that part alone, 0/1 (`20261229-030706Z-26082-000000`);
  the control, this test and ten others: `20261229-030511Z-96042-000000`, 11/0.
  Those two runs are older than the context window's entry: with it 220 bytes are too
  many for both.

Option 3 (deliver `extra_env` over the control channel so the line carries
only fixed-size tokens) remains open as the structural fix; this item's
refusal composes with it.
