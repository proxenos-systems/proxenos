# owed/release-readiness/t9/156 — `install-service` trusts the folder it is run from

> **Status:** Owed
> **Kind:** hardening
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **The first published Windows build, signed or not** (operator, 2026-12-21, wider since 2026-12-23): fixed before it ships. Every published Windows build that contains the helper has it signed, a beta included. On a Windows seat with a standard user, an administrator who runs `install-service` from a folder that user can change gives them a path to SYSTEM.
> **Filed:** 2026-12-22 — windows-helper, what `t9/20`'s fix leaves

## The gap

`proxenos-hcs-helper install-service` runs as administrator from wherever the administrator started it, such as a download or a shared folder. Until 2026-12-23 nothing checked who else can change that folder. A user who can may decide what runs with administrator or LocalSystem rights, or, in the last of these ways, with the rights of the person who ran the command. There were four ways, and three are open. Code for the second and the last was written on 2026-12-23; they count as open here until the runs that prove it are cited:

- **Swap the helper before the install.** The administrator then starts the user's program.
- **Swap the helper during the install.** The copy is read from the exe's path, not from the running program, so another file can be copied into Program Files and registered as the service.
- **Plant a file beside it: closed in the code on 2026-12-22,** with the proof below. `sc.exe` and `schtasks.exe` are started by their full path. Windows takes the DLLs the exe is linked to from its system folder, a `<exe>.local` or `<exe>.manifest` beside the exe redirects none of them, and `main` first limits DLLs loaded later by name to the same folder.
- **Change the `proxd.exe` that the logon task starts.** `install-daemon-task` registers it where it lies and copies nothing: the one beside the helper, or the one that `--proxd` names by its full path. A user who can change it, its folder or a folder above it, before or after the command, has their program run at every logon as the person who ran the command, without administrator rights.

**The proof for the planted files** is PR #1027's cited batch of 2026-12-22, on a Windows 11 box without admin rights, suite `discriminate-package`, with the code of `cc901fc3dbdf7d99090cab5e14e7c922aa420e54` and predictions frozen before the run. The control of each test passed. Each splice is MET, 1 run, 1 failed, on its predicted line: `sc.exe` by its bare name `20261223-053148Z-20212-000000` and `schtasks.exe` `20261223-053152Z-13860-000000`, both `windows_programs_are_started_from_the_system_folder`; no linker flag `20261223-053155Z-12308-000000`, `a_dll_planted_beside_the_helper_is_not_loaded`; no embedded manifest `20261223-053206Z-6140-000000`, `a_local_file_beside_the_helper_redirects_no_dll`, `20261223-053210Z-10028-000000`, `a_local_folder_beside_the_helper_redirects_no_dll`, and `20261223-053214Z-31136-000000`, `a_manifest_beside_the_helper_redirects_no_dll`; the limit for later loads does nothing `20261223-053200Z-20544-000000`, `a_planted_dll_is_not_found_after_the_call`; `main` does not set it `20261223-053217Z-776-000000`, `a_dll_loaded_by_name_comes_from_the_system_folder`. In the same batch, `t9/20`'s failed-copy test, stricter since that PR: `20261223-053202Z-5880-000000`, `a_failed_copy_describes_no_service`.

Why medium: as for `t9/20`, on a seat with a standard user this is a step from that user to SYSTEM.

## Bounds

- The user must be able to change that folder, the exe or a folder above it, and an administrator must run the install from there. For the logon task, the user must be able to change the `proxd.exe` that it starts, its folder or a folder above it, and someone must run `install-daemon-task` with that file, beside the helper or named with `--proxd`; whether Windows asks for administrator rights for that is not measured.
- `t9/20`'s fix closes the lasting half: the service runs a copy in `C:\Program Files\Proxenos`, so changing the first folder after the install changes nothing. Before it, every later start of the service was exposed. This holds for the service only: the logon task runs `proxd.exe` from where it lies, with or without `--proxd`, so one that is changed there after `install-daemon-task` runs at the next logon.
- Until 2026-12-23 a `--proxd` that is not a full path was registered as it was typed. Microsoft's page for `schtasks /create` says that a program without a path is taken to be in the `System32` folder, so with a bare file name the task would not have started the file that was meant. A relative path that names a folder depended on the folder that the task starts in. Neither was tried.
- The refusals that both commands got on 2026-12-23 are one look, when the command runs. Not seen: a `proxd.exe` that somebody changed before they lost the right to change it; a file or folder that they opened before that; a helper that is swapped between its start and the moment it opens itself, if whoever did it has given up every right to the file and the folders by then; other files that already lie beside `proxd.exe`; and a task that is registered already: a later run looks at the `proxd.exe` it is given then, and if it refuses, the old task stays. Nor an account that may write past every access list because it holds the right to restore files (Microsoft's page on privilege constants, `SeRestorePrivilege`; not tried).
- A disk that can be taken out: whoever puts another in its place, under the same drive letter, decides what the logon task starts. A `proxd.exe` on such a disk is not refused, because Windows may report an external disk as a fixed one (not measured).
- Refused although nobody else can change the program (read, not measured): one whose access list names `OWNER RIGHTS`, although its owner is admitted.
- A release build of the same code, run once by hand in its console form with admin rights, created, started and stopped one VM. About 5 seconds after the VM's start it had 23 DLLs loaded, all from the Windows system folder: one look, not a record of the whole run. Not measured: the installed service as LocalSystem with the DLL settings, and what `install-service` loads.
- `uninstall-service` needs the same rights, and the README's update steps run it, so a swapped helper reaches it too.
- An administrator can turn redirection back on for the whole machine: by `<exe>.local` (`DevOverrideEnable`) or by `<exe>.manifest` (`PreferExternalManifest`). A DLL that is loaded by its full path, or with search flags of its own, is not limited.
- The linker settings are for Microsoft's linker (`build.rs`). A helper built for a `windows-gnu` target, the local cross-check's, has none of them: Windows still looks beside it first for the DLLs it is linked to.
- The README tells the administrator to make sure that nobody else can change the folder. Until 2026-12-23 nothing enforced it.
- A helper that was swapped before it starts cannot check itself: the program that runs is the user's. The swap during the install can be narrowed from inside the helper.

## Candidate fix

None of these is verified. The item closes when each of these is closed or accepted by name, with a test for each part that code closes.

1. **The swap during the install:** refuse when the exe, its folder or a folder above it lets a non-administrator write, delete or take ownership. This reads permissions, which `t9/20`'s fix avoided on purpose, and it is a new refusal.
2. **The swap before the start:** accepted by the operator on the README's instruction alone, and on condition that the released helper itself is signed (2026-12-23), since only something outside the helper could vouch for it. The helper asks for no rights itself, so an elevated prompt shows no publisher when the helper is started there. Once the helper is signed, the README can say how to look at its signature first.
3. **The `proxd.exe` of the logon task:** register a copy in a folder that standard users cannot change, as the service does, or refuse one that they can change. Either needs the full path first. Requiring `--proxd` closes only the case of a planted file beside the helper.
