| Id | Date | Decision |
|---|---|---|
| rr-operator-2659-1 | 2026-12-23 | Operator: t9/156's row on the security posture page also names somebody who opened the `proxd.exe` for writing earlier and still has it open, and a logon task that was registered before the check. [§](#rr-operator-2659-1--a-proxdexe-still-open-and-a-task-that-is-there-already) |
| rr-posture-rows-13 | 2026-12-23 | Operator: t9/156's row on the security posture page also names a `proxd.exe` that somebody changed before `install-daemon-task` looked at it; and no Windows build is published with an unsigned helper in it, a beta included. [§](#rr-posture-rows-13--a-proxdexe-changed-earlier-and-the-signed-helper) |
| rr-t9-156-round-1 | 2026-12-23 | Operator: the Windows helper also refuses a program that is named by way of a link, a junction or a mounted volume, or that has a name on its path that ends in a dot or a space; a helper swapped before it is started stays an accepted limit, on the README's instruction alone and still on condition that the helper itself is signed. [§](#rr-t9-156-round-1--links-on-the-path-and-the-reason-for-the-accepted-limit) |
| rr-t9-156-plan-2 | 2026-12-23 | Operator: the Windows helper refuses to install itself, or to register a `proxd.exe`, when another account can change that program; a helper swapped before it is started is an accepted limit, on condition that the helper itself is signed. [§](#rr-t9-156-plan-2--what-the-windows-helper-refuses-to-install) |

### rr-operator-2659-1 — a `proxd.exe` still open, and a task that is there already

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** `install-daemon-task` looks once at who may change the `proxd.exe`. Somebody who opened the file for writing before that, and
  still has it open, can write to it after they lost the right. And a logon task that was registered before the check is not looked at until the
  command runs again. The item names both, the posture page did not. May t9/156's row say so, in the words shown?
- **Decision:** Yes, the whole new row, word for word.
- **Why:** The operator gave no reason. The reason shown: Windows lets a program that already has a file open keep writing to it after its
  rights are removed. The check cannot see that, so the page should say so.
- **Supersedes:** rr-posture-rows-13 (in part: the words of t9/156's row on the posture page)

### rr-posture-rows-13 — a `proxd.exe` changed earlier, and the signed helper

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-2659-1
- **Question:** Two questions on t9/156. `install-daemon-task` refuses a `proxd.exe` that another user can change, but cannot see that somebody
  changed it earlier and has lost the right since. May the posture page's row say so, with why it is accepted, in the words shown? And the
  helper swapped before its start is accepted on condition that the released helper is signed, while t9/156 now blocks every published Windows
  build, signed or not. May a Windows build be published with an unsigned helper in it, on the README's instruction alone?
- **Decision:** Yes to both sentences of the row, word for word. No to the second: the condition stands, and every published Windows build that
  contains the helper has it signed, a beta included.
- **Why:** The operator gave no reason. The reasons shown: the page named this only for the helper; and with an unsigned helper the README's
  instruction would be the only protection, and nobody could see who made the helper.
- **Supersedes:** rr-t9-156-round-1 (in part: the words of t9/156's row on the posture page); rr-t9-156-plan-2 (in part: the words of that
  row); rr-owed-gates-1117-1 (in part: t9/05's Gate RELEASE, for the helper)

### rr-t9-156-round-1 — links on the path, and the reason for the accepted limit

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-posture-rows-13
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
- **Status:** partly superseded by rr-t9-156-round-1; rr-posture-rows-13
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
