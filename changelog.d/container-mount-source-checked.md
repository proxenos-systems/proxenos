section: Changed

- **A container sandbox is refused, with the reason, when a mount source is missing or cannot be
  checked.** A missing one used to fail without being named. A source below a folder of proxd's
  own user that has no search permission is refused too: `chmod u+x` on that folder allows it.
