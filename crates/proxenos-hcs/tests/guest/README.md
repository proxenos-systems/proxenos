# proxenos-hcs smoke-test guest

A **throwaway** Linux guest for the M12.2 binding smoke test
(`tests/integration/hcs_smoke.rs`) — NOT the production guest image (that is
M12.4, a Debian-trixie build). It is a single static `/init` packed as a
single-file initramfs that **connects out** to the host on vsock port 52000
(the production host-listen direction), sends a marker the host asserts on, then
powers off.

## Build the initramfs (on a Linux box / WSL)

```sh
./build-initramfs.sh        # -> out/initramfs.cpio.gz (+ out/init)
```

Needs only `gcc` + `python3`. The static `/init` works on any guest kernel with
`hv_sock` built in.

## Get a kernel

Any `x86_64` kernel with the hv_sock config delta built in:

```
CONFIG_HYPERV=y  CONFIG_HYPERVISOR_GUEST=y  CONFIG_PARAVIRT=y
CONFIG_VSOCKETS=y  CONFIG_HYPERV_VSOCKETS=y           # the hv_sock transport
CONFIG_SERIAL_8250=y  CONFIG_SERIAL_8250_CONSOLE=y    # COM0 console
CONFIG_BLK_DEV_INITRD=y  CONFIG_RD_GZIP=y  CONFIG_DEVTMPFS=y  CONFIG_DEVTMPFS_MOUNT=y
```

The **WSL2 kernel already ships `CONFIG_HYPERV_VSOCKETS=y`** (the spike's Stage A
booted with it), so the simplest path is to copy the WSL2 kernel image (it ships
with the WSL package, e.g. under `%ProgramFiles%\WSL\tools\kernel`). Otherwise
build `linux` from source with the delta above.

## Stage on the Windows host (Mjolnir) and run

`HcsCreateComputeSystem` needs an **elevated** token, and the per-VM worker
virtual account (`NT VIRTUAL MACHINE\Virtual Machines`, `S-1-5-83-0`) needs
read+execute on the kernel + initrd along a traversable path. Stage under
`C:\Users\Public\…` and grant the worker account:

```powershell
icacls C:\Users\Public\proxenos-hcs-smoke\kernel        /grant "*S-1-5-83-0:(RX)"
icacls C:\Users\Public\proxenos-hcs-smoke\initramfs.cpio.gz /grant "*S-1-5-83-0:(RX)"
```

Then run the opt-in test from an **elevated** shell:

```powershell
$env:PROXENOS_RUN_WINDOWS_HCS_TESTS = "1"
$env:PROXENOS_HCS_SMOKE_KERNEL = "C:\Users\Public\proxenos-hcs-smoke\kernel"
$env:PROXENOS_HCS_SMOKE_INITRD = "C:\Users\Public\proxenos-hcs-smoke\initramfs.cpio.gz"
cargo nextest run -p proxenos-hcs   # the env-gated smoke test runs in serial-sandboxes
```

(Unset / not-elevated runs are skipped or fail loudly; they never green-falsely.)
