# owed/release-readiness/t9/167 — the Windows binaries may not start on a clean Windows: the C runtime is not shipped

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **The first signed Windows binary** (operator, 2026-12-22): fixed before it ships.
> **Filed:** 2026-12-22 — windows-helper, from the arbiter's question on `t9/156`'s fix

## The gap

`proxenos-hcs-helper.exe` needs `VCRUNTIME140.dll`, Microsoft's C runtime (`dumpbin /dependents` on a debug and on a release build, 2026-12-22). Without it Windows does not start the program.

Nothing in this repository ships that file or installs it, and only the changelog line of `t9/156`'s fix says that the helper needs it: a search of the tree for its name and for Microsoft's redistributable package found nothing else about our own Windows binaries. The machines we test on have it.

## Bounds

- Not measured: whether a clean Windows 11 has the file. Microsoft ships it in a package of its own, the Visual C++ Redistributable, and other programs often install it.
- Not read: the other Windows binaries (`proxd.exe`, `proxenos-ssh.exe`, `proxenos-test-client.exe`). They are built the same way, so I expect the same.
- For the helper a copy beside the exe does not do: since `t9/156`'s fix it takes DLLs from the Windows system folder only.
- A seat that builds from source has the file, since Microsoft's build tools bring it.

## Candidate fix

None of these is tried.

1. Link the C runtime into the Windows binaries (`+crt-static` for the release build). Nothing to install, and one DLL less to look for.
2. Have the installer or the release page bring Microsoft's redistributable package.
3. First, either way: start each released exe on a clean Windows 11 and see.
