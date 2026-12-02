section: Security

- **A mesh key file owned by another user is now refused.** On Unix, every mesh
  key load (proxd's and agora's transport keys, the capability key) refuses a
  key file whose owner is not the user the process runs as, as it already
  refused one readable by group or others.
