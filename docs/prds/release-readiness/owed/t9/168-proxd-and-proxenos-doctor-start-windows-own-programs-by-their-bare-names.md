# owed/release-readiness/t9/168 — `proxd` and `proxenos-doctor` start Windows' own programs by their bare names

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** **The first signed Windows binary** (operator, 2026-12-22): fixed before it ships.
> **Filed:** 2026-12-22 — windows-helper, the local review round of `t9/156`'s fix

## The gap

On Windows two of our programs start a program of Windows by its name alone. Rust looks for such a name in the folder of the program that starts it first, so a file of that name beside it runs instead, as the person who runs it.

- `proxd` starts `icacls` when it unpacks a new guest image at startup (`crates/proxenos-sandbox/src/windows_guest_image.rs`, `grant_vm_worker_read`).
- `proxenos-doctor virtualization` starts `sc`, `systeminfo` and `whoami` (`crates/proxenos-doctor/src/main.rs`, `virtualization_windows`).

The helper did the same with `sc.exe` and `schtasks.exe` until `t9/156`'s fix. These four calls are all that a search for `Command::new` found outside tests.

The DLLs are open in the same way. Only the helper's `build.rs` sets the linker flag and the manifest, and only the helper's `main` limits later loads. `proxd`, `proxenos-ssh`, `proxenos-test-client` and `proxenos-doctor` have none of the three, so Windows looks beside them first for most DLLs they are linked to.

Why low: whoever can change the folder can also swap the program itself. What this adds is a file that only lies beside it, as in a download folder. Neither program needs administrator rights.

**2026-12-23: the programs are done in the code, the DLLs are open.** `proxd` and `proxenos-doctor` start the four by their full path, from the folder that Windows names, and the doctor no longer reads `SystemRoot`. `proxd` asks through `proxenos_hcs::system_dir`. The doctor asks through a second small function, `proxenos_ipc::system_dir`: it must start on a machine without HCS, and a dependency on `proxenos-hcs` can link it to an HCS DLL. The two become one with the DLL half, where the sentence of `invariants.md` that names the first is likely to change. The tests for it need Windows, and no run has shown yet that they catch the fault. The DLLs wait for `t9/167`: if that item is closed by shipping Microsoft's DLL beside our programs, a program that takes DLLs from the system folder only would not find it.

Whoever gives the doctor the linker flag also has to replace its test `the_doctor_is_not_linked_to_hcs`. The test plants a file under the name of an HCS DLL beside the doctor. With the flag Windows no longer looks there, so on a machine that has HCS the test would pass whatever the doctor is linked to. Reading the built program's imports would do.

When this merges, this item's row in `docs/security-posture.md` has to be narrowed to the DLLs, since it names the programs too.

## Bounds

- Read from the code, not tried.
- The Windows bundle holds `proxd.exe`, `proxenos-ssh.exe`, `proxenos-test-client.exe` and the helper. It does not hold `proxenos-doctor`, which a seat has only from a build of its own.
- An administrator who runs one of them elevated from such a folder gives the planted file those rights.

## Candidate fix

None of these is verified.

1. Start the four by their full path. `proxenos_hcs::system_dir` asks Windows for the folder, as the helper does. The doctor already builds a `System32` path a few lines below its first call, but from the `SystemRoot` variable, which an account can set for itself.
2. Give the other Windows programs the helper's linker settings and its call in `main`. First see that each still starts: with them a DLL beside the exe is no longer found.
