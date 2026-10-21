section: Changed

- **A recipe launch refuses a folder that contains the harness collection.** A
  workspace of `~`, `~/.proxenos` or `/` (Windows `C:\Users\<you>`) is refused,
  as is another recipe's harness folder; choose a folder that does not contain
  `~/.proxenos/recipes`.
