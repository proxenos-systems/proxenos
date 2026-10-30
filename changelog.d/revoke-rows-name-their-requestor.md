section: Security

- **Capability revocations now name who revoked them.** Every
  `capability.revoked` audit row from `RevokeCapability`, a failed recipe
  launch's cleanup or a session close carries the capability's owner and the
  revoking session; direct revokes used to carry no actor at all. A session
  close whose revocation of one grant fails now still revokes the rest, and a
  cascade whose audit row fails still records its other rows.
