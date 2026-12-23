| Id | Date | Decision |
|---|---|---|
| rr-t9-156-round-1 | 2026-12-23 | Operator: the Windows helper also refuses a program that is named by way of a link, a junction or a mounted volume, or that has a name on its path that ends in a dot or a space; a helper swapped before it is started stays an accepted limit, on the README's instruction alone and still on condition that the helper itself is signed. [§](#rr-t9-156-round-1--links-on-the-path-and-the-reason-for-the-accepted-limit) |
| rr-t9-156-plan-2 | 2026-12-23 | Operator: the Windows helper refuses to install itself, or to register a `proxd.exe`, when another account can change that program; a helper swapped before it is started is an accepted limit, on condition that the helper itself is signed. [§](#rr-t9-156-plan-2--what-the-windows-helper-refuses-to-install) |

### rr-t9-156-round-1 — links on the path, and the reason for the accepted limit

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The review of t9/156's code found that `install-service` and `install-daemon-task` followed the links on a program's path before
  they looked at who can change it, so nobody looked at whoever can change such a link. May both refuse a program that is named by way of a
  link, a junction or a mounted volume, or that has a name on its path that ends in a dot or a space, and may the invariants say the first of
  these? And a reason given for accepting the helper swapped before its start was wrong: that Windows shows the publisher of a signed helper when
  it asks for administrator rights. The helper asks for none itself, so an elevated prompt, where the README says to run it, shows no publisher.
  Does the acceptance stand without that reason?
- **Decision:** Yes to the refusals, with a message that names the program's own path, and to the invariants' sentence, word for word. Yes, the
  acceptance stands on the README's instruction alone, and the posture page's row says so. Once the helper is signed, the README can say how to
  look at its signature first. The condition of rr-t9-156-plan-2, that the released helper itself is signed, was not in question and stands.
- **Why:** The operator gave no reason. The reasons shown: whoever can change a link on the path decides which program is meant, and in the
  service's case that program runs as LocalSystem; the check is small, and its cost is that a person has to use the program's real path.
- **Supersedes:** rr-t9-156-plan-2 (in part: the words of t9/156's row on the posture page)

### rr-t9-156-plan-2 — what the Windows helper refuses to install

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-t9-156-round-1
- **Question:** t9/156 leaves three ways in on Windows: the helper swapped while `install-service` runs, the `proxd.exe` that the logon
  task starts, and the helper swapped before it is started. May `install-service` and `install-daemon-task` refuse a program that an account
  other than the caller's, SYSTEM, Administrators and TrustedInstaller can change, itself or through its folder or a folder above it, and one
  that is not on a drive of this machine? May the third way in, which no code of ours can close, be accepted? And may the README, the
  invariants, their short form for the VM backends and the security posture page say so, in the words shown?
- **Decision:** Yes to both refusals. Yes to accepting the third way in, on condition that the released helper program itself is signed, and
  not only what it comes in. Yes to the texts, word for word. The posture page's row names only the third way in, and moves from the
  items accepted until the first signed Windows binary to those accepted and named. The yes was given in parts on the same day: the first plan
  for `install-service` failed a measurement, and the refusal took its place with a yes of its own.
- **Why:** The operator gave no reason. The reasons shown: a refusal costs nothing for a program in the person's own folder, where a copy in
  Program Files would need administrator rights at each update of `proxd`; and a program that was swapped before it starts cannot check itself.
- **Supersedes:** rr-posture-install-source-1 (in part: the section that the row stands in); rr-posture-rows-6 (in part: the words of t9/156's row
  and the README's words on the logon task's `proxd.exe`)
