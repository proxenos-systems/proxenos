# owed/release-readiness/t9/168 — `proxd` and `proxenos-doctor` start Windows' own programs by their bare names

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** **The first published Windows build, signed or not** (operator, 2026-12-23): fixed before it ships.
> **Filed:** 2026-12-22 — windows-helper, the local review round of `t9/156`'s fix

## The gap

On Windows two of our programs start a program of Windows by its name alone. Rust looks for such a name in the folder of the program that starts it first, so a file of that name beside it runs instead, as the person who runs it.

- `proxd` starts `icacls` when it unpacks a new guest image at startup (`crates/proxenos-sandbox/src/windows_guest_image.rs`, `grant_vm_worker_read`).
- `proxenos-doctor virtualization` starts `sc`, `systeminfo` and `whoami` (`crates/proxenos-doctor/src/main.rs`, `virtualization_windows`).

The helper did the same with `sc.exe` and `schtasks.exe` until `t9/156`'s fix. These four calls are all that a search for `Command::new` found outside tests.

The DLLs were open in the same way. Only the helper's `build.rs` set the linker flag and the manifest, and only the helper's `main` limited later loads. `proxd`, `proxenos-ssh`, `proxenos-test-client` and `proxenos-doctor` had none of the three, so Windows looked beside them first for most DLLs they are linked to.

Why low: whoever can change the folder can also swap the program itself. What this adds is a file that only lies beside it, as in a download folder. Neither program needs administrator rights.

**2026-12-23: the programs are done.** `proxd` and `proxenos-doctor` start the four by their full path, from the folder that Windows names, and the doctor no longer reads `SystemRoot`. Five Windows tests pin it, and runs on Windows have shown that they catch the fault (below).

**2026-12-23: the DLLs are done in the code; the runs to cite are still to come.** All five programs get the linker flag and the manifest from one shared file, `crates/proxenos-ipc/windows_link_args.rs`, and the first statement of each `main` is `proxenos_ipc::load_dlls_from_system_dir_only`. If Windows refuses that call, the program stops. That function and `system_dir` now have one home, `proxenos-ipc`, for all five: the doctor must start on a machine without HCS, and a dependency on `proxenos-hcs` can link it to an HCS DLL. The DLLs had waited for `t9/167`, which does not ship Microsoft's DLL beside our programs.

The tests start each program beside files that are no DLLs: under the name of every DLL in the system folder, and with a `<exe>.local` file, a `<exe>.local` folder and a `<exe>.manifest` that point at one. A DLL loaded by its name while the program runs is tried on four of the five. `proxenos-ssh` gives such a check nothing to see, so a test reads in its source that the call comes first. `host_door_pipe_e2e` waits until a real `proxd` with the mesh on has WMI's answer to its question for the default route, since WMI loads DLLs of its own. Where WMI refuses the same question from PowerShell, the test skips that check, but in CI it fails. `the_doctor_is_not_linked_to_hcs` now reads the built program's imports: it had planted a file under an HCS DLL's name, where Windows no longer looks. The runs to come include the helper's own tests, since they now use the rig that all five share; `t9/156`'s runs are of their earlier form.

**Their first run in CI, 2026-12-23, found a way past the flag.** Beside a planted `cryptbase.dll`, `proxd` did not start. It is linked to `SystemFunction036` of `advapi32.dll`, through `getrandom` 0.2, and that DLL hands the function on to `cryptbase.dll` (Microsoft's `dumpbin /EXPORTS` shows it). Windows loads that one before `main` too, and took it from `proxd`'s own folder. Now `advapi32.dll` waits for its first use, and `main` loads `cryptbase.dll` from the system folder right after its first call, so that a missing one ends the start with an error. On a Windows machine without administrator rights the five tests of `proxd` then passed; without the late load the one with every name planted failed and named the file again. Those runs are not cited. The other four programs passed in CI as they were.

**The programs' runs, 2026-12-23,** on a Windows machine that has HCS, at `2f37f6a69bee4919efd47a8a83b99ab7d39dead0`, without administrator rights, each through panoptest's `discriminate-package`. As the code is, all five tests pass (VIOLATED 1/1 each): `icacls_is_started_from_the_system_folder` (20261223-190151Z-25136-000000), `a_program_planted_beside_the_doctor_is_not_started` (20261223-190153Z-25388-000000), `the_system_folder_is_not_taken_from_a_variable` (20261223-190159Z-28316-000000), `the_doctor_is_not_linked_to_hcs` (20261223-190201Z-4272-000000) and `it_is_the_folder_that_proxenos_hcs_names` (20261223-190208Z-18336-000000). The last compared two functions that are one now; `it_is_absolute_and_holds_the_windows_programs` stands in its place, not run on Windows yet. The fourth had its earlier form.

With one fault at a time put into the code, the test for it fails (MET 0/1 each). `icacls` by its bare name in `proxd`: the first test (20261223-190209Z-31700-000000). `sc`, `systeminfo` or `whoami` by its bare name in the doctor: the second (20261223-190218Z-25448-000000, 20261223-190226Z-21612-000000, 20261223-190229Z-26348-000000). `SystemRoot` read again, by the doctor or by `proxenos_ipc::system_dir`: the third (20261223-190238Z-10772-000000, 20261223-190241Z-20416-000000). The doctor linked to an HCS DLL again: the fourth (20261223-190249Z-22328-000000). It ended at once with 0xC000012F and wrote no report. With nothing planted under an HCS DLL's name it did start (the second test, VIOLATED 1/1, 20261223-190257Z-14052-000000). The Windows folder in place of the system folder: the fifth (20261223-190246Z-23336-000000).

## Bounds

- The DLLs: the programs' runs above show nothing about that half.
- Two things are outside the rule: a DLL loaded by its full path or with search flags of its own, and a machine on which an administrator has turned `<exe>.local` or `<exe>.manifest` redirection back on.
- The linker flag alone does not cover a DLL that a linked DLL hands a function on to, as `advapi32.dll` does to `cryptbase.dll`. `proxd` needed the late load for that. For all five programs the test with every name planted is there to fail when another such DLL comes in, as far as `--help` loads it: no command runs there.
- With the rule a copy of `VCRUNTIME140.dll` beside a program does not help (`t9/167`).
- The runs do not show that a real program beside ours ran before the fix: the tests plant files that are no programs, and for `proxd` the test reads only the name that it would start.
- Nor do they show that the doctor starts on a machine without HCS: the one they ran on has it.
- The Windows bundle holds `proxd.exe`, `proxenos-ssh.exe`, `proxenos-test-client.exe` and the helper. It does not hold `proxenos-doctor`, which a seat has only from a build of its own.
- An administrator who runs one of them elevated from such a folder gives the planted file those rights.

## Candidate fix

Both are done in the code. The runs for the second are still to come.

1. Start the four by their full path. **Done in the code on 2026-12-23,** see the note above.
2. Give the other Windows programs the helper's linker settings and its call in `main`. **Done in the code on 2026-12-23.** That each still starts is what the runs have to show.
