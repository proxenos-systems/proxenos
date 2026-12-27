section: Fixed

- **On Linux, a start of proxd that fails while it unpacks the micro-VMs' guest
  image ends the micro-VMs of the run before.** It used to stop before it looked
  for them.
