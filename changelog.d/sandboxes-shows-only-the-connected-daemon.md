section: Fixed

- **Sandboxes shows only what belongs to the connected daemon.** When the app
  connects to another daemon, the recipes and sandboxes of the one before leave
  the page at once. An open launch dialog or Remove box closes, also when the
  connection is lost: the new daemon can have a recipe with the same id.
