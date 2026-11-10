section: Fixed

- **On macOS and Linux, `proxenos-ssh dial` no longer outlives a killed or
  crashed ssh.** It exits once nothing reads its output any more, instead of
  holding a mesh stream and the remote session until the remote side
  next sent something. A pipeline that reads `dial`'s output now also ends
  `dial` as soon as its reader exits.
