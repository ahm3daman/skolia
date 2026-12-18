---
name: spike
description: Run a time-boxed technical spike and record the finding. Use when a task says "spike", or before committing to a risky dependency or approach.
argument-hint: "<question> [time budget]"
disable-model-invocation: true
---
Spike question: $ARGUMENTS

1. Restate the question as something measurable (e.g. "Pdfium page render p95 under 30 ms at 150 dpi").
2. Delegate to the `spike-runner` subagent with the question and budget.
3. When it returns, read `docs/spikes/<name>.md`. Check the numbers are real (rerun one measurement yourself).
4. Write an ADR with the `adr` skill: go / change plan / stop, and why.
5. Update the feature map for the spike's feature id.
