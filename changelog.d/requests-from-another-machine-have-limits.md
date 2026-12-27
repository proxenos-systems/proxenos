section: Security

- **Requests from another machine now have limits at the machine that serves
  them.** A request is checked before its body is read. One machine may have 256
  connections and 256 MiB of request bodies under way; past that it is told
  `saturated`, and tries the next machine that has the model. An answer is cut off
  when the machine that asked takes nothing more of it for a minute.
