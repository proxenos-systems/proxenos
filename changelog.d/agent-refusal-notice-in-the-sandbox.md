section: Added

- **A sandboxed agent can read why the brokered SSH agent refused it.** A
  sandbox whose agent socket this seat's own agent door serves (not a mount
  that forwards to another seat) now has `/run/proxenos/agent-refusal`: one
  line holding the door's latest refusal, whatever the reason —
  `proxenos-agent-refusal/1 at=<UTC second> reason=<registered reason>
  key=<fingerprint of the key the request named, or -> timeout_secs=<the
  approval timeout for a refused Touch ID ask, or -> meaning="<fixed
  explanation>"`. The ssh-agent protocol's failure reply
  carries no text, so this file is how a harness learns, say, that no grant
  covers its key. Every field is a registered string or a fixed explanation;
  nothing the sandbox sent reaches the file except the fingerprint of the
  key it named. The file is absent until the first refusal, and each later
  refusal replaces it (a byte-identical line within the same second is left
  as it is). On the container tier proxd writes it into the sandbox's
  read-only control directory before it answers the refusal, and nothing in
  the sandbox can write it. On the AVF and Firecracker tiers it arrives over
  the control channel and is written by the guest's entrypoint, so it needs
  a guest image built from this release; an older image logs the new frame
  and ignores it. Windows (HCS) sandboxes have no agent door and no file.
