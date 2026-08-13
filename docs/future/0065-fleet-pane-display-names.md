# future/0065 — app-local Fleet-pane display names

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Post-transition (epoch 18, ADR 0030) the
> Fleet pane renders members as UUID fragments — correct, self-healing,
> and unfriendly. Petnames deliberately live ONLY on the signing device
> (d6: no wire label, no display-trust obligation), so the app's
> ergonomic fix is an APP-LOCAL display-name map: operator-editable,
> stored beside the app's own config (never distributed, never signed,
> never leaving the box), rendered beside the UUID fragment exactly the
> way the phone renders its petnames. The confirmation words (d4) are
> the cross-surface check that a local label is pointing at the member
> the operator thinks it is. Same doctrine as the phone: naming is an
> approver/operator-side affordance, never wire truth.
