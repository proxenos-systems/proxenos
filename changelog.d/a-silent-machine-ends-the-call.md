section: Fixed

- **A mesh call to a machine that is connected but does not answer now ends.** A stoa,
  inference or SSH call ends with "unreachable" when that machine does not take the
  request, or gives no first sign of an answer, for 30 seconds. Sending one part of an
  inference request, and an SSH-agent request, may take 60.
