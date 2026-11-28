section: Security

- **A mesh handshake that never completes no longer holds an inbound slot
  without end.** An inbound handshake not complete after 30 s now fails and
  frees its slot, so stalled handshakes no longer stop a seat or the relay's
  coordinator from taking connections (release-readiness t13/108). A peer that
  keeps opening new handshakes can still fill the slots (owed t13/109).
