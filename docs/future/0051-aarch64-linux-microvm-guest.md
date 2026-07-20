# future/0051 — aarch64-linux Firecracker guest

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking; the phase-8 Firecracker guest is x86_64-only.
> Trigger: an aarch64 Linux fleet seat (none exists — the fleet's aarch64
> boxes are Macs, served by AVF).
> **Note:** Recorded at the byzantion/phase-8 kickoff, 2026-07-16. (Original
> Severity:) Platform gap, theoretical — no aarch64 Linux seat exists (the
> fleet's aarch64 boxes are Macs, served by AVF).
> **Trigger:** an aarch64 Linux fleet seat.

The phase-8 guest image is x86_64-only (`assets/firecracker-guest/` builds
an x86_64 `vmlinux` + rootdisk; the PRD ledger 5). Firecracker itself
supports aarch64; the work when triggered is a second kernel/rootdisk build
arm (aarch64 boot format is a PE kernel image, not the x86_64 ELF vmlinux),
a second digest pin, and re-running the phase-8 live matrix on the new
seat. The entrypoint already cross-compiles to aarch64-musl for the AVF
guest, so the userland side is free.
