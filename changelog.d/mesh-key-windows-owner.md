section: Security

- **On Windows, a mesh key file owned by another account is now refused.** The
  refusal prints the `icacls /setowner` command that makes this process's
  account its owner.
