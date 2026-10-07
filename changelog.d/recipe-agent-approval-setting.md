section: Added

- **Recipes carry an SSH-agent approval setting, `deny` by default.**
  `recipe register --agent-approval prompt` lets a recipe's sandboxes ask;
  existing recipes keep their content hashes.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
