# owed/release-readiness/t9/167 — the Windows binaries may not start on a clean Windows: the C runtime is not shipped

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** **The first published Windows build, signed or not** (operator, 2026-12-23): fixed before it ships.
> **Filed:** 2026-12-22 — windows-helper, from the arbiter's question on `t9/156`'s fix

## The gap

The four Windows programs that ship need `VCRUNTIME140.dll`, a file of Microsoft's Visual C++ package: `proxd`, `proxenos-hcs-helper`, `proxenos-ssh` and `proxenos-test-client`. Without it Windows does not start them. Their imports were read on 2026-12-23 from the Windows bundle that CI built at `350021ac0e38206ffe304024f15847cc0d052532`.

Windows does not seem to bring the file where our programs look for it. Winbindex (winbindex.m417z.com), a public index of Microsoft's install images, lists it directly in the system folder of none of them, from Windows 10 1703 to Windows 11 25H2. That was read there on 2026-12-23, not measured.

We ship no file of Microsoft's. README's "Getting started" tells Windows users to install the package. That is enough while no Windows build is published. Later it is not: whoever only downloads a build may never read it.

## Bounds

- Not measured: whether a clean Windows 11 has the file, and what a user sees there without it. Many machines have it, because other programs often install the package.
- On one PC, freshly reinstalled from its maker's image and with nothing added but Windows updates, Windows 11 Home 26H2 had the files in the system folder (14.38.33135.0), though no Visual C++ package was listed as installed, and all four programs started (2026-12-24). Whether the image or an update brought them is not known, so this does not answer the question for a plain Windows.
- A copy beside the exe does not do. Our Windows programs take DLLs from the Windows system folder only: the helper since `t9/156`'s fix, the others since `t9/168`'s (2026-12-24).
- A seat that builds from source has the file, since Microsoft's build tools bring it.
- `proxenos-doctor` is not shipped and was not looked at.

## Candidate fix

Both are needed. The first is written and has not shipped; the second is not done.

1. The first Windows build that we publish says README's words on its release page and in its bundle. Since #1215 `release.yml` puts them into the Windows bundle (`scripts/README-Windows.txt`) and on the release page. No release has them yet: `.github/release-windows.txt` says `leave-out`.
2. One check on a clean Windows 11: the programs do not start, the package is installed, then they do.

Building the runtime into our programs is not taken (rr-windows-crt-1). An open request on Microsoft's developer site asks whether programs built that way may be distributed: [11178855](https://developercommunity.visualstudio.com/t/11178855). An answer can reopen this.
