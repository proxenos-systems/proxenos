section: Changed

- **On Linux Firecracker and Windows HCS a recipe's harness home now persists
  between launches,** in one per-recipe disk image (`harness_image`) proxd
  manages; sign in once. Recent harness writes may be lost if the host or proxd
  crashes; delete the image to reset.
