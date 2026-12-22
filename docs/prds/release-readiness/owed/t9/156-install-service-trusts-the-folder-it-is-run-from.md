# owed/release-readiness/t9/156 — `install-service` trusts the folder it is run from

> **Status:** Owed
> **Kind:** hardening
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **The first signed Windows binary** (operator, 2026-12-21): fixed before it ships. On a Windows seat with a standard user, an administrator who runs `install-service` from a folder that user can change gives them a path to SYSTEM.
> **Filed:** 2026-12-22 — windows-helper, what `t9/20`'s fix leaves

## The gap

`proxenos-hcs-helper install-service` runs as administrator from wherever the administrator started it, such as a download or a shared folder. Nothing checks who else can change that folder. A user who can may decide what runs with administrator or LocalSystem rights, in three ways:

- **Swap the helper before the install.** The administrator then starts the user's program.
- **Swap the helper during the install.** The copy is read from the exe's path, not from the running program, so another file can be copied into Program Files and registered as the service.
- **Plant a file beside it.** `install-service` starts `sc.exe` by its bare name, and Rust's standard library looks in the program's own folder first. Windows also looks there first for most DLLs a program loads. Which DLLs the helper loads that way has not been measured.

Why medium: as for `t9/20`, on a seat with a standard user this is a step from that user to SYSTEM.

## Bounds

- The user must be able to change that folder, the exe or a folder above it, and an administrator must run the install from there.
- `t9/20`'s fix closes the lasting half: the service runs a copy in `C:\Program Files\Proxenos`, so changing the first folder after the install changes nothing. Before it, every later start of the service was exposed.
- `uninstall-service` needs the same rights and loads DLLs the same way, and the README's update steps run it, so a swapped or planted file reaches it too.
- Today the README and the doc of `install_service` tell the administrator to make sure that nobody else can change the folder. Nothing enforces it.
- A helper that was swapped before it starts cannot check itself: the program that runs is the user's. The other cases can be narrowed from inside the helper.

## Candidate fix

None of these is verified. The item closes when each of the three ways is closed or accepted by name, with a test for each part that code closes.

1. **`sc.exe`:** start it by its full path in the system folder, or make the change through the service manager interface the helper already uses, with no second program.
2. **DLLs:** build the exe so that Windows loads its DLLs from the system folder only (a linker setting), and set the same rule for DLLs loaded later. Whether that covers all of them has to be measured.
3. **The swap during the install:** refuse when the exe, its folder or a folder above it lets a non-administrator write, delete or take ownership. This reads permissions, which `t9/20`'s fix avoided on purpose, and it is a new refusal.
4. **The swap before the start:** something outside the helper must vouch for it. One candidate is a signed installer: Windows shows the publisher when it asks for administrator rights. That helps only if the administrator reads it, and it does not cover a DLL planted beside the exe.

Two small fixes to make with it, both from the last review of #1010, `t9/20`'s fix, in `crates/proxenos-hcs-helper/src/`:

- `service.rs`, `a_failed_copy_describes_no_service`: its comment says that the read fails, but the test would also pass if the new file could not be created. Fix: after the failure, assert that the copy exists and is empty.
- `main.rs`, the help text of `install-daemon-task --proxd`: it does not say that the installed copy has no `proxd.exe` beside it. Fix: one sentence in the help text saying that the copy in Program Files needs `--proxd`.
