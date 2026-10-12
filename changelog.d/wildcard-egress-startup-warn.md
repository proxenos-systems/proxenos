section: Added

- **proxd warns at startup about a stored recipe that allows a wildcard
  host.** Each `*.<domain>` row in a stored recipe gets one WARN per start,
  naming what the wildcard admits (for `*.github.com`, GitHub's SSH-over-443
  endpoint) and how to narrow it. The recipe editor shows the same text on
  a **⚠ wildcard** badge beside each such row. The recipe still launches.
