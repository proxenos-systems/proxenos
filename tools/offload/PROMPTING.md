# Prompting local models — field notes

Practical guidance for getting reliable structured output from **smaller local
instruct models** — the oMLX Qwen 30–35B class this repo's offload tooling drives,
and similar weight classes. These are the patterns the `tools/offload/templates/*`
prompts apply; they generalize to any local-model prompt.

**Calibration:** the local Qwen 30–35B models are roughly **Haiku-class** for
drafting/summarizing — and *beat* Haiku where faithfulness is the bar (Haiku
over-reaches with outside facts; the locals stay grounded on real input). Great
bang-for-buck, unbeatable latency — but inconsistent, in the ways the rest of this
doc is about taming.

## Structure the prompt (highest ROI)

1. **Lead with a positive fill-in skeleton, not a description of one.** Show the
   exact output shape as a literal template with `<placeholders>`; weak models
   *fill a form* far more reliably than they *parse rules*. (Replacing a "Rules:"
   list with a `<summary>` / `## Changes` / `## Testing` skeleton is what fixed
   `draft-pr`.)

2. **Say "do X," never "don't do Y."** Generation boosts desired tokens but only
   weakly suppresses unwanted ones, so negations slip. Leading with *"NOT a commit
   message / never `feat(`"* regressed a model into a section-less blob; *"start
   with a sentence like 'This PR adds…'"* prevents the bad prefix **by
   construction**.

3. **Repeat the key requirement at the very end (recency); the middle gets lost.**
   Models attend hardest to the start and end of a long input — a mid-list rule
   gets dropped. A one-line `Remember: …` recap restores it.

4. **Name the categories the model tends to drop.** Don't say "be thorough" —
   enumerate: *"cover the whole diff: code, but also docs, config, renames, deps,
   tests, small edits — not just the headline."* This one line moved a 35B from
   2/3 to 3/3 on multi-file coverage.

## Manage the input

5. **Smaller, focused inputs win.** Attention degrades with length (lost-in-the-
   middle scales) — a 40k-token input drops far more than a 5k one. Split big
   tasks.

6. **Few-shot examples leak their surface form.** Weak models copy the *shape* of
   examples verbatim, even against an explicit "don't copy" guard — and examples
   of a *different* artifact than the target actively mislead (commit messages
   shown while drafting a PR). Recast their role positively ("borrow tone; write
   from the actual input"); don't show examples whose shape is wrong for the task.

7. **Guard against empty / thin input.** Given nothing, weak locals
   **confabulate** — they invent a whole answer rather than admit there's nothing
   there; strong models ask for the input instead. Validate before you call the
   model (the `git-context` empty-diff guard exists for exactly this).

## Failure modes to expect

8. **Salience-driven omission.** Big parts read as "important"; small ones (a
   3-line doc edit) get skipped — independent of position. Lever #4 is the
   antidote.

9. **"Added vs reorganized" on refactors.** Weak models describe moved /
   pre-existing content as *newly added*. Acute on prose/rule rewrites, mild on
   code moves. Teach them to read the diff's `+`/`-` markers: *a line on both a
   `-` and a `+` was moved or reworded, not added.*

10. **Capability ≠ reliability — sample, don't conclude from one run.** A model is
    often *able* but *inconsistent* (≈0.5 critic-score noise run-to-run). One miss
    isn't a hard limit — re-run 3× before deciding something's broken. A nudge
    buys *consistency*, not new capability.

## Don't make the prompt do a computer's job

11. **Anything deterministic → strip / handle in post-processing, not the prompt.**
    Trailers, smart-quotes / Unicode, and anything the model can't reliably *count*
    (line length) are fixed 100% at the output boundary, vs. nagged unreliably in
    the prompt. (See `normalizePunct` / `stripTrailers` in `offload.mjs`.)

12. **For an LLM-as-judge, separate the axes and don't score taste.** Judge
    *faithfulness / completeness / structure*; explicitly tell it **not** to deduct
    for taste (bullets-vs-prose, line length). An uninformative answer is a
    *completeness* miss, not a *format* one — route it to the right axis.

## Calibrate and keep a ledger

13. **Use a frontier critic to calibrate, and record the delta.** Run the local +
    a frontier reference, keep the local output when it's same-ballpark, and note
    what the frontier caught. You get the work done locally *and* accumulate honest
    capability data over time (`offload stage --critic` + the `Draft-Provenance`
    trailer convention).

---

**One sentence:** show the shape, phrase it positively, repeat it at the end, name
what gets dropped — and push anything deterministic out of the prompt entirely.
