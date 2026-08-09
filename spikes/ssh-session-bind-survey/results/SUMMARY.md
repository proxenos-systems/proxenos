# Session-bind survey — results

How often does a real client tell the agent where a signature is going? Two independent channels count as a statement of destination: the `session-bind@openssh.com` extension, and the `publickey-hostbound-v00@openssh.com` userauth method, which carries the server host key inside the to-be-signed blob.

| Client / leg | Conns | Signatures | session-bind | TBS hostkey | Destination-bound | Signature shapes |
|---|--:|--:|--:|--:|--:|---|
| `git-clone|OpenSSH_10.3p1` | 1 | 1 | 1 (100%) | 1 (100%) | **1 (100%)** | publickey-hostbound-v00@openssh.com ×1 |
| `git-push|OpenSSH_10.3p1` | 1 | 1 | 1 (100%) | 1 (100%) | **1 (100%)** | publickey-hostbound-v00@openssh.com ×1 |
| `git-sshsig|OpenSSH_10.3p1` | 1 | 1 | 0 (0%) | 0 (0%) | **0 (0%)** | SSHSIG(git) ×1 |
| `rsync|OpenSSH_10.3p1` | 1 | 1 | 1 (100%) | 1 (100%) | **1 (100%)** | publickey-hostbound-v00@openssh.com ×1 |
| `scp|OpenSSH_10.3p1` | 1 | 1 | 1 (100%) | 1 (100%) | **1 (100%)** | publickey-hostbound-v00@openssh.com ×1 |
| `sftp|OpenSSH_10.3p1` | 1 | 1 | 1 (100%) | 1 (100%) | **1 (100%)** | publickey-hostbound-v00@openssh.com ×1 |
| `ssh|OpenSSH_10.3p1` | 1 | 1 | 1 (100%) | 1 (100%) | **1 (100%)** | publickey-hostbound-v00@openssh.com ×1 |
| `ssh|OpenSSH_8.4p1-container` | 2 | 2 | 0 (0%) | 0 (0%) | **0 (0%)** | publickey ×1<br>SSHSIG(git) ×1 |

**Totals:** 9 signatures — 6 carried a matching session-bind (67%), 6 carried the host key in the signed blob (67%), 6 were destination-bound by at least one channel (67%). Host-key disagreements between the two channels: 0.
