section: Changed

- **Breaking: every sandbox on Linux is a micro-VM, and needs `/dev/kvm`.** Before
  updating, take any `[sandbox]` table out of `config.toml`: proxd does not start with it.
  `recipe register --tier`, `sandbox create --kind native` and `proxenos-doctor sandbox` are gone.
