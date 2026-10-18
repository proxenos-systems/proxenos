# future/0065 — app-local Fleet-pane display names

> **Status:** Resolved
> **Kind:** deferred-feature
> **Resolved:** release-readiness T4 panes (2026-10-13) — the Fleet pane renders seats by their confirmation words, with an app-local UUID toggle and an app-local label; see the umbrella PRD's close text. Authoritative naming (phone-signed name bindings) stays the naming doctrine's future, outside this item.
> **Blocking:** **Track ux-desktop (T4)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Post-transition
> (epoch 18, ADR 0030) the Fleet pane renders members as UUID fragments —
> correct, self-healing, and unfriendly. Petnames deliberately live ONLY on the
> signing device (d6: no wire label, no display-trust obligation), so the app's
> ergonomic fix is an APP-LOCAL display-name map: operator-editable, stored
> beside the app's own config (never distributed, never signed, never leaving
> the box), rendered beside the UUID fragment exactly the way the phone renders
> its petnames. The confirmation words (d4) are the cross-surface check that a
> local label is pointing at the member the operator thinks it is. Same doctrine
> as the phone: naming is an approver/operator-side affordance, never wire
> truth.
> **Note:** gortyn/phase-2 (2026-08-23) added a second consumer of the
> same doctrine: SSH friendly-name resolution is operator-side OpenSSH
> alias stanzas (`Host mac-dev` / `HostName <uuid>.mesh`) beside
> the enable-flow include — the daemon resolves only canonical uuids,
> and the fleet-view `node_name` (self-asserted, documented decorative)
> is deliberately NOT a resolution source. Any future authoritative
> naming — phone-signed name bindings, the only form the naming
> invariant admits as wire truth — serves BOTH surfaces; neither grows
> a private name layer meanwhile. gortyn/phase-4's planning (2026-09-17)
> names the THIRD consumer surface the trigger below anticipates: a
> recipe's agent directive and the host-door config key each name their
> key-holding seat by canonical uuid. gortyn/phase-4 stays uuid-only under
> this doctrine; a future naming layer resolves name→uuid on the dialing
> seat BEFORE the dial, so neither `proxenos/agent/1` nor any grant ever
> carries a name.
> The UX PRD (docs/prds/release-readiness/ux.md, D7, 2026-10-12)
> owns the app-local label map: rendered beside the uuid in the Fleet peers
> table, never instead of it, never in the ceremony compose preview; the T4
> "panes" build lands it.
> **Trigger:** demand for fleet-consistent names across seats (the
> alias file and the app map are both per-box), or a third consumer
> surface appearing.
