# Commercial licensing

Proxenos's core (this repository) is licensed under **AGPL-3.0-only**. For most
users that is all you need: you may use, modify, and self-host it freely,
including for internal commercial use.

You may want a **commercial license** if you cannot meet AGPL-3.0's terms — for
example:

- embedding the Proxenos core in a **proprietary product** you distribute; or
- running a **modified** Proxenos as a **closed network service** (AGPL's §13
  would otherwise require you to offer that service's users your modified
  source); or
- your organization's policy does not permit AGPL-licensed code.

A commercial license grants those rights under negotiated terms (and typically
includes support and indemnity). This is possible because the project controls
the copyright in all contributions via the CLA — see
[`CONTRIBUTING.md`](CONTRIBUTING.md).

## SPDX identifier

This commercial license is named **`LicenseRef-Proxenos-Commercial`**. It is the
SPDX identifier carried by the in-repo commercial tier — the multi-user /
enterprise `ee/` directory (see
[ADR 0010](docs/decisions/0010-coordinator-open-closed.md)). The directory
exists as scaffolding since byzantion/2.1, and its license TERMS live in
[`ee/COMMERCIAL-LICENSE.md`](ee/COMMERCIAL-LICENSE.md) (this file is the
prospectus — why and whom to contact; that file is the grant). Every authored
file under `ee/` will begin with
`// SPDX-License-Identifier: LicenseRef-Proxenos-Commercial` (not the AGPL header
the rest of the workspace carries), `ee/` is outside the default workspace
build, the CI license job enforces the header boundary in both directions, and
the `deny.toml` license gate will accept this `LicenseRef` for `ee/` paths when
the first crate lands. The AGPL core is unaffected — it remains
`AGPL-3.0-only`.

**Contact:** dustin@proxenos.systems

<!-- COUNSEL/SALES: pre-public stub. Finalize terms, contact, and any
     pricing/packaging before the repository is public. No commercial license is
     sold until the CLA is finalized and in force (you can only license what you
     own). -->
