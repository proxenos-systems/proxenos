section: Security

- **Bun in every guest image no longer trusts `emSign ECC Root CA - G3`.**
  Bun moves to 1.4.4, whose bundled roots match Node 24.22.1's, and the image
  build refuses a Bun that bundles a distrusted root. Update proxd on every
  seat: the new images unpack on its next start.
