section: Changed

- **A hosted relay keeps a mesh's new member list in its queue while it is
  busy.** If the relay could not keep it, the machine that sent it sends it
  again by itself. A machine's list with more than 2,048 certificates, or over 1
  MiB, is now refused. Until it restarts, the relay then goes on with the list
  it has: it lets no new machine in and still relays removed ones. After a
  restart, an update of the relay included, it has no list and relays no machine
  of such a mesh, but for the short time in which it waits for a list, until it
  gets one that fits.
