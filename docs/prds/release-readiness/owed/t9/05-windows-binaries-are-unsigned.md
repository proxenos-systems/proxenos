# owed/release-readiness/t9/05 — Windows binaries are unsigned, and Defender flags the helper
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T9): A Windows user who installs a public release can have Defender
> kill or quarantine the helper (and `proxenos-ssh.exe`), so the HCS tier stops with no Proxenos
> error. The gate is RELEASE (rr-owed-gates-1117-1), but for the helper: it is signed in every
> published Windows build, a beta included (operator, 2026-12-23, rr-posture-rows-13).
> **Filed:** 2026-10-20 — the harness-image HCS measurement (mjolnir); filed by the release-readiness coordinator on the operator's ruling the same day (paraphrased: file it, Gate RELEASE only, not BETA or earlier testing; the operator's next priority after the Apple account moves to the PBC team id)

## The gap

Nothing we build for Windows is Authenticode-signed. `docs/release-engineering-followups.md`
covers only macOS signing. On 2026-10-20 at 02:16, Microsoft Defender's machine-learning detection
flagged a locally built `proxenos-hcs-helper.exe` on mjolnir as `Trojan:Win32/Bearfoos.B!ml`. It
killed the running LocalSystem service, quarantined the exe, and removed the service. Excluding
the helper's install folder restored it.

An unsigned, new, rarely seen program that installs itself as a SYSTEM service and drives Hyper-V
fits that detection's profile. A user who installs a release can hit the same detection: the
helper is killed or quarantined, and the HCS tier stops with no Proxenos error explaining why.
Developers building from source hit it today.

## Gate

RELEASE (the public release), but for the helper: every published Windows build that contains
`proxenos-hcs-helper.exe` has it signed, a beta included (operator, 2026-12-23,
rr-posture-rows-13). Published means a GitHub Release. A run's artifacts, which a person signed in
to GitHub can download for a short time, do not count (operator, 2026-12-31). For the other Windows
programs this item gates neither a beta nor earlier testing (operator, 2026-10-20). Other gates
stand beside it: what gortyn/phase-8 added ships in a
tagged release only once signing exists (`docs/prds/gortyn/README.md`, its entry gate of
2026-10-05), and the beta's Windows seat is source-only (`docs/prds/release-readiness/README.md`,
after BETA-7).

*(2026-10-22, gortyn/8.5 L3 on mjolnir: a second detection, the same threat and ThreatID
2147731849, signatures 1.461.145.0. While a read-only check hashed the staged CI bundle of
`8d58fade` (Branch-bundles run 39847547447), Defender removed `proxenos-hcs-helper.exe` AND
`proxenos-ssh.exe` from it. These are CI-built exes, and `proxenos-ssh.exe` is not a service. The
seat now runs with file-path exclusions for those two exes in its bin folder, kept while it runs
unsigned builds (operator ruling, 2026-10-22). `gortyn/results/M8.5-real-fleet.md` §Step 0.)*

## Bounds

- This was one detection, on one locally built exe (an ML false positive). proxd itself was not
  flagged in this run. *(2026-10-22: a second, on two CI-built exes, above; proxd was again not
  flagged.)*
- Signing improves the reputation SmartScreen and Defender give a file. It does not guarantee
  that no detection fires.
