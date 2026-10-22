section: Security

- **Guest images no longer trust the compromised eMudhra CA keys.** Every
  guest image (the Linux base image and the macOS, Firecracker and Windows
  guests) now ships Node 24.22.1, which drops `emSign ECC Root CA - G3` and
  refuses the eight compromised intermediates by key, and Debian's
  `ca-certificates` 20250419+deb13u1, which distrusts `emSign ECC Root CA -
  G3` and `AAA Certificate Services` (each of the eight compromised
  intermediates is cross-signed by AAA). System tools in a sandbox (curl,
  git, anything that reads `/etc/ssl/certs`) therefore fail TLS to a server
  whose only chain runs through AAA. The image build now fails if a guest's
  system store or its Node regains either root, or its Node is older than
  24.22.1. Bun 1.4.2 still bundles `emSign ECC Root CA - G3` (the build
  allows it for that version only); it moves when a Bun release carries the
  upstream fix. Proxenos does not control the harnesses and packages you
  install in a sandbox: one that bundles its own trust list (a native
  binary such as Claude Code's, or a Python package with its own CA bundle)
  keeps the roots it shipped with, so update your sandboxed harnesses to
  releases that drop the eMudhra roots. Update proxd on every seat: the new
  images unpack on its next start.
