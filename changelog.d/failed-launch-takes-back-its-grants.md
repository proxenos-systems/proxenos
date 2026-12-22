section: Fixed

- **A recipe launch that fails before its sandbox exists now revokes the
  capabilities it had already issued.** Before, they stayed live until the
  session closed. It also removes the empty folder it made for the harness
  image.