- *(2026-10-22, the #733 review:)* the seat-bin exclusions sit in a folder the seat user can
  write, so any process running as that user can replace `proxenos-ssh.exe` with a binary
  Defender never scans, and it runs as that user at the next ProxyCommand dial. The exclusions end
  when signed builds replace the unsigned ones (this item's fix); the scope is the operator's
  ruling. The LocalSystem helper service does not run from the seat bin: its binary is under
  `C:\Users\Public\proxenos-rr-hcs\svc\`, whose ACL is SYSTEM and Administrators full control
  and the seat user read-and-execute only (measured on mjolnir, 2026-10-22). Its parent folder is
  a separate residual, `owed/release-readiness/t9/19`.

## Candidate fixes (unverified)

- **Sign the release builds** (proxd, the helper, the other shipped exes) with Azure Artifact
  Signing (formerly Trusted Signing).
  - Price, from Microsoft's page as of 2026-10-20: Basic tier $9.99/month for 5,000 signatures.
  - Sign in the release workflow on the protected branch through Microsoft's GitHub Action, using
    OIDC federation with no stored secret, and with an RFC 3161 timestamp on every signature
    (the certificates last about 3 days).
  - A maintainer can also sign locally (`signtool` with the signing library on Windows, or a
    cross-platform signer such as jsign) for testing; those builds are never published.
  - **Eligibility** (Microsoft's pages, read 2026-12-28): the service's setup page lists
    organizations in the US, Canada, the EU, the UK and eight more countries, and names no
    minimum age. Microsoft's MSIX signing page still asks for a verifiable tax history of three
    years or more, which the PBC may not meet yet; a Microsoft employee wrote on its public Q&A
    site (2026-08-17) that there is no minimum age. Only an application settles it.
  - The fallback is an OV or EV certificate from a certificate authority, with a hardware token or
    cloud key storage.
- **The check of the signatures exists** *(2026-12-28)*: `scripts/check-windows-signatures.ps1` refuses the four programs unless
  each is signed in the file, unchanged in what the signature covers, trusted, ours by name and by profile number, and
  timestamped. Its table
  (`scripts/test-check-windows-signatures.ps1`, 51 rows) runs in `windows-signature-check.yml`, which does not block a merge.
  - Twenty-six copies of the check with one fault each were run against the table on a Windows 11 machine, by hand, in
    PowerShell 7 (no panoptest run): each time exactly the predicted rows turned red. Without a fault none did but the row
    in the next point, in PowerShell 7 and in Windows PowerShell 5.1. *(2026-12-29:)* with the nine rows added since, six of
    these copies, the ones that the new rows or lines touch, and six new ones ran the same way, with the same result; one of
    the new ones ran in both PowerShells. With the six rows added after that, six of the copies and eight new ones ran the same
    way in PowerShell 7, with the same result: 49 of the 51 rows, because neither row on a catalog signature ran there. By this
    repository's rule that is no proof yet: it is still owed before this item closes.
  - The two rows on a signature that Windows keeps in a catalog did not run there: that session, without administrator rights,
    was shown no such program. In CI (run 52647987379) both ran and were refused as predicted, in both PowerShells. They run
    only if Windows reads the program as `Valid, Catalog`, and then only the condition on the kind of signature can refuse it
    as `signature`; a copy without that condition was never run against them. The same condition stands before the check reads
    a file's own certificates, with `-Mode test` only; no copy without it was run either (2026-12-29).
  - signtool's exit code and Windows' own status are each shown alone, for a release and on a test certificate. Which flag
    stands on a test certificate's chain is shown alone too, by the row whose root is not in the file (2026-12-29). That it
    must be the only one is shown by a certificate that ended after it had signed (2026-12-29).
  - Not shown at all: a pass with a test certificate, and a damaged timestamp on a file with a test certificate. Both need a
    signing service. Nor that the table goes on with the other certificates when one cannot be removed, or that its own
    clean-up takes root and authority out of `CurrentUser\CA` when the signing process has left them there (2026-12-29). That
    a release does not read the chain is shown only by the line that is not printed.
  - The check does not say which of our programs, or which build, stands under a name. The release has to take the hashes of
    the unsigned programs from the build's own output, right before signing.
  - Mended after the review of #1169, before any release calls the check: with `-Mode test` the chain is now built with the
    certificates that the file itself carries, and signtool's refusal no longer ends the check early: not with a caller's
    `$PSNativeCommandUseErrorActionPreference` in PowerShell 7, nor when a caller of Windows PowerShell 5.1 captures the error
    stream. All of these had refused too much. The unknown root stays the only flag allowed, and a root in the file is not trusted.
  - A test signature whose root is not in the file is refused, with a line that says so, unless Windows finds that root by
    itself. The root can now be given, as a file with its hash, with `-Mode test` only (`-TestRoot`, 2026-12-29); it helps to
    find the way up and is not trusted. Open until a release calls the check: whether the signing service puts its test root
    into the file, and which root its test certificates end at. signtool alone left out the root of a throwaway chain (Windows
    11, 2026-12-29).
- **`release.yml` signs and checks** *(2026-12-30)*: `build-windows` builds the four, `sign-windows` signs them with Microsoft's
  service and runs the check, `package-windows` packs them and runs the check again on what it unpacks from the bundle.
  `.github/release-windows.txt` decides, and it says `leave-out`: no release has a Windows file yet. None of it has run: the
  workflow runs on a tag only. A rehearsal with `test` shows the login, the tools on GitHub's machine and where the test
  certificate ends; the signing step takes GitHub's two token variables away before signtool starts, so it must show that
  the login still works. One with `ship` shows the publisher's name as Windows shows it, before any real release. This item stays
  open until then.
- **Before `main` says `ship`** *(2026-12-31)*: the release guide gets a check that the guest in the Windows bundle starts, as
  it has for the other two. Texts that are right only until then change: that no release has a Windows build
  (`docs/build/release.md`, section 4), that none carries the Windows guest (`docs/build/base-image.md`, "Rebuilding a guest
  image", and the head of `guest-rebuild.yml`, with what the weekly rebuild covers), and that Windows programs are not signed
  yet (`docs/threat-model.md`, `docs/release-engineering-followups.md`, `docs/security-posture.md`).
  The bundle's manifest says `"signed": null`. The field's one reader, `tools/selfhost` on macOS, takes the field for a macOS
  signature: say so where the field is written, or give it a value for Windows.
  Three more items wait before the first published Windows build: t13/182, t9/167 and t9/179. t9/79 waits before any release.
- **False positives:** for a release that is flagged, submit it through Microsoft's security
  intelligence portal (the software developer form). Record the steps in the release runbook.
- **Developers:** state in the Windows build-from-source notes that Defender may flag a local
  build. Exclude `target\` and the helper's install folder (the Windows CI runner already
  excludes `target\`, `docs/build/self-hosted-ci-runner-windows.md`), or build on a Dev Drive.
- **Diagnosis:** proxd's HCS startup posture line could name a missing or stopped helper
  service, so a quarantined helper shows up as a Proxenos error and not only as a failed create.
