# User-facing setup guides

| Guide                       | Topic                                                  | Track        |
| --------------------------- | ------------------------------------------------------ | ------------ |
| [credentials-wsl.md]        | Setting up Secret Service inside WSL for the broker    | foundation/phase-3 |
| [ssh-agent-forwarding.md]   | Forwarding ssh-agent requests to a key-holding seat over the mesh | gortyn/4.4 |
| [local-endpoint.md]         | Connecting apps on this machine to the local inference endpoint | v1.0/phase-7 |
| [touch-id-approval.md]      | Approving a sandbox's SSH signatures with Touch ID on a Mac | gortyn/phase-6 |
| [yubikey-approval.md]       | Approving a sandbox's SSH signatures with a YubiKey (Linux and macOS) | gortyn/phase-7 |
| [adding-a-machine.md]       | Adding a machine to your mesh: `proxd identity`, `proxd join`, `proxd leave` | join ceremony (J2) |
| [daemon-log-on-a-mac.md]    | Where the daemon's log is on a Mac, and what to check before you share it | release-readiness |
| [taking-access-back.md]     | Removing a machine or ending a permission: how it reaches your other machines, and what to do when it does not | release-readiness |
| [updating.md]               | Updating the app, by itself and by hand, and the daemon after it | release-readiness |

[credentials-wsl.md]: ./credentials-wsl.md
[ssh-agent-forwarding.md]: ./ssh-agent-forwarding.md
[local-endpoint.md]: ./local-endpoint.md
[touch-id-approval.md]: ./touch-id-approval.md
[yubikey-approval.md]: ./yubikey-approval.md
[adding-a-machine.md]: ./adding-a-machine.md
[daemon-log-on-a-mac.md]: ./daemon-log-on-a-mac.md
[taking-access-back.md]: ./taking-access-back.md
[updating.md]: ./updating.md

Future guides will live here as later phases introduce
end-user-facing surfaces: `wasm-tool-authors.md` (foundation/phase-4 wasm
tools), `sandbox-setup.md` (foundation/phase-4 native sandboxes), and so on.
