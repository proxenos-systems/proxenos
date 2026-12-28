section: Fixed

- **An OpenAI-compatible backend at Anthropic's address
  (`https://api.anthropic.com/v1`) can read its model list.** Before, Anthropic
  refused the request for the list. Proxenos now sends Anthropic's version
  header there.
