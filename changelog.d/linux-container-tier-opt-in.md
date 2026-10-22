section: Changed

- **Breaking (Linux): the container tier is opt-in; recipes and the CLI default to virtualized.**
  Container creates and stored container-tier recipes refuse until `allow_container = true` is set
  under `[sandbox]` in `config.toml`. `--interactive` logs in each launch until harness images
  land; so does a new `--interactive` or app recipe on Windows, where `--tier container` keeps the
  recipe's harness folder. Remove the key before downgrading: older proxd refuses it.
