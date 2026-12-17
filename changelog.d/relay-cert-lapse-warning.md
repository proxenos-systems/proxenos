section: Added

- **A TLS relay warns in its journal before its certificate lapses.** agora
  reads the certificate it serves every 6 hours and writes `warn`, then
  `error`, lines under `proxenos_agora::cert` once a renewal is overdue; alert
  on them (agora README).
