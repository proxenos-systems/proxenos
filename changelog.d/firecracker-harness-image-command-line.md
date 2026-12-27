section: Fixed

- **A Linux micro-VM with a harness image and a very long recipe environment is refused with a clear message.** Its
  kernel command line can hold 35 bytes less than one without an image. proxd did not count that, and Firecracker
  then refused to start the VM with an internal error.
