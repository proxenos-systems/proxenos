section: Changed

- **Linux micro-VMs now run on Firecracker 1.19, which the Linux bundles carry.** If you point
  `PROXENOS_FIRECRACKER_BINARY` or `firecracker_binary` at a Firecracker of your own, it has to be 1.19: with 1.16
  to 1.18 proxd starts without the micro-VM tier and says so in its log.
