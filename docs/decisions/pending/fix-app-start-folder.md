| Id | Date | Decision |
|---|---|---|
| rr-start-folder-plan-1 | 2026-12-29 | Arbiter: the app takes a terminal's start folder from the workspace mount in the sandbox's own launch entry. [§](#rr-start-folder-plan-1--where-the-app-gets-a-terminals-start-folder) |

### rr-start-folder-plan-1 — where the app gets a terminal's start folder

- **Date:** 2026-12-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The app opens every agent in the guest's `/`, where no file can be written. Where does it get the right folder from, and what happens when that cannot be read?
- **Decision:** From the workspace mount's guest path in the sandbox's own `recipe.launched` entry, read through the main session before anything is opened or issued. If the read fails, or no readable entry names the sandbox while another entry cannot be read, the terminal does not open and the app shows the error. Without an entry or a workspace mount, nothing changes. `sandbox attach` without `--cwd` still starts in `/`.
- **Why:** The entry is written before the launch answers, and a later edit of the recipe does not change it. To open in `/` without a word would be the same fault again.
- **Supersedes:** none
