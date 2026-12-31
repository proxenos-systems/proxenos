| Id | Date | Decision |
|---|---|---|
| rr-operator-3730 | 2026-12-31 | Operator: `scripts/ci-gate-table.py` names the three signing jobs in a list of its own again. [§](#rr-operator-3730--the-ci-check-names-the-signing-jobs-in-a-list-of-its-own) |
| rr-operator-3721 | 2026-12-31 | Operator: a published Windows build means a GitHub Release, not a run's artifacts; the rules on source archives and rebuilt guest images cover what a release with Windows files adds, and the release guide says to read the Windows word before a tag. [§](#rr-operator-3721--what-counts-as-published-and-four-texts-on-releases-with-windows-files) |
| rr-operator-3708 | 2026-12-31 | Operator: the rule on source archives counts a fifth archive when a release has Windows files, `docs/versioning.md` and the release guide say what changes with them, and the release page says more exactly what the rebuild of the Windows guest image compares. [§](#rr-operator-3708--the-words-that-change-when-a-release-has-windows-files) |
| rr-operator-3694 | 2026-12-31 | Operator: the CI check's row on the two signature checks also asks that the second one looks at the unpacked bundle. [§](#rr-operator-3694--the-second-signature-check-is-at-the-unpacked-bundle) |
| rr-operator-3672 | 2026-12-30 | Operator: `scripts/ci-gate-table.py`, a check of our own that reads workflow text, gets rows for the Windows signing jobs. [§](#rr-operator-3672--rows-for-the-windows-signing-jobs-in-our-own-ci-check) |
| rr-operator-3653 | 2026-12-30 | Operator: Microsoft's public root certificate for test signatures lies in our repository, and the release page of a release with Windows files gets five texts. [§](#rr-operator-3653--the-test-root-certificate-and-the-release-pages-texts-on-windows) |

### rr-operator-3730 — the CI check names the signing jobs in a list of its own

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** `scripts/ci-gate-table.py` took its list of the signing jobs from the table of each job's secrets, and CodeQL then read the names of jobs that the script prints as secrets (alert 101, a false alarm). May the list be written out, as before the table came, with `sign-windows` in it and a comment of one line that says why?
- **Decision:** Yes, this one line and its comment.
- **Why:** The operator gave no reason. Shown with the question: a signing job that is gone from `release.yml` and from the list, but forgotten in the table, no longer turns a row red; the forgotten entry protects nothing and opens nothing.
- **Supersedes:** none

### rr-operator-3721 — what counts as published, and four texts on releases with Windows files

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The jobs of a release run hand files to each other as artifacts of the run, which a person signed in to GitHub can download; unsigned Windows programs are among them, for a day. Does "published" in the rule that no Windows build is published with an unsigned helper mean a GitHub Release, or artifacts too? May the rule on rebuilt guest images in `docs/architecture/invariants.md` name the Windows guest and what is compared for it, with its short form and the short form of the rule on source archives beside it? May the release guide stop counting the jobs that rebuild guest images, and say that `.github/release-windows.txt` is read on the commit before it is tagged?
- **Decision:** A GitHub Release. Yes to the texts, as shown.
- **Why:** The operator gave no reason. Shown with the question: handing the files over encrypted would need a new mechanism with a key of its own; the rules cover one guest and one archive more and loosen nothing; a production tag made with the word `test` is refused, and its version number is used up.
- **Supersedes:** none; it says what "published" means in rr-posture-rows-13.

### rr-operator-3708 — the words that change when a release has Windows files

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** `docs/architecture/invariants.md` counts four source archives for every release; one with Windows files has a fifth, `source-windows-guest`. May the rule say so, and name the Windows bundle among the files that carry a guest image? May `docs/versioning.md` say that a tagged release keeps the Windows bundle once `.github/release-windows.txt` says `ship`? May the release guide say where to look first when the signing finds no certificate? On the release page, may the sentence on the Windows source archives stand after the one on the AppImage, and may the text on the guest image say that the release run compares the disk that goes into the image file, no longer the disk inside it?
- **Decision:** Yes to all, as shown.
- **Why:** The operator gave no reason. Shown with the question: the rule on source archives covers more than before and loosens nothing; the two builds are compared by the disk before it is put into the image file, not by the finished file.
- **Supersedes:** none; two of the texts of rr-operator-3653 change, one in its words and one in its place.

### rr-operator-3694 — the second signature check is at the unpacked bundle

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The release checks the four Windows signatures twice: after the signing, and once more on the programs unpacked from the finished bundle. The row that compares the two checks stayed green if the second one looked at the programs before they are packed. May it get one more condition?
- **Decision:** Yes, this one condition.
- **Why:** The operator gave no reason.
- **Supersedes:** none

### rr-operator-3672 — rows for the Windows signing jobs in our own CI check

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** `scripts/ci-gate-table.py` reads the text of our workflows with code of our own, and widening such code needs the operator's yes. May it get rows for the new jobs that build, sign and pack the Windows programs?
- **Decision:** Yes, for these rows. Any other change of the script is asked again.
- **Why:** The operator gave no reason.
- **Supersedes:** none

### rr-operator-3653 — the test root certificate and the release page's texts on Windows

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** A rehearsal of a release can sign with a test certificate. The check of such signatures needs Microsoft's public root certificate for test signatures. May that file lie in our repository, as `scripts/microsoft-test-root-2020.crt`, instead of a download in each rehearsal? And may the release page of a release with Windows files say where the files come from, what the rebuild of the Windows guest image compares, where its sources are, that Windows may show a warning before it starts the files and which publisher it must then name, and that the programs need Microsoft's Visual C++ package?
- **Decision:** Yes to both. The last text also goes into the Windows bundle, as `README-Windows.txt`.
- **Why:** The operator gave no reason. Shown with the question: the file is a public certificate without a key; our check compares its hash first, refuses it for a real release, and never makes Windows trust it.
- **Supersedes:** none
