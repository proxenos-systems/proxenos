section: Changed

- **On Linux, creating a sandbox now refuses a writable shared folder that is missing, is no
  folder or is a link.** For a link, share the folder it points to. A folder that does not open
  within 30 seconds is refused too.
