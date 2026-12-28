section: Added

- **Anyone can rebuild a release's macOS and Firecracker guest images and compare them.** Each
  release lists their hashes in `guest-images.sha256`; `scripts/rebuild-guest-image.sh`, on an Apple
  Silicon Mac with Docker, does the rest.
