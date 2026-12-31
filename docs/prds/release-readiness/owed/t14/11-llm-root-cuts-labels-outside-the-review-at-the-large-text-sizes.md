# owed/release-readiness/t14/11 — LLM Root cuts labels outside the review at the large text sizes

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None: the default text sizes show every label whole, and no label here is one that a person approves from.
> **Filed:** 2026-12-29 — found while the button "Add a machine" was tested; number assigned by the orchestrator

## The gap

With a large accessibility text size, a label with an icon in a list row is cut: its end is missing. The system's own
label style does this in a form. The review's rows have a style of their own (`ReviewRowLabelStyle`) and are whole, and
so are the three buttons of the first screen's "Ceremony" section. These labels still have the system's style:

- the root key: "Secure Enclave root ready", "Show root key QR + fingerprint", "Create Secure Enclave root", "No Secure
  Enclave on this device";
- the signed files: "Share epoch …";
- the way to the relay page;
- the subscription: "Entitled through …", and the line that asks for a root first.

Measured in a window in the simulator, at 320, 375, 402 and 440 pt and at four text sizes: at the smallest and the
largest accessibility size each of these texts was cut at one width or more. At the default size and at the largest
ordinary one all were whole. No device was tried.

## Bounds

Only how the text looks. A button does what it did, and nothing that a person signs is cut: the review has its own style
and a test.

## Candidate fix

The review's label style for these sections too, with the rows in the window test
`ApprovalFormLayout.noFormRowCutsItsText`. The style alone adds hyphens to long words at the largest size: the rows also
need the review's typesetting language, and their texts verbatim.
