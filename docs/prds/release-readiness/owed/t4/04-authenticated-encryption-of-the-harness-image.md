# owed/release-readiness/t4/04 — Authenticated encryption of the harness image
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** after 1.0: An owner-authority raw create (or a launch path spelled through
> an alias that is no link, t13/07) can read or tamper with another recipe's plaintext image,
> sign-ins included; `recipe_launch` refuses the path, and the item's own trigger is a later
> one (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — the harness-image design session (unattended builder; operator rulings relayed by the coordinator)

## The gap

The harness image (one ext4 file per recipe on every VM tier, `<collection>/<recipe id>/harness_image`)
is stored in plaintext, protected by file mode 0600 in a 0700 owned directory, the R-12 launch-path
refusal, and backup exclusion. The operator ruled no encryption in the first build (Q10 (a),
2026-10-19). Two exposures remain:
- **Read:** an owner-authority raw create may bind any host path (R-12's stated residual), and a
  path spelled through an alias that is no link (t13/07) passes the lexical test of a launch;
  such a sandbox reads another recipe's whole home (sign-ins included). Backups or sync that
  are not excluded read it too.
- **Tamper:** a writer of another recipe's image can craft ext4 metadata that the OTHER recipe's
  guest kernel parses at mount — a lateral path to that recipe's sign-in.

## Bounds

- Owner authority (raw create) reaches the image, and so does such an alias; `recipe_launch`
  refuses every other path inside or containing the collection.
- Encryption would not help against the recipe's own guest (it holds the key) or host malware
  with keychain access; whole-image rollback passes unless a host-side counter is kept.

## Candidate fixes (unverified)

- dm-crypt + dm-integrity (AEAD, e.g. AEGIS-128 or AES-GCM with random IVs) inside the guest:
  the only option that turns tamper into a per-sector error instead of a mount. Needs
  `DM_CRYPT`/`DM_INTEGRITY` in the Firecracker and HCS guest kernels (and the macOS guest's
  initrd modules), dm ioctl code in the entrypoint, a new append-only control-frame tag
  delivering the key after the handshake (never the kernel cmdline), and a per-image key in the
  OS keychain (service `proxenos`, daemon-internal, never IPC-reachable; purge = crypto-erase).
  The measurement's optional arm E prices the integrity journal.
- dm-crypt alone (XTS): confidentiality only; tamper not detected.
- Trigger: a sandbox path to another recipe's image other than the owner's raw create; or the
  operator wants crypto-erase purge or tamper detection ("when ready to do the associated
  testing").

Source: the harness-image design session (release-readiness, 2026-10-19), Q10.
