section: Fixed

- **On Linux, each start of proxd ends the micro-VMs that an earlier run left behind.**
  Before, it missed a micro-VM whose own start never finished, and it ended none when
  micro-VMs were not available at that start. A start that fails before that, for example
  while it unpacks a guest image, ends none.
