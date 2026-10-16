section: Changed

- **Firecracker sandboxes now accept non-ASCII env values, and a spec the
  backend cannot carry reads "invalid sandbox spec".** A literal such as
  `GIT_AUTHOR_NAME=José` used to be refused on the Linux micro-VM tier; it
  now reaches the sandbox as it does on macOS and Windows. Separately, an
  env value that cannot ride a VM's kernel command line, a command line over
  the backend's ceiling, and a malformed or reserved guest mount path used
  to read as "invalid resource limits" or "feature not supported". The
  error code is still `bad_request`.
