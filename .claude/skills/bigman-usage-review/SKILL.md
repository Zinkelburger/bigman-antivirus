---
name: bigman-usage-review
description: Review how Bigman is actually being used, from its local usage log, and propose improvements. Use when asked to review the usage log, look at Bigman analytics, or find out what to improve in Bigman.
---

# Bigman usage review

1. Run `bigman usage --json --days 14` (change the days to fit the question). If the log is off, say so and stop; `bigman usage --on` starts it, and that is the owner's choice.
2. Read it for these, in this order:
   - **Leaving:** `short_visits` against all `visits`. Many short ones mean the first screen did not help or was in the way.
   - **Interrupting:** `notifications` by rule. A rule that fires often and is not followed by its row being opened is noise.
   - **Never used:** views and controls that do not appear at all. The view names are in `crates/app/ui/src/shell/store.ts`.
   - **Hunting:** many different views in one short visit, or the same view opened again and again.
   - **Agents:** `commands` by agent. A command run over and over in a row usually means its output did not answer the question.
3. For timing around one event, read the lines of `log.path` near it. Each line is `at`, `by`, `kind`, `name`.
4. Report at most five suggestions. For each: what the log shows (with the numbers), what it probably means, the change, and how the next review would show whether it worked.

The log holds names only, never what a finding was about, and it cannot say why someone did something: mark guesses as guesses. A small sample is a small sample; say how many visits it covers. Change nothing without being asked.
