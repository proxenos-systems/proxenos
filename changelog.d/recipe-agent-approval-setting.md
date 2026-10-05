section: Added

- **Recipes carry an SSH-agent approval setting, `deny` by default.**
  `recipe register --agent-approval prompt` declares that the recipe's
  agent door may ask this seat's operator to approve a signing request
  (the Touch ID entry above); `recipe get` and `recipe list` print it as
  `agent_approval`, and the agent-brokering capability a launch issues
  carries the same setting. proxd refuses `prompt` on a recipe without
  agent brokering or beside a forward target, and refuses a value it does
  not know. Existing recipes and capabilities read as `deny` and are
  unchanged byte for byte, so their content hashes do not move; the desktop
  app has no control for the setting yet and keeps it when it saves a
  recipe.
