# future/0257 — A sandboxed harness has no typed tool that can use a brokered credential

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. future/0256's doors broker a credential for an
> HTTP request a CLI already makes, and as proposed can police only its
> method and path.
> A tool whose policy needs more has no surface: a typed operation ("open a
> pull request in this repository"), a structured result, or several upstream
> calls approved as one step. The operator's plan of 2026-10-13: tools as
> WebAssembly components, hosted in a sandbox, exposed to the harness over MCP.
> **Trigger:** a tool whose semantics method/path rules cannot express, once
> future/0256's attach point exists.
> **Related:** [future/0256](0256-an-unmodified-cli-in-a-sandbox-cannot-use-a-brokered-credential.md)
> (the attach point this door reaches; a prerequisite),
> [future/0145](0145-a-brokered-recipe-cannot-carry-a-tool-credential.md),
> `docs/architecture/invariants.md` §Sandboxing (the vsock port bullet's
> data-plane justification rule).
> **Owner:** founder

## The shape

- **Tools run in a tool-sandbox VM, never inside proxd.** Tools are
  WebAssembly components run by a WebAssembly runtime (§Runtime choice) in a
  sandbox role of their own.
  proxd runs no third-party code behind the inference or SSH-agent doors
  today; a WebAssembly host inside the broker would put tool code in the
  trusted component.
- **The component never holds a credential.** Its only way out is a typed
  door to future/0256's attach point: it names a binding and an operation,
  and proxd attaches the credential, opens the TLS connection, and returns the
  response. A component's interface can learn that a credential exists, never
  its bytes.
- **The harness sees the tools over MCP on a per-sandbox door.** Its
  data-plane justification would rest on the SSH-agent door's (invariants.md,
  the vsock port bullet), not throughput. The harness is the adversary, so its
  MCP bytes stay off the control connection that carries credential delivery
  and exec framing, and the guest needs a socket the harness can dial.
- **Each call is checked and recorded.** Each call is capability-checked,
  attributed to the listener, and audited as a typed event. A binding marked
  "ask" would spend a grant-plane allowance with a human-in-loop approval, as
  `ssh-signing` does; that is a normative change and one of future/0256's
  open rulings (a fourth enforcement point, an askable class beyond
  `ssh-signing`).

## Runtime choice

`wasmtime` runs anywhere, in-process, including inside a Proxenos VM with no
nested virtualization. A WebAssembly host in a tool-sandbox VM therefore gives
two layers, WebAssembly plus the VM, on all three host operating systems.

Hyperlight and hyperlight-wasm run on KVM, MSHV and the Windows Hypervisor
Platform only (their READMEs, read 2026-10-13). There is no macOS host, and
inside a Proxenos VM Hyperlight would need nested virtualization that the
Firecracker and AVF tiers may not expose (not measured). If it fits anywhere,
it is as a host-side tier on Linux and Windows, not the portable answer.
Neither runtime is a workspace dependency today; flag before adding.

## Open questions

- Where tool components come from and who signs them. A tool is code the
  operator installs, and the recipe registry's trust model may not fit it.
- One tool-sandbox VM per harness sandbox, or one shared per seat.
  Attribution must stay per harness sandbox either way.
- Whether a harness's own MCP configuration can be pointed at the door
  without a harness-specific shim (Principle 17).
- Which runtime: `wasmtime` in the tool-sandbox VM, or Hyperlight where it
  runs (the operator's plan named both), and where a Hyperlight host would
  live, given that tools never run inside proxd.
