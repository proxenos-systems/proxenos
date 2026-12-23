# owed/release-readiness/t9/156 — `install-service` trusts the folder it is run from

> **Status:** Owed
> **Kind:** hardening
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **The first signed Windows binary** (operator, 2026-12-21): fixed before it ships. On a Windows seat with a standard user, an administrator who runs `install-service` from a folder that user can change gives them a path to SYSTEM.
> **Filed:** 2026-12-22 — windows-helper, what `t9/20`'s fix leaves

## The gap

`proxenos-hcs-helper install-service` runs as administrator from wherever the administrator started it, such as a download or a shared folder. Nothing checks who else can change that folder. A user who can may decide what runs with administrator or LocalSystem rights, or, in the last of these ways, with the rights of the person who ran the command. There were four ways, and three are open:

- **Swap the helper before the install.** The administrator then starts the user's program.
- **Swap the helper during the install.** The copy is read from the exe's path, not from the running program, so another file can be copied into Program Files and registered as the service.
- **Plant a file beside it: closed in the code on 2026-12-22.** `sc.exe` and `schtasks.exe` are started by their full path. Windows takes the DLLs the exe is linked to from its system folder, a `<exe>.local` or `<exe>.manifest` beside the exe redirects none of them, and `main` first limits DLLs loaded later by name to the same folder.
- **Change the `proxd.exe` that the logon task starts.** `install-daemon-task` registers it where it lies and copies nothing: the one beside the helper, or the one that `--proxd` names by its full path. A user who can change it, its folder or a folder above it, before or after the command, has their program run at every logon as the person who ran the command, without administrator rights.

Why medium: as for `t9/20`, on a seat with a standard user this is a step from that user to SYSTEM.

## Bounds

- The user must be able to change that folder, the exe or a folder above it, and an administrator must run the install from there. For the logon task, the user must be able to change the `proxd.exe` that it starts, its folder or a folder above it, and someone must run `install-daemon-task` with that file, beside the helper or named with `--proxd`; whether Windows asks for administrator rights for that is not measured.
- `t9/20`'s fix closes the lasting half: the service runs a copy in `C:\Program Files\Proxenos`, so changing the first folder after the install changes nothing. Before it, every later start of the service was exposed. This holds for the service only: the logon task runs `proxd.exe` from where it lies, with or without `--proxd`, so one that is changed there after `install-daemon-task` runs at the next logon.
- A `--proxd` that is not a full path is registered as it was typed, without its folder. Microsoft's page for `schtasks /create` says that a program without a path is taken to be in the `System32` folder, so with a bare file name the task would not start the file that was meant. Read, not tried.
- `uninstall-service` needs the same rights, and the README's update steps run it, so a swapped helper reaches it too.
- An administrator can turn redirection back on for the whole machine: by `<exe>.local` (`DevOverrideEnable`) or by `<exe>.manifest` (`PreferExternalManifest`). A DLL that is loaded by its full path, or with search flags of its own, is not limited.
- The linker settings are for Microsoft's linker (`build.rs`). A helper built for a `windows-gnu` target, the local cross-check's, has none of them: Windows still looks beside it first for the DLLs it is linked to.
- Today the README and the doc of `install_service` tell the administrator to make sure that nobody else can change the folder. Nothing enforces it.
- A helper that was swapped before it starts cannot check itself: the program that runs is the user's. The swap during the install can be narrowed from inside the helper.

## Candidate fix

None of these is verified. The item closes when each of these is closed or accepted by name, with a test for each part that code closes.

1. **The swap during the install:** refuse when the exe, its folder or a folder above it lets a non-administrator write, delete or take ownership. This reads permissions, which `t9/20`'s fix avoided on purpose, and it is a new refusal.
2. **The swap before the start:** something outside the helper must vouch for it. One candidate is a signed installer: Windows shows the publisher when it asks for administrator rights. That helps only if the administrator reads it.
3. **The `proxd.exe` of the logon task:** register a copy in a folder that standard users cannot change, as the service does, or refuse one that they can change. Either needs the full path first. Requiring `--proxd` closes only the case of a planted file beside the helper.
